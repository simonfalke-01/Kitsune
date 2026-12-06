//! Participant and organizer instance operations and authenticated agent work.

pub(crate) mod agents;
pub(crate) mod health;
pub(crate) mod logs;
pub(crate) mod pools;
pub(crate) mod scaling;

use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse as _, Response},
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{DateTime, Datelike as _, Duration, Utc};
use hmac::{Hmac, KeyInit, Mac};
use kitsune_core::{
    DomainError, EventEnvelope,
    identity::{ChallengeId, EventId, UserId},
};
use kitsune_db::runtime::{
    PlayerRuntime, RuntimeAgent, RuntimeAgentStatus, RuntimeInstance, RuntimeInventoryEntry,
    RuntimeMutation, RuntimeOutcome, RuntimeRepository, RuntimeStatistics, SharedReplicas,
};
use kitsune_orchestrator::browser::{BROWSER_LAUNCH_PATH, BrowserOrigin};
use secrecy::{ExposeSecret as _, SecretString};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::Sha256;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{Actor, ApiResult, AppState, ErrorBody};

#[derive(Serialize, ToSchema)]
pub struct ManagedInstanceResponse {
    id: Uuid,
    challenge_id: Uuid,
    release_id: Uuid,
    state: String,
    failure: Option<String>,
    connection: Option<Value>,
    /// Null for shared workloads without a scheduled retirement.
    expires_at: Option<DateTime<Utc>>,
    /// Whether this workload is shared by all registered competitors.
    shared: bool,
}

#[derive(Serialize, ToSchema)]
pub struct ManagedInventoryEntry {
    id: Uuid,
    release_id: Uuid,
    pool_id: String,
    provider: String,
    user_id: Option<Uuid>,
    team_id: Option<Uuid>,
    owner_name: Option<String>,
    shared: bool,
    /// Replica number in the shared release. Null for participant instances.
    shared_replica: Option<i16>,
    /// This release owns the player route once the event is open.
    shared_serving: bool,
    state: String,
    /// `cleanup_failed` means the assigned agent will retry teardown and the slot stays reserved.
    failure: Option<String>,
    expires_at: Option<DateTime<Utc>>,
    /// Assigned challenge host, including the last check-in. Null for unassigned requests.
    agent: Option<agents::RuntimeAgentObservation>,
}

