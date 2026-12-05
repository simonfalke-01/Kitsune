use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
    sync::Arc,
};

use kitsune_api::challenge_source::{
    GitChallenge, GitChallengeLoader, GitChallengeSource, GitVerification,
    release::GitReleaseLoader, sync::GitSyncSource,
};
use kitsune_core::{DomainError, DomainResult};
use kitsune_db::challenge_sync::{SyncChanges, SyncReport};
use kitsune_orchestrator::release::{
    ComposePreview, DeliveryMode, Provider, ReleaseSource, Verification,
};
use secrecy::ExposeSecret;
use serde::Deserialize;
use uuid::Uuid;

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct GitSourceConfig {
    repository: PathBuf,
    branch: String,
    github_repository_id: Option<i64>,
}

pub(crate) fn loaders(
    sources: &BTreeMap<Uuid, GitSourceConfig>,
) -> BTreeMap<Uuid, GitChallengeLoader> {
    sources
        .iter()
        .map(|(&event, source)| {
            let source = source.clone();
            let loader: GitChallengeLoader = Arc::new(move || source.read(event));
            (event, loader)
        })
        .collect()
}

pub(crate) fn release_loaders(
    sources: &BTreeMap<Uuid, GitSourceConfig>,
) -> BTreeMap<Uuid, GitReleaseLoader> {
    sources
        .iter()
        .map(|(&event, source)| {
            let source = source.clone();
            let loader: GitReleaseLoader = Arc::new(move |commit, challenge, previous, images| {
                source.resolve_release(commit, challenge, previous, images)
            });
            (event, loader)
        })
        .collect()
}

pub(crate) fn webhook_sources(
    sources: BTreeMap<Uuid, GitSourceConfig>,
) -> anyhow::Result<BTreeMap<Uuid, GitSyncSource>> {
    let bindings: BTreeMap<_, _> = sources
        .into_iter()
        .filter_map(|(event, source)| {
            let repository_id = source.github_repository_id?;
            Some(bind_webhook(event, source, repository_id).map(|binding| (event, binding)))
        })
        .collect::<anyhow::Result<_>>()?;
    let mut secrets = BTreeSet::new();
    for (event, binding) in &bindings {
        anyhow::ensure!(
            secrets.insert(binding.secret.expose_secret()),
            "webhook signing secret for event {event} must be unique"
        );
    }
    Ok(bindings)
}

fn bind_webhook(
    event: Uuid,
    source: GitSourceConfig,
    repository_id: i64,
) -> anyhow::Result<GitSyncSource> {
    anyhow::ensure!(
        repository_id > 0,
        "invalid GitHub repository ID for event {event}"
    );
    let key = format!(
        "KITSUNE_GIT_WEBHOOK_{}",
        event.simple().to_string().to_ascii_uppercase()
    );
    let secret = std::env::var(&key).unwrap_or_default();
    anyhow::ensure!(
        secret.len() >= 32 && secret.len() <= 4096 && secret == secret.trim(),
        "set {key} to a webhook secret of 32 to 4096 bytes without surrounding whitespace"
    );
    let validate_source = source.clone();
    Ok(GitSyncSource {
        repository_id,
        branch: source.branch.clone(),
        secret: secret.into(),
        validate: Arc::new(move |commit, previous| validate_source.validate_push(commit, previous)),
        tip: Arc::new(move || source.tip()),
    })
}

impl GitSourceConfig {
    fn tip(&self) -> DomainResult<String> {
        ReleaseSource::branch_tip(&self.repository, &self.branch)
            .map_err(|error| DomainError::Validation(error.to_string()))
    }

    fn resolve_release(
        &self,
        commit: &str,
        challenge: &str,
        previous: Option<&str>,
        images: &BTreeMap<String, String>,
    ) -> DomainResult<ComposePreview> {
        let tip = self.tip()?;
        if tip != commit {
            return Err(DomainError::Conflict(
                "Publish the current mirrored release branch tip.".into(),
            ));
        }
        if let Some(previous) = previous {
            ReleaseSource::verify_ancestry(&self.repository, previous, commit).map_err(|_| {
                DomainError::Conflict(
                    "The candidate must descend from the published commit. Revert with a new commit for rollback.".into(),
                )
            })?;
        }
        ComposePreview::load_with_images(&self.repository, commit, challenge, images)
            .map_err(|error| DomainError::Validation(error.to_string()))
    }

