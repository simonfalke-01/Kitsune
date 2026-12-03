//! Read one bounded infrastructure sizing signal per opted-in event pool.

use kitsune_core::instances::RuntimeAutoscaleBounds;

use super::{
    DateTime, DomainError, DomainEvent, DomainResult, EventEnvelope, EventId, OrganizationId,
    PgConnection, UserId, Utc, Uuid, persist_audit_event, pools::require_pool, require_event,
    unavailable,
};

use super::RuntimeRepository;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PoolScalingState {
    Disabled,
    MissingProvider,
    MixedProviders,
    AboveCeiling,
    Available,
}

#[derive(Debug)]
pub struct PoolScalingSnapshot {
    pub observed_at: DateTime<Utc>,
    pub event: Uuid,
    pub pool: String,
    pub provider: Option<String>,
    pub bounds: Option<RuntimeAutoscaleBounds>,
    pub reserved: i64,
    pub queued: i64,
    pub warm_target: i64,
    pub effective_max_slots: Option<i64>,
    pub recommended_slots: Option<i64>,
    pub state: PoolScalingState,
}

impl RuntimeRepository<'_> {
    pub async fn pool_scaling(
        &self,
        organization: OrganizationId,
        event: EventId,
        pool: &str,
    ) -> DomainResult<PoolScalingSnapshot> {
        let mut tx = self.0.begin().await.map_err(unavailable)?;
        require_event(&mut tx, organization, event).await?;
        require_pool(&mut tx, event, pool).await?;
        let snapshot = pool_snapshot(&mut tx, event, pool).await?;
        tx.commit().await.map_err(unavailable)?;
        Ok(snapshot)
    }

    pub async fn set_pool_scaling(
        &self,
        organization: OrganizationId,
        event: EventId,
        actor: UserId,
        pool: &str,
        bounds: Option<RuntimeAutoscaleBounds>,
    ) -> DomainResult<(PoolScalingSnapshot, Option<EventEnvelope>)> {
        if bounds.is_some_and(|bounds| bounds.max_slots == 0 || bounds.min_slots > bounds.max_slots)
        {
            return Err(DomainError::Validation(
                "Use a positive maximum and a minimum at or below it.".into(),
            ));
        }
        let mut tx = self.0.begin().await.map_err(unavailable)?;
        require_event(&mut tx, organization, event).await?;
        require_pool(&mut tx, event, pool).await?;
        let changed = match bounds {
            Some(bounds) => sqlx::query(
                "INSERT INTO runtime_pool_autoscale AS saved (event_id,pool_id,min_slots,max_slots)
                 VALUES ($1,$2,$3,$4) ON CONFLICT (event_id,pool_id) DO UPDATE
                 SET min_slots = EXCLUDED.min_slots, max_slots = EXCLUDED.max_slots
                 WHERE (saved.min_slots,saved.max_slots) IS DISTINCT FROM (EXCLUDED.min_slots,EXCLUDED.max_slots)",
            ).bind(event.0).bind(pool).bind(i64::from(bounds.min_slots)).bind(i64::from(bounds.max_slots))
                .execute(&mut *tx).await,
            None => sqlx::query("DELETE FROM runtime_pool_autoscale WHERE event_id = $1 AND pool_id = $2")
                .bind(event.0).bind(pool).execute(&mut *tx).await,
        }.map_err(unavailable)?.rows_affected() > 0;
        let change = if changed {
            let change = EventEnvelope::new(
                organization,
                Some(event),
                Some(actor),
                Uuid::now_v7(),
                Utc::now(),
                DomainEvent::RuntimePoolAutoscaleChanged {
                    pool_id: pool.to_owned(),
                    bounds,
                },
            );
            persist_audit_event(
                &mut tx,
                &change,
                "runtime.pool.autoscale.update",
                "runtime_pool",
                pool,
            )
            .await?;
            Some(change)
        } else {
            None
        };
        let snapshot = pool_snapshot(&mut tx, event, pool).await?;
        tx.commit().await.map_err(unavailable)?;
        Ok((snapshot, change))
    }

    /// Return infrastructure signals only for pools explicitly enabled by operators.
    pub async fn scaling_signals(&self) -> DomainResult<Vec<PoolScalingSnapshot>> {
        sqlx::query_as::<_, ObservedPool>(POOL_SIGNALS)
            .bind(None::<Uuid>)
            .bind(None::<String>)
            .fetch_all(self.0)
            .await
            .map_err(unavailable)?
            .into_iter()
            .map(ObservedPool::signal)
            .collect()
    }
}

