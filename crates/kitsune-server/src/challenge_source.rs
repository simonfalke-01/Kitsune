use std::{collections::BTreeMap, path::PathBuf, sync::Arc};

use kitsune_api::challenge_source::{
    GitChallenge, GitChallengeLoader, GitChallengeSource, GitVerification,
};
use kitsune_core::{DomainError, DomainResult};
use kitsune_orchestrator::release::{DeliveryMode, Provider, ReleaseSource, Verification};
use serde::Deserialize;
use uuid::Uuid;

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct GitSourceConfig {
    repository: PathBuf,
    branch: String,
}

pub(crate) fn loaders(
    sources: BTreeMap<Uuid, GitSourceConfig>,
) -> BTreeMap<Uuid, GitChallengeLoader> {
    sources
        .into_iter()
        .map(|(event, source)| {
            let loader: GitChallengeLoader = Arc::new(move || source.read(event));
            (event, loader)
        })
        .collect()
}

impl GitSourceConfig {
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
