//! Event-scoped release work for an authenticated host publisher.

use std::collections::BTreeMap;

use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse as _, Response},
};
use chrono::{DateTime, Utc};
use kitsune_core::{DomainError, identity::EventId};
use kitsune_db::{
    publication_jobs::{PublicationJob, PublicationJobs, PublicationLease, Publisher},
    resources::ResourceRepository,
};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{Actor, ApiResult, AppState, ErrorBody};

use super::release::{self, ManagedReleaseResponse, PublishManagedReleaseRequest};

#[derive(Serialize, ToSchema)]
pub struct PublicationClaimResponse {
    id: Uuid,
    lease: Uuid,
    challenge: String,
    source_commit: String,
}

#[derive(Deserialize, ToSchema)]
#[serde(tag = "outcome", rename_all = "snake_case", deny_unknown_fields)]
pub enum PublicationOutcome {
    PreviewPassed {
        lease: Uuid,
        artifact_sha256: String,
        #[serde(default)]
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

#[derive(Serialize, ToSchema)]
pub struct PublicationJobResponse {
    id: Uuid,
    challenge: String,
    source_commit: String,
    attempts: i32,
    /// Failed job this retry was created from.
    retry_of: Option<Uuid>,
    queued_at: DateTime<Utc>,
    claimed_until: Option<DateTime<Utc>>,
    finished_at: Option<DateTime<Utc>>,
    release_id: Option<Uuid>,
    failure: Option<String>,
}

impl From<PublicationJob> for PublicationJobResponse {
    fn from(job: PublicationJob) -> Self {
        Self {
            id: job.id,
            challenge: job.challenge_source_id,
            source_commit: job.source_commit,
            attempts: job.attempts,
            retry_of: job.retry_of,
            queued_at: job.queued_at,
            claimed_until: job.claimed_until,
            finished_at: job.finished_at,
            release_id: job.release_id,
            failure: job.failure,
        }
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/events/{event_id}/challenge-source/publication-jobs",
    tag = "challenges",
    params(("event_id" = Uuid, Path)),
    responses(
        (status = 200, body = [PublicationJobResponse]),
        (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody),
        (status = 503, body = ErrorBody)
    )
)]
pub(crate) async fn recent(
    State(state): State<AppState>,
    actor: Actor,
    Path(event): Path<Uuid>,
) -> ApiResult<Json<Vec<PublicationJobResponse>>> {
    actor.require("challenge_manage")?;
    let jobs = PublicationJobs::new(state.db.pool())
        .recent(actor.session.account.organization_id, EventId(event))
        .await?;
    Ok(Json(jobs.into_iter().map(Into::into).collect()))
}

#[utoipa::path(
    get,
    path = "/api/v1/events/{event_id}/challenge-source/publication-jobs/{job}",
    operation_id = "publication_job_status",
    tag = "challenges",
    params(("event_id" = Uuid, Path), ("job" = Uuid, Path)),
    responses(
        (status = 200, body = PublicationJobResponse), (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody), (status = 404, body = ErrorBody),
        (status = 503, body = ErrorBody)
    )
)]
pub(crate) async fn status(
    State(state): State<AppState>,
    actor: Actor,
    Path((event, job)): Path<(Uuid, Uuid)>,
) -> ApiResult<Json<PublicationJobResponse>> {
    actor.require("challenge_manage")?;
    let job = PublicationJobs::new(state.db.pool())
        .get(actor.session.account.organization_id, EventId(event), job)
        .await?;
    Ok(Json(job.into()))
}

#[utoipa::path(
    post,
    path = "/api/v1/events/{event_id}/challenge-source/publication-jobs/{job}/retry",
    operation_id = "retry_publication_job",
    tag = "challenges",
    params(("event_id" = Uuid, Path), ("job" = Uuid, Path)),
    responses(
        (status = 200, description = "Queued retry or previously queued retry", body = PublicationJobResponse),
        (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody), (status = 409, body = ErrorBody),
        (status = 422, body = ErrorBody), (status = 503, body = ErrorBody)
    )
)]
pub(crate) async fn retry(
    State(state): State<AppState>,
    actor: Actor,
    headers: HeaderMap,
    Path((event, original)): Path<(Uuid, Uuid)>,
) -> ApiResult<Json<PublicationJobResponse>> {
    let publisher = authenticate(&actor, &headers, event)?;
    let jobs = PublicationJobs::new(state.db.pool());
    jobs.get(publisher.organization, publisher.event, original)
        .await?;
    let source = state.challenge_sync_sources.get(&event).ok_or_else(|| {
        DomainError::Conflict(
            "Set up signed push delivery for this event before retrying a job.".into(),
        )
    })?;
    let lookup = source.tip.clone();
    let tip = tokio::task::spawn_blocking(move || lookup())
        .await
        .map_err(|_| {
            DomainError::Unavailable("Could not read the mirrored release branch.".into())
        })??;
    let (job, change) = jobs
        .retry(
            publisher,
            original,
            source.repository_id,
            &source.branch,
            &tip,
        )
        .await?;
    if let Some(change) = change
        && let Err(error) = state.event_bus.publish(change).await
    {
        tracing::warn!(%error, "retry queued; realtime update will be delivered from the outbox");
    }
    Ok(Json(job.into()))
}

