//! `kit` operator command.

mod admin;
mod config;
mod database;
mod instance;
mod orchestrate;
mod seed;
mod source;

use std::path::PathBuf;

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
    /// Save defaults for connecting to a Kitsune platform.
    Config {
        #[command(subcommand)]
        command: ConfigCommand,
    },
    /// Create an instance directory with configuration and deployment files.
    Init(instance::InitOptions),
    /// Start a configured Kitsune instance and wait for readiness.
    Up {
        /// Directory created by kit init.
        #[arg(long, default_value = ".")]
        directory: PathBuf,
        /// Seconds to wait for the services.
        #[arg(long, default_value_t = 120, value_parser = clap::value_parser!(u32).range(1..))]
        wait_seconds: u32,
    },
    /// Stop a Kitsune instance and retain its persistent volumes.
    Down {
        /// Directory created by kit init.
        #[arg(long, default_value = ".")]
        directory: PathBuf,
    },
    /// Show the state and health of a Kitsune instance's services.
    Status {
        /// Directory created by kit init.
        #[arg(long, default_value = ".")]
        directory: PathBuf,
    },
    /// Read logs from a Kitsune instance.
    Logs(instance::LogsOptions),
    /// Configure the private Prometheus listener for a Kitsune instance.
    Metrics {
        #[command(subcommand)]
        command: instance::metrics::MetricsCommand,
    },
    /// Back up a running Compose instance into a new private directory.
    Backup {
        /// Directory created by kit init.
        #[arg(long, default_value = ".")]
        directory: PathBuf,
        /// New directory for the backup.
        #[arg(long)]
        output: PathBuf,
    },
    /// Restore a backup into a separate, newly created Compose instance.
    Restore(instance::recovery::RestoreOptions),
    /// Verify a local instance and check whether first-run setup is needed.
    Doctor {
        /// Directory created by kit init.
        #[arg(long, default_value = ".")]
        directory: PathBuf,
    },
    /// Work with managed challenge workloads.
    #[command(
        after_help = "Commands that connect to the API use the platform URL from the initialized directory or from kit config set-origin <url>."
    )]
    Orchestrate {
        #[command(subcommand)]
        command: OrchestrateCommand,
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
enum ConfigCommand {
    /// Save the default platform URL for this user.
    #[command(
        long_about = "Save the default platform URL in ~/.config/kitsune/kit.toml, or in $XDG_CONFIG_HOME/kitsune/kit.toml when XDG_CONFIG_HOME is absolute."
    )]
    SetOrigin {
        /// HTTPS origin of the Kitsune platform.
        origin: String,
    },
}

