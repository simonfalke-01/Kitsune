//! Shared managed stacks use the same reservations and agent lifecycle as private leases.

use super::{
    ReleasePolicy, RuntimeInstance, RuntimeMutation, RuntimeRepository, catalogue_source,
    choose_pool, current_release, record_change, require_event, stop_instances, unavailable,
};
use chrono::{DateTime, Utc};
use kitsune_core::{
    DomainError, DomainResult,
    identity::{ChallengeId, EventId, OrganizationId, UserId},
};
use sqlx::PgConnection;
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
             FROM instances WHERE event_id = $1 AND challenge_id = $2 AND shared
                 AND state IN ('requested','provisioning','ready','unhealthy','stopping')",
        ).bind(event.0).bind(challenge.0).fetch_optional(&mut *tx).await.map_err(unavailable)?;
        if let Some(instance) = current {
            if instance.state == "stopping" {
                return Err(DomainError::Conflict(
                    "The previous stack is still stopping.".into(),
                ));
            }
            tx.commit().await.map_err(unavailable)?;
            return Ok(RuntimeMutation {
                instance,
                event: None,
            });
        }
        let pool = choose_pool(&mut tx, event, &policy).await?;
        let instance = sqlx::query_as::<_, RuntimeInstance>(
            "INSERT INTO instances (id,event_id,challenge_id,orchestrator,template,state,
                 idempotency_key,expires_at,created_at,updated_at,release_id,pool_id,shared)
             VALUES ($1,$2,$3,$4,$5,'requested',$1,
                 LEAST(COALESCE($6,'9999-12-31 00:00 UTC'::timestamptz),(SELECT ends_at FROM events WHERE id = $2)),
                 $7,$7,$8,$9,true)
             RETURNING id,challenge_id,release_id,pool_id,state,runtime_failure AS failure,connection,expires_at",
        ).bind(Uuid::now_v7()).bind(event.0).bind(challenge.0).bind(policy.provider.as_str())
            .bind(source).bind(policy.retires_at).bind(now).bind(release.id).bind(pool)
            .fetch_one(&mut *tx).await.map_err(unavailable)?;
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
    ) -> DomainResult<Option<kitsune_core::EventEnvelope>> {
        let mut tx = self.0.begin().await.map_err(unavailable)?;
        require_event(&mut tx, organization, event).await?;
        catalogue_source(&mut tx, organization, event, challenge).await?;
        let current = sqlx::query_scalar::<_, Uuid>(
            "SELECT id FROM instances WHERE event_id = $1 AND challenge_id = $2 AND shared
                 AND state IN ('requested','provisioning','ready','unhealthy')",
        )
        .bind(event.0)
        .bind(challenge.0)
        .fetch_optional(&mut *tx)
        .await
        .map_err(unavailable)?;
        let now = Utc::now();
        let mut audit = None;
        if let Some(id) = current
            && let Some(instance) = stop_instances(&mut tx, event, Some(id), now).await?.pop()
        {
            audit =
                Some(record_change(&mut tx, organization, event, operator, &instance, now).await?);
        }
        tx.commit().await.map_err(unavailable)?;
        Ok(audit)
    }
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
        "SELECT i.id,i.challenge_id,i.release_id,i.pool_id,i.state,i.runtime_failure AS failure,
                CASE WHEN i.state = 'ready' THEN i.connection END AS connection, i.expires_at
         FROM instances i JOIN managed_challenge_releases r ON r.id = i.release_id
         WHERE i.event_id = $1 AND i.challenge_id = $2 AND i.shared AND i.expires_at > $3
           AND i.state IN ('requested','provisioning','ready','unhealthy','stopping')
           AND (r.artifact->>'opens_at' IS NULL OR (r.artifact->>'opens_at')::timestamptz <= $3)
           AND EXISTS (SELECT 1 FROM event_participants ep WHERE ep.event_id = i.event_id
               AND ep.user_id IS NOT DISTINCT FROM $4 AND ep.team_id IS NOT DISTINCT FROM $5)",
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
    use chrono::Duration;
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
        assert!(repo.stop(player).await.unwrap().is_none());
        assert!(
            repo.stop_shared(org, event, challenge, operator)
                .await
                .unwrap()
                .is_some()
        );
        assert!(
            repo.stop_shared(org, event, challenge, operator)
                .await
                .unwrap()
                .is_none()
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
                .all(|instance| instance.state == "deleted")
        );
    }
}
