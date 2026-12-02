//! Publish canonical immutable workload artifacts for configured Git sources.

use std::sync::Arc;

use axum::{
    Json,
    extract::{Path, State},
    http::HeaderMap,
};
use chrono::{DateTime, Utc};
use kitsune_core::{DomainError, DomainResult, identity::EventId};
use kitsune_db::releases::{PublishRelease, PublishedRelease, ReleaseRepository};
use kitsune_orchestrator::release::ComposePreview;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{Actor, ApiResult, AppState, ErrorBody};

/// Resolve a pinned workload against the configured branch and published predecessor.
pub type GitReleaseLoader =
    Arc<dyn Fn(&str, &str, Option<&str>) -> DomainResult<ComposePreview> + Send + Sync>;

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct PublishManagedReleaseRequest {
    /// Full commit ID from the successful preview.
    #[schema(pattern = "^[a-fA-F0-9]{40}([a-fA-F0-9]{24})?$")]
    source_commit: String,
    /// SHA-256 of the canonical artifact that passed the provider preview.
    #[schema(pattern = "^[a-f0-9]{64}$")]
    artifact_sha256: String,
}

#[derive(Serialize, ToSchema)]
pub struct ManagedReleaseResponse {
    id: Uuid,
    source_commit: String,
    artifact_sha256: String,
    published_at: DateTime<Utc>,
}

impl From<PublishedRelease> for ManagedReleaseResponse {
    fn from(release: PublishedRelease) -> Self {
        Self {
            id: release.id,
            source_commit: release.source_commit,
            artifact_sha256: release.artifact_sha256,
            published_at: release.published_at,
        }
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/events/{event_id}/challenge-source/releases/{challenge}",
    tag = "challenges",
    params(("event_id" = Uuid, Path), ("challenge" = String, Path)),
    responses(
        (status = 200, body = ManagedReleaseResponse),
        (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody),
        (status = 503, body = ErrorBody)
    )
)]
pub(crate) async fn current_release(
    State(state): State<AppState>,
    actor: Actor,
    Path((event, challenge)): Path<(Uuid, String)>,
) -> ApiResult<Json<ManagedReleaseResponse>> {
    actor.require("challenge_manage")?;
    let repository = ReleaseRepository::new(state.db.pool());
    let release = repository
        .current(
            actor.session.account.organization_id,
            EventId(event),
            &challenge,
        )
        .await?
        .ok_or(DomainError::NotFound)?;
    Ok(Json(release.into()))
}

#[utoipa::path(
    post,
    path = "/api/v1/events/{event_id}/challenge-source/releases/{challenge}",
    tag = "challenges",
    params(("event_id" = Uuid, Path), ("challenge" = String, Path)),
    request_body = PublishManagedReleaseRequest,
    responses(
        (status = 200, body = ManagedReleaseResponse),
        (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody),
        (status = 409, body = ErrorBody),
        (status = 422, body = ErrorBody),
        (status = 503, body = ErrorBody)
    )
)]
pub(crate) async fn publish_release(
    State(state): State<AppState>,
    actor: Actor,
    headers: HeaderMap,
    Path((event, challenge)): Path<(Uuid, String)>,
    Json(request): Json<PublishManagedReleaseRequest>,
) -> ApiResult<Json<ManagedReleaseResponse>> {
    actor.require("challenge_manage")?;
    actor.require("instance_manage")?;
    actor.require_csrf(&headers)?;
    let published = publish(&state, &actor, event, challenge, request, None).await?;
    Ok(Json(published))
}

pub(super) async fn publish(
    state: &AppState,
    actor: &Actor,
    event: Uuid,
    challenge: String,
    request: PublishManagedReleaseRequest,
    lease: Option<kitsune_db::publication_jobs::PublicationLease>,
) -> ApiResult<ManagedReleaseResponse> {
    let organization = actor.session.account.organization_id;
    let repository = ReleaseRepository::new(state.db.pool());
    let commit = super::sync::normalize_commit(&request.source_commit)?;
    if request.artifact_sha256.len() != 64
        || !request
            .artifact_sha256
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    {
        return Err(DomainError::Validation("Provide the preview's SHA-256 digest.".into()).into());
    }
    let current = repository
        .current(organization, EventId(event), &challenge)
        .await?;
    if lease.is_none()
        && let Some(current) = current.as_ref()
        && current.source_commit == commit
        && current.artifact_sha256 == request.artifact_sha256
    {
        return Ok(ManagedReleaseResponse {
            id: current.id,
            source_commit: current.source_commit.clone(),
            artifact_sha256: current.artifact_sha256.clone(),
            published_at: current.published_at,
        });
    }
    let loader = state
        .challenge_release_loaders
        .get(&event)
        .cloned()
        .ok_or(DomainError::NotFound)?;
    let permit = Arc::clone(&state.challenge_source_reads)
        .try_acquire_owned()
        .map_err(|_| DomainError::Unavailable("Git source is busy.".into()))?;
    let predecessor = current
        .as_ref()
        .map(|previous| previous.source_commit.clone());
    let expected_previous = current.map(|release| release.id);
    let artifact = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        loader(&commit, &challenge, predecessor.as_deref())
    })
    .await
    .map_err(|_| DomainError::Unavailable("Git release reader stopped.".into()))??;
    let digest = artifact
        .digest()
        .map_err(|_| DomainError::Unavailable("Cannot encode release.".into()))?;
    if digest != request.artifact_sha256 {
        return Err(DomainError::Conflict(
            "The server's artifact differs from the preview. Check the mirror and rerun the preview.".into(),
        ).into());
    }
    let value = serde_json::to_value(&artifact)
        .map_err(|_| DomainError::Unavailable("Cannot encode release.".into()))?;
    let release = PublishRelease {
        organization,
        event: EventId(event),
        actor: actor.session.account.user_id,
        challenge: &artifact.challenge_id,
        source_commit: &artifact.source_commit,
        artifact_sha256: &digest,
        artifact: &value,
        expected_previous,
    };
    let published = match lease {
        Some(lease) => {
            kitsune_db::publication_jobs::PublicationJobs::new(state.db.pool())
                .publish(lease, release)
                .await?
        }
        None => repository.publish(release).await?,
    };
    if let Some(envelope) = published.event
        && let Err(error) = state.event_bus.publish(envelope).await
    {
        tracing::warn!(%event, %error, "Managed challenge release committed before realtime delivery failed");
    }
    Ok(published.release.into())
}

impl PublishManagedReleaseRequest {
    pub(super) fn from_preview(source_commit: String, artifact_sha256: String) -> Self {
        Self {
            source_commit,
            artifact_sha256,
        }
    }
}
