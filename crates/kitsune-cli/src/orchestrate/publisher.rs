//! Run publication previews beside the configured container runtime.

use std::{
    collections::BTreeMap,
    env,
    fs::{self, OpenOptions},
    net::SocketAddr,
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::{Context, Result, bail, ensure};
use kitsune_orchestrator::release::{ComposePreview, ImageBuildPlan, Provider, ReleaseSource};
use secrecy::{ExposeSecret as _, SecretString};
use serde::{Deserialize, Serialize};
use tokio::sync::watch;
use uuid::Uuid;

use crate::{config::api_origin, instance, source};

use super::{
    EventTarget, PreviewStack,
    build::{self, BuildSettings},
    checked_response, platform_origin, print_release, relay, runtime,
    service::{run_ssh, shell_words},
};

#[derive(Debug, clap::Args)]
pub(crate) struct PublisherOptions {
    /// Directory created by kit orchestrate init.
    #[arg(long, default_value = ".")]
    directory: PathBuf,
    /// Read the API token from a private file instead of standard input.
    #[arg(long)]
    token_file: Option<PathBuf>,
    /// Seconds to wait for preview readiness.
    #[arg(long, default_value_t = 90, value_parser = clap::value_parser!(u32).range(1..=300))]
    pub(super) wait_seconds: u32,
    /// Seconds between refresh and claim attempts.
    #[arg(long, default_value_t = 5, value_parser = clap::value_parser!(u64).range(1..=300))]
    pub(super) poll_seconds: u64,
    /// Process at most one available job, then exit.
    #[arg(long)]
    once: bool,
}

#[derive(Debug, clap::Args)]
#[command(
    after_help = "Uses the platform URL saved in the current directory or with kit config set-origin <url>."
)]
pub(crate) struct InitOptions {
    /// New directory on the challenge host.
    directory: PathBuf,
    /// Initialize the publisher on the challenge host over SSH.
    #[arg(long)]
    ssh: Option<String>,
    #[arg(long)]
    event: Uuid,
    /// HTTPS or SSH Git remote configured for the event on the platform.
    #[arg(long)]
    remote: String,
    #[arg(long)]
    branch: String,
    /// Existing containerized Buildx builder for automatic image builds.
    #[arg(long, requires = "build_registry")]
    build_builder: Option<String>,
    /// OCI registry and namespace for automatic image builds.
    #[arg(long, requires = "build_builder")]
    build_registry: Option<String>,
    /// Enable running allocated instances on the local Docker or Podman engine.
    #[arg(long, value_enum)]
    runtime_provider: Option<runtime::ComposeEngine>,
    /// Optional label for this challenge host in agent diagnostics.
    #[arg(long, requires = "runtime_provider", value_parser = runtime::agents::name)]
    agent_name: Option<String>,
    /// Public HTTPS origin for the challenge host's TCP relay.
    #[arg(long, requires = "runtime_provider")]
    relay_origin: Option<String>,
    /// Loopback listener for the host-managed reverse proxy.
    #[arg(long, requires = "relay_origin")]
    relay_listen: Option<SocketAddr>,
    /// Dedicated HTTPS base origin for wildcard browser workload hosts.
    #[arg(long, requires = "relay_origin")]
    browser_origin: Option<String>,
    /// Loopback listener for the wildcard HTTPS reverse proxy.
    #[arg(long, requires = "browser_origin")]
    browser_listen: Option<SocketAddr>,
    /// Maximum forwarded KiB per second in each direction of each connection.
    #[arg(long, requires = "relay_origin")]
    bandwidth_kib_per_second: Option<std::num::NonZeroU32>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Connection {
    pub(super) api_origin: String,
    pub(super) event: Uuid,
    pub(super) agent_id: Uuid,
    pub(super) branch: String,
    builds: Option<BuildSettings>,
    runtime_provider: Option<runtime::ComposeEngine>,
    pub(super) relay: Option<relay::Settings>,
    pub(super) agent_name: Option<String>,
}

const CONFIG: &str = "publisher.json";
const MIRROR: &str = "mirror.git";
const INIT_ORIGIN: &str = "KIT_ORCHESTRATE_INIT_ORIGIN";

pub(crate) fn init(options: InitOptions) -> Result<()> {
    if let Some(destination) = options.ssh.as_deref() {
        return init_over_ssh(&options, destination);
    }
    let builds = options
        .build_builder
        .zip(options.build_registry)
        .map(|(builder, registry)| BuildSettings { registry, builder });
    if let Some(builds) = &builds {
        builds.validate()?;
    }
    let origin = match env::var(INIT_ORIGIN) {
        Ok(origin) => api_origin(&origin).context("validate the forwarded platform URL"),
        Err(env::VarError::NotPresent) => platform_origin(None),
        Err(error) => Err(error).context("read the forwarded platform URL"),
    }?;
    let connection = Connection {
        api_origin: origin.clone(),
        event: options.event,
        agent_id: Uuid::new_v4(),
        branch: options.branch,
        builds,
        runtime_provider: options.runtime_provider,
        agent_name: options.agent_name,
        relay: options
            .relay_origin
            .as_deref()
            .map(|relay| {
                relay::Settings::new(
                    relay,
                    options.relay_listen,
                    options.browser_origin.as_deref(),
                    options.browser_listen,
                    &origin,
                )
            })
            .transpose()?,
    };
    let config = serde_json::to_vec_pretty(&connection)?;
    let directory = options.directory;
    instance::create_private_directory(&directory).context("create a new publisher directory")?;
    let result = (|| {
        source::clone_mirror(
            source::Origin::Remote(options.remote),
            &connection.branch,
            &directory.join(MIRROR),
        )?;
        if let Some(rate) = options.bandwidth_kib_per_second {
            super::bandwidth::save(&directory, Some(rate))?;
        }
        fs::write(directory.join(CONFIG), config).context("save the publisher connection")
    })();
    if let Err(error) = result {
        let _ = fs::remove_file(directory.join(CONFIG));
        let _ = fs::remove_file(directory.join(super::bandwidth::CONFIG));
        let _ = fs::remove_dir_all(directory.join(MIRROR));
        let _ = fs::remove_dir(&directory);
        return Err(error);
    }
    println!(
        "Configured publisher at {} for event {} on {}.",
        directory.display(),
        connection.event,
        connection.api_origin
    );
    if let Some(settings) = connection.relay {
        println!(
            "Challenge relay {} uses host upstream http://{}.",
            settings.origin, settings.listen
        );
        if let Some(browser) = settings.browser {
            println!(
                "Browser workload hosts under {} use host upstream http://{}. Configure wildcard DNS and HTTPS on the challenge host.",
                browser.base, browser.listen
            );
        }
    }
    Ok(())
}

fn init_over_ssh(options: &InitOptions, destination: &str) -> Result<()> {
    source::remote_protocol(&options.remote)?;
    let connection = format!("{INIT_ORIGIN}={}", platform_origin(None)?);
    let directory = options
        .directory
        .to_str()
        .context("the remote directory must be valid UTF-8")?;
    let options = [
        ("--event", Some(options.event.to_string())),
        ("--remote", Some(options.remote.clone())),
        ("--branch", Some(options.branch.clone())),
        ("--build-builder", options.build_builder.clone()),
        ("--build-registry", options.build_registry.clone()),
        (
            "--runtime-provider",
            options
                .runtime_provider
                .map(|engine| engine.provider().as_str().to_owned()),
        ),
        ("--agent-name", options.agent_name.clone()),
        ("--relay-origin", options.relay_origin.clone()),
        (
            "--relay-listen",
            options.relay_listen.map(|listen| listen.to_string()),
        ),
        ("--browser-origin", options.browser_origin.clone()),
        (
            "--browser-listen",
            options.browser_listen.map(|listen| listen.to_string()),
        ),
        (
            "--bandwidth-kib-per-second",
            options
                .bandwidth_kib_per_second
                .map(|limit| limit.to_string()),
        ),
    ];
    let flags = options
        .into_iter()
        .filter_map(|(flag, value)| value.map(|value| format!("{flag}={value}")))
        .collect::<Vec<_>>();
    let flags = shell_words(flags.iter().map(String::as_str).chain(["--", directory]));
    let connection = shell_words([connection.as_str()]);
    run_ssh(
        destination,
        "init",
        &format!("env {connection} kit orchestrate init {flags}"),
    )
}

impl Connection {
    pub(super) fn read(directory: &Path) -> Result<(PathBuf, Self)> {
        let directory = fs::canonicalize(directory).context("find the publisher directory")?;
        let mut connection =
            Self::configured(&directory)?.context("run kit orchestrate init first")?;
        connection.api_origin = api_origin(&connection.api_origin)?;
        if let Some(relay) = &mut connection.relay {
            *relay = relay::Settings::new(
                &relay.origin,
                Some(relay.listen),
                relay.browser.as_ref().map(|browser| browser.base.as_str()),
                relay.browser.as_ref().map(|browser| browser.listen),
                &connection.api_origin,
            )?;
        }
        ensure!(
            directory.join(MIRROR).is_dir(),
            "the publisher's Git mirror is missing"
        );
        Ok((directory, connection))
    }

