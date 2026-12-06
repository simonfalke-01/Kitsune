//! Link a Git repository to a CLI-managed Kitsune instance.

pub(crate) mod secrets;

use std::{
    fs::{self, OpenOptions},
    io::Write as _,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};

use anyhow::{Context, Result, ensure};
use kitsune_orchestrator::release::ReleaseSource;
use toml_edit::{DocumentMut, Item, Table, value};
use uuid::Uuid;

use crate::instance::{instance_directory, lock_configuration};

pub(crate) enum Origin {
    Local(PathBuf),
    Remote(String),
}

pub(crate) fn link(directory: &Path, event: Uuid, origin: Origin, branch: &str) -> Result<()> {
    let directory = instance_directory(directory)?;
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
        let release = clone_mirror(origin, branch, &cloned)?;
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

pub(crate) fn clone_mirror(origin: Origin, branch: &str, target: &Path) -> Result<ReleaseSource> {
    let (source, protocol) = match origin {
        Origin::Local(path) => (
            fs::canonicalize(path)
                .context("find the local Git repository")?
                .into_os_string(),
            "file",
        ),
        Origin::Remote(url) => {
            let protocol = remote_protocol(&url)?;
            (url.into(), protocol)
        }
    };
    let reference = format!("refs/heads/{branch}");
    run_git(git().args(["check-ref-format", &reference]))
        .context("validate the release branch name")?;
    run_git(
        git_for(protocol)
            .args([
                "clone",
                "--quiet",
                "--bare",
                "--no-local",
                "--no-tags",
                "--single-branch",
            ])
            .arg(format!("--branch={branch}"))
            .arg("--")
            .arg(source)
            .arg(target),
    )?;
    ReleaseSource::validate_branch(target, branch).context("validate the mirrored release branch")
}

pub(crate) fn refresh(directory: &Path, event: Uuid) -> Result<()> {
    let branch = refresh_mirror(directory, event)?;
    println!("Refreshed {branch} for event {event}");
    Ok(())
}

pub(crate) async fn watch(directory: &Path, event: Uuid, seconds: u64) -> Result<()> {
    let directory = instance_directory(directory)?;
    binding(&directory, event)?;
    println!("Refreshing the API's Git mirror for event {event} every {seconds} seconds.");
    let mut interval = tokio::time::interval(Duration::from_secs(seconds));
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        interval.tick().await;
        let directory = directory.clone();
        match tokio::task::spawn_blocking(move || refresh_mirror(&directory, event)).await? {
            Ok(_) => (),
            Err(error) => {
                eprintln!("Could not refresh the API's Git mirror. Will retry. {error:#}");
            }
        }
    }
}

fn refresh_mirror(directory: &Path, event: Uuid) -> Result<String> {
    let directory = instance_directory(directory)?;
    let _lock = lock_configuration(&directory)?;
    let (mirror, branch) = binding(&directory, event)?;
    fetch_mirror(&mirror, &branch)?;
    #[cfg(unix)]
    make_readable(&mirror)?;
    Ok(branch)
}

pub(crate) fn fetch_mirror(mirror: &Path, branch: &str) -> Result<()> {
    let reference = format!("refs/heads/{branch}");
    run_git(git().args(["check-ref-format", &reference]))
        .context("validate the release branch name")?;
    let origin = git()
        .current_dir(mirror)
        .args(["config", "--local", "--get", "remote.origin.url"])
        .output()
        .context("read the mirror's Git origin")?;
    ensure!(origin.status.success(), "the mirror has no Git origin");
    // Canonical local paths and remote URLs are the only origins written at link time.
    let protocol = if origin.stdout.starts_with(b"/")
        || cfg!(windows) && !origin.stdout.windows(3).any(|part| part == b"://")
    {
        "file"
    } else {
        remote_protocol(std::str::from_utf8(&origin.stdout)?.trim_end_matches(['\r', '\n']))?
    };
    run_git(git_for(protocol).current_dir(mirror).args([
        "fetch",
        "--quiet",
        "--no-tags",
        "--",
        "origin",
        &format!("+{reference}:{reference}"),
    ]))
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

pub(crate) fn remote_protocol(input: &str) -> Result<&'static str> {
    let url = reqwest::Url::parse(input).context("provide a full Git remote URL")?;
    let protocol = match url.scheme() {
        "https" if input.starts_with("https://") && url.username().is_empty() => "https",
        "ssh"
            if input.starts_with("ssh://")
                && !url.username().starts_with('-')
                && url.username().bytes().all(|byte| {
                    byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-')
                }) =>
        {
            "ssh"
        }
        _ => anyhow::bail!("use an HTTPS or SSH Git URL without embedded credentials"),
    };
    ensure!(
        url.host().is_some()
            && url.path().len() > 1
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none()
            && !input
                .chars()
                .any(|character| character.is_whitespace() || character.is_control())
            && !input.contains('\\'),
        "provide a Git repository URL without a password, query, or fragment"
    );
    Ok(protocol)
}

fn git_for(protocol: &str) -> Command {
    let mut command = git();
    command
        .arg("-c")
        .arg(format!("protocol.{protocol}.allow=always"));
    command
}

fn git() -> Command {
    let mut command = Command::new("git");
    for (key, _) in std::env::vars_os() {
        if key.to_string_lossy().starts_with("GIT_") {
            command.env_remove(key);
        }
    }
    command
        .stdin(Stdio::null())
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_SSH_COMMAND", "ssh -o BatchMode=yes -o ConnectTimeout=10 -o ServerAliveInterval=10 -o ServerAliveCountMax=2")
        .args([
            "-c", "protocol.allow=never",
            "-c", "http.followRedirects=false",
            "-c", "http.lowSpeedLimit=1",
            "-c", "http.lowSpeedTime=15",
            // Background Git maintenance can race with the permissions pass.
            "-c", "maintenance.auto=false",
            "-c", "gc.auto=0",
        ]);
    command
}

fn run_git(command: &mut Command) -> Result<()> {
    let result = command
        .status()
        .context("run Git for the challenge mirror")?;
    ensure!(
        result.success(),
        "Git could not update the challenge mirror ({result})"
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

#[cfg(test)]
mod tests {
    use super::remote_protocol;

    #[test]
    fn remote_sources_require_an_explicit_credential_free_transport() {
        assert_eq!(
            remote_protocol("https://git.example.test/team/catalog.git").unwrap(),
            "https"
        );
        assert_eq!(
            remote_protocol("ssh://git@git.example.test:2222/team/catalog.git").unwrap(),
            "ssh"
        );
        for invalid in [
            "http://git.example.test/team/catalog.git",
            "file:///tmp/catalog.git",
            "git@git.example.test:team/catalog.git",
            "https://user@git.example.test/team/catalog.git",
            "https://user:password@git.example.test/team/catalog.git",
            "https://git.example.test/team/catalog.git?token=secret",
            "https://git.example.test/team/catalog.git#release",
            "ssh://git:password@git.example.test/team/catalog.git",
            "ssh://-user@git.example.test/team/catalog.git",
            "ssh://git%0d@git.example.test/team/catalog.git",
        ] {
            assert!(remote_protocol(invalid).is_err());
        }
    }
}
