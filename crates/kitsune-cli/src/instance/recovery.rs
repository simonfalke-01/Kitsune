//! Back up an installed Compose instance and restore it to a new project.

use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    io::{self, BufRead as _, BufReader, Write as _},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use super::{
    CHALLENGE_ENV, DEFAULT_PORT, InstanceSettings, PerformanceProfile, RESTORING, compose,
    create_private_directory, instance_directory, lock_configuration, parse_dotenv_content,
    run_compose, scaffold,
};

const MANIFEST: &str = "manifest.json";
const PAYLOAD: &str = "data";
const DUMP: &str = "database.dump";
const CONFIG: &str = "kit.toml";
const KEY_FILES: &[&str] = &["cookie.key", "saml-signing.json"];
const FORMAT: u32 = 1;

#[derive(Debug, clap::Args)]
pub(crate) struct RestoreOptions {
    /// Backup directory created by kit backup.
    backup: PathBuf,
    /// New instance directory.
    #[arg(long)]
    directory: PathBuf,
    /// Local web port for the restored instance.
    #[arg(long, default_value_t = DEFAULT_PORT)]
    port: std::num::NonZeroU16,
    /// Optional loopback port for the private Prometheus listener on this host.
    #[arg(long)]
    metrics_port: Option<std::num::NonZeroU16>,
    /// Public HTTPS origin when returning the restored instance to service.
    #[arg(long)]
    public_origin: Option<String>,
    /// Use the backup's images already loaded on the host.
    #[arg(long)]
    skip_pull: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    format: u32,
    kitsune_version: String,
    api_image: String,
    web_image: String,
    profile: PerformanceProfile,
    sha256: BTreeMap<PathBuf, String>,
}

pub(crate) fn backup(directory: &Path, output: &Path) -> Result<()> {
    let directory = instance_directory(directory)?;
    let _lock = lock_configuration(&directory)?;
    ensure!(
        !directory.join(RESTORING).exists(),
        "an incomplete restore cannot be backed up"
    );
    let output = absolute_destination(output)?;
    ensure!(
        !output.starts_with(&directory),
        "choose a backup directory outside the instance"
    );
    let environment =
        fs::read_to_string(directory.join(".env")).context("read the instance environment")?;
    let values = parse_dotenv_content(&environment);
    let image = |key| {
        let image = values.get(key).with_context(|| format!("missing {key}"))?;
        super::validate_image(image)?;
        Ok::<_, anyhow::Error>(image.clone())
    };
    let mut manifest = Manifest {
        format: FORMAT,
        kitsune_version: env!("CARGO_PKG_VERSION").into(),
        api_image: image("KIT_INSTANCE_API_IMAGE")?,
        web_image: image("KIT_INSTANCE_WEB_IMAGE")?,
        profile: if directory.join(super::profile::OVERLAY).is_file() {
            PerformanceProfile::Scale
        } else {
            PerformanceProfile::Lean
        },
        sha256: BTreeMap::new(),
    };
    create_private_directory(&output).context("create a new private backup directory")?;
    if let Err(error) = write_backup(&directory, &output, &mut manifest) {
        if fs::remove_dir_all(&output).is_err() {
            return Err(error).context(format!(
                "incomplete backup retained at {}",
                output.display()
            ));
        }
        return Err(error);
    }
    println!("Backed up the instance to {}", output.display());
    Ok(())
}

fn write_backup(directory: &Path, output: &Path, manifest: &mut Manifest) -> Result<()> {
    new_file(&output.join(".gitignore"), 0o600)?.write_all(b"*\n")?;
    let payload = output.join(PAYLOAD);
    create_private_directory(&payload)?;
    capture(
        compose(directory).args([
            "exec", "-T", "db", "pg_dump", "-Fc", "-U", "kitsune", "kitsune",
        ]),
        &payload.join(DUMP),
        "dump PostgreSQL for",
    )?;
    for key in KEY_FILES {
        capture(
            compose(directory).args(["exec", "-T", "api", "cat", &format!("/data/secrets/{key}")]),
            &payload.join(key),
            "copy API installation credentials from",
        )?;
    }
    for name in [CONFIG, CHALLENGE_ENV] {
        copy_file(&directory.join(name), &payload.join(name), 0o600)?;
    }
    let sources = payload.join("sources");
    create_private_directory(&sources)?;
    copy_sources(&directory.join("sources"), &sources, false)?;
    manifest.sha256 = checksums(&payload)?;
    let mut file = new_file(&output.join(MANIFEST), 0o600)?;
    serde_json::to_writer_pretty(&mut file, manifest).context("write the backup manifest")?;
    file.write_all(b"\n")?;
    file.sync_all().context("save the backup manifest")
}