impl ManagedInventoryEntry {
    fn from_entry(entry: RuntimeInventoryEntry, observed_at: DateTime<Utc>) -> Self {
        let agent = entry.agent_id.map(|id| {
            agents::RuntimeAgentObservation::new(
                RuntimeAgentStatus {
                    id,
                    name: entry.agent_name,
                    provider: entry.provider.clone(),
                    provider_reachable: entry.agent_provider_reachable,
                    last_seen_at: entry.agent_last_seen_at,
                },
                observed_at,
            )
        });
        Self {
            id: entry.id,
            release_id: entry.release_id,
            pool_id: entry.pool_id,
            provider: entry.provider,
            user_id: entry.user_id,
            team_id: entry.team_id,
            owner_name: entry.owner_name,
            shared: entry.shared,
            shared_replica: entry.shared_replica,
            shared_serving: entry.shared_serving,
            state: entry.state,
            failure: entry.failure,
            expires_at: scheduled_expiry(entry.expires_at),
            agent,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub struct ManagedInventoryResponse {
    instances: Vec<ManagedInventoryEntry>,
    /// Pass this value as before to retrieve the next page.
    next_before: Option<Uuid>,
}

/// Counts for the selected challenge, across all its pinned releases.
#[derive(Serialize, ToSchema)]
pub struct ManagedRuntimeCounts {
    queued: i64,
    starting: i64,
    ready: i64,
    unhealthy: i64,
    stopping: i64,
    /// Expired workloads or requests awaiting the transition to cleanup.
    expired: i64,
}

/// Occupancy across the event, shown against the selected challenge's release limits.
#[derive(Serialize, ToSchema)]
pub struct ManagedPoolStatistics {
    id: String,
    provider: String,
    enabled: bool,
    /// Includes starting, ready, unhealthy, and stopping workloads until cleanup is confirmed.
    reserved: i64,
    /// Requests awaiting a claim, including those which can use a free slot.
    queued: i64,
    max_active: u32,
    /// Backlog allowance beyond free active slots.
    max_queued: u32,
    /// Target number of unassigned standbys within the active slot limit.
    warm_capacity: u32,
    /// Unassigned standbys that passed startup readiness.
    warm_ready: i64,
    /// Unassigned standbys still starting.
    warm_starting: i64,
    /// Live ceilings configured by the event operator, if any.
    operator_limits: Option<pools::PoolLimits>,
    /// Capacity permits another request under these release limits.
    accepts_requests: bool,
}

#[derive(Serialize, ToSchema)]
pub struct ManagedStatisticsResponse {
    observed_at: DateTime<Utc>,
    release_id: Option<Uuid>,
    delivery: Option<String>,
    shared_state: Option<String>,
    shared_paused: bool,
    shared_release_failed: bool,
    shared_replicas: Option<SharedReplicaStatus>,
    instances: ManagedRuntimeCounts,
    pools: Vec<ManagedPoolStatistics>,
}

impl From<RuntimeStatistics> for ManagedStatisticsResponse {
    fn from(stats: RuntimeStatistics) -> Self {
        let counts = stats.instances;
        Self {
            observed_at: stats.observed_at,
            release_id: stats.release_id,
            delivery: stats.delivery,
            shared_state: stats.shared_state,
            shared_paused: stats.shared_paused,
            shared_release_failed: stats.shared_release_failed,
            shared_replicas: stats.shared_replicas.map(Into::into),
            instances: ManagedRuntimeCounts {
                queued: counts.queued,
                starting: counts.starting,
                ready: counts.ready,
                unhealthy: counts.unhealthy,
                stopping: counts.stopping,
                expired: counts.expired,
            },
            pools: stats
                .pools
                .into_iter()
                .map(|entry| ManagedPoolStatistics {
                    id: entry.pool.id,
                    provider: entry.pool.provider.as_str().to_owned(),
                    enabled: entry.pool.enabled,
                    reserved: entry.reserved,
                    queued: entry.queued,
                    max_active: entry.pool.max_active,
                    max_queued: entry.pool.max_queued,
                    warm_capacity: entry.pool.warm_capacity,
                    warm_ready: entry.warm_ready,
                    warm_starting: entry.warm_starting,
                    operator_limits: entry.operator_limits.map(Into::into),
                    accepts_requests: entry.accepts_requests,
                })
                .collect(),
        }
    }
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SetSharedReplicasRequest {
    /// Desired size of the shared deployment. Use the stop operation to pause it.
    #[schema(minimum = 1, maximum = 16)]
    replicas: i16,
}

#[derive(Serialize, ToSchema)]
pub struct SharedReplicaStatus {
    /// Saved target for the shared challenge.
    desired: i16,
    /// Maximum target declared in the current release, up to the platform limit.
    maximum: i16,
    /// Ready replicas of the latest release, including a staged replacement.
    ready: i64,
    /// Replicas accepting new player connections from the serving release.
    serving: i64,
    /// Release currently assigned to the player route.
    serving_release_id: Option<Uuid>,
}

impl From<SharedReplicas> for SharedReplicaStatus {
    fn from(status: SharedReplicas) -> Self {
        Self {
            desired: status.desired,
            maximum: status.maximum,
            ready: status.ready,
            serving: status.serving,
            serving_release_id: status.serving_release_id,
        }
    }
}

#[derive(Deserialize)]
pub(crate) struct InventoryQuery {
    before: Option<Uuid>,
}

impl From<RuntimeInstance> for ManagedInstanceResponse {
    fn from(instance: RuntimeInstance) -> Self {
        Self {
            id: instance.id,
            challenge_id: instance.challenge_id,
            release_id: instance.release_id,
            state: instance.state,
            failure: instance.failure,
            connection: instance.connection,
            expires_at: scheduled_expiry(instance.expires_at),
            shared: instance.shared,
        }
    }
}

fn scheduled_expiry(expires_at: DateTime<Utc>) -> Option<DateTime<Utc>> {
    (expires_at.year() != 9999).then_some(expires_at)
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
enum ComposeProvider {
    Docker,
    Podman,
}

impl ComposeProvider {
    const fn as_str(&self) -> &'static str {
        match self {
            Self::Docker => "docker",
            Self::Podman => "podman",
        }
    }
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct RuntimeClaimRequest {
    agent: Uuid,
    providers: Vec<ComposeProvider>,
    /// The host can serve private workloads through its configured relay.
    #[serde(default)]
    relay_available: bool,
}

#[derive(Serialize, ToSchema)]
pub struct RuntimeClaimResponse {
    id: Uuid,
    lease: Uuid,
    pool_id: String,
    state: String,
    artifact: Value,
    expires_at: DateTime<Utc>,
    shared: bool,
    /// Secret delivered only to the leased agent during provisioning.
    flag: Option<String>,
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
enum Report {
    Ready,
    StartupFailed,
    Cleaned,
    CleanupFailed,
    Interrupted,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct RuntimeReportRequest {
    agent: Uuid,
    lease: Uuid,
    outcome: Report,
    /// HTTPS origin where the challenge host accepts data connections.
    relay_origin: Option<String>,
    /// Dedicated HTTPS base origin for per-instance browser hosts.
    browser_base: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub struct RuntimeAccessResponse {
    instance_id: Uuid,
    relay_url: String,
    ticket: String,
    expires_at: DateTime<Utc>,
}

#[derive(Serialize, ToSchema)]
pub struct BrowserAccessResponse {
    /// HTTPS endpoint that accepts the ticket in a form POST.
    launch_url: String,
    ticket: String,
    expires_at: DateTime<Utc>,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct RelayAuthorizeRequest {
    agent: Uuid,
    ticket: String,
    #[serde(default)]
    browser: bool,
}

#[derive(Serialize, ToSchema)]
pub struct RelayAuthorizeResponse {
    provider: String,
    service: String,
    port: u16,
}

#[utoipa::path(
    get, path = "/api/v1/events/{event_id}/challenges/{challenge_id}/instance", tag = "challenges",
    params(("event_id" = Uuid, Path), ("challenge_id" = Uuid, Path)),
    responses((status = 200, body = ManagedInstanceResponse), (status = 204), (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody), (status = 404, body = ErrorBody), (status = 409, body = ErrorBody))
)]
pub(crate) async fn current(
    State(state): State<AppState>,
    actor: Actor,
    Path((event, challenge)): Path<(Uuid, Uuid)>,
) -> ApiResult<Response> {
    let player = player(&actor, event, challenge)?;
    let instance = RuntimeRepository::new(state.db.pool())
        .current(player)
        .await?;
    let mut response = instance.map_or_else(
        || StatusCode::NO_CONTENT.into_response(),
        |instance| Json(ManagedInstanceResponse::from(instance)).into_response(),
    );
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        "no-store".parse().expect("static cache control"),
    );
    Ok(response)
}

#[utoipa::path(
    post, path = "/api/v1/events/{event_id}/challenges/{challenge_id}/instance", tag = "challenges",
    params(("event_id" = Uuid, Path), ("challenge_id" = Uuid, Path)),
    responses((status = 200, body = ManagedInstanceResponse), (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody), (status = 404, body = ErrorBody), (status = 409, body = ErrorBody), (status = 429, body = ErrorBody))
)]
pub(crate) async fn request(
    State(state): State<AppState>,
    actor: Actor,
    Path((event, challenge)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
) -> ApiResult<Json<ManagedInstanceResponse>> {
    actor.require("submission_create")?;
    actor.require_csrf(&headers)?;
    let player = player(&actor, event, challenge)?;
    let mutation = RuntimeRepository::new(state.db.pool())
        .request(player)
        .await?;
    Ok(Json(deliver(&state, mutation).await))
}

#[derive(Deserialize)]
pub(crate) struct StopQuery {
    expected_instance: Option<Uuid>,
}

#[utoipa::path(
    delete, path = "/api/v1/events/{event_id}/challenges/{challenge_id}/instance", tag = "challenges",
    params(("event_id" = Uuid, Path), ("challenge_id" = Uuid, Path),
        ("expected_instance" = Option<Uuid>, Query, description = "Stop only this instance if it is still the active lease")),
    responses((status = 200, body = ManagedInstanceResponse), (status = 204), (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody), (status = 404, body = ErrorBody), (status = 409, body = ErrorBody))
)]
pub(crate) async fn stop(
    State(state): State<AppState>,
    actor: Actor,
    Path((event, challenge)): Path<(Uuid, Uuid)>,
    Query(query): Query<StopQuery>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    actor.require("submission_create")?;
    actor.require_csrf(&headers)?;
    let player = player(&actor, event, challenge)?;
    let mutation = RuntimeRepository::new(state.db.pool())
        .stop(player, query.expected_instance)
        .await?;
    Ok(match mutation {
        Some(mutation) => Json(deliver(&state, mutation).await).into_response(),
        None => StatusCode::NO_CONTENT.into_response(),
    })
}

#[utoipa::path(
    get, path = "/api/v1/events/{event_id}/challenges/{challenge_id}/instances", tag = "challenges",
    params(("event_id" = Uuid, Path), ("challenge_id" = Uuid, Path), ("before" = Option<Uuid>, Query)),
    responses((status = 200, body = ManagedInventoryResponse), (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody), (status = 404, body = ErrorBody))
)]
pub(crate) async fn inventory(
    State(state): State<AppState>,
    actor: Actor,
    Path((event, challenge)): Path<(Uuid, Uuid)>,
    Query(query): Query<InventoryQuery>,
) -> ApiResult<Json<ManagedInventoryResponse>> {
    actor.require("instance_manage")?;
    let page = RuntimeRepository::new(state.db.pool())
        .inventory(
            actor.session.account.organization_id,
            EventId(event),
            ChallengeId(challenge),
            query.before,
        )
        .await?;
    Ok(Json(ManagedInventoryResponse {
        instances: page
            .instances
            .into_iter()
            .map(|entry| ManagedInventoryEntry::from_entry(entry, page.observed_at))
            .collect(),
        next_before: page.next_before,
    }))
}

/// Read stored challenge lifecycle counts and event pool occupancy. Requires instance_manage.
#[utoipa::path(
    get, path = "/api/v1/events/{event_id}/challenges/{challenge_id}/runtime-stats", tag = "challenges",
    params(("event_id" = Uuid, Path), ("challenge_id" = Uuid, Path)),
    responses((status = 200, body = ManagedStatisticsResponse), (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody), (status = 404, body = ErrorBody))
)]
pub(crate) async fn statistics(
    State(state): State<AppState>,
    actor: Actor,
    Path((event, challenge)): Path<(Uuid, Uuid)>,
) -> ApiResult<Json<ManagedStatisticsResponse>> {
    actor.require("instance_manage")?;
    let snapshot = RuntimeRepository::new(state.db.pool())
        .statistics(
            actor.session.account.organization_id,
            EventId(event),
            ChallengeId(challenge),
        )
        .await?;
    Ok(Json(snapshot.into()))
}

