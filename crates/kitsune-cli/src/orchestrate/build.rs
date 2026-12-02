//! Build immutable OCI images from a challenge's committed inputs.

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

use anyhow::{Context, Result, ensure};
use kitsune_orchestrator::release::{ImageBuildInput, ImageBuildPlan};
use serde::{Deserialize, Serialize};
use tokio::{process::Command, time};
use uuid::Uuid;

use crate::instance;

#[derive(Debug, clap::Args)]
pub(crate) struct BuildOptions {
    /// Local Git checkout or bare mirror.
    #[arg(long, default_value = ".")]
    repository: PathBuf,
    /// Full Git commit object ID.
    #[arg(long)]
    commit: String,
    #[arg(long)]
    challenge: String,
    /// OCI registry and namespace for challenge images, such as registry.example.org/event.
    #[arg(long)]
    registry: String,
    /// Existing Buildx builder using the docker-container driver.
    #[arg(long)]
    builder: String,
    /// Seconds allowed for each image build and upload.
    #[arg(long, default_value_t = 600, value_parser = clap::value_parser!(u64).range(1..=3600))]
    wait_seconds: u64,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct BuiltImages {
    source_commit: String,
    challenge: String,
    images: BTreeMap<String, String>,
}

#[derive(Deserialize, Serialize)]
pub(super) struct BuildSettings {
    pub(super) registry: String,
    pub(super) builder: String,
}

impl BuildSettings {
    pub(super) fn validate(&self) -> Result<()> {
        registry_prefix(&self.registry)?;
        ensure!(
            !self.builder.is_empty()
                && self
                    .builder
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_')),
            "provide the name of an isolated Buildx builder"
        );
        Ok(())
    }
}

pub(super) fn read_receipt(
    path: Option<&Path>,
    commit: &str,
    challenge: &str,
) -> Result<BTreeMap<String, String>> {
    let Some(path) = path else {
        return Ok(BTreeMap::new());
    };
    let receipt: BuiltImages =
        serde_json::from_reader(fs::File::open(path).context("open the build receipt")?)
            .context("read the build receipt produced by kit orchestrate build")?;
    ensure!(
        receipt.source_commit.eq_ignore_ascii_case(commit) && receipt.challenge == challenge,
        "the build receipt is for a different commit or challenge"
    );
    Ok(receipt.images)
}

pub(crate) async fn run(options: BuildOptions) -> Result<()> {
    let plan = ImageBuildPlan::load(&options.repository, &options.commit, &options.challenge)?;
    ensure!(
        !plan.inputs.is_empty(),
        "the challenge declares no image builds"
    );
    let settings = BuildSettings {
        registry: options.registry,
        builder: options.builder,
    };
    let images = build(&options.repository, &plan, &settings, options.wait_seconds).await?;
    let receipt = BuiltImages {
        source_commit: plan.commit,
        challenge: plan.challenge,
        images,
    };
    println!("{}", serde_json::to_string_pretty(&receipt)?);
    Ok(())
}

pub(super) async fn check_builder(settings: &BuildSettings) -> Result<()> {
    settings.validate()?;
    let inspected = time::timeout(
        Duration::from_secs(30),
        docker()
            .args(["buildx", "inspect", "--", &settings.builder])
            .output(),
    )
    .await
    .context("Buildx builder inspection timed out")?
    .context("inspect the Buildx builder")?;
    ensure!(
        inspected.status.success(),
        "could not inspect the Buildx builder. {}",
        String::from_utf8_lossy(&inspected.stderr).trim()
    );
    ensure!(
        std::str::from_utf8(&inspected.stdout)?.lines().any(|line| {
            line.strip_prefix("Driver:")
                .is_some_and(|driver| driver.trim() == "docker-container")
        }),
        "select an isolated docker-container Buildx builder"
    );
    Ok(())
}

pub(super) async fn build(
    repository: &Path,
    plan: &ImageBuildPlan,
    settings: &BuildSettings,
    seconds: u64,
) -> Result<BTreeMap<String, String>> {
    check_builder(settings).await?;
    let path = std::env::temp_dir().join(format!("kitsune-build-{}", Uuid::new_v4().simple()));
    instance::create_private_directory(&path).context("create a private build directory")?;
    let workspace = BuildWorkspace(path);
    let mut images = BTreeMap::new();
    for input in &plan.inputs {
        let image = format!("{}/{}/{}", settings.registry, plan.challenge, input.image);
        let digest = build_image(
            repository,
            &settings.builder,
            seconds,
            &plan.commit,
            input,
            &image,
            &workspace.0,
        )
        .await?;
        images.insert(input.image.clone(), format!("{image}@{digest}"));
    }
    Ok(images)
}

struct BuildWorkspace(PathBuf);

impl Drop for BuildWorkspace {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_dir_all(&self.0) {
            eprintln!(
                "Could not remove build workspace {}. {error}",
                self.0.display()
            );
        }
    }
}

