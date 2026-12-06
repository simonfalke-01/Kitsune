//! Local instance scaffolding and Compose lifecycle.

pub(crate) mod metrics;
pub(crate) mod profile;
pub(crate) mod recovery;

use std::{
    collections::BTreeMap,
    fs::{self, DirBuilder, File, OpenOptions},
    io::{self, BufRead, IsTerminal as _, Write},
    num::NonZeroU16,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

use anyhow::{Context, Result, ensure};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::database::parse_dotenv_content;

const COMPOSE: &str = include_str!("instance/compose.yaml");
const SCALE_COMPOSE: &str = include_str!("instance/compose.scale.yaml");
pub(crate) const CHALLENGE_ENV: &str = ".challenge.env";
const CONFIG: &str = "profile = \"lean\"\nlisten = \"0.0.0.0:3001\"\ndata_dir = \"/data\"\n";
const DEFAULT_PORT: NonZeroU16 = NonZeroU16::new(3000).unwrap();
const RESTORING: &str = ".kit-restore-incomplete";
const VARIABLES: &[&str] = &[
    "KIT_INSTANCE_ID",
    "KIT_INSTANCE_DATABASE_PASSWORD",
    "KIT_INSTANCE_API_IMAGE",
    "KIT_INSTANCE_WEB_IMAGE",
    "KIT_INSTANCE_PORT",
    "KIT_INSTANCE_PUBLIC_ORIGIN",
    "KIT_INSTANCE_SECURE_COOKIES",
    "COMPOSE_PROJECT_NAME",
];

#[derive(Debug, clap::Args)]
pub(crate) struct InitOptions {
    /// New directory for the Kitsune instance. Prompts when omitted in a terminal.
    directory: Option<PathBuf>,
    /// Kitsune API release image name, tag or digest.
    #[arg(long, env = "KITSUNE_API_IMAGE")]
    api_image: Option<String>,
    /// Matching Kitsune web release image built for http://api:3001.
    #[arg(long, env = "KITSUNE_WEB_IMAGE")]
    web_image: Option<String>,
    /// Create the instance files without pulling the images first.
    #[arg(long)]
    skip_pull: bool,
    /// Local HTTP port for the web app.
    #[arg(long)]
    port: Option<NonZeroU16>,
    /// Optional loopback port for the private Prometheus listener.
    #[arg(long)]
    metrics_port: Option<NonZeroU16>,
    /// Public HTTPS origin when the host manages its own reverse proxy.
    #[arg(long)]
    public_origin: Option<String>,
    /// Lean uses local adapters. Scale enables Redis and NATS JetStream.
    #[arg(long, value_enum)]
    profile: Option<PerformanceProfile>,
    /// Skip prompts and use the default for any omitted option.
    #[arg(short, long)]
    yes: bool,
}

#[derive(Debug, clap::Args)]
pub(crate) struct LogsOptions {
    /// Directory created by kit init.
    #[arg(long, default_value = ".")]
    directory: PathBuf,
    /// Show logs for this service. Repeat to select multiple services.
    #[arg(long)]
    service: Vec<String>,
    /// Recent lines to show per service.
    #[arg(long, default_value_t = 100)]
    tail: u32,
    /// Follow new log entries.
    #[arg(long)]
    follow: bool,
    /// Show logs since a timestamp or duration such as 15m.
    #[arg(long)]
    since: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, clap::ValueEnum, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum PerformanceProfile {
    #[default]
    Lean,
    Scale,
}

struct InstanceSettings<'a> {
    api_image: &'a str,
    web_image: &'a str,
    port: NonZeroU16,
    metrics_port: Option<NonZeroU16>,
    public_origin: Option<&'a str>,
    skip_pull: bool,
    profile: PerformanceProfile,
    restoring: bool,
}

pub(crate) fn init(mut options: InitOptions) -> Result<()> {
    let stdin = io::stdin();
    let stderr = io::stderr();
    if !options.yes && stdin.is_terminal() && stderr.is_terminal() {
        setup_prompts(&mut options, &mut stdin.lock(), &mut stderr.lock())?;
    }
    let directory = options
        .directory
        .as_deref()
        .context("specify an instance directory with kit init <directory>")?;
    let api_image = options
        .api_image
        .as_deref()
        .or(option_env!("KIT_BUILD_API_IMAGE"))
        .context("no API release image embedded. Supply --api-image or KITSUNE_API_IMAGE.")?;
    let web_image = options
        .web_image
        .as_deref()
        .or(option_env!("KIT_BUILD_WEB_IMAGE"))
        .context("no web release image embedded. Supply --web-image or KITSUNE_WEB_IMAGE.")?;
    scaffold(
        directory,
        InstanceSettings {
            api_image,
            web_image,
            port: options.port.unwrap_or(DEFAULT_PORT),
            metrics_port: options.metrics_port,
            public_origin: options.public_origin.as_deref(),
            skip_pull: options.skip_pull,
            profile: options.profile.unwrap_or_default(),
            restoring: false,
        },
    )
}

fn setup_prompts(
    options: &mut InitOptions,
    input: &mut impl BufRead,
    output: &mut impl Write,
) -> Result<()> {
    if options.directory.is_none() {
        let directory = prompt(input, output, "Instance directory [kitsune]", "kitsune")?;
        options.directory = Some(directory.into());
    }
    if options.profile.is_none() {
        writeln!(output, "Performance profiles")?;
        writeln!(output, "  1. Lean   Built-in cache and event bus")?;
        writeln!(output, "  2. Scale  Redis cache and NATS JetStream")?;
        loop {
            let choice = prompt(input, output, "Performance profile [1]", "1")?;
            options.profile = match choice.to_ascii_lowercase().as_str() {
                "1" | "lean" => Some(PerformanceProfile::Lean),
                "2" | "scale" => Some(PerformanceProfile::Scale),
                _ => None,
            };
            if options.profile.is_some() {
                break;
            }
            writeln!(output, "Choose lean or scale.")?;
        }
    }
    while options.port.is_none() {
        let port = prompt(input, output, "Local web port [3000]", "3000")?;
        match port.parse() {
            Ok(port) => options.port = Some(port),
            Err(_) => writeln!(output, "Enter a port from 1 to 65535.")?,
        }
    }
    if options.metrics_port.is_none() {
        loop {
            let port = prompt(input, output, "Local Prometheus port [disabled]", "")?;
            if port.is_empty() {
                break;
            }
            match port.parse::<NonZeroU16>() {
                Ok(port) if Some(port) != options.port => {
                    options.metrics_port = Some(port);
                    break;
                }
                _ => writeln!(
                    output,
                    "Enter a port from 1 to 65535 other than the web port."
                )?,
            }
        }
    }
    if options.public_origin.is_none() {
        loop {
            let origin = prompt(input, output, "Public HTTPS origin [local only]", "")?;
            if origin.is_empty() {
                break;
            }
            match https_origin(&origin) {
                Ok(origin) => {
                    options.public_origin = Some(origin);
                    break;
                }
                Err(_) => writeln!(
                    output,
                    "Enter an HTTPS origin such as https://ctf.example.org."
                )?,
            }
        }
    }
    Ok(())
}

fn prompt(
    input: &mut impl BufRead,
    output: &mut impl Write,
    label: &str,
    default: &str,
) -> Result<String> {
    write!(output, "{label}: ")?;
    output.flush()?;
    let mut answer = String::new();
    ensure!(
        input.read_line(&mut answer)? > 0,
        "setup cancelled before all choices were provided"
    );
    let answer = answer.trim();
    Ok(if answer.is_empty() { default } else { answer }.to_owned())
}

fn scaffold(
    directory: &Path,
    InstanceSettings {
        api_image,
        web_image,
        port,
        metrics_port,
        public_origin,
        skip_pull,
        profile,
        restoring,
    }: InstanceSettings<'_>,
) -> Result<()> {
    validate_image(api_image)?;
    validate_image(web_image)?;
    if let Some(metrics_port) = metrics_port {
        metrics::validate_ports(port, metrics_port)?;
    }
    let secure_cookies = public_origin.is_some();
    let origin = match public_origin {
        Some(origin) => https_origin(origin)?,
        None => format!("http://localhost:{port}"),
    };
    match fs::symlink_metadata(directory) {
        Ok(_) => anyhow::bail!("instance directory {} already exists", directory.display()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error).context("check the instance directory"),
    }
    let parent = directory
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    ensure!(
        parent.is_dir(),
        "the parent of the instance directory must exist"
    );
    if !skip_pull {
        pull_image(api_image)?;
        if web_image != api_image {
            pull_image(web_image)?;
        }
    }
    let id = Uuid::new_v4().simple().to_string();
    let password = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    let environment = format!(
        "KIT_INSTANCE_ID={id}\nKIT_INSTANCE_DATABASE_PASSWORD={password}\n\
         KIT_INSTANCE_API_IMAGE={api_image}\nKIT_INSTANCE_WEB_IMAGE={web_image}\nKIT_INSTANCE_PORT={port}\n\
         KIT_INSTANCE_PUBLIC_ORIGIN={origin}\nKIT_INSTANCE_SECURE_COOKIES={secure_cookies}\n"
    );

    create_private_directory(directory)
        .with_context(|| format!("create a new instance directory at {}", directory.display()))?;

    let mut files = vec![
        (
            ".gitignore",
            ".env\n/.challenge.env\n/.challenge.env.*\n/sources/\n/.kit-config.lock\n/.kit-restore-incomplete\n",
            0o644,
        ),
        ("kit.toml", CONFIG, 0o644),
        (".env", environment.as_str(), 0o600),
        (CHALLENGE_ENV, "", 0o600),
        ("compose.yaml", COMPOSE, 0o644),
        (
            "git-sources.conf",
            "[safe]\n\tdirectory = /challenge-sources/*\n",
            0o644,
        ),
    ];
    if matches!(profile, PerformanceProfile::Scale) {
        files.push((profile::OVERLAY, SCALE_COMPOSE, 0o644));
    }
    let metrics_overlay = metrics_port.map(metrics::overlay);
    if let Some(overlay) = metrics_overlay.as_deref() {
        files.push((metrics::OVERLAY, overlay, 0o644));
    }
    if restoring {
        files.insert(0, (RESTORING, "", 0o600));
    }
    let mut created = Vec::new();
    let result: Result<()> = (|| {
        fs::create_dir(directory.join("sources")).context("create the Git source directory")?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            fs::set_permissions(directory.join("sources"), fs::Permissions::from_mode(0o755))?;
        }
        for (name, contents, mode) in files {
            let path = directory.join(name);
            let mut options = OpenOptions::new();
            options.create_new(true).write(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt as _;
                options.mode(mode);
            }
            #[cfg(not(unix))]
            let _ = mode;
            let mut file = options
                .open(&path)
                .with_context(|| format!("create {}", path.display()))?;
            created.push(path);
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt as _;
                file.set_permissions(fs::Permissions::from_mode(mode))?;
            }
            file.write_all(contents.as_bytes())
                .with_context(|| format!("write {name}"))?;
        }
        Ok(())
    })();
    if let Err(error) = result {
        for path in created {
            let _ = fs::remove_file(path);
        }
        let _ = fs::remove_dir(directory.join("sources"));
        let _ = fs::remove_dir(directory);
        return Err(error);
    }
    if !restoring {
        println!(
            "Created Kitsune instance at {} for {origin}",
            directory.display()
        );
    }
    if secure_cookies {
        println!("Host reverse proxy upstream is http://127.0.0.1:{port}");
    }
    if let Some(port) = metrics_port {
        println!("Metrics endpoint is http://127.0.0.1:{port}/metrics");
    }
    if matches!(profile, PerformanceProfile::Scale) {
        println!("Scale profile enables Redis and NATS JetStream");
    }
    Ok(())
}