/// Stop a private instance or one shared replica. A shared target is reapplied after cleanup.
#[utoipa::path(
    delete, path = "/api/v1/events/{event_id}/challenges/{challenge_id}/instances/{instance_id}", tag = "challenges",
    params(("event_id" = Uuid, Path), ("challenge_id" = Uuid, Path), ("instance_id" = Uuid, Path)),
    responses((status = 204, description = "Access revoked and cleanup requested if needed"),
        (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody))
)]
pub(crate) async fn stop_managed(
    State(state): State<AppState>,
    actor: Actor,
    Path((event, challenge, instance)): Path<(Uuid, Uuid, Uuid)>,
    headers: HeaderMap,
) -> ApiResult<StatusCode> {
    actor.require("instance_manage")?;
    actor.require_csrf(&headers)?;
    let change = RuntimeRepository::new(state.db.pool())
        .stop_managed(
            actor.session.account.organization_id,
            EventId(event),
            ChallengeId(challenge),
            actor.session.account.user_id,
            instance,
        )
        .await?;
    publish_change(&state, change).await;
    Ok(StatusCode::NO_CONTENT)
}

/// Start the shared stack pinned to the current published release.
#[utoipa::path(
    post, path = "/api/v1/events/{event_id}/challenges/{challenge_id}/shared-instance", tag = "challenges",
    params(("event_id" = Uuid, Path), ("challenge_id" = Uuid, Path)),
    responses((status = 200, body = ManagedInstanceResponse), (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody), (status = 404, body = ErrorBody),
        (status = 409, body = ErrorBody), (status = 429, body = ErrorBody))
)]
pub(crate) async fn start_shared(
    State(state): State<AppState>,
    actor: Actor,
    Path((event, challenge)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
) -> ApiResult<Json<ManagedInstanceResponse>> {
    actor.require("instance_manage")?;
    actor.require_csrf(&headers)?;
    let mutation = RuntimeRepository::new(state.db.pool())
        .start_shared(
            actor.session.account.organization_id,
            EventId(event),
            ChallengeId(challenge),
            actor.session.account.user_id,
        )
        .await?;
    Ok(Json(deliver(&state, mutation).await))
}

/// Stop the shared stack and revoke its relay access.
#[utoipa::path(
    delete, path = "/api/v1/events/{event_id}/challenges/{challenge_id}/shared-instance", tag = "challenges",
    params(("event_id" = Uuid, Path), ("challenge_id" = Uuid, Path)),
    responses((status = 204), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody))
)]
pub(crate) async fn stop_shared(
    State(state): State<AppState>,
    actor: Actor,
    Path((event, challenge)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
) -> ApiResult<StatusCode> {
    actor.require("instance_manage")?;
    actor.require_csrf(&headers)?;
    let changes = RuntimeRepository::new(state.db.pool())
        .stop_shared(
            actor.session.account.organization_id,
            EventId(event),
            ChallengeId(challenge),
            actor.session.account.user_id,
        )
        .await?;
    for change in changes {
        publish_change(&state, Some(change)).await;
    }
    Ok(StatusCode::NO_CONTENT)
}

/// Set the desired size of a shared challenge. Requires instance_manage.
#[utoipa::path(
    put, path = "/api/v1/events/{event_id}/challenges/{challenge_id}/shared-replicas", tag = "challenges",
    params(("event_id" = Uuid, Path), ("challenge_id" = Uuid, Path)), request_body = SetSharedReplicasRequest,
    responses((status = 200, body = SharedReplicaStatus), (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody), (status = 404, body = ErrorBody), (status = 409, body = ErrorBody),
        (status = 422, body = ErrorBody))
)]
pub(crate) async fn set_shared_replicas(
    State(state): State<AppState>,
    actor: Actor,
    Path((event, challenge)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(request): Json<SetSharedReplicasRequest>,
) -> ApiResult<Json<SharedReplicaStatus>> {
    actor.require("instance_manage")?;
    actor.require_csrf(&headers)?;
    let (status, event) = RuntimeRepository::new(state.db.pool())
        .set_shared_replicas(
            actor.session.account.organization_id,
            EventId(event),
            ChallengeId(challenge),
            actor.session.account.user_id,
            request.replicas,
        )
        .await?;
    publish_change(&state, event).await;
    Ok(Json(status.into()))
}

#[utoipa::path(
    post, path = "/api/v1/events/{event_id}/runtime/claim", tag = "challenges",
    params(("event_id" = Uuid, Path)), request_body = RuntimeClaimRequest,
    responses((status = 200, body = RuntimeClaimResponse), (status = 204), (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody), (status = 404, body = ErrorBody))
)]
pub(crate) async fn claim(
    State(state): State<AppState>,
    actor: Actor,
    Path(event): Path<Uuid>,
    Json(request): Json<RuntimeClaimRequest>,
) -> ApiResult<Response> {
    let agent = agent(&actor, event, request.agent)?;
    let providers = request
        .providers
        .iter()
        .map(ComposeProvider::as_str)
        .collect::<Vec<_>>();
    let lease = Uuid::new_v4();
    let work = RuntimeRepository::new(state.db.pool())
        .claim(agent, &providers, lease, request.relay_available)
        .await?;
    Ok(match work {
        Some(work) => {
            let flag = (work.state == "provisioning" && !work.shared).then(|| {
                runtime_flag(&state, event, work.id)
                    .expose_secret()
                    .to_owned()
            });
            (
                [(header::CACHE_CONTROL, "no-store")],
                Json(RuntimeClaimResponse {
                    id: work.id,
                    lease,
                    pool_id: work.pool_id,
                    state: work.state,
                    artifact: work.artifact,
                    expires_at: work.expires_at,
                    shared: work.shared,
                    flag,
                }),
            )
                .into_response()
        }
        None => StatusCode::NO_CONTENT.into_response(),
    })
}