async fn build_image(
    repository: &Path,
    builder: &str,
    seconds: u64,
    commit: &str,
    input: &ImageBuildInput,
    image: &str,
    workspace: &Path,
) -> Result<String> {
    let archive = workspace.join(format!("{}.tar", input.image));
    let metadata = workspace.join(format!("{}.json", input.image));
    input.archive(repository, commit, fs::File::create_new(&archive)?)?;
    let tag = format!("{image}:{commit}");
    let status = time::timeout(
        Duration::from_secs(seconds),
        docker()
            .args([
                "buildx",
                "build",
                "--builder",
                builder,
                "--file",
                &input.dockerfile,
                "--tag",
                &tag,
                "--push",
                "--metadata-file",
            ])
            .arg(&metadata)
            .arg("-")
            .stdin(fs::File::open(&archive)?)
            .stdout(Stdio::null())
            .stderr(Stdio::inherit())
            .status(),
    )
    .await
    .with_context(|| format!("building and pushing {} timed out", input.image))?
    .with_context(|| format!("run the isolated build for {}", input.image))?;
    ensure!(
        status.success(),
        "build or registry upload failed for {} ({status})",
        input.image
    );
    let result: serde_json::Value =
        serde_json::from_slice(&fs::read(metadata)?).context("read the build's OCI metadata")?;
    let digest = result["containerimage.digest"]
        .as_str()
        .context("build did not report an OCI image digest")?;
    ensure!(
        digest
            .strip_prefix("sha256:")
            .is_some_and(|sum| sum.len() == 64
                && sum
                    .bytes()
                    .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))),
        "build reported an invalid OCI image digest"
    );
    Ok(digest.into())
}

fn docker() -> Command {
    let mut command = Command::new("docker");
    command.kill_on_drop(true);
    command
}

fn registry_prefix(input: &str) -> Result<&str> {
    let (host, namespace) = input
        .split_once('/')
        .context("provide a registry and repository namespace")?;
    let origin =
        reqwest::Url::parse(&format!("https://{host}/")).context("parse the OCI registry host")?;
    ensure!(
        origin.host().is_some()
            && origin.username().is_empty()
            && origin.password().is_none()
            && origin.query().is_none()
            && origin.fragment().is_none()
            && origin.path() == "/"
            && host.bytes().all(|byte| byte.is_ascii_lowercase()
                || byte.is_ascii_digit()
                || matches!(byte, b'.' | b'-' | b':'))
            && (host.contains(['.', ':']) || host == "localhost")
            && input.len() <= 120
            && namespace.split('/').all(|part| part
                .starts_with(|ch: char| ch.is_ascii_lowercase() || ch.is_ascii_digit())
                && part.bytes().all(|byte| byte.is_ascii_lowercase()
                    || byte.is_ascii_digit()
                    || byte == b'-')
                && !part.ends_with('-')),
        "provide a registry host and lowercase repository namespace without credentials or a tag"
    );
    Ok(input)
}
