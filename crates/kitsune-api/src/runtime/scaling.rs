//! Configure and inspect capacity signals through the event API.

use axum::{
    Json,
    extract::{Path, State},
    http::HeaderMap,
};
use chrono::{DateTime, Utc};
use kitsune_core::{identity::EventId, instances::RuntimeAutoscaleBounds};
use kitsune_db::runtime::{PoolScalingSnapshot, PoolScalingState, RuntimeRepository};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{Actor, ApiResult, AppState, ErrorBody};

use super::publish_change;

#[derive(Clone, Copy, Deserialize, Serialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct PoolAutoscaleBounds {
    /// Minimum number of slots to recommend until the event ends.
    min_slots: u32,
    /// Maximum slots to recommend within the pool's admission limits.
    #[schema(minimum = 1)]
    max_slots: u32,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
enum AutoscaleState {
    Disabled,
    MissingProvider,
    MixedProviders,
    AboveCeiling,
    Available,
}

#[derive(Serialize, ToSchema)]
pub struct PoolAutoscaleResponse {
    observed_at: DateTime<Utc>,
    pool_id: String,
    provider: Option<String>,
    /// Null when the pool has no autoscaling signal configured.
    bounds: Option<PoolAutoscaleBounds>,
    /// Slots occupied, including resources awaiting cleanup.
    reserved: i64,
    /// Unexpired requests that still need a provider claim.
    queued: i64,
    /// Standbys eligible for the current opening window.
    warm_target: i64,
    /// Tighter of the scaling maximum and effective release ceilings.
    effective_max_slots: Option<i64>,
    /// Omitted from Prometheus and null here when the pool cannot safely recommend a size.
    recommended_slots: Option<i64>,
    state: AutoscaleState,
}

impl From<PoolScalingSnapshot> for PoolAutoscaleResponse {
    fn from(snapshot: PoolScalingSnapshot) -> Self {
        Self {
            observed_at: snapshot.observed_at,
            pool_id: snapshot.pool,
            provider: snapshot.provider,
            bounds: snapshot.bounds.map(|bounds| PoolAutoscaleBounds {
                min_slots: bounds.min_slots,
                max_slots: bounds.max_slots,
            }),
            reserved: snapshot.reserved,
            queued: snapshot.queued,
            warm_target: snapshot.warm_target,
            effective_max_slots: snapshot.effective_max_slots,
            recommended_slots: snapshot.recommended_slots,
            state: match snapshot.state {
                PoolScalingState::Disabled => AutoscaleState::Disabled,
                PoolScalingState::MissingProvider => AutoscaleState::MissingProvider,
                PoolScalingState::MixedProviders => AutoscaleState::MixedProviders,
                PoolScalingState::AboveCeiling => AutoscaleState::AboveCeiling,
                PoolScalingState::Available => AutoscaleState::Available,
            },
        }
    }
}

/// Inspect a pool's infrastructure scaling signal. Requires event_manage.
#[utoipa::path(
    get, path = "/api/v1/events/{event_id}/runtime/pools/{pool_id}/autoscale", tag = "challenges",
    operation_id = "get_runtime_pool_autoscale",
    params(("event_id" = Uuid, Path), ("pool_id" = String, Path)),
    responses((status = 200, body = PoolAutoscaleResponse), (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody), (status = 404, body = ErrorBody))
)]
pub(crate) async fn get(
    State(state): State<AppState>,
    actor: Actor,
    Path((event, pool)): Path<(Uuid, String)>,
) -> ApiResult<Json<PoolAutoscaleResponse>> {
    actor.require("event_manage")?;
    let snapshot = RuntimeRepository::new(state.db.pool())
        .pool_scaling(actor.session.account.organization_id, EventId(event), &pool)
        .await?;
    Ok(Json(snapshot.into()))
}

/// Publish a bounded infrastructure scaling signal for a pool. Requires event_manage.
#[utoipa::path(
    put, path = "/api/v1/events/{event_id}/runtime/pools/{pool_id}/autoscale", tag = "challenges",
    operation_id = "set_runtime_pool_autoscale",
    params(("event_id" = Uuid, Path), ("pool_id" = String, Path)), request_body = PoolAutoscaleBounds,
    responses((status = 200, body = PoolAutoscaleResponse), (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody), (status = 404, body = ErrorBody), (status = 422, body = ErrorBody))
)]
pub(crate) async fn set(
    State(state): State<AppState>,
    actor: Actor,
    Path((event, pool)): Path<(Uuid, String)>,
    headers: HeaderMap,
    Json(bounds): Json<PoolAutoscaleBounds>,
) -> ApiResult<Json<PoolAutoscaleResponse>> {
    update(
        &state,
        &actor,
        event,
        &pool,
        &headers,
        Some(RuntimeAutoscaleBounds {
            min_slots: bounds.min_slots,
            max_slots: bounds.max_slots,
        }),
    )
    .await
}

/// Disable a pool's scaling signal. Requires event_manage.
#[utoipa::path(
    delete, path = "/api/v1/events/{event_id}/runtime/pools/{pool_id}/autoscale", tag = "challenges",
    operation_id = "disable_runtime_pool_autoscale",
    params(("event_id" = Uuid, Path), ("pool_id" = String, Path)),
    responses((status = 200, body = PoolAutoscaleResponse), (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody), (status = 404, body = ErrorBody))
)]
pub(crate) async fn disable(
    State(state): State<AppState>,
    actor: Actor,
    Path((event, pool)): Path<(Uuid, String)>,
    headers: HeaderMap,
) -> ApiResult<Json<PoolAutoscaleResponse>> {
    update(&state, &actor, event, &pool, &headers, None).await
}

async fn update(
    state: &AppState,
    actor: &Actor,
    event: Uuid,
    pool: &str,
    headers: &HeaderMap,
    bounds: Option<RuntimeAutoscaleBounds>,
) -> ApiResult<Json<PoolAutoscaleResponse>> {
    actor.require("event_manage")?;
    actor.require_csrf(headers)?;
    let (snapshot, change) = RuntimeRepository::new(state.db.pool())
        .set_pool_scaling(
            actor.session.account.organization_id,
            EventId(event),
            actor.session.account.user_id,
            pool,
            bounds,
        )
        .await?;
    publish_change(state, change).await;
    Ok(Json(snapshot.into()))
}
