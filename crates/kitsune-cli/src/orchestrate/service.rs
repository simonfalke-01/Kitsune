//! Manage the resident challenge agent through the host's service manager.

use std::{
    env,
    fs::{self, OpenOptions},
    io::{ErrorKind, Write as _},
    num::NonZeroU32,
    path::{Path, PathBuf},
    process::Command,
};

use anyhow::{Context, Result, ensure};
use secrecy::ExposeSecret as _;
use uuid::Uuid;

use crate::source::secrets::read_secret;

use super::{bandwidth, publisher::Connection};

#[derive(Debug, clap::Args)]
pub(crate) struct ServiceTarget {
    /// Directory created by kit orchestrate init.
    #[arg(long, default_value = ".")]
    directory: PathBuf,
    /// Challenge host SSH destination when issuing the command remotely.
    #[arg(long)]
    ssh: Option<String>,
}

#[derive(Debug, clap::Args)]
pub(crate) struct UpOptions {
    /// Directory created by kit orchestrate init.
    #[arg(long, default_value = ".")]
    directory: PathBuf,
    /// Challenge host SSH destination when issuing the command remotely.
    #[arg(long)]
    ssh: Option<String>,
    /// Replace the saved API token with the token on standard input.
    #[arg(long)]
    replace_token: bool,
}

#[derive(Debug, clap::Args)]
pub(crate) struct BandwidthOptions {
    /// Directory created by kit orchestrate init.
    #[arg(long, default_value = ".")]
    directory: PathBuf,
    /// Challenge host SSH destination when issuing the command remotely.
    #[arg(long)]
    ssh: Option<String>,
    /// Maximum KiB per second in each direction of each new connection.
    #[arg(long, conflicts_with = "unlimited")]
    kib_per_second: Option<NonZeroU32>,
    /// Remove the configured ceiling on new connections.
    #[arg(long)]
    unlimited: bool,
}

const TOKEN: &str = "api-token";

pub(crate) fn up(options: &UpOptions) -> Result<()> {
    if let Some(destination) = options.ssh.as_deref() {
        let arguments: &[&str] = if options.replace_token {
            &["--replace-token"]
        } else {
            &[]
        };
        return run_remote(destination, "up", &options.directory, arguments);
    }
    let (directory, connection) = Connection::read(&options.directory)?;
    let _lock = service_lock(&directory)?;
    let service = service_name(&directory, &connection);
    let unit = unit_directory()?.join(&service);
    let kit = env::current_exe().context("find the installed kit executable")?;
    let token = directory.join(TOKEN);
    let config = unit_config(&kit, &directory, &token)?;
    let changed = fs::read(&unit).ok().as_deref() != Some(config.as_bytes());
    let replace = options.replace_token || !token.is_file();
    if replace {
        let secret = read_secret()?;
        write_private_file(&directory, TOKEN, secret.expose_secret().as_bytes())
            .context("save the publisher API token")?;
    }
    if changed {
        fs::create_dir_all(
            unit.parent()
                .context("find the systemd user unit directory")?,
        )?;
        fs::write(&unit, config).context("write the publisher's systemd user unit")?;
        systemctl(&["daemon-reload"])?;
    }
    systemctl(&["enable", &service])?;
    systemctl(&[
        if replace || changed {
            "restart"
        } else {
            "start"
        },
        &service,
    ])?;
    println!("Started {service} for event {}.", connection.event);
    Ok(())
}

pub(crate) fn down(target: &ServiceTarget) -> Result<()> {
    if let Some(destination) = target.ssh.as_deref() {
        return run_remote(destination, "down", &target.directory, &[]);
    }
    let (directory, connection) = Connection::read(&target.directory)?;
    let _lock = service_lock(&directory)?;
    let service = service_name(&directory, &connection);
    if unit_directory()?.join(&service).is_file() {
        systemctl(&["disable", "--now", &service])?;
    }
    println!(
        "Stopped the challenge agent for event {}.",
        connection.event
    );
    Ok(())
}

pub(crate) fn restart(target: &ServiceTarget) -> Result<()> {
    if let Some(destination) = target.ssh.as_deref() {
        return run_remote(destination, "restart", &target.directory, &[]);
    }
    let (directory, connection) = Connection::read(&target.directory)?;
    let _lock = service_lock(&directory)?;
    let service = service_name(&directory, &connection);
    ensure!(
        directory.join(TOKEN).is_file() && unit_directory()?.join(&service).is_file(),
        "install the agent and save its token with kit orchestrate up first"
    );
    if Command::new("systemctl")
        .args(["--user", "is-failed", "--quiet", &service])
        .status()
        .context("check the agent service state")?
        .success()
    {
        systemctl(&["reset-failed", &service])?;
    }
    systemctl(&["restart", &service])?;
    println!("Restarted {service} for event {}.", connection.event);
    Ok(())
}

pub(crate) fn logs(target: &ServiceTarget, lines: u16) -> Result<()> {
    let lines = lines.to_string();
    if let Some(destination) = target.ssh.as_deref() {
        return run_remote(destination, "logs", &target.directory, &["--lines", &lines]);
    }
    let (directory, connection) = Connection::read(&target.directory)?;
    let service = service_name(&directory, &connection);
    ensure!(
        unit_directory()?.join(&service).is_file(),
        "install the agent with kit orchestrate up first"
    );
    let status = Command::new("journalctl")
        .args([
            "--user",
            "--unit",
            &service,
            "--lines",
            &lines,
            "--no-pager",
        ])
        .status()
        .context("run journalctl on the challenge host")?;
    ensure!(
        status.success(),
        "could not read the agent journal ({status})"
    );
    Ok(())
}

