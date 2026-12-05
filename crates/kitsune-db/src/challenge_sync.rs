//! Durable, deduplicated Git validation jobs.

use chrono::{DateTime, Utc};
use kitsune_core::{
    DomainError, DomainResult,
    identity::{EventId, OrganizationId},
};
use serde::{Deserialize, Serialize};
use sqlx::{PgPool, types::Json};
use uuid::Uuid;

use crate::unavailable;

const MAX_PENDING_PER_EVENT: i64 = 32;
pub const MAX_ATTEMPTS: i32 = 5;

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct SyncChanges {
    pub added: Vec<String>,
    pub changed: Vec<String>,
    pub removed: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct SyncReport {
    pub changes: Option<SyncChanges>,
    pub comparison_problem: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub publications: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum SyncResult {
    Validated(SyncReport),
    Failed { problem: String },
}

#[derive(sqlx::FromRow)]
pub struct SyncJob {
    pub id: Uuid,
    pub event_id: Uuid,
    pub repository_id: i64,
    pub branch: String,
    pub source_commit: String,
    pub previous_commit: Option<String>,
    pub queued_at: DateTime<Utc>,
    pub claimed_until: Option<DateTime<Utc>>,
    pub attempts: i32,
    pub finished_at: Option<DateTime<Utc>>,
    pub result: Option<Json<SyncResult>>,
}

pub struct SyncDelivery<'a> {
    pub event_id: EventId,
    pub repository_id: i64,
    pub branch: &'a str,
    pub source_commit: &'a str,
    pub previous_commit: Option<&'a str>,
}

pub struct SyncRepository<'a>(&'a PgPool);

impl<'a> SyncRepository<'a> {
    pub const fn new(pool: &'a PgPool) -> Self {
        Self(pool)
    }

