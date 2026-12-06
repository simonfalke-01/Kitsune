//! Provision unassigned stacks from spare capacity and transfer them once.

use kitsune_core::instances::RUNTIME_AGENT_OFFLINE_AFTER;

use super::{
    DateTime, DomainResult, PgConnection, PlayerRuntime, Postgres, RuntimeAgent, RuntimeInstance,
    RuntimeWork, Transaction, Utc, Uuid, record_change, stop_instances, unavailable,
};

/// Move a standby to its first and only scoring identity without restarting it.
pub(super) async fn assign(
    tx: &mut Transaction<'_, Postgres>,
    player: PlayerRuntime,
    (user, team): (Option<Uuid>, Option<Uuid>),
    release: Uuid,
    now: DateTime<Utc>,
    expires: DateTime<Utc>,
) -> DomainResult<Option<RuntimeInstance>> {
    sqlx::query_as(
        "WITH candidate AS (
            SELECT i.id FROM instances i
            JOIN runtime_release_pools policy ON policy.release_id = i.release_id AND policy.id = i.pool_id
            JOIN runtime_pool_occupancy usage ON usage.event_id = i.event_id AND usage.pool_id = i.pool_id
            JOIN runtime_agents agent
              ON agent.event_id = i.event_id AND agent.id = i.runtime_agent_id AND agent.provider = i.orchestrator
            WHERE i.event_id = $1 AND i.challenge_id = $2 AND i.release_id = $3 AND i.runtime_warm
              AND agent.accepts_placements AND agent.provider_reachable AND agent.last_seen_at > $8
              AND (i.state = 'provisioning' OR (i.state = 'ready' AND i.connection->>'relay_origin' IS NOT NULL))
              AND i.expires_at > $6 AND policy.enabled AND policy.warm_capacity > 0
              AND usage.reserved - usage.warm_ready - usage.warm_starting + usage.queued < policy.max_active
            ORDER BY (i.state = 'ready') DESC, i.id LIMIT 1
        ) UPDATE instances i SET runtime_warm = false, user_id = $4, team_id = $5,
            created_at = $6, updated_at = $6, expires_at = LEAST($7, i.expires_at)
          FROM candidate WHERE i.id = candidate.id
          RETURNING i.id,i.challenge_id,i.release_id,i.pool_id,i.state,i.runtime_failure AS failure,i.connection,i.expires_at,i.shared",
    )
    .bind(player.event.0).bind(player.challenge.0).bind(release).bind(user).bind(team).bind(now).bind(expires)
    .bind(now - chrono::Duration::seconds(RUNTIME_AGENT_OFFLINE_AFTER))
    .fetch_optional(&mut **tx).await.map_err(unavailable)
}

