//! Validation of declarative release inputs from immutable Git trees.

mod build;
mod compose_preview;
mod git;
mod manifest;
#[cfg(test)]
mod tests;
mod workload;

use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

use chrono::{DateTime, Utc};
use kitsune_core::instances::RuntimePool;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use self::{
    git::GitRevision,
    manifest::{ChallengeManifest, Delivery, EventManifest, Managed, Membership},
};

pub use self::manifest::{Readiness, Verification};
pub use build::{ImageBuildInput, ImageBuildPlan};
pub use compose_preview::ComposePreview;
pub use kitsune_core::instances::Provider;

const EVENT_MANIFEST: &str = "event.yml";
const MAX_MANIFEST_BYTES: usize = 128 * 1024;
const MAX_WORKLOAD_BYTES: usize = 1024 * 1024;
const MAX_RELEASE_CHALLENGES: usize = 256;

#[derive(Debug, Error)]
pub enum ReleaseError {
    #[error("{location}: {message}")]
    Source { location: String, message: String },
    #[error("Git source: {0}")]
    Git(String),
}

impl ReleaseError {
    fn at(path: &str, field: &str, message: impl Into<String>) -> Self {
        let location = if field.is_empty() {
            path.to_owned()
        } else {
            format!("{path}:{}", field.escape_debug())
        };
        Self::Source {
            location,
            message: message.into(),
        }
    }

