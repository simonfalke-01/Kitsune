//! Save an installation's choice of performance adapters.

use std::{
    fs::{self, File},
    io::{ErrorKind, Write as _},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, ensure};
use uuid::Uuid;

use super::{PerformanceProfile, RESTORING, SCALE_COMPOSE, instance_directory, lock_configuration};

pub(super) const OVERLAY: &str = "compose.scale.yaml";
const INACTIVE_OVERLAY: &str = ".compose.scale.inactive.yaml";

#[derive(Debug, clap::Subcommand)]
pub(crate) enum Command {
    /// Show the profile saved for the next kit up.
    Status {
        /// Directory created by kit init.
        #[arg(long, default_value = ".")]
        directory: PathBuf,
    },
    /// Save a performance profile. Run kit up to apply the change.
    Set {
        /// Directory created by kit init.
        #[arg(long, default_value = ".")]
        directory: PathBuf,
        /// Lean uses local adapters. Scale runs Redis and NATS JetStream.
        #[arg(value_enum)]
        profile: PerformanceProfile,
    },
}

pub(crate) fn run(command: Command) -> Result<()> {
    match command {
        Command::Status { directory } => {
            let directory = instance_directory(&directory)?;
            let _lock = lock_configuration(&directory)?;
            let saved = if directory.join(OVERLAY).is_file() {
                "scale"
            } else {
                "lean"
            };
            println!("{saved}");
            Ok(())
        }
        Command::Set { directory, profile } => set(&directory, profile),
    }
}

fn set(directory: &Path, profile: PerformanceProfile) -> Result<()> {
    let directory = instance_directory(directory)?;
    let _lock = lock_configuration(&directory)?;
    ensure!(
        !directory.join(RESTORING).exists(),
        "the restore is incomplete. Restore the backup into a new directory."
    );
    let active = directory.join(OVERLAY);
    let inactive = directory.join(INACTIVE_OVERLAY);
    match profile {
        PerformanceProfile::Lean => {
            match fs::rename(&active, &inactive) {
                Ok(()) => (),
                Err(error) if error.kind() == ErrorKind::NotFound && !active.exists() => (),
                Err(error) => return Err(error).context("save the Lean performance profile"),
            }
            println!("Saved Lean. Run kit up to apply it.");
        }
        PerformanceProfile::Scale => {
            if !active.is_file() {
                match fs::rename(&inactive, &active) {
                    Ok(()) => (),
                    Err(error) if error.kind() == ErrorKind::NotFound => {
                        write_scale_overlay(&active, &directory)?;
                    }
                    Err(error) => return Err(error).context("save the Scale performance profile"),
                }
            }
            println!("Saved Scale. Run kit up to apply it.");
        }
    }
    Ok(())
}

fn write_scale_overlay(overlay: &Path, directory: &Path) -> Result<()> {
    let staged = directory.join(format!(".compose-scale-{}.yaml", Uuid::new_v4()));
    let mut file = File::create_new(&staged).context("stage the Scale performance profile")?;
    let saved = (|| {
        file.write_all(SCALE_COMPOSE.as_bytes())?;
        file.sync_all()?;
        drop(file);
        fs::rename(&staged, overlay)
    })();
    if saved.is_err() {
        let _ = fs::remove_file(staged);
    }
    saved.context("save the Scale performance profile")
}

// A staged change to Lean can leave Scale services running until kit up.
pub(super) fn old_scale_overlay(directory: &Path) -> Option<&'static str> {
    (!directory.join(OVERLAY).is_file() && directory.join(INACTIVE_OVERLAY).is_file())
        .then_some(INACTIVE_OVERLAY)
}
