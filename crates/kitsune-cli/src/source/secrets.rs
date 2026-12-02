use std::{
    collections::BTreeMap,
    fs::{self, OpenOptions},
    io::{self, IsTerminal as _, Read, Write as _},
    path::Path,
};

use anyhow::{Context, Result, ensure};
use kitsune_orchestrator::release::valid_secret_name;
use secrecy::{ExposeSecret as _, SecretString};
use uuid::Uuid;

use crate::instance::{CHALLENGE_ENV, instance_directory, lock_configuration};

const WEBHOOK_PREFIX: &str = "KITSUNE_GIT_WEBHOOK_";

pub(crate) fn webhook(directory: &Path, event: Uuid, repository_id: i64) -> Result<()> {
    let secret = read_secret()?;
    let value = secret.expose_secret();
    ensure!(
        value.len() >= 32 && value == value.trim(),
        "Provide a signing secret of 32 to 4096 bytes without surrounding whitespace."
    );
    let directory = instance_directory(directory)?;
    let _lock = lock_configuration(&directory)?;
    super::binding(&directory, event)?;
    let mut settings = read_environment(&directory)?;
    let key = format!("{WEBHOOK_PREFIX}{}", event_suffix(event));
    ensure!(
        !settings.iter().any(|(name, existing)| {
            name.starts_with(WEBHOOK_PREFIX) && name != &key && existing == value
        }),
        "Use a unique webhook signing secret for each event."
    );
    settings.insert(key, value.to_owned());
    settings.insert(
        format!("KITSUNE__CHALLENGE_SOURCES__{event}__GITHUB_REPOSITORY_ID"),
        repository_id.to_string(),
    );
    write_environment(&directory, &settings)?;
    println!("Configured GitHub push validation for event {event}. Run kit up to apply it.");
    println!("Webhook path is /api/v1/events/{event}/challenge-source/webhook");
    Ok(())
}

pub(crate) fn answer(directory: &Path, event: Uuid, name: &str) -> Result<()> {
    ensure!(
        valid_secret_name(name),
        "Use the manifest's secret name, beginning with A–Z and containing only A–Z, 0–9, and underscores, up to 128 bytes."
    );
    let answer = read_secret()?;
    let directory = instance_directory(directory)?;
    let _lock = lock_configuration(&directory)?;
    super::binding(&directory, event)?;
    let mut settings = read_environment(&directory)?;
    settings.insert(
        format!("KITSUNE_IMPORT_{}_{name}", event_suffix(event)),
        answer.expose_secret().to_owned(),
    );
    write_environment(&directory, &settings)?;
    println!("Configured answer {name} for event {event}. Run kit up to apply it.");
    Ok(())
}

fn event_suffix(event: Uuid) -> String {
    event.simple().to_string().to_ascii_uppercase()
}

pub(crate) fn read_secret() -> Result<SecretString> {
    let input = io::stdin();
    ensure!(
        !input.is_terminal(),
        "Pipe the secret to kit on standard input."
    );
    read_value(input)
}

pub(crate) fn read_value(input: impl Read) -> Result<SecretString> {
    let mut value = String::new();
    input
        .take(4099)
        .read_to_string(&mut value)
        .context("read the secret from standard input")?;
    if value.ends_with('\n') {
        value.pop();
        if value.ends_with('\r') {
            value.pop();
        }
    }
    ensure!(
        !value.trim().is_empty() && value.len() <= 4096 && !value.contains(['\r', '\n', '\0']),
        "Provide a single nonblank UTF-8 secret of up to 4096 bytes on standard input."
    );
    Ok(value.into())
}

fn read_environment(directory: &Path) -> Result<BTreeMap<String, String>> {
    fs::read_to_string(directory.join(CHALLENGE_ENV))
        .context("read the private challenge environment created by kit init")?
        .split_terminator('\n')
        .map(|line| {
            let (key, value) = line
                .split_once('=')
                .context("invalid private challenge environment")?;
            Ok((key.into(), value.into()))
        })
        .collect()
}

fn write_environment(directory: &Path, settings: &BTreeMap<String, String>) -> Result<()> {
    let staged = directory.join(format!("{CHALLENGE_ENV}.{}", Uuid::new_v4()));
    let mut options = OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    let mut file = options
        .open(&staged)
        .context("stage the private challenge environment")?;
    let result = (|| {
        for (key, value) in settings {
            writeln!(file, "{key}={value}").context("write the private challenge environment")?;
        }
        file.sync_all()
            .context("save the private challenge environment")?;
        drop(file);
        fs::rename(&staged, directory.join(CHALLENGE_ENV))
            .context("replace the private challenge environment")
    })();
    if result.is_err() {
        let _ = fs::remove_file(staged);
    }
    result
}