/// Reclaim standbys for admitted requests and retire obsolete or excess copies.
pub(super) async fn reconcile(
    tx: &mut Transaction<'_, Postgres>,
    agent: RuntimeAgent,
    now: DateTime<Utc>,
) -> DomainResult<()> {
    let excess = sqlx::query_scalar::<_, Uuid>(
        "WITH demand AS (
            SELECT i.pool_id, MIN(policy.max_active) AS max_active
            FROM instances i
            JOIN runtime_release_pools policy ON policy.release_id = i.release_id AND policy.id = i.pool_id
            WHERE i.event_id = $1 AND i.state = 'requested' AND policy.enabled AND policy.max_active > 0
            GROUP BY i.pool_id
         ), ranked AS (
            SELECT i.id, i.state, COALESCE(policy.warm_capacity, 0) AS target,
                   LEAST(policy.max_active, demand.max_active) - usage.reserved
                     + usage.warm_ready + usage.warm_starting - usage.queued AS available,
                   (i.state = 'unhealthy' OR c.state NOT IN ('published','scheduled')
                       OR NOT COALESCE(host.accepts_placements, true)
                       OR NOT COALESCE(policy.enabled, false)
                       OR (i.state = 'ready' AND i.connection->>'relay_origin' IS NULL)
                       OR COALESCE((c.visibility->>'visible_until')::timestamptz <= $2, false)
                       OR EXISTS (SELECT 1 FROM managed_challenge_releases successor
                         WHERE successor.event_id = i.event_id AND successor.previous_id = i.release_id)) AS stale,
                   i.pool_id
            FROM instances i JOIN challenges c ON c.id = i.challenge_id
            LEFT JOIN runtime_release_pools policy ON policy.release_id = i.release_id AND policy.id = i.pool_id
            JOIN runtime_pool_occupancy usage ON usage.event_id = i.event_id AND usage.pool_id = i.pool_id
            LEFT JOIN demand ON demand.pool_id = i.pool_id
            LEFT JOIN runtime_agents host ON host.event_id = i.event_id AND host.id = i.runtime_agent_id
            WHERE i.event_id = $1 AND i.runtime_warm AND i.state IN ('provisioning','ready','unhealthy')
         ), prioritized AS (
            SELECT *, row_number() OVER(PARTITION BY pool_id ORDER BY stale, (state = 'ready') DESC, id) AS priority
            FROM ranked
         )
         SELECT id FROM prioritized WHERE stale OR priority > LEAST(target, available)",
    ).bind(agent.event.0).bind(now).fetch_all(&mut **tx).await.map_err(unavailable)?;
    if !excess.is_empty() {
        for instance in stop_instances(tx, agent.event, Some(&excess), now).await? {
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

#[derive(sqlx::FromRow)]
struct Standby {
    challenge_id: Uuid,
    source_id: String,
    release_id: Uuid,
    artifact: serde_json::Value,
    pool_id: String,
    provider: String,
    expires_at: DateTime<Utc>,
}

async fn standby_candidate(
    connection: &mut PgConnection,
    agent: RuntimeAgent,
    providers: &[&str],
    now: DateTime<Utc>,
) -> DomainResult<Option<Standby>> {
    sqlx::query_as(
        "SELECT c.id AS challenge_id,g.source_id,r.id AS release_id,r.artifact,
                policy.id AS pool_id,policy.provider,
                LEAST(e.ends_at,(r.artifact->>'retires_at')::timestamptz,(c.visibility->>'visible_until')::timestamptz,
                      '9999-12-31 00:00 UTC'::timestamptz) AS expires_at
         FROM events e JOIN challenge_git_imports g ON g.event_id = e.id
         JOIN challenges c ON c.id = g.challenge_id
         JOIN managed_challenge_releases r ON r.event_id = e.id AND r.challenge_source_id = g.source_id
         JOIN runtime_release_pools policy ON policy.release_id = r.id AND policy.provider = r.artifact->>'provider'
         LEFT JOIN runtime_pool_occupancy usage ON usage.event_id = e.id AND usage.pool_id = policy.id
         WHERE e.id = $1 AND e.state IN ('scheduled','live') AND c.state IN ('scheduled','published')
           AND r.artifact->>'delivery' = 'on_demand' AND policy.provider = ANY($2) AND policy.enabled
           AND (c.kind->>'type' <> 'dynamic_instance' OR c.kind->>'template' = g.source_id)
           AND COALESCE(usage.queued, 0) = 0
           AND COALESCE(usage.reserved, 0) < policy.max_active
           AND COALESCE(usage.warm_ready + usage.warm_starting, 0) < policy.warm_capacity
           AND GREATEST(e.starts_at,(r.artifact->>'opens_at')::timestamptz,(c.visibility->>'visible_from')::timestamptz,$3)
               <= $3 + interval '5 minutes'
           AND GREATEST(e.starts_at,(r.artifact->>'opens_at')::timestamptz,(c.visibility->>'visible_from')::timestamptz,$3)
               < LEAST(e.ends_at,(r.artifact->>'retires_at')::timestamptz,(c.visibility->>'visible_until')::timestamptz,'infinity'::timestamptz)
           AND NOT EXISTS (SELECT 1 FROM managed_challenge_releases successor
               WHERE successor.event_id = e.id AND successor.challenge_source_id = g.source_id AND successor.previous_id = r.id)
           AND NOT EXISTS (SELECT 1 FROM instances failed WHERE failed.event_id = e.id AND failed.pool_id = policy.id
               AND failed.release_id = r.id AND failed.runtime_warm AND failed.runtime_failure IS NOT NULL
               AND failed.updated_at > $3 - interval '30 seconds')
         ORDER BY (SELECT count(*) FROM instances ready WHERE ready.event_id = e.id AND ready.pool_id = policy.id
                 AND ready.release_id = r.id AND ready.runtime_warm AND ready.state IN ('provisioning','ready')),
            (SELECT max(used.created_at) FROM instances used WHERE used.event_id = e.id AND used.pool_id = policy.id
                 AND used.challenge_id = c.id AND used.release_id IS NOT NULL AND NOT used.runtime_warm) DESC NULLS LAST,
            policy.id, c.id LIMIT 1",
    ).bind(agent.event.0).bind(providers).bind(now).fetch_optional(connection).await.map_err(unavailable)
}

/// Reserve a slot directly for an idle agent. Player work is selected first.
pub(super) async fn claim_idle(
    tx: &mut Transaction<'_, Postgres>,
    agent: RuntimeAgent,
    providers: &[&str],
    token: Uuid,
    now: DateTime<Utc>,
) -> DomainResult<Option<RuntimeWork>> {
    let Some(candidate) = standby_candidate(tx, agent, providers, now).await? else {
        return Ok(None);
    };
    let id = Uuid::now_v7();
    let instance = sqlx::query_as::<_, RuntimeInstance>(
        "INSERT INTO instances (id,event_id,challenge_id,orchestrator,template,state,
            idempotency_key,expires_at,created_at,updated_at,release_id,pool_id,runtime_warm,
            runtime_agent_id,runtime_claim_token,runtime_claim_until)
         VALUES ($1,$2,$3,$4,$5,'provisioning',$1,$6,$7,$7,$8,$9,true,$10,$11,$7 + interval '10 minutes')
         RETURNING id,challenge_id,release_id,pool_id,state,runtime_failure AS failure,connection,expires_at,shared",
    ).bind(id).bind(agent.event.0).bind(candidate.challenge_id).bind(candidate.provider).bind(candidate.source_id)
        .bind(candidate.expires_at).bind(now).bind(candidate.release_id).bind(&candidate.pool_id).bind(agent.id).bind(token)
        .fetch_one(&mut **tx).await.map_err(unavailable)?;
    record_change(
        tx,
        agent.organization,
        agent.event,
        agent.user,
        &instance,
        now,
    )
    .await?;
    Ok(Some(RuntimeWork {
        id,
        pool_id: instance.pool_id,
        state: instance.state,
        artifact: candidate.artifact,
        expires_at: instance.expires_at,
        shared: false,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        MIGRATOR,
        auth::AuthRepository,
        releases::{PublishRelease, ReleaseRepository},
    };
    use chrono::Duration;
    use kitsune_core::{
        DomainError,
        identity::{ChallengeId, EventId, OrganizationId, UserId},
        instances::{RuntimeAutoscaleBounds, RuntimePoolLimits},
    };
    use secrecy::SecretString;
    use serde_json::json;
    use sqlx::PgPool;

    #[sqlx::test(migrator = "MIGRATOR")]
    async fn assigns_standbys_once_and_reclaims_capacity_for_another_challenge(pool: PgPool) {
        let organization = OrganizationId(Uuid::now_v7());
        let user = UserId(Uuid::now_v7());
        let event = EventId(Uuid::now_v7());
        let first = ChallengeId(Uuid::now_v7());
        let second = ChallengeId(Uuid::now_v7());
        AuthRepository::new(pool.clone())
            .create_first_admin(
                organization,
                "Warm capacity",
                "warm-capacity",
                user,
                "operator@example.test",
                "Operator",
                "test",
                Utc::now(),
            )
            .await
            .unwrap();
        sqlx::query("INSERT INTO events (id,organization_id,name,slug,state,participation,modes,created_at,updated_at)
              VALUES ($1,$2,'Warm capacity','warm-capacity','live','individual',ARRAY['jeopardy'],now(),now())")
            .bind(event.0).bind(organization.0).execute(&pool).await.unwrap();
        sqlx::query(
            "INSERT INTO event_participants (event_id,user_id,registered_at) VALUES ($1,$2,now())",
        )
        .bind(event.0)
        .bind(user.0)
        .execute(&pool)
        .await
        .unwrap();
        let mut releases = Vec::new();
        for (challenge, source_id) in [(first, "relay"), (second, "workbench")] {
            let kind = if challenge == first {
                json!({"type":"dynamic_instance","template":source_id})
            } else {
                json!({"type":"static_flag"})
            };
            sqlx::query("INSERT INTO challenges (id,event_id,name,category,description,kind,state,scoring,visibility,created_at,updated_at)
                VALUES ($1,$2,$3,'Operations','',$4,'published','{\"kind\":\"static\",\"points\":100}',
                  '{\"division_ids\":[],\"prerequisites\":[]}',now(),now())")
                .bind(challenge.0).bind(event.0).bind(source_id).bind(kind)
                .execute(&pool).await.unwrap();
            let commit = "a".repeat(40);
            sqlx::query("INSERT INTO challenge_git_imports (event_id,source_id,challenge_id,source_commit,manifest_path)
                      VALUES ($1,$2,$3,$4,'challenge.yml')")
                .bind(event.0).bind(source_id).bind(challenge.0).bind(&commit).execute(&pool).await.unwrap();
            let artifact = json!({"provider":"docker", "delivery":"on_demand", "service":"gateway", "port":8080,
                "pools":[{"id":"runner","provider":"docker","enabled":true,"max_active":1,"max_queued":0,
                    "warm_capacity":u8::from(challenge==first)}]});
            releases.push(
                ReleaseRepository::new(&pool)
                    .publish(PublishRelease {
                        organization,
                        event,
                        actor: user,
                        challenge: source_id,
                        source_commit: &commit,
                        artifact_sha256: &"b".repeat(64),
                        artifact: &artifact,
                        expected_previous: None,
                    })
                    .await
                    .unwrap()
                    .release
                    .id,
            );
        }
        let agent = RuntimeAgent {
            organization,
            event,
            user,
            id: Uuid::new_v4(),
        };
        let another_agent = RuntimeAgent {
            id: Uuid::new_v4(),
            ..agent
        };
        let player = |challenge| PlayerRuntime {
            organization,
            event,
            challenge,
            user,
        };
        let repo = super::super::RuntimeRepository::new(&pool);
        repo.heartbeat(agent, "docker", None, true).await.unwrap();
        assert!(repo.scaling_signals().await.unwrap().is_empty());
        let scale = RuntimeAutoscaleBounds {
            min_slots: 0,
            max_slots: 3,
        };
        let (signal, change) = repo
            .set_pool_scaling(organization, event, user, "runner", Some(scale))
            .await
            .unwrap();
        assert!(change.is_some());
        assert_eq!(signal.effective_max_slots, Some(1));
        assert_eq!(signal.recommended_slots, Some(1));
        assert_eq!(signal.warm_target, 1);
        assert_eq!(signal.provider.as_deref(), Some("docker"));
        assert!(
            repo.set_pool_scaling(organization, event, user, "runner", Some(scale))
                .await
                .unwrap()
                .1
                .is_none()
        );
        assert!(matches!(
            repo.pool_scaling(OrganizationId(Uuid::now_v7()), event, "runner")
                .await,
            Err(DomainError::NotFound)
        ));
        let lease = Uuid::new_v4();
        assert!(
            repo.claim(agent, &["docker"], lease, false)
                .await
                .unwrap()
                .is_none()
        );
        let warm = repo
            .claim(agent, &["docker"], lease, true)
            .await
            .unwrap()
            .unwrap();
        assert!(!warm.shared);
        let pools = repo
            .statistics(organization, event, first)
            .await
            .unwrap()
            .pools;
        assert_eq!(
            (
                pools[0].reserved,
                pools[0].warm_ready,
                pools[0].warm_starting
            ),
            (1, 0, 1)
        );
        assert!(
            repo.claim(another_agent, &["docker"], Uuid::new_v4(), true)
                .await
                .unwrap()
                .is_none()
        );
        let connection = json!({"relay_origin":"https://relay.example.test"});
        let flag = SecretString::from("warm-replica-fixture-flag");
        let ready = || super::super::RuntimeOutcome::Ready {
            connection: Some(&connection),
            flag: &flag,
        };
        repo.complete(agent, warm.id, lease, ready()).await.unwrap();
        assert!(repo.current(player(first)).await.unwrap().is_none());
        assert!(
            repo.relay_target_for(player(first), Some(warm.id))
                .await
                .is_err()
        );
        assert!(
            repo.inventory(organization, event, first, None)
                .await
                .unwrap()
                .instances
                .is_empty()
        );
        repo.heartbeat(agent, "docker", None, false).await.unwrap();
        let queued = repo.request(player(first)).await.unwrap().instance;
        assert_ne!(queued.id, warm.id);
        assert_eq!(queued.state, "requested");
        assert!(queued.connection.is_none());
        repo.stop(player(first), None).await.unwrap();

        repo.heartbeat(agent, "docker", None, true).await.unwrap();
        sqlx::query(
            "UPDATE runtime_agents SET last_seen_at = clock_timestamp() - interval '46 seconds'
             WHERE event_id = $1 AND id = $2",
        )
        .bind(event.0)
        .bind(agent.id)
        .execute(&pool)
        .await
        .unwrap();
        let stale = repo.request(player(first)).await.unwrap().instance;
        assert_ne!(stale.id, warm.id);
        assert_eq!(stale.state, "requested");
        repo.stop(player(first), None).await.unwrap();
        repo.heartbeat(agent, "docker", None, true).await.unwrap();

        repo.set_agent_placement(organization, event, agent.user, agent.id, false)
            .await
            .unwrap();
        let queued = repo.request(player(first)).await.unwrap().instance;
        assert_ne!(queued.id, warm.id);
        assert_eq!(queued.state, "requested");
        repo.stop(player(first), None).await.unwrap();
        repo.set_agent_placement(organization, event, agent.user, agent.id, true)
            .await
            .unwrap();

        let (one, two) = tokio::join!(repo.request(player(first)), repo.request(player(first)));
        for result in [one, two] {
            let instance = result.unwrap().instance;
            assert_eq!(instance.id, warm.id);
            assert_eq!(instance.release_id, releases[0]);
            assert_eq!(instance.state, "ready");
            assert!(instance.expires_at <= Utc::now() + Duration::hours(1));
        }
        assert_eq!(
            repo.relay_target(player(first)).await.unwrap().instance,
            warm.id
        );
        assert!(
            repo.claim(agent, &["docker"], Uuid::new_v4(), true)
                .await
                .unwrap()
                .is_none()
        );
        repo.stop(player(first), None).await.unwrap();
        let cleanup = Uuid::new_v4();
        assert_eq!(
            repo.claim(agent, &["docker"], cleanup, true)
                .await
                .unwrap()
                .unwrap()
                .id,
            warm.id
        );
        repo.complete(
            agent,
            warm.id,
            cleanup,
            super::super::RuntimeOutcome::Cleaned,
        )
        .await
        .unwrap();

        let lease = Uuid::new_v4();
        let standby = repo
            .claim(agent, &["docker"], lease, true)
            .await
            .unwrap()
            .unwrap();
        repo.complete(agent, standby.id, lease, ready())
            .await
            .unwrap();
        repo.set_agent_placement(organization, event, user, agent.id, false)
            .await
            .unwrap();
        let cleanup = Uuid::new_v4();
        let work = repo
            .claim(agent, &["docker"], cleanup, true)
            .await
            .unwrap()
            .unwrap();
        assert_eq!((work.id, work.state.as_str()), (standby.id, "stopping"));
        repo.complete(
            agent,
            work.id,
            cleanup,
            super::super::RuntimeOutcome::Cleaned,
        )
        .await
        .unwrap();
        assert!(
            repo.claim(agent, &["docker"], Uuid::new_v4(), true)
                .await
                .unwrap()
                .is_none()
        );
        repo.set_agent_placement(organization, event, user, agent.id, true)
            .await
            .unwrap();

        let refill = Uuid::new_v4();
        let spare = repo
            .claim(agent, &["docker"], refill, true)
            .await
            .unwrap()
            .unwrap();
        assert_ne!(spare.id, warm.id);
        repo.complete(
            agent,
            spare.id,
            refill,
            super::super::RuntimeOutcome::Ready {
                connection: Some(&connection),
                flag: &flag,
            },
        )
        .await
        .unwrap();
        let demand = repo.request(player(second)).await.unwrap().instance;
        assert_eq!(demand.release_id, releases[1]);
        assert_eq!(demand.state, "requested");
        let points = repo.scaling_signals().await.unwrap();
        assert_eq!(points.len(), 1);
        assert_eq!(
            (
                points[0].reserved,
                points[0].queued,
                points[0].recommended_slots
            ),
            (1, 1, Some(1))
        );
        let pause = RuntimePoolLimits {
            max_active: 0,
            max_queued: 0,
            warm_capacity: Some(0),
        };
        repo.set_pool_limits(organization, event, user, "runner", Some(pause))
            .await
            .unwrap();
        let signal = repo
            .pool_scaling(organization, event, "runner")
            .await
            .unwrap();
        assert_eq!(signal.state, super::super::PoolScalingState::AboveCeiling);
        assert_eq!(signal.recommended_slots, None);
        repo.set_pool_limits(organization, event, user, "runner", None)
            .await
            .unwrap();
        assert!(matches!(
            repo.request(player(first)).await,
            Err(DomainError::LimitExceeded(_))
        ));
        assert!(
            repo.claim(another_agent, &["docker"], Uuid::new_v4(), true)
                .await
                .unwrap()
                .is_none()
        );
        let cleanup = Uuid::new_v4();
        let reclaim = repo
            .claim(agent, &["docker"], cleanup, true)
            .await
            .unwrap()
            .unwrap();
        assert_eq!((reclaim.id, reclaim.state.as_str()), (spare.id, "stopping"));
        repo.complete(
            agent,
            reclaim.id,
            cleanup,
            super::super::RuntimeOutcome::Cleaned,
        )
        .await
        .unwrap();
        assert_eq!(
            repo.claim(another_agent, &["docker"], Uuid::new_v4(), true)
                .await
                .unwrap()
                .unwrap()
                .id,
            demand.id
        );

        repo.stop(player(second), None).await.unwrap();
        let cleanup = Uuid::new_v4();
        let work = repo
            .claim(another_agent, &["docker"], cleanup, true)
            .await
            .unwrap()
            .unwrap();
        assert_eq!((work.id, work.state.as_str()), (demand.id, "stopping"));
        repo.complete(
            another_agent,
            work.id,
            cleanup,
            super::super::RuntimeOutcome::Cleaned,
        )
        .await
        .unwrap();
        let pending = Uuid::new_v4();
        let startup = repo
            .claim(agent, &["docker"], pending, true)
            .await
            .unwrap()
            .unwrap();
        let adopted = repo.request(player(first)).await.unwrap().instance;
        assert_eq!(
            (adopted.id, adopted.state.as_str()),
            (startup.id, "provisioning")
        );
        repo.complete(
            agent,
            startup.id,
            pending,
            super::super::RuntimeOutcome::Ready {
                connection: Some(&connection),
                flag: &flag,
            },
        )
        .await
        .unwrap();
        let disabled = RuntimePoolLimits {
            max_active: 1,
            max_queued: 0,
            warm_capacity: Some(0),
        };
        repo.set_pool_limits(organization, event, user, "runner", Some(disabled))
            .await
            .unwrap();
        assert!(
            repo.claim(agent, &["docker"], Uuid::new_v4(), true)
                .await
                .unwrap()
                .is_none()
        );
        assert_eq!(
            repo.relay_target(player(first)).await.unwrap().instance,
            startup.id
        );

        let invalid = RuntimePoolLimits {
            max_active: 1,
            max_queued: 0,
            warm_capacity: Some(2),
        };
        assert!(matches!(
            repo.set_pool_limits(organization, event, user, "runner", Some(invalid))
                .await,
            Err(DomainError::Validation(_))
        ));
        let podman_artifact = json!({"provider":"podman", "delivery":"on_demand",
          "pools":[{"id":"runner","provider":"podman","enabled":true,"max_active":1,"max_queued":0}]});
        ReleaseRepository::new(&pool)
            .publish(PublishRelease {
                organization,
                event,
                actor: user,
                challenge: "workbench",
                source_commit: &"c".repeat(40),
                artifact_sha256: &"d".repeat(64),
                artifact: &podman_artifact,
                expected_previous: Some(releases[1]),
            })
            .await
            .unwrap();
        let mixed = repo
            .pool_scaling(organization, event, "runner")
            .await
            .unwrap();
        assert_eq!(mixed.state, super::super::PoolScalingState::MixedProviders);
        assert_eq!(mixed.recommended_slots, None);
        let (signal, change) = repo
            .set_pool_scaling(organization, event, user, "runner", None)
            .await
            .unwrap();
        assert!(change.is_some());
        assert_eq!(signal.state, super::super::PoolScalingState::Disabled);
        assert!(repo.scaling_signals().await.unwrap().is_empty());
    }
}
