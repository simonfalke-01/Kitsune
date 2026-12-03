//! Configure the optional loopback-only metrics listener for a managed instance.

use std::{
    fs::{self, File},
    io::{ErrorKind, Write as _},
    num::NonZeroU16,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, ensure};
use uuid::Uuid;

use super::{instance_directory, instance_environment, lock_configuration};

pub(super) const OVERLAY: &str = "compose.metrics.yaml";

#[derive(Debug, clap::Subcommand)]
pub(crate) enum MetricsCommand {
    /// Enable the private metrics listener on a loopback port.
    Set {
        /// Directory created by kit init.
        #[arg(long, default_value = ".")]
        directory: PathBuf,
        /// Host loopback port for /metrics.
        #[arg(long)]
        port: NonZeroU16,
    },
    /// Disable the metrics listener.
    Disable {
        /// Directory created by kit init.
        #[arg(long, default_value = ".")]
        directory: PathBuf,
    },
}

pub(super) fn overlay(port: NonZeroU16) -> String {
    format!(
        "services:\n  api:\n    environment:\n      KITSUNE__METRICS_LISTEN: 0.0.0.0:9090\n    ports:\n      - \"127.0.0.1:{port}:9090\"\n"
    )
}

pub(super) fn validate_ports(web: NonZeroU16, metrics: NonZeroU16) -> Result<()> {
    ensure!(
        web != metrics,
        "choose a metrics port different from the web port"
    );
    Ok(())
}

pub(crate) fn run(command: MetricsCommand) -> Result<()> {
    match command {
        MetricsCommand::Set { directory, port } => configure(&directory, Some(port)),
        MetricsCommand::Disable { directory } => configure(&directory, None),
    }
}

fn configure(directory: &Path, port: Option<NonZeroU16>) -> Result<()> {
    let directory = instance_directory(directory)?;
    let _lock = lock_configuration(&directory)?;
    let config = directory.join(OVERLAY);
    if let Some(port) = port {
        let values = instance_environment(&directory)?;
        let web = values
            .get("KIT_INSTANCE_PORT")
            .context("find the configured web port")?
            .parse()
            .context("read the configured web port")?;
        validate_ports(web, port)?;
        let staged = directory.join(format!(".compose-metrics-{}.yaml", Uuid::new_v4()));
        let mut file = File::create_new(&staged).context("stage the metrics configuration")?;
        let saved = (|| {
            file.write_all(overlay(port).as_bytes())?;
            file.sync_all()?;
            drop(file);
            fs::rename(&staged, config)
        })();
        if saved.is_err() {
            let _ = fs::remove_file(staged);
        }
        saved.context("save the metrics configuration")?;
        println!("Metrics endpoint http://127.0.0.1:{port}/metrics. Run kit up to apply it.");
    } else {
        match fs::remove_file(config) {
            Ok(()) => println!("Metrics disabled. Run kit up to apply it."),
            Err(error) if error.kind() == ErrorKind::NotFound => println!("Metrics are disabled."),
            Err(error) => return Err(error).context("remove the metrics configuration"),
        }
    }
    Ok(())
}
