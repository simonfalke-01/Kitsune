//! Run publication previews beside the configured container runtime.

use std::{
    fs::{self, OpenOptions},
    io::ErrorKind,
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::{Context, Result, bail, ensure};
use kitsune_orchestrator::release::{ComposePreview, ReleaseSource};
use secrecy::{ExposeSecret as _, SecretString};
use serde::{Deserialize, Serialize};
use tokio::sync::watch;
use uuid::Uuid;

use crate::{instance, source};

use super::{PreviewStack, checked_response, print_release};

#[derive(Debug, clap::Args)]
pub(crate) struct PublisherOptions {
    #[arg(long, default_value = ".")]
    directory: PathBuf,
    #[arg(long)]
    event: Uuid,
    /// Seconds to wait for preview readiness.
    #[arg(long, default_value_t = 90, value_parser = clap::value_parser!(u32).range(1..=300))]
    wait_seconds: u32,
    /// Seconds between refresh and claim attempts.
    #[arg(long, default_value_t = 5, value_parser = clap::value_parser!(u64).range(1..=300))]
    poll_seconds: u64,
    /// Process at most one available job, then exit.
    #[arg(long)]
    once: bool,
}

#[derive(Deserialize)]
struct Claim {
    id: Uuid,
    lease: Uuid,
    challenge: String,
    source_commit: String,
}

#[derive(Serialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
enum Outcome {
    PreviewPassed {
        lease: Uuid,
        artifact_sha256: String,
    },
    PreviewFailed {
        lease: Uuid,
    },
    PublicationRejected {
        lease: Uuid,
    },
    Stale {
        lease: Uuid,
    },
    Interrupted {
        lease: Uuid,
    },
}

pub(crate) async fn run(options: PublisherOptions) -> Result<()> {
    let directory = instance::instance_directory(&options.directory)?;
    source::binding(&directory, options.event)?;
    let token = source::secrets::read_secret()?;
    let url = jobs_url(&directory, options.event)?;
    let root = directory.join(".kit-publisher");
    private_directory(&root)?;
    let workspace = root.join(options.event.to_string());
    private_directory(&workspace)?;
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(workspace.join("lock"))?;
    lock.try_lock()
        .context("this event already has a local publisher")?;
    recover_previews(&workspace).await?;
    let client = instance::client()?;
    let (shutdown, mut shutdown_requested) = watch::channel(false);
    let signal = tokio::spawn(async move {
        if let Err(error) = wait_for_shutdown().await {
            eprintln!("Could not monitor publisher shutdown. {error:#}");
        }
        let _ = shutdown.send(true);
    });
    let result = async {
        while !*shutdown_requested.borrow() {
            let claim = match source::refresh_mirror(&directory, options.event) {
                Ok(_) if !*shutdown_requested.borrow() => {
                    claim_job(&client, &url, &token, options.once).await?
                }
                Ok(_) => return Ok(()),
                Err(error) if options.once => return Err(error),
                Err(error) => {
                    eprintln!("Could not refresh the release branch. Will try again. {error:#}");
                    None
                }
            };
            if let Some(claim) = claim {
                let outcome = preview_claim(
                    &directory,
                    &workspace,
                    &options,
                    &claim,
                    &mut shutdown_requested,
                )
                .await?;
                report_outcome(&client, &url, &token, &claim, &outcome)
                    .await
                    .context("an unfinished claim can be reclaimed after its lease expires")?;
                if matches!(outcome, Outcome::Interrupted { .. }) {
                    return Ok(());
                }
            }
            if options.once {
                return Ok(());
            }
            tokio::select! {
                () = tokio::time::sleep(Duration::from_secs(options.poll_seconds)) => (),
                _ = shutdown_requested.wait_for(|requested| *requested) => {
                    return Ok(());
                }
            }
        }
        Ok(())
    }
    .await;
    signal.abort();
    result
}

async fn claim_job(
    client: &reqwest::Client,
    url: &str,
    token: &SecretString,
    once: bool,
) -> Result<Option<Claim>> {
    let result = client
        .post(format!("{url}/claim"))
        .bearer_auth(token.expose_secret())
        .send()
        .await;
    let response = match result {
        Ok(response) => response,
        Err(error) if !once => {
            eprintln!("Could not reach Kitsune. Will check for work again. {error}");
            return Ok(None);
        }
        Err(error) => return Err(error).context("claim a publication from the local Kitsune API"),
    };
    if !once
        && (response.status().is_server_error()
            || response.status() == reqwest::StatusCode::TOO_MANY_REQUESTS)
    {
        eprintln!(
            "Kitsune returned HTTP {}. Will check for work again.",
            response.status()
        );
        return Ok(None);
    }
    let response = checked_response(response).await?;
    if response.status() == reqwest::StatusCode::NO_CONTENT {
        return Ok(None);
    }
    Ok(Some(
        response
            .json()
            .await
            .context("read the publication claim")?,
    ))
}

async fn wait_for_shutdown() -> Result<()> {
    #[cfg(unix)]
    {
        let mut terminate =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
        tokio::select! {
            result = tokio::signal::ctrl_c() => result?,
            _ = terminate.recv() => (),
        }
    }
    #[cfg(not(unix))]
    tokio::signal::ctrl_c().await?;
    Ok(())
}

fn private_directory(path: &Path) -> Result<()> {
    if let Err(error) = instance::create_private_directory(path)
        && error.kind() != ErrorKind::AlreadyExists
    {
        return Err(error).context("create the private publisher workspace");
    }
    ensure!(
        fs::symlink_metadata(path)?.is_dir(),
        "the publisher workspace must be a directory"
    );
    Ok(())
}

pub(crate) async fn recent(directory: &Path, event: Uuid) -> Result<()> {
    let url = jobs_url(directory, event)?;
    let token = source::secrets::read_secret()?;
    let response = instance::client()?
        .get(url)
        .bearer_auth(token.expose_secret())
        .send()
        .await
        .context("read publication jobs from the local Kitsune API")?;
    print_release(response).await
}

fn jobs_url(directory: &Path, event: Uuid) -> Result<String> {
    let origin = instance::origin(directory)?;
    Ok(format!(
        "{origin}/api/v1/events/{event}/challenge-source/publication-jobs"
    ))
}

async fn preview_claim(
    directory: &Path,
    workspace: &Path,
    options: &PublisherOptions,
    claim: &Claim,
    shutdown: &mut watch::Receiver<bool>,
) -> Result<Outcome> {
    if *shutdown.borrow() {
        return Ok(Outcome::Interrupted { lease: claim.lease });
    }
    let (repository, branch) = source::binding(directory, options.event)?;
    let current = ReleaseSource::branch_tip(&repository, &branch)?;
    if current != claim.source_commit {
        return Ok(Outcome::Stale { lease: claim.lease });
    }
    let definition = match ComposePreview::load(&repository, &claim.source_commit, &claim.challenge)
    {
        Ok(definition) => definition,
        Err(error) => {
            eprintln!(
                "Publication {} could not prepare its preview. {error}",
                claim.id
            );
            return Ok(Outcome::PreviewFailed { lease: claim.lease });
        }
    };
    let stack = PreviewStack::prepare(&definition, workspace)?;
    let result = tokio::select! {
        result = stack.verify(&definition, options.wait_seconds) => Some(result),
        _ = shutdown.wait_for(|requested| *requested) => None,
    };
    stack.clean().await?;
    match result {
        Some(Ok(())) => {
            source::refresh_mirror(directory, options.event)?;
            if ReleaseSource::branch_tip(&repository, &branch)? != claim.source_commit {
                return Ok(Outcome::Stale { lease: claim.lease });
            }
            Ok(Outcome::PreviewPassed {
                lease: claim.lease,
                artifact_sha256: definition.digest()?,
            })
        }
        Some(Err(error)) => {
            eprintln!("Publication {} failed its preview. {error:#}", claim.id);
            Ok(Outcome::PreviewFailed { lease: claim.lease })
        }
        None => Ok(Outcome::Interrupted { lease: claim.lease }),
    }
}

async fn report_outcome(
    client: &reqwest::Client,
    url: &str,
    token: &SecretString,
    claim: &Claim,
    outcome: &Outcome,
) -> Result<()> {
    let url = format!("{url}/{}", claim.id);
    let mut response = send_outcome(client, &url, token, outcome).await?;
    for _ in 0..2 {
        if response.status() != reqwest::StatusCode::SERVICE_UNAVAILABLE {
            break;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
        response = send_outcome(client, &url, token, outcome).await?;
    }
    match response.status() {
        reqwest::StatusCode::NO_CONTENT => {
            eprintln!("Recorded outcome for publication {}", claim.id);
            Ok(())
        }
        reqwest::StatusCode::CONFLICT | reqwest::StatusCode::UNPROCESSABLE_ENTITY
            if matches!(outcome, Outcome::PreviewPassed { .. }) =>
        {
            let error = checked_response(response).await.unwrap_err();
            eprintln!("Publication {} was rejected by Kitsune. {error}", claim.id);
            let response = send_outcome(
                client,
                &url,
                token,
                &Outcome::PublicationRejected { lease: claim.lease },
            )
            .await?;
            checked_response(response).await?;
            Ok(())
        }
        _ => print_release(response).await,
    }
}

async fn send_outcome(
    client: &reqwest::Client,
    url: &str,
    token: &SecretString,
    outcome: &Outcome,
) -> Result<reqwest::Response> {
    client
        .put(url)
        .bearer_auth(token.expose_secret())
        .json(outcome)
        .send()
        .await
        .context("report the preview result to Kitsune")
}

async fn recover_previews(workspace: &Path) -> Result<()> {
    for entry in fs::read_dir(workspace)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(project) = name.to_str() else {
            continue;
        };
        if !entry.file_type()?.is_dir()
            || !project
                .strip_prefix("kitsune-preview-")
                .is_some_and(|suffix| {
                    Uuid::parse_str(suffix).is_ok_and(|id| id.simple().to_string() == suffix)
                })
        {
            continue;
        }
        let directory = entry.path();
        let program = match fs::read_to_string(directory.join("engine")) {
            Ok(engine) if engine == "docker" => "docker",
            Ok(engine) if engine == "podman" => "podman",
            Err(error) if error.kind() == ErrorKind::NotFound => {
                fs::remove_dir_all(&directory)?;
                continue;
            }
            _ => bail!("could not read the engine for preview {project}"),
        };
        let stack = PreviewStack {
            directory,
            project: project.into(),
            program,
        };
        stack.clean().await?;
    }
    Ok(())
}
