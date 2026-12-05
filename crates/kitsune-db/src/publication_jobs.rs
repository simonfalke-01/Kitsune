//! Leases for host workers that preview signed Git pushes.

use chrono::{DateTime, Utc};
use kitsune_core::{
    DomainError, DomainResult,
    events::{DomainEvent, EventEnvelope},
    identity::{EventId, OrganizationId, UserId},
};
use sqlx::{Executor, PgConnection, PgPool, Postgres};
use uuid::Uuid;

use crate::{
    releases::{Publication, PublishRelease, append_release, current_release, require_event},
    resources::persist_audit_event,
    unavailable,
};

#[derive(Clone, Copy)]
pub struct Publisher {
    pub organization: OrganizationId,
    pub event: EventId,
    pub user: UserId,
}

#[derive(Clone, Copy)]
pub struct PublicationLease {
    pub job: Uuid,
    pub token: Uuid,
}

#[derive(sqlx::FromRow)]
pub struct PublicationJob {
    pub id: Uuid,
    pub challenge_source_id: String,
    pub source_commit: String,
    pub attempts: i32,
    pub retry_of: Option<Uuid>,
    pub queued_at: DateTime<Utc>,
    pub claimed_until: Option<DateTime<Utc>>,
    pub finished_at: Option<DateTime<Utc>>,
    pub release_id: Option<Uuid>,
    pub failure: Option<String>,
}

#[derive(sqlx::FromRow)]
pub struct LeasedPublication {
    pub challenge_source_id: String,
    pub source_commit: String,
    pub repository_id: i64,
    pub branch: String,
}

pub struct PublicationJobs<'a>(&'a PgPool);

impl<'a> PublicationJobs<'a> {
    pub const fn new(pool: &'a PgPool) -> Self {
        Self(pool)
    }