#[utoipa::path(
    put, path = "/api/v1/events/{event_id}/runtime/{instance_id}", tag = "challenges",
    params(("event_id" = Uuid, Path), ("instance_id" = Uuid, Path)), request_body = RuntimeReportRequest,
    responses((status = 200, body = ManagedInstanceResponse), (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody), (status = 404, body = ErrorBody), (status = 409, body = ErrorBody))
)]
pub(crate) async fn complete(
    State(state): State<AppState>,
    actor: Actor,
    Path((event, id)): Path<(Uuid, Uuid)>,
    Json(request): Json<RuntimeReportRequest>,
) -> ApiResult<Json<ManagedInstanceResponse>> {
    let agent = agent(&actor, event, request.agent)?;
    let flag = runtime_flag(&state, event, id);
    let mut connection = request
        .relay_origin
        .as_deref()
        .map(relay_origin)
        .transpose()?
        .map(|origin| json!({"protocol":"tcp", "transport":"websocket", "relay_origin":origin}));
    if let Some(value) = request.browser_base
        && let Some(connection) = &mut connection
    {
        let base = BrowserOrigin::new(&value, &state.public_origin)?;
        connection["browser_base"] = base.origin().into();
    }
    let outcome = match request.outcome {
        Report::Ready => RuntimeOutcome::Ready {
            connection: connection.as_ref(),
            flag: &flag,
        },
        Report::StartupFailed => RuntimeOutcome::Failed,
        Report::Cleaned => RuntimeOutcome::Cleaned,
        Report::CleanupFailed => RuntimeOutcome::CleanupFailed,
        Report::Interrupted => RuntimeOutcome::Interrupted,
    };
    let mutation = RuntimeRepository::new(state.db.pool())
        .complete(agent, id, request.lease, outcome)
        .await?;
    Ok(Json(deliver(&state, mutation).await))
}

