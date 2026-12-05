//! Run disposable previews of pinned challenge releases.

mod bandwidth;
pub(crate) mod build;
pub(crate) mod pools;
pub(crate) mod publisher;
mod relay;
pub(crate) mod runtime;
pub(crate) mod secrets;
pub(crate) mod service;

use std::{
    net::{Ipv4Addr, SocketAddr},
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::{Context, Result, bail, ensure};
use kitsune_orchestrator::release::{ComposePreview, Provider, Readiness, ReleaseSource};
use secrecy::ExposeSecret as _;
use tokio::{net::TcpStream, process::Command, time};
use uuid::Uuid;

use crate::{config, instance, source};

fn platform_origin(directory: Option<&Path>) -> Result<String> {
    let target = directory.unwrap_or_else(|| Path::new("."));
    if let Some(connection) = publisher::Connection::configured(target)? {
        return config::api_origin(&connection.api_origin);
    }
    if directory.is_some()
        || target.join("kit.toml").try_exists()? && target.join("compose.yaml").try_exists()?
    {
        return config::api_origin(&instance::public_origin(target)?);
    }
    config::default_origin()?.context("no platform URL found. Run kit config set-origin <url>")
}

#[derive(Debug, clap::Args)]
pub(crate) struct EventTarget {
    /// Use the platform URL saved in a specific platform or challenge host directory.
    #[arg(long)]
    directory: Option<PathBuf>,
    /// Kitsune event UUID.
    #[arg(long)]
    event: Uuid,
}

impl EventTarget {
    fn url(&self) -> Result<String> {
        let origin = platform_origin(self.directory.as_deref())?;
        Ok(format!("{origin}/api/v1/events/{}", self.event))
    }
}

pub(crate) async fn preview(
    repository: &Path,
    commit: &str,
    challenge: &str,
    seconds: u32,
    built_images: Option<&Path>,
    directory: Option<&Path>,
) -> Result<()> {
    let images = build::read_receipt(built_images, commit, challenge)?;
    let definition = ComposePreview::load_with_images(repository, commit, challenge, &images)?;
    if let Some(directory) = directory {
        let (directory, _) = publisher::Connection::read(directory)?;
        let _lock = publisher::lock(&directory)?;
        publisher::recover_previews(&directory).await?;
        run_preview(&definition, seconds, &directory).await?;
    } else {
        ensure!(
            definition.secrets.is_empty(),
            "Use --directory to select the publisher holding this challenge's preview secrets."
        );
        run_preview(&definition, seconds, &std::env::temp_dir()).await?;
    }
    println!("Preview passed for {challenge} at {commit}. The temporary stack has been removed.");
    Ok(())
}

pub(crate) async fn publish(
    directory: &Path,
    commit: &str,
    challenge: &str,
    seconds: u32,
    built_images: Option<&Path>,
) -> Result<()> {
    let (directory, connection) = publisher::Connection::read(directory)?;
    let url = release_url(&connection.api_origin, connection.event, challenge)?;
    let token = source::secrets::read_secret()?;
    let _lock = publisher::lock(&directory)?;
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
    publisher::recover_previews(&directory).await?;
    run_preview(&artifact, seconds, &directory).await?;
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

pub(crate) async fn current_release(
    directory: Option<&Path>,
    event: Uuid,
    challenge: &str,
) -> Result<()> {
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

pub(crate) async fn import(
    directory: Option<&Path>,
    event: Uuid,
    commit: Option<&str>,
    publish: bool,
) -> Result<()> {
    let origin = platform_origin(directory)?;
    let url = format!("{origin}/api/v1/events/{event}/challenge-import");
    let token = source::secrets::read_secret()?;
    let client = instance::client()?;
    let request = match commit {
        None => client.get(url),
        Some(commit) => client
            .post(url)
            .json(&serde_json::json!({"commit": commit, "publish": publish})),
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
        !challenge.is_empty()
            && challenge.len() <= 63
            && challenge
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-'),
        "provide the lowercase challenge ID from the manifest"
    );
    Ok(reqwest::Url::parse(&format!(
        "{origin}/api/v1/events/{event}/challenge-source/releases/{challenge}"
    ))?)
}

async fn print_release(response: reqwest::Response) -> Result<()> {
    let response = checked_response(response).await?;
    let result: serde_json::Value = response.json().await.context("read the release response")?;
    println!("{}", serde_json::to_string_pretty(&result)?);
    Ok(())
}

async fn checked_response(response: reqwest::Response) -> Result<reqwest::Response> {
    if !response.status().is_success() {
        let status = response.status();
        let error: serde_json::Value = response.json().await.unwrap_or_default();
        let detail = error["message"]
            .as_str()
            .unwrap_or("Check the token and instance readiness.");
        bail!("Kitsune returned HTTP {status}. {detail}");
    }
    Ok(response)
}

async fn run_preview(definition: &ComposePreview, seconds: u32, directory: &Path) -> Result<()> {
    let stack = PreviewStack::prepare(definition, directory)?;
    let result = tokio::select! {
        result = stack.verify(definition, seconds) => result,
        signal = tokio::signal::ctrl_c() => signal.context("wait for interrupt").and_then(|()| Err(anyhow::anyhow!("preview interrupted"))),
    };
    stack.clean().await?;
    result
}

struct PreviewStack {
    directory: PathBuf,
    project: String,
    program: &'static str,
}

impl PreviewStack {
    fn prepare(definition: &ComposePreview, root: &Path) -> Result<Self> {
        let program = match definition.provider {
            Provider::Docker => "docker",
            Provider::Podman => "podman",
            _ => bail!("preview requires a Compose provider"),
        };
        let project = format!("kitsune-preview-{}", Uuid::new_v4().simple());
        Self::prepare_project(
            root,
            project,
            program,
            definition,
            Some(secrets::Stage::Preview),
        )
    }

    fn prepare_project(
        root: &Path,
        project: String,
        program: &'static str,
        definition: &ComposePreview,
        stage: Option<secrets::Stage>,
    ) -> Result<Self> {
        let directory = root.join(&project);
        let encoded = serde_json::to_vec(&definition.workload)?;
        if directory.exists() {
            ensure!(
                std::fs::read(directory.join("compose.json"))? == encoded
                    && std::fs::read_to_string(directory.join("engine"))? == program,
                "the existing Compose project differs from its assigned workload"
            );
            return Ok(Self {
                directory,
                project,
                program,
            });
        }
        let staging = root.join(format!(".compose-{}", Uuid::new_v4().simple()));
        instance::create_private_directory(&staging)
            .context("create an isolated Compose directory")?;
        let prepared = (|| -> Result<()> {
            std::fs::write(staging.join("compose.json"), encoded)?;
            std::fs::write(staging.join(".env"), "")?;
            std::fs::write(staging.join("engine"), program)?;
            if let Some(stage) = stage {
                secrets::Source {
                    directory: root,
                    definition,
                    stage,
                }
                .snapshot(&staging)?;
            }
            std::fs::rename(&staging, &directory)?;
            Ok(())
        })();
        if let Err(error) = prepared {
            let _ = std::fs::remove_dir_all(&staging);
            return Err(error).context("write the isolated Compose definition");
        }
        Ok(Self {
            directory,
            project,
            program,
        })
    }

    fn command(&self) -> Command {
        let mut command = Command::new(self.program);
        command.current_dir(&self.directory).kill_on_drop(true);
        for (key, _) in std::env::vars_os() {
            if key.to_string_lossy().starts_with("COMPOSE_") {
                command.env_remove(key);
            }
        }
        command.args([
            "compose",
            "--project-name",
            &self.project,
            "--file",
            "compose.json",
            "--env-file",
            ".env",
        ]);
        command
    }

    async fn verify(&self, definition: &ComposePreview, seconds: u32) -> Result<()> {
        time::timeout(Duration::from_secs(u64::from(seconds)), async {
            let status = self
                .command()
                .args([
                    "up",
                    "--detach",
                    "--no-build",
                    "--wait",
                    "--wait-timeout",
                    &seconds.to_string(),
                ])
                .status()
                .await
                .with_context(|| format!("start {} Compose", self.program))?;
            ensure!(status.success(), "Compose preview did not start ({status})");
            let endpoint = self.endpoint(&definition.service, definition.port).await?;
            wait_for_route(endpoint, &definition.readiness).await
        })
        .await
        .context("preview readiness timed out")?
    }

    async fn endpoint(&self, service: &str, port: u16) -> Result<SocketAddr> {
        self.gateway(service, port)
            .await?
            .context("the declared gateway has no project network address")
    }

    async fn gateway(&self, service: &str, port: u16) -> Result<Option<SocketAddr>> {
        let output = self
            .command()
            .args(["ps", "--quiet", "--", service])
            .output()
            .await?;
        ensure!(
            output.status.success(),
            "Compose could not list the gateway"
        );
        let container = std::str::from_utf8(&output.stdout)?.trim();
        if container.is_empty() {
            return Ok(None);
        }
        ensure!(
            (12..=64).contains(&container.len())
                && container.bytes().all(|byte| byte.is_ascii_hexdigit()),
            "Compose did not identify the declared gateway"
        );
        let output = Command::new(self.program)
            .kill_on_drop(true)
            .args([
                "inspect",
                "--format",
                "{{json .NetworkSettings.Networks}}",
                container,
            ])
            .output()
            .await
            .context("inspect the preview service network")?;
        ensure!(
            output.status.success(),
            "could not inspect the preview service network"
        );
        let networks: serde_json::Value = serde_json::from_slice(&output.stdout)?;
        let network = format!("{}_default", self.project);
        let Some(address) = networks[network]["IPAddress"]
            .as_str()
            .filter(|address| !address.is_empty())
        else {
            return Ok(None);
        };
        let address: Ipv4Addr = address.parse().context("parse the gateway address")?;
        ensure!(
            address.is_private(),
            "the gateway did not receive a private address"
        );
        Ok(Some(SocketAddr::from((address, port))))
    }

    async fn down(&self) -> Result<()> {
        let status = time::timeout(
            Duration::from_secs(30),
            self.command()
                .args(["down", "--volumes", "--remove-orphans", "--timeout", "5"])
                .status(),
        )
        .await
        .context("Compose preview cleanup timed out")?
        .with_context(|| format!("clean up {} Compose preview", self.program))?;
        ensure!(
            status.success(),
            "Compose preview cleanup did not complete ({status})"
        );
        Ok(())
    }

    async fn clean(&self) -> Result<()> {
        self.down().await.with_context(|| {
            format!(
                "preview files retained at {} for cleanup",
                self.directory.display()
            )
        })?;
        tokio::fs::remove_dir_all(&self.directory)
            .await
            .context("remove preview files")?;
        Ok(())
    }
}

async fn wait_for_route(endpoint: SocketAddr, readiness: &Readiness) -> Result<()> {
    let client = readiness_client()?;
    while !route_ready(&client, endpoint, readiness).await {
        time::sleep(Duration::from_millis(250)).await;
    }
    Ok(())
}

fn readiness_client() -> Result<reqwest::Client> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(2))
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .build()?;
    Ok(client)
}

async fn route_ready(
    client: &reqwest::Client,
    endpoint: SocketAddr,
    readiness: &Readiness,
) -> bool {
    match readiness {
        Readiness::Tcp {} => time::timeout(Duration::from_secs(2), TcpStream::connect(endpoint))
            .await
            .is_ok_and(|result| result.is_ok()),
        Readiness::Http { path } => client
            .get(format!("http://{endpoint}{path}"))
            .send()
            .await
            .is_ok_and(|response| response.status().is_success()),
    }
}
