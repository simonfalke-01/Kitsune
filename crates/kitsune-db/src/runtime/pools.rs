//! Live pool ceilings and admission against the immutable release policy.

use super::{
    DomainError, DomainEvent, DomainResult, EventEnvelope, EventId, OrganizationId, PgConnection,
    Provider, RuntimePool, RuntimePoolLimits, RuntimePoolStatistics, RuntimeRepository, UserId,
    Utc, Uuid, persist_audit_event, require_event, unavailable,
};

impl RuntimeRepository<'_> {
    pub async fn pool_limits(
        &self,
        organization: OrganizationId,
        event: EventId,
        pool: &str,
    ) -> DomainResult<Option<RuntimePoolLimits>> {
        let mut tx = self.0.begin().await.map_err(unavailable)?;
        require_event(&mut tx, organization, event).await?;
        require_pool(&mut tx, event, pool).await?;
        let limits = sqlx::query_as::<_, (i64, i64, Option<i64>)>(
            "SELECT max_active, max_queued, warm_capacity FROM runtime_pool_limits WHERE event_id = $1 AND pool_id = $2",
        )
        .bind(event.0)
        .bind(pool)
        .fetch_optional(&mut *tx)
        .await
        .map_err(unavailable)?;
        tx.commit().await.map_err(unavailable)?;
        limits.map(decode_limits).transpose()
    }

    pub async fn set_pool_limits(
        &self,
        organization: OrganizationId,
        event: EventId,
        operator: UserId,
        pool: &str,
        limits: Option<RuntimePoolLimits>,
    ) -> DomainResult<Option<EventEnvelope>> {
        if limits.is_some_and(|limits| {
            limits
                .warm_capacity
                .is_some_and(|warm| warm > limits.max_active)
        }) {
            return Err(DomainError::Validation(
                "Warm capacity must fit within the active slot limit.".into(),
            ));
        }
        let mut tx = self.0.begin().await.map_err(unavailable)?;
        require_event(&mut tx, organization, event).await?;
        require_pool(&mut tx, event, pool).await?;
        let changed = match limits {
            Some(limits) => {
                sqlx::query(
                    "INSERT INTO runtime_pool_limits AS saved (event_id, pool_id, max_active, max_queued, warm_capacity)
                     VALUES ($1, $2, $3, $4, $5) ON CONFLICT (event_id, pool_id) DO UPDATE
                     SET max_active = EXCLUDED.max_active, max_queued = EXCLUDED.max_queued, warm_capacity = EXCLUDED.warm_capacity
                     WHERE (saved.max_active, saved.max_queued, saved.warm_capacity)
                        IS DISTINCT FROM (EXCLUDED.max_active, EXCLUDED.max_queued, EXCLUDED.warm_capacity)",
                )
                .bind(event.0)
                .bind(pool)
                .bind(i64::from(limits.max_active))
                .bind(i64::from(limits.max_queued))
                .bind(limits.warm_capacity.map(i64::from))
                .execute(&mut *tx)
                .await
            }
            None => {
                sqlx::query("DELETE FROM runtime_pool_limits WHERE event_id = $1 AND pool_id = $2")
                    .bind(event.0)
                    .bind(pool)
                    .execute(&mut *tx)
                    .await
            }
        }
        .map_err(unavailable)?
        .rows_affected()
            != 0;
        let change = if changed {
            let change = EventEnvelope::new(
                organization,
                Some(event),
                Some(operator),
                Uuid::now_v7(),
                Utc::now(),
                DomainEvent::RuntimePoolLimitsChanged {
                    pool_id: pool.to_owned(),
                    limits,
                },
            );
            persist_audit_event(
                &mut tx,
                &change,
                "runtime.pool.limits.update",
                "runtime_pool",
                pool,
            )
            .await?;
            Some(change)
        } else {
            None
        };
        tx.commit().await.map_err(unavailable)?;
        Ok(change)
    }
}

pub(super) async fn require_pool(
    connection: &mut PgConnection,
    event: EventId,
    pool: &str,
) -> DomainResult<()> {
    let exists = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS (SELECT 1 FROM runtime_pool_limits WHERE event_id = $1 AND pool_id = $2)
            OR EXISTS (SELECT 1 FROM runtime_pool_autoscale WHERE event_id = $1 AND pool_id = $2)
            OR EXISTS (SELECT 1 FROM instances WHERE event_id = $1 AND pool_id = $2 AND release_id IS NOT NULL
                AND state IN ('requested','provisioning','ready','unhealthy','stopping'))
            OR EXISTS (SELECT 1 FROM managed_challenge_releases r
            WHERE r.event_id = $1 AND (r.artifact->'pools') @> jsonb_build_array(jsonb_build_object('id', $2::text))
              AND NOT EXISTS (SELECT 1 FROM managed_challenge_releases successor
                    WHERE successor.event_id = r.event_id AND successor.challenge_source_id = r.challenge_source_id
                      AND successor.previous_id = r.id))",
    )
    .bind(event.0)
    .bind(pool)
    .fetch_one(connection)
    .await
    .map_err(unavailable)?;
    if !exists {
        return Err(DomainError::NotFound);
    }
    Ok(())
}