pub(crate) fn create_private_directory(directory: &Path) -> std::io::Result<()> {
    let mut builder = DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt as _;
        builder.mode(0o700);
    }
    builder.create(directory)
}

fn https_origin(origin: &str) -> Result<String> {
    let url = reqwest::Url::parse(origin).context("parse the public HTTPS origin")?;
    ensure!(
        url.scheme() == "https"
            && url.domain().is_some()
            && url.username().is_empty()
            && url.password().is_none()
            && url.path() == "/"
            && url.query().is_none()
            && url.fragment().is_none(),
        "provide a public HTTPS origin with a hostname and optional port"
    );
    Ok(url.origin().ascii_serialization())
}

fn validate_image(image: &str) -> Result<()> {
    ensure!(
        image
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphanumeric)
            && image.len() <= 512
            && image.bytes().all(|character| {
                character.is_ascii_alphanumeric()
                    || matches!(character, b'.' | b'/' | b':' | b'_' | b'-' | b'@')
            }),
        "provide an OCI image name with an optional tag or digest"
    );
    Ok(())
}

fn pull_image(image: &str) -> Result<()> {
    let status = Command::new("docker")
        .args(["image", "pull", "--", image])
        .status()
        .context("run Docker image pull. Install Docker and start its engine.")?;
    ensure!(
        status.success(),
        "could not pull {image} ({status}). Sign in to the registry if the image is private, then retry."
    );
    Ok(())
}

