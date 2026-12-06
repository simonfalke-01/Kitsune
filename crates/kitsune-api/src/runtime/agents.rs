//! Check in from a resident challenge agent and inspect the event's hosts.

use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
};
use chrono::{DateTime, Duration, Utc};
use kitsune_core::{identity::EventId, instances::RUNTIME_AGENT_OFFLINE_AFTER};
use kitsune_db::runtime::{RuntimeAgentStatus, RuntimeRepository};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{Actor, ApiResult, AppState, ErrorBody};

use super::{ComposeProvider, agent, publish_change};

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct RuntimeAgentHeartbeat {
    provider: ComposeProvider,
    #[schema(max_length = 64)]
    name: Option<String>,
    /// Whether the agent reached its configured container engine during this check.
    provider_reachable: bool,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
enum AgentAvailability {
    /// No check-in has been recorded for this assignment.
    Unknown,
    /// The last check-in is at least 45 seconds old.
    Offline,
    /// The agent checked in but could not reach its engine.
    EngineUnreachable,
    /// The agent checked in and could reach its engine.
    Connected,
}

#[derive(Serialize, ToSchema)]
pub struct RuntimeAgentObservation {
    id: Uuid,
    name: Option<String>,
    provider: String,
    last_seen_at: Option<DateTime<Utc>>,
    availability: AgentAvailability,
}

impl RuntimeAgentObservation {
    pub(super) fn new(agent: RuntimeAgentStatus, observed_at: DateTime<Utc>) -> Self {
        let availability = match (agent.last_seen_at, agent.provider_reachable) {
            (Some(last_seen), _)
                if observed_at - last_seen >= Duration::seconds(RUNTIME_AGENT_OFFLINE_AFTER) =>
            {
                AgentAvailability::Offline
            }
            (Some(_), Some(true)) => AgentAvailability::Connected,
            (Some(_), Some(false)) => AgentAvailability::EngineUnreachable,
            _ => AgentAvailability::Unknown,
        };
        Self {
            id: agent.id,
            name: agent.name,
            provider: agent.provider,
            last_seen_at: agent.last_seen_at,
            availability,
        }
    }
}

#[derive(Deserialize)]
pub(crate) struct ListQuery {
    before: Option<Uuid>,
}

#[derive(Serialize, ToSchema)]
pub struct RuntimeAgentList {
    observed_at: DateTime<Utc>,
    agents: Vec<RuntimeAgentListEntry>,
    /// Cursor for the next page, or null at the end.
    next_before: Option<Uuid>,
}

#[derive(Serialize, ToSchema)]
pub struct RuntimeAgentListEntry {
    #[serde(flatten)]
    observation: RuntimeAgentObservation,
    /// Whether this host can claim new workloads and hand out warm standbys.
    accepts_placements: bool,
    /// Slots on this host, including standbys and workloads awaiting cleanup.
    active_assignments: i64,
}

#[derive(Deserialize, Serialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct AgentPlacement {
    accepts_placements: bool,
}

/// Read challenge hosts that have checked in for this event. Requires instance_manage.
#[utoipa::path(
    get, path = "/api/v1/events/{event_id}/runtime/agents", tag = "challenges",
    operation_id = "list_runtime_agents",
    params(("event_id" = Uuid, Path), ("before" = Option<Uuid>, Query)),
    responses((status = 200, body = RuntimeAgentList), (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody), (status = 404, body = ErrorBody))
)]
pub(crate) async fn list(
    State(state): State<AppState>,
    actor: Actor,
    Path(event): Path<Uuid>,
    Query(query): Query<ListQuery>,
) -> ApiResult<Json<RuntimeAgentList>> {
    actor.require("instance_manage")?;
    let page = RuntimeRepository::new(state.db.pool())
        .agents(
            actor.session.account.organization_id,
            EventId(event),
            query.before,
        )
        .await?;
    Ok(Json(RuntimeAgentList {
        observed_at: page.observed_at,
        agents: page
            .agents
            .into_iter()
            .map(|agent| RuntimeAgentListEntry {
                observation: RuntimeAgentObservation::new(agent.status, page.observed_at),
                accepts_placements: agent.accepts_placements,
                active_assignments: agent.active_assignments,
            })
            .collect(),
        next_before: page.next_before,
    }))
}

/// Pause or resume new workload placement on a registered challenge host. Requires instance_manage.
#[utoipa::path(
    put, path = "/api/v1/events/{event_id}/runtime/agents/{agent_id}/placement", tag = "challenges",
    operation_id = "set_runtime_agent_placement",
    params(("event_id" = Uuid, Path), ("agent_id" = Uuid, Path)), request_body = AgentPlacement,
    responses((status = 200, body = AgentPlacement), (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody), (status = 404, body = ErrorBody), (status = 422, body = ErrorBody))
)]
pub(crate) async fn set_placement(
    State(state): State<AppState>,
    actor: Actor,
    Path((event, agent_id)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(placement): Json<AgentPlacement>,
) -> ApiResult<Json<AgentPlacement>> {
    actor.require("instance_manage")?;
    actor.require_csrf(&headers)?;
    let change = RuntimeRepository::new(state.db.pool())
        .set_agent_placement(
            actor.session.account.organization_id,
            EventId(event),
            actor.session.account.user_id,
            agent_id,
            placement.accepts_placements,
        )
        .await?;
    publish_change(&state, change).await;
    Ok(Json(placement))
}

/// Report the current provider connection from the resident challenge agent.
#[utoipa::path(
    put, path = "/api/v1/events/{event_id}/runtime/agents/{agent_id}", tag = "challenges",
    operation_id = "heartbeat_runtime_agent",
    params(("event_id" = Uuid, Path), ("agent_id" = Uuid, Path)), request_body = RuntimeAgentHeartbeat,
    responses((status = 204), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody), (status = 422, body = ErrorBody))
)]
pub(crate) async fn heartbeat(
    State(state): State<AppState>,
    actor: Actor,
    Path((event, id)): Path<(Uuid, Uuid)>,
    Json(request): Json<RuntimeAgentHeartbeat>,
) -> ApiResult<StatusCode> {
    let agent = agent(&actor, event, id)?;
    RuntimeRepository::new(state.db.pool())
        .heartbeat(
            agent,
            request.provider.as_str(),
            request.name.as_deref(),
            request.provider_reachable,
        )
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