#[utoipa::path(
    post,
    path = "/api/v1/events/{event_id}/challenge-source/publication-jobs/claim",
    tag = "challenges",
    params(("event_id" = Uuid, Path)),
    responses(
        (status = 200, body = PublicationClaimResponse),
        (status = 204, description = "No eligible publication"),
        (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody),
        (status = 503, body = ErrorBody)
    )
)]
pub(crate) async fn claim(
    State(state): State<AppState>,
    actor: Actor,
    headers: HeaderMap,
    Path(event): Path<Uuid>,
) -> ApiResult<Response> {
    let publisher = authenticate(&actor, &headers, event)?;
    let Some(source) = state.challenge_sync_sources.get(&event) else {
        if state.challenge_sources.contains_key(&event)
            && ResourceRepository::new(state.db.pool().clone())
                .owns_event(publisher.organization, publisher.event)
                .await?
        {
            // The agent may still need to run workloads from manual releases.
            return Ok(StatusCode::NO_CONTENT.into_response());
        }
        return Err(DomainError::NotFound.into());
    };
    let lease = Uuid::new_v4();
    let next = PublicationJobs::new(state.db.pool())
        .claim(publisher, source.repository_id, &source.branch, lease)
        .await?;
    Ok(match next {
        Some(job) => Json(PublicationClaimResponse {
            id: job.id,
            lease,
            challenge: job.challenge_source_id,
            source_commit: job.source_commit,
        })
        .into_response(),
        None => StatusCode::NO_CONTENT.into_response(),
    })
}

#[utoipa::path(
    put,
    path = "/api/v1/events/{event_id}/challenge-source/publication-jobs/{job}",
    tag = "challenges",
    params(("event_id" = Uuid, Path), ("job" = Uuid, Path)),
    request_body = PublicationOutcome,
    responses(
        (status = 200, body = ManagedReleaseResponse),
        (status = 204, description = "Lease renewed, job released, or failure recorded"),
        (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody),
        (status = 409, body = ErrorBody),
        (status = 422, body = ErrorBody),
        (status = 503, body = ErrorBody)
    )
)]
pub(crate) async fn complete(
    State(state): State<AppState>,
    actor: Actor,
    headers: HeaderMap,
    Path((event, job)): Path<(Uuid, Uuid)>,
    Json(outcome): Json<PublicationOutcome>,
) -> ApiResult<Response> {
    let publisher = authenticate(&actor, &headers, event)?;
    let jobs = PublicationJobs::new(state.db.pool());
    let (token, reason) = match outcome {
        PublicationOutcome::PreviewPassed {
            lease,
            artifact_sha256,
            built_images,
        } => {
            let lease = PublicationLease { job, token: lease };
            let candidate = jobs.leased(publisher, lease).await?;
            if !state
                .challenge_sync_sources
                .get(&event)
                .is_some_and(|source| {
                    source.repository_id == candidate.repository_id
                        && source.branch == candidate.branch
                })
            {
                return Err(
                    DomainError::Conflict("The configured release source changed.".into()).into(),
                );
            }
            let release = release::publish(
                &state,
                &actor,
                event,
                candidate.challenge_source_id,
                PublishManagedReleaseRequest::from_preview(
                    candidate.source_commit,
                    artifact_sha256,
                    built_images,
                ),
                Some(lease),
            )
            .await?;
            return Ok(Json(release).into_response());
        }
        PublicationOutcome::BuildFailed { lease } => (lease, "build_failed"),
        PublicationOutcome::Renew { lease } => {
            jobs.renew(publisher, PublicationLease { job, token: lease })
                .await?;
            return Ok(StatusCode::NO_CONTENT.into_response());
        }
        PublicationOutcome::PreviewFailed { lease } => (lease, "preview_failed"),
        PublicationOutcome::PublicationRejected { lease } => (lease, "publication_rejected"),
        PublicationOutcome::Stale { lease } => (lease, "stale"),
        PublicationOutcome::Interrupted { lease } => {
            jobs.release(publisher, PublicationLease { job, token: lease })
                .await?;
            return Ok(StatusCode::NO_CONTENT.into_response());
        }
    };
    jobs.fail(publisher, PublicationLease { job, token }, reason)
        .await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

fn authenticate(actor: &Actor, headers: &HeaderMap, event: Uuid) -> ApiResult<Publisher> {
    actor.require("challenge_manage")?;
    actor.require("instance_manage")?;
    actor.require_csrf(headers)?;
    Ok(Publisher {
        organization: actor.session.account.organization_id,
        event: EventId(event),
        user: actor.session.account.user_id,
    })
}