pub(crate) fn up(directory: &Path, wait_seconds: u32) -> Result<()> {
    let directory = instance_directory(directory)?;
    let _lock = lock_configuration(&directory)?;
    ensure!(
        !directory.join(RESTORING).exists(),
        "the restore is incomplete. Restore the backup into a new directory."
    );
    let configuration =
        fs::read(directory.join("kit.toml")).context("read the instance configuration")?;
    run_compose(
        compose(&directory)
            .env(
                "KIT_INSTANCE_CONFIG_SHA",
                hex::encode(Sha256::digest(configuration)),
            )
            .args([
                "up",
                "--detach",
                "--remove-orphans",
                "--wait",
                "--wait-timeout",
            ])
            .arg(wait_seconds.to_string()),
        "start",
    )
}

pub(crate) fn down(directory: &Path) -> Result<()> {
    let directory = instance_directory(directory)?;
    let _lock = lock_configuration(&directory)?;
    let mut command = compose(&directory);
    if let Some(overlay) = profile::old_scale_overlay(&directory) {
        command.args(["--file", overlay]);
    }
    run_compose(command.arg("stop"), "stop")
}

pub(crate) fn status(directory: &Path) -> Result<()> {
    let directory = instance_directory(directory)?;
    run_compose(
        compose(&directory).args(["ps", "--all"]),
        "read the status of",
    )
}