pub(crate) fn restore(options: RestoreOptions) -> Result<()> {
    let backup = fs::canonicalize(&options.backup).context("find the backup directory")?;
    let manifest: Manifest = serde_json::from_reader(regular_file(&backup.join(MANIFEST))?)
        .context("read the backup manifest")?;
    ensure!(manifest.format == FORMAT, "unsupported backup format");
    ensure!(
        manifest.kitsune_version == env!("CARGO_PKG_VERSION"),
        "restore this backup with kit {}",
        manifest.kitsune_version
    );
    let payload = backup.join(PAYLOAD);
    ensure!(
        checksums(&payload)? == manifest.sha256,
        "the backup's checksums do not match"
    );
    for name in KEY_FILES
        .iter()
        .copied()
        .chain([DUMP, CONFIG, CHALLENGE_ENV])
    {
        regular_file(&payload.join(name))?;
    }
    ensure!(
        payload.join("sources").is_dir(),
        "the backup has no source directory"
    );
    let directory = absolute_destination(&options.directory)?;
    ensure!(
        !directory.starts_with(&backup),
        "choose a restore destination outside the backup"
    );
    scaffold(
        &directory,
        InstanceSettings {
            api_image: &manifest.api_image,
            web_image: &manifest.web_image,
            profile: manifest.profile,
            port: options.port,
            metrics_port: options.metrics_port,
            public_origin: options.public_origin.as_deref(),
            skip_pull: options.skip_pull,
            restoring: true,
        },
    )?;
    let lock = lock_configuration(&directory)?;
    if let Err(error) = restore_payload(&directory, &payload) {
        // This is a new project with its own generated identity and empty volumes.
        if run_compose(compose(&directory).args(["down", "--volumes"]), "clean up").is_ok() {
            drop(lock);
            if fs::remove_dir_all(&directory).is_ok() {
                return Err(error);
            }
        }
        return Err(error).context(format!(
            "incomplete restore retained at {}",
            directory.display()
        ));
    }
    fs::remove_file(directory.join(RESTORING)).context("mark the restore complete")?;
    println!(
        "Restored the backup to {}. Use kit up to start the restored instance.",
        directory.display()
    );
    Ok(())
}

fn restore_payload(directory: &Path, payload: &Path) -> Result<()> {
    for (name, mode) in [(CONFIG, 0o644), (CHALLENGE_ENV, 0o600)] {
        let destination = directory.join(name);
        fs::remove_file(&destination)?;
        copy_file(&payload.join(name), &destination, mode)?;
    }
    copy_sources(&payload.join("sources"), &directory.join("sources"), true)?;
    run_compose(
        compose(directory).args(["up", "--detach", "--wait", "--wait-timeout", "120", "db"]),
        "start PostgreSQL for",
    )?;
    run_compose(
        compose(directory)
            .args([
                "exec",
                "-T",
                "db",
                "pg_restore",
                "--single-transaction",
                "--exit-on-error",
                "--no-owner",
                "--no-privileges",
                "-U",
                "kitsune",
                "-d",
                "kitsune",
            ])
            .stdin(regular_file(&payload.join(DUMP))?),
        "restore PostgreSQL for",
    )?;
    for key in KEY_FILES {
        run_compose(
            compose(directory)
                .args([
                    "run",
                    "--rm",
                    "-T",
                    "--no-deps",
                    "--entrypoint",
                    "sh",
                    "api",
                    "-ec",
                    "umask 077; mkdir -p /data/secrets; set -C; cat > \"/data/secrets/$1\"",
                    "restore",
                    key,
                ])
                .stdin(regular_file(&payload.join(key))?),
            "restore API installation credentials for",
        )?;
    }
    run_compose(
        compose(directory).args(["stop", "db"]),
        "stop PostgreSQL for",
    )
}