async fn pool_snapshot(
    connection: &mut PgConnection,
    event: EventId,
    pool: &str,
) -> DomainResult<PoolScalingSnapshot> {
    sqlx::query_as::<_, ObservedPool>(POOL_SIGNALS)
        .bind(event.0)
        .bind(pool)
        .fetch_one(connection)
        .await
        .map_err(unavailable)?
        .signal()
}

// The ceiling covers the current and still occupied releases. Old pinned work
// can outlive a publication and still needs capacity from its original provider.
const POOL_SIGNALS: &str = "
    WITH selected AS (
        SELECT event_id,pool_id,min_slots,max_slots FROM runtime_pool_autoscale
        WHERE $1::uuid IS NULL
        UNION ALL
        SELECT $1,$2,p.min_slots,p.max_slots FROM (SELECT $1 AS event_id,$2::text AS pool_id) target
        LEFT JOIN runtime_pool_autoscale p USING (event_id,pool_id) WHERE $1 IS NOT NULL
    ), work AS (
        SELECT i.event_id,i.pool_id,i.release_id,
            COUNT(*) FILTER (WHERE i.state <> 'requested') AS reserved,
            COUNT(*) FILTER (WHERE i.state = 'requested' AND i.expires_at > statement_timestamp()) AS queued,
            COUNT(*) FILTER (WHERE i.runtime_warm AND i.state IN ('provisioning','ready')) AS standby
        FROM instances i JOIN selected s ON s.event_id = i.event_id AND s.pool_id = i.pool_id
        WHERE i.release_id IS NOT NULL AND i.state IN ('requested','provisioning','ready','unhealthy','stopping')
        GROUP BY i.event_id,i.pool_id,i.release_id
    ), occupancy AS (
        SELECT event_id,pool_id,SUM(reserved)::bigint AS reserved,SUM(queued)::bigint AS queued,SUM(standby)::bigint AS standby
        FROM work GROUP BY event_id,pool_id
    ), policies AS (
        SELECT p.event_id,p.id AS pool_id,array_agg(DISTINCT p.provider) AS providers,
            MIN(p.max_active) AS max_active,
            MAX(p.warm_capacity) FILTER (WHERE r.artifact->>'delivery' = 'on_demand'
                AND successor.id IS NULL
                AND (c.kind->>'type' <> 'dynamic_instance' OR c.kind->>'template' = g.source_id)
                AND c.state IN ('published','scheduled') AND e.state IN ('live','scheduled')
                AND GREATEST(e.starts_at,(c.visibility->>'visible_from')::timestamptz,
                    (r.artifact->>'opens_at')::timestamptz,statement_timestamp()) <= statement_timestamp() + interval '5 minutes'
                AND GREATEST(e.starts_at,(c.visibility->>'visible_from')::timestamptz,
                    (r.artifact->>'opens_at')::timestamptz,statement_timestamp())
                    < LEAST(e.ends_at,(c.visibility->>'visible_until')::timestamptz,
                            (r.artifact->>'retires_at')::timestamptz,'infinity'::timestamptz)) AS warm_target
        FROM selected s JOIN runtime_release_pools p ON p.event_id = s.event_id AND p.id = s.pool_id
        JOIN managed_challenge_releases r ON r.id = p.release_id AND r.artifact->>'provider' = p.provider
        LEFT JOIN managed_challenge_releases successor ON successor.event_id = r.event_id
            AND successor.challenge_source_id = r.challenge_source_id AND successor.previous_id = r.id
        JOIN events e ON e.id = p.event_id
        LEFT JOIN challenge_git_imports g ON g.event_id = r.event_id AND g.source_id = r.challenge_source_id
        LEFT JOIN challenges c ON c.id = g.challenge_id
        LEFT JOIN work w ON w.event_id = p.event_id AND w.pool_id = p.id AND w.release_id = p.release_id
        WHERE p.provider IN ('docker','podman','kubernetes','nomad') AND p.enabled
          AND (w.reserved > 0 OR w.queued > 0 OR successor.id IS NULL)
        GROUP BY p.event_id,p.id
    )
    SELECT statement_timestamp() AS observed_at,s.event_id,s.pool_id,s.min_slots,s.max_slots,
        COALESCE(p.providers,ARRAY[]::text[]) AS providers,p.max_active,
        COALESCE(o.reserved,0) AS reserved,COALESCE(o.queued,0) AS queued,
        COALESCE(o.standby,0) AS standby,COALESCE(p.warm_target,0) AS warm_target,
        (e.state IN ('ended','archived') OR COALESCE(e.ends_at <= statement_timestamp(),false)) AS finished,
        (e.state IN ('live','scheduled') AND COALESCE(e.ends_at > statement_timestamp(),true)) AS scheduling
    FROM selected s JOIN events e ON e.id = s.event_id
    LEFT JOIN policies p USING (event_id,pool_id)
    LEFT JOIN occupancy o USING (event_id,pool_id)
    ORDER BY s.event_id,s.pool_id";

