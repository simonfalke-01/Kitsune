//! Shared managed stacks use the same reservations and agent lifecycle as private leases.

use super::{
    ReleasePolicy, RuntimeAgent, RuntimeInstance, RuntimeMutation, RuntimeRepository,
    catalogue_source, current_release, pools::choose_pool, record_change, require_event,
    stop_instances, unavailable,
};
use chrono::{DateTime, Utc};
use kitsune_core::{
    DomainError, DomainResult, EventEnvelope,
    identity::{ChallengeId, EventId, OrganizationId, UserId},
};
use sqlx::{PgConnection, Postgres, Transaction};
use uuid::Uuid;

impl RuntimeRepository<'_> {
    /// Bring up one shared stack from the current release. Concurrent starts reuse it.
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
            "SELECT id,challenge_id,release_id,pool_id,state,runtime_failure AS failure,connection,expires_at
             FROM instances WHERE event_id = $1 AND challenge_id = $2 AND shared AND release_id = $3
                 AND state IN ('requested','provisioning','ready','unhealthy','stopping')",
        ).bind(event.0).bind(challenge.0).bind(release.id).fetch_optional(&mut *tx).await.map_err(unavailable)?;
        if let Some(instance) = current {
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
        }
        let instance =
            reserve(&mut tx, event, challenge, &source, release.id, &policy, now).await?;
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
    challenge: ChallengeId,
    source: &str,
    release: Uuid,
    policy: &ReleasePolicy,
    now: DateTime<Utc>,
) -> DomainResult<RuntimeInstance> {
    let pool = choose_pool(tx, event, policy).await?;
    sqlx::query_as(
        "INSERT INTO instances (id,event_id,challenge_id,orchestrator,template,state,
             idempotency_key,expires_at,created_at,updated_at,release_id,pool_id,shared)
         VALUES ($1,$2,$3,$4,$5,'requested',$1,
             LEAST(COALESCE($6,'9999-12-31 00:00 UTC'::timestamptz),(SELECT ends_at FROM events WHERE id = $2)),
             $7,$7,$8,$9,true)
         RETURNING id,challenge_id,release_id,pool_id,state,runtime_failure AS failure,connection,expires_at",
    ).bind(Uuid::now_v7()).bind(event.0).bind(challenge.0).bind(policy.provider.as_str())
        .bind(source).bind(policy.retires_at).bind(now).bind(release).bind(pool)
        .fetch_one(&mut **tx).await.map_err(unavailable)
}

#[derive(sqlx::FromRow)]
struct ScheduledStack {
    challenge_id: Uuid,
    source_id: String,
    release_id: Uuid,
    artifact: serde_json::Value,
}

