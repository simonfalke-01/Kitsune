//! Dispatch gateway probes to the runtime agent responsible for the workload.

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse as _, Response},
};
use kitsune_db::runtime::RuntimeRepository;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{Actor, ApiResult, AppState, ErrorBody};

use super::{ComposeProvider, agent, publish_change};

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct RuntimeHealthClaimRequest {
    agent: Uuid,
    provider: ComposeProvider,
}

#[derive(Serialize, ToSchema)]
struct RuntimeHealthProbe {
    instance_id: Uuid,
    /// Gateway service from the pinned release.
    service: String,
    #[schema(minimum = 1, maximum = 65535)]
    port: i32,
    /// The pinned TCP or HTTP readiness rule.
    readiness: Value,
}

#[derive(Serialize, ToSchema)]
pub struct RuntimeHealthClaimResponse {
    lease: Uuid,
    probes: Vec<RuntimeHealthProbe>,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct RuntimeHealthResult {
    instance_id: Uuid,
    healthy: bool,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct RuntimeHealthReportRequest {
    agent: Uuid,
    lease: Uuid,
    /// One result per instance in the leased batch. Results for stale leases are ignored.
    results: Vec<RuntimeHealthResult>,
}

/// Claim checks for due gateways assigned to this agent. Requires an event-scoped runtime token.
#[utoipa::path(
    post, path = "/api/v1/events/{event_id}/runtime/health", tag = "challenges",
    operation_id = "claim_runtime_health",
    params(("event_id" = Uuid, Path)), request_body = RuntimeHealthClaimRequest,
    responses((status = 200, body = RuntimeHealthClaimResponse), (status = 204),
        (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody))
)]
pub(crate) async fn claim(
    State(state): State<AppState>,
    actor: Actor,
    Path(event): Path<Uuid>,
    Json(request): Json<RuntimeHealthClaimRequest>,
) -> ApiResult<Response> {
    let agent = agent(&actor, event, request.agent)?;
    let lease = Uuid::new_v4();
    let probes = RuntimeRepository::new(state.db.pool())
        .claim_health(agent, request.provider.as_str(), lease)
        .await?;
    if probes.is_empty() {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    Ok(Json(RuntimeHealthClaimResponse {
        lease,
        probes: probes
            .into_iter()
            .map(|probe| RuntimeHealthProbe {
                instance_id: probe.instance_id,
                service: probe.service,
                port: probe.port,
                readiness: probe.readiness,
            })
            .collect(),
    })
    .into_response())
}

/// Report live gateway checks. A stopped or reassigned workload cannot be made ready by a stale result.
#[utoipa::path(
    put, path = "/api/v1/events/{event_id}/runtime/health", tag = "challenges",
    operation_id = "report_runtime_health",
    params(("event_id" = Uuid, Path)), request_body = RuntimeHealthReportRequest,
    responses((status = 204), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody), (status = 422, body = ErrorBody))
)]
pub(crate) async fn report(
    State(state): State<AppState>,
    actor: Actor,
    Path(event): Path<Uuid>,
    Json(request): Json<RuntimeHealthReportRequest>,
) -> ApiResult<StatusCode> {
    let agent = agent(&actor, event, request.agent)?;
    let results = request
        .results
        .into_iter()
        .map(|result| (result.instance_id, result.healthy))
        .collect::<Vec<_>>();
    for change in RuntimeRepository::new(state.db.pool())
        .report_health(agent, request.lease, &results)
        .await?
    {
        publish_change(&state, Some(change)).await;
    }
    Ok(StatusCode::NO_CONTENT)
}
