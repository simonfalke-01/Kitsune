//! Operator commands for Git sources and pinned releases.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use kitsune_orchestrator::release::{ComposePreview, ReleaseSource, valid_challenge_id};
use secrecy::ExposeSecret as _;
use uuid::Uuid;

use crate::{instance, source};

use super::{
    EventTarget, build, platform_origin, print_release, publisher, run_preview, service::run_remote,
};

#[derive(Debug, clap::Args)]
pub(crate) struct ImportOptions {
    #[command(flatten)]
    target: EventTarget,
    /// Full commit ID from the preview. Omit to print the preview.
    #[arg(long)]
    commit: Option<String>,
    /// Publish eligible new catalogue entries and ready managed drafts.
    #[arg(long, requires = "commit")]
    publish: bool,
}

#[derive(Debug, clap::Subcommand)]
pub(crate) enum ReleaseCommand {
    /// Preview and publish a managed workload. Pipe a scoped API token on stdin.
    Publish {
        /// Publisher directory created by kit orchestrate init.
        #[arg(long, default_value = ".")]
        directory: PathBuf,
        /// Challenge host SSH destination when publishing remotely.
        #[arg(long)]
        ssh: Option<String>,
        #[arg(long)]
        commit: String,
        #[arg(long)]
        challenge: String,
        /// JSON build receipt on the challenge host for this commit and challenge.
        #[arg(long)]
        built_images: Option<PathBuf>,
        /// Seconds to wait for preview readiness.
        #[arg(long, default_value_t = 90, value_parser = clap::value_parser!(u32).range(1..=300))]
        wait_seconds: u32,
    },
    /// Read the published workload receipt. Pipe a scoped API token on stdin.
    Status {
        #[command(flatten)]
        target: EventTarget,
        #[arg(long)]
        challenge: String,
    },
}

#[derive(Debug, clap::Args)]
pub(crate) struct SourceTarget {
    /// Platform directory created by kit init.
    #[arg(long, default_value = ".")]
    directory: PathBuf,
    #[arg(long)]
    event: Uuid,
    /// Platform host SSH destination when managing its source remotely.
    #[arg(long)]
    ssh: Option<String>,
}

#[derive(Debug, clap::Subcommand)]
pub(crate) enum SourceCommand {
    /// Link a Git repository and release branch to the event's local mirror.
    Link {
        #[command(flatten)]
        target: SourceTarget,
        /// Checkout or bare Git repository on the platform host.
        #[arg(long, required_unless_present = "remote", conflicts_with = "remote")]
        repository: Option<PathBuf>,
        /// HTTPS or SSH URL. Configure Git credentials on the platform host.
        #[arg(long)]
        remote: Option<String>,
        #[arg(long)]
        branch: String,
    },
    /// Fetch the configured release branch into the event's local mirror.
    Refresh(SourceTarget),
    /// Validate the mirrored release branch and print its pinned commit.
    Check(SourceTarget),
    /// Keep the platform API's Git mirror current.
    Watch {
        #[command(flatten)]
        target: SourceTarget,
        #[arg(long, default_value_t = 15, value_parser = clap::value_parser!(u64).range(1..=300))]
        poll_seconds: u64,
    },
    /// Enable GitHub push validation for a linked event. Pipe the signing secret on stdin.
    Webhook {
        #[command(flatten)]
        target: SourceTarget,
        /// Numeric repository ID from GitHub.
        #[arg(long, value_parser = clap::value_parser!(i64).range(1..))]
        repository_id: i64,
    },
    /// Set a manifest's protected exact answer. Pipe the answer on stdin.
    Answer {
        #[command(flatten)]
        target: SourceTarget,
        /// Secret reference name from the challenge manifest.
        #[arg(long)]
        name: String,
    },
}

impl SourceTarget {
    fn on_platform(
        &self,
        action: &str,
        arguments: &[&str],
        local: impl FnOnce(&Path, Uuid) -> Result<()>,
    ) -> Result<()> {
        if self.ssh.is_some() {
            self.remote(action, arguments)
        } else {
            local(&self.directory, self.event)
        }
    }

    fn remote(&self, action: &str, arguments: &[&str]) -> Result<()> {
        let destination = self
            .ssh
            .as_deref()
            .context("specify the platform SSH host")?;
        let event = self.event.to_string();
        let mut args = vec!["--event", &event];
        args.extend_from_slice(arguments);
        run_remote(destination, action, &self.directory, &args)
    }
}

