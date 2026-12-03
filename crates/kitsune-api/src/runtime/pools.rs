//! Organizer controls for live pool admission ceilings.

use axum::{
    Json,
    extract::{Path, State},
    http::HeaderMap,
};
use kitsune_core::{identity::EventId, instances::RuntimePoolLimits};
use kitsune_db::runtime::RuntimeRepository;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{Actor, ApiResult, AppState, ErrorBody};

use super::publish_change;

#[derive(Clone, Copy, Deserialize, Serialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct PoolLimits {
    /// Maximum occupied slots across all releases in the pool.
    max_active: u32,
    /// Maximum backlog beyond free slots at admission time.
    max_queued: u32,
    /// Override the standby target. Omit to use the release's declared target.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    warm_capacity: Option<u32>,
}

impl From<RuntimePoolLimits> for PoolLimits {
    fn from(limits: RuntimePoolLimits) -> Self {
        Self {
            max_active: limits.max_active,
            max_queued: limits.max_queued,
            warm_capacity: limits.warm_capacity,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub struct PoolLimitsResponse {
    pool_id: String,
    /// Null when each release's declared limits apply.
    operator_limits: Option<PoolLimits>,
}

/// Read live ceilings on a published pool. Requires event_manage.
#[utoipa::path(
    get, path = "/api/v1/events/{event_id}/runtime/pools/{pool_id}", tag = "challenges",
    operation_id = "get_runtime_pool_limits",
    params(("event_id" = Uuid, Path), ("pool_id" = String, Path)),
    responses((status = 200, body = PoolLimitsResponse), (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody), (status = 404, body = ErrorBody))
)]
pub(crate) async fn get(
    State(state): State<AppState>,
    actor: Actor,
    Path((event, pool_id)): Path<(Uuid, String)>,
) -> ApiResult<Json<PoolLimitsResponse>> {
    actor.require("event_manage")?;
    let limits = RuntimeRepository::new(state.db.pool())
        .pool_limits(
            actor.session.account.organization_id,
            EventId(event),
            &pool_id,
        )
        .await?;
    Ok(Json(PoolLimitsResponse {
        pool_id,
        operator_limits: limits.map(Into::into),
    }))
}

/// Set live ceilings within the pool limits declared by each release. Requires event_manage.
#[utoipa::path(
    put, path = "/api/v1/events/{event_id}/runtime/pools/{pool_id}", tag = "challenges",
    operation_id = "set_runtime_pool_limits",
    params(("event_id" = Uuid, Path), ("pool_id" = String, Path)), request_body = PoolLimits,
    responses((status = 200, body = PoolLimitsResponse), (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody), (status = 404, body = ErrorBody), (status = 422, body = ErrorBody))
)]
pub(crate) async fn set(
    State(state): State<AppState>,
    actor: Actor,
    Path((event, pool_id)): Path<(Uuid, String)>,
    headers: HeaderMap,
    Json(limits): Json<PoolLimits>,
) -> ApiResult<Json<PoolLimitsResponse>> {
    update(&state, &actor, event, pool_id, &headers, Some(limits)).await
}

/// Restore a pool's pinned release limits. Requires event_manage.
#[utoipa::path(
    delete, path = "/api/v1/events/{event_id}/runtime/pools/{pool_id}", tag = "challenges",
    operation_id = "reset_runtime_pool_limits",
    params(("event_id" = Uuid, Path), ("pool_id" = String, Path)),
    responses((status = 200, body = PoolLimitsResponse), (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody), (status = 404, body = ErrorBody))
)]
pub(crate) async fn reset(
    State(state): State<AppState>,
    actor: Actor,
    Path((event, pool_id)): Path<(Uuid, String)>,
    headers: HeaderMap,
) -> ApiResult<Json<PoolLimitsResponse>> {
    update(&state, &actor, event, pool_id, &headers, None).await
}

async fn update(
    state: &AppState,
    actor: &Actor,
    event: Uuid,
    pool_id: String,
    headers: &HeaderMap,
    limits: Option<PoolLimits>,
) -> ApiResult<Json<PoolLimitsResponse>> {
    actor.require("event_manage")?;
    actor.require_csrf(headers)?;
    let change = RuntimeRepository::new(state.db.pool())
        .set_pool_limits(
            actor.session.account.organization_id,
            EventId(event),
            actor.session.account.user_id,
            &pool_id,
            limits.map(|limits| RuntimePoolLimits {
                max_active: limits.max_active,
                max_queued: limits.max_queued,
                warm_capacity: limits.warm_capacity,
            }),
        )
        .await?;
    publish_change(state, change).await;
    Ok(Json(PoolLimitsResponse {
        pool_id,
        operator_limits: limits,
    }))
}
