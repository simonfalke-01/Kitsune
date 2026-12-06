//! Report live agent availability and read it from either operational host.

use std::{process::Stdio, time::Duration};

use anyhow::{Context, Result, ensure};
use kitsune_core::instances::valid_runtime_agent_name;
use secrecy::{ExposeSecret as _, SecretString};
use serde_json::json;
use tokio::{process::Command, sync::watch, time};
use uuid::Uuid;

use crate::{instance, source};

use super::{ComposeEngine, Connection, EventTarget, checked_response, print_release};

#[derive(Debug, clap::Args)]
pub(crate) struct AgentList {
    #[command(flatten)]
    target: EventTarget,
    /// Cursor from next_before in the previous page.
    #[arg(long)]
    before: Option<Uuid>,
}

pub(crate) async fn list(options: &AgentList) -> Result<()> {
    let url = format!("{}/runtime/agents", options.target.url()?);
    let token = source::secrets::read_secret()?;
    let mut request = instance::client()?
        .get(url)
        .bearer_auth(token.expose_secret());
    if let Some(before) = options.before {
        request = request.query(&[("before", before)]);
    }
    print_release(request.send().await.context("reach the event agents API")?).await
}

pub(crate) fn name(input: &str) -> Result<String> {
    let name = input.trim();
    ensure!(
        valid_runtime_agent_name(name),
        "use an agent name of up to 64 characters without control characters"
    );
    Ok(name.to_owned())
}

pub(super) async fn engine_reachable(engine: ComposeEngine) -> bool {
    time::timeout(
        Duration::from_secs(4),
        Command::new(engine.provider().as_str())
            .arg("info")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .status(),
    )
    .await
    .is_ok_and(|status| status.is_ok_and(|status| status.success()))
}

pub(in crate::orchestrate) async fn heartbeat(
    client: &reqwest::Client,
    connection: &Connection,
    token: &SecretString,
    engine: ComposeEngine,
    provider_available: watch::Sender<bool>,
    mut shutdown: watch::Receiver<bool>,
) -> Result<()> {
    let url = format!(
        "{}/api/v1/events/{}/runtime/agents/{}",
        connection.api_origin, connection.event, connection.agent_id
    );
    let mut interval = time::interval(Duration::from_secs(10));
    interval.set_missed_tick_behavior(time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            _ = interval.tick() => (),
            _ = shutdown.wait_for(|requested| *requested) => return Ok(()),
        }
        let check_in = async {
            let reachable = engine_reachable(engine).await;
            provider_available.send_replace(reachable);
            client.put(&url).bearer_auth(token.expose_secret())
                .json(&json!({"provider":engine,"name":connection.agent_name,"provider_reachable":reachable}))
                .send().await
        };
        let response = tokio::select! {
            response = check_in => response,
            _ = shutdown.wait_for(|requested| *requested) => return Ok(()),
        };
        match response {
            Ok(response)
                if response.status().is_server_error()
                    || response.status() == reqwest::StatusCode::TOO_MANY_REQUESTS =>
            {
                eprintln!(
                    "Kitsune returned {} for the agent check-in. Will retry.",
                    response.status()
                );
            }
            Ok(response) => {
                checked_response(response).await?;
            }
            Err(error) => eprintln!("Could not send the agent check-in. Will retry. {error}"),
        }
    }
}
