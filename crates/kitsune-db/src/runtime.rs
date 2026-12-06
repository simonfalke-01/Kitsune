//! Durable admission and provider work for managed challenge instances.

mod agents;
mod health;
mod logs;
mod pools;
mod scaling;
mod shared;
mod warm;
pub use agents::{RuntimeAgentPage, RuntimeAgentStatus};
pub use health::RuntimeHealthProbe;
pub use logs::{RuntimeLogClaim, RuntimeLogResult};
pub use scaling::{PoolScalingSnapshot, PoolScalingState};

use chrono::{DateTime, Duration, Utc};
use kitsune_core::{
    DomainError, DomainResult, EventEnvelope,
    events::DomainEvent,
    identity::{ChallengeId, EventId, InstanceId, OrganizationId, UserId},
    instances::{Provider, RUNTIME_AGENT_OFFLINE_AFTER, RuntimePool, RuntimePoolLimits},
};
use secrecy::SecretString;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{PgConnection, PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::{
    instances::{competitor_columns, dynamic_flag_digest, validate_connection},
    releases::{current_release, require_event},
    resources::persist_audit_event,
    submissions::{GameplayScope, instance_competitor, read_instance_competitor},
    unavailable,
};

#[derive(Clone, Copy)]
pub struct PlayerRuntime {
    pub organization: OrganizationId,
    pub event: EventId,
    pub challenge: ChallengeId,
    pub user: UserId,
}

#[derive(Clone, Copy)]
pub struct RuntimeAgent {
    pub organization: OrganizationId,
    pub event: EventId,
    pub user: UserId,
    pub id: Uuid,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct RuntimeInstance {
    pub id: Uuid,
    pub challenge_id: Uuid,
    pub release_id: Uuid,
    pub pool_id: String,
    pub state: String,
    pub failure: Option<String>,
    pub connection: Option<Value>,
    pub expires_at: DateTime<Utc>,
    pub shared: bool,
}

pub struct RuntimeMutation {
    pub instance: RuntimeInstance,
    pub event: Option<EventEnvelope>,
}

#[derive(sqlx::FromRow)]
pub struct RuntimeInventoryEntry {
    pub id: Uuid,
    pub release_id: Uuid,
    pub pool_id: String,
    pub provider: String,
    pub user_id: Option<Uuid>,
    pub team_id: Option<Uuid>,
    pub owner_name: Option<String>,
    pub shared: bool,
    pub shared_replica: Option<i16>,
    pub shared_serving: bool,
    pub state: String,
    pub failure: Option<String>,
    pub expires_at: DateTime<Utc>,
    pub agent_id: Option<Uuid>,
    pub agent_name: Option<String>,
    pub agent_last_seen_at: Option<DateTime<Utc>>,
    pub agent_provider_reachable: Option<bool>,
}

pub struct RuntimeInventory {
    pub instances: Vec<RuntimeInventoryEntry>,
    pub next_before: Option<Uuid>,
    pub observed_at: DateTime<Utc>,
}

#[derive(Debug, Default, PartialEq, Eq, sqlx::FromRow)]
pub struct RuntimeCounts {
    pub queued: i64,
    pub starting: i64,
    pub ready: i64,
    pub unhealthy: i64,
    pub stopping: i64,
    pub expired: i64,
}

pub struct RuntimePoolStatistics {
    pub pool: RuntimePool,
    pub operator_limits: Option<RuntimePoolLimits>,
    pub reserved: i64,
    pub queued: i64,
    pub warm_ready: i64,
    pub warm_starting: i64,
    pub accepts_requests: bool,
}

pub struct RuntimeStatistics {
    pub observed_at: DateTime<Utc>,
    pub release_id: Option<Uuid>,
    pub delivery: Option<String>,
    pub shared_state: Option<String>,
    pub shared_paused: bool,
    pub shared_release_failed: bool,
    pub shared_replicas: Option<SharedReplicas>,
    pub instances: RuntimeCounts,
    pub pools: Vec<RuntimePoolStatistics>,
}

#[derive(Debug, sqlx::FromRow)]
pub struct SharedReplicas {
    pub desired: i16,
    pub maximum: i16,
    pub ready: i64,
    pub serving: i64,
    pub serving_release_id: Option<Uuid>,
}

/// Managed workload counts across the installation. Provider names are bounded
/// by the runtime provider catalogue before they reach telemetry.
#[derive(sqlx::FromRow)]
pub struct RuntimePressure {
    pub provider: String,
    pub queued: i64,
    pub reserved: i64,
    pub stopping: i64,
    pub warm_ready: i64,
    pub warm_starting: i64,
}

#[derive(sqlx::FromRow)]
pub struct RuntimeWork {
    pub id: Uuid,
    pub pool_id: String,
    pub state: String,
    pub artifact: Value,
    pub expires_at: DateTime<Utc>,
    pub shared: bool,
}

#[derive(sqlx::FromRow)]
pub struct RelayTarget {
    pub instance: Uuid,
    pub agent: Uuid,
    pub provider: String,
    pub service: String,
    pub port: i32,
    pub expires_at: DateTime<Utc>,
    pub origin: String,
    pub browser_base: Option<String>,
}

pub enum RuntimeOutcome<'a> {
    Ready {
        connection: Option<&'a Value>,
        flag: &'a SecretString,
    },
    Cleaned,
    CleanupFailed,
    Failed,
    Interrupted,
}

#[derive(Deserialize)]
struct ReleasePolicy {
    provider: Provider,
    delivery: String,
    opens_at: Option<DateTime<Utc>>,
    retires_at: Option<DateTime<Utc>>,
    pools: Vec<RuntimePool>,
}

pub struct RuntimeRepository<'a>(&'a PgPool);

impl<'a> RuntimeRepository<'a> {
    pub const fn new(pool: &'a PgPool) -> Self {
        Self(pool)
    }

    /// Report persisted demand and capacity still occupied, including cleanup.
    pub async fn pressure(&self) -> DomainResult<Vec<RuntimePressure>> {
        sqlx::query_as(
            "SELECT i.orchestrator AS provider,
                    count(*) FILTER (WHERE i.state = 'requested'
                      AND i.expires_at > statement_timestamp()
                      AND e.state NOT IN ('ended','archived')
                      AND (e.ends_at IS NULL OR e.ends_at > statement_timestamp())) AS queued,
                    count(*) FILTER (WHERE i.state <> 'requested') AS reserved,
                    count(*) FILTER (WHERE i.state = 'stopping') AS stopping,
                    count(*) FILTER (WHERE i.runtime_warm AND i.state = 'ready' AND i.expires_at > statement_timestamp()) AS warm_ready,
                    count(*) FILTER (WHERE i.runtime_warm AND i.state = 'provisioning' AND i.expires_at > statement_timestamp()) AS warm_starting
             FROM instances i JOIN events e ON e.id = i.event_id
             WHERE i.release_id IS NOT NULL AND i.orchestrator IN ('docker','podman','kubernetes','nomad')
               AND i.state IN ('requested','provisioning','ready','unhealthy','stopping')
             GROUP BY i.orchestrator",
        )
        .fetch_all(self.0)
        .await
        .map_err(unavailable)
    }

    /// Resolve the declared service for the current scoring identity. Clients never choose an upstream.
    pub async fn relay_target(&self, player: PlayerRuntime) -> DomainResult<RelayTarget> {
        self.relay_target_for(player, None).await
    }

    /// Revalidate the exact instance named by an existing ticket.
    pub async fn relay_target_for(
        &self,
        player: PlayerRuntime,
        instance: Option<Uuid>,
    ) -> DomainResult<RelayTarget> {
        self.connection_target(player, instance, None).await
    }

