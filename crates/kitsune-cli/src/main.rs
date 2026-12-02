//! `kit` operator command.

mod admin;
mod database;
mod instance;
mod seed;
mod source;

use std::{num::NonZeroU16, path::PathBuf};

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use kitsune_db::{MIGRATOR, PostgresStore};
use kitsune_orchestrator::release::ReleaseSource;
use uuid::Uuid;

#[derive(Debug, Parser)]
#[command(name = "kit", version, about = "Operate a Kitsune CTF platform")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Create an instance directory with configuration and deployment files.
    Init {
        /// New directory for this Kitsune instance.
        directory: PathBuf,
        /// Kitsune API release image name, tag or digest.
        #[arg(long, env = "KITSUNE_API_IMAGE")]
        api_image: Option<String>,
        /// Matching Kitsune web release image built for http://api:3001.
        #[arg(long, env = "KITSUNE_WEB_IMAGE")]
        web_image: Option<String>,
        /// Create the instance files without pulling the images first.
        #[arg(long)]
        skip_pull: bool,
        /// Local HTTP port for the web app.
        #[arg(long, default_value_t = NonZeroU16::new(3000).unwrap())]
        port: NonZeroU16,
        /// Public HTTPS origin when the host manages its own reverse proxy.
        #[arg(long)]
        public_origin: Option<String>,
    },
    /// Start a configured Kitsune instance and wait for readiness.
    Up {
        /// Directory created by kit init.
        #[arg(long, default_value = ".")]
        directory: PathBuf,
        /// Seconds to wait for the services.
        #[arg(long, default_value_t = 120, value_parser = clap::value_parser!(u32).range(1..))]
        wait_seconds: u32,
    },
    /// Verify a local instance and check whether first-run setup is needed.
    Doctor {
        /// Directory created by kit init.
        #[arg(long, default_value = ".")]
        directory: PathBuf,
    },
    /// Manage the Kitsune administrator.
    Admin {
        #[command(subcommand)]
        command: AdminCommand,
    },
    /// Print build and schema versions.
    Version,
    /// Apply the embedded PostgreSQL schema migrations.
    Migrate,
    /// Write the code-generated OpenAPI 3.1 document.
    #[command(hide = true)]
    Openapi {
        /// Destination JSON path.
        #[arg(long, default_value = "web/openapi.json")]
        output: PathBuf,
    },
    /// Seed the local development database with the deterministic Foxden dataset.
    ///
    /// LOCAL DEVELOPMENT ONLY: every seeded account uses the fixed dev password
    /// "correct-horse-battery". Safe to run repeatedly — existing rows are
    /// detected and updated in place, and the seed event's solve ledger is
    /// replayed only when it no longer matches the deterministic solve plan.
    Seed,
    /// Work with declarative challenge sources.
    Challenge {
        #[command(subcommand)]
        command: ChallengeCommand,
    },
}

#[derive(Debug, Subcommand)]
enum AdminCommand {
    /// Create the first administrator using a password piped on standard input.
    Create {
        /// Directory created by kit init.
        #[arg(long, default_value = ".")]
        directory: PathBuf,
        #[arg(long)]
        organization_name: String,
        #[arg(long)]
        organization_slug: String,
        #[arg(long)]
        display_name: String,
        #[arg(long)]
        email: String,
    },
}