    fn git(message: impl Into<String>) -> Self {
        Self::Git(message.into())
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DeliveryMode {
    Content,
    External,
    Shared,
    OnDemand,
}

#[derive(Debug, Eq, PartialEq, Serialize)]
pub struct ChallengeSource {
    pub manifest: String,
    pub delivery: DeliveryMode,
    pub provider: Option<Provider>,
    pub eligible_pools: Vec<String>,
    pub opens_at: Option<DateTime<Utc>>,
    pub retires_at: Option<DateTime<Utc>>,
    #[serde(skip)]
    inputs: BTreeMap<String, String>,
    #[serde(skip)]
    pool_policy: Vec<RuntimePool>,
    #[serde(skip)]
    managed: Option<Managed>,
    /// Validated content from the same pinned manifest as the release inputs.
    #[serde(skip)]
    pub content: ChallengeContent,
}

#[derive(Debug, Eq, PartialEq)]
pub struct ChallengeContent {
    pub name: String,
    pub category: String,
    pub description: String,
    pub attachments: Vec<String>,
    pub hints: Vec<kitsune_core::challenge::Hint>,
    pub scoring: kitsune_core::scoring::ScoringRule,
    pub verification: Verification,
    pub connection: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct ReleaseSource {
    pub commit: String,
    pub challenges: BTreeMap<String, ChallengeSource>,
}

#[derive(Debug, Eq, PartialEq, Serialize)]
pub struct SourceChanges<'a> {
    pub added: Vec<&'a str>,
    pub changed: Vec<&'a str>,
    pub removed: Vec<&'a str>,
}

impl ReleaseSource {
    /// Verify ancestry between two pinned commits without reading a moving branch reference.
    pub fn verify_ancestry(
        repository: &Path,
        previous: &str,
        next: &str,
    ) -> Result<(), ReleaseError> {
        let revision = GitRevision::open(repository, previous)?;
        GitRevision::open(repository, next)?;
        revision.verify_ancestor_of(next)
    }

    /// Check that a delivered SHA is in the configured local release branch.
    /// The branch may already have advanced past the pushed revision.
    pub fn verify_branch_revision(
        repository: &Path,
        branch: &str,
        commit: &str,
    ) -> Result<(), ReleaseError> {
        let tip = git::branch_tip(repository, branch)?;
        git::GitRevision::open(repository, commit)?.verify_ancestor_of(&tip)
    }

    /// Resolve a local release branch once, then validate its immutable commit.
    pub fn validate_branch(repository: &Path, branch: &str) -> Result<Self, ReleaseError> {
        Self::validate(repository, &git::branch_tip(repository, branch)?)
    }

    /// Read the current release branch tip as a full object ID.
    pub fn branch_tip(repository: &Path, branch: &str) -> Result<String, ReleaseError> {
        git::branch_tip(repository, branch)
    }

    /// Read the committed event and challenge inputs without checking out the tree.
    pub fn validate(repository: &Path, commit: &str) -> Result<Self, ReleaseError> {
        let revision = GitRevision::open(repository, commit)?;
        let (document, _) = revision.read_text(EVENT_MANIFEST, MAX_MANIFEST_BYTES)?;
        let event: EventManifest = manifest::decode(EVENT_MANIFEST, &document)?;
        validate_event(&event)?;

        let mut challenges = BTreeMap::new();
        for (index, membership) in event.challenges.iter().enumerate() {
            let path = &membership.manifest;
            if !relative_path(path) || !matches!(basename(path), "challenge.yml" | "challenge.yaml")
            {
                return Err(ReleaseError::at(
                    EVENT_MANIFEST,
                    &format!("challenges[{index}].manifest"),
                    "expected a repository-relative path to challenge.yml or challenge.yaml",
                ));
            }
            let (document, blob) = revision.read_text(path, MAX_MANIFEST_BYTES)?;
            let challenge: ChallengeManifest = manifest::decode(path, &document)?;
            validate_challenge(path, &challenge)?;
            let source = challenge_source(&revision, &event, membership, &challenge, blob, index)?;
            if challenges.insert(challenge.id, source).is_some() {
                return Err(ReleaseError::at(
                    path,
                    "id",
                    "challenge ID already appears in the event",
                ));
            }
        }
        Ok(Self {
            commit: commit.to_ascii_lowercase(),
            challenges,
        })
    }

    /// Compare release inputs, including attachments, workload files, build
    /// trees, effective schedules, and compatible pool policy.
    pub fn changes_since<'a>(&'a self, previous: &'a Self) -> SourceChanges<'a> {
        let mut changes = SourceChanges {
            added: Vec::new(),
            changed: Vec::new(),
            removed: Vec::new(),
        };
        for (id, challenge) in &self.challenges {
            match previous.challenges.get(id) {
                None => changes.added.push(id),
                Some(before) if before != challenge => changes.changed.push(id),
                Some(_) => {}
            }
        }
        changes.removed.extend(
            previous
                .challenges
                .keys()
                .filter(|id| !self.challenges.contains_key(*id))
                .map(String::as_str),
        );
        changes
    }
}

fn validate_event(event: &EventManifest) -> Result<(), ReleaseError> {
    version(EVENT_MANIFEST, event.version)?;
    validate_window("", event.opens_at, event.retires_at)?;
    if event.challenges.len() > MAX_RELEASE_CHALLENGES {
        return Err(ReleaseError::at(
            EVENT_MANIFEST,
            "challenges",
            format!("expected at most {MAX_RELEASE_CHALLENGES} challenges"),
        ));
    }
    let mut ids = BTreeSet::new();
    for (index, pool) in event.pools.iter().enumerate() {
        let field = |name: &str| format!("pools[{index}].{name}");
        if !identifier(&pool.id) || !ids.insert(&pool.id) {
            return Err(ReleaseError::at(
                EVENT_MANIFEST,
                &field("id"),
                "expected a unique lowercase identifier",
            ));
        }
        if pool.enabled && pool.max_active == 0 {
            return Err(ReleaseError::at(
                EVENT_MANIFEST,
                &field("max_active"),
                "enabled pools require capacity",
            ));
        }
        if pool.warm_capacity > pool.max_active {
            return Err(ReleaseError::at(
                EVENT_MANIFEST,
                &field("warm_capacity"),
                "warm capacity exceeds max_active",
            ));
        }
    }
    Ok(())
}

fn validate_challenge(path: &str, challenge: &ChallengeManifest) -> Result<(), ReleaseError> {
    version(path, challenge.version)?;
    if !identifier(&challenge.id) {
        return Err(ReleaseError::at(
            path,
            "id",
            "expected a lowercase identifier",
        ));
    }
    for (field, value) in [
        ("name", &challenge.name),
        ("category", &challenge.category),
        ("description", &challenge.description),
    ] {
        if value.trim().is_empty() {
            return Err(ReleaseError::at(path, field, "must contain text"));
        }
    }
    challenge
        .scoring
        .validate()
        .map_err(|error| ReleaseError::at(path, "scoring", error.to_string()))?;
    let mut ids = BTreeSet::new();
    for (index, hint) in challenge.hints.iter().enumerate() {
        if hint.content.trim().is_empty() || hint.cost < 0 || !ids.insert(hint.id) {
            return Err(ReleaseError::at(
                path,
                &format!("hints[{index}]"),
                "expected text, a nonnegative cost, and a unique ID",
            ));
        }
    }
    if matches!(challenge.verification, Verification::InstanceFlag { .. })
        && !matches!(challenge.delivery, Delivery::OnDemand(_))
    {
        return Err(ReleaseError::at(
            path,
            "verification.kind",
            "instance_flag requires on_demand delivery",
        ));
    }
    if let Verification::Secret { secret } = &challenge.verification
        && !valid_secret_name(secret)
    {
        return Err(ReleaseError::at(
            path,
            "verification.secret",
            "expected a protected secret name",
        ));
    }
    Ok(())
}

fn challenge_source(
    revision: &GitRevision<'_>,
    event: &EventManifest,
    membership: &Membership,
    challenge: &ChallengeManifest,
    manifest_blob: String,
    index: usize,
) -> Result<ChallengeSource, ReleaseError> {
    let path = &membership.manifest;
    let opens_at = membership.opens_at.or(event.opens_at);
    let retires_at = membership.retires_at.or(event.retires_at);
    let member_field = format!("challenges[{index}]");
    validate_window(&member_field, opens_at, retires_at)?;
    if opens_at
        .zip(event.opens_at)
        .is_some_and(|(start, opening)| start < opening)
        || retires_at
            .zip(event.retires_at)
            .is_some_and(|(end, retirement)| end > retirement)
    {
        return Err(ReleaseError::at(
            EVENT_MANIFEST,
            &member_field,
            "challenge availability must stay within the event window",
        ));
    }
    let mut inputs = BTreeMap::from([(path.clone(), manifest_blob)]);
    for (index, attachment) in challenge.attachments.iter().enumerate() {
        let field = format!("attachments[{index}]");
        let target = resolve(path, &field, attachment)?;
        let blob = revision
            .file(&target)
            .map_err(|error| ReleaseError::at(path, &field, error.to_string()))?;
        if inputs.insert(target, blob).is_some() {
            return Err(ReleaseError::at(
                path,
                &field,
                "attachment must be unique and cannot be the manifest",
            ));
        }
    }

    let (delivery, managed) = match &challenge.delivery {
        Delivery::Content {} => (DeliveryMode::Content, None),
        Delivery::External { connection } => {
            validate_connection(path, connection)?;
            (DeliveryMode::External, None)
        }
        Delivery::Shared(managed) => (DeliveryMode::Shared, Some(managed)),
        Delivery::OnDemand(managed) => (DeliveryMode::OnDemand, Some(managed)),
    };
    let mut pool_policy = Vec::new();
    if let Some(managed) = managed {
        pool_policy.extend(
            event
                .pools
                .iter()
                .filter(|pool| pool.enabled && pool.provider == managed.provider)
                .cloned(),
        );
        pool_policy.sort_by(|first, second| first.id.cmp(&second.id));
        if pool_policy.is_empty() {
            return Err(ReleaseError::at(
                path,
                "delivery.provider",
                "event has no enabled pool for this provider",
            ));
        }
        validate_managed(revision, path, managed, &mut inputs)?;
    }
    Ok(ChallengeSource {
        manifest: path.clone(),
        delivery,
        provider: managed.map(|runtime| runtime.provider),
        eligible_pools: pool_policy.iter().map(|pool| pool.id.clone()).collect(),
        opens_at,
        retires_at,
        inputs,
        pool_policy,
        managed: managed.cloned(),
        content: ChallengeContent {
            name: challenge.name.clone(),
            category: challenge.category.clone(),
            description: challenge.description.clone(),
            attachments: challenge.attachments.clone(),
            hints: challenge.hints.clone(),
            scoring: challenge.scoring.clone(),
            verification: challenge.verification.clone(),
            connection: match &challenge.delivery {
                Delivery::External { connection } => Some(connection.clone()),
                _ => None,
            },
        },
    })
}

fn validate_managed(
    revision: &GitRevision<'_>,
    path: &str,
    runtime: &Managed,
    inputs: &mut BTreeMap<String, String>,
) -> Result<(), ReleaseError> {
    let workload = resolve(path, "delivery.workload", &runtime.workload)?;
    let file = basename(&workload);
    let expected = match runtime.provider {
        Provider::Docker | Provider::Podman if !matches!(file, "compose.yml" | "compose.yaml") => {
            Some("expected compose.yml or compose.yaml")
        }
        Provider::Kubernetes
            if !Path::new(file).extension().is_some_and(|extension| {
                extension.eq_ignore_ascii_case("yml") || extension.eq_ignore_ascii_case("yaml")
            }) =>
        {
            Some("expected Kubernetes workload YAML")
        }
        Provider::Nomad if file != "nomad.hcl" => Some("expected nomad.hcl"),
        _ => None,
    };
    if let Some(expected) = expected {
        return Err(ReleaseError::at(path, "delivery.workload", expected));
    }
    if workload == path {
        return Err(ReleaseError::at(
            path,
            "delivery.workload",
            "workload must be separate from the challenge manifest",
        ));
    }
    let (document, blob) = revision
        .read_text(&workload, MAX_WORKLOAD_BYTES)
        .map_err(|error| ReleaseError::at(path, "delivery.workload", error.to_string()))?;
    workload::validate(&workload, runtime.provider, &document)
        .map_err(|error| ReleaseError::at(path, "delivery.workload", error.to_string()))?;
    inputs.insert(workload, blob);
    if !identifier(&runtime.service) {
        return Err(ReleaseError::at(
            path,
            "delivery.service",
            "expected a lowercase service identifier",
        ));
    }
    if runtime.port == 0 {
        return Err(ReleaseError::at(
            path,
            "delivery.port",
            "expected a nonzero service port",
        ));
    }
    if runtime.browser && !matches!(runtime.readiness, Readiness::Http { .. }) {
        return Err(ReleaseError::at(
            path,
            "delivery.browser",
            "browser access requires HTTP readiness on the player-facing service",
        ));
    }
    if let Readiness::Http { path: route } = &runtime.readiness
        && (!route.starts_with('/')
            || route.starts_with("//")
            || route.contains(['\\', '#'])
            || route
                .chars()
                .any(|character| character.is_control() || character.is_whitespace()))
    {
        return Err(ReleaseError::at(
            path,
            "delivery.readiness.path",
            "expected an HTTP path on the player-facing service",
        ));
    }
    if runtime.secrets.len() > 32 {
        return Err(ReleaseError::at(
            path,
            "delivery.secrets",
            "declare at most 32 workload secrets",
        ));
    }
    let mut secret_names = BTreeSet::new();
    for (index, name) in runtime.secrets.iter().enumerate() {
        if !valid_secret_name(name) || !secret_names.insert(name) {
            return Err(ReleaseError::at(
                path,
                &format!("delivery.secrets[{index}]"),
                "expected a unique protected secret name",
            ));
        }
    }
    let mut images = BTreeSet::new();
    for (index, build) in runtime.builds.iter().enumerate() {
        let field = |name: &str| format!("delivery.builds[{index}].{name}");
        if !identifier(&build.image) || !images.insert(&build.image) {
            return Err(ReleaseError::at(
                path,
                &field("image"),
                "expected a unique lowercase image identifier",
            ));
        }
        let context_field = field("context");
        let context = if build.context == "." {
            parent(path).to_owned()
        } else {
            resolve(path, &context_field, &build.context)?
        };
        let tree = revision
            .directory(&context)
            .map_err(|error| ReleaseError::at(path, &context_field, error.to_string()))?;
        let dockerfile_field = field("dockerfile");
        if !relative_path(&build.dockerfile) {
            return Err(ReleaseError::at(
                path,
                &dockerfile_field,
                "expected a path within the build context",
            ));
        }
        let dockerfile = join(&context, &build.dockerfile);
        revision
            .file(&dockerfile)
            .map_err(|error| ReleaseError::at(path, &dockerfile_field, error.to_string()))?;
        inputs.insert(context, tree);
    }
    Ok(())
}

fn validate_connection(path: &str, connection: &str) -> Result<(), ReleaseError> {
    let valid = !connection
        .chars()
        .any(|character| character.is_control() || character.is_whitespace())
        && url::Url::parse(connection).is_ok_and(|url| {
            url.host_str().is_some()
                && url.username().is_empty()
                && url.password().is_none()
                && url.query().is_none()
                && url.fragment().is_none()
                && (matches!(url.scheme(), "http" | "https")
                    || (url.scheme() == "tcp"
                        && url.port().is_some_and(|port| port > 0)
                        && matches!(url.path(), "" | "/")))
        });
    if !valid {
        return Err(ReleaseError::at(
            path,
            "delivery.connection",
            "expected an HTTP(S) URL or tcp://host:port without credentials, query, or fragment",
        ));
    }
    Ok(())
}

fn validate_window(
    field: &str,
    start: Option<DateTime<Utc>>,
    end: Option<DateTime<Utc>>,
) -> Result<(), ReleaseError> {
    if start.zip(end).is_some_and(|(start, end)| start >= end) {
        return Err(ReleaseError::at(
            EVENT_MANIFEST,
            &if field.is_empty() {
                "retires_at".into()
            } else {
                format!("{field}.retires_at")
            },
            "retirement must follow opening",
        ));
    }
    Ok(())
}

fn version(path: &str, version: u32) -> Result<(), ReleaseError> {
    if version != 1 {
        return Err(ReleaseError::at(
            path,
            "version",
            "only manifest version 1 is supported",
        ));
    }
    Ok(())
}

fn identifier(value: &str) -> bool {
    value.len() <= 63
        && value.starts_with(|character: char| {
            character.is_ascii_lowercase() || character.is_ascii_digit()
        })
        && value
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        && !value.ends_with('-')
}

/// Check whether a name can be used as a challenge identifier.
#[must_use]
pub fn valid_challenge_id(value: &str) -> bool {
    identifier(value)
}

/// Check whether a name can be used in a release secret reference.
#[must_use]
pub fn valid_secret_name(value: &str) -> bool {
    value.len() <= 128
        && value.starts_with(|character: char| character.is_ascii_uppercase())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit() || byte == b'_')
}

fn relative_path(path: &str) -> bool {
    path.len() <= 512
        && path.split('/').all(|segment| {
            !matches!(segment, "" | "." | "..")
                && !segment.eq_ignore_ascii_case(".git")
                && !segment
                    .chars()
                    .any(|character| character.is_control() || matches!(character, '\\' | ':'))
        })
}

fn resolve(manifest: &str, field: &str, path: &str) -> Result<String, ReleaseError> {
    if !relative_path(path) {
        return Err(ReleaseError::at(
            manifest,
            field,
            "expected a path relative to the challenge directory without traversal",
        ));
    }
    Ok(join(parent(manifest), path))
}

fn parent(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(directory, _)| directory)
}

fn basename(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn join(directory: &str, path: &str) -> String {
    if directory.is_empty() {
        path.to_owned()
    } else {
        format!("{directory}/{path}")
    }
}
