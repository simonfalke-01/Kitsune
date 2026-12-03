//! Keep the last reported engine check for each challenge host and event.

use kitsune_core::instances::valid_runtime_agent_name;

use super::{
    DateTime, DomainError, DomainResult, EventId, OrganizationId, RuntimeAgent, RuntimeRepository,
    Utc, Uuid, unavailable,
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
    pub agents: Vec<RuntimeAgentStatus>,
    pub next_before: Option<Uuid>,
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
        let mut agents = sqlx::query_as::<_, RuntimeAgentStatus>(
            "SELECT id,provider,name,provider_reachable,last_seen_at FROM runtime_agents
             WHERE event_id = $1 AND ($2::uuid IS NULL OR id < $2) ORDER BY id DESC LIMIT $3",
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
            agents.last().map(|agent| agent.id)
        } else {
            None
        };
        Ok(RuntimeAgentPage {
            observed_at,
            agents,
            next_before,
        })
    }
}