#[utoipa::path(
    post, path = "/api/v1/events/{event_id}/challenges/{challenge_id}/instance/access", tag = "challenges",
    params(("event_id" = Uuid, Path), ("challenge_id" = Uuid, Path)),
    responses((status = 200, body = RuntimeAccessResponse), (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody), (status = 404, body = ErrorBody), (status = 409, body = ErrorBody))
)]
pub(crate) async fn access(
    State(state): State<AppState>,
    actor: Actor,
    Path((event, challenge)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    actor.require_csrf(&headers)?;
    let player = player(&actor, event, challenge)?;
    let target = RuntimeRepository::new(state.db.pool())
        .relay_target(player)
        .await?;
    let expires_at = target.expires_at.min(Utc::now() + Duration::minutes(10));
    let ticket = Ticket {
        event,
        instance: target.instance,
        user: player.user.0,
        expires_at: expires_at.timestamp(),
        session: None,
    };
    let origin = relay_origin(&target.origin)?;
    let mut url = url::Url::parse(&origin)
        .map_err(|_| DomainError::Unavailable("Invalid relay origin.".into()))?;
    let scheme = if url.scheme() == "https" { "wss" } else { "ws" };
    url.set_scheme(scheme)
        .map_err(|()| DomainError::Unavailable("Invalid relay scheme.".into()))?;
    url.set_path(&format!("/relay/{}", target.instance));
    Ok((
        [(header::CACHE_CONTROL, "no-store")],
        Json(RuntimeAccessResponse {
            instance_id: target.instance,
            relay_url: url.into(),
            ticket: ticket.encode(&state),
            expires_at,
        }),
    )
        .into_response())
}

#[utoipa::path(
    post, path = "/api/v1/events/{event_id}/challenges/{challenge_id}/instance/browser-access", tag = "challenges",
    params(("event_id" = Uuid, Path), ("challenge_id" = Uuid, Path)),
    responses((status = 200, body = BrowserAccessResponse), (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody), (status = 404, body = ErrorBody), (status = 409, body = ErrorBody))
)]
pub(crate) async fn browser_access(
    State(state): State<AppState>,
    actor: Actor,
    Path((event, challenge)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    actor.require_interactive_session()?;
    actor.require_csrf(&headers)?;
    let player = player(&actor, event, challenge)?;
    let session = &actor.session.account;
    let target = RuntimeRepository::new(state.db.pool())
        .browser_target(player, None, session.session_id)
        .await?;
    let base = target
        .browser_base
        .as_deref()
        .ok_or(DomainError::NotFound)?;
    let mut launch = BrowserOrigin::new(base, &state.public_origin)?.instance(target.instance);
    launch.set_path(BROWSER_LAUNCH_PATH);
    let expires_at = target
        .expires_at
        .min(session.expires_at)
        .min(Utc::now() + Duration::minutes(10));
    let ticket = Ticket {
        event,
        instance: target.instance,
        user: player.user.0,
        expires_at: expires_at.timestamp(),
        session: Some(session.session_id),
    };
    Ok((
        [(header::CACHE_CONTROL, "no-store")],
        Json(BrowserAccessResponse {
            launch_url: launch.into(),
            ticket: ticket.encode(&state),
            expires_at,
        }),
    )
        .into_response())
}

#[utoipa::path(
    post, path = "/api/v1/events/{event_id}/runtime/{instance_id}/relay-authorize", tag = "challenges",
    params(("event_id" = Uuid, Path), ("instance_id" = Uuid, Path)), request_body = RelayAuthorizeRequest,
    responses((status = 200, body = RelayAuthorizeResponse), (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody), (status = 404, body = ErrorBody), (status = 409, body = ErrorBody))
)]
pub(crate) async fn relay_authorize(
    State(state): State<AppState>,
    actor: Actor,
    Path((event, id)): Path<(Uuid, Uuid)>,
    Json(request): Json<RelayAuthorizeRequest>,
) -> ApiResult<Json<RelayAuthorizeResponse>> {
    let agent = agent(&actor, event, request.agent)?;
    let ticket =
        Ticket::decode(&state, &request.ticket, request.browser).ok_or(DomainError::Forbidden)?;
    if ticket.event != event || ticket.instance != id || ticket.expires_at <= Utc::now().timestamp()
    {
        return Err(DomainError::Forbidden.into());
    }
    let repository = RuntimeRepository::new(state.db.pool());
    let challenge = repository.relay_challenge(agent, id).await?;
    let player = PlayerRuntime {
        organization: agent.organization,
        event: agent.event,
        challenge: ChallengeId(challenge),
        user: UserId(ticket.user),
    };
    let target = match ticket.session {
        Some(session) => repository.browser_target(player, Some(id), session).await?,
        None => repository.relay_target_for(player, Some(id)).await?,
    };
    if target.instance != id || target.agent != agent.id {
        return Err(DomainError::NotFound.into());
    }
    Ok(Json(RelayAuthorizeResponse {
        provider: target.provider,
        service: target.service,
        port: u16::try_from(target.port)
            .map_err(|_| DomainError::Unavailable("Invalid relay port.".into()))?,
    }))
}

