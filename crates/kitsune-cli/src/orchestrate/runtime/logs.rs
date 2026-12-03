//! Read a bounded log tail from the assigned Compose project.

use std::{collections::VecDeque, path::Path, process::Stdio, time::Duration};

use anyhow::{Context, Result, ensure};
use kitsune_core::instances::RUNTIME_LOG_BYTES;
use secrecy::{ExposeSecret as _, SecretString};
use serde::Deserialize;
use serde_json::json;
use tokio::{
    io::{AsyncRead, AsyncReadExt},
    sync::watch,
};
use uuid::Uuid;

use super::{ComposeEngine, Connection, PreviewStack, checked_response, instance_project};

#[derive(Deserialize)]
struct Claim {
    id: Uuid,
    instance_id: Uuid,
    lease: Uuid,
}

pub(crate) async fn run(
    client: &reqwest::Client,
    connection: &Connection,
    token: &SecretString,
    workspace: &Path,
    engine: ComposeEngine,
    mut shutdown: watch::Receiver<bool>,
) -> Result<()> {
    let url = format!(
        "{}/api/v1/events/{}/runtime/logs",
        connection.api_origin, connection.event
    );
    let mut interval = tokio::time::interval(Duration::from_secs(2));
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            _ = interval.tick() => (),
            _ = shutdown.wait_for(|requested| *requested) => return Ok(()),
        }
        let response = client
            .post(format!("{url}/claim"))
            .bearer_auth(token.expose_secret())
            .json(&json!({"agent": connection.agent_id, "provider": engine}))
            .send()
            .await;
        let response = match response {
            Ok(response) if response.status().is_server_error() => continue,
            Ok(response) => checked_response(response).await?,
            Err(error) => {
                tracing_failure("claim", &error);
                continue;
            }
        };
        if response.status() == reqwest::StatusCode::NO_CONTENT {
            continue;
        }
        let claim: Claim = response.json().await.context("read the log instruction")?;
        let capture = tokio::select! {
            result = tokio::time::timeout(Duration::from_secs(5), capture(workspace, engine, claim.instance_id)) => result,
            _ = shutdown.wait_for(|requested| *requested) => return Ok(()),
        };
        let (output, truncated) = match capture {
            Ok(Ok((output, truncated))) => (Some(output), truncated),
            _ => (None, false),
        };
        let response = client
            .put(format!("{url}/{}", claim.id))
            .bearer_auth(token.expose_secret())
            .json(
                &json!({"agent": connection.agent_id, "instance_id": claim.instance_id,
                "lease": claim.lease, "output": output, "truncated": truncated}),
            )
            .send()
            .await;
        match response {
            Ok(response)
                if response.status().is_server_error()
                    || response.status() == reqwest::StatusCode::CONFLICT => {}
            Ok(response) => {
                checked_response(response).await?;
            }
            Err(error) => tracing_failure("report", &error),
        }
    }
}

fn tracing_failure(operation: &str, error: &reqwest::Error) {
    eprintln!("Could not {operation} a routine log request. Will retry. {error}");
}

async fn capture(
    workspace: &Path,
    engine: ComposeEngine,
    instance: Uuid,
) -> Result<(String, bool)> {
    let project = instance_project(instance);
    let stack = PreviewStack {
        directory: workspace.join(&project),
        project,
        program: engine.provider().as_str(),
    };
    let mut command = stack
        .command()
        .args(["logs", "--no-color", "--tail", "100"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let stdout = command.stdout.take().context("read Compose stdout")?;
    let stderr = command.stderr.take().context("read Compose stderr")?;
    let snapshot = read_tail(stdout, stderr).await?;
    ensure!(
        command.wait().await?.success(),
        "Compose logs are unavailable"
    );
    Ok(snapshot)
}

async fn read_tail(
    mut stdout: impl AsyncRead + Unpin,
    mut stderr: impl AsyncRead + Unpin,
) -> Result<(String, bool)> {
    let mut tail = VecDeque::with_capacity(RUNTIME_LOG_BYTES);
    let mut stdout_buffer = [0; 4096];
    let mut stderr_buffer = [0; 4096];
    let mut stdout_open = true;
    let mut stderr_open = true;
    let mut truncated = false;
    while stdout_open || stderr_open {
        let chunk = tokio::select! {
            read = stdout.read(&mut stdout_buffer), if stdout_open => {
                let read = read?;
                stdout_open = read > 0;
                &stdout_buffer[..read]
            }
            read = stderr.read(&mut stderr_buffer), if stderr_open => {
                let read = read?;
                stderr_open = read > 0;
                &stderr_buffer[..read]
            }
        };
        let drop_bytes = (tail.len() + chunk.len()).saturating_sub(RUNTIME_LOG_BYTES);
        truncated |= drop_bytes > 0;
        tail.drain(..drop_bytes);
        tail.extend(chunk);
    }
    let text = String::from_utf8_lossy(tail.make_contiguous());
    let excess = text.len().saturating_sub(RUNTIME_LOG_BYTES);
    Ok((
        text[text.ceil_char_boundary(excess)..].to_owned(),
        truncated || excess > 0,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn bounds_the_log_tail_after_decoding() {
        let mut bytes = vec![255; RUNTIME_LOG_BYTES * 3];
        bytes.extend_from_slice("last line\n".as_bytes());
        let (output, truncated) = read_tail(&bytes[..], tokio::io::empty()).await.unwrap();
        assert!(truncated);
        assert!(output.len() <= RUNTIME_LOG_BYTES);
        assert!(output.ends_with("last line\n"));
    }

    #[tokio::test]
    async fn reads_both_streams() {
        let (output, truncated) = read_tail(&b"stdout\n"[..], &b"stderr\n"[..]).await.unwrap();
        assert!(!truncated);
        assert!(output.contains("stdout\n"));
        assert!(output.contains("stderr\n"));
    }
}
