//! Link a local Git checkout or mirror to a CLI-managed Kitsune instance.

pub(crate) mod secrets;

use std::{
    fs::{self, OpenOptions},
    io::Write as _,
    path::{Path, PathBuf},
    process::Command,
};

use anyhow::{Context, Result, ensure};
use kitsune_orchestrator::release::ReleaseSource;
use toml_edit::{DocumentMut, Item, Table, value};
use uuid::Uuid;

use crate::instance::{instance_directory, lock_configuration};

pub(crate) fn link(directory: &Path, event: Uuid, repository: &Path, branch: &str) -> Result<()> {
    let directory = instance_directory(directory)?;
    let source = fs::canonicalize(repository).context("find the local Git repository")?;
    let config = directory.join("kit.toml");
    let _lock = lock_configuration(&directory)?;

    let mut document = read_configuration(&config)?;
    let event_key = event.to_string();
    let sources = document
        .entry("challenge_sources")
        .or_insert(Item::Table(Table::new()))
        .as_table_mut()
        .context("challenge_sources must be a TOML table")?;
    ensure!(
        sources.get(&event_key).is_none(),
        "this event already has a configured Git source"
    );
    let mut binding = Table::new();
    binding["repository"] = value(format!("/challenge-sources/{event_key}"));
    binding["branch"] = value(branch);
    sources[&event_key] = Item::Table(binding);
    let mirrors = directory.join("sources");
    ensure!(
        mirrors.is_dir() && directory.join("git-sources.conf").is_file(),
        "this instance directory has no Git source mount"
    );
    let mirror = mirrors.join(&event_key);
    ensure!(
        !mirror.exists(),
        "the Git source directory already exists for this event"
    );
    let staging = mirrors.join(format!(".staging-{}", Uuid::new_v4()));
    fs::create_dir(&staging).context("stage the event Git mirror")?;

    let result = (|| {
        let cloned = staging.join("mirror");
        run_git(
            git()
                .args(["clone", "--quiet", "--bare", "--no-local", "--"])
                .arg(&source)
                .arg(&cloned),
        )?;
        let release = ReleaseSource::validate_branch(&cloned, branch)
            .context("validate the mirrored release branch")?;
        #[cfg(unix)]
        make_readable(&cloned)?;
        let staged_config = staging.join("kit.toml");
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&staged_config)?;
        file.set_permissions(fs::metadata(&config)?.permissions())?;
        file.write_all(document.to_string().as_bytes())?;
        file.sync_all()?;
        drop(file);
        fs::rename(&cloned, &mirror).context("install the event Git mirror")?;
        if let Err(error) = fs::rename(&staged_config, &config) {
            let _ = fs::rename(&mirror, &cloned);
            return Err(error).context("replace the instance configuration");
        }
        println!(
            "Linked event {event} to {branch} at {}. Run kit up to apply the configuration.",
            release.commit
        );
        Ok(())
    })();
    let _ = fs::remove_dir_all(&staging);
    result
}

pub(crate) fn refresh(directory: &Path, event: Uuid) -> Result<()> {
    let branch = refresh_mirror(directory, event)?;
    println!("Refreshed {branch} for event {event}");
    Ok(())
}

pub(crate) fn refresh_mirror(directory: &Path, event: Uuid) -> Result<String> {
    let directory = instance_directory(directory)?;
    let _lock = lock_configuration(&directory)?;
    let (mirror, branch) = binding(&directory, event)?;
    let reference = format!("refs/heads/{branch}");
    run_git(git().args(["check-ref-format", &reference]))
        .context("validate the release branch name")?;
    run_git(git().current_dir(&mirror).args([
        "fetch",
        "--quiet",
        "--no-tags",
        "--",
        "origin",
        &format!("+{reference}:{reference}"),
    ]))?;
    #[cfg(unix)]
    make_readable(&mirror)?;
    Ok(branch)
}

pub(crate) fn check(directory: &Path, event: Uuid) -> Result<()> {
    let (mirror, branch) = binding(directory, event)?;
    let release = ReleaseSource::validate_branch(&mirror, &branch)?;
    println!("{}", serde_json::to_string_pretty(&release)?);
    Ok(())
}

pub(crate) fn binding(directory: &Path, event: Uuid) -> Result<(PathBuf, String)> {
    let directory = instance_directory(directory)?;
    let document = read_configuration(&directory.join("kit.toml"))?;
    let event_key = event.to_string();
    let source = document
        .get("challenge_sources")
        .and_then(|sources| sources.get(&event_key))
        .context("this event has no configured Git source")?;
    let repository = source
        .get("repository")
        .and_then(Item::as_str)
        .context("the Git binding has no repository")?;
    ensure!(
        repository == format!("/challenge-sources/{event_key}"),
        "this Git source does not use a kit-managed local mirror"
    );
    let branch = source
        .get("branch")
        .and_then(Item::as_str)
        .context("the Git binding has no branch")?;
    let mirror = directory.join("sources").join(event_key);
    ensure!(mirror.is_dir(), "the event Git mirror is missing");
    Ok((mirror, branch.into()))
}

fn read_configuration(path: &Path) -> Result<DocumentMut> {
    fs::read_to_string(path)
        .context("read the instance configuration")?
        .parse()
        .map_err(|_| anyhow::anyhow!("kit.toml is not valid TOML"))
}

fn git() -> Command {
    let mut command = Command::new("git");
    for (key, _) in std::env::vars_os() {
        if key.to_string_lossy().starts_with("GIT_") {
            command.env_remove(key);
        }
    }
    command.args([
        "-c",
        "protocol.allow=never",
        "-c",
        "protocol.file.allow=always",
        // Background Git maintenance can race with the permissions pass.
        "-c",
        "maintenance.auto=false",
        "-c",
        "gc.auto=0",
    ]);
    command
}

fn run_git(command: &mut Command) -> Result<()> {
    let result = command
        .status()
        .context("run Git for the local challenge mirror")?;
    ensure!(
        result.success(),
        "Git could not update the local challenge mirror ({result})"
    );
    Ok(())
}

#[cfg(unix)]
fn make_readable(directory: &Path) -> Result<()> {
    use std::{io::ErrorKind, os::unix::fs::PermissionsExt as _};

    fs::set_permissions(directory, fs::Permissions::from_mode(0o755))?;
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let path = entry.path();
        let kind = entry
            .file_type()
            .with_context(|| format!("inspect {}", path.display()))?;
        if kind.is_dir() {
            make_readable(&path)?;
        } else if kind.is_file()
            && let Err(error) = fs::set_permissions(&path, fs::Permissions::from_mode(0o644))
            && error.kind() != ErrorKind::NotFound
        {
            return Err(error).with_context(|| format!("make {} readable", path.display()));
        }
    }
    Ok(())
}
