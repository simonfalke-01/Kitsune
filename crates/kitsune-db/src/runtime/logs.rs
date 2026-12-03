//! Short-lived requests for the assigned runtime agent to capture workload logs.

use super::{RuntimeAgent, RuntimeRepository, require_event, unavailable};
use kitsune_core::{
    DomainError, DomainResult,
    identity::{ChallengeId, EventId, OrganizationId, UserId},
};
use uuid::Uuid;

#[derive(sqlx::FromRow)]
pub struct RuntimeLogClaim {
    pub id: Uuid,
    pub instance_id: Uuid,
}

#[derive(sqlx::FromRow)]
pub struct RuntimeLogResult {
    pub output: Option<String>,
    pub truncated: bool,
}

impl RuntimeRepository<'_> {
    /// Queue one bounded capture and record the access request without logging its contents.
    pub async fn request_logs(
        &self,
        organization: OrganizationId,
        event: EventId,
        challenge: ChallengeId,
        operator: UserId,
        instance: Uuid,
    ) -> DomainResult<Uuid> {
        let mut tx = self.0.begin().await.map_err(unavailable)?;
        require_event(&mut tx, organization, event).await?;
        let eligible: bool = sqlx::query_scalar(
            "SELECT runtime_agent_id IS NOT NULL AND state IN ('provisioning','ready','unhealthy','stopping')
             FROM instances WHERE event_id = $1 AND challenge_id = $2 AND id = $3 AND release_id IS NOT NULL",
        )
        .bind(event.0).bind(challenge.0).bind(instance)
        .fetch_optional(&mut *tx).await.map_err(unavailable)?.ok_or(DomainError::NotFound)?;
        if !eligible {
            return Err(DomainError::Conflict(
                "Logs are available while a workload is assigned and its resources exist.".into(),
            ));
        }
        sqlx::query("DELETE FROM runtime_log_requests WHERE expires_at <= clock_timestamp()")
            .execute(&mut *tx)
            .await
            .map_err(unavailable)?;
        let id = Uuid::now_v7();
        sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO runtime_log_requests (id,instance_id,expires_at)
             SELECT $1,$2,clock_timestamp() + interval '25 seconds'
             WHERE (SELECT count(*) FROM runtime_log_requests r JOIN instances i ON i.id = r.instance_id
                    WHERE i.event_id = $3) < 16
             ON CONFLICT (instance_id) DO NOTHING RETURNING id",
        )
        .bind(id).bind(instance).bind(event.0)
        .fetch_optional(&mut *tx).await.map_err(unavailable)?
        .ok_or_else(|| DomainError::Conflict("Log capture is busy. Try again shortly.".into()))?;
        sqlx::query(
            "INSERT INTO audit_log (id,organization_id,event_id,actor_id,action,resource_type,resource_id,correlation_id,occurred_at)
             VALUES ($1,$2,$3,$4,'instance.logs_requested','instance',$5,$6,clock_timestamp())",
        )
        .bind(Uuid::now_v7()).bind(organization.0).bind(event.0).bind(operator.0)
        .bind(instance.to_string()).bind(id).execute(&mut *tx).await.map_err(unavailable)?;
        tx.commit().await.map_err(unavailable)?;
        Ok(id)
    }

    /// Consume a completed response. Its output is removed in the same operation.
    pub async fn take_logs(&self, id: Uuid) -> DomainResult<Option<RuntimeLogResult>> {
        sqlx::query_as(
            "DELETE FROM runtime_log_requests WHERE id = $1 AND completed AND expires_at > clock_timestamp()
             RETURNING output,truncated",
        )
        .bind(id).fetch_optional(self.0).await.map_err(unavailable)
    }

    /// Remove any remaining entry when the HTTP request finishes.
    pub async fn discard_logs(&self, id: Uuid) -> DomainResult<()> {
        sqlx::query("DELETE FROM runtime_log_requests WHERE id = $1")
            .bind(id)
            .execute(self.0)
            .await
            .map_err(unavailable)?;
        Ok(())
    }

    pub async fn claim_logs(
        &self,
        agent: RuntimeAgent,
        provider: &str,
        lease: Uuid,
    ) -> DomainResult<Option<RuntimeLogClaim>> {
        sqlx::query_as(
            "WITH expired AS (DELETE FROM runtime_log_requests WHERE expires_at <= statement_timestamp()),
             candidate AS (
                SELECT r.id FROM runtime_log_requests r
                JOIN instances i ON i.id = r.instance_id JOIN events e ON e.id = i.event_id
                WHERE e.id = $1 AND e.organization_id = $2 AND i.runtime_agent_id = $3 AND i.orchestrator = $4
                  AND i.state IN ('provisioning','ready','unhealthy','stopping')
                  AND NOT r.completed AND r.expires_at > statement_timestamp()
                  AND (r.lease_until IS NULL OR r.lease_until <= statement_timestamp())
                ORDER BY r.id LIMIT 1 FOR UPDATE OF r SKIP LOCKED
             )
             UPDATE runtime_log_requests r SET lease = $5, lease_until = clock_timestamp() + interval '9 seconds'
             FROM candidate WHERE r.id = candidate.id RETURNING r.id,r.instance_id",
        ).bind(agent.event.0).bind(agent.organization.0).bind(agent.id).bind(provider).bind(lease)
            .fetch_optional(self.0).await.map_err(unavailable)
    }

    pub async fn complete_logs(
        &self,
        agent: RuntimeAgent,
        id: Uuid,
        instance: Uuid,
        lease: Uuid,
        output: Option<&str>,
        truncated: bool,
    ) -> DomainResult<()> {
        let updated = sqlx::query(
            "UPDATE runtime_log_requests r SET completed = true, output = $7, truncated = $8,
                    lease = NULL, lease_until = NULL
             FROM instances i JOIN events e ON e.id = i.event_id
             WHERE i.event_id = $1 AND e.organization_id = $2 AND i.runtime_agent_id = $3
               AND r.id = $4 AND r.lease = $5 AND r.instance_id = $6 AND i.id = r.instance_id
               AND NOT r.completed AND r.lease_until > clock_timestamp() AND r.expires_at > clock_timestamp()",
        ).bind(agent.event.0).bind(agent.organization.0).bind(agent.id).bind(id).bind(lease)
            .bind(instance).bind(output).bind(truncated).execute(self.0).await.map_err(unavailable)?;
        if updated.rows_affected() == 0 {
            return Err(DomainError::Conflict(
                "The log capture request is no longer assigned.".into(),
            ));
        }
        Ok(())
    }
}