    fn validate_push(&self, commit: &str, previous: Option<&str>) -> DomainResult<SyncReport> {
        ReleaseSource::verify_branch_revision(&self.repository, &self.branch, commit).map_err(|_| {
            DomainError::Unavailable("The commit is missing from the mirrored release branch. Update the mirror and push a new revision.".into())
        })?;
        let release = ReleaseSource::validate(&self.repository, commit)
            .map_err(|error| DomainError::Validation(error.to_string()))?;
        let mut report = match previous {
            None => SyncReport {
                changes: Some(SyncChanges {
                    added: release.challenges.keys().cloned().collect(),
                    ..SyncChanges::default()
                }),
                comparison_problem: None,
                publications: Vec::new(),
            },
            Some(previous) => match ReleaseSource::validate(&self.repository, previous) {
                Ok(previous) => {
                    let changes = release.changes_since(&previous);
                    let to_owned = |ids: Vec<&str>| ids.into_iter().map(str::to_owned).collect();
                    SyncReport {
                        changes: Some(SyncChanges {
                            added: to_owned(changes.added),
                            changed: to_owned(changes.changed),
                            removed: to_owned(changes.removed),
                        }),
                        comparison_problem: None,
                        publications: Vec::new(),
                    }
                }
                Err(error) => SyncReport {
                    changes: None,
                    comparison_problem: Some(format!(
                        "Previous commit could not be compared. {error}"
                    )),
                    publications: Vec::new(),
                },
            },
        };
        if self.tip()? == commit {
            report.publications = release
                .challenges
                .iter()
                .filter(|(_, challenge)| {
                    matches!(
                        challenge.provider,
                        Some(Provider::Docker | Provider::Podman)
                    )
                })
                .map(|(id, _)| id.clone())
                .collect();
        }
        Ok(report)
    }

    fn read(&self, event: Uuid) -> DomainResult<GitChallengeSource> {
        let release = ReleaseSource::validate_branch(&self.repository, &self.branch)
            .map_err(|error| DomainError::Validation(error.to_string()))?;
        let challenges = release
            .challenges
            .into_iter()
            .map(|(id, item)| {
                let content = item.content;
                let delivery = match item.delivery {
                    DeliveryMode::Content => "content",
                    DeliveryMode::External => "external",
                    DeliveryMode::Shared => "shared",
                    DeliveryMode::OnDemand => "on_demand",
                };
                let provider = item.provider.map(|provider| {
                    match provider {
                        Provider::Docker => "docker",
                        Provider::Podman => "podman",
                        Provider::Kubernetes => "kubernetes",
                        Provider::Nomad => "nomad",
                    }
                    .into()
                });
                let verification = match content.verification {
                    Verification::Secret { secret } => verification_from_env(event, secret),
                    Verification::Manual {} => GitVerification::Manual,
                    Verification::InstanceFlag {} => GitVerification::InstanceFlag,
                };
                (
                    id,
                    GitChallenge {
                        manifest: item.manifest,
                        name: content.name,
                        category: content.category,
                        description: content.description,
                        delivery: delivery.into(),
                        provider,
                        attachment_count: content.attachments.len(),
                        opens_at: item.opens_at,
                        retires_at: item.retires_at,
                        connection: content.connection,
                        verification,
                        hints: content.hints,
                        scoring: content.scoring,
                    },
                )
            })
            .collect();
        Ok(GitChallengeSource {
            branch: self.branch.clone(),
            commit: release.commit,
            challenges,
        })
    }
}

fn verification_from_env(event: Uuid, secret: String) -> GitVerification {
    let variable = format!(
        "KITSUNE_IMPORT_{}_{secret}",
        event.simple().to_string().to_ascii_uppercase()
    );
    match std::env::var(variable) {
        Ok(value) if !value.trim().is_empty() && value.len() <= 4096 => {
            GitVerification::Exact(value.into())
        }
        _ => GitVerification::MissingSecret(secret),
    }
}
