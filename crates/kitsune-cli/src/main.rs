//! `kit` operator command.

mod database;
mod seed;

use std::path::PathBuf;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use kitsune_db::{MIGRATOR, PostgresStore};
use kitsune_orchestrator::release::ReleaseSource;

#[derive(Debug, Parser)]
#[command(name = "kit", version, about = "Operate a Kitsune CTF platform")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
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
enum ChallengeCommand {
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

#[tokio::main]
async fn main() -> Result<()> {
    match Cli::parse().command {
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