    pub(super) fn configured(directory: &Path) -> Result<Option<Self>> {
        let data = match fs::read(directory.join(CONFIG)) {
            Ok(data) => data,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error).context("open the publisher connection"),
        };
        serde_json::from_slice(&data)
            .map(Some)
            .context("read the publisher connection")
    }

    pub(super) fn mirror(directory: &Path) -> PathBuf {
        directory.join(MIRROR)
    }
}

#[derive(Deserialize)]
struct PlatformSource {
    branch: String,
    commit: String,
}

pub(crate) async fn doctor(directory: &Path) -> Result<()> {
    let (directory, connection) = Connection::read(directory)?;
    let token = source::secrets::read_secret()?;
    let client = instance::client()?;
    let url = format!(
        "{}/api/v1/events/{}/challenge-import",
        connection.api_origin, connection.event
    );
    let response = client
        .get(url)
        .bearer_auth(token.expose_secret())
        .send()
        .await
        .context("reach the Kitsune API")?;
    let linked: PlatformSource = checked_response(response)
        .await?
        .json()
        .await
        .context("read the event's linked source")?;
    let mirror = Connection::mirror(&directory);
    let source = ReleaseSource::validate_branch(&mirror, &connection.branch)?;
    ensure!(
        linked.branch == connection.branch,
        "the platform uses release branch {}. Configure the same branch on both hosts",
        linked.branch
    );
    ensure!(
        linked.commit == source.commit,
        "the platform mirror is at {} and the publisher mirror is at {}. Check the Git mirror on each host",
        linked.commit,
        source.commit
    );
    if let Some(builds) = &connection.builds {
        build::check_builder(builds).await?;
        println!("{} is available for image builds.", builds.builder);
    }
    for (provider, program) in [(Provider::Docker, "docker"), (Provider::Podman, "podman")] {
        if source
            .challenges
            .values()
            .any(|challenge| challenge.provider == Some(provider))
        {
            for args in [&["info"][..], &["compose", "version"][..]] {
                let output = tokio::time::timeout(Duration::from_secs(15), tokio::process::Command::new(program).kill_on_drop(true).args(args).output()).await
                    .with_context(|| format!("{program} connection check timed out"))?
                    .with_context(|| format!("run {program}. Install the engine and its Compose integration on the challenge host"))?;
                ensure!(
                    output.status.success(),
                    "{program} {} failed. {}",
                    args.join(" "),
                    String::from_utf8_lossy(&output.stderr).trim()
                );
            }
            println!("{program} engine and Compose are reachable.");
        }
    }
    println!(
        "Connected to {} for event {} at {}.",
        connection.api_origin, connection.event, source.commit
    );
    Ok(())
}