    /// Browser requests must still have an active interactive platform session.
    pub async fn browser_target(
        &self,
        player: PlayerRuntime,
        instance: Option<Uuid>,
        session: Uuid,
    ) -> DomainResult<RelayTarget> {
        self.connection_target(player, instance, Some(session))
            .await
    }

    async fn connection_target(
        &self,
        player: PlayerRuntime,
        instance: Option<Uuid>,
        browser_session: Option<Uuid>,
    ) -> DomainResult<RelayTarget> {
        let mut tx = self.0.begin().await.map_err(unavailable)?;
        let now = Utc::now();
        let (user, team) =
            competitor_columns(read_instance_competitor(&mut tx, player.scope(now)).await?);
        let target = sqlx::query_as::<_, RelayTarget>(
            "SELECT i.id AS instance,i.runtime_agent_id AS agent,i.orchestrator AS provider,
                r.artifact->>'service' AS service,(r.artifact->>'port')::integer AS port,i.expires_at,
                i.connection->>'relay_origin' AS origin,i.connection->>'browser_base' AS browser_base
             FROM instances i JOIN managed_challenge_releases r ON r.id = i.release_id
             JOIN users actor ON actor.id = $5 AND actor.organization_id = $6 AND NOT actor.disabled
             LEFT JOIN runtime_agents agent
               ON agent.event_id = i.event_id AND agent.id = i.runtime_agent_id AND agent.provider = i.orchestrator
             WHERE i.event_id = $1 AND i.challenge_id = $2
                AND ((NOT i.shared AND NOT i.runtime_warm AND i.user_id IS NOT DISTINCT FROM $3 AND i.team_id IS NOT DISTINCT FROM $4)
                    OR (i.shared AND EXISTS (SELECT 1 FROM shared_runtime_routes route
                            WHERE route.challenge_id = i.challenge_id AND route.release_id = i.release_id)
                        AND (r.artifact->>'opens_at' IS NULL OR (r.artifact->>'opens_at')::timestamptz <= $7)
                        AND EXISTS (SELECT 1 FROM event_participants ep WHERE ep.event_id = i.event_id
                            AND ep.user_id IS NOT DISTINCT FROM $3 AND ep.team_id IS NOT DISTINCT FROM $4)))
                AND i.state = 'ready' AND i.runtime_agent_id IS NOT NULL
                AND i.expires_at > $7 AND i.connection->>'relay_origin' IS NOT NULL
                AND ($8::uuid IS NULL OR i.id = $8)
                AND ($9::uuid IS NULL OR (
                    i.connection->>'browser_base' IS NOT NULL AND r.artifact->'browser' = 'true'::jsonb
                    AND EXISTS (SELECT 1 FROM sessions session WHERE session.id = $9
                        AND session.user_id = actor.id AND session.revoked_at IS NULL AND session.expires_at > $7)))
             ORDER BY i.shared,
               COALESCE(agent.provider_reachable AND agent.last_seen_at > $10, false) DESC,
               CASE WHEN i.shared AND $8::uuid IS NULL THEN random() END, i.id DESC LIMIT 1",
        ).bind(player.event.0).bind(player.challenge.0).bind(user).bind(team).bind(player.user.0).bind(player.organization.0)
            .bind(now).bind(instance).bind(browser_session)
            .bind(now - Duration::seconds(RUNTIME_AGENT_OFFLINE_AFTER))
            .fetch_optional(&mut *tx).await.map_err(unavailable)?.ok_or(DomainError::NotFound)?;
        tx.commit().await.map_err(unavailable)?;
        Ok(target)
    }

    /// Return the challenge only while the instance still belongs to the calling agent.
    pub async fn relay_challenge(&self, agent: RuntimeAgent, instance: Uuid) -> DomainResult<Uuid> {
        sqlx::query_scalar::<_, Uuid>(
            "SELECT i.challenge_id FROM instances i JOIN events e ON e.id = i.event_id
             WHERE i.id = $1 AND i.event_id = $2 AND e.organization_id = $3 AND i.runtime_agent_id = $4
               AND i.release_id IS NOT NULL AND i.state = 'ready' AND i.expires_at > clock_timestamp()",
        ).bind(instance).bind(agent.event.0).bind(agent.organization.0).bind(agent.id)
            .fetch_optional(self.0).await.map_err(unavailable)?.ok_or(DomainError::NotFound)
    }