fn capture(command: &mut Command, destination: &Path, operation: &str) -> Result<()> {
    let file = new_file(destination, 0o600)?;
    run_compose(
        command.stdin(Stdio::null()).stdout(file.try_clone()?),
        operation,
    )?;
    ensure!(
        file.metadata()?.len() > 0,
        "{operation} produced an empty file"
    );
    file.sync_all()
        .with_context(|| format!("save {}", destination.display()))
}

fn absolute_destination(path: &Path) -> Result<PathBuf> {
    let name = path.file_name().context("provide a new directory name")?;
    let parent = path
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    Ok(fs::canonicalize(parent)
        .context("find the destination parent directory")?
        .join(name))
}

fn regular_file(path: &Path) -> Result<File> {
    let metadata =
        fs::symlink_metadata(path).with_context(|| format!("inspect {}", path.display()))?;
    ensure!(
        metadata.is_file(),
        "{} must be a regular file",
        path.display()
    );
    File::open(path).with_context(|| format!("open {}", path.display()))
}

fn new_file(path: &Path, mode: u32) -> Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(mode);
    }
    let file = options
        .open(path)
        .with_context(|| format!("create {}", path.display()))?;
    set_mode(path, mode)?;
    Ok(file)
}

fn set_mode(path: &Path, mode: u32) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        fs::set_permissions(path, fs::Permissions::from_mode(mode))
            .with_context(|| format!("set permissions on {}", path.display()))?;
    }
    #[cfg(not(unix))]
    let _ = (path, mode);
    Ok(())
}

fn copy_file(source: &Path, destination: &Path, mode: u32) -> Result<()> {
    let mut input = regular_file(source)?;
    let mut output = new_file(destination, mode)?;
    io::copy(&mut input, &mut output).with_context(|| format!("copy {}", source.display()))?;
    output
        .sync_all()
        .with_context(|| format!("save {}", destination.display()))
}

fn copy_sources(source: &Path, destination: &Path, restore: bool) -> Result<()> {
    for (path, kind) in directory_entries(source)? {
        let target = destination.join(path.file_name().context("missing source file name")?);
        if kind.is_dir() {
            create_private_directory(&target)?;
            if restore {
                set_mode(&target, 0o755)?;
            }
            copy_sources(&path, &target, restore)?;
        } else {
            copy_file(&path, &target, if restore { 0o644 } else { 0o600 })?;
        }
    }
    Ok(())
}

fn checksums(root: &Path) -> Result<BTreeMap<PathBuf, String>> {
    let mut entries = BTreeMap::new();
    collect_checksums(root, root, &mut entries)?;
    Ok(entries)
}

fn collect_checksums(
    root: &Path,
    directory: &Path,
    entries: &mut BTreeMap<PathBuf, String>,
) -> Result<()> {
    for (path, kind) in directory_entries(directory)? {
        if kind.is_dir() {
            collect_checksums(root, &path, entries)?;
        } else {
            entries.insert(path.strip_prefix(root)?.to_owned(), file_checksum(&path)?);
        }
    }
    Ok(())
}

fn file_checksum(path: &Path) -> Result<String> {
    let mut reader = BufReader::new(regular_file(path)?);
    let mut hasher = Sha256::new();
    loop {
        let bytes = reader.fill_buf()?;
        if bytes.is_empty() {
            break;
        }
        hasher.update(bytes);
        let length = bytes.len();
        reader.consume(length);
    }
    Ok(hex::encode(hasher.finalize()))
}

fn directory_entries(directory: &Path) -> Result<Vec<(PathBuf, fs::FileType)>> {
    ensure!(
        fs::symlink_metadata(directory)
            .with_context(|| format!("inspect {}", directory.display()))?
            .is_dir(),
        "{} must be a directory",
        directory.display()
    );
    fs::read_dir(directory)?
        .map(|entry| {
            let entry = entry?;
            Ok((entry.path(), entry.file_type()?))
        })
        .collect()
}