#[derive(Debug, Subcommand)]
enum ChallengeCommand {
    /// Configure and check an event's Git source.
    Source {
        #[command(subcommand)]
        command: SourceCommand,
    },
    /// Validate the event and challenge declarations at an exact Git commit.
    Validate {
        /// Local Git checkout or bare repository.
        #[arg(long, default_value = ".")]
        repository: PathBuf,
        /// Full Git commit object ID.
        #[arg(long, required_unless_present = "branch", conflicts_with = "branch")]
        commit: Option<String>,
        /// Local branch to resolve once to its full commit object ID.
        #[arg(long)]
        branch: Option<String>,
        /// Previously validated commit to compare with this revision.
        #[arg(long)]
        previous_commit: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
enum SourceCommand {
    /// Copy a local Git repository into the instance and configure its release branch.
    Link {
        #[arg(long, default_value = ".")]
        directory: PathBuf,
        #[arg(long)]
        event: Uuid,
        #[arg(long)]
        repository: PathBuf,
        #[arg(long)]
        branch: String,
    },
    /// Fetch the configured release branch from the local source repository.
    Refresh {
        #[arg(long, default_value = ".")]
        directory: PathBuf,
        #[arg(long)]
        event: Uuid,
    },
    /// Validate the mirrored release branch and print its pinned commit.
    Check {
        #[arg(long, default_value = ".")]
        directory: PathBuf,
        #[arg(long)]
        event: Uuid,
    },
}

#[tokio::main]
async fn main() -> Result<()> {
    match Cli::parse().command {
        Command::Init {
            directory,
            api_image,
            web_image,
            skip_pull,
            port,
            public_origin,
        } => {
            let api_image = api_image
                .as_deref()
                .or(option_env!("KIT_BUILD_API_IMAGE"))
                .context(
                    "no API release image embedded. Supply --api-image or KITSUNE_API_IMAGE.",
                )?;
            let web_image = web_image
                .as_deref()
                .or(option_env!("KIT_BUILD_WEB_IMAGE"))
                .context(
                    "no web release image embedded. Supply --web-image or KITSUNE_WEB_IMAGE.",
                )?;
            instance::init(
                &directory,
                api_image,
                web_image,
                port,
                public_origin.as_deref(),
                skip_pull,
            )?;
        }
        Command::Up {
            directory,
            wait_seconds,
        } => instance::up(&directory, wait_seconds)?,
        Command::Doctor { directory } => instance::doctor(&directory).await?,
        Command::Admin {
            command:
                AdminCommand::Create {
                    directory,
                    organization_name,
                    organization_slug,
                    display_name,
                    email,
                },
        } => {
            admin::create(
                &directory,
                &organization_name,
                &organization_slug,
                &display_name,
                &email,
            )
            .await?;
        }
        Command::Version => {
            println!(
                "kit {} (OpenAPI 3.1, schema {})",
                env!("CARGO_PKG_VERSION"),
                schema_version()
            );
        }
        Command::Migrate => {
            let store = PostgresStore::connect(&database::resolve_database_url()?, 1)
                .await
                .context("connect to the migration database")?;
            store
                .migrate()
                .await
                .context("apply PostgreSQL migrations")?;
            println!(
                "Database schema is current at migration {}.",
                schema_version()
            );
        }
        Command::Openapi { output } => {
            let body = serde_json::to_vec_pretty(&kitsune_api::openapi_json())
                .context("serialize OpenAPI")?;
            if let Some(parent) = output.parent() {
                std::fs::create_dir_all(parent).context("create OpenAPI directory")?;
            }
            std::fs::write(&output, body).with_context(|| format!("write {}", output.display()))?;
            println!("wrote {}", output.display());
        }
        Command::Seed => seed::run().await?,
        Command::Challenge { command } => match command {
            ChallengeCommand::Source { command } => match command {
                SourceCommand::Link {
                    directory,
                    event,
                    repository,
                    branch,
                } => source::link(&directory, event, &repository, &branch)?,
                SourceCommand::Refresh { directory, event } => source::refresh(&directory, event)?,
                SourceCommand::Check { directory, event } => source::check(&directory, event)?,
            },
            ChallengeCommand::Validate {
                repository,
                commit,
                branch,
                previous_commit,
            } => {
                let source = if let Some(commit) = commit {
                    ReleaseSource::validate(&repository, &commit)?
                } else {
                    ReleaseSource::validate_branch(
                        &repository,
                        &branch.context("release branch is required")?,
                    )?
                };
                let previous = previous_commit
                    .map(|commit| ReleaseSource::validate(&repository, &commit))
                    .transpose()?;
                let changes = previous
                    .as_ref()
                    .map(|previous| source.changes_since(previous));
                let result = serde_json::json!({ "source": source, "changes": changes });
                println!("{}", serde_json::to_string_pretty(&result)?);
            }
        },
    }
    Ok(())
}

fn schema_version() -> i64 {
    MIGRATOR
        .iter()
        .last()
        .expect("embedded PostgreSQL migrations")
        .version
}

#[cfg(test)]
mod tests {
    use clap::Parser;

    use super::*;

    #[test]
    fn openapi_output_is_configurable() {
        let cli =
            Cli::try_parse_from(["kit", "openapi", "--output", "out.json"]).expect("parse command");
        assert!(matches!(
            cli.command,
            Command::Openapi { output } if output == std::path::Path::new("out.json")
        ));
    }

    #[test]
    fn seed_subcommand_parses() {
        let cli = Cli::try_parse_from(["kit", "seed"]).expect("parse command");
        assert!(matches!(cli.command, Command::Seed));
    }

    #[test]
    fn challenge_validate_requires_one_revision_selector() {
        assert!(Cli::try_parse_from(["kit", "challenge", "validate"]).is_err());
        assert!(
            Cli::try_parse_from([
                "kit",
                "challenge",
                "validate",
                "--commit",
                "abc",
                "--branch",
                "main"
            ])
            .is_err()
        );
        assert!(Cli::try_parse_from(["kit", "challenge", "validate", "--branch", "main"]).is_ok());
        assert!(Cli::try_parse_from(["kit", "challenge", "validate", "--commit", "abc"]).is_ok());
    }
}
