//! Resolve a running Compose gateway over the local Docker Engine socket.

use std::{
    collections::BTreeMap,
    net::{Ipv4Addr, SocketAddr},
    path::Path,
};

use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::json;
use tokio::{process::Command, time};

use super::CONNECT_TIMEOUT;

const PROJECT: &str = "com.docker.compose.project";
const SERVICE: &str = "com.docker.compose.service";
const ONE_OFF: &str = "com.docker.compose.oneoff";

pub(super) struct GatewayLookup(reqwest::Client);

impl GatewayLookup {
    pub(super) async fn discover() -> Option<Self> {
        // Resolve the exact context used by Docker Compose, including a rootless
        // socket or DOCKER_HOST override. Remote contexts keep using the CLI.
        let context = Command::new("docker")
            .args([
                "context",
                "inspect",
                "--format",
                "{{ (index .Endpoints \"docker\").Host }}",
            ])
            .kill_on_drop(true)
            .output();
        let output = time::timeout(CONNECT_TIMEOUT, context).await.ok()?.ok()?;
        if !output.status.success() {
            return None;
        }
        let origin = std::str::from_utf8(&output.stdout).ok()?.trim();
        let path = Path::new(origin.strip_prefix("unix://")?);
        if !path.is_absolute() {
            return None;
        }
        reqwest::Client::builder()
            .unix_socket(path.to_path_buf())
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .ok()
            .map(Self)
    }

    /// The engine filters running containers by the two Compose labels. Verify
    /// the selected container and its project-local network in the same reply.
    /// Resolve each connection anew because Docker can reuse addresses.
    pub(super) async fn address(
        &self,
        project: &str,
        service: &str,
        port: u16,
    ) -> Result<SocketAddr> {
        let filters =
            json!({"label":[format!("{PROJECT}={project}"), format!("{SERVICE}={service}")]});
        let containers = self
            .0
            .get("http://localhost/containers/json")
            .query(&[("filters", filters.to_string())])
            .send()
            .await
            .context("query the Docker gateway containers")?
            .error_for_status()?
            .json::<Vec<Container>>()
            .await
            .context("read Docker gateway containers")?;
        gateway_address(&containers, project, service, port)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Container {
    labels: BTreeMap<String, String>,
    state: String,
    network_settings: NetworkSettings,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct NetworkSettings {
    networks: BTreeMap<String, Endpoint>,
}

#[derive(Deserialize)]
struct Endpoint {
    #[serde(rename = "IPAddress")]
    address: String,
}

fn gateway_address(
    containers: &[Container],
    project: &str,
    service: &str,
    port: u16,
) -> Result<SocketAddr> {
    let mut matching = containers.iter().filter(|entry| {
        entry.state == "running"
            && entry
                .labels
                .get(PROJECT)
                .is_some_and(|value| value == project)
            && entry
                .labels
                .get(SERVICE)
                .is_some_and(|value| value == service)
            && entry
                .labels
                .get(ONE_OFF)
                .is_some_and(|value| value.eq_ignore_ascii_case("false"))
    });
    let container = matching
        .next()
        .context("the declared Docker gateway is not running")?;
    ensure!(
        matching.next().is_none(),
        "more than one Docker gateway matches this service"
    );
    let network = format!("{project}_default");
    let endpoint = container
        .network_settings
        .networks
        .get(&network)
        .context("the declared Docker gateway has no project network address")?;
    let address = endpoint
        .address
        .parse::<Ipv4Addr>()
        .context("parse the Docker gateway address")?;
    ensure!(
        address.is_private(),
        "the Docker gateway did not receive a private address"
    );
    Ok(SocketAddr::from((address, port)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn container(
        project: &str,
        service: &str,
        network: &str,
        address: &str,
        one_off: &str,
    ) -> Container {
        serde_json::from_value(json!({
            "Labels":{(PROJECT):project,(SERVICE):service,(ONE_OFF):one_off},
            "State":"running",
            "NetworkSettings":{"Networks":{(network):{"IPAddress":address}}}
        }))
        .unwrap()
    }

    #[test]
    fn selects_only_the_single_running_service_on_its_project_network() {
        let other = container(
            "other",
            "gateway",
            "challenge_default",
            "172.22.0.11",
            "False",
        );
        let one_off = container(
            "challenge",
            "gateway",
            "challenge_default",
            "172.22.0.12",
            "True",
        );
        let worker = container(
            "challenge",
            "worker",
            "challenge_default",
            "172.22.0.13",
            "False",
        );
        let gateway = || {
            container(
                "challenge",
                "gateway",
                "challenge_default",
                "172.22.0.14",
                "False",
            )
        };
        let address = gateway_address(
            &[other, one_off, worker, gateway()],
            "challenge",
            "gateway",
            8080,
        )
        .unwrap();
        assert_eq!(address, "172.22.0.14:8080".parse::<SocketAddr>().unwrap());

        let foreign = container(
            "challenge",
            "gateway",
            "other_default",
            "172.22.0.14",
            "False",
        );
        let public = container(
            "challenge",
            "gateway",
            "challenge_default",
            "192.0.2.14",
            "False",
        );
        assert!(gateway_address(&[foreign], "challenge", "gateway", 8080).is_err());
        assert!(gateway_address(&[public], "challenge", "gateway", 8080).is_err());
        assert!(gateway_address(&[gateway(), gateway()], "challenge", "gateway", 8080).is_err());
    }
}