#[derive(Deserialize)]
struct Claim {
    id: Uuid,
    lease: Uuid,
    challenge: String,
    source_commit: String,
}

#[derive(Serialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
enum Outcome {
    PreviewPassed {
        lease: Uuid,
        artifact_sha256: String,
        built_images: BTreeMap<String, String>,
    },
    BuildFailed {
        lease: Uuid,
    },
    Renew {
        lease: Uuid,
    },
    PreviewFailed {
        lease: Uuid,
    },
    PublicationRejected {
        lease: Uuid,
    },
    Stale {
        lease: Uuid,
    },
    Interrupted {
        lease: Uuid,
    },
}

pub(crate) async fn run(options: PublisherOptions) -> Result<()> {
    let (workspace, connection) = Connection::read(&options.directory)?;
    let mirror = Connection::mirror(&workspace);
    let branch = &connection.branch;
    let token = match options.token_file.as_ref() {
        Some(path) => source::secrets::read_value(
            fs::File::open(path).context("open the publisher token file")?,
        )?,
        None => source::secrets::read_secret()?,
    };
    let url = jobs_url(&connection.api_origin, connection.event);
    let _lock = lock(&workspace)?;
    recover_previews(&workspace).await?;
    let client = instance::client()?;
    let (shutdown, mut shutdown_requested) = watch::channel(false);
    let signal = tokio::spawn(async move {
        if let Err(error) = wait_for_shutdown().await {
            eprintln!("Could not monitor publisher shutdown. {error:#}");
        }
        let _ = shutdown.send(true);
    });
    let runtime_shutdown = shutdown_requested.clone();
    let relay_shutdown = shutdown_requested.clone();
    let publish = async {
        while !*shutdown_requested.borrow() {
            let previews = match PreviewWorkspace::try_open(&workspace) {
                Ok(previews) => previews,
                Err(error) if options.once => return Err(error),
                Err(error) => {
                    eprintln!(
                        "Could not open the publication workspace. Will try again. {error:#}"
                    );
                    None
                }
            };
            if let Some(previews) = previews {
                let ready = async {
                    previews.recover().await?;
                    refresh_mirror(&mirror, branch).await
                };
                let claim = match ready.await {
                    Ok(()) if !*shutdown_requested.borrow() => {
                        claim_job(&client, &url, &token, options.once).await?
                    }
                    Ok(()) => return Ok(()),
                    Err(error) if options.once => return Err(error),
                    Err(error) => {
                        eprintln!(
                            "Could not prepare the publication workspace. Will try again. {error:#}"
                        );
                        None
                    }
                };
                if let Some(claim) = claim {
                    let preview = preview_claim(
                        &mirror,
                        branch,
                        &previews,
                        options.wait_seconds,
                        connection.builds.as_ref(),
                        &claim,
                        &mut shutdown_requested,
                    );
                    let outcome = await_with_lease(preview, &client, &url, &token, &claim).await?;
                    report_outcome(&client, &url, &token, &claim, &outcome)
                        .await
                        .context("an unfinished claim can be reclaimed after its lease expires")?;
                    if matches!(outcome, Outcome::Interrupted { .. }) {
                        return Ok(());
                    }
                }
            } else if options.once {
                bail!("another preview or publication is running. Retry after it finishes");
            }
            if options.once {
                return Ok(());
            }
            tokio::select! {
                () = tokio::time::sleep(Duration::from_secs(options.poll_seconds)) => (),
                _ = shutdown_requested.wait_for(|requested| *requested) => {
                    return Ok(());
                }
            }
        }
        Ok(())
    };
    let result = if let Some(engine) = connection.runtime_provider.filter(|_| !options.once) {
        let runtime = async {
            let (available, reachable) = watch::channel(false);
            let provider = runtime::ProviderConnection { engine, reachable };
            tokio::try_join!(
                runtime::run(
                    &client,
                    &connection,
                    &token,
                    &workspace,
                    provider.clone(),
                    &options,
                    runtime_shutdown.clone()
                ),
                Box::pin(runtime::logs::run(
                    &client,
                    &connection,
                    &token,
                    &workspace,
                    engine,
                    runtime_shutdown.clone()
                )),
                Box::pin(runtime::health::run(
                    &client,
                    &connection,
                    &token,
                    &workspace,
                    provider,
                    runtime_shutdown.clone()
                )),
                Box::pin(runtime::agents::heartbeat(
                    &client,
                    &connection,
                    &token,
                    engine,
                    available,
                    runtime_shutdown
                )),
            )
            .map(|_| ())
        };
        if let Some(settings) = &connection.relay {
            let relay = relay::serve(
                settings,
                &connection,
                &token,
                &workspace,
                client.clone(),
                engine,
                relay_shutdown,
            );
            tokio::try_join!(publish, runtime, relay).map(|_| ())
        } else {
            tokio::try_join!(publish, runtime).map(|_| ())
        }
    } else {
        publish.await
    };
    signal.abort();
    if result.is_err()
        && let Ok(Some(previews)) = PreviewWorkspace::try_open(&workspace)
        && let Err(error) = previews.recover().await
    {
        eprintln!("Could not remove the interrupted preview. {error:#}");
    }
    result
}