    pub async fn request(&self, player: PlayerRuntime) -> DomainResult<RuntimeMutation> {
        let mut tx = self.0.begin().await.map_err(unavailable)?;
        require_event(&mut tx, player.organization, player.event).await?;
        let now = Utc::now();
        let (user, team) =
            competitor_columns(instance_competitor(&mut tx, player.scope(now)).await?);
        if let Some(instance) = player_instance(&mut tx, player, user, team, false).await? {
            tx.commit().await.map_err(unavailable)?;
            return Ok(RuntimeMutation {
                instance,
                event: None,
            });
        }
        let source = sqlx::query_scalar::<_, String>(
            "SELECT git.source_id FROM challenge_git_imports git JOIN challenges c ON c.id = git.challenge_id
             WHERE git.event_id = $1 AND git.challenge_id = $2
               AND (c.kind->>'type' <> 'dynamic_instance' OR c.kind->>'template' = git.source_id)",
        ).bind(player.event.0).bind(player.challenge.0).fetch_optional(&mut *tx).await.map_err(unavailable)?
            .ok_or(DomainError::NotFound)?;
        let release = current_release(&mut tx, player.event, &source)
            .await?
            .ok_or_else(|| DomainError::Conflict("This challenge has no ready release.".into()))?;
        let policy: ReleasePolicy =
            serde_json::from_value(release.artifact.0).map_err(unavailable)?;
        if policy.delivery != "on_demand"
            || policy.opens_at.is_some_and(|opens| now < opens)
            || policy.retires_at.is_some_and(|retires| now >= retires)
        {
            return Err(DomainError::Conflict(
                "This workload is outside its on-demand release window.".into(),
            ));
        }
        let expires = policy.retires_at.map_or(now + Duration::hours(1), |end| {
            end.min(now + Duration::hours(1))
        });
        if let Some(instance) =
            warm::assign(&mut tx, player, (user, team), release.id, now, expires).await?
        {
            let event = record_change(
                &mut tx,
                player.organization,
                player.event,
                player.user,
                &instance,
                now,
            )
            .await?;
            tx.commit().await.map_err(unavailable)?;
            return Ok(RuntimeMutation {
                instance,
                event: Some(event),
            });
        }
        let pool = pools::choose_pool(&mut tx, player.event, release.id, policy.provider).await?;
        let instance = sqlx::query_as::<_, RuntimeInstance>(
            "INSERT INTO instances (id,event_id,challenge_id,user_id,team_id,orchestrator,template,state,
                 idempotency_key,expires_at,created_at,updated_at,release_id,pool_id)
             VALUES ($1,$2,$3,$4,$5,$6,$7,'requested',$1,LEAST($8, (SELECT ends_at FROM events WHERE id = $2)),$9,$9,$10,$11)
             RETURNING id,challenge_id,release_id,pool_id,state,runtime_failure AS failure,connection,expires_at,shared",
        ).bind(Uuid::now_v7()).bind(player.event.0).bind(player.challenge.0).bind(user).bind(team)
            .bind(policy.provider.as_str()).bind(source).bind(expires).bind(now).bind(release.id).bind(pool)
            .fetch_one(&mut *tx).await.map_err(unavailable)?;
        let event = record_change(
            &mut tx,
            player.organization,
            player.event,
            player.user,
            &instance,
            now,
        )
        .await?;
        tx.commit().await.map_err(unavailable)?;
        Ok(RuntimeMutation {
            instance,
            event: Some(event),
        })
    }

    pub async fn current(&self, player: PlayerRuntime) -> DomainResult<Option<RuntimeInstance>> {
        let mut tx = self.0.begin().await.map_err(unavailable)?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
            .execute(&mut *tx)
            .await
            .map_err(unavailable)?;
        let now = Utc::now();
        let (user, team) =
            competitor_columns(read_instance_competitor(&mut tx, player.scope(now)).await?);
        let private = player_instance(&mut tx, player, user, team, true).await?;
        let result = match private {
            Some(instance) if !matches!(instance.state.as_str(), "deleted" | "failed") => {
                Some(instance)
            }
            private => {
                shared::visible_shared(&mut tx, player.event, player.challenge, now, user, team)
                    .await?
                    .or(private.filter(|instance| instance.state != "deleted"))
            }
        };
        tx.commit().await.map_err(unavailable)?;
        Ok(result)
    }

    pub async fn stop(
        &self,
        player: PlayerRuntime,
        expected: Option<Uuid>,
    ) -> DomainResult<Option<RuntimeMutation>> {
        let mut tx = self.0.begin().await.map_err(unavailable)?;
        require_event(&mut tx, player.organization, player.event).await?;
        let now = Utc::now();
        let (user, team) =
            competitor_columns(instance_competitor(&mut tx, player.scope(now)).await?);
        let Some(current) = player_instance(&mut tx, player, user, team, false).await? else {
            return Ok(None);
        };
        if expected.is_some_and(|instance| instance != current.id) {
            return Err(DomainError::Conflict(
                "Your active instance changed. Refresh before trying again.".into(),
            ));
        }
        if current.state == "stopping" {
            tx.commit().await.map_err(unavailable)?;
            return Ok(Some(RuntimeMutation {
                instance: current,
                event: None,
            }));
        }
        let instance = stop_instances(&mut tx, player.event, Some(&[current.id]), now)
            .await?
            .pop()
            .ok_or(DomainError::NotFound)?;
        let event = record_change(
            &mut tx,
            player.organization,
            player.event,
            player.user,
            &instance,
            now,
        )
        .await?;
        tx.commit().await.map_err(unavailable)?;
        Ok(Some(RuntimeMutation {
            instance,
            event: Some(event),
        }))
    }

    /// List one page of managed instances without exposing connection data or flags.
    pub async fn inventory(
        &self,
        organization: OrganizationId,
        event: EventId,
        challenge: ChallengeId,
        before: Option<Uuid>,
    ) -> DomainResult<RuntimeInventory> {
        const PAGE_SIZE: u16 = 25;
        let mut tx = self.0.begin().await.map_err(unavailable)?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
            .execute(&mut *tx)
            .await
            .map_err(unavailable)?;
        catalogue_source(&mut tx, organization, event, challenge).await?;
        let observed_at = sqlx::query_scalar("SELECT transaction_timestamp()")
            .fetch_one(&mut *tx)
            .await
            .map_err(unavailable)?;
        let mut instances = sqlx::query_as::<_, RuntimeInventoryEntry>(
            "SELECT i.id,i.release_id,i.pool_id,i.orchestrator AS provider,i.user_id,i.team_id,
                    COALESCE(t.name,u.display_name) AS owner_name,i.shared,i.shared_replica,
                    COALESCE(route.release_id = i.release_id AND i.state = 'ready'
                        AND i.connection->>'relay_origin' IS NOT NULL AND i.expires_at > statement_timestamp(), false) AS shared_serving,
                    i.state,CASE WHEN i.runtime_cleanup_retry_at IS NOT NULL THEN 'cleanup_failed'
                        ELSE i.runtime_failure END AS failure,i.expires_at,i.runtime_agent_id AS agent_id,
                    a.name AS agent_name,a.last_seen_at AS agent_last_seen_at,
                    a.provider_reachable AS agent_provider_reachable
             FROM instances i
             LEFT JOIN shared_runtime_routes route ON route.challenge_id = i.challenge_id AND i.shared
             LEFT JOIN runtime_agents a ON a.event_id = i.event_id AND a.id = i.runtime_agent_id AND a.provider = i.orchestrator
             LEFT JOIN teams t ON t.id = i.team_id AND t.organization_id = $5
             LEFT JOIN users u ON u.id = i.user_id AND u.organization_id = $5
             WHERE i.event_id = $1 AND i.challenge_id = $2 AND i.release_id IS NOT NULL AND NOT i.runtime_warm
               AND ($3::uuid IS NULL OR i.id < $3)
             ORDER BY i.id DESC LIMIT $4",
        ).bind(event.0).bind(challenge.0).bind(before).bind(i64::from(PAGE_SIZE) + 1)
            .bind(organization.0).fetch_all(&mut *tx).await.map_err(unavailable)?;
        tx.commit().await.map_err(unavailable)?;
        let next_before = if instances.len() > usize::from(PAGE_SIZE) {
            instances.pop();
            instances.last().map(|instance| instance.id)
        } else {
            None
        };
        Ok(RuntimeInventory {
            instances,
            next_before,
            observed_at,
        })
    }

    /// Observe a challenge and the event-wide pools of its latest release in one snapshot.
    pub async fn statistics(
        &self,
        organization: OrganizationId,
        event: EventId,
        challenge: ChallengeId,
    ) -> DomainResult<RuntimeStatistics> {
        let mut tx = self.0.begin().await.map_err(unavailable)?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
            .execute(&mut *tx)
            .await
            .map_err(unavailable)?;
        let source = catalogue_source(&mut tx, organization, event, challenge).await?;
        let release = match source {
            Some(source) => current_release(&mut tx, event, &source).await?,
            None => None,
        };
        let observed_at: DateTime<Utc> = sqlx::query_scalar("SELECT transaction_timestamp()")
            .fetch_one(&mut *tx)
            .await
            .map_err(unavailable)?;
        let instances = sqlx::query_as(
                "SELECT count(*) FILTER (WHERE state = 'requested' AND expires_at > $3) AS queued,
                        count(*) FILTER (WHERE state = 'provisioning' AND expires_at > $3) AS starting,
                        count(*) FILTER (WHERE state = 'ready' AND expires_at > $3) AS ready,
                        count(*) FILTER (WHERE state = 'unhealthy' AND expires_at > $3) AS unhealthy,
                        count(*) FILTER (WHERE state = 'stopping') AS stopping,
                        count(*) FILTER (WHERE state <> 'stopping' AND expires_at <= $3) AS expired
                 FROM instances WHERE event_id = $1 AND challenge_id = $2 AND release_id IS NOT NULL AND NOT runtime_warm
                   AND state IN ('requested','provisioning','ready','unhealthy','stopping')",
            ).bind(event.0).bind(challenge.0).bind(observed_at)
                .fetch_one(&mut *tx).await.map_err(unavailable)?;
        let (release_id, delivery, pools, shared_replicas) = if let Some(release) = release {
            let policy: ReleasePolicy =
                serde_json::from_value(release.artifact.0).map_err(unavailable)?;
            let pools = pools::statistics(&mut tx, event, release.id, policy.provider).await?;
            let shared_replicas = if policy.delivery == "shared" {
                Some(
                    shared::replica_status(
                        &mut tx,
                        event,
                        challenge,
                        release.id,
                        observed_at,
                        &policy,
                    )
                    .await?,
                )
            } else {
                None
            };
            (
                Some(release.id),
                Some(policy.delivery),
                pools,
                shared_replicas,
            )
        } else {
            (None, None, Vec::new(), None)
        };
        let shared_state = sqlx::query_scalar(
            "SELECT i.state FROM instances i LEFT JOIN shared_runtime_routes route ON route.challenge_id = i.challenge_id
             WHERE i.event_id = $1 AND i.challenge_id = $2 AND i.shared
               AND i.state IN ('requested','provisioning','ready','unhealthy','stopping')
             ORDER BY (route.release_id = i.release_id AND i.state = 'ready') DESC NULLS LAST,
                      (i.state = 'stopping'), i.created_at DESC, i.id DESC LIMIT 1",
        )
        .bind(event.0)
        .bind(challenge.0)
        .fetch_optional(&mut *tx)
        .await
        .map_err(unavailable)?;
        let (shared_paused, shared_release_failed) = sqlx::query_as(
            "SELECT EXISTS (SELECT 1 FROM shared_runtime_pauses WHERE challenge_id = $2),
                    EXISTS (SELECT 1 FROM (
                        SELECT DISTINCT ON (shared_replica) state FROM instances WHERE event_id = $1
                          AND challenge_id = $2 AND release_id = $3 AND shared
                          AND shared_replica <= COALESCE((SELECT replicas FROM shared_runtime_targets WHERE challenge_id = $2), 1)
                        ORDER BY shared_replica, id DESC
                    ) latest WHERE state = 'failed')
                    AND (SELECT count(*) FROM instances WHERE event_id = $1
                        AND challenge_id = $2 AND release_id = $3 AND shared
                        AND state IN ('requested','provisioning','ready','unhealthy'))
                        < COALESCE((SELECT replicas FROM shared_runtime_targets WHERE challenge_id = $2), 1)",
        )
        .bind(event.0)
        .bind(challenge.0)
        .bind(release_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(unavailable)?;
        tx.commit().await.map_err(unavailable)?;
        Ok(RuntimeStatistics {
            observed_at,
            release_id,
            delivery,
            shared_state,
            shared_paused,
            shared_release_failed,
            shared_replicas,
            instances,
            pools,
        })
    }

    /// Revoke access immediately and let the assigned agent confirm resource cleanup.
    pub async fn stop_managed(
        &self,
        organization: OrganizationId,
        event: EventId,
        challenge: ChallengeId,
        operator: UserId,
        id: Uuid,
    ) -> DomainResult<Option<EventEnvelope>> {
        let mut tx = self.0.begin().await.map_err(unavailable)?;
        require_event(&mut tx, organization, event).await?;
        sqlx::query_scalar::<_, Uuid>(
            "SELECT id FROM instances WHERE id = $1 AND event_id = $2 AND challenge_id = $3
             AND release_id IS NOT NULL AND NOT runtime_warm",
        )
        .bind(id)
        .bind(event.0)
        .bind(challenge.0)
        .fetch_optional(&mut *tx)
        .await
        .map_err(unavailable)?
        .ok_or(DomainError::NotFound)?;
        let now = Utc::now();
        let audit = match stop_instances(&mut tx, event, Some(&[id]), now)
            .await?
            .pop()
        {
            Some(instance) => {
                Some(record_change(&mut tx, organization, event, operator, &instance, now).await?)
            }
            None => None,
        };
        tx.commit().await.map_err(unavailable)?;
        Ok(audit)
    }

    /// Allocate the next available reservation or resume this agent's interrupted work.
    pub async fn claim(
        &self,
        agent: RuntimeAgent,
        providers: &[&str],
        token: Uuid,
        relay_available: bool,
    ) -> DomainResult<Option<RuntimeWork>> {
        let mut tx = self.0.begin().await.map_err(unavailable)?;
        require_event(&mut tx, agent.organization, agent.event).await?;
        let now = Utc::now();
        for expired in stop_instances(&mut tx, agent.event, None, now).await? {
            record_change(
                &mut tx,
                agent.organization,
                agent.event,
                agent.user,
                &expired,
                now,
            )
            .await?;
        }
        shared::reconcile(&mut tx, agent, providers, now).await?;
        warm::reconcile(&mut tx, agent, now).await?;
        let placements_paused = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS (SELECT 1 FROM runtime_agents WHERE event_id = $1 AND id = $2 AND NOT accepts_placements)",
        )
        .bind(agent.event.0)
        .bind(agent.id)
        .fetch_one(&mut *tx)
        .await
        .map_err(unavailable)?;
        let work = sqlx::query_as::<_, RuntimeWork>(
            "WITH candidate AS (
                SELECT i.id, r.artifact FROM instances i JOIN managed_challenge_releases r ON r.id = i.release_id
                WHERE i.event_id = $1 AND i.orchestrator = ANY($2)
                  AND (i.runtime_claim_until IS NULL OR i.runtime_claim_until <= $4)
                  AND ((i.state IN ('stopping','provisioning') AND i.runtime_agent_id = $3
                        AND (i.runtime_cleanup_retry_at IS NULL OR i.runtime_cleanup_retry_at <= $4))
                    OR (NOT $6 AND i.state = 'requested' AND i.runtime_agent_id IS NULL AND (
                        SELECT COALESCE((SELECT reserved FROM runtime_pool_occupancy usage
                          WHERE usage.event_id = i.event_id AND usage.pool_id = i.pool_id), 0)) < (
                        SELECT pool.max_active FROM runtime_release_pools pool
                          WHERE pool.release_id = i.release_id AND pool.id = i.pool_id
                            AND pool.provider = i.orchestrator AND pool.enabled)))
                ORDER BY CASE WHEN i.state = 'stopping' THEN 0 WHEN i.runtime_warm THEN 3
                              WHEN i.state = 'provisioning' THEN 1 ELSE 2 END, i.created_at, i.id
                LIMIT 1 FOR UPDATE OF i SKIP LOCKED
             ) UPDATE instances i SET runtime_agent_id = $3, runtime_claim_token = $5,
                 runtime_claim_until = $4 + interval '10 minutes', updated_at = $4,
                 state = CASE WHEN i.state = 'requested' THEN 'provisioning' ELSE i.state END
               FROM candidate WHERE i.id = candidate.id
               RETURNING i.id,i.pool_id,i.state,candidate.artifact,i.expires_at,i.shared",
        ).bind(agent.event.0).bind(providers).bind(agent.id).bind(now).bind(token)
            .bind(placements_paused)
            .fetch_optional(&mut *tx).await.map_err(unavailable)?;
        let work = match work {
            None if relay_available && !placements_paused => {
                warm::claim_idle(&mut tx, agent, providers, token, now).await?
            }
            work => work,
        };
        tx.commit().await.map_err(unavailable)?;
        Ok(work)
    }

    pub async fn complete(
        &self,
        agent: RuntimeAgent,
        id: Uuid,
        token: Uuid,
        outcome: RuntimeOutcome<'_>,
    ) -> DomainResult<RuntimeMutation> {
        let mut tx = self.0.begin().await.map_err(unavailable)?;
        require_event(&mut tx, agent.organization, agent.event).await?;
        let now = Utc::now();
        if matches!(
            outcome,
            RuntimeOutcome::Interrupted | RuntimeOutcome::CleanupFailed
        ) {
            let cleanup_failed = matches!(outcome, RuntimeOutcome::CleanupFailed);
            let instance = sqlx::query_as::<_, RuntimeInstance>(
                "UPDATE instances SET runtime_claim_token = NULL, runtime_claim_until = NULL, updated_at = $5,
                        runtime_cleanup_retry_at = CASE WHEN $6 THEN $5 + interval '15 seconds'
                            ELSE runtime_cleanup_retry_at END
                    WHERE id = $1 AND event_id = $2 AND runtime_agent_id = $3 AND runtime_claim_token = $4
                      AND runtime_claim_until > $5 AND state IN ('provisioning','stopping')
                      AND (NOT $6 OR state = 'stopping')
                    RETURNING id,challenge_id,release_id,pool_id,state,
                        CASE WHEN runtime_cleanup_retry_at IS NOT NULL THEN 'cleanup_failed' ELSE runtime_failure END AS failure,
                        connection,expires_at,shared",
            ).bind(id).bind(agent.event.0).bind(agent.id).bind(token).bind(now).bind(cleanup_failed)
                .fetch_optional(&mut *tx).await.map_err(unavailable)?
                .ok_or_else(|| DomainError::Conflict("The agent no longer owns this runtime operation.".into()))?;
            tx.commit().await.map_err(unavailable)?;
            return Ok(RuntimeMutation {
                instance,
                event: None,
            });
        }
        let (required_state, state, connection, digest, failure) = match outcome {
            RuntimeOutcome::Ready { connection, flag } => {
                if let Some(connection) = connection {
                    validate_connection(connection)?;
                }
                (
                    "provisioning",
                    "ready",
                    connection,
                    Some(dynamic_flag_digest(flag)?),
                    None,
                )
            }
            RuntimeOutcome::Cleaned => ("stopping", "deleted", None, None, None),
            // Keep capacity occupied until the stop operation confirms cleanup.
            RuntimeOutcome::Failed => (
                "provisioning",
                "stopping",
                None,
                None,
                Some("startup_failed"),
            ),
            RuntimeOutcome::Interrupted | RuntimeOutcome::CleanupFailed => {
                unreachable!("handled above")
            }
        };
        let instance = sqlx::query_as::<_, RuntimeInstance>(
            "UPDATE instances SET state = CASE WHEN $7 = 'deleted' AND runtime_failure IS NOT NULL THEN 'failed' ELSE $7 END,
                 connection = CASE WHEN ($8::jsonb)->>'browser_base' IS NOT NULL AND NOT EXISTS (
                     SELECT 1 FROM managed_challenge_releases r WHERE r.id = instances.release_id AND r.artifact->'browser' = 'true'::jsonb
                 ) THEN $8 - 'browser_base' ELSE $8 END,
                 flag_digest = CASE WHEN shared THEN NULL ELSE $9 END,
                 flag_generation = CASE WHEN shared OR $9::bytea IS NULL THEN flag_generation ELSE 1 END,
                 flag_rotated_at = CASE WHEN shared OR $9::bytea IS NULL THEN flag_rotated_at ELSE $5 END,
                 provider_id = CASE WHEN $7 = 'ready' THEN 'kitsune-instance-' || replace(id::text, '-', '') ELSE provider_id END,
                 runtime_failure = COALESCE($10, runtime_failure),
                 runtime_cleanup_retry_at = NULL,
                 runtime_claim_token = NULL, runtime_claim_until = NULL, updated_at = $5
             WHERE id = $1 AND event_id = $2 AND runtime_agent_id = $3 AND runtime_claim_token = $4
               AND runtime_claim_until > $5 AND state = $6 AND ($7 <> 'ready' OR expires_at > $5)
             RETURNING id,challenge_id,release_id,pool_id,state,runtime_failure AS failure,connection,expires_at,shared",
        )
        .bind(id)
        .bind(agent.event.0)
        .bind(agent.id)
        .bind(token)
        .bind(now)
        .bind(required_state)
        .bind(state)
        .bind(connection)
        .bind(digest.as_ref().map(|digest| &digest[..]))
        .bind(failure)
        .fetch_optional(&mut *tx)
        .await
        .map_err(unavailable)?
        .ok_or_else(|| {
            DomainError::Conflict("The agent no longer owns this runtime operation.".into())
        })?;
        let event = record_change(
            &mut tx,
            agent.organization,
            agent.event,
            agent.user,
            &instance,
            now,
        )
        .await?;
        if instance.state == "ready" {
            shared::cutover(&mut tx, agent, now).await?;
        }
        tx.commit().await.map_err(unavailable)?;
        Ok(RuntimeMutation {
            instance,
            event: Some(event),
        })
    }
}