struct Ticket {
    event: Uuid,
    instance: Uuid,
    user: Uuid,
    expires_at: i64,
    session: Option<Uuid>,
}

impl Ticket {
    fn mac(state: &AppState, browser: bool) -> Hmac<Sha256> {
        let mut mac = Hmac::<Sha256>::new_from_slice(state.cookie_key.signing())
            .expect("HMAC accepts the installation key");
        mac.update(if browser {
            b"kitsune-runtime-browser-v1\0"
        } else {
            b"kitsune-runtime-relay-v1\0"
        });
        mac
    }

    fn encode(self, state: &AppState) -> String {
        let mut message = Vec::with_capacity(104);
        message.extend_from_slice(self.event.as_bytes());
        message.extend_from_slice(self.instance.as_bytes());
        message.extend_from_slice(self.user.as_bytes());
        message.extend_from_slice(&self.expires_at.to_be_bytes());
        if let Some(session) = self.session {
            message.extend_from_slice(session.as_bytes());
        }
        let mut mac = Self::mac(state, self.session.is_some());
        mac.update(&message);
        message.extend_from_slice(&mac.finalize().into_bytes());
        URL_SAFE_NO_PAD.encode(message)
    }

    fn decode(state: &AppState, encoded: &str, browser: bool) -> Option<Self> {
        if encoded.len() > 140 {
            return None;
        }
        let bytes = URL_SAFE_NO_PAD.decode(encoded).ok()?;
        let payload = if browser { 72 } else { 56 };
        if bytes.len() != payload + 32 {
            return None;
        }
        let (message, signature) = bytes.split_at(payload);
        let mut mac = Self::mac(state, browser);
        mac.update(message);
        mac.verify_slice(signature).ok()?;
        Some(Self {
            event: Uuid::from_slice(&message[..16]).ok()?,
            instance: Uuid::from_slice(&message[16..32]).ok()?,
            user: Uuid::from_slice(&message[32..48]).ok()?,
            expires_at: i64::from_be_bytes(message[48..56].try_into().ok()?),
            session: if browser {
                Some(Uuid::from_slice(&message[56..72]).ok()?)
            } else {
                None
            },
        })
    }
}

