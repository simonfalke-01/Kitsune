//! Execute durable Compose operations on an assigned challenge host.

pub(crate) mod agents;
pub(super) mod health;
pub(super) mod logs;

use std::{path::Path, time::Duration};

use anyhow::{Context, Result, ensure};
use kitsune_core::instances::MAX_SHARED_REPLICAS;
use kitsune_orchestrator::release::{ComposePreview, Provider};
use secrecy::{ExposeSecret as _, SecretString};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::watch;
use uuid::Uuid;

use crate::{instance, source};

use super::{
    EventTarget, PreviewStack, checked_response, print_release,
    publisher::{Connection, PublisherOptions},
    secrets,
};

#[derive(Debug, clap::Subcommand)]
pub(crate) enum InstanceCommand {
    /// Request an instance for your scoring identity. Pipe your event API token on stdin.
    Start(InstanceTarget),
    /// Stop your instance. Pipe your event API token on stdin.
    Stop(InstanceTarget),
    /// Read your instance state. Pipe your event API token on stdin.
    Status(InstanceTarget),
    /// Forward a local TCP port to your instance. Pipe your event API token on stdin.
    Connect {
        #[command(flatten)]
        target: InstanceTarget,
        /// Local TCP port. Zero lets the OS assign an unused port.
        #[arg(long, default_value_t = 0)]
        local_port: u16,
    },
}

#[derive(Debug, clap::Subcommand)]
pub(crate) enum ChallengeCommand {
    /// List managed instances. Pipe an event token with instance_manage on stdin.
    Instances {
        #[command(flatten)]
        target: InstanceTarget,
        /// Cursor from next_before in the preceding page.
        #[arg(long)]
        before: Option<Uuid>,
    },
    /// Read challenge activity and event pool capacity. Pipe an event token with instance_manage on stdin.
    Stats(InstanceTarget),
    /// Capture recent workload logs. Pipe an event token with instance_manage on stdin.
    Logs {
        #[command(flatten)]
        target: InstanceTarget,
        /// Managed instance UUID.
        #[arg(long)]
        instance: Uuid,
    },
    /// Start a shared challenge. Pipe an event token with instance_manage on stdin.
    Start(InstanceTarget),
    /// Set the desired size of a shared challenge. Pipe an event token with instance_manage on stdin.
    Replicas {
        #[command(flatten)]
        target: InstanceTarget,
        /// Number of independent shared stacks. Use stop to pause them all.
        #[arg(long, value_parser = clap::value_parser!(i16).range(1..=i64::from(MAX_SHARED_REPLICAS)))]
        count: i16,
    },
    /// Stop a shared challenge or a specific private instance. Pipe an organizer token on stdin.
    Stop {
        #[command(flatten)]
        target: InstanceTarget,
        /// Private instance UUID. Omit to stop the challenge's shared stack.
        #[arg(long)]
        instance: Option<Uuid>,
    },
}

#[derive(Debug, clap::Args)]
pub(crate) struct InstanceTarget {
    #[command(flatten)]
    target: EventTarget,
    /// Challenge UUID in the Kitsune event catalogue.
    #[arg(long)]
    challenge: Uuid,
}

pub(crate) async fn instance(command: InstanceCommand) -> Result<()> {
    let (method, target) = match command {
        InstanceCommand::Start(target) => (reqwest::Method::POST, target),
        InstanceCommand::Stop(target) => (reqwest::Method::DELETE, target),
        InstanceCommand::Status(target) => (reqwest::Method::GET, target),
        InstanceCommand::Connect { target, local_port } => {
            let url = target.url()?;
            let token = source::secrets::read_secret()?;
            return super::relay::connect(&url, local_port, token).await;
        }
    };
    let url = target.url()?;
    let token = source::secrets::read_secret()?;
    let response = instance::client()?
        .request(method, url)
        .bearer_auth(token.expose_secret())
        .send()
        .await
        .context("reach the Kitsune instance API")?;
    if response.status() == reqwest::StatusCode::NO_CONTENT {
        println!("null");
        return Ok(());
    }
    print_release(response).await
}