fn decode_limits(
    (active, queued, warm): (i64, i64, Option<i64>),
) -> DomainResult<RuntimePoolLimits> {
    Ok(RuntimePoolLimits {
        max_active: u32::try_from(active).map_err(unavailable)?,
        max_queued: u32::try_from(queued).map_err(unavailable)?,
        warm_capacity: warm.map(u32::try_from).transpose().map_err(unavailable)?,
    })
}

pub(super) async fn choose_pool(
    connection: &mut PgConnection,
    event: EventId,
    release: Uuid,
    provider: Provider,
) -> DomainResult<String> {
    statistics(connection, event, release, provider)
        .await?
        .into_iter()
        .filter(|entry| entry.accepts_requests)
        .min_by(|left, right| {
            let left_occupied = left.reserved + left.queued;
            let right_occupied = right.reserved + right.queued;
            (
                left_occupied >= i64::from(left.pool.max_active),
                left_occupied - left.warm_ready - left.warm_starting,
                &left.pool.id,
            )
                .cmp(&(
                    right_occupied >= i64::from(right.pool.max_active),
                    right_occupied - right.warm_ready - right.warm_starting,
                    &right.pool.id,
                ))
        })
        .map(|entry| entry.pool.id)
        .ok_or_else(|| {
            DomainError::LimitExceeded("All compatible runtime pools are at capacity.".into())
        })
}

#[derive(sqlx::FromRow)]
struct PoolStatus {
    id: String,
    enabled: bool,
    max_active: i64,
    max_queued: i64,
    warm_capacity: i64,
    operator_active: Option<i64>,
    operator_queued: Option<i64>,
    operator_warm: Option<i64>,
    reserved: i64,
    queued: i64,
    warm_ready: i64,
    warm_starting: i64,
}

pub(super) async fn statistics(
    connection: &mut PgConnection,
    event: EventId,
    release: Uuid,
    provider: Provider,
) -> DomainResult<Vec<RuntimePoolStatistics>> {
    let status = sqlx::query_as::<_, PoolStatus>(
        "SELECT pool.id, pool.enabled, pool.max_active, pool.max_queued, pool.warm_capacity,
             limits.max_active AS operator_active, limits.max_queued AS operator_queued, limits.warm_capacity AS operator_warm,
             COALESCE(usage.reserved, 0) AS reserved, COALESCE(usage.queued, 0) AS queued,
             COALESCE(usage.warm_ready, 0) AS warm_ready, COALESCE(usage.warm_starting, 0) AS warm_starting
         FROM runtime_release_pools pool
         LEFT JOIN runtime_pool_limits limits ON limits.event_id = $1 AND limits.pool_id = pool.id
         LEFT JOIN runtime_pool_occupancy usage ON usage.event_id = $1 AND usage.pool_id = pool.id
         WHERE pool.event_id = $1 AND pool.release_id = $2 AND pool.provider = $3 ORDER BY pool.id",
    )
    .bind(event.0)
    .bind(release)
    .bind(provider.as_str())
    .fetch_all(connection)
    .await
    .map_err(unavailable)?;
    status
        .into_iter()
        .map(|row| {
            let operator_limits = row
                .operator_active
                .zip(row.operator_queued)
                .map(|(active, queued)| decode_limits((active, queued, row.operator_warm)))
                .transpose()?;
            let available =
                (row.max_active - row.reserved + row.warm_ready + row.warm_starting).max(0);
            let accepts_requests = row.enabled && row.queued < available + row.max_queued;
            Ok(RuntimePoolStatistics {
                pool: RuntimePool {
                    id: row.id,
                    provider,
                    enabled: row.enabled,
                    max_active: u32::try_from(row.max_active).map_err(unavailable)?,
                    max_queued: u32::try_from(row.max_queued).map_err(unavailable)?,
                    warm_capacity: u32::try_from(row.warm_capacity).map_err(unavailable)?,
                },
                operator_limits,
                reserved: row.reserved,
                queued: row.queued,
                warm_ready: row.warm_ready,
                warm_starting: row.warm_starting,
                accepts_requests,
            })
        })
        .collect()
}