    /// Reclaim expired claims for the configured source.
    pub async fn claim(
        &self,
        publisher: Publisher,
        repository_id: i64,
        branch: &str,
        token: Uuid,
    ) -> DomainResult<Option<PublicationJob>> {
        let mut tx = self.0.begin().await.map_err(unavailable)?;
        require_event(&mut tx, publisher.organization, publisher.event).await?;
        sqlx::query(
            "UPDATE challenge_publication_jobs job SET
                 finished_at = now(), claim_token = NULL, claimed_by = NULL, claimed_until = NULL,
                 failure = 'interrupted'
             FROM challenge_git_syncs sync
             WHERE sync.id = job.sync_id AND sync.event_id = $1 AND job.finished_at IS NULL
                 AND (job.claimed_until IS NULL OR job.claimed_until <= clock_timestamp())
                 AND sync.repository_id = $2 AND sync.branch = $3 AND job.attempts >= 3",
        )
        .bind(publisher.event.0)
        .bind(repository_id)
        .bind(branch)
        .execute(&mut *tx)
        .await
        .map_err(unavailable)?;
        let job = sqlx::query_as::<_, PublicationJob>(
            "WITH candidate AS (
                SELECT job.id, sync.source_commit
                FROM challenge_publication_jobs job JOIN challenge_git_syncs sync ON sync.id = job.sync_id
                WHERE sync.event_id = $1 AND sync.repository_id = $2 AND sync.branch = $3
                  AND job.finished_at IS NULL
                  AND (job.claimed_until IS NULL OR job.claimed_until <= clock_timestamp())
                ORDER BY job.queued_at DESC, job.id LIMIT 1 FOR UPDATE OF job SKIP LOCKED
             )
             UPDATE challenge_publication_jobs job SET
                attempts = attempts + 1, claim_token = $4, claimed_by = $5,
                claimed_until = clock_timestamp() + interval '10 minutes'
             FROM candidate WHERE candidate.id = job.id
             RETURNING job.id, job.challenge_source_id, candidate.source_commit, job.attempts,
                       job.retry_of, job.queued_at, job.claimed_until, job.finished_at, job.release_id, job.failure",
        )
        .bind(publisher.event.0)
        .bind(repository_id)
        .bind(branch)
        .bind(token)
        .bind(publisher.user.0)
        .fetch_optional(&mut *tx)
        .await
        .map_err(unavailable)?;
        tx.commit().await.map_err(unavailable)?;
        Ok(job)
    }

    pub async fn recent(
        &self,
        organization: OrganizationId,
        event: EventId,
    ) -> DomainResult<Vec<PublicationJob>> {
        let mut tx = self.0.begin().await.map_err(unavailable)?;
        require_event(&mut tx, organization, event).await?;
        let jobs = sqlx::query_as::<_, PublicationJob>(
            "SELECT job.id, job.challenge_source_id, sync.source_commit, job.attempts,
                    job.retry_of, job.queued_at, job.claimed_until, job.finished_at, job.release_id, job.failure
             FROM challenge_publication_jobs job JOIN challenge_git_syncs sync ON sync.id = job.sync_id
             WHERE sync.event_id = $1 ORDER BY job.queued_at DESC, job.id DESC LIMIT 30",
        )
        .bind(event.0)
        .fetch_all(&mut *tx)
        .await
        .map_err(unavailable)?;
        tx.commit().await.map_err(unavailable)?;
        Ok(jobs)
    }

    pub async fn get(
        &self,
        organization: OrganizationId,
        event: EventId,
        id: Uuid,
    ) -> DomainResult<PublicationJob> {
        find_job(self.0, organization, event, id).await
    }

    /// Queue a fresh attempt for the current source without modifying the original job or release.
    pub async fn retry(
        &self,
        publisher: Publisher,
        original: Uuid,
        repository_id: i64,
        branch: &str,
        tip: &str,
    ) -> DomainResult<(PublicationJob, Option<EventEnvelope>)> {
        let mut tx = self.0.begin().await.map_err(unavailable)?;
        require_event(&mut tx, publisher.organization, publisher.event).await?;
        let job = find_job(&mut *tx, publisher.organization, publisher.event, original).await?;
        if let Some(retry) = sqlx::query_scalar::<_, Uuid>(
            "SELECT id FROM challenge_publication_jobs WHERE retry_of = $1",
        )
        .bind(original)
        .fetch_optional(&mut *tx)
        .await
        .map_err(unavailable)?
        {
            let existing =
                find_job(&mut *tx, publisher.organization, publisher.event, retry).await?;
            tx.commit().await.map_err(unavailable)?;
            return Ok((existing, None));
        }
        if !matches!(
            job.failure.as_deref(),
            Some("build_failed" | "preview_failed" | "publication_rejected" | "interrupted")
        ) {
            return Err(DomainError::Conflict(
                "Only failed publication jobs can be retried. Inspect the job and the current Git revision."
                    .into(),
            ));
        }
        if current_release(&mut tx, publisher.event, &job.challenge_source_id)
            .await?
            .is_some_and(|release| release.source_commit == job.source_commit)
        {
            return Err(DomainError::Conflict(
                "This revision has already been published.".into(),
            ));
        }
        let retry = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO challenge_publication_jobs (id,sync_id,challenge_source_id,retry_of)
             SELECT $6, parent.sync_id, parent.challenge_source_id, parent.id
             FROM challenge_publication_jobs parent
             JOIN challenge_git_syncs sync ON sync.id = parent.sync_id
             WHERE parent.id = $1 AND sync.event_id = $2 AND sync.repository_id = $3
               AND sync.branch = $4 AND sync.source_commit = $5
             RETURNING id",
        )
        .bind(original)
        .bind(publisher.event.0)
        .bind(repository_id)
        .bind(branch)
        .bind(tip)
        .bind(Uuid::now_v7())
        .fetch_optional(&mut *tx)
        .await
        .map_err(unavailable)?
        .ok_or_else(|| DomainError::Conflict(
            "The job is no longer for the current mirrored release branch tip. Refresh the mirror and inspect the current publication."
                .into(),
        ))?;
        let retry = find_job(&mut *tx, publisher.organization, publisher.event, retry).await?;
        let change = EventEnvelope::new(
            publisher.organization,
            Some(publisher.event),
            Some(publisher.user),
            retry.id,
            retry.queued_at,
            DomainEvent::PublicationRetryQueued {
                job_id: retry.id,
                retry_of: original,
            },
        );
        persist_audit_event(
            &mut tx,
            &change,
            "challenge.publication.retry",
            "challenge_publication_job",
            &retry.id.to_string(),
        )
        .await?;
        tx.commit().await.map_err(unavailable)?;
        Ok((retry, Some(change)))
    }

    pub async fn leased(
        &self,
        publisher: Publisher,
        lease: PublicationLease,
    ) -> DomainResult<LeasedPublication> {
        let mut tx = self.0.begin().await.map_err(unavailable)?;
        require_event(&mut tx, publisher.organization, publisher.event).await?;
        let job = leased_job(&mut tx, publisher.event, publisher.user, lease).await?;
        tx.commit().await.map_err(unavailable)?;
        Ok(job)
    }

    /// Claim identity and publication are checked within the same transaction.
    pub async fn publish(
        &self,
        lease: PublicationLease,
        release: PublishRelease<'_>,
    ) -> DomainResult<Publication> {
        let mut tx = self.0.begin().await.map_err(unavailable)?;
        require_event(&mut tx, release.organization, release.event).await?;
        let job = leased_job(&mut tx, release.event, release.actor, lease).await?;
        if job.challenge_source_id != release.challenge
            || job.source_commit != release.source_commit
        {
            return Err(DomainError::Conflict(
                "Publication does not match the leased job.".into(),
            ));
        }
        let published = append_release(&mut tx, release).await?;
        finish(&mut tx, lease.job, Some(published.release.id), None).await?;
        tx.commit().await.map_err(unavailable)?;
        Ok(published)
    }

    pub async fn fail(
        &self,
        publisher: Publisher,
        lease: PublicationLease,
        reason: &str,
    ) -> DomainResult<()> {
        let mut tx = self.0.begin().await.map_err(unavailable)?;
        require_event(&mut tx, publisher.organization, publisher.event).await?;
        leased_job(&mut tx, publisher.event, publisher.user, lease).await?;
        finish(&mut tx, lease.job, None, Some(reason)).await?;
        tx.commit().await.map_err(unavailable)?;
        Ok(())
    }

    pub async fn release(&self, publisher: Publisher, lease: PublicationLease) -> DomainResult<()> {
        let mut tx = self.0.begin().await.map_err(unavailable)?;
        require_event(&mut tx, publisher.organization, publisher.event).await?;
        leased_job(&mut tx, publisher.event, publisher.user, lease).await?;
        sqlx::query(
            "UPDATE challenge_publication_jobs
             SET claim_token = NULL, claimed_by = NULL, claimed_until = NULL WHERE id = $1",
        )
        .bind(lease.job)
        .execute(&mut *tx)
        .await
        .map_err(unavailable)?;
        tx.commit().await.map_err(unavailable)?;
        Ok(())
    }

    pub async fn renew(&self, publisher: Publisher, lease: PublicationLease) -> DomainResult<()> {
        let mut tx = self.0.begin().await.map_err(unavailable)?;
        require_event(&mut tx, publisher.organization, publisher.event).await?;
        leased_job(&mut tx, publisher.event, publisher.user, lease).await?;
        sqlx::query("UPDATE challenge_publication_jobs SET claimed_until = clock_timestamp() + interval '10 minutes' WHERE id = $1")
            .bind(lease.job)
            .execute(&mut *tx)
            .await
            .map_err(unavailable)?;
        tx.commit().await.map_err(unavailable)?;
        Ok(())
    }
}