#[derive(Debug, Subcommand)]
enum OrchestrateCommand {
    /// Create a publisher connection on the challenge host.
    Init(orchestrate::publisher::InitOptions),
    /// Enable and start the challenge host agent. Pipe a scoped API token on first start.
    Up(orchestrate::service::UpOptions),
    /// Stop the challenge host agent and disable automatic startup.
    Down(orchestrate::service::ServiceTarget),
    /// Restart the installed challenge host agent using its saved API token.
    Restart(orchestrate::service::ServiceTarget),
    /// Inspect the challenge agent's local service journal.
    Logs {
        #[command(flatten)]
        target: orchestrate::service::ServiceTarget,
        #[arg(long, default_value_t = 100, value_parser = clap::value_parser!(u16).range(1..=1000))]
        lines: u16,
    },
    /// Verify the platform connection and declared Compose engines. Pipe a scoped API token on stdin.
    Doctor(orchestrate::service::ServiceTarget),
    /// Process signed-push publication jobs on the challenge host. Pipe a scoped API token on stdin.
    Run(orchestrate::publisher::PublisherOptions),
    /// Inspect and retry signed-push publication jobs from either host.
    Publication {
        #[command(subcommand)]
        command: orchestrate::publisher::PublicationCommand,
    },
    /// Read or set the challenge relay's bandwidth ceiling per direction and connection.
    Bandwidth(orchestrate::service::BandwidthOptions),
    /// Manage protected preview and runtime values on the challenge host.
    Secret {
        #[command(subcommand)]
        command: orchestrate::secrets::SecretCommand,
    },
    /// Build committed challenge images on an isolated builder and publish their digests.
    Build(orchestrate::build::BuildOptions),
    /// Inspect challenge agents and their container engine status. Pipe an event token with instance_manage on stdin.
    Agents(orchestrate::runtime::agents::AgentList),
    /// Request, inspect, or stop an on-demand instance as the owning competitor.
    Instance {
        #[command(subcommand)]
        command: orchestrate::runtime::InstanceCommand,
    },
    /// Operate a challenge as an organizer from either host.
    Challenge {
        #[command(subcommand)]
        command: orchestrate::runtime::ChallengeCommand,
    },
    /// Configure event pool ceilings. Pipe an event token with event_manage on stdin.
    Pool {
        #[command(subcommand)]
        command: orchestrate::pools::PoolCommand,
    },
    /// Run and clean up a disposable Compose preview of a pinned challenge.
    Preview {
        /// Select the publisher holding this challenge's preview secrets.
        #[arg(long)]
        directory: Option<PathBuf>,
        #[arg(long, default_value = ".")]
        repository: PathBuf,
        #[arg(long)]
        commit: String,
        #[arg(long)]
        challenge: String,
        /// JSON receipt produced by kit orchestrate build for this commit and challenge.
        #[arg(long)]
        built_images: Option<PathBuf>,
        #[arg(long, default_value_t = 90, value_parser = clap::value_parser!(u32).range(1..=300))]
        wait_seconds: u32,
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
    /// Preview a Git import, or apply a reviewed commit. Pipe a scoped API token on stdin.
    Import {
        /// Use the platform URL saved in this platform or challenge host directory.
        #[arg(long)]
        directory: Option<PathBuf>,
        /// Kitsune event UUID.
        #[arg(long)]
        event: Uuid,
        /// Full commit ID from the preview. Omit to print the preview.
        #[arg(long)]
        commit: Option<String>,
        /// Publish eligible new challenges and ready managed drafts.
        #[arg(long, requires = "commit")]
        publish: bool,
    },
    /// Preview and publish a managed workload. Pipe a scoped API token on stdin.
    Publish {
        /// Directory created by kit orchestrate init on the challenge host.
        #[arg(long, default_value = ".")]
        directory: PathBuf,
        #[arg(long)]
        commit: String,
        #[arg(long)]
        challenge: String,
        /// JSON receipt produced by kit orchestrate build for this commit and challenge.
        #[arg(long)]
        built_images: Option<PathBuf>,
        /// Seconds to wait for preview readiness.
        #[arg(long, default_value_t = 90, value_parser = clap::value_parser!(u32).range(1..=300))]
        wait_seconds: u32,
    },
    /// Read the current published workload from either host. Pipe a scoped API token on stdin.
    Release {
        /// Use the platform URL saved in this platform or challenge host directory.
        #[arg(long)]
        directory: Option<PathBuf>,
        #[arg(long)]
        event: Uuid,
        #[arg(long)]
        challenge: String,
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
    /// Link a Git repository and release branch to the event's local mirror.
    Link {
        #[arg(long, default_value = ".")]
        directory: PathBuf,
        #[arg(long)]
        event: Uuid,
        /// Local checkout or bare Git repository.
        #[arg(long, required_unless_present = "remote", conflicts_with = "remote")]
        repository: Option<PathBuf>,
        /// HTTPS or SSH URL. Configure credentials on the host that runs kit.
        #[arg(long)]
        remote: Option<String>,
        #[arg(long)]
        branch: String,
    },
    /// Fetch the configured release branch into the event's local mirror.
    Refresh {
        #[arg(long, default_value = ".")]
        directory: PathBuf,
        #[arg(long)]
        event: Uuid,
    },
    /// Keep the platform API's Git mirror current on the platform host.
    Watch {
        #[arg(long, default_value = ".")]
        directory: PathBuf,
        #[arg(long)]
        event: Uuid,
        #[arg(long, default_value_t = 15, value_parser = clap::value_parser!(u64).range(1..=300))]
        poll_seconds: u64,
    },
    /// Validate the mirrored release branch and print its pinned commit.
    Check {
        #[arg(long, default_value = ".")]
        directory: PathBuf,
        #[arg(long)]
        event: Uuid,
    },
    /// Enable GitHub push validation for a linked event. Pipe the signing secret on stdin.
    Webhook {
        #[arg(long, default_value = ".")]
        directory: PathBuf,
        #[arg(long)]
        event: Uuid,
        /// Numeric repository ID from GitHub.
        #[arg(long, value_parser = clap::value_parser!(i64).range(1..))]
        repository_id: i64,
    },
    /// Set a manifest's protected exact answer. Pipe the answer on stdin.
    Answer {
        #[arg(long, default_value = ".")]
        directory: PathBuf,
        #[arg(long)]
        event: Uuid,
        /// Secret reference name from the challenge manifest.
        #[arg(long)]
        name: String,
    },
}

#[tokio::main]
async fn main() -> Result<()> {
    match Cli::parse().command {
        Command::Init(options) => instance::init(options)?,
        Command::Up {
            directory,
            wait_seconds,
        } => instance::up(&directory, wait_seconds)?,
        Command::Down { directory } => instance::down(&directory)?,
        Command::Status { directory } => instance::status(&directory)?,
        Command::Logs(options) => instance::logs(options)?,
        Command::Metrics { command } => instance::metrics::run(command)?,
        Command::Backup { directory, output } => instance::recovery::backup(&directory, &output)?,
        Command::Restore(options) => instance::recovery::restore(options)?,
        Command::Doctor { directory } => instance::doctor(&directory).await?,
        Command::Config {
            command: ConfigCommand::SetOrigin { origin },
        } => config::set_origin(&origin)?,
        Command::Orchestrate { command } => match command {
            OrchestrateCommand::Init(options) => orchestrate::publisher::init(options)?,
            OrchestrateCommand::Up(options) => orchestrate::service::up(&options)?,
            OrchestrateCommand::Down(target) => orchestrate::service::down(&target)?,
            OrchestrateCommand::Restart(target) => orchestrate::service::restart(&target)?,
            OrchestrateCommand::Logs { target, lines } => {
                orchestrate::service::logs(&target, lines)?;
            }
            OrchestrateCommand::Doctor(target) => orchestrate::service::doctor(&target).await?,
            OrchestrateCommand::Run(options) => orchestrate::publisher::run(options).await?,
            OrchestrateCommand::Publication { command } => {
                orchestrate::publisher::publication(command).await?;
            }
            OrchestrateCommand::Bandwidth(options) => orchestrate::service::bandwidth(&options)?,
            OrchestrateCommand::Secret { command } => orchestrate::secrets::run(command)?,
            OrchestrateCommand::Build(options) => orchestrate::build::run(options).await?,
            OrchestrateCommand::Agents(options) => {
                orchestrate::runtime::agents::list(&options).await?;
            }
            OrchestrateCommand::Instance { command } => {
                orchestrate::runtime::instance(command).await?;
            }
            OrchestrateCommand::Challenge { command } => {
                orchestrate::runtime::challenge(command).await?;
            }
            OrchestrateCommand::Pool { command } => orchestrate::pools::run(command).await?,
            OrchestrateCommand::Preview {
                directory,
                repository,
                commit,
                challenge,
                wait_seconds,
                built_images,
            } => {
                orchestrate::preview(
                    &repository,
                    &commit,
                    &challenge,
                    wait_seconds,
                    built_images.as_deref(),
                    directory.as_deref(),
                )
                .await?;
            }
        },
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
            ChallengeCommand::Import {
                directory,
                event,
                commit,
                publish,
            } => {
                orchestrate::import(directory.as_deref(), event, commit.as_deref(), publish)
                    .await?;
            }
            ChallengeCommand::Publish {
                directory,
                commit,
                challenge,
                wait_seconds,
                built_images,
            } => {
                orchestrate::publish(
                    &directory,
                    &commit,
                    &challenge,
                    wait_seconds,
                    built_images.as_deref(),
                )
                .await?;
            }
            ChallengeCommand::Release {
                directory,
                event,
                challenge,
            } => {
                orchestrate::current_release(directory.as_deref(), event, &challenge).await?;
            }
            ChallengeCommand::Source { command } => match command {
                SourceCommand::Link {
                    directory,
                    event,
                    repository,
                    remote,
                    branch,
                } => {
                    let origin = match repository {
                        Some(repository) => source::Origin::Local(repository),
                        None => source::Origin::Remote(remote.context("Git source is required")?),
                    };
                    source::link(&directory, event, origin, &branch)?;
                }
                SourceCommand::Refresh { directory, event } => source::refresh(&directory, event)?,
                SourceCommand::Watch {
                    directory,
                    event,
                    poll_seconds,
                } => source::watch(&directory, event, poll_seconds).await?,
                SourceCommand::Check { directory, event } => source::check(&directory, event)?,
                SourceCommand::Webhook {
                    directory,
                    event,
                    repository_id,
                } => source::secrets::webhook(&directory, event, repository_id)?,
                SourceCommand::Answer {
                    directory,
                    event,
                    name,
                } => source::secrets::answer(&directory, event, &name)?,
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

    #[test]
    fn orchestration_bandwidth_accepts_a_positive_rate_or_unlimited() {
        let command = ["kit", "orchestrate", "bandwidth"];
        for args in [vec![], vec!["--kib-per-second", "64"], vec!["--unlimited"]] {
            assert!(Cli::try_parse_from(command.into_iter().chain(args)).is_ok());
        }
        for args in [
            vec!["--kib-per-second", "0"],
            vec!["--kib-per-second", "64", "--unlimited"],
        ] {
            assert!(Cli::try_parse_from(command.into_iter().chain(args)).is_err());
        }
    }
}
