//! Event setup and lifecycle through the organization API.

use std::path::PathBuf;

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use secrecy::ExposeSecret as _;
use serde::Serialize;
use serde_json::json;

use crate::{instance, source::secrets::read_secret};

use super::{EventTarget, platform_origin, print_json};

#[derive(Debug, clap::Subcommand)]
pub(crate) enum Command {
    /// Create a draft event. Pipe an organization-wide token with event_manage on stdin.
    Create(CreateOptions),
    /// List the organization's events. Pipe an organization-wide token with event_read on stdin.
    List {
        /// Use the platform URL saved in this Kitsune directory.
        #[arg(long)]
        directory: Option<PathBuf>,
    },
    /// Change the event lifecycle. Pipe a token with event_manage on stdin.
    State {
        #[command(flatten)]
        target: EventTarget,
        /// Requested lifecycle state.
        #[arg(long, value_enum)]
        state: State,
    },
}

#[derive(Debug, clap::Args)]
pub(crate) struct CreateOptions {
    /// Use the platform URL saved in this Kitsune directory.
    #[arg(long)]
    directory: Option<PathBuf>,
    /// Event display name.
    #[arg(long)]
    name: String,
    /// URL-safe event slug.
    #[arg(long)]
    slug: String,
    /// Markdown event overview.
    #[arg(long, default_value = "")]
    description: String,
    /// Who owns scores and instances.
    #[arg(long, value_enum, default_value = "individual")]
    participation: Participation,
    /// Game mode. Repeat to enable additional modes.
    #[arg(long = "mode", value_enum, default_value = "jeopardy")]
    modes: Vec<Mode>,
    /// Earliest play time, as an RFC 3339 timestamp.
    #[arg(long)]
    starts_at: Option<DateTime<Utc>>,
    /// Closing time, as an RFC 3339 timestamp.
    #[arg(long)]
    ends_at: Option<DateTime<Utc>>,
    /// Maximum players per team.
    #[arg(long)]
    team_size_limit: Option<u16>,
}

#[derive(Clone, Copy, Debug, clap::ValueEnum, Serialize)]
#[serde(rename_all = "snake_case")]
enum Participation {
    Individual,
    Team,
    Hybrid,
}

#[derive(Clone, Copy, Debug, clap::ValueEnum, Serialize)]
#[serde(rename_all = "snake_case")]
enum Mode {
    Jeopardy,
    Koth,
    AttackDefense,
    Workshop,
}

#[derive(Clone, Copy, Debug, clap::ValueEnum, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum State {
    Draft,
    Scheduled,
    Live,
    Paused,
    Ended,
    Archived,
}

pub(crate) async fn run(command: Command) -> Result<()> {
    let client = instance::client()?;
    let request = match command {
        Command::Create(options) => client
            .post(format!(
                "{}/api/v1/events",
                platform_origin(options.directory.as_deref())?
            ))
            .json(&json!({
                "name": options.name,
                "slug": options.slug,
                "description": options.description,
                "state": State::Draft,
                "participation": options.participation,
                "modes": options.modes,
                "starts_at": options.starts_at,
                "ends_at": options.ends_at,
                "team_size_limit": options.team_size_limit,
            })),
        Command::List { directory } => client.get(format!(
            "{}/api/v1/events",
            platform_origin(directory.as_deref())?
        )),
        Command::State { target, state } => client
            .patch(format!("{}/state", target.url()?))
            .json(&json!({"state": state})),
    };
    let token = read_secret()?;
    let response = request
        .bearer_auth(token.expose_secret())
        .send()
        .await
        .context("reach the Kitsune event API")?;
    print_json(response).await
}
