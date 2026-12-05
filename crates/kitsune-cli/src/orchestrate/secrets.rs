use std::{
    fs::{self, File, OpenOptions},
    io::{ErrorKind, Write as _},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, ensure};
use kitsune_orchestrator::release::{ComposePreview, valid_challenge_id, valid_secret_name};
use secrecy::ExposeSecret as _;

use crate::{instance::create_private_directory, source::secrets};

use super::{
    publisher::Connection,
    service::{run_remote, write_private_file},
};

const STORE: &str = "workload-secrets";

#[derive(Debug, clap::Subcommand)]
pub(crate) enum SecretCommand {
    /// Save a protected value from standard input.
    Set {
        #[command(flatten)]
        target: Target,
        #[arg(long, value_parser = secret_name)]
        name: String,
    },
    /// Show the names configured for a challenge without reading their values.
    List(Target),
    /// Remove a value from the challenge's store.
    Remove {
        #[command(flatten)]
        target: Target,
        #[arg(long, value_parser = secret_name)]
        name: String,
    },
}

#[derive(Debug, clap::Args)]
pub(crate) struct Target {
    /// Directory created by kit orchestrate init.
    #[arg(long, default_value = ".")]
    directory: PathBuf,
    /// Challenge host SSH destination when issuing the command remotely.
    #[arg(long)]
    ssh: Option<String>,
    /// Challenge ID from challenge.yml.
    #[arg(long, value_parser = challenge_id)]
    challenge: String,
    /// Manage preview values. The default is the runtime store.
    #[arg(long)]
    preview: bool,
}

#[derive(Clone, Copy)]
pub(super) enum Stage {
    Preview,
    Runtime,
}

impl Stage {
    const fn directory(self) -> &'static str {
        match self {
            Self::Preview => "preview",
            Self::Runtime => "runtime",
        }
    }

    const fn flag(self) -> &'static str {
        match self {
            Self::Preview => " --preview",
            Self::Runtime => "",
        }
    }
}

pub(crate) fn run(command: SecretCommand) -> Result<()> {
    let (action, target, name) = match &command {
        SecretCommand::Set { target, name } => ("set", target, Some(name.as_str())),
        SecretCommand::List(target) => ("list", target, None),
        SecretCommand::Remove { target, name } => ("remove", target, Some(name.as_str())),
    };
    if let Some(destination) = &target.ssh {
        let mut arguments = vec!["--challenge", &target.challenge];
        if target.preview {
            arguments.push("--preview");
        }
        if let Some(name) = name {
            arguments.extend(["--name", name]);
        }
        return run_remote(
            destination,
            &format!("secret {action}"),
            &target.directory,
            &arguments,
        );
    }
    let (directory, _) = Connection::read(&target.directory)?;
    let stage = if target.preview {
        Stage::Preview
    } else {
        Stage::Runtime
    };
    match &command {
        SecretCommand::Set { name, .. } => {
            let value = secrets::read_secret()?;
            let _lock = lock(&directory)?;
            let path = secret_directory(&directory, &target.challenge, stage, true)?
                .expect("created the secret directory");
            write_private_file(&path, name, value.expose_secret().as_bytes())?;
            println!(
                "Saved {} value {name} for {}.",
                stage.directory(),
                target.challenge
            );
        }
        SecretCommand::List(_) => {
            let _lock = lock(&directory)?;
            if let Some(path) = secret_directory(&directory, &target.challenge, stage, false)? {
                let mut names = Vec::new();
                for entry in fs::read_dir(path)? {
                    let entry = entry?;
                    if let Some(name) = entry
                        .file_name()
                        .to_str()
                        .filter(|name| valid_secret_name(name))
                        && entry.file_type()?.is_file()
                    {
                        names.push(name.to_owned());
                    }
                }
                names.sort_unstable();
                for name in names {
                    println!("{name}");
                }
            }
        }
        SecretCommand::Remove { name, .. } => {
            let _lock = lock(&directory)?;
            if let Some(path) = secret_directory(&directory, &target.challenge, stage, false)? {
                match fs::remove_file(path.join(name)) {
                    Ok(()) => (),
                    Err(error) if error.kind() == ErrorKind::NotFound => (),
                    Err(error) => return Err(error).context("remove the protected value"),
                }
            }
        }
    }
    Ok(())
}