fn relay_origin(value: &str) -> Result<String, DomainError> {
    let invalid = || {
        DomainError::Validation(
            "Provide an HTTPS relay origin without credentials or a path.".into(),
        )
    };
    let url = url::Url::parse(value).map_err(|_| invalid())?;
    let loopback = url.host_str().is_some_and(|host| {
        host == "localhost"
            || host
                .trim_matches(['[', ']'])
                .parse::<std::net::IpAddr>()
                .is_ok_and(|ip| ip.is_loopback())
    });
    if url.host().is_none()
        || !(url.scheme() == "https" || url.scheme() == "http" && loopback)
        || !url.username().is_empty()
        || url.password().is_some()
        || url.path() != "/"
        || url.query().is_some()
        || url.fragment().is_some()
        || value.len() > 255
    {
        return Err(invalid());
    }
    Ok(url.origin().ascii_serialization())
}

fn player(actor: &Actor, event: Uuid, challenge: Uuid) -> ApiResult<PlayerRuntime> {
    actor.require("challenge_read")?;
    Ok(PlayerRuntime {
        organization: actor.session.account.organization_id,
        event: EventId(event),
        challenge: ChallengeId(challenge),
        user: actor.session.account.user_id,
    })
}

fn agent(actor: &Actor, event: Uuid, id: Uuid) -> ApiResult<RuntimeAgent> {
    actor.require("instance_manage")?;
    actor.require_programmatic_session()?;
    Ok(RuntimeAgent {
        organization: actor.session.account.organization_id,
        event: EventId(event),
        user: actor.session.account.user_id,
        id,
    })
}

fn runtime_flag(state: &AppState, event: Uuid, instance: Uuid) -> SecretString {
    let mut mac = Hmac::<Sha256>::new_from_slice(state.cookie_key.signing())
        .expect("HMAC accepts the installation key");
    mac.update(b"kitsune-instance-initial-flag-v1\0");
    mac.update(event.as_bytes());
    mac.update(instance.as_bytes());
    format!("kit{{{}}}", hex::encode(mac.finalize().into_bytes())).into()
}

async fn deliver(state: &AppState, mutation: RuntimeMutation) -> ManagedInstanceResponse {
    publish_change(state, mutation.event).await;
    mutation.instance.into()
}

async fn publish_change(state: &AppState, change: Option<EventEnvelope>) {
    if let Some(event) = change
        && let Err(error) = state.event_bus.publish(event).await
    {
        tracing::warn!(%error, "Runtime state committed before realtime delivery failed");
    }
}
