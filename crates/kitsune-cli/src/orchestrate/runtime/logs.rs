//! Read a bounded log tail from the assigned Compose project.

use std::{collections::VecDeque, path::Path, process::Stdio, time::Duration};

use anyhow::{Context, Result, ensure};
use kitsune_core::instances::RUNTIME_LOG_BYTES;
use secrecy::{ExposeSecret as _, SecretString};
use serde::Deserialize;
use serde_json::json;
use tokio::{
    io::{AsyncBufReadExt as _, AsyncRead, BufReader},
    sync::watch,
};
use uuid::Uuid;

use super::{ComposeEngine, Connection, PreviewStack, checked_response, instance_project, secrets};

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
    let redactions = secrets::mounted_values(&stack.directory)?;
    let mut command = stack
        .command()
        .args(["logs", "--no-color", "--tail", "100"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let stdout = command.stdout.take().context("read Compose stdout")?;
    let stderr = command.stderr.take().context("read Compose stderr")?;
    let snapshot = read_tail(stdout, stderr, &redactions).await?;
    ensure!(
        command.wait().await?.success(),
        "Compose logs are unavailable"
    );
    Ok(snapshot)
}

async fn read_tail(
    stdout: impl AsyncRead + Unpin,
    stderr: impl AsyncRead + Unpin,
    redactions: &[SecretString],
) -> Result<(String, bool)> {
    let mut stdout = LogReader::new(stdout, redactions);
    let mut stderr = LogReader::new(stderr, redactions);
    let mut tail = LogTail::new(RUNTIME_LOG_BYTES);
    while !stdout.eof || !stderr.eof {
        let (line, truncated) = tokio::select! {
            line = stdout.record(), if !stdout.eof => line?,
            line = stderr.record(), if !stderr.eof => line?,
        };
        tail.truncated |= truncated;
        tail.append(line.as_bytes());
    }
    let text = String::from_utf8_lossy(tail.bytes.make_contiguous());
    let cutoff = text.ceil_char_boundary(text.len().saturating_sub(RUNTIME_LOG_BYTES));
    Ok((text[cutoff..].into(), tail.truncated || cutoff > 0))
}

struct LogReader<'a, R> {
    reader: BufReader<R>,
    line: LogTail,
    eof: bool,
    redactions: &'a [SecretString],
}

impl<'a, R: AsyncRead + Unpin> LogReader<'a, R> {
    fn new(reader: R, redactions: &'a [SecretString]) -> Self {
        // Keep enough extra head bytes to recognize a value crossing the display cutoff.
        let overlap = redactions
            .iter()
            .map(|secret| secret.expose_secret().len())
            .max()
            .unwrap_or(0);
        Self {
            reader: BufReader::new(reader),
            line: LogTail::new(RUNTIME_LOG_BYTES + overlap),
            eof: false,
            redactions,
        }
    }

    async fn record(&mut self) -> Result<(String, bool)> {
        // Buffer incomplete records across select! cancellations and read boundaries.
        loop {
            let bytes = self.reader.fill_buf().await?;
            let line_end = bytes.iter().position(|&byte| byte == b'\n');
            let consumed = line_end.map_or(bytes.len(), |end| end + 1);
            self.line.append(&bytes[..consumed]);
            self.reader.consume(consumed);
            self.eof = consumed == 0;
            if self.eof || line_end.is_some() {
                break;
            }
        }
        let text = String::from_utf8_lossy(self.line.bytes.make_contiguous());
        let cutoff = text.ceil_char_boundary(text.len().saturating_sub(RUNTIME_LOG_BYTES));
        let record = redact_tail(&text, cutoff, self.redactions);
        let truncated = self.line.truncated || cutoff > 0;
        self.line.bytes.clear();
        self.line.truncated = false;
        Ok((record, truncated))
    }
}

struct LogTail {
    bytes: VecDeque<u8>,
    capacity: usize,
    truncated: bool,
}

impl LogTail {
    fn new(capacity: usize) -> Self {
        Self {
            bytes: VecDeque::new(),
            capacity,
            truncated: false,
        }
    }

    fn append(&mut self, bytes: &[u8]) {
        let excess = (self.bytes.len() + bytes.len()).saturating_sub(self.capacity);
        let existing = excess.min(self.bytes.len());
        self.truncated |= excess > 0;
        self.bytes.drain(..existing);
        self.bytes.extend(&bytes[excess - existing..]);
    }
}

fn redact_tail(text: &str, cutoff: usize, redactions: &[SecretString]) -> String {
    if redactions.is_empty() || cutoff == text.len() {
        return text[cutoff..].into();
    }
    let mut ends = vec![0; text.len()];
    for secret in redactions {
        for (start, value) in text.match_indices(secret.expose_secret()) {
            let end = start + value.len();
            if end > cutoff {
                let offset = start.max(cutoff);
                ends[offset] = ends[offset].max(end);
            }
        }
    }
    let mut output = String::new();
    let mut cursor = cutoff;
    for (start, end) in ends.into_iter().enumerate().filter(|(_, end)| *end != 0) {
        if start >= cursor {
            output.push_str(&text[cursor..start]);
            output.push_str("[redacted]");
        }
        cursor = cursor.max(end);
    }
    output.push_str(&text[cursor..]);
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn bounds_the_log_tail_after_decoding() {
        let mut bytes = vec![255; RUNTIME_LOG_BYTES * 3];
        bytes.extend_from_slice("last line\n".as_bytes());
        let (output, truncated) = read_tail(&bytes[..], tokio::io::empty(), &[])
            .await
            .unwrap();
        assert!(truncated);
        assert!(output.len() <= RUNTIME_LOG_BYTES);
        assert!(output.ends_with("last line\n"));
    }

    #[tokio::test]
    async fn reads_both_streams() {
        let (output, truncated) = read_tail(&b"stdout\n"[..], &b"stderr\n"[..], &[])
            .await
            .unwrap();
        assert!(!truncated);
        assert!(output.contains("stdout\n"));
        assert!(output.contains("stderr\n"));
    }

    #[tokio::test]
    async fn redacts_protected_values_split_across_stream_reads_and_tail_cutoff() {
        let prefix = "x".repeat(4095);
        let suffix = "y".repeat(RUNTIME_LOG_BYTES - 2);
        let stdout = format!("{prefix}sample-value{suffix}");
        let secrets = [
            SecretString::from("sample-value"),
            SecretString::from("sample"),
        ];
        let (output, _) = read_tail(
            stdout.as_bytes(),
            &b"failure with sample-value\n"[..],
            &secrets,
        )
        .await
        .unwrap();
        assert!(!output.contains("sample-value"));
        let (stderr, _) = read_tail(
            tokio::io::empty(),
            &b"failure with sample-value\n"[..],
            &secrets,
        )
        .await
        .unwrap();
        assert_eq!(stderr, "failure with [redacted]\n");
        let (cutoff, _) = read_tail(stdout.as_bytes(), tokio::io::empty(), &secrets)
            .await
            .unwrap();
        assert!(!cutoff.contains("ue"));
    }
}