async fn await_with_lease(
    work: impl Future<Output = Result<Outcome>>,
    client: &reqwest::Client,
    url: &str,
    token: &SecretString,
    claim: &Claim,
) -> Result<Outcome> {
    let mut work = std::pin::pin!(work);
    let period = Duration::from_mins(2);
    let mut heartbeat = tokio::time::interval_at(tokio::time::Instant::now() + period, period);
    let url = format!("{url}/{}", claim.id);
    loop {
        tokio::select! {
            outcome = &mut work => return outcome,
            _ = heartbeat.tick() => {
                let response = send_outcome(client, &url, token, &Outcome::Renew { lease: claim.lease }).await?;
                checked_response(response).await.context("renew the publication claim")?;
            }
        }
    }
}

async fn refresh_mirror(mirror: &Path, branch: &str) -> Result<()> {
    let mirror = mirror.to_path_buf();
    let branch = branch.to_owned();
    tokio::task::spawn_blocking(move || source::fetch_mirror(&mirror, &branch))
        .await
        .context("wait for the release mirror refresh")?
}

pub(super) struct PreviewWorkspace<'a> {
    pub(super) publisher: &'a Path,
    pub(super) projects: PathBuf,
    _lock: fs::File,
}

impl<'a> PreviewWorkspace<'a> {
    pub(super) async fn open(publisher: &'a Path) -> Result<Self> {
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                if let Some(workspace) = Self::try_open(publisher)? {
                    return Ok(workspace);
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        })
        .await
        .context("another preview or publication is running. Retry after it finishes")?
    }

    fn try_open(publisher: &'a Path) -> Result<Option<Self>> {
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(publisher.join("previews.lock"))?;
        match lock.try_lock() {
            Ok(()) => (),
            Err(fs::TryLockError::WouldBlock) => return Ok(None),
            Err(fs::TryLockError::Error(error)) => {
                return Err(error).context("lock the preview workspace");
            }
        }
        let projects = publisher.join("previews");
        match instance::create_private_directory(&projects) {
            Ok(()) => (),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                ensure!(
                    fs::symlink_metadata(&projects)?.is_dir(),
                    "the preview path must be a directory"
                );
            }
            Err(error) => return Err(error).context("create the preview workspace"),
        }
        Ok(Some(Self {
            publisher,
            projects,
            _lock: lock,
        }))
    }

    pub(super) async fn recover(&self) -> Result<()> {
        recover_previews(&self.projects).await
    }
}