impl PlayerRuntime {
    const fn scope(self, now: DateTime<Utc>) -> GameplayScope {
        GameplayScope {
            organization_id: self.organization,
            event_id: self.event,
            challenge_id: self.challenge,
            actor: self.user,
            now,
        }
    }
}

async fn player_instance(
    tx: &mut Transaction<'_, Postgres>,
    player: PlayerRuntime,
    user: Option<Uuid>,
    team: Option<Uuid>,
    include_failure: bool,
) -> DomainResult<Option<RuntimeInstance>> {
    sqlx::query_as::<_, RuntimeInstance>(
        "SELECT id,challenge_id,release_id,pool_id,state,runtime_failure AS failure,
             CASE WHEN expires_at > clock_timestamp() AND state = 'ready' THEN connection END AS connection, expires_at,shared
         FROM instances WHERE event_id = $1 AND challenge_id = $2 AND release_id IS NOT NULL AND NOT runtime_warm
            AND user_id IS NOT DISTINCT FROM $3 AND team_id IS NOT DISTINCT FROM $4
            AND ($5 OR state IN ('requested','provisioning','ready','unhealthy','stopping'))
         ORDER BY created_at DESC, id DESC LIMIT 1",
    ).bind(player.event.0).bind(player.challenge.0).bind(user).bind(team).bind(include_failure)
        .fetch_optional(&mut **tx).await.map_err(unavailable)
}

