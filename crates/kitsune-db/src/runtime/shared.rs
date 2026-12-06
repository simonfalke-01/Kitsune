//! Shared managed stacks use the same reservations and agent lifecycle as private leases.

use super::{
    ReleasePolicy, RuntimeAgent, RuntimeInstance, RuntimeMutation, RuntimeRepository,
    SharedReplicas, catalogue_source, current_release, persist_audit_event, pools::choose_pool,
    record_change, require_event, stop_instances, unavailable,
};
use chrono::{DateTime, Duration, Utc};
use kitsune_core::{
    DomainError, DomainResult, EventEnvelope,
    events::DomainEvent,
    identity::{ChallengeId, EventId, OrganizationId, UserId},
    instances::{MAX_SHARED_REPLICAS, RUNTIME_AGENT_OFFLINE_AFTER},
};
use sqlx::{PgConnection, Postgres, Transaction};
use uuid::Uuid;

impl RuntimeRepository<'_> {
    /// Start or retry a replica of the latest shared release under the event lock.
    pub async fn start_shared(
        &self,
        organization: OrganizationId,
        event: EventId,
        challenge: ChallengeId,
        operator: UserId,
    ) -> DomainResult<RuntimeMutation> {
        let mut tx = self.0.begin().await.map_err(unavailable)?;
        require_event(&mut tx, organization, event).await?;
        let source = catalogue_source(&mut tx, organization, event, challenge)
            .await?
            .ok_or_else(no_shared_release)?;
        let release = current_release(&mut tx, event, &source)
            .await?
            .ok_or_else(no_shared_release)?;
        let policy: ReleasePolicy =
            serde_json::from_value(release.artifact.0).map_err(unavailable)?;
        if policy.delivery != "shared" {
            return Err(no_shared_release());
        }
        let now = Utc::now();
        let event_closed: bool = sqlx::query_scalar(
            "SELECT state IN ('ended','archived') OR COALESCE(ends_at <= $2, false) FROM events WHERE id = $1",
        )
        .bind(event.0).bind(now).fetch_one(&mut *tx).await.map_err(unavailable)?;
        if event_closed || policy.retires_at.is_some_and(|end| end <= now) {
            return Err(DomainError::Conflict(
                "The shared workload has passed its retirement time.".into(),
            ));
        }
        let current = sqlx::query_as::<_, RuntimeInstance>(
            "SELECT id,challenge_id,release_id,pool_id,state,runtime_failure AS failure,connection,expires_at,shared
             FROM instances WHERE event_id = $1 AND challenge_id = $2 AND shared AND release_id = $3
                 AND state IN ('requested','provisioning','ready','unhealthy','stopping')
             ORDER BY (state = 'stopping'), created_at, id LIMIT 1",
        ).bind(event.0).bind(challenge.0).bind(release.id).fetch_optional(&mut *tx).await.map_err(unavailable)?;
        let target = sqlx::query_as::<_, ReplicaTarget>(
            "SELECT $1 AS challenge_id, $2 AS source_id, $3 AS release_id, next.replica
             FROM next_shared_replica($1, $3, true) next",
        )
        .bind(challenge.0)
        .bind(&source)
        .bind(release.id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(unavailable)?;
        let Some(target) = target else {
            let instance = current.ok_or_else(|| {
                DomainError::Conflict("Wait for replica cleanup before restarting.".into())
            })?;
            if instance.state == "stopping" {
                return Err(DomainError::Conflict(
                    "The previous stack is still stopping.".into(),
                ));
            }
            resume(&mut tx, event, challenge, operator).await?;
            tx.commit().await.map_err(unavailable)?;
            return Ok(RuntimeMutation {
                instance,
                event: None,
            });
        };
        let instance = reserve(&mut tx, event, &target, &policy, now).await?;
        resume(&mut tx, event, challenge, operator).await?;
        let audit = record_change(&mut tx, organization, event, operator, &instance, now).await?;
        tx.commit().await.map_err(unavailable)?;
        Ok(RuntimeMutation {
            instance,
            event: Some(audit),
        })
    }

    /// Stop the shared stack without affecting any participant leases.
    pub async fn stop_shared(
        &self,
        organization: OrganizationId,
        event: EventId,
        challenge: ChallengeId,
        operator: UserId,
    ) -> DomainResult<Vec<EventEnvelope>> {
        let mut tx = self.0.begin().await.map_err(unavailable)?;
        require_event(&mut tx, organization, event).await?;
        catalogue_source(&mut tx, organization, event, challenge).await?;
        sqlx::query("DELETE FROM shared_runtime_routes WHERE challenge_id = $1")
            .bind(challenge.0)
            .execute(&mut *tx)
            .await
            .map_err(unavailable)?;
        let paused = sqlx::query(
            "INSERT INTO shared_runtime_pauses (challenge_id)
             SELECT $1 WHERE EXISTS (
                 SELECT 1 FROM instances WHERE challenge_id = $1 AND shared
                 UNION ALL
                 SELECT 1 FROM challenge_git_imports g JOIN managed_challenge_releases r
                    ON r.event_id = g.event_id AND r.challenge_source_id = g.source_id
                 WHERE g.challenge_id = $1 AND r.artifact->>'delivery' = 'shared'
             ) ON CONFLICT DO NOTHING",
        )
        .bind(challenge.0)
        .execute(&mut *tx)
        .await
        .map_err(unavailable)?
        .rows_affected()
            != 0;
        if paused {
            record_control(
                &mut tx,
                event,
                challenge,
                operator,
                "challenge.shared.pause",
            )
            .await?;
        }
        let current = sqlx::query_scalar::<_, Uuid>(
            "SELECT id FROM instances WHERE event_id = $1 AND challenge_id = $2 AND shared
                 AND state IN ('requested','provisioning','ready','unhealthy')",
        )
        .bind(event.0)
        .bind(challenge.0)
        .fetch_all(&mut *tx)
        .await
        .map_err(unavailable)?;
        let now = Utc::now();
        let mut audit = Vec::new();
        for instance in stop_instances(&mut tx, event, Some(&current), now).await? {
            audit
                .push(record_change(&mut tx, organization, event, operator, &instance, now).await?);
        }
        tx.commit().await.map_err(unavailable)?;
        Ok(audit)
    }

    /// Save the desired shared replica count for the current and future releases.
    pub async fn set_shared_replicas(
        &self,
        organization: OrganizationId,
        event: EventId,
        challenge: ChallengeId,
        operator: UserId,
        replicas: i16,
    ) -> DomainResult<(SharedReplicas, Option<EventEnvelope>)> {
        if !(1..=MAX_SHARED_REPLICAS).contains(&replicas) {
            return Err(DomainError::Validation(format!(
                "Choose between 1 and {MAX_SHARED_REPLICAS} replicas."
            )));
        }
        let mut tx = self.0.begin().await.map_err(unavailable)?;
        require_event(&mut tx, organization, event).await?;
        let source = catalogue_source(&mut tx, organization, event, challenge)
            .await?
            .ok_or_else(no_shared_release)?;
        let release = current_release(&mut tx, event, &source)
            .await?
            .ok_or_else(no_shared_release)?;
        let policy: ReleasePolicy =
            serde_json::from_value(release.artifact.0).map_err(unavailable)?;
        if policy.delivery != "shared" {
            return Err(no_shared_release());
        }
        let now = Utc::now();
        let current = replica_status(&mut tx, event, challenge, release.id, now, &policy).await?;
        if replicas > current.maximum {
            return Err(DomainError::Validation(format!(
                "This release supports up to {} replicas. Choose a lower count.",
                current.maximum
            )));
        }
        if current.desired == replicas {
            tx.commit().await.map_err(unavailable)?;
            return Ok((current, None));
        }
        sqlx::query(
            "INSERT INTO shared_runtime_targets (challenge_id, replicas) VALUES ($1, $2)
             ON CONFLICT (challenge_id) DO UPDATE SET replicas = EXCLUDED.replicas",
        )
        .bind(challenge.0)
        .bind(replicas)
        .execute(&mut *tx)
        .await
        .map_err(unavailable)?;
        let change = EventEnvelope::new(
            organization,
            Some(event),
            Some(operator),
            Uuid::now_v7(),
            now,
            DomainEvent::SharedReplicasChanged {
                challenge_id: challenge,
                replicas,
            },
        );
        persist_audit_event(
            &mut tx,
            &change,
            "challenge.shared.replicas.update",
            "challenge",
            &challenge.0.to_string(),
        )
        .await?;
        tx.commit().await.map_err(unavailable)?;
        Ok((
            SharedReplicas {
                desired: replicas,
                ..current
            },
            Some(change),
        ))
    }
}

