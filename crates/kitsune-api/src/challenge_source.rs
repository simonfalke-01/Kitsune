//! Preview and import a server-configured, pinned Git release.

pub mod publication;
pub mod release;
pub mod sync;

use std::{collections::BTreeMap, sync::Arc};

use axum::{
    Json,
    extract::{Path, State},
    http::HeaderMap,
};
use chrono::{DateTime, Utc};
use kitsune_core::{
    DomainError, DomainResult, challenge::Hint, identity::EventId, scoring::ScoringRule,
};
use kitsune_db::resources::{GitImportStatus, NewGitChallenge, ResourceRepository};
use secrecy::{ExposeSecret, SecretString};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    Actor, ApiResult, AppState, ErrorBody,
    resources::{
        AnswerInput, ChallengeKindInput, ChallengeStateInput, CreateChallengeRequest, HintInput,
        ScoringInput, VisibilityInput, prepare_challenge,
    },
};

pub type GitChallengeLoader = Arc<dyn Fn() -> DomainResult<GitChallengeSource> + Send + Sync>;

/// One validated release from the event's configured Git branch.
pub struct GitChallengeSource {
    pub branch: String,
    pub commit: String,
    pub challenges: BTreeMap<String, GitChallenge>,
}

/// Challenge content and delivery metadata from a validated manifest.
pub struct GitChallenge {
    pub manifest: String,
    pub name: String,
    pub category: String,
    pub description: String,
    pub delivery: String,
    pub provider: Option<String>,
    pub attachment_count: usize,
    pub opens_at: Option<DateTime<Utc>>,
    pub retires_at: Option<DateTime<Utc>>,
    pub connection: Option<String>,
    pub verification: GitVerification,
    pub hints: Vec<Hint>,
    pub scoring: ScoringRule,
}