impl InstanceTarget {
    fn challenge_url(&self) -> Result<String> {
        Ok(format!(
            "{}/challenges/{}",
            self.target.url()?,
            self.challenge
        ))
    }

    fn url(&self) -> Result<String> {
        Ok(format!("{}/instance", self.challenge_url()?))
    }
}

pub(crate) async fn challenge(command: ChallengeCommand) -> Result<()> {
    let client = instance::client()?;
    let request = match command {
        ChallengeCommand::Instances { target, before } => {
            let request = client.get(format!("{}/instances", target.challenge_url()?));
            match before {
                Some(cursor) => request.query(&[("before", cursor)]),
                None => request,
            }
        }
        ChallengeCommand::Stop { target, instance } => {
            let base = target.challenge_url()?;
            match instance {
                Some(instance) => client.delete(format!("{base}/instances/{instance}")),
                None => client.delete(format!("{base}/shared-instance")),
            }
        }
        ChallengeCommand::Start(target) => {
            client.post(format!("{}/shared-instance", target.challenge_url()?))
        }
        ChallengeCommand::Replicas { target, count } => client
            .put(format!("{}/shared-replicas", target.challenge_url()?))
            .json(&json!({"replicas":count})),
        ChallengeCommand::Stats(target) => {
            client.get(format!("{}/runtime-stats", target.challenge_url()?))
        }
        ChallengeCommand::Logs { target, instance } => client
            .post(format!(
                "{}/instances/{instance}/logs",
                target.challenge_url()?
            ))
            .timeout(Duration::from_secs(25)),
    };
    let token = source::secrets::read_secret()?;
    let response = request
        .bearer_auth(token.expose_secret())
        .send()
        .await
        .context("reach the Kitsune organizer runtime API")?;
    if response.status() == reqwest::StatusCode::NO_CONTENT {
        println!("Stop requested");
        return Ok(());
    }
    print_release(response).await
}

#[derive(Clone, Copy, Debug, clap::ValueEnum, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum ComposeEngine {
    Docker,
    Podman,
}

impl ComposeEngine {
    pub(super) const fn provider(self) -> Provider {
        match self {
            Self::Docker => Provider::Docker,
            Self::Podman => Provider::Podman,
        }
    }
}

#[derive(Clone)]
pub(super) struct ProviderConnection {
    pub(super) engine: ComposeEngine,
    pub(super) reachable: watch::Receiver<bool>,
}