pub(crate) async fn source(command: SourceCommand) -> Result<()> {
    match command {
        SourceCommand::Link {
            target,
            repository,
            remote,
            branch,
        } => {
            let origin = match repository {
                Some(repository) => source::Origin::Local(repository),
                None => source::Origin::Remote(remote.context("Git source is required")?),
            };
            if target.ssh.is_some() {
                let (option, value) = match &origin {
                    source::Origin::Local(path) => ("--repository", remote_path(path)?),
                    source::Origin::Remote(url) => ("--remote", url.as_str()),
                };
                target.remote("source link", &[option, value, "--branch", &branch])
            } else {
                source::link(&target.directory, target.event, origin, &branch)
            }
        }
        SourceCommand::Refresh(target) => {
            target.on_platform("source refresh", &[], source::refresh)
        }
        SourceCommand::Check(target) => target.on_platform("source check", &[], source::check),
        SourceCommand::Watch {
            target,
            poll_seconds,
        } => {
            if target.ssh.is_some() {
                target.remote(
                    "source watch",
                    &["--poll-seconds", &poll_seconds.to_string()],
                )
            } else {
                source::watch(&target.directory, target.event, poll_seconds).await
            }
        }
        SourceCommand::Webhook {
            target,
            repository_id,
        } => target.on_platform(
            "source webhook",
            &["--repository-id", &repository_id.to_string()],
            |directory, event| source::secrets::webhook(directory, event, repository_id),
        ),
        SourceCommand::Answer { target, name } => {
            target.on_platform("source answer", &["--name", &name], |directory, event| {
                source::secrets::answer(directory, event, &name)
            })
        }
    }
}

pub(crate) async fn release(command: ReleaseCommand) -> Result<()> {
    match command {
        ReleaseCommand::Status { target, challenge } => {
            current_release(target.directory.as_deref(), target.event, &challenge).await
        }
        ReleaseCommand::Publish {
            directory,
            ssh,
            commit,
            challenge,
            built_images,
            wait_seconds,
        } => {
            if let Some(destination) = ssh {
                let seconds = wait_seconds.to_string();
                let mut args = vec![
                    "--commit",
                    &commit,
                    "--challenge",
                    &challenge,
                    "--wait-seconds",
                    &seconds,
                ];
                if let Some(path) = &built_images {
                    args.extend(["--built-images", remote_path(path)?]);
                }
                run_remote(&destination, "release publish", &directory, &args)
            } else {
                publish(
                    &directory,
                    &commit,
                    &challenge,
                    wait_seconds,
                    built_images.as_deref(),
                )
                .await
            }
        }
    }
}

fn remote_path(path: &Path) -> Result<&str> {
    path.to_str().context("the SSH path must be valid UTF-8")
}

async fn publish(
    directory: &Path,
    commit: &str,
    challenge: &str,
    seconds: u32,
    built_images: Option<&Path>,
) -> Result<()> {
    let (directory, connection) = publisher::Connection::read(directory)?;
    let url = release_url(&connection.api_origin, connection.event, challenge)?;
    let token = source::secrets::read_secret()?;
    let previews = publisher::PreviewWorkspace::open(&directory).await?;
    let repository = publisher::Connection::mirror(&directory);
    source::fetch_mirror(&repository, &connection.branch)?;
    let tip = ReleaseSource::branch_tip(&repository, &connection.branch)?;
    ensure!(
        tip.eq_ignore_ascii_case(commit),
        "Publish the current mirrored release branch tip."
    );
    let images = build::read_receipt(built_images, &tip, challenge)?;
    let artifact = ComposePreview::load_with_images(&repository, &tip, challenge, &images)?;
    let digest = artifact.digest()?;
    previews.recover().await?;
    run_preview(&artifact, seconds, Some(&previews)).await?;
    source::fetch_mirror(&repository, &connection.branch)?;
    ensure!(
        ReleaseSource::branch_tip(&repository, &connection.branch)? == tip,
        "the release branch changed during the preview. Preview the new tip"
    );
    let response = instance::client()?
        .post(url)
        .bearer_auth(token.expose_secret())
        .json(&serde_json::json!({"source_commit": artifact.source_commit, "artifact_sha256": digest, "built_images": images}))
        .send().await.context("submit the previewed release to the Kitsune API")?;
    print_release(response).await
}

async fn current_release(directory: Option<&Path>, event: Uuid, challenge: &str) -> Result<()> {
    let url = release_url(&platform_origin(directory)?, event, challenge)?;
    let token = source::secrets::read_secret()?;
    let response = instance::client()?
        .get(url)
        .bearer_auth(token.expose_secret())
        .send()
        .await
        .context("read the published release from the Kitsune API")?;
    print_release(response).await
}

pub(crate) async fn import(options: ImportOptions) -> Result<()> {
    let url = format!("{}/challenge-import", options.target.url()?);
    let token = source::secrets::read_secret()?;
    let client = instance::client()?;
    let request = match options.commit {
        None => client.get(url),
        Some(commit) => client
            .post(url)
            .json(&serde_json::json!({"commit": commit, "publish": options.publish})),
    };
    let response = request
        .bearer_auth(token.expose_secret())
        .send()
        .await
        .context("reach the Kitsune Git import API")?;
    print_release(response).await
}

fn release_url(origin: &str, event: Uuid, challenge: &str) -> Result<reqwest::Url> {
    ensure!(
        valid_challenge_id(challenge),
        "provide the lowercase challenge ID from the manifest"
    );
    Ok(reqwest::Url::parse(&format!(
        "{origin}/api/v1/events/{event}/challenge-source/releases/{challenge}"
    ))?)
}