/// Reconcile inside the event lock held by a runtime agent's claim transaction.
pub(super) async fn reconcile(
    tx: &mut Transaction<'_, Postgres>,
    agent: RuntimeAgent,
    providers: &[&str],
    now: DateTime<Utc>,
) -> DomainResult<()> {
    let obsolete = sqlx::query_scalar::<_, Uuid>(
        "SELECT i.id FROM instances i JOIN managed_challenge_releases newer
           ON newer.event_id = i.event_id AND newer.previous_id = i.release_id
         WHERE i.event_id = $1 AND i.shared AND NOT i.shared_serving
           AND i.state IN ('requested','provisioning','ready','unhealthy')",
    )
    .bind(agent.event.0)
    .fetch_all(&mut **tx)
    .await
    .map_err(unavailable)?;
    stop_for_agent(tx, agent, &obsolete, now).await?;
    cutover(tx, agent, now).await?;
    let due = sqlx::query_as::<_, ScheduledStack>(
        "SELECT c.id AS challenge_id,g.source_id,r.id AS release_id,r.artifact
         FROM challenge_git_imports g JOIN challenges c ON c.id = g.challenge_id
         JOIN events e ON e.id = g.event_id
         JOIN managed_challenge_releases r ON r.event_id = e.id AND r.challenge_source_id = g.source_id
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
           AND NOT EXISTS (SELECT 1 FROM instances i WHERE i.event_id = e.id AND i.challenge_id = c.id
              AND i.release_id = r.id AND i.shared AND i.state <> 'deleted')
         ORDER BY GREATEST(e.starts_at,(r.artifact->>'opens_at')::timestamptz,
                           (c.visibility->>'visible_from')::timestamptz), c.id",
    ).bind(agent.event.0).bind(now).bind(providers).fetch_all(&mut **tx).await.map_err(unavailable)?;
    for scheduled in due {
        let policy = serde_json::from_value(scheduled.artifact).map_err(unavailable)?;
        match reserve(
            tx,
            agent.event,
            ChallengeId(scheduled.challenge_id),
            &scheduled.source_id,
            scheduled.release_id,
            &policy,
            now,
        )
        .await
        {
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

/// Promote the current release only when its gateway and opening window are ready.
pub(super) async fn cutover(
    tx: &mut Transaction<'_, Postgres>,
    agent: RuntimeAgent,
    now: DateTime<Utc>,
) -> DomainResult<()> {
    let changes = sqlx::query_as::<_, Cutover>(
        "SELECT i.challenge_id,i.id AS incoming,serving.id AS outgoing
         FROM instances i
         JOIN events e ON e.id = i.event_id
         JOIN challenges c ON c.id = i.challenge_id
         JOIN managed_challenge_releases r ON r.id = i.release_id
         LEFT JOIN instances serving ON serving.event_id = e.id AND serving.challenge_id = c.id AND serving.shared_serving
         WHERE i.event_id = $1 AND i.shared AND NOT i.shared_serving AND i.state = 'ready'
           AND i.connection->>'relay_origin' IS NOT NULL
           AND e.state = 'live' AND (e.ends_at IS NULL OR e.ends_at > $2) AND i.expires_at > $2
           AND c.state IN ('published','scheduled')
           AND GREATEST(e.starts_at,(r.artifact->>'opens_at')::timestamptz,
                        (c.visibility->>'visible_from')::timestamptz,$2) = $2
           AND COALESCE((c.visibility->>'visible_until')::timestamptz > $2,true)
           AND NOT EXISTS (SELECT 1 FROM shared_runtime_pauses p WHERE p.challenge_id = c.id)
           AND NOT EXISTS (SELECT 1 FROM managed_challenge_releases newer WHERE newer.previous_id = r.id)",
    ).bind(agent.event.0).bind(now).fetch_all(&mut **tx).await.map_err(unavailable)?;
    for change in changes {
        if let Some(outgoing) = change.outgoing {
            stop_for_agent(tx, agent, &[outgoing], now).await?;
        }
        sqlx::query("UPDATE instances SET shared_serving = true, updated_at = $2 WHERE id = $1")
            .bind(change.incoming)
            .bind(now)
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
    DomainError::Conflict("Publish a shared release before starting this challenge.".into())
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
                CASE WHEN i.state = 'ready' AND NOT i.shared_serving THEN 'provisioning' ELSE i.state END AS state,
                i.runtime_failure AS failure,
                CASE WHEN i.state = 'ready' AND i.shared_serving THEN i.connection END AS connection, i.expires_at
         FROM instances i JOIN managed_challenge_releases r ON r.id = i.release_id
         WHERE i.event_id = $1 AND i.challenge_id = $2 AND i.shared AND i.expires_at > $3
           AND i.state IN ('requested','provisioning','ready','unhealthy','stopping')
           AND (r.artifact->>'opens_at' IS NULL OR (r.artifact->>'opens_at')::timestamptz <= $3)
           AND EXISTS (SELECT 1 FROM event_participants ep WHERE ep.event_id = i.event_id
               AND ep.user_id IS NOT DISTINCT FROM $4 AND ep.team_id IS NOT DISTINCT FROM $5)
         ORDER BY i.shared_serving DESC, (i.state = 'stopping'), i.created_at DESC, i.id DESC LIMIT 1",
    )
    .bind(event.0)
    .bind(challenge.0)
    .bind(now)
    .bind(user)
    .bind(team)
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
            "pools":[{"id":"shared", "provider":"docker","enabled":true,"max_active":1,"max_queued":0}]});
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
        let lease = Uuid::new_v4();
        assert!(
            repo.claim(agent, &["docker"], lease)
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
        // Prepare a replacement ahead of its opening, without revoking the current route.
        let opens = Utc::now().trunc_subsecs(6) + Duration::minutes(3);
        let replacement = json!({"provider":"docker", "delivery":"shared","service":"gateway","port":8080,
            "opens_at":opens, "pools":[{"id":"shared", "provider":"docker","enabled":true,"max_active":2,"max_queued":0}]});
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
        let failed_release = publish("c", first.release_id).await;
        let failed_lease = Uuid::new_v4();
        let failed = repo
            .claim(agent, &["docker"], failed_lease)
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
            repo.claim(agent, &["docker"], failed_cleanup)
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
            repo.claim(agent, &["docker"], Uuid::new_v4())
                .await
                .unwrap()
                .is_none()
        );

        let latest = publish("d", failed_release).await;
        let next_lease = Uuid::new_v4();
        let candidate = repo
            .claim(agent, &["docker"], next_lease)
            .await
            .unwrap()
            .unwrap();
        repo.complete(
            agent,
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
        let entries = repo
            .inventory(org, event, challenge, None)
            .await
            .unwrap()
            .instances;
        assert!(
            entries
                .iter()
                .any(|row| row.release_id == latest && row.shared_serving)
        );
        assert!(
            entries
                .iter()
                .any(|row| row.id == first.id && row.state == "stopping" && !row.shared_serving)
        );
        assert!(repo.relay_target_for(player, Some(first.id)).await.is_err());
        let first_cleanup = Uuid::new_v4();
        assert_eq!(
            repo.claim(agent, &["docker"], first_cleanup)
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
        assert!(repo.stop(player).await.unwrap().is_none());
        assert_eq!(
            repo.stop_shared(org, event, challenge, operator)
                .await
                .unwrap()
                .len(),
            1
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
        assert_eq!(
            repo.claim(agent, &["docker"], cleanup)
                .await
                .unwrap()
                .unwrap()
                .id,
            first.id
        );
        repo.complete(agent, first.id, cleanup, RuntimeOutcome::Cleaned)
            .await
            .unwrap();
        assert!(
            repo.claim(agent, &["docker"], Uuid::new_v4())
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
            repo.claim(agent, &["docker"], Uuid::new_v4())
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