pub(super) async fn replica_status(
    connection: &mut PgConnection,
    event: EventId,
    challenge: ChallengeId,
    release: Uuid,
    now: DateTime<Utc>,
    policy: &ReleasePolicy,
) -> DomainResult<SharedReplicas> {
    let maximum = policy
        .pools
        .iter()
        .filter(|pool| pool.enabled && pool.provider == policy.provider)
        .map(|pool| i16::try_from(pool.max_active).unwrap_or(MAX_SHARED_REPLICAS))
        .fold(0, i16::saturating_add)
        .min(MAX_SHARED_REPLICAS);
    sqlx::query_as(
        "SELECT COALESCE((SELECT replicas FROM shared_runtime_targets WHERE challenge_id = $2), 1::smallint) AS desired,
                $5::smallint AS maximum,
                (SELECT release_id FROM shared_runtime_routes WHERE challenge_id = $2) AS serving_release_id,
                COUNT(*) FILTER (WHERE i.release_id = $3) AS ready,
                COUNT(*) FILTER (WHERE i.release_id = route.release_id AND i.connection->>'relay_origin' IS NOT NULL) AS serving
         FROM instances i LEFT JOIN shared_runtime_routes route ON route.challenge_id = i.challenge_id
         WHERE i.event_id = $1 AND i.challenge_id = $2 AND i.shared AND i.state = 'ready' AND i.expires_at > $4",
    ).bind(event.0).bind(challenge.0).bind(release).bind(now).bind(maximum).fetch_one(connection).await.map_err(unavailable)
}