fn lock(directory: &Path) -> Result<fs::File> {
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(directory.join("lock"))?;
    lock.try_lock()
        .context("another command is using this publisher directory")?;
    Ok(lock)
}

async fn claim_job(
    client: &reqwest::Client,
    url: &str,
    token: &SecretString,
    once: bool,
) -> Result<Option<Claim>> {
    let result = client
        .post(format!("{url}/claim"))
        .bearer_auth(token.expose_secret())
        .send()
        .await;
    let response = match result {
        Ok(response) => response,
        Err(error) if !once => {
            eprintln!("Could not reach Kitsune. Will check for work again. {error}");
            return Ok(None);
        }
        Err(error) => return Err(error).context("claim a publication from the Kitsune API"),
    };
    if !once
        && (response.status().is_server_error()
            || response.status() == reqwest::StatusCode::TOO_MANY_REQUESTS)
    {
        eprintln!(
            "Kitsune returned HTTP {}. Will check for work again.",
            response.status()
        );
        return Ok(None);
    }
    let response = checked_response(response).await?;
    if response.status() == reqwest::StatusCode::NO_CONTENT {
        return Ok(None);
    }
    Ok(Some(
        response
            .json()
            .await
            .context("read the publication claim")?,
    ))
}

async fn wait_for_shutdown() -> Result<()> {
    #[cfg(unix)]
    {
        let mut terminate =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
        tokio::select! {
            result = tokio::signal::ctrl_c() => result?,
            _ = terminate.recv() => (),
        }
    }
    #[cfg(not(unix))]
    tokio::signal::ctrl_c().await?;
    Ok(())
}