pub enum GitVerification {
    Exact(SecretString),
    MissingSecret(String),
    Manual,
    InstanceFlag,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum GitChallengeStatus {
    New,
    Imported,
    ReadyToPublish,
    Blocked,
}

#[derive(Serialize, ToSchema)]
pub struct GitChallengePreview {
    pub source_id: String,
    pub manifest: String,
    pub name: String,
    pub category: String,
    pub delivery: String,
    pub provider: Option<String>,
    pub attachment_count: usize,
    pub opens_at: Option<DateTime<Utc>>,
    pub retires_at: Option<DateTime<Utc>>,
    pub status: GitChallengeStatus,
    pub problem: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub struct GitChallengeSourcePreview {
    pub branch: String,
    pub commit: String,
    pub challenges: Vec<GitChallengePreview>,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ImportGitChallengesRequest {
    /// Full Git commit from the preview. A changed branch tip requires a new preview.
    #[schema(pattern = "^[a-fA-F0-9]{40}([a-fA-F0-9]{24})?$")]
    pub commit: String,
    /// Publish eligible new challenges and existing managed drafts for the reviewed commit.
    #[serde(default)]
    pub publish: bool,
}

#[derive(Serialize, ToSchema)]
pub struct ImportGitChallengesResponse {
    pub commit: String,
    pub imported: usize,
    pub published_drafts: usize,
    pub skipped: usize,
}

#[utoipa::path(
    get,
    path = "/api/v1/events/{event_id}/challenge-import",
    tag = "challenges",
    params(("event_id" = Uuid, Path)),
    responses(
        (status = 200, body = GitChallengeSourcePreview),
        (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody),
        (status = 422, body = ErrorBody),
        (status = 503, body = ErrorBody)
    )
)]
pub(crate) async fn preview_git_challenges(
    State(state): State<AppState>,
    actor: Actor,
    Path(event_id): Path<Uuid>,
) -> ApiResult<Json<GitChallengeSourcePreview>> {
    actor.require("challenge_manage")?;
    let (source, imports) = load(&state, &actor, event_id).await?;
    let challenges = source
        .challenges
        .into_iter()
        .map(|(id, entry)| {
            let import = &imports[&id];
            let imported = import.challenge_id.is_some();
            let problem = if imported { None } else { entry.problem() };
            let status = if entry.publishable_draft(import, &source.commit) {
                GitChallengeStatus::ReadyToPublish
            } else if imported {
                GitChallengeStatus::Imported
            } else if problem.is_some() {
                GitChallengeStatus::Blocked
            } else {
                GitChallengeStatus::New
            };
            GitChallengePreview {
                source_id: id,
                manifest: entry.manifest,
                name: entry.name,
                category: entry.category,
                delivery: entry.delivery,
                provider: entry.provider,
                attachment_count: entry.attachment_count,
                opens_at: entry.opens_at,
                retires_at: entry.retires_at,
                status,
                problem,
            }
        })
        .collect();
    Ok(Json(GitChallengeSourcePreview {
        branch: source.branch,
        commit: source.commit,
        challenges,
    }))
}

#[utoipa::path(
    post,
    path = "/api/v1/events/{event_id}/challenge-import",
    tag = "challenges",
    params(("event_id" = Uuid, Path)),
    request_body = ImportGitChallengesRequest,
    responses(
        (status = 200, body = ImportGitChallengesResponse),
        (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody),
        (status = 409, body = ErrorBody),
        (status = 422, body = ErrorBody),
        (status = 503, body = ErrorBody)
    )
)]
pub(crate) async fn import_git_challenges(
    State(state): State<AppState>,
    actor: Actor,
    headers: HeaderMap,
    Path(event_id): Path<Uuid>,
    Json(request): Json<ImportGitChallengesRequest>,
) -> ApiResult<Json<ImportGitChallengesResponse>> {
    actor.require("challenge_manage")?;
    actor.require_csrf(&headers)?;
    if !matches!(request.commit.len(), 40 | 64)
        || !request.commit.bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return Err(
            DomainError::Validation("Use the full commit ID from the Git preview.".into()).into(),
        );
    }
    let (source, imports) = load(&state, &actor, event_id).await?;
    if !source.commit.eq_ignore_ascii_case(&request.commit) {
        return Err(DomainError::Conflict(
            "Git source changed. Refresh the preview before importing.".into(),
        )
        .into());
    }

    let total = source.challenges.len();
    let mut prepared = Vec::new();
    for (id, entry) in source.challenges {
        if imports[&id].challenge_id.is_some()
            && !(request.publish && entry.publishable_draft(&imports[&id], &source.commit))
        {
            continue;
        }
        if let Some(problem) = entry.problem() {
            return Err(DomainError::Validation(format!("{}: {problem}", entry.manifest)).into());
        }
        let manifest = entry.manifest.clone();
        let managed_delivery = entry
            .provider
            .as_ref()
            .map(|provider| (entry.delivery.clone(), provider.clone()));
        let challenge =
            prepare_challenge(EventId(event_id), entry.into_request(&id, request.publish)?)?;
        prepared.push((id, manifest, managed_delivery, challenge));
    }
    let actor_id = actor.session.account.user_id;
    let now = Utc::now();
    let challenges = prepared
        .iter()
        .map(
            |(id, manifest, managed_delivery, challenge)| NewGitChallenge {
                source_id: id,
                manifest_path: manifest,
                managed_delivery: managed_delivery
                    .as_ref()
                    .map(|(mode, provider)| (mode.as_str(), provider.as_str())),
                challenge: challenge.new_record(actor_id, now),
            },
        )
        .collect();
    let result = ResourceRepository::new(state.db.pool().clone())
        .import_challenges(
            actor.session.account.organization_id,
            EventId(event_id),
            &source.commit,
            challenges,
        )
        .await?;
    for event in result.events {
        if let Err(error) = state.event_bus.publish(event).await {
            tracing::warn!(%event_id, %error, "Git import committed before realtime delivery failed");
            break;
        }
    }
    Ok(Json(ImportGitChallengesResponse {
        commit: source.commit,
        imported: result.imported,
        published_drafts: result.published_drafts,
        skipped: total - result.imported - result.published_drafts,
    }))
}