async fn catalogue_source(
    connection: &mut PgConnection,
    organization: OrganizationId,
    event: EventId,
    challenge: ChallengeId,
) -> DomainResult<Option<String>> {
    sqlx::query_scalar(
        "SELECT git.source_id FROM challenges c JOIN events e ON e.id = c.event_id
         LEFT JOIN challenge_git_imports git ON git.event_id = c.event_id AND git.challenge_id = c.id
         WHERE c.id = $1 AND e.id = $2 AND e.organization_id = $3",
    )
    .bind(challenge.0)
    .bind(event.0)
    .bind(organization.0)
    .fetch_optional(connection)
    .await
    .map_err(unavailable)?
    .ok_or(DomainError::NotFound)
}

async fn stop_instances(
    tx: &mut Transaction<'_, Postgres>,
    event: EventId,
    instances: Option<&[Uuid]>,
    now: DateTime<Utc>,
) -> DomainResult<Vec<RuntimeInstance>> {
    sqlx::query_as::<_, RuntimeInstance>(
        "UPDATE instances SET state = CASE WHEN runtime_agent_id IS NULL THEN 'deleted' ELSE 'stopping' END,
            connection = NULL, flag_digest = NULL,
            runtime_claim_token = NULL, runtime_claim_until = NULL, updated_at = $3
         WHERE event_id = $1 AND release_id IS NOT NULL AND state IN ('requested','provisioning','ready','unhealthy')
           AND (($2::uuid[] IS NULL AND (expires_at <= $3 OR EXISTS (
                SELECT 1 FROM events e WHERE e.id = $1 AND (e.state IN ('ended','archived') OR e.ends_at <= $3)
           ))) OR id = ANY($2))
         RETURNING id,challenge_id,release_id,pool_id,state,runtime_failure AS failure,connection,expires_at,shared",
    ).bind(event.0).bind(instances).bind(now).fetch_all(&mut **tx).await.map_err(unavailable)
}