pub(crate) fn logs(options: LogsOptions) -> Result<()> {
    let directory = instance_directory(&options.directory)?;
    let mut command = compose(&directory);
    if let Some(overlay) = profile::old_scale_overlay(&directory) {
        command.args(["--file", overlay]);
    }
    command
        .args(["logs", "--tail"])
        .arg(options.tail.to_string());
    if options.follow {
        command.arg("--follow");
    }
    if let Some(since) = options.since {
        command.arg(format!("--since={since}"));
    }
    command.arg("--").args(options.service);
    run_compose(&mut command, "read logs for")
}

fn compose(directory: &Path) -> Command {
    let mut command = Command::new("docker");
    for key in VARIABLES {
        command.env_remove(key);
    }
    command
        .env_remove("KIT_INSTANCE_CONFIG_SHA")
        .current_dir(directory)
        .args(["compose", "--project-directory"])
        .arg(directory)
        .args(["--file", "compose.yaml", "--env-file", ".env"]);
    if directory.join(profile::OVERLAY).is_file() {
        command.args(["--file", profile::OVERLAY]);
    }
    if directory.join(metrics::OVERLAY).is_file() {
        command.args(["--file", metrics::OVERLAY]);
    }
    command
}

fn run_compose(command: &mut Command, operation: &str) -> Result<()> {
    let status = command.status().context(
        "run Docker Compose. Install Docker with the Compose plugin and start its engine.",
    )?;
    ensure!(
        status.success(),
        "Docker Compose could not {operation} the Kitsune instance ({status})"
    );
    Ok(())
}

pub(crate) fn lock_configuration(directory: &Path) -> Result<File> {
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(directory.join(".kit-config.lock"))?;
    lock.lock().context("lock the instance configuration")?;
    Ok(lock)
}

pub(crate) fn instance_directory(directory: &Path) -> Result<PathBuf> {
    let directory = fs::canonicalize(directory).context("find the instance directory")?;
    ensure!(
        directory.join("compose.yaml").is_file()
            && directory.join("kit.toml").is_file()
            && directory.join(".env").is_file(),
        "expected an instance directory created by kit init"
    );
    Ok(directory)
}

pub(crate) fn origin(directory: &Path) -> Result<String> {
    let values = instance_environment(directory)?;
    let port: NonZeroU16 = values
        .get("KIT_INSTANCE_PORT")
        .context("the instance environment is missing KIT_INSTANCE_PORT")?
        .parse()
        .context("the instance web port must be an integer from 1 to 65535")?;
    Ok(format!("http://localhost:{port}"))
}

pub(crate) fn public_origin(directory: &Path) -> Result<String> {
    instance_environment(directory)?
        .remove("KIT_INSTANCE_PUBLIC_ORIGIN")
        .context("the instance environment is missing KIT_INSTANCE_PUBLIC_ORIGIN")
}

fn instance_environment(directory: &Path) -> Result<BTreeMap<String, String>> {
    let environment = fs::read_to_string(instance_directory(directory)?.join(".env"))
        .context("read the instance environment")?;
    Ok(parse_dotenv_content(&environment))
}

pub(crate) fn client() -> Result<Client> {
    Ok(Client::builder()
        .timeout(Duration::from_secs(15))
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .build()?)
}

pub(crate) async fn doctor(directory: &Path) -> Result<()> {
    let origin = origin(directory)?;
    let client = client()?;
    let ready = client
        .get(format!("{origin}/ready"))
        .send()
        .await
        .context("reach the local Kitsune instance. Start it with kit up.")?;
    ensure!(
        ready.status().is_success(),
        "Kitsune readiness check returned HTTP {}. Check the API and PostgreSQL containers.",
        ready.status()
    );
    let ready: serde_json::Value = ready.json().await.context("read the readiness report")?;
    ensure!(
        ready["status"] == "ready" && ready["postgres"] == "ready",
        "Kitsune readiness did not confirm PostgreSQL is ready."
    );
    println!("Kitsune API and PostgreSQL are ready at {origin}");
    let setup = client
        .get(format!("{origin}/api/v1/setup"))
        .send()
        .await?
        .error_for_status()?;
    let setup: serde_json::Value = setup.json().await.context("read first-run setup status")?;
    let required = setup["required"]
        .as_bool()
        .context("invalid first-run setup status")?;
    if required {
        println!("First-run setup is required. Run kit admin create.");
    } else {
        println!("First-run setup is complete.");
    }
    Ok(())
}