async fn load(
    state: &AppState,
    actor: &Actor,
    event_id: Uuid,
) -> ApiResult<(GitChallengeSource, BTreeMap<String, GitImportStatus>)> {
    let repository = ResourceRepository::new(state.db.pool().clone());
    let organization = actor.session.account.organization_id;
    if !repository
        .owns_event(organization, EventId(event_id))
        .await?
    {
        return Err(DomainError::NotFound.into());
    }
    let loader = state
        .challenge_sources
        .get(&event_id)
        .cloned()
        .ok_or(DomainError::NotFound)?;
    let permit = Arc::clone(&state.challenge_source_reads)
        .try_acquire_owned()
        .map_err(|_| DomainError::Unavailable("Git source is busy".into()))?;
    let source = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        loader()
    })
    .await
    .map_err(|_| DomainError::Unavailable("Git source reader stopped".into()))??;
    let ids = source.challenges.keys().cloned().collect::<Vec<_>>();
    let imports = repository
        .git_import_statuses(organization, EventId(event_id), &ids)
        .await?;
    Ok((source, imports))
}

impl GitChallenge {
    fn publishable_draft(&self, import: &GitImportStatus, commit: &str) -> bool {
        import.is_draft_at(commit)
            && !matches!(self.scoring, ScoringRule::Plugin { .. })
            && self.problem().is_none()
            && self
                .provider
                .as_deref()
                .is_some_and(|provider| import.has_release(commit, &self.delivery, provider))
    }

    fn problem(&self) -> Option<String> {
        if let GitVerification::MissingSecret(name) = &self.verification {
            return Some(format!("Configure the {name} answer for this event."));
        }
        if self.hints.len() > 64
            || self
                .hints
                .iter()
                .any(|hint| hint.id == 0 || hint.id > i32::MAX as u32)
        {
            return Some("Use at most 64 hints with IDs from 1 through 2147483647.".into());
        }
        None
    }

    fn into_request(self, source_id: &str, publish: bool) -> DomainResult<CreateChallengeRequest> {
        let mut description = self.description;
        let (kind, answer) = match self.verification {
            GitVerification::Exact(value) => {
                let kind = match self.connection {
                    Some(connection) => ChallengeKindInput::RemoteService { connection },
                    None if self.attachment_count > 0 => ChallengeKindInput::FileBacked,
                    None => ChallengeKindInput::StaticFlag,
                };
                (
                    kind,
                    AnswerInput::Exact {
                        value: value.expose_secret().into(),
                        case_insensitive: false,
                    },
                )
            }
            GitVerification::Manual => {
                if let Some(connection) = self.connection {
                    description.push_str("\n\nConnection\n\n`");
                    description.push_str(&connection.replace('`', "%60"));
                    description.push('`');
                }
                (ChallengeKindInput::ManualVerification, AnswerInput::Manual)
            }
            GitVerification::InstanceFlag => (
                ChallengeKindInput::DynamicInstance {
                    template: source_id.into(),
                },
                AnswerInput::Dynamic,
            ),
            GitVerification::MissingSecret(_) => {
                return Err(DomainError::Validation(
                    "Configure the challenge answer for this event.".into(),
                ));
            }
        };
        let scoring = match self.scoring {
            ScoringRule::Static { points } => ScoringInput::Static { points },
            ScoringRule::Dynamic {
                initial,
                minimum,
                decay,
            } => ScoringInput::Dynamic {
                initial,
                minimum,
                decay,
            },
            ScoringRule::Plugin { plugin, strategy } => ScoringInput::Plugin { plugin, strategy },
        };
        let state = if publish && !matches!(scoring, ScoringInput::Plugin { .. }) {
            ChallengeStateInput::Published
        } else {
            ChallengeStateInput::Draft
        };
        Ok(CreateChallengeRequest {
            name: self.name,
            category: self.category,
            description,
            kind,
            state,
            scoring,
            visibility: VisibilityInput {
                visible_from: self.opens_at,
                visible_until: self.retires_at,
                ..VisibilityInput::default()
            },
            tags: Vec::new(),
            max_attempts: None,
            writeups_enabled: false,
            position: 0,
            answers: vec![answer],
            hints: self
                .hints
                .into_iter()
                .map(|hint| HintInput {
                    id: hint.id,
                    content: hint.content,
                    cost: hint.cost,
                })
                .collect(),
            survey: Vec::new(),
        })
    }
}
