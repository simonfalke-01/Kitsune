//! Organizer log capture through the assigned challenge agent.

use std::time::Duration;

use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse as _, Response},
};
use kitsune_core::{
    DomainError,
    identity::{ChallengeId, EventId},
    instances::RUNTIME_LOG_BYTES,
};
use kitsune_db::runtime::RuntimeRepository;
use secrecy::ExposeSecret as _;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use super::{Actor, ApiResult, AppState, ComposeProvider, ErrorBody, agent, runtime_flag};

#[derive(Serialize, ToSchema)]
pub struct RuntimeLogsResponse {
    output: String,
    truncated: bool,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct RuntimeLogsClaimRequest {
    agent: Uuid,
    provider: ComposeProvider,
}

#[derive(Serialize, ToSchema)]
pub struct RuntimeLogsClaimResponse {
    id: Uuid,
    instance_id: Uuid,
    lease: Uuid,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct RuntimeLogsResultRequest {
    agent: Uuid,
    instance_id: Uuid,
    lease: Uuid,
    /// Null when the agent could not capture logs.
    output: Option<String>,
    truncated: bool,
}

/// Capture up to 100 recent log lines per service with a 32 KiB output limit.
#[utoipa::path(
    post, path = "/api/v1/events/{event_id}/challenges/{challenge_id}/instances/{instance_id}/logs",
    tag = "challenges", params(("event_id" = Uuid, Path), ("challenge_id" = Uuid, Path), ("instance_id" = Uuid, Path)),
    responses((status = 200, body = RuntimeLogsResponse), (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody), (status = 404, body = ErrorBody),
        (status = 409, body = ErrorBody), (status = 503, body = ErrorBody))
)]
pub(crate) async fn capture(
    State(state): State<AppState>,
    actor: Actor,
    Path((event, challenge, instance)): Path<(Uuid, Uuid, Uuid)>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    actor.require("instance_manage")?;
    actor.require_csrf(&headers)?;
    let repo = RuntimeRepository::new(state.db.pool());
    let id = repo
        .request_logs(
            actor.session.account.organization_id,
            EventId(event),
            ChallengeId(challenge),
            actor.session.account.user_id,
            instance,
        )
        .await?;
    let result = tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            if let Some(result) = repo.take_logs(id).await? {
                return Ok::<_, DomainError>(result);
            }
            tokio::time::sleep(Duration::from_millis(350)).await;
        }
    })
    .await;
    if !matches!(result, Ok(Ok(_))) {
        repo.discard_logs(id).await?;
    }
    let Ok(result) = result else {
        return Ok(capture_unavailable(
            "The challenge agent did not return logs in time. Check that it is running and retry.",
        ));
    };
    let result = result?;
    let Some(output) = result.output else {
        return Ok(capture_unavailable(
            "The challenge agent could not read logs. Check the instance state and retry.",
        ));
    };
    Ok((
        [(header::CACHE_CONTROL, "no-store")],
        Json(RuntimeLogsResponse {
            output,
            truncated: result.truncated,
        }),
    )
        .into_response())
}

fn capture_unavailable(message: &'static str) -> Response {
    (
        StatusCode::SERVICE_UNAVAILABLE,
        Json(ErrorBody {
            code: "runtime_logs_unavailable",
            message: message.into(),
        }),
    )
        .into_response()
}

#[utoipa::path(
    post, path = "/api/v1/events/{event_id}/runtime/logs/claim", tag = "challenges",
    params(("event_id" = Uuid, Path)), request_body = RuntimeLogsClaimRequest,
    responses((status = 200, body = RuntimeLogsClaimResponse), (status = 204),
        (status = 401, body = ErrorBody), (status = 403, body = ErrorBody))
)]
pub(crate) async fn claim(
    State(state): State<AppState>,
    actor: Actor,
    Path(event): Path<Uuid>,
    Json(request): Json<RuntimeLogsClaimRequest>,
) -> ApiResult<Response> {
    let agent = agent(&actor, event, request.agent)?;
    let provider = match request.provider {
        ComposeProvider::Docker => "docker",
        ComposeProvider::Podman => "podman",
    };
    let lease = Uuid::new_v4();
    let claim = RuntimeRepository::new(state.db.pool())
        .claim_logs(agent, provider, lease)
        .await?;
    Ok(match claim {
        Some(claim) => Json(RuntimeLogsClaimResponse {
            id: claim.id,
            instance_id: claim.instance_id,
            lease,
        })
        .into_response(),
        None => StatusCode::NO_CONTENT.into_response(),
    })
}

#[utoipa::path(
    put, path = "/api/v1/events/{event_id}/runtime/logs/{request_id}", tag = "challenges",
    params(("event_id" = Uuid, Path), ("request_id" = Uuid, Path)), request_body = RuntimeLogsResultRequest,
    responses((status = 204), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
        (status = 409, body = ErrorBody), (status = 422, body = ErrorBody))
)]
pub(crate) async fn complete(
    State(state): State<AppState>,
    actor: Actor,
    Path((event, id)): Path<(Uuid, Uuid)>,
    Json(request): Json<RuntimeLogsResultRequest>,
) -> ApiResult<StatusCode> {
    let agent = agent(&actor, event, request.agent)?;
    if request
        .output
        .as_ref()
        .is_some_and(|output| output.len() > RUNTIME_LOG_BYTES)
    {
        return Err(DomainError::Validation("The log capture exceeds 32 KiB.".into()).into());
    }
    let flag = runtime_flag(&state, event, request.instance_id);
    let output = request
        .output
        .map(|output| clean_output(&output, flag.expose_secret()));
    RuntimeRepository::new(state.db.pool())
        .complete_logs(
            agent,
            id,
            request.instance_id,
            request.lease,
            output.as_deref(),
            request.truncated,
        )
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

fn clean_output(output: &str, flag: &str) -> String {
    let text: String = output
        .chars()
        .filter(|character| matches!(character, '\n' | '\t') || !character.is_control())
        .collect();
    text.replace(flag, "[redacted]")
}

#[cfg(test)]
mod tests {
    use super::clean_output;

    #[test]
    fn removes_controls_and_redacts_the_runtime_flag() {
        assert_eq!(
            clean_output("flag=kit{f\u{1b}ixture}\r\n\tready\0", "kit{fixture}"),
            "flag=[redacted]\n\tready"
        );
    }
}