async fn record_change(
    tx: &mut Transaction<'_, Postgres>,
    organization: OrganizationId,
    event: EventId,
    actor: UserId,
    instance: &RuntimeInstance,
    now: DateTime<Utc>,
) -> DomainResult<EventEnvelope> {
    let envelope = EventEnvelope::new(
        organization,
        Some(event),
        Some(actor),
        instance.id,
        now,
        DomainEvent::InstanceChanged {
            instance_id: InstanceId(instance.id),
            state: instance.state.clone(),
        },
    );
    let action = match instance.state.as_str() {
        "requested" => "instance.requested",
        "provisioning" => "instance.provisioning",
        "ready" => "instance.ready",
        "unhealthy" => "instance.unhealthy",
        "deleted" => "instance.deleted",
        "failed" => "instance.failed",
        _ => "instance.stopping",
    };
    persist_audit_event(tx, &envelope, action, "instance", &instance.id.to_string()).await?;
    Ok(envelope)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        MIGRATOR,
        auth::AuthRepository,
        releases::{PublishRelease, ReleaseRepository},
    };
    use serde_json::json;

    #[sqlx::test(migrator = "MIGRATOR")]
    async fn teammates_share_a_reservation_and_cleanup_releases_capacity(pool: PgPool) {
        let organization = OrganizationId(Uuid::now_v7());
        let owner = UserId(Uuid::now_v7());
        AuthRepository::new(pool.clone())
            .create_first_admin(
                organization,
                "Runtime rehearsal",
                "runtime-rehearsal",
                owner,
                "owner@example.test",
                "Owner",
                "test",
                Utc::now(),
            )
            .await
            .unwrap();
        let event = EventId(Uuid::now_v7());
        let challenge = ChallengeId(Uuid::now_v7());
        sqlx::query("INSERT INTO events (id,organization_id,name,slug,state,participation,modes,created_at,updated_at)
             VALUES ($1,$2,'Rehearsal','rehearsal','live','team',ARRAY['jeopardy'],now(),now())")
            .bind(event.0).bind(organization.0).execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO challenges (id,event_id,name,category,description,kind,state,scoring,visibility,created_at,updated_at)
             VALUES ($1,$2,'Relay','Operations','Read the fixture',
                 '{\"type\":\"dynamic_instance\",\"template\":\"relay\"}','published',
                 '{\"kind\":\"static\",\"points\":100}','{\"division_ids\":[],\"prerequisites\":[]}',now(),now())")
            .bind(challenge.0).bind(event.0).execute(&pool).await.unwrap();
        let source_commit = "a".repeat(40);
        sqlx::query("INSERT INTO challenge_git_imports (event_id,source_id,challenge_id,source_commit,manifest_path)
             VALUES ($1,'relay',$2,$3,'challenge.yml')")
            .bind(event.0).bind(challenge.0).bind(&source_commit).execute(&pool).await.unwrap();
        let artifact = json!({"provider":"docker", "delivery":"on_demand", "service":"gateway", "port":8080, "pools":[
            {"id":"runner", "provider":"docker", "enabled":true, "max_active":1,"max_queued":1}
        ]});
        let releases = ReleaseRepository::new(&pool);
        let first_release = releases
            .publish(PublishRelease {
                organization,
                event,
                actor: owner,
                challenge: "relay",
                source_commit: &source_commit,
                artifact_sha256: &"a".repeat(64),
                artifact: &artifact,
                expected_previous: None,
            })
            .await
            .unwrap()
            .release;
        let first_team = team(&pool, organization, "First").await;
        let user = player(&pool, organization, first_team, "one@example.test").await;
        let teammate = player(&pool, organization, first_team, "two@example.test").await;
        let second_team = team(&pool, organization, "Second").await;
        let second = player(&pool, organization, second_team, "three@example.test").await;
        let third_team = team(&pool, organization, "Third").await;
        let third = player(&pool, organization, third_team, "four@example.test").await;
        let player = |user| PlayerRuntime {
            organization,
            event,
            challenge,
            user,
        };
        let repo = RuntimeRepository::new(&pool);
        let set_limits =
            |limits| repo.set_pool_limits(organization, event, owner, "runner", limits);
        let paused = RuntimePoolLimits {
            max_active: 0,
            max_queued: 0,
            warm_capacity: None,
        };
        assert!(set_limits(Some(paused)).await.unwrap().is_some());
        assert!(set_limits(Some(paused)).await.unwrap().is_none());
        assert!(matches!(
            repo.request(player(user)).await,
            Err(DomainError::LimitExceeded(_))
        ));
        assert!(set_limits(None).await.unwrap().is_some());
        let (one, two) = tokio::join!(repo.request(player(user)), repo.request(player(teammate)));
        let one = one.unwrap().instance;
        assert_eq!(one.id, two.unwrap().instance.id);
        assert_eq!(one.state, "requested");
        assert!(!one.shared);
        assert_eq!(one.release_id, first_release.id);
        assert!(repo.current(player(second)).await.unwrap().is_none());
        assert!(matches!(
            repo.stop(player(teammate), Some(Uuid::new_v4())).await,
            Err(DomainError::Conflict(_))
        ));
        assert_eq!(
            repo.current(player(user)).await.unwrap().unwrap().id,
            one.id
        );
        let new_release = releases
            .publish(PublishRelease {
                organization,
                event,
                actor: owner,
                challenge: "relay",
                source_commit: &"b".repeat(40),
                artifact_sha256: &"b".repeat(64),
                artifact: &artifact,
                expected_previous: Some(first_release.id),
            })
            .await
            .unwrap()
            .release;
        let second_instance = repo.request(player(second)).await.unwrap().instance;
        assert_eq!(second_instance.release_id, new_release.id);
        let stats = || repo.statistics(organization, event, challenge);
        assert!(matches!(
            repo.request(player(third)).await,
            Err(DomainError::LimitExceeded(_))
        ));

        let agent = RuntimeAgent {
            organization,
            event,
            user: owner,
            id: Uuid::new_v4(),
        };
        let other_agent = RuntimeAgent {
            id: Uuid::new_v4(),
            ..agent
        };
        repo.heartbeat(agent, "docker", None, true).await.unwrap();
        let token = Uuid::new_v4();
        assert!(
            repo.claim(agent, &["nomad"], token, false)
                .await
                .unwrap()
                .is_none()
        );
        let work = repo
            .claim(agent, &["docker"], token, false)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(work.id, one.id);
        repo.complete(agent, work.id, token, RuntimeOutcome::Interrupted)
            .await
            .unwrap();
        assert!(
            repo.set_agent_placement(organization, event, owner, agent.id, false)
                .await
                .unwrap()
                .is_some()
        );
        assert!(
            repo.claim(other_agent, &["docker"], Uuid::new_v4(), false)
                .await
                .unwrap()
                .is_none()
        );
        let token = Uuid::new_v4();
        assert_eq!(
            repo.claim(agent, &["docker"], token, false)
                .await
                .unwrap()
                .unwrap()
                .id,
            one.id
        );
        let connection = json!({"relay_origin":"https://relay.example.test"});
        let flag = SecretString::from("fixture-flag-for-runtime-rehearsal");
        assert!(matches!(
            repo.complete(
                other_agent,
                work.id,
                token,
                RuntimeOutcome::Ready {
                    connection: Some(&connection),
                    flag: &flag
                }
            )
            .await,
            Err(DomainError::Conflict(_))
        ));
        repo.complete(
            agent,
            work.id,
            token,
            RuntimeOutcome::Ready {
                connection: Some(&connection),
                flag: &flag,
            },
        )
        .await
        .unwrap();
        assert_eq!(
            repo.current(player(teammate))
                .await
                .unwrap()
                .unwrap()
                .connection,
            Some(connection)
        );
        let relay = repo.relay_target(player(teammate)).await.unwrap();
        assert_eq!(relay.instance, one.id);
        let host = repo
            .agents(organization, event, None)
            .await
            .unwrap()
            .agents
            .pop()
            .unwrap();
        assert!(!host.accepts_placements);
        assert_eq!(host.active_assignments, 1);
        assert_eq!(relay.agent, agent.id);
        assert_eq!(relay.service, "gateway");
        assert_eq!(relay.port, 8080);
        assert!(matches!(
            repo.request_logs(organization, event, challenge, owner, second_instance.id)
                .await,
            Err(DomainError::Conflict(_))
        ));
        let logs = repo
            .request_logs(organization, event, challenge, owner, one.id)
            .await
            .unwrap();
        assert!(repo.take_logs(logs).await.unwrap().is_none());
        assert!(matches!(
            repo.request_logs(organization, event, challenge, owner, one.id)
                .await,
            Err(DomainError::Conflict(_))
        ));
        let log_lease = Uuid::new_v4();
        assert!(
            repo.claim_logs(other_agent, "docker", log_lease)
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            repo.claim_logs(agent, "podman", log_lease)
                .await
                .unwrap()
                .is_none()
        );
        let capture = repo
            .claim_logs(agent, "docker", log_lease)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(capture.id, logs);
        assert_eq!(capture.instance_id, one.id);
        assert!(matches!(
            repo.complete_logs(
                other_agent,
                logs,
                one.id,
                log_lease,
                Some("other agent"),
                false
            )
            .await,
            Err(DomainError::Conflict(_))
        ));
        repo.complete_logs(agent, logs, one.id, log_lease, Some("gateway ready"), false)
            .await
            .unwrap();
        let output = repo.take_logs(logs).await.unwrap().unwrap();
        assert_eq!(output.output.as_deref(), Some("gateway ready"));
        assert!(!output.truncated);
        assert!(repo.take_logs(logs).await.unwrap().is_none());
        let count: i64 = sqlx::query_scalar("SELECT count(*) FROM audit_log
            WHERE action = 'instance.logs_requested' AND actor_id = $1 AND correlation_id = $2 AND metadata = '{}'::jsonb")
            .bind(owner.0).bind(logs).fetch_one(&pool).await.unwrap();
        assert_eq!(count, 1);
        assert!(matches!(
            repo.relay_target(player(second)).await,
            Err(DomainError::NotFound)
        ));
        assert!(matches!(
            repo.relay_challenge(other_agent, one.id).await,
            Err(DomainError::NotFound)
        ));
        assert!(
            repo.current(player(second))
                .await
                .unwrap()
                .unwrap()
                .connection
                .is_none()
        );
        let inventory = repo
            .inventory(organization, event, challenge, None)
            .await
            .unwrap();
        assert_eq!(inventory.instances.len(), 2);
        assert!(inventory.next_before.is_none());
        let older = repo
            .inventory(organization, event, challenge, Some(second_instance.id))
            .await
            .unwrap();
        assert_eq!(older.instances.len(), 1);
        assert_eq!(older.instances[0].id, one.id);
        let entry = inventory
            .instances
            .iter()
            .find(|entry| entry.id == one.id)
            .unwrap();
        assert_eq!(entry.owner_name.as_deref(), Some("First"));
        assert_eq!(entry.team_id, Some(first_team));
        assert_eq!(entry.release_id, first_release.id);
        assert_eq!(entry.state, "ready");
        let running = stats().await.unwrap();
        assert_eq!(running.release_id, Some(new_release.id));
        assert_eq!(
            running.instances,
            RuntimeCounts {
                ready: 1,
                queued: 1,
                ..RuntimeCounts::default()
            }
        );
        assert_eq!(running.pools[0].reserved, 1);
        assert_eq!(running.pools[0].queued, 1);
        assert!(!running.pools[0].accepts_requests);
        let pressure = repo.pressure().await.unwrap();
        assert_eq!(pressure.len(), 1);
        assert_eq!(pressure[0].provider, "docker");
        assert_eq!(pressure[0].queued, 1);
        assert_eq!(pressure[0].reserved, 1);
        assert_eq!(pressure[0].stopping, 0);
        sqlx::query("UPDATE instances SET expires_at = now() - interval '1 second' WHERE id = $1")
            .bind(one.id)
            .execute(&pool)
            .await
            .unwrap();
        let expired = stats().await.unwrap();
        assert_eq!(expired.instances.expired, 1);
        assert_eq!(expired.instances.ready, 0);
        assert_eq!(expired.pools[0].reserved, 1);
        sqlx::query("UPDATE instances SET expires_at = $2 WHERE id = $1")
            .bind(one.id)
            .bind(one.expires_at)
            .execute(&pool)
            .await
            .unwrap();
        assert!(matches!(
            repo.statistics(OrganizationId(Uuid::now_v7()), event, challenge)
                .await,
            Err(DomainError::NotFound)
        ));
        assert!(matches!(
            repo.inventory(OrganizationId(Uuid::now_v7()), event, challenge, None)
                .await,
            Err(DomainError::NotFound)
        ));
        assert!(matches!(
            repo.stop_managed(
                organization,
                event,
                ChallengeId(Uuid::now_v7()),
                owner,
                one.id
            )
            .await,
            Err(DomainError::NotFound)
        ));
        assert!(
            repo.stop_managed(organization, event, challenge, owner, one.id)
                .await
                .unwrap()
                .is_some()
        );
        assert!(
            repo.stop_managed(organization, event, challenge, owner, one.id)
                .await
                .unwrap()
                .is_none()
        );
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM audit_log WHERE actor_id = $1 AND resource_id = $2 AND action = 'instance.stopping'",
        )
        .bind(owner.0)
        .bind(one.id.to_string())
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(count, 1);
        let stopped = repo.current(player(teammate)).await.unwrap().unwrap();
        assert_eq!(stopped.state, "stopping");
        assert!(set_limits(Some(paused)).await.unwrap().is_some());
        let stopping = stats().await.unwrap();
        assert_eq!(stopping.instances.stopping, 1);
        assert_eq!(stopping.instances.ready, 0);
        assert_eq!(stopping.pools[0].reserved, 1);
        assert_eq!(stopping.pools[0].pool.max_active, 0);
        assert_eq!(stopping.pools[0].operator_limits, Some(paused));
        assert!(!stopping.pools[0].accepts_requests);
        let pressure = repo.pressure().await.unwrap().pop().unwrap();
        assert_eq!(pressure.reserved, 1);
        assert_eq!(pressure.stopping, 1);
        assert!(matches!(
            repo.relay_target(player(user)).await,
            Err(DomainError::NotFound)
        ));
        assert!(stopped.connection.is_none());
        let digest = sqlx::query_scalar::<_, Option<Vec<u8>>>(
            "SELECT flag_digest FROM instances WHERE id = $1",
        )
        .bind(work.id)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert!(digest.is_none());
        assert!(
            repo.claim(other_agent, &["docker"], Uuid::new_v4(), false)
                .await
                .unwrap()
                .is_none()
        );
        let cleanup = Uuid::new_v4();
        let work = repo
            .claim(agent, &["docker"], cleanup, false)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(work.id, one.id);
        assert_eq!(work.state, "stopping");
        assert!(
            repo.complete(other_agent, work.id, cleanup, RuntimeOutcome::CleanupFailed)
                .await
                .is_err()
        );
        let failed_cleanup = repo
            .complete(agent, work.id, cleanup, RuntimeOutcome::CleanupFailed)
            .await
            .unwrap();
        assert_eq!(
            failed_cleanup.instance.failure.as_deref(),
            Some("cleanup_failed")
        );
        assert!(matches!(
            repo.complete(agent, work.id, cleanup, RuntimeOutcome::Cleaned)
                .await,
            Err(DomainError::Conflict(_))
        ));
        let inventory = repo
            .inventory(organization, event, challenge, None)
            .await
            .unwrap();
        let row = inventory
            .instances
            .iter()
            .find(|entry| entry.id == work.id)
            .unwrap();
        assert_eq!(row.failure.as_deref(), Some("cleanup_failed"));
        assert_eq!(stats().await.unwrap().pools[0].reserved, 1);
        assert!(
            repo.claim(agent, &["docker"], Uuid::new_v4(), false)
                .await
                .unwrap()
                .is_none()
        );
        sqlx::query("UPDATE instances SET runtime_cleanup_retry_at = now() WHERE id = $1")
            .bind(work.id)
            .execute(&pool)
            .await
            .unwrap();
        let retry = Uuid::new_v4();
        assert_eq!(
            repo.claim(agent, &["docker"], retry, false)
                .await
                .unwrap()
                .unwrap()
                .id,
            work.id
        );
        let completed = repo
            .complete(agent, work.id, retry, RuntimeOutcome::Cleaned)
            .await
            .unwrap();
        assert_eq!(completed.instance.state, "deleted");
        assert!(completed.instance.failure.is_none());
        assert!(repo.current(player(teammate)).await.unwrap().is_none());
        let cleaned = stats().await.unwrap();
        assert_eq!(
            cleaned.instances,
            RuntimeCounts {
                queued: 1,
                ..RuntimeCounts::default()
            }
        );
        assert_eq!(cleaned.pools[0].reserved, 0);
        assert!(!cleaned.pools[0].accepts_requests);
        assert!(
            repo.claim(other_agent, &["docker"], Uuid::new_v4(), false)
                .await
                .unwrap()
                .is_none()
        );
        assert_eq!(
            repo.pool_limits(organization, event, "runner")
                .await
                .unwrap(),
            Some(paused)
        );
        let above_release = RuntimePoolLimits {
            max_active: 10,
            max_queued: 10,
            warm_capacity: None,
        };
        set_limits(Some(above_release)).await.unwrap();
        let reopened = stats().await.unwrap();
        assert_eq!(reopened.pools[0].pool.max_active, 1);
        assert_eq!(reopened.pools[0].pool.max_queued, 1);
        assert_eq!(reopened.pools[0].operator_limits, Some(above_release));
        assert!(reopened.pools[0].accepts_requests);
        assert!(set_limits(None).await.unwrap().is_some());
        assert!(set_limits(None).await.unwrap().is_none());
        let changes: Vec<String> = sqlx::query_scalar(
            "SELECT action FROM audit_log WHERE event_id = $1 AND resource_type = 'runtime_pool' AND resource_id = 'runner'",
        ).bind(event.0).fetch_all(&pool).await.unwrap();
        assert_eq!(changes, vec!["runtime.pool.limits.update"; 5]);
        let pressure = repo.pressure().await.unwrap().pop().unwrap();
        assert_eq!(pressure.reserved, 0);
        assert_eq!(pressure.stopping, 0);
        assert!(
            repo.claim(agent, &["docker"], Uuid::new_v4(), true)
                .await
                .unwrap()
                .is_none()
        );
        assert_eq!(
            repo.agents(organization, event, None).await.unwrap().agents[0].active_assignments,
            0
        );

        // A second challenge sharing the same pool should see its own zero activity
        // and the existing reservation demand from this event.
        let another = ChallengeId(Uuid::now_v7());
        sqlx::query("INSERT INTO challenges (id,event_id,name,category,description,kind,state,scoring,visibility,created_at,updated_at)
            SELECT $1,event_id,'Workbench',category,description,kind,state,scoring,visibility,now(),now()
            FROM challenges WHERE id = $2")
            .bind(another.0).bind(challenge.0).execute(&pool).await.unwrap();
        let unpublished = repo.statistics(organization, event, another).await.unwrap();
        assert_eq!(unpublished.instances, RuntimeCounts::default());
        assert!(unpublished.pools.is_empty());
        assert!(unpublished.release_id.is_none());
        sqlx::query("INSERT INTO challenge_git_imports (event_id,source_id,challenge_id,source_commit,manifest_path)
            VALUES ($1,'workbench',$2,$3,'workbench/challenge.yml')")
            .bind(event.0).bind(another.0).bind(&source_commit).execute(&pool).await.unwrap();
        releases
            .publish(PublishRelease {
                organization,
                event,
                actor: owner,
                challenge: "workbench",
                source_commit: &source_commit,
                artifact_sha256: &"c".repeat(64),
                artifact: &artifact,
                expected_previous: None,
            })
            .await
            .unwrap();
        let other_stats = repo.statistics(organization, event, another).await.unwrap();
        assert_eq!(other_stats.instances, RuntimeCounts::default());
        assert_eq!(other_stats.pools[0].queued, 1);
        assert_eq!(other_stats.pools[0].reserved, 0);
        let failed_start = Uuid::new_v4();
        assert_eq!(
            repo.claim(other_agent, &["docker"], failed_start, false)
                .await
                .unwrap()
                .unwrap()
                .id,
            second_instance.id
        );
        repo.complete(
            other_agent,
            second_instance.id,
            failed_start,
            RuntimeOutcome::Failed,
        )
        .await
        .unwrap();
        let failed_cleanup = Uuid::new_v4();
        assert_eq!(
            repo.claim(other_agent, &["docker"], failed_cleanup, false)
                .await
                .unwrap()
                .unwrap()
                .state,
            "stopping"
        );
        repo.complete(
            other_agent,
            second_instance.id,
            failed_cleanup,
            RuntimeOutcome::Cleaned,
        )
        .await
        .unwrap();
        let failure = repo.current(player(second)).await.unwrap().unwrap();
        assert_eq!(failure.state, "failed");
        assert_eq!(failure.failure.as_deref(), Some("startup_failed"));
        assert_ne!(
            repo.request(player(second)).await.unwrap().instance.id,
            second_instance.id
        );
    }

    async fn player(
        pool: &PgPool,
        organization: OrganizationId,
        team: Uuid,
        email: &str,
    ) -> UserId {
        let user = UserId(Uuid::now_v7());
        sqlx::query("INSERT INTO users (id,organization_id,email,email_normalized,display_name,created_at,updated_at)
             VALUES ($1,$2,$3,$3,'Competitor',now(),now())")
            .bind(user.0).bind(organization.0).bind(email).execute(pool).await.unwrap();
        sqlx::query(
            "INSERT INTO team_members (team_id,user_id,organization_id,joined_at)
             VALUES ($1,$2,$3,now())",
        )
        .bind(team)
        .bind(user.0)
        .bind(organization.0)
        .execute(pool)
        .await
        .unwrap();
        user
    }

    async fn team(pool: &PgPool, organization: OrganizationId, name: &str) -> Uuid {
        let team = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO teams (id,organization_id,name,invite_code_digest,created_at,updated_at)
             VALUES ($1,$2,$3,$4,now(),now())",
        )
        .bind(team)
        .bind(organization.0)
        .bind(name)
        .bind(team.as_bytes().as_slice())
        .execute(pool)
        .await
        .unwrap();
        team
    }
}