    /// Deduplicate by event, source binding and commit, even after completion.
    pub async fn enqueue(&self, delivery: SyncDelivery<'_>) -> DomainResult<Uuid> {
        let mut tx = self.0.begin().await.map_err(unavailable)?;
        let event = sqlx::query_scalar::<_, Uuid>("SELECT id FROM events WHERE id = $1 FOR UPDATE")
            .bind(delivery.event_id.0)
            .fetch_optional(&mut *tx)
            .await
            .map_err(unavailable)?
            .ok_or(DomainError::NotFound)?;
        let existing = sqlx::query_scalar::<_, Uuid>(
            "SELECT id FROM challenge_git_syncs WHERE event_id = $1 AND repository_id = $2 \
             AND branch = $3 AND source_commit = $4",
        )
        .bind(event)
        .bind(delivery.repository_id)
        .bind(delivery.branch)
        .bind(delivery.source_commit)
        .fetch_optional(&mut *tx)
        .await
        .map_err(unavailable)?;
        if let Some(id) = existing {
            tx.commit().await.map_err(unavailable)?;
            return Ok(id);
        }

        let pending = sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM challenge_git_syncs WHERE event_id = $1 AND repository_id = $2 \
             AND branch = $3 AND finished_at IS NULL",
        )
        .bind(event)
        .bind(delivery.repository_id)
        .bind(delivery.branch)
        .fetch_one(&mut *tx)
        .await
        .map_err(unavailable)?;
        if pending >= MAX_PENDING_PER_EVENT {
            return Err(DomainError::LimitExceeded("pending Git validations".into()));
        }
        let id = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO challenge_git_syncs \
             (id, event_id, repository_id, branch, source_commit, previous_commit) \
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(id)
        .bind(event)
        .bind(delivery.repository_id)
        .bind(delivery.branch)
        .bind(delivery.source_commit)
        .bind(delivery.previous_commit)
        .execute(&mut *tx)
        .await
        .map_err(unavailable)?;
        tx.commit().await.map_err(unavailable)?;
        Ok(id)
    }

    /// Read the most recent 30 deliveries through their parent event's tenant.
    pub async fn recent(
        &self,
        organization: OrganizationId,
        event: EventId,
    ) -> DomainResult<Vec<SyncJob>> {
        sqlx::query_as::<_, SyncJob>(
            "SELECT sync.* FROM challenge_git_syncs sync JOIN events ON events.id = sync.event_id \
             WHERE events.organization_id = $1 AND events.id = $2 \
             ORDER BY sync.queued_at DESC, sync.id DESC LIMIT 30",
        )
        .bind(organization.0)
        .bind(event.0)
        .fetch_all(self.0)
        .await
        .map_err(unavailable)
    }

    /// Claim one eligible job across all workers. A worker exit leaves a reclaimable lease.
    pub async fn claim(
        &self,
        events: &[Uuid],
        repositories: &[i64],
        branches: &[&str],
        token: Uuid,
    ) -> DomainResult<Option<SyncJob>> {
        sqlx::query_as::<_, SyncJob>(
            "WITH candidate AS ( \
                SELECT id FROM challenge_git_syncs sync \
                JOIN unnest($1::uuid[], $2::bigint[], $3::text[]) binding(event_id, repository_id, branch) \
                    USING (event_id, repository_id, branch) \
                WHERE finished_at IS NULL AND available_at <= now() \
                AND (claimed_until IS NULL OR claimed_until <= now()) \
                ORDER BY available_at, id LIMIT 1 FOR UPDATE OF sync SKIP LOCKED \
             ) \
             UPDATE challenge_git_syncs sync SET claim_token = $4, \
                claimed_until = now() + interval '5 minutes', attempts = attempts + 1 \
             FROM candidate WHERE sync.id = candidate.id RETURNING sync.*",
        )
        .bind(events)
        .bind(repositories)
        .bind(branches)
        .bind(token)
        .fetch_optional(self.0)
        .await
        .map_err(unavailable)
    }

    /// Finish or schedule a retry only while this worker owns the live lease.
    pub async fn resolve(
        &self,
        job: Uuid,
        token: Uuid,
        result: Option<SyncResult>,
    ) -> DomainResult<()> {
        let publications = match &result {
            Some(SyncResult::Validated(report)) => report.publications.as_slice(),
            _ => &[],
        };
        let mut tx = self.0.begin().await.map_err(unavailable)?;
        let updated = sqlx::query(
            "UPDATE challenge_git_syncs SET result = $3, \
                 finished_at = CASE WHEN $3::jsonb IS NOT NULL THEN now() END, \
                 available_at = now() + (interval '15 seconds' * attempts), \
                 claim_token = NULL, claimed_until = NULL \
             WHERE id = $1 AND claim_token = $2 AND claimed_until > now()",
        )
        .bind(job)
        .bind(token)
        .bind(result.as_ref().map(Json))
        .execute(&mut *tx)
        .await
        .map_err(unavailable)?;
        if updated.rows_affected() == 0 {
            return Err(DomainError::Conflict("Git validation lease expired".into()));
        }
        if !publications.is_empty() {
            let ids = publications
                .iter()
                .map(|_| Uuid::now_v7())
                .collect::<Vec<_>>();
            sqlx::query(
                "INSERT INTO challenge_publication_jobs (id,sync_id,challenge_source_id,queued_at)
                 SELECT pending.id, sync.id, pending.challenge, sync.queued_at
                 FROM challenge_git_syncs sync
                 CROSS JOIN unnest($2::uuid[], $3::text[]) AS pending(id,challenge)
                 WHERE sync.id = $1
                 ON CONFLICT (sync_id,challenge_source_id) WHERE retry_of IS NULL DO NOTHING",
            )
            .bind(job)
            .bind(ids)
            .bind(publications)
            .execute(&mut *tx)
            .await
            .map_err(unavailable)?;
        }
        tx.commit().await.map_err(unavailable)?;
        Ok(())
    }
}
