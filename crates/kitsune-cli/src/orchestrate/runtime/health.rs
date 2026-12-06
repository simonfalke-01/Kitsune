//! Recheck the pinned gateway route of each leased Compose workload.

use std::{path::Path, time::Duration};

use anyhow::{Context, Result};
use futures::{StreamExt as _, stream};
use kitsune_orchestrator::release::Readiness;
use secrecy::{ExposeSecret as _, SecretString};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::{sync::watch, time};
use uuid::Uuid;

use super::{
    super::{readiness_client, route_ready},
    ComposeEngine, Connection, PreviewStack, ProviderConnection, checked_response,
    instance_project,
};

#[derive(Deserialize)]
struct Claim {
    lease: Uuid,
    probes: Vec<Probe>,
}

#[derive(Deserialize)]
struct Probe {
    instance_id: Uuid,
    service: String,
    port: u16,
    readiness: Readiness,
}

#[derive(Serialize)]
struct Observation {
    instance_id: Uuid,
    healthy: bool,
}

pub(crate) async fn run(
    client: &reqwest::Client,
    connection: &Connection,
    token: &SecretString,
    workspace: &Path,
    provider: ProviderConnection,
    mut shutdown: watch::Receiver<bool>,
) -> Result<()> {
    let engine = provider.engine;
    let url = format!(
        "{}/api/v1/events/{}/runtime/health",
        connection.api_origin, connection.event
    );
    let readiness = readiness_client()?;
    let mut interval = time::interval(Duration::from_secs(2));
    interval.set_missed_tick_behavior(time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            _ = interval.tick() => (),
            _ = shutdown.wait_for(|requested| *requested) => return Ok(()),
        }
        if !*provider.reachable.borrow() {
            continue;
        }
        let response = client
            .post(&url)
            .bearer_auth(token.expose_secret())
            .json(&json!({"agent": connection.agent_id, "provider": engine}))
            .send()
            .await;
        let Some(response) = observe_response(response).await? else {
            continue;
        };
        if response.status() == reqwest::StatusCode::NO_CONTENT {
            continue;
        }
        let claim: Claim = response
            .json()
            .await
            .context("read the live gateway checks")?;
        let observations = stream::iter(claim.probes)
            .map(|probe| observe(workspace, engine, &readiness, probe))
            .buffer_unordered(8)
            .filter_map(std::future::ready)
            .collect::<Vec<_>>();
        let results = tokio::select! {
            results = observations => results,
            _ = shutdown.wait_for(|requested| *requested) => return Ok(()),
        };
        if results.is_empty() {
            continue;
        }
        let response = client
            .put(&url)
            .bearer_auth(token.expose_secret())
            .json(&json!({"agent": connection.agent_id, "lease": claim.lease, "results": results}))
            .send()
            .await;
        observe_response(response).await?;
    }
}

async fn observe_response(
    response: Result<reqwest::Response, reqwest::Error>,
) -> Result<Option<reqwest::Response>> {
    match response {
        Ok(response)
            if response.status().is_server_error()
                || response.status() == reqwest::StatusCode::TOO_MANY_REQUESTS =>
        {
            Ok(None)
        }
        Ok(response) => checked_response(response).await.map(Some),
        Err(error) => {
            eprintln!("Could not reach Kitsune to check runtime health. {error}");
            Ok(None)
        }
    }
}

async fn observe(
    workspace: &Path,
    engine: ComposeEngine,
    client: &reqwest::Client,
    probe: Probe,
) -> Option<Observation> {
    let project = instance_project(probe.instance_id);
    let stack = PreviewStack {
        directory: workspace.join(&project),
        project,
        program: engine.provider().as_str(),
    };
    let endpoint = time::timeout(
        Duration::from_secs(5),
        stack.gateway(&probe.service, probe.port),
    )
    .await
    .ok()?
    .ok()?;
    let healthy = match endpoint {
        Some(endpoint) => route_ready(client, endpoint, &probe.readiness).await,
        None => false,
    };
    Some(Observation {
        instance_id: probe.instance_id,
        healthy,
    })
}