#[derive(Debug, clap::Subcommand)]
pub(crate) enum PublicationCommand {
    /// List recent publication jobs. Pipe an event token with challenge_manage on stdin.
    List(EventTarget),
    /// Inspect a job by ID, including the failure or published release.
    Status {
        #[command(flatten)]
        target: EventTarget,
        #[arg(long)]
        job: Uuid,
    },
    /// Requeue an eligible failure. Pipe an event token with challenge_manage and instance_manage on stdin.
    Retry {
        #[command(flatten)]
        target: EventTarget,
        #[arg(long)]
        job: Uuid,
    },
}

pub(crate) async fn publication(command: PublicationCommand) -> Result<()> {
    let (target, suffix, method) = match command {
        PublicationCommand::List(target) => (target, String::new(), reqwest::Method::GET),
        PublicationCommand::Status { target, job } => {
            (target, format!("/{job}"), reqwest::Method::GET)
        }
        PublicationCommand::Retry { target, job } => {
            (target, format!("/{job}/retry"), reqwest::Method::POST)
        }
    };
    let origin = platform_origin(target.directory.as_deref())?;
    let url = format!("{}{suffix}", jobs_url(&origin, target.event));
    let token = source::secrets::read_secret()?;
    let response = instance::client()?
        .request(method, url)
        .bearer_auth(token.expose_secret())
        .send()
        .await
        .context("reach the Kitsune publication API")?;
    print_release(response).await
}

fn jobs_url(origin: &str, event: Uuid) -> String {
    format!("{origin}/api/v1/events/{event}/challenge-source/publication-jobs")
}

async fn preview_claim(
    repository: &Path,
    branch: &str,
    workspace: &PreviewWorkspace<'_>,
    wait_seconds: u32,
    build_settings: Option<&BuildSettings>,
    claim: &Claim,
    shutdown: &mut watch::Receiver<bool>,
) -> Result<Outcome> {
    if *shutdown.borrow() {
        return Ok(Outcome::Interrupted { lease: claim.lease });
    }
    let current = ReleaseSource::branch_tip(repository, branch)?;
    if current != claim.source_commit {
        return Ok(Outcome::Stale { lease: claim.lease });
    }
    let plan = ImageBuildPlan::load(repository, &claim.source_commit, &claim.challenge)?;
    let built_images = if plan.inputs.is_empty() {
        BTreeMap::new()
    } else {
        let Some(settings) = build_settings else {
            eprintln!(
                "Publication {} requires a challenge image builder and registry.",
                claim.id
            );
            return Ok(Outcome::BuildFailed { lease: claim.lease });
        };
        tokio::select! {
            result = build::build(repository, &plan, settings, 600) => match result {
                Ok(images) => images,
                Err(error) => {
                    eprintln!("Publication {} failed to build images. {error:#}", claim.id);
                    return Ok(Outcome::BuildFailed { lease: claim.lease });
                }
            },
            _ = shutdown.wait_for(|requested| *requested) => return Ok(Outcome::Interrupted { lease: claim.lease }),
        }
    };
    let definition = match ComposePreview::load_with_images(
        repository,
        &claim.source_commit,
        &claim.challenge,
        &built_images,
    ) {
        Ok(definition) => definition,
        Err(error) => {
            eprintln!(
                "Publication {} could not prepare its preview. {error}",
                claim.id
            );
            return Ok(Outcome::PreviewFailed { lease: claim.lease });
        }
    };
    let stack = match PreviewStack::prepare(&definition, Some(workspace)) {
        Ok(stack) => stack,
        Err(error) => {
            eprintln!(
                "Publication {} could not prepare its preview. {error:#}",
                claim.id
            );
            return Ok(Outcome::PreviewFailed { lease: claim.lease });
        }
    };
    let result = tokio::select! {
        result = stack.verify(&definition, wait_seconds) => Some(result),
        _ = shutdown.wait_for(|requested| *requested) => None,
    };
    if let Err(error) = stack.clean().await {
        eprintln!(
            "Publication {} could not remove its preview. {error:#}",
            claim.id
        );
        return Ok(Outcome::PreviewFailed { lease: claim.lease });
    }
    match result {
        Some(Ok(())) => {
            refresh_mirror(repository, branch).await?;
            if ReleaseSource::branch_tip(repository, branch)? != claim.source_commit {
                return Ok(Outcome::Stale { lease: claim.lease });
            }
            Ok(Outcome::PreviewPassed {
                lease: claim.lease,
                artifact_sha256: definition.digest()?,
                built_images,
            })
        }
        Some(Err(error)) => {
            eprintln!("Publication {} failed its preview. {error:#}", claim.id);
            Ok(Outcome::PreviewFailed { lease: claim.lease })
        }
        None => Ok(Outcome::Interrupted { lease: claim.lease }),
    }
}