async fn find_job<'e>(
    connection: impl Executor<'e, Database = Postgres>,
    organization: OrganizationId,
    event: EventId,
    id: Uuid,
) -> DomainResult<PublicationJob> {
    sqlx::query_as(
        "SELECT job.id, job.challenge_source_id, sync.source_commit, job.attempts,
                job.retry_of, job.queued_at, job.claimed_until, job.finished_at, job.release_id, job.failure
         FROM challenge_publication_jobs job JOIN challenge_git_syncs sync ON sync.id = job.sync_id
         JOIN events event ON event.id = sync.event_id
         WHERE sync.event_id = $1 AND job.id = $2 AND event.organization_id = $3",
    )
    .bind(event.0)
    .bind(id)
    .bind(organization.0)
    .fetch_optional(connection)
    .await
    .map_err(unavailable)?
    .ok_or(DomainError::NotFound)
}

async fn leased_job(
    connection: &mut PgConnection,
    event: EventId,
    user: UserId,
    lease: PublicationLease,
) -> DomainResult<LeasedPublication> {
    sqlx::query_as::<_, LeasedPublication>(
        "SELECT job.challenge_source_id, sync.source_commit, sync.repository_id, sync.branch
         FROM challenge_publication_jobs job JOIN challenge_git_syncs sync ON sync.id = job.sync_id
         WHERE sync.event_id = $1 AND job.id = $2 AND job.claim_token = $3 AND job.claimed_by = $4
           AND job.finished_at IS NULL AND job.claimed_until > clock_timestamp()
         FOR UPDATE OF job",
    )
    .bind(event.0)
    .bind(lease.job)
    .bind(lease.token)
    .bind(user.0)
    .fetch_optional(connection)
    .await
    .map_err(unavailable)?
    .ok_or_else(|| DomainError::Conflict("The publication worker no longer owns the job.".into()))
}

