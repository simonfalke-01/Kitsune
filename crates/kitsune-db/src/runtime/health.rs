//! Lease live gateway checks and apply health changes to assigned instances.

use std::collections::HashSet;

use kitsune_core::instances::RUNTIME_HEALTH_BATCH;

use super::{
    DomainError, DomainResult, EventEnvelope, RuntimeAgent, RuntimeInstance, RuntimeRepository,
    Utc, Uuid, Value, record_change, require_event, shared, unavailable,
};

#[derive(sqlx::FromRow)]
pub struct RuntimeHealthProbe {
    pub instance_id: Uuid,
    pub service: String,
    pub port: i32,
    pub readiness: Value,
}

impl RuntimeRepository<'_> {
    pub async fn claim_health(
        &self,
        agent: RuntimeAgent,
        provider: &str,
        lease: Uuid,
    ) -> DomainResult<Vec<RuntimeHealthProbe>> {
        let mut tx = self.0.begin().await.map_err(unavailable)?;
        require_event(&mut tx, agent.organization, agent.event).await?;
        let probes = sqlx::query_as(
            "WITH due AS (
                SELECT i.id,r.artifact FROM instances i
                JOIN managed_challenge_releases r ON r.id = i.release_id
                JOIN events e ON e.id = i.event_id
                WHERE i.event_id = $1 AND i.runtime_agent_id = $2 AND i.orchestrator = $3
                  AND i.state IN ('ready','unhealthy') AND i.expires_at > statement_timestamp()
                  AND e.state NOT IN ('ended','archived')
                  AND (e.ends_at IS NULL OR e.ends_at > statement_timestamp())
                  AND (i.runtime_health_due_at IS NULL OR i.runtime_health_due_at <= statement_timestamp())
                  AND (i.runtime_claim_until IS NULL OR i.runtime_claim_until <= statement_timestamp())
                ORDER BY i.runtime_health_due_at NULLS FIRST,i.id LIMIT $5 FOR UPDATE OF i SKIP LOCKED
            ) UPDATE instances i SET runtime_claim_token = $4,
                 runtime_health_due_at = statement_timestamp() + interval '45 seconds',
                 runtime_claim_until = statement_timestamp() + interval '45 seconds'
              FROM due WHERE i.id = due.id
              RETURNING i.id AS instance_id,due.artifact->>'service' AS service,
                  (due.artifact->>'port')::integer AS port,due.artifact->'readiness' AS readiness",
        )
        .bind(agent.event.0)
        .bind(agent.id)
        .bind(provider)
        .bind(lease)
        .bind(i64::try_from(RUNTIME_HEALTH_BATCH).expect("health batch fits in a PostgreSQL bigint"))
        .fetch_all(&mut *tx)
        .await
        .map_err(unavailable)?;
        tx.commit().await.map_err(unavailable)?;
        Ok(probes)
    }

    pub async fn report_health(
        &self,
        agent: RuntimeAgent,
        lease: Uuid,
        results: &[(Uuid, bool)],
    ) -> DomainResult<Vec<EventEnvelope>> {
        let (ids, healthy): (Vec<_>, Vec<_>) = results.iter().copied().unzip();
        if ids.is_empty()
            || ids.len() > RUNTIME_HEALTH_BATCH
            || ids.iter().collect::<HashSet<_>>().len() != ids.len()
        {
            return Err(DomainError::Validation(
                "Report one result per leased instance within the health batch limit.".into(),
            ));
        }

        let mut tx = self.0.begin().await.map_err(unavailable)?;
        require_event(&mut tx, agent.organization, agent.event).await?;
        let now = Utc::now();
        let changes = sqlx::query_as::<_, RuntimeInstance>(
            "WITH reports AS (
                SELECT i.id,i.state AS previous,r.healthy,
                    CASE WHEN r.healthy THEN 'ready'
                         WHEN i.runtime_health_missed THEN 'unhealthy' ELSE i.state END AS state
                FROM unnest($4::uuid[],$5::boolean[]) AS r(id,healthy)
                JOIN instances i ON i.id = r.id JOIN events e ON e.id = i.event_id
                WHERE i.event_id = $1 AND i.runtime_agent_id = $2 AND i.runtime_claim_token = $3
                  AND i.runtime_claim_until > $6 AND i.state IN ('ready','unhealthy') AND i.expires_at > $6
                  AND e.state NOT IN ('ended','archived') AND (e.ends_at IS NULL OR e.ends_at > $6)
            ), updated AS (
                UPDATE instances i SET state = r.state, runtime_health_missed = NOT r.healthy,
                    runtime_health_due_at = $6 + interval '15 seconds',
                    runtime_claim_token = NULL, runtime_claim_until = NULL,
                    updated_at = CASE WHEN r.state <> r.previous THEN $6 ELSE i.updated_at END
                FROM reports r WHERE i.id = r.id
                RETURNING i.id,i.challenge_id,i.release_id,i.pool_id,i.state,i.runtime_failure AS failure,
                    i.connection,i.expires_at,i.shared,r.previous
            ) SELECT id,challenge_id,release_id,pool_id,state,failure,connection,expires_at,shared
              FROM updated WHERE state <> previous",
        )
        .bind(agent.event.0)
        .bind(agent.id)
        .bind(lease)
        .bind(ids)
        .bind(healthy)
        .bind(now)
        .fetch_all(&mut *tx)
        .await
        .map_err(unavailable)?;
        let mut events = Vec::with_capacity(changes.len());
        for instance in &changes {
            events.push(
                record_change(
                    &mut tx,
                    agent.organization,
                    agent.event,
                    agent.user,
                    instance,
                    now,
                )
                .await?,
            );
        }
        if changes.iter().any(|instance| instance.state == "ready") {
            shared::cutover(&mut tx, agent, now).await?;
        }
        tx.commit().await.map_err(unavailable)?;
        Ok(events)
    }
}