async fn report_outcome(
    client: &reqwest::Client,
    url: &str,
    token: &SecretString,
    claim: &Claim,
    outcome: &Outcome,
) -> Result<()> {
    let url = format!("{url}/{}", claim.id);
    let mut response = send_outcome(client, &url, token, outcome).await?;
    for _ in 0..2 {
        if response.status() != reqwest::StatusCode::SERVICE_UNAVAILABLE {
            break;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
        response = send_outcome(client, &url, token, outcome).await?;
    }
    match response.status() {
        reqwest::StatusCode::NO_CONTENT => {
            eprintln!("Recorded outcome for publication {}", claim.id);
            Ok(())
        }
        reqwest::StatusCode::CONFLICT | reqwest::StatusCode::UNPROCESSABLE_ENTITY
            if matches!(outcome, Outcome::PreviewPassed { .. }) =>
        {
            let error = checked_response(response).await.unwrap_err();
            eprintln!("Publication {} was rejected by Kitsune. {error}", claim.id);
            let response = send_outcome(
                client,
                &url,
                token,
                &Outcome::PublicationRejected { lease: claim.lease },
            )
            .await?;
            checked_response(response).await?;
            Ok(())
        }
        _ => print_release(response).await,
    }
}

async fn send_outcome(
    client: &reqwest::Client,
    url: &str,
    token: &SecretString,
    outcome: &Outcome,
) -> Result<reqwest::Response> {
    client
        .put(url)
        .bearer_auth(token.expose_secret())
        .json(outcome)
        .send()
        .await
        .context("report the preview result to Kitsune")
}

async fn recover_previews(workspace: &Path) -> Result<()> {
    for entry in fs::read_dir(workspace)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(project) = name.to_str() else {
            continue;
        };
        if !entry.file_type()?.is_dir() {
            continue;
        }
        let generated_name = |prefix| {
            project.strip_prefix(prefix).is_some_and(|suffix| {
                Uuid::parse_str(suffix).is_ok_and(|id| id.simple().to_string() == suffix)
            })
        };
        let directory = entry.path();
        if generated_name(".compose-") {
            fs::remove_dir_all(directory)
                .context("remove an interrupted project staging directory")?;
            continue;
        }
        if !generated_name("kitsune-preview-") {
            continue;
        }
        let program = match fs::read_to_string(directory.join("engine")) {
            Ok(engine) if engine == "docker" => "docker",
            Ok(engine) if engine == "podman" => "podman",
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                fs::remove_dir_all(&directory)?;
                continue;
            }
            _ => bail!("could not read the engine for preview {project}"),
        };
        let stack = PreviewStack {
            directory,
            project: project.into(),
            program,
        };
        stack.clean().await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn preview_recovery_does_not_touch_the_agent_workspace() {
        let root = std::env::temp_dir().join(format!("kit-preview-{}", Uuid::new_v4()));
        instance::create_private_directory(&root).unwrap();
        let agent = lock(&root).unwrap();
        let preview = PreviewWorkspace::try_open(&root).unwrap().unwrap();
        assert!(PreviewWorkspace::try_open(&root).unwrap().is_none());
        let staging = format!(".compose-{}", Uuid::new_v4().simple());
        let instance = root.join(&staging);
        fs::create_dir(&instance).unwrap();
        let interrupted_preview = preview.projects.join(&staging);
        fs::create_dir(&interrupted_preview).unwrap();
        preview.recover().await.unwrap();
        assert!(instance.exists());
        assert!(!interrupted_preview.exists());
        drop(preview);
        assert!(PreviewWorkspace::try_open(&root).unwrap().is_some());
        drop(agent);
        fs::remove_dir_all(root).unwrap();
    }
}