#[derive(sqlx::FromRow)]
struct ObservedPool {
    observed_at: DateTime<Utc>,
    event_id: Uuid,
    pool_id: String,
    min_slots: Option<i64>,
    max_slots: Option<i64>,
    providers: Vec<String>,
    max_active: Option<i64>,
    reserved: i64,
    queued: i64,
    standby: i64,
    warm_target: i64,
    finished: bool,
    scheduling: bool,
}

impl ObservedPool {
    fn signal(self) -> DomainResult<PoolScalingSnapshot> {
        let bounds = self
            .min_slots
            .zip(self.max_slots)
            .map(|(min_slots, max_slots)| {
                Ok(RuntimeAutoscaleBounds {
                    min_slots: u32::try_from(min_slots).map_err(unavailable)?,
                    max_slots: u32::try_from(max_slots).map_err(unavailable)?,
                })
            })
            .transpose()?;
        let provider = match self.providers.as_slice() {
            [only] => Some(only.clone()),
            _ => None,
        };
        let effective_max_slots = bounds
            .zip(self.max_active)
            .map(|(bounds, cap)| cap.min(i64::from(bounds.max_slots)));
        let (state, recommended_slots) =
            match (bounds, effective_max_slots, self.providers.as_slice()) {
                (None, _, _) => (PoolScalingState::Disabled, None),
                (Some(_), _, [_, _, ..]) => (PoolScalingState::MixedProviders, None),
                (Some(_), Some(ceiling), [_]) if self.reserved > ceiling => {
                    (PoolScalingState::AboveCeiling, None)
                }
                (Some(bounds), Some(ceiling), [_]) => {
                    let minimum = if self.finished {
                        0
                    } else {
                        i64::from(bounds.min_slots)
                    };
                    let demand = if self.scheduling {
                        self.reserved - self.standby + self.queued + self.warm_target
                    } else {
                        0
                    };
                    let target = self.reserved.max(minimum).max(demand).min(ceiling);
                    (PoolScalingState::Available, Some(target))
                }
                _ => (PoolScalingState::MissingProvider, None),
            };
        Ok(PoolScalingSnapshot {
            observed_at: self.observed_at,
            event: self.event_id,
            pool: self.pool_id,
            provider,
            bounds,
            reserved: self.reserved,
            queued: self.queued,
            warm_target: self.warm_target,
            effective_max_slots,
            recommended_slots,
            state,
        })
    }
}