async fn resume(
    tx: &mut Transaction<'_, Postgres>,
    event: EventId,
    challenge: ChallengeId,
    operator: UserId,
) -> DomainResult<()> {
    if sqlx::query("DELETE FROM shared_runtime_pauses WHERE challenge_id = $1")
        .bind(challenge.0)
        .execute(&mut **tx)
        .await
        .map_err(unavailable)?
        .rows_affected()
        != 0
    {
        record_control(tx, event, challenge, operator, "challenge.shared.resume").await?;
    }
    Ok(())
}

async fn record_control(
    tx: &mut Transaction<'_, Postgres>,
    event: EventId,
    challenge: ChallengeId,
    operator: UserId,
    action: &str,
) -> DomainResult<()> {
    sqlx::query(
        "INSERT INTO audit_log (id,organization_id,event_id,actor_id,action,resource_type,resource_id,correlation_id,occurred_at)
         SELECT $1,e.organization_id,e.id,$2,$3,'challenge',$4,$1,statement_timestamp() FROM events e WHERE e.id = $5",
    ).bind(Uuid::now_v7()).bind(operator.0).bind(action).bind(challenge.0.to_string()).bind(event.0)
        .execute(&mut **tx).await.map_err(unavailable)?;
    Ok(())
}

async fn reserve(
    tx: &mut Transaction<'_, Postgres>,
    event: EventId,
    target: &ReplicaTarget,
    policy: &ReleasePolicy,
    now: DateTime<Utc>,
) -> DomainResult<RuntimeInstance> {
    let pool = choose_pool(tx, event, target.release_id, policy.provider).await?;
    sqlx::query_as(
        "INSERT INTO instances (id,event_id,challenge_id,orchestrator,template,state,
             idempotency_key,expires_at,created_at,updated_at,release_id,pool_id,shared,shared_replica)
         VALUES ($1,$2,$3,$4,$5,'requested',$1,
             LEAST(COALESCE($6,'9999-12-31 00:00 UTC'::timestamptz),(SELECT ends_at FROM events WHERE id = $2)),
             $7,$7,$8,$9,true,$10)
         RETURNING id,challenge_id,release_id,pool_id,state,runtime_failure AS failure,connection,expires_at,shared",
    ).bind(Uuid::now_v7()).bind(event.0).bind(target.challenge_id).bind(policy.provider.as_str())
        .bind(&target.source_id).bind(policy.retires_at).bind(now).bind(target.release_id).bind(pool).bind(target.replica)
        .fetch_one(&mut **tx).await.map_err(unavailable)
}

#[derive(sqlx::FromRow)]
struct ScheduledStack {
    #[sqlx(flatten)]
    target: ReplicaTarget,
    artifact: serde_json::Value,
}

#[derive(sqlx::FromRow)]
struct ReplicaTarget {
    challenge_id: Uuid,
    source_id: String,
    release_id: Uuid,
    replica: i16,
}