pub(crate) async fn doctor(target: &ServiceTarget) -> Result<()> {
    if let Some(destination) = target.ssh.as_deref() {
        return run_remote(destination, "doctor", &target.directory, &[]);
    }
    super::publisher::doctor(&target.directory).await
}

pub(crate) fn bandwidth(options: &BandwidthOptions) -> Result<()> {
    if let Some(destination) = options.ssh.as_deref() {
        let rate = options.kib_per_second.map(|rate| rate.to_string());
        let arguments: &[&str] = match (rate.as_deref(), options.unlimited) {
            (Some(rate), _) => &["--kib-per-second", rate],
            (None, true) => &["--unlimited"],
            (None, false) => &[],
        };
        return run_remote(destination, "bandwidth", &options.directory, arguments);
    }
    let (directory, connection) = Connection::read(&options.directory)?;
    ensure!(
        connection.relay.is_some(),
        "enable the challenge relay with kit orchestrate init first"
    );
    let _lock = service_lock(&directory)?;
    if options.kib_per_second.is_some() || options.unlimited {
        bandwidth::save(&directory, options.kib_per_second)?;
    }
    match bandwidth::read(&directory)? {
        Some(rate) => println!("{rate} KiB/s per direction per new relay connection"),
        None => println!("Unlimited bandwidth per relay connection"),
    }
    Ok(())
}

pub(super) fn run_remote(
    destination: &str,
    action: &str,
    directory: &Path,
    arguments: &[&str],
) -> Result<()> {
    let directory = directory
        .to_str()
        .context("the remote directory must be valid UTF-8")?;
    let arguments = shell_words(std::iter::once(directory).chain(arguments.iter().copied()));
    run_ssh(
        destination,
        action,
        &format!("kit orchestrate {action} --directory {arguments}"),
    )
}

pub(super) fn shell_words<'a>(arguments: impl IntoIterator<Item = &'a str>) -> String {
    arguments
        .into_iter()
        .map(|argument| format!("'{}'", argument.replace('\'', "'\\''")))
        .collect::<Vec<_>>()
        .join(" ")
}

pub(super) fn run_ssh(destination: &str, action: &str, remote_command: &str) -> Result<()> {
    ensure!(
        !destination.is_empty()
            && !destination.starts_with('-')
            && destination.bytes().all(|byte| byte.is_ascii_alphanumeric()
                || matches!(byte, b'.' | b'_' | b'-' | b'@' | b':' | b'[' | b']')),
        "provide an SSH host, user@host, or host alias"
    );
    let status = Command::new("ssh")
        .args(["-T", "-o", "BatchMode=yes", "--", destination])
        .arg(remote_command)
        .status()
        .context("connect to the selected host over SSH")?;
    ensure!(
        status.success(),
        "kit orchestrate {action} on {destination} failed ({status})"
    );
    Ok(())
}

fn systemctl(args: &[&str]) -> Result<()> {
    let status = Command::new("systemctl")
        .arg("--user")
        .args(args)
        .status()
        .context("run systemctl. Set up a systemd user service manager on the challenge host")?;
    ensure!(
        status.success(),
        "systemctl {} failed ({status})",
        args.join(" ")
    );
    Ok(())
}

fn service_lock(directory: &Path) -> Result<fs::File> {
    let lock = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(directory.join("service.lock"))?;
    lock.lock()
        .context("lock the agent service configuration")?;
    Ok(lock)
}

fn service_name(directory: &Path, connection: &Connection) -> String {
    let id = Uuid::new_v5(&connection.event, directory.as_os_str().as_encoded_bytes());
    format!("kitsune-challenge-{id}.service")
}

fn unit_directory() -> Result<PathBuf> {
    Ok(crate::config::user_directory()?.join("systemd/user"))
}

fn unit_config(kit: &Path, directory: &Path, token: &Path) -> Result<String> {
    let kit = unit_argument(kit)?;
    let directory = unit_argument(directory)?;
    let token = unit_argument(token)?;
    Ok(format!(
        "\
[Unit]\n\
Description=Kitsune challenge agent\n\n\
[Service]\n\
Type=exec\n\
ExecStart=:{kit} orchestrate run --directory {directory} --token-file {token}\n\
Restart=on-failure\n\
RestartSec=5s\n\
KillMode=mixed\n\
TimeoutStopSec=60s\n\
UMask=0077\n\n\
[Install]\n\
WantedBy=default.target\n"
    ))
}

fn unit_argument(path: &Path) -> Result<String> {
    let text = path.to_str().context("systemd requires UTF-8 paths")?;
    ensure!(
        !text.chars().any(char::is_control),
        "systemd paths cannot contain control characters"
    );
    Ok(format!(
        "\"{}\"",
        text.replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('%', "%%")
    ))
}

pub(super) fn write_private_file(directory: &Path, name: &str, contents: &[u8]) -> Result<()> {
    let staging = directory.join(format!(".{name}-{}", Uuid::new_v4()));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    let result = (|| {
        let mut file = options.open(&staging)?;
        file.write_all(contents)?;
        file.sync_all()?;
        fs::rename(&staging, directory.join(name))
    })();
    if let Err(error) = result {
        if let Err(cleanup) = fs::remove_file(&staging)
            && cleanup.kind() != ErrorKind::NotFound
        {
            return Err(cleanup).context("remove the staged settings after saving failed");
        }
        return Err(error).with_context(|| format!("save {name}"));
    }
    Ok(())
}
