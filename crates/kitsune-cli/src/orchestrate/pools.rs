//! Configure live event pool limits through the platform API.

use anyhow::{Context, Result};
use kitsune_core::instances::RuntimePoolLimits;
use reqwest::{Method, Url};
use secrecy::ExposeSecret as _;

use crate::{instance, source};

use super::{EventTarget, print_release};

#[derive(Debug, clap::Subcommand)]
pub(crate) enum PoolCommand {
    /// Show the operator ceilings saved for a published pool.
    Limits(PoolTarget),
    /// Set live ceilings on occupied slots and queued requests.
    Set {
        #[command(flatten)]
        target: PoolTarget,
        /// Maximum occupied slots. Zero pauses allocation.
        #[arg(long)]
        max_active: u32,
        /// Maximum backlog beyond free slots. Zero disables the backlog.
        #[arg(long)]
        max_queued: u32,
        /// Override the number of unassigned standbys. Zero disables warming.
        #[arg(long)]
        warm_capacity: Option<u32>,
    },
    /// Clear the operator ceilings and restore the pinned release limits.
    Reset(PoolTarget),
}

#[derive(Debug, clap::Args)]
pub(crate) struct PoolTarget {
    #[command(flatten)]
    target: EventTarget,
    /// Pool ID from the event's Git manifest.
    #[arg(long)]
    pool: String,
}

pub(crate) async fn run(command: PoolCommand) -> Result<()> {
    let (method, target, limits) = match command {
        PoolCommand::Limits(target) => (Method::GET, target, None),
        PoolCommand::Set {
            target,
            max_active,
            max_queued,
            warm_capacity,
        } => (
            Method::PUT,
            target,
            Some(RuntimePoolLimits {
                max_active,
                max_queued,
                warm_capacity,
            }),
        ),
        PoolCommand::Reset(target) => (Method::DELETE, target, None),
    };
    let mut url = Url::parse(&format!("{}/runtime/pools", target.target.url()?))?;
    url.path_segments_mut()
        .map_err(|()| anyhow::anyhow!("the platform URL cannot contain an API path"))?
        .push(&target.pool);
    let token = source::secrets::read_secret()?;
    let request = instance::client()?
        .request(method, url)
        .bearer_auth(token.expose_secret());
    let request = if let Some(limits) = limits {
        request.json(&limits)
    } else {
        request
    };
    let response = request
        .send()
        .await
        .context("reach the Kitsune runtime pools API")?;
    print_release(response).await
}