pub(super) struct Source<'a> {
    pub directory: &'a Path,
    pub definition: &'a ComposePreview,
    pub stage: Stage,
}

impl Source<'_> {
    pub(super) fn snapshot(&self, project: &Path) -> Result<()> {
        let Self {
            directory,
            definition,
            stage,
        } = *self;
        if definition.secrets.is_empty() {
            return Ok(());
        }
        let challenge = &definition.challenge_id;
        ensure!(
            valid_challenge_id(challenge),
            "invalid challenge ID in the release"
        );
        let _lock = lock(directory)?;
        let source = secret_directory(directory, challenge, stage, false)?;
        let destination = project.join("secrets");
        create_private_directory(&destination).context("create the workload's secret directory")?;
        for name in &definition.secrets {
            ensure!(
                valid_secret_name(name),
                "invalid secret name in the release"
            );
            let value = match &source {
                Some(directory) => read_value(&directory.join(name))?,
                None => None,
            }
            .with_context(|| format!(
                "missing {} secret {name} for {challenge}. Use kit orchestrate secret set --challenge {challenge} --name {name}{}",
                stage.directory(), stage.flag(),
            ))?;
            write_mount(&destination.join(name), value.expose_secret().as_bytes())
                .with_context(|| format!("stage secret {name} for {challenge}"))?;
        }
        Ok(())
    }
}

fn write_mount(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut file = OpenOptions::new().create_new(true).write(true).open(path)?;
    file.write_all(bytes)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        // Compose mounts the file for any container UID from a private host directory.
        file.set_permissions(fs::Permissions::from_mode(0o444))?;
    }
    Ok(())
}

fn read_value(path: &Path) -> Result<Option<secrecy::SecretString>> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => ensure!(
            metadata.is_file(),
            "secret path must be a regular file: {}",
            path.display()
        ),
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error).context("inspect the protected value"),
    }
    secrets::read_value(File::open(path).context("open the protected value")?).map(Some)
}

pub(super) fn mounted_values(project: &Path) -> Result<Vec<secrecy::SecretString>> {
    let entries = match fs::read_dir(project.join("secrets")) {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error).context("inspect the workload's mounted secrets"),
    };
    let mut values = Vec::new();
    for entry in entries {
        let entry = entry?;
        if entry.file_name().to_str().is_some_and(valid_secret_name)
            && let Some(value) = read_value(&entry.path())?
        {
            values.push(value);
        }
    }
    Ok(values)
}

fn secret_directory(
    workspace: &Path,
    challenge: &str,
    stage: Stage,
    create: bool,
) -> Result<Option<PathBuf>> {
    let mut root = workspace.to_path_buf();
    for name in [STORE, challenge, stage.directory()] {
        root.push(name);
        match fs::symlink_metadata(&root) {
            Ok(metadata) => ensure!(
                metadata.is_dir(),
                "invalid secret directory {}",
                root.display()
            ),
            Err(error) if error.kind() == ErrorKind::NotFound && create => {
                create_private_directory(&root)?;
            }
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error).context("open the secret directory"),
        }
    }
    Ok(Some(root))
}

fn lock(workspace: &Path) -> Result<File> {
    let lock = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(workspace.join("workload-secrets.lock"))?;
    lock.lock().context("lock the workload secrets")?;
    Ok(lock)
}

fn challenge_id(value: &str) -> Result<String, String> {
    valid_challenge_id(value)
        .then(|| value.to_owned())
        .ok_or_else(|| "use the lowercase ID from challenge.yml".into())
}

fn secret_name(value: &str) -> Result<String, String> {
    valid_secret_name(value)
        .then(|| value.to_owned())
        .ok_or_else(|| "use a name from delivery.secrets".into())
}