#[derive(Deserialize)]
struct Work {
    id: Uuid,
    lease: Uuid,
    state: WorkState,
    artifact: ComposePreview,
    flag: Option<String>,
    shared: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum WorkState {
    Provisioning,
    Stopping,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum Outcome {
    Ready,
    StartupFailed,
    Cleaned,
    Interrupted,
}

pub(super) async fn run(
    client: &reqwest::Client,
    connection: &Connection,
    token: &SecretString,
    workspace: &Path,
    provider: ProviderConnection,
    options: &PublisherOptions,
    mut shutdown: watch::Receiver<bool>,
) -> Result<()> {
    let engine = provider.engine;
    let url = format!(
        "{}/api/v1/events/{}/runtime",
        connection.api_origin, connection.event
    );
    let mut interval = tokio::time::interval(Duration::from_secs(options.poll_seconds));
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    while !*shutdown.borrow() {
        tokio::select! {
            _ = interval.tick() => (),
            _ = shutdown.wait_for(|requested| *requested) => return Ok(()),
        }
        if !*provider.reachable.borrow() {
            continue;
        }
        let response = client
            .post(format!("{url}/claim"))
            .bearer_auth(token.expose_secret())
            .json(&json!({"agent": connection.agent_id,"providers":[engine],"relay_available":connection.relay.is_some()}))
            .send()
            .await;
        let response = match response {
            Ok(response)
                if response.status().is_server_error()
                    || response.status() == reqwest::StatusCode::TOO_MANY_REQUESTS =>
            {
                eprintln!(
                    "Runtime instructions unavailable. HTTP {}",
                    response.status()
                );
                continue;
            }
            Ok(response) => checked_response(response).await?,
            Err(error) => {
                eprintln!("Could not reach the runtime API. Will retry. {error}");
                continue;
            }
        };
        if response.status() == reqwest::StatusCode::NO_CONTENT {
            continue;
        }
        let mut work: Work = response
            .json()
            .await
            .context("read the runtime instruction")?;
        let result = tokio::select! {
            result = operate(&mut work, workspace, engine, options.wait_seconds) => {
                match result {
                    Err(error) if !*provider.reachable.borrow() || !agents::engine_reachable(engine).await => {
                        eprintln!("Instance {} paused until the container engine returns. {error:#}", work.id);
                        Ok(Outcome::Interrupted)
                    }
                    result => result,
                }
            }
            _ = shutdown.wait_for(|requested| *requested) => Ok(Outcome::Interrupted),
        };
        let outcome = match result {
            Ok(outcome) => outcome,
            Err(error) if matches!(work.state, WorkState::Provisioning) => {
                eprintln!("Instance {} could not start. {error:#}", work.id);
                Outcome::StartupFailed
            }
            Err(error) => {
                // Keep the work and its capacity reservation until cleanup succeeds.
                eprintln!("Instance {} could not be cleaned up. {error:#}", work.id);
                continue;
            }
        };
        match client
            .put(format!("{url}/{}", work.id))
            .bearer_auth(token.expose_secret())
            .json(&json!({"agent":connection.agent_id,"lease":work.lease,"outcome":outcome,
                "relay_origin": connection.relay.as_ref().filter(|_| matches!(outcome, Outcome::Ready)).map(|relay| &relay.origin),
                "browser_base": connection.relay.as_ref().filter(|_| work.artifact.browser && matches!(outcome, Outcome::Ready)).and_then(|relay| relay.browser.as_ref().map(|browser| &browser.base))}))
            .send()
            .await
        {
            Ok(response) if response.status() == reqwest::StatusCode::CONFLICT => (),
            Ok(response) if response.status().is_server_error()
                || response.status() == reqwest::StatusCode::TOO_MANY_REQUESTS => {
                    eprintln!("Could not report runtime work for {}. HTTP {}", work.id, response.status());
            }
            Ok(response) => {
                checked_response(response).await?;
            }
            Err(error) => eprintln!("Could not report runtime work for {}. {error}", work.id),
        }
    }
    Ok(())
}

async fn operate(
    work: &mut Work,
    workspace: &Path,
    engine: ComposeEngine,
    wait_seconds: u32,
) -> Result<Outcome> {
    let provider = engine.provider();
    ensure!(
        work.artifact.provider == provider,
        "the instance was assigned to a different provider"
    );
    let project = instance_project(work.id);
    let directory = workspace.join(&project);
    if matches!(work.state, WorkState::Stopping) {
        let stack = if directory.exists() {
            PreviewStack {
                directory,
                project,
                program: provider.as_str(),
            }
        } else {
            PreviewStack::prepare_project(
                workspace,
                project,
                provider.as_str(),
                &work.artifact,
                None,
            )?
        };
        stack.clean().await?;
        return Ok(Outcome::Cleaned);
    }
    if !work.shared {
        let flag = work
            .flag
            .take()
            .context("the runtime instruction lacks its flag")?;
        let service = work.artifact.workload["services"][&work.artifact.service]
            .as_object_mut()
            .context("the pinned workload has no gateway service")?;
        let environment = service
            .entry("environment")
            .or_insert_with(|| json!({}))
            .as_object_mut()
            .context("the pinned environment is not an explicit mapping")?;
        environment.insert("KITSUNE_INSTANCE_FLAG".into(), Value::String(flag));
    }
    let stack = PreviewStack::prepare_project(
        workspace,
        project,
        provider.as_str(),
        &work.artifact,
        Some(secrets::Source {
            directory: workspace,
            definition: &work.artifact,
            stage: secrets::Stage::Runtime,
        }),
    )?;
    stack.verify(&work.artifact, wait_seconds).await?;
    Ok(Outcome::Ready)
}

pub(super) fn instance_project(instance: Uuid) -> String {
    format!("kitsune-instance-{}", instance.simple())
}
