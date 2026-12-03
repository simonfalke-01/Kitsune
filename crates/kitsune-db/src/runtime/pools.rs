//! Live pool ceilings and admission against the immutable release policy.

use std::collections::HashMap;

use super::{
    DomainError, DomainEvent, DomainResult, EventEnvelope, EventId, OrganizationId, PgConnection,
    ReleasePolicy, RuntimePoolLimits, RuntimePoolStatistics, RuntimeRepository, UserId, Utc, Uuid,
    persist_audit_event, require_event, unavailable,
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
        let limits = sqlx::query_as::<_, (i64, i64)>(
            "SELECT max_active, max_queued FROM runtime_pool_limits WHERE event_id = $1 AND pool_id = $2",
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
        let mut tx = self.0.begin().await.map_err(unavailable)?;
        require_event(&mut tx, organization, event).await?;
        require_pool(&mut tx, event, pool).await?;
        let changed = match limits {
            Some(limits) => {
                sqlx::query(
                    "INSERT INTO runtime_pool_limits AS saved (event_id, pool_id, max_active, max_queued)
                     VALUES ($1, $2, $3, $4) ON CONFLICT (event_id, pool_id) DO UPDATE
                     SET max_active = EXCLUDED.max_active, max_queued = EXCLUDED.max_queued
                     WHERE (saved.max_active, saved.max_queued)
                        IS DISTINCT FROM (EXCLUDED.max_active, EXCLUDED.max_queued)",
                )
                .bind(event.0)
                .bind(pool)
                .bind(i64::from(limits.max_active))
                .bind(i64::from(limits.max_queued))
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

async fn require_pool(
    connection: &mut PgConnection,
    event: EventId,
    pool: &str,
) -> DomainResult<()> {
    let exists = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS (SELECT 1 FROM runtime_pool_limits WHERE event_id = $1 AND pool_id = $2)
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

fn decode_limits((active, queued): (i64, i64)) -> DomainResult<RuntimePoolLimits> {
    Ok(RuntimePoolLimits {
        max_active: u32::try_from(active).map_err(unavailable)?,
        max_queued: u32::try_from(queued).map_err(unavailable)?,
    })
}

pub(super) async fn choose_pool(
    connection: &mut PgConnection,
    event: EventId,
    policy: &ReleasePolicy,
) -> DomainResult<String> {
    statistics(connection, event, policy)
        .await?
        .into_iter()
        .filter(|entry| entry.accepts_requests)
        .min_by(|left, right| {
            let left_occupied = left.reserved + left.queued;
            let right_occupied = right.reserved + right.queued;
            (
                left_occupied >= i64::from(left.pool.max_active),
                left_occupied,
                &left.pool.id,
            )
                .cmp(&(
                    right_occupied >= i64::from(right.pool.max_active),
                    right_occupied,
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
    max_active: Option<i64>,
    max_queued: Option<i64>,
    reserved: i64,
    queued: i64,
}

pub(super) async fn statistics(
    connection: &mut PgConnection,
    event: EventId,
    policy: &ReleasePolicy,
) -> DomainResult<Vec<RuntimePoolStatistics>> {
    let compatible = policy
        .pools
        .iter()
        .filter(|pool| pool.provider == policy.provider);
    let ids = compatible
        .clone()
        .map(|pool| pool.id.as_str())
        .collect::<Vec<_>>();
    let status = sqlx::query_as::<_, PoolStatus>(
        "SELECT pool.id, limits.max_active, limits.max_queued,
             count(*) FILTER (WHERE i.state <> 'requested') AS reserved,
             count(*) FILTER (WHERE i.state = 'requested') AS queued
         FROM unnest($2::text[]) pool(id)
         LEFT JOIN runtime_pool_limits limits ON limits.event_id = $1 AND limits.pool_id = pool.id
         LEFT JOIN instances i ON i.event_id = $1 AND i.pool_id = pool.id AND i.release_id IS NOT NULL
             AND i.state IN ('requested','provisioning','ready','unhealthy','stopping')
         GROUP BY pool.id, limits.max_active, limits.max_queued",
    )
    .bind(event.0)
    .bind(ids)
    .fetch_all(connection)
    .await
    .map_err(unavailable)?;
    let mut status: HashMap<_, _> = status
        .into_iter()
        .map(|row| (row.id.clone(), row))
        .collect();
    compatible
        .map(|pool| {
            let mut pool = pool.clone();
            let row = status
                .remove(&pool.id)
                .ok_or_else(|| DomainError::Unavailable("Pool occupancy is unavailable.".into()))?;
            let operator_limits = row
                .max_active
                .zip(row.max_queued)
                .map(decode_limits)
                .transpose()?;
            if let Some(limits) = operator_limits {
                pool.max_active = pool.max_active.min(limits.max_active);
                pool.max_queued = pool.max_queued.min(limits.max_queued);
                pool.warm_capacity = pool.warm_capacity.min(pool.max_active);
            }
            let available = (i64::from(pool.max_active) - row.reserved).max(0);
            let accepts_requests =
                pool.enabled && row.queued < available + i64::from(pool.max_queued);
            Ok(RuntimePoolStatistics {
                pool,
                operator_limits,
                reserved: row.reserved,
                queued: row.queued,
                accepts_requests,
            })
        })
        .collect()
}
