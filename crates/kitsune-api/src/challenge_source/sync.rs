//! Authenticate Git push deliveries and validate exact revisions off the request path.

use std::{sync::Arc, time::Duration};

use axum::{
    Json,
    body::Bytes,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use chrono::{DateTime, Utc};
use hmac::{Hmac, KeyInit, Mac};
use kitsune_core::{DomainError, DomainResult, identity::EventId};
use kitsune_db::{
    challenge_sync::{
        MAX_ATTEMPTS, SyncChanges, SyncDelivery, SyncJob, SyncReport, SyncRepository, SyncResult,
    },
    resources::ResourceRepository,
};
use secrecy::{ExposeSecret, SecretString};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{Actor, ApiError, ApiResult, AppState, ErrorBody};

/// Validates a pinned revision and compares it with the previous push revision.
pub type GitSyncValidator =
    Arc<dyn Fn(&str, Option<&str>) -> DomainResult<SyncReport> + Send + Sync>;

/// An event-specific GitHub repository, branch, and signing secret.
pub struct GitSyncSource {
    pub repository_id: i64,
    pub branch: String,
    pub secret: SecretString,
    pub validate: GitSyncValidator,
    pub tip: Arc<dyn Fn() -> DomainResult<String> + Send + Sync>,
}

#[derive(Deserialize, ToSchema)]
pub struct GitHubPush {
    #[serde(rename = "ref")]
    #[schema(rename = "ref")]
    reference: String,
    before: String,
    after: String,
    repository: GitHubRepository,
}

#[derive(Deserialize, ToSchema)]
pub struct GitHubRepository {
    id: i64,
}

#[derive(Serialize, ToSchema)]
pub struct GitSyncReceipt {
    id: Uuid,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
enum GitSyncStatus {
    Queued,
    Validating,
    Validated,
    Failed,
}

#[derive(Serialize, ToSchema)]
struct GitSyncChanges {
    added: Vec<String>,
    changed: Vec<String>,
    removed: Vec<String>,
}

impl From<SyncChanges> for GitSyncChanges {
    fn from(changes: SyncChanges) -> Self {
        Self {
            added: changes.added,
            changed: changes.changed,
            removed: changes.removed,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub struct GitSyncResponse {
    id: Uuid,
    branch: String,
    commit: String,
    previous_commit: Option<String>,
    status: GitSyncStatus,
    attempts: i32,
    queued_at: DateTime<Utc>,
    finished_at: Option<DateTime<Utc>>,
    changes: Option<GitSyncChanges>,
    comparison_problem: Option<String>,
    problem: Option<String>,
}

impl From<SyncJob> for GitSyncResponse {
    fn from(job: SyncJob) -> Self {
        let (status, changes, comparison_problem, problem) = match job.result.map(|result| result.0)
        {
            Some(SyncResult::Validated(report)) => (
                GitSyncStatus::Validated,
                report.changes.map(Into::into),
                report.comparison_problem,
                None,
            ),
            Some(SyncResult::Failed { problem }) => {
                (GitSyncStatus::Failed, None, None, Some(problem))
            }
            None if job.claimed_until.is_some_and(|until| until > Utc::now()) => {
                (GitSyncStatus::Validating, None, None, None)
            }
            None => (GitSyncStatus::Queued, None, None, None),
        };
        Self {
            id: job.id,
            branch: job.branch,
            commit: job.source_commit,
            previous_commit: job.previous_commit,
            status,
            attempts: job.attempts,
            queued_at: job.queued_at,
            finished_at: job.finished_at,
            changes,
            comparison_problem,
            problem,
        }
    }
}

#[utoipa::path(
    post,
    path = "/api/v1/events/{event_id}/challenge-source/webhook",
    tag = "challenges",
    params(("event_id" = Uuid, Path), ("X-Hub-Signature-256" = String, Header), ("X-GitHub-Event" = String, Header)),
    request_body = GitHubPush,
    responses(
        (status = 202, description = "Queued or already received", body = GitSyncReceipt),
        (status = 204, description = "Delivery does not update the configured branch"),
        (status = 401, body = ErrorBody),
        (status = 404, body = ErrorBody),
        (status = 413, description = "Payload exceeds 1 MiB"),
        (status = 422, body = ErrorBody),
        (status = 429, body = ErrorBody),
        (status = 503, body = ErrorBody)
    )
)]
pub(crate) async fn receive_push(
    State(state): State<AppState>,
    Path(event_id): Path<Uuid>,
    headers: HeaderMap,
    body: Bytes,
) -> ApiResult<Response> {
    let source = state
        .challenge_sync_sources
        .get(&event_id)
        .ok_or_else(ApiError::unauthorized)?;
    if !is_signed(&source.secret, &headers, &body) {
        return Err(ApiError::unauthorized());
    }
    if headers
        .get("x-github-event")
        .is_none_or(|event| event != "push")
    {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    let push: GitHubPush = serde_json::from_slice(&body)
        .map_err(|_| DomainError::Validation("Invalid GitHub push payload.".into()))?;
    if push.repository.id != source.repository_id {
        return Err(ApiError::unauthorized());
    }
    if push.reference != format!("refs/heads/{}", source.branch) {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    let commit = normalize_commit(&push.after)?;
    let previous = normalize_commit(&push.before)?;
    if commit.len() != previous.len() {
        return Err(
            DomainError::Validation("Git object IDs must use the same format.".into()).into(),
        );
    }
    if empty_commit(&commit) {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    let id = SyncRepository::new(state.db.pool())
        .enqueue(SyncDelivery {
            event_id: EventId(event_id),
            repository_id: source.repository_id,
            branch: &source.branch,
            source_commit: &commit,
            previous_commit: (!empty_commit(&previous)).then_some(previous.as_str()),
        })
        .await?;
    Ok((StatusCode::ACCEPTED, Json(GitSyncReceipt { id })).into_response())
}

#[utoipa::path(
    get,
    path = "/api/v1/events/{event_id}/challenge-source/syncs",
    tag = "challenges",
    params(("event_id" = Uuid, Path)),
    responses(
        (status = 200, description = "Latest 30 Git validations", body = [GitSyncResponse]),
        (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody),
        (status = 503, body = ErrorBody)
    )
)]
pub(crate) async fn recent_syncs(
    State(state): State<AppState>,
    actor: Actor,
    Path(event_id): Path<Uuid>,
) -> ApiResult<Json<Vec<GitSyncResponse>>> {
    actor.require("challenge_manage")?;
    let organization = actor.session.account.organization_id;
    let event = EventId(event_id);
    if !ResourceRepository::new(state.db.pool().clone())
        .owns_event(organization, event)
        .await?
    {
        return Err(DomainError::NotFound.into());
    }
    let jobs = SyncRepository::new(state.db.pool())
        .recent(organization, event)
        .await?;
    Ok(Json(jobs.into_iter().map(Into::into).collect()))
}

fn is_signed(secret: &SecretString, headers: &HeaderMap, body: &[u8]) -> bool {
    let Some(signature) = headers
        .get("x-hub-signature-256")
        .and_then(|header| header.to_str().ok())
        .and_then(|value| value.strip_prefix("sha256="))
    else {
        return false;
    };
    let mut provided = [0_u8; 32];
    if hex::decode_to_slice(signature, &mut provided).is_err() {
        return false;
    }
    let mut signer = Hmac::<Sha256>::new_from_slice(secret.expose_secret().as_bytes())
        .expect("HMAC accepts keys of any length");
    signer.update(body);
    signer.verify_slice(&provided).is_ok()
}

pub(super) fn normalize_commit(commit: &str) -> DomainResult<String> {
    if !matches!(commit.len(), 40 | 64) || !commit.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(DomainError::Validation(
            "Expected a full Git commit ID.".into(),
        ));
    }
    Ok(commit.to_ascii_lowercase())
}

fn empty_commit(commit: &str) -> bool {
    commit.bytes().all(|byte| byte == b'0')
}

/// Consume queued validations on each API replica using bounded PostgreSQL leases.
pub async fn run_worker(state: AppState) {
    if state.challenge_sync_sources.is_empty() {
        return;
    }
    let mut interval = tokio::time::interval(Duration::from_secs(1));
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        interval.tick().await;
        if let Err(error) = process_next(&state).await {
            tracing::warn!(%error, "Git validation queue unavailable");
        }
    }
}

pub(crate) async fn process_next(state: &AppState) -> DomainResult<()> {
    let repository = SyncRepository::new(state.db.pool());
    let token = Uuid::now_v7();
    let mut events = Vec::new();
    let mut repositories = Vec::new();
    let mut branches = Vec::new();
    for (event, source) in state.challenge_sync_sources.iter() {
        events.push(*event);
        repositories.push(source.repository_id);
        branches.push(source.branch.as_str());
    }
    let Some(job) = repository
        .claim(&events, &repositories, &branches, token)
        .await?
    else {
        return Ok(());
    };
    let result = match validate(state, &job).await {
        Ok(report) => Some(SyncResult::Validated(report)),
        Err(DomainError::Unavailable(_)) if job.attempts < MAX_ATTEMPTS => None,
        Err(DomainError::Unavailable(problem) | DomainError::Validation(problem)) => {
            Some(SyncResult::Failed { problem })
        }
        Err(error) => Some(SyncResult::Failed {
            problem: error.to_string(),
        }),
    };
    repository.resolve(job.id, token, result).await
}

async fn validate(state: &AppState, job: &SyncJob) -> DomainResult<SyncReport> {
    if job.attempts > MAX_ATTEMPTS {
        return Err(DomainError::Validation(
            "Validation stopped repeatedly. Check the source mirror and push a new revision."
                .into(),
        ));
    }
    let source = state
        .challenge_sync_sources
        .get(&job.event_id)
        .filter(|source| source.branch == job.branch && source.repository_id == job.repository_id)
        .ok_or_else(|| {
            DomainError::Validation("The configured Git source changed after this delivery.".into())
        })?;
    let validator = Arc::clone(&source.validate);
    let commit = job.source_commit.clone();
    let previous = job.previous_commit.clone();
    tokio::task::spawn_blocking(move || validator(&commit, previous.as_deref()))
        .await
        .map_err(|_| {
            DomainError::Unavailable(
                "Git validation stopped. Check the source mirror and push a new revision.".into(),
            )
        })?
}