async fn finish(
    connection: &mut PgConnection,
    job: Uuid,
    release: Option<Uuid>,
    failure: Option<&str>,
) -> DomainResult<()> {
    sqlx::query(
        "UPDATE challenge_publication_jobs
         SET finished_at = now(), release_id = $2, failure = $3,
             claim_token = NULL, claimed_by = NULL, claimed_until = NULL
         WHERE id = $1",
    )
    .bind(job)
    .bind(release)
    .bind(failure)
    .execute(connection)
    .await
    .map_err(unavailable)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        MIGRATOR,
        auth::AuthRepository,
        challenge_sync::{SyncDelivery, SyncReport, SyncRepository, SyncResult},
    };

    #[sqlx::test(migrator = "MIGRATOR")]
    async fn expired_preview_can_only_be_published_by_its_new_owner(pool: PgPool) {
        let publisher = Publisher {
            organization: OrganizationId(Uuid::now_v7()),
            event: EventId(Uuid::now_v7()),
            user: UserId(Uuid::now_v7()),
        };
        AuthRepository::new(pool.clone())
            .create_first_admin(
                publisher.organization,
                "Publisher",
                "publisher",
                publisher.user,
                "owner@example.test",
                "Owner",
                "test",
                Utc::now(),
            )
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO events (id, organization_id, name, slug, state, participation, modes, created_at, updated_at)
             VALUES ($1, $2, 'Release event', 'release-event', 'draft', 'individual', ARRAY['jeopardy'], now(), now())",
        )
        .bind(publisher.event.0)
        .bind(publisher.organization.0)
        .execute(&pool)
        .await
        .unwrap();

        let syncs = SyncRepository::new(&pool);
        let source_commit = "a".repeat(40);
        let delivery = || SyncDelivery {
            event_id: publisher.event,
            repository_id: 1,
            branch: "release",
            source_commit: &source_commit,
            previous_commit: None,
        };
        let sync = syncs.enqueue(delivery()).await.unwrap();
        let sync_token = Uuid::new_v4();
        assert_eq!(
            syncs
                .claim(&[publisher.event.0], &[1], &["release"], sync_token)
                .await
                .unwrap()
                .unwrap()
                .id,
            sync
        );
        syncs
            .resolve(
                sync,
                sync_token,
                Some(SyncResult::Validated(SyncReport {
                    changes: None,
                    comparison_problem: None,
                    publications: vec!["relay".into()],
                })),
            )
            .await
            .unwrap();
        assert_eq!(syncs.enqueue(delivery()).await.unwrap(), sync);

        let jobs = PublicationJobs::new(&pool);
        let outsider = Publisher {
            organization: OrganizationId(Uuid::now_v7()),
            ..publisher
        };
        let first_token = Uuid::new_v4();
        assert!(matches!(
            jobs.claim(outsider, 1, "release", first_token).await,
            Err(DomainError::NotFound)
        ));
        let job = jobs
            .claim(publisher, 1, "release", first_token)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(job.source_commit, source_commit);
        assert_eq!(job.attempts, 1);
        let first_lease = PublicationLease {
            job: job.id,
            token: first_token,
        };
        jobs.renew(publisher, first_lease).await.unwrap();
        assert!(
            jobs.recent(publisher.organization, publisher.event)
                .await
                .unwrap()[0]
                .claimed_until
                > job.claimed_until
        );
        let replacement_token = Uuid::new_v4();
        assert!(
            jobs.claim(publisher, 1, "release", replacement_token)
                .await
                .unwrap()
                .is_none()
        );
        sqlx::query(
            "UPDATE challenge_publication_jobs SET claimed_until = clock_timestamp() - interval '1 second' WHERE id = $1",
        )
        .bind(job.id)
        .execute(&pool)
        .await
        .unwrap();
        let reclaimed = jobs
            .claim(publisher, 1, "release", replacement_token)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(reclaimed.id, job.id);
        assert_eq!(reclaimed.attempts, 2);
        assert!(matches!(
            jobs.renew(publisher, first_lease).await,
            Err(DomainError::Conflict(_))
        ));

        let digest = "b".repeat(64);
        let artifact = serde_json::json!({"runtime": "fixture"});
        let release = || PublishRelease {
            organization: publisher.organization,
            event: publisher.event,
            actor: publisher.user,
            challenge: "relay",
            source_commit: &source_commit,
            artifact_sha256: &digest,
            artifact: &artifact,
            expected_previous: None,
        };
        let lease = |token| PublicationLease { job: job.id, token };
        assert!(matches!(
            jobs.publish(lease(first_token), release()).await,
            Err(DomainError::Conflict(_))
        ));
        let release = jobs
            .publish(lease(replacement_token), release())
            .await
            .unwrap()
            .release;
        let recent = jobs
            .recent(publisher.organization, publisher.event)
            .await
            .unwrap();
        assert_eq!(recent.len(), 1);
        assert_eq!(recent[0].release_id, Some(release.id));
        assert!(recent[0].finished_at.is_some());
        assert!(recent[0].claimed_until.is_none());
    }
}
