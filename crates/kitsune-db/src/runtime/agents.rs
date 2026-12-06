//! Keep the last reported engine check for each challenge host and event.

use kitsune_core::{
    EventEnvelope, events::DomainEvent, identity::UserId, instances::valid_runtime_agent_name,
};

use super::{
    DateTime, DomainError, DomainResult, EventId, OrganizationId, RuntimeAgent, RuntimeRepository,
    Utc, Uuid, persist_audit_event, require_event, unavailable,
};

#[derive(sqlx::FromRow)]
pub struct RuntimeAgentStatus {
    pub id: Uuid,
    pub provider: String,
    pub name: Option<String>,
    pub provider_reachable: Option<bool>,
    pub last_seen_at: Option<DateTime<Utc>>,
}

pub struct RuntimeAgentPage {
    pub observed_at: DateTime<Utc>,
    pub agents: Vec<RuntimeAgentSummary>,
    pub next_before: Option<Uuid>,
}

#[derive(sqlx::FromRow)]
pub struct RuntimeAgentSummary {
    #[sqlx(flatten)]
    pub status: RuntimeAgentStatus,
    pub accepts_placements: bool,
    pub active_assignments: i64,
}

impl RuntimeRepository<'_> {
    pub async fn heartbeat(
        &self,
        agent: RuntimeAgent,
        provider: &str,
        name: Option<&str>,
        provider_reachable: bool,
    ) -> DomainResult<()> {
        let name = name.map(str::trim);
        if name.is_some_and(|name| !valid_runtime_agent_name(name)) {
            return Err(DomainError::Validation(
                "Use an agent name of up to 64 characters without control characters.".into(),
            ));
        }
        let touched = sqlx::query(
            "INSERT INTO runtime_agents (event_id,id,provider,name,provider_reachable,last_seen_at)
             SELECT e.id,$3,$4,$5,$6,statement_timestamp() FROM events e WHERE e.id = $1 AND e.organization_id = $2
             ON CONFLICT (event_id,id) DO UPDATE SET provider = EXCLUDED.provider, name = EXCLUDED.name,
                provider_reachable = EXCLUDED.provider_reachable, last_seen_at = EXCLUDED.last_seen_at
             WHERE runtime_agents.last_seen_at <= EXCLUDED.last_seen_at",
        )
        .bind(agent.event.0).bind(agent.organization.0).bind(agent.id).bind(provider).bind(name).bind(provider_reachable)
        .execute(self.0).await.map_err(unavailable)?.rows_affected();
        if touched == 0 {
            let exists = sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM events WHERE id = $1 AND organization_id = $2)",
            )
            .bind(agent.event.0)
            .bind(agent.organization.0)
            .fetch_one(self.0)
            .await
            .map_err(unavailable)?;
            if !exists {
                return Err(DomainError::NotFound);
            }
        }
        Ok(())
    }

    pub async fn agents(
        &self,
        organization: OrganizationId,
        event: EventId,
        before: Option<Uuid>,
    ) -> DomainResult<RuntimeAgentPage> {
        const PAGE_SIZE: u16 = 50;
        let mut tx = self.0.begin().await.map_err(unavailable)?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
            .execute(&mut *tx)
            .await
            .map_err(unavailable)?;
        let observed_at = sqlx::query_scalar(
            "SELECT transaction_timestamp() FROM events WHERE id = $1 AND organization_id = $2",
        )
        .bind(event.0)
        .bind(organization.0)
        .fetch_optional(&mut *tx)
        .await
        .map_err(unavailable)?
        .ok_or(DomainError::NotFound)?;
        let mut agents = sqlx::query_as::<_, RuntimeAgentSummary>(
            "SELECT a.id,a.provider,a.name,a.provider_reachable,a.last_seen_at,a.accepts_placements,
                    (SELECT count(*) FROM instances i
                     WHERE i.event_id = a.event_id AND i.runtime_agent_id = a.id AND i.release_id IS NOT NULL
                       AND i.state IN ('provisioning','ready','unhealthy','stopping')) AS active_assignments
             FROM runtime_agents a
             WHERE a.event_id = $1 AND ($2::uuid IS NULL OR a.id < $2) ORDER BY a.id DESC LIMIT $3",
        )
        .bind(event.0)
        .bind(before)
        .bind(i64::from(PAGE_SIZE) + 1)
        .fetch_all(&mut *tx)
        .await
        .map_err(unavailable)?;
        tx.commit().await.map_err(unavailable)?;
        let next_before = if agents.len() > usize::from(PAGE_SIZE) {
            agents.pop();
            agents.last().map(|agent| agent.status.id)
        } else {
            None
        };
        Ok(RuntimeAgentPage {
            observed_at,
            agents,
            next_before,
        })
    }

    /// Change admission under the same event lock that serializes workload claims.
    pub async fn set_agent_placement(
        &self,
        organization: OrganizationId,
        event: EventId,
        operator: UserId,
        agent_id: Uuid,
        accepts_placements: bool,
    ) -> DomainResult<Option<EventEnvelope>> {
        let mut tx = self.0.begin().await.map_err(unavailable)?;
        require_event(&mut tx, organization, event).await?;
        let saved = sqlx::query_scalar::<_, bool>(
            "SELECT accepts_placements FROM runtime_agents WHERE event_id = $1 AND id = $2",
        )
        .bind(event.0)
        .bind(agent_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(unavailable)?
        .ok_or(DomainError::NotFound)?;
        if saved == accepts_placements {
            tx.commit().await.map_err(unavailable)?;
            return Ok(None);
        }
        sqlx::query(
            "UPDATE runtime_agents SET accepts_placements = $3 WHERE event_id = $1 AND id = $2",
        )
        .bind(event.0)
        .bind(agent_id)
        .bind(accepts_placements)
        .execute(&mut *tx)
        .await
        .map_err(unavailable)?;
        let change = EventEnvelope::new(
            organization,
            Some(event),
            Some(operator),
            Uuid::now_v7(),
            Utc::now(),
            DomainEvent::RuntimeAgentPlacementChanged {
                agent_id,
                accepts_placements,
            },
        );
        persist_audit_event(
            &mut tx,
            &change,
            "runtime.agent.placement.update",
            "runtime_agent",
            &agent_id.to_string(),
        )
        .await?;
        tx.commit().await.map_err(unavailable)?;
        Ok(Some(change))
    }
}