/// Reconcile inside the event lock held by a runtime agent's claim transaction.
pub(super) async fn reconcile(
    tx: &mut Transaction<'_, Postgres>,
    agent: RuntimeAgent,
    providers: &[&str],
    now: DateTime<Utc>,
) -> DomainResult<()> {
    let obsolete = sqlx::query_scalar::<_, Uuid>(
        "WITH ranked AS (
             SELECT i.id, i.release_id, i.state, route.release_id AS serving_release, COALESCE(target.replicas, 1) AS desired,
                    row_number() OVER (PARTITION BY i.challenge_id, i.release_id ORDER BY
                        CASE i.state WHEN 'ready' THEN 0 WHEN 'unhealthy' THEN 1 WHEN 'provisioning' THEN 2 ELSE 3 END,
                        (i.connection->>'relay_origin' IS NOT NULL) DESC,
                        COALESCE(host.provider_reachable AND host.last_seen_at > $2, false) DESC,
                        i.shared_replica) AS priority
             FROM instances i
             LEFT JOIN runtime_agents host
               ON host.event_id = i.event_id AND host.id = i.runtime_agent_id AND host.provider = i.orchestrator
             LEFT JOIN shared_runtime_routes route ON route.challenge_id = i.challenge_id
             LEFT JOIN shared_runtime_targets target ON target.challenge_id = i.challenge_id
             WHERE i.event_id = $1 AND i.shared AND i.state IN ('requested','provisioning','ready','unhealthy')
         )
         SELECT i.id FROM ranked i WHERE i.priority > i.desired
           OR ((i.serving_release IS DISTINCT FROM i.release_id OR i.state IN ('requested','provisioning')) AND EXISTS (
               SELECT 1 FROM managed_challenge_releases newer WHERE newer.event_id = $1 AND newer.previous_id = i.release_id))",
    )
    .bind(agent.event.0)
    .bind(now - Duration::seconds(RUNTIME_AGENT_OFFLINE_AFTER))
    .fetch_all(&mut **tx)
    .await
    .map_err(unavailable)?;
    stop_for_agent(tx, agent, &obsolete, now).await?;
    cutover(tx, agent, now).await?;
    let due = sqlx::query_as::<_, ScheduledStack>(
        "SELECT c.id AS challenge_id,g.source_id,r.id AS release_id,next.replica,r.artifact
         FROM challenge_git_imports g JOIN challenges c ON c.id = g.challenge_id
         JOIN events e ON e.id = g.event_id
         JOIN managed_challenge_releases r ON r.event_id = e.id AND r.challenge_source_id = g.source_id
         CROSS JOIN LATERAL next_shared_replica(c.id, r.id, false) next
         WHERE e.id = $1 AND e.state IN ('scheduled','live') AND (e.ends_at IS NULL OR e.ends_at > $2)
           AND c.state IN ('scheduled','published') AND r.artifact->>'delivery' = 'shared'
           AND r.artifact->>'provider' = ANY($3)
           AND GREATEST(e.starts_at,(r.artifact->>'opens_at')::timestamptz,
                        (c.visibility->>'visible_from')::timestamptz,$2) <= $2 + interval '5 minutes'
           AND GREATEST(e.starts_at,(r.artifact->>'opens_at')::timestamptz,
                        (c.visibility->>'visible_from')::timestamptz,$2)
               < COALESCE(LEAST(e.ends_at,(r.artifact->>'retires_at')::timestamptz,
                          (c.visibility->>'visible_until')::timestamptz),'infinity'::timestamptz)
           AND NOT EXISTS (SELECT 1 FROM shared_runtime_pauses p WHERE p.challenge_id = c.id)
           AND NOT EXISTS (SELECT 1 FROM managed_challenge_releases newer WHERE newer.previous_id = r.id)
         ORDER BY GREATEST(e.starts_at,(r.artifact->>'opens_at')::timestamptz,
                           (c.visibility->>'visible_from')::timestamptz), c.id",
    ).bind(agent.event.0).bind(now).bind(providers).fetch_all(&mut **tx).await.map_err(unavailable)?;
    for scheduled in due {
        let policy = serde_json::from_value(scheduled.artifact).map_err(unavailable)?;
        match reserve(tx, agent.event, &scheduled.target, &policy, now).await {
            Ok(instance) => {
                record_change(
                    tx,
                    agent.organization,
                    agent.event,
                    agent.user,
                    &instance,
                    now,
                )
                .await?;
                break;
            }
            Err(DomainError::LimitExceeded(_)) => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

#[derive(sqlx::FromRow)]
struct Cutover {
    challenge_id: Uuid,
    incoming: Uuid,
    outgoing: Option<Uuid>,
}

/// Open the first ready replica, or switch to a fully ready replacement release.
pub(super) async fn cutover(
    tx: &mut Transaction<'_, Postgres>,
    agent: RuntimeAgent,
    now: DateTime<Utc>,
) -> DomainResult<()> {
    let changes = sqlx::query_as::<_, Cutover>(
        "SELECT i.challenge_id,i.release_id AS incoming,route.release_id AS outgoing
         FROM instances i
         JOIN events e ON e.id = i.event_id
         JOIN challenges c ON c.id = i.challenge_id
         JOIN managed_challenge_releases r ON r.id = i.release_id
         JOIN runtime_agents host
           ON host.event_id = i.event_id AND host.id = i.runtime_agent_id AND host.provider = i.orchestrator
         LEFT JOIN shared_runtime_routes route ON route.challenge_id = c.id
         LEFT JOIN shared_runtime_targets target ON target.challenge_id = c.id
         WHERE i.event_id = $1 AND i.shared AND i.state = 'ready'
           AND route.release_id IS DISTINCT FROM i.release_id
           AND i.connection->>'relay_origin' IS NOT NULL
           AND host.provider_reachable AND host.last_seen_at > $3
           AND e.state = 'live' AND (e.ends_at IS NULL OR e.ends_at > $2) AND i.expires_at > $2
           AND c.state IN ('published','scheduled')
           AND GREATEST(e.starts_at,(r.artifact->>'opens_at')::timestamptz,
                        (c.visibility->>'visible_from')::timestamptz,$2) = $2
           AND COALESCE((c.visibility->>'visible_until')::timestamptz > $2,true)
           AND NOT EXISTS (SELECT 1 FROM shared_runtime_pauses p WHERE p.challenge_id = c.id)
           AND NOT EXISTS (SELECT 1 FROM managed_challenge_releases newer WHERE newer.previous_id = r.id)
         GROUP BY i.challenge_id, i.release_id, route.release_id, target.replicas
         HAVING route.release_id IS NULL OR count(*) >= COALESCE(target.replicas, 1)",
    ).bind(agent.event.0).bind(now)
        .bind(now - Duration::seconds(RUNTIME_AGENT_OFFLINE_AFTER))
        .fetch_all(&mut **tx).await.map_err(unavailable)?;
    for change in changes {
        if let Some(outgoing) = change.outgoing {
            let ids = sqlx::query_scalar::<_, Uuid>(
                "SELECT id FROM instances WHERE event_id = $1 AND challenge_id = $2 AND release_id = $3
                 AND shared AND state IN ('requested','provisioning','ready','unhealthy')",
            ).bind(agent.event.0).bind(change.challenge_id).bind(outgoing)
                .fetch_all(&mut **tx).await.map_err(unavailable)?;
            stop_for_agent(tx, agent, &ids, now).await?;
        }
        sqlx::query(
            "INSERT INTO shared_runtime_routes (challenge_id, release_id) VALUES ($1, $2)
                     ON CONFLICT (challenge_id) DO UPDATE SET release_id = EXCLUDED.release_id",
        )
        .bind(change.challenge_id)
        .bind(change.incoming)
        .execute(&mut **tx)
        .await
        .map_err(unavailable)?;
        record_control(
            tx,
            agent.event,
            ChallengeId(change.challenge_id),
            agent.user,
            "challenge.shared.cutover",
        )
        .await?;
    }
    Ok(())
}

async fn stop_for_agent(
    tx: &mut Transaction<'_, Postgres>,
    agent: RuntimeAgent,
    ids: &[Uuid],
    now: DateTime<Utc>,
) -> DomainResult<()> {
    if !ids.is_empty() {
        for instance in stop_instances(tx, agent.event, Some(ids), now).await? {
            record_change(
                tx,
                agent.organization,
                agent.event,
                agent.user,
                &instance,
                now,
            )
            .await?;
        }
    }
    Ok(())
}

fn no_shared_release() -> DomainError {
    DomainError::Conflict("Publish a shared release before operating this challenge.".into())
}

pub(super) async fn visible_shared(
    connection: &mut PgConnection,
    event: EventId,
    challenge: ChallengeId,
    now: DateTime<Utc>,
    user: Option<Uuid>,
    team: Option<Uuid>,
) -> DomainResult<Option<RuntimeInstance>> {
    sqlx::query_as(
        "SELECT i.id,i.challenge_id,i.release_id,i.pool_id,
                CASE WHEN i.state = 'ready' AND route.release_id IS DISTINCT FROM i.release_id THEN 'provisioning' ELSE i.state END AS state,
                i.runtime_failure AS failure,
                CASE WHEN i.state = 'ready' AND route.release_id = i.release_id THEN i.connection END AS connection, i.expires_at,i.shared
         FROM instances i JOIN managed_challenge_releases r ON r.id = i.release_id
         LEFT JOIN shared_runtime_routes route ON route.challenge_id = i.challenge_id
         LEFT JOIN runtime_agents host
           ON host.event_id = i.event_id AND host.id = i.runtime_agent_id AND host.provider = i.orchestrator
         WHERE i.event_id = $1 AND i.challenge_id = $2 AND i.shared AND i.expires_at > $3
           AND i.state IN ('requested','provisioning','ready','unhealthy','stopping')
           AND (r.artifact->>'opens_at' IS NULL OR (r.artifact->>'opens_at')::timestamptz <= $3)
           AND EXISTS (SELECT 1 FROM event_participants ep WHERE ep.event_id = i.event_id
               AND ep.user_id IS NOT DISTINCT FROM $4 AND ep.team_id IS NOT DISTINCT FROM $5)
         ORDER BY (route.release_id = i.release_id AND i.state = 'ready' AND i.connection->>'relay_origin' IS NOT NULL) DESC NULLS LAST,
                  COALESCE(host.provider_reachable AND host.last_seen_at > $6, false) DESC,
                  (i.state = 'stopping'), (i.connection->>'browser_base' IS NOT NULL) DESC,
                  i.created_at DESC, i.id DESC LIMIT 1",
    )
    .bind(event.0)
    .bind(challenge.0)
    .bind(now)
    .bind(user)
    .bind(team)
    .bind(now - Duration::seconds(RUNTIME_AGENT_OFFLINE_AFTER))
    .fetch_optional(connection)
    .await
    .map_err(unavailable)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        MIGRATOR,
        auth::AuthRepository,
        releases::{PublishRelease, ReleaseRepository},
        runtime::{PlayerRuntime, RuntimeAgent, RuntimeOutcome},
    };
    use chrono::{Duration, SubsecRound as _};
    use secrecy::SecretString;
    use serde_json::json;
    use sqlx::PgPool;

    #[sqlx::test(migrator = "MIGRATOR")]
    async fn shared_stack_reuses_one_reservation_and_revokes_access_before_cleanup(pool: PgPool) {
        let org = OrganizationId(Uuid::now_v7());
        let operator = UserId(Uuid::now_v7());
        let event = EventId(Uuid::now_v7());
        let challenge = ChallengeId(Uuid::now_v7());
        AuthRepository::new(pool.clone())
            .create_first_admin(
                org,
                "Shared",
                "shared",
                operator,
                "owner@example.test",
                "Owner",
                "test",
                Utc::now(),
            )
            .await
            .unwrap();
        sqlx::query("INSERT INTO events (id,organization_id,name,slug,state,participation,modes,created_at,updated_at)
                    VALUES ($1,$2,'Shared','shared','live','individual',ARRAY['jeopardy'],now(),now())")
            .bind(event.0).bind(org.0).execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO challenges (id,event_id,name,category,description,kind,state,scoring,visibility,created_at,updated_at)
                     VALUES ($1,$2,'Gateway','Network','','{\"type\":\"static_flag\"}','published',
                        '{\"kind\":\"static\",\"points\":100}','{\"division_ids\":[],\"prerequisites\":[]}',now(),now())")
            .bind(challenge.0).bind(event.0).execute(&pool).await.unwrap();
        let commit = "a".repeat(40);
        sqlx::query("INSERT INTO challenge_git_imports (event_id,source_id,challenge_id,source_commit,manifest_path)
                     VALUES ($1,'gateway',$2,$3,'challenge.yml')")
            .bind(event.0).bind(challenge.0).bind(&commit).execute(&pool).await.unwrap();
        let artifact = json!({"provider":"docker", "delivery":"shared", "service":"gateway", "port":8080,
            "pools":[{"id":"shared", "provider":"docker","enabled":true,"max_active":2,"max_queued":0}]});
        ReleaseRepository::new(&pool)
            .publish(PublishRelease {
                organization: org,
                event,
                actor: operator,
                challenge: "gateway",
                source_commit: &commit,
                artifact_sha256: &"b".repeat(64),
                artifact: &artifact,
                expected_previous: None,
            })
            .await
            .unwrap();
        let repo = RuntimeRepository::new(&pool);
        let set_target = |count| repo.set_shared_replicas(org, event, challenge, operator, count);
        assert!(matches!(
            set_target(3).await,
            Err(DomainError::Validation(_))
        ));
        let (first, repeated) = tokio::join!(
            repo.start_shared(org, event, challenge, operator),
            repo.start_shared(org, event, challenge, operator),
        );
        let first = first.unwrap().instance;
        assert_eq!(first.id, repeated.unwrap().instance.id);
        let entry = repo
            .inventory(org, event, challenge, None)
            .await
            .unwrap()
            .instances
            .pop()
            .unwrap();
        assert!(entry.shared && entry.user_id.is_none() && entry.team_id.is_none());
        let agent = RuntimeAgent {
            organization: org,
            event,
            user: operator,
            id: Uuid::new_v4(),
        };
        let east = RuntimeAgent {
            id: Uuid::new_v4(),
            ..agent
        };
        repo.heartbeat(agent, "docker", None, true).await.unwrap();
        repo.heartbeat(east, "docker", None, true).await.unwrap();
        let lease = Uuid::new_v4();
        assert!(
            repo.claim(agent, &["docker"], lease, false)
                .await
                .unwrap()
                .unwrap()
                .shared
        );
        repo.complete(
            agent,
            first.id,
            lease,
            RuntimeOutcome::Ready {
                connection: Some(&json!({"relay_origin":"https://relay.example.test"})),
                flag: &SecretString::from("unused-fixture-value"),
            },
        )
        .await
        .unwrap();
        let flag: Option<Vec<u8>> =
            sqlx::query_scalar("SELECT flag_digest FROM instances WHERE id = $1")
                .bind(first.id)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert!(flag.is_none());
        let player = PlayerRuntime {
            organization: org,
            event,
            challenge,
            user: operator,
        };
        assert!(repo.relay_target(player).await.is_err());
        sqlx::query(
            "INSERT INTO event_participants (event_id,user_id,registered_at) VALUES ($1,$2,now())",
        )
        .bind(event.0)
        .bind(operator.0)
        .execute(&pool)
        .await
        .unwrap();
        assert_eq!(repo.current(player).await.unwrap().unwrap().id, first.id);
        assert_eq!(repo.relay_target(player).await.unwrap().instance, first.id);
        let (desired, change) = set_target(2).await.unwrap();
        assert_eq!((desired.desired, desired.ready, desired.serving), (2, 1, 1));
        assert!(change.is_some());
        assert!(set_target(2).await.unwrap().1.is_none());
        let scale_lease = Uuid::new_v4();
        let second = repo
            .claim(east, &["docker"], scale_lease, false)
            .await
            .unwrap()
            .unwrap();
        assert_ne!(first.id, second.id);
        repo.complete(
            east,
            second.id,
            scale_lease,
            RuntimeOutcome::Ready {
                connection: Some(&json!({"relay_origin":"https://relay.example.test"})),
                flag: &SecretString::from("unused-fixture-value"),
            },
        )
        .await
        .unwrap();
        let stats = repo.statistics(org, event, challenge).await.unwrap();
        assert_eq!(stats.shared_replicas.unwrap().serving, 2);
        assert_eq!(stats.pools[0].reserved, 2);
        assert!(repo.relay_target_for(player, Some(second.id)).await.is_ok());
        // Stop one replica by its instance ID. The sibling stays routed during teardown.
        let stop = || repo.stop_managed(org, event, challenge, operator, second.id);
        let (one, two) = tokio::join!(stop(), stop());
        assert_ne!(one.unwrap().is_some(), two.unwrap().is_some());
        assert!(
            repo.relay_target_for(player, Some(second.id))
                .await
                .is_err()
        );
        assert_eq!(repo.relay_target(player).await.unwrap().instance, first.id);
        let stats = repo.statistics(org, event, challenge).await.unwrap();
        let replicas = stats.shared_replicas.unwrap();
        assert_eq!((replicas.desired, replicas.serving), (2, 1));
        assert_eq!(stats.pools[0].reserved, 2);
        assert!(
            repo.claim(agent, &["docker"], Uuid::new_v4(), false)
                .await
                .unwrap()
                .is_none()
        );
        let cleanup = Uuid::new_v4();
        assert_eq!(
            repo.claim(east, &["docker"], cleanup, false)
                .await
                .unwrap()
                .unwrap()
                .id,
            second.id
        );
        repo.complete(east, second.id, cleanup, RuntimeOutcome::Cleaned)
            .await
            .unwrap();
        let retired = second;
        let lease = Uuid::new_v4();
        let second = repo
            .claim(east, &["docker"], lease, false)
            .await
            .unwrap()
            .unwrap();
        assert_ne!(second.id, retired.id);
        repo.complete(
            east,
            second.id,
            lease,
            RuntimeOutcome::Ready {
                connection: Some(&json!({"relay_origin":"https://relay.example.test"})),
                flag: &SecretString::from("unused-fixture-value"),
            },
        )
        .await
        .unwrap();
        assert_eq!(
            repo.statistics(org, event, challenge)
                .await
                .unwrap()
                .shared_replicas
                .unwrap()
                .serving,
            2
        );
        assert!(repo.relay_target_for(player, Some(second.id)).await.is_ok());
        repo.heartbeat(east, "docker", None, false).await.unwrap();
        for _ in 0..8 {
            assert_eq!(repo.relay_target(player).await.unwrap().instance, first.id);
        }
        assert_eq!(repo.current(player).await.unwrap().unwrap().id, first.id);
        assert!(repo.relay_target_for(player, Some(second.id)).await.is_ok());
        repo.heartbeat(east, "docker", None, true).await.unwrap();
        repo.heartbeat(agent, "docker", None, false).await.unwrap();
        set_target(1).await.unwrap();
        // Reconciliation on the reachable host retains its replica even though it started second.
        assert!(
            repo.claim(east, &["docker"], Uuid::new_v4(), false)
                .await
                .unwrap()
                .is_none()
        );
        assert!(repo.relay_target_for(player, Some(first.id)).await.is_err());
        assert_eq!(repo.relay_target(player).await.unwrap().instance, second.id);
        let stats = repo.statistics(org, event, challenge).await.unwrap();
        assert_eq!(stats.pools[0].reserved, 2);
        repo.heartbeat(agent, "docker", None, true).await.unwrap();
        let scale_cleanup = Uuid::new_v4();
        let excess = repo
            .claim(agent, &["docker"], scale_cleanup, false)
            .await
            .unwrap()
            .unwrap();
        assert_eq!((excess.id, excess.state.as_str()), (first.id, "stopping"));
        repo.complete(agent, excess.id, scale_cleanup, RuntimeOutcome::Cleaned)
            .await
            .unwrap();
        let stats = repo.statistics(org, event, challenge).await.unwrap();
        assert_eq!(stats.pools[0].reserved, 1);
        let serving_release_id = first.release_id;
        let first = second;
        let (agent, east) = (east, agent);
        // Prepare a replacement ahead of its opening, without revoking the current route.
        let opens = Utc::now().trunc_subsecs(6) + Duration::minutes(3);
        let replacement = json!({"provider":"docker", "delivery":"shared","service":"gateway","port":8080,
            "opens_at":opens, "pools":[{"id":"shared", "provider":"docker","enabled":true,"max_active":3,"max_queued":0}]});
        let publish = |revision: &'static str, previous: Uuid| {
            let pool = &pool;
            let replacement = &replacement;
            async move {
                ReleaseRepository::new(pool)
                    .publish(PublishRelease {
                        organization: org,
                        event,
                        actor: operator,
                        challenge: "gateway",
                        source_commit: &revision.repeat(40),
                        artifact_sha256: &revision.repeat(64),
                        artifact: replacement,
                        expected_previous: Some(previous),
                    })
                    .await
                    .unwrap()
                    .release
                    .id
            }
        };
        let failed_release = publish("c", serving_release_id).await;
        let failed_lease = Uuid::new_v4();
        let failed = repo
            .claim(agent, &["docker"], failed_lease, false)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(failed.artifact["opens_at"], replacement["opens_at"]);
        repo.complete(agent, failed.id, failed_lease, RuntimeOutcome::Failed)
            .await
            .unwrap();
        assert_eq!(repo.relay_target(player).await.unwrap().instance, first.id);
        let failed_cleanup = Uuid::new_v4();
        assert_eq!(
            repo.claim(agent, &["docker"], failed_cleanup, false)
                .await
                .unwrap()
                .unwrap()
                .id,
            failed.id
        );
        repo.complete(agent, failed.id, failed_cleanup, RuntimeOutcome::Cleaned)
            .await
            .unwrap();
        assert!(
            repo.claim(agent, &["docker"], Uuid::new_v4(), false)
                .await
                .unwrap()
                .is_none()
        );

        let latest = publish("d", failed_release).await;
        set_target(2).await.unwrap();
        let next_lease = Uuid::new_v4();
        let candidate = repo
            .claim(east, &["docker"], next_lease, false)
            .await
            .unwrap()
            .unwrap();
        repo.complete(
            east,
            candidate.id,
            next_lease,
            RuntimeOutcome::Ready {
                connection: Some(&json!({"relay_origin":"https://relay.example.test"})),
                flag: &SecretString::from("unused-fixture-value"),
            },
        )
        .await
        .unwrap();
        assert_eq!(repo.relay_target(player).await.unwrap().instance, first.id);
        assert!(
            repo.relay_target_for(player, Some(candidate.id))
                .await
                .is_err()
        );
        // Advance the scheduler's clock to the opening without changing the pinned artifact.
        let mut tx = pool.begin().await.unwrap();
        require_event(&mut tx, org, event).await.unwrap();
        cutover(&mut tx, agent, opens).await.unwrap();
        tx.commit().await.unwrap();
        assert_eq!(repo.relay_target(player).await.unwrap().instance, first.id);
        let second_lease = Uuid::new_v4();
        let second = repo
            .claim(agent, &["docker"], second_lease, false)
            .await
            .unwrap()
            .unwrap();
        assert_ne!(candidate.id, second.id);
        repo.complete(
            agent,
            second.id,
            second_lease,
            RuntimeOutcome::Ready {
                connection: Some(&json!({"relay_origin":"https://relay.example.test"})),
                flag: &SecretString::from("unused-fixture-value"),
            },
        )
        .await
        .unwrap();
        // The serving host checked in at opening. The first candidate missed its check-in.
        sqlx::query("UPDATE runtime_agents SET last_seen_at = $3 WHERE event_id = $1 AND id = $2")
            .bind(event.0)
            .bind(agent.id)
            .bind(opens)
            .execute(&pool)
            .await
            .unwrap();
        let mut tx = pool.begin().await.unwrap();
        require_event(&mut tx, org, event).await.unwrap();
        cutover(&mut tx, agent, opens).await.unwrap();
        tx.commit().await.unwrap();
        assert_eq!(repo.relay_target(player).await.unwrap().instance, first.id);
        assert!(
            repo.relay_target_for(player, Some(candidate.id))
                .await
                .is_err()
        );
        sqlx::query("UPDATE runtime_agents SET last_seen_at = $3 WHERE event_id = $1 AND id = $2")
            .bind(event.0)
            .bind(east.id)
            .bind(opens)
            .execute(&pool)
            .await
            .unwrap();
        let mut tx = pool.begin().await.unwrap();
        require_event(&mut tx, org, event).await.unwrap();
        cutover(&mut tx, agent, opens).await.unwrap();
        tx.commit().await.unwrap();
        let entries = repo
            .inventory(org, event, challenge, None)
            .await
            .unwrap()
            .instances;
        assert_eq!(
            entries
                .iter()
                .filter(|row| row.release_id == latest && row.shared_serving)
                .count(),
            2
        );
        assert!(
            entries
                .iter()
                .any(|row| row.id == first.id && row.state == "stopping" && !row.shared_serving)
        );
        assert!(repo.relay_target_for(player, Some(first.id)).await.is_err());
        let first_cleanup = Uuid::new_v4();
        assert_eq!(
            repo.claim(agent, &["docker"], first_cleanup, false)
                .await
                .unwrap()
                .unwrap()
                .id,
            first.id
        );
        repo.complete(agent, first.id, first_cleanup, RuntimeOutcome::Cleaned)
            .await
            .unwrap();
        let first = candidate;
        assert!(repo.stop(player, None).await.unwrap().is_none());
        assert_eq!(
            repo.stop_shared(org, event, challenge, operator)
                .await
                .unwrap()
                .len(),
            2
        );
        assert!(
            repo.stop_shared(org, event, challenge, operator)
                .await
                .unwrap()
                .is_empty()
        );
        assert!(repo.relay_target(player).await.is_err());
        assert!(matches!(
            repo.start_shared(org, event, challenge, operator).await,
            Err(DomainError::Conflict(_))
        ));
        let cleanup = Uuid::new_v4();
        let mut deleted = Vec::new();
        for (agent, lease) in [(agent, cleanup), (east, Uuid::new_v4())] {
            let work = repo
                .claim(agent, &["docker"], lease, false)
                .await
                .unwrap()
                .unwrap();
            assert_eq!(work.state, "stopping");
            repo.complete(agent, work.id, lease, RuntimeOutcome::Cleaned)
                .await
                .unwrap();
            deleted.push(work.id);
        }
        assert!(deleted.contains(&first.id) && deleted.contains(&second.id));
        assert!(
            repo.claim(agent, &["docker"], Uuid::new_v4(), false)
                .await
                .unwrap()
                .is_none()
        );
        let next = repo
            .start_shared(org, event, challenge, operator)
            .await
            .unwrap()
            .instance;
        assert_ne!(next.id, first.id);
        sqlx::query("UPDATE events SET ends_at = $2 WHERE id = $1")
            .bind(event.0)
            .bind(Utc::now() - Duration::seconds(1))
            .execute(&pool)
            .await
            .unwrap();
        assert!(
            repo.claim(agent, &["docker"], Uuid::new_v4(), false)
                .await
                .unwrap()
                .is_none()
        );
        let inventory = repo.inventory(org, event, challenge, None).await.unwrap();
        assert!(
            inventory
                .instances
                .iter()
                .all(|instance| matches!(instance.state.as_str(), "deleted" | "failed"))
        );
    }
}
