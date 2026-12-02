//! Published workload artifacts and their release order.

use chrono::{DateTime, Utc};
use kitsune_core::{
    DomainError, DomainResult,
    events::{DomainEvent, EventEnvelope},
    identity::{EventId, OrganizationId, UserId},
};
use serde_json::Value;
use sqlx::{PgConnection, PgPool, Postgres, Transaction, types::Json};
use uuid::Uuid;

use crate::{resources::persist_audit_event, unavailable};

#[derive(Debug, sqlx::FromRow)]
pub struct PublishedRelease {
    pub id: Uuid,
    pub source_commit: String,
    pub artifact_sha256: String,
    pub artifact: Json<Value>,
    pub published_at: DateTime<Utc>,
}

pub struct PublishRelease<'a> {
    pub organization: OrganizationId,
    pub event: EventId,
    pub actor: UserId,
    pub challenge: &'a str,
    pub source_commit: &'a str,
    pub artifact_sha256: &'a str,
    pub artifact: &'a Value,
    pub expected_previous: Option<Uuid>,
}

#[derive(Debug)]
pub struct Publication {
    pub release: PublishedRelease,
    pub event: Option<EventEnvelope>,
}

pub struct ReleaseRepository<'a>(&'a PgPool);

impl<'a> ReleaseRepository<'a> {
    pub const fn new(pool: &'a PgPool) -> Self {
        Self(pool)
    }

    /// Verify the event is in scope before returning its release, if any.
    pub async fn current(
        &self,
        organization: OrganizationId,
        event: EventId,
        challenge: &str,
    ) -> DomainResult<Option<PublishedRelease>> {
        let mut tx = self.0.begin().await.map_err(unavailable)?;
        require_event(&mut tx, organization, event).await?;
        let current = current_release(&mut tx, event, challenge).await?;
        tx.commit().await.map_err(unavailable)?;
        Ok(current)
    }

    /// Append one verified artifact. A slower publisher cannot move the release
    /// backwards after another publication changes the expected predecessor.
    pub async fn publish(&self, release: PublishRelease<'_>) -> DomainResult<Publication> {
        let mut tx = self.0.begin().await.map_err(unavailable)?;
        require_event(&mut tx, release.organization, release.event).await?;
        let publication = append_release(&mut tx, release).await?;
        tx.commit().await.map_err(unavailable)?;
        Ok(publication)
    }
}

/// Append the release within the transaction that holds the event lock.
pub(crate) async fn append_release(
    tx: &mut Transaction<'_, Postgres>,
    release: PublishRelease<'_>,
) -> DomainResult<Publication> {
    let latest = current_release(tx, release.event, release.challenge).await?;
    let previous = latest.as_ref().map(|release| release.id);
    if let Some(latest) = latest
        && latest.source_commit == release.source_commit
        && latest.artifact_sha256 == release.artifact_sha256
    {
        return Ok(Publication {
            release: latest,
            event: None,
        });
    }
    if previous != release.expected_previous {
        return Err(DomainError::Conflict(
            "The published release changed. Check and retry.".into(),
        ));
    }
    let published = sqlx::query_as::<_, PublishedRelease>(
        "INSERT INTO managed_challenge_releases
             (id,event_id,challenge_source_id,source_commit,artifact_sha256,artifact,previous_id)
             VALUES ($1,$2,$3,$4,$5,$6,$7)
             ON CONFLICT (event_id,challenge_source_id,source_commit) DO NOTHING
             RETURNING id,source_commit,artifact_sha256,artifact,published_at",
    )
    .bind(Uuid::now_v7())
    .bind(release.event.0)
    .bind(release.challenge)
    .bind(release.source_commit)
    .bind(release.artifact_sha256)
    .bind(Json(release.artifact))
    .bind(release.expected_previous)
    .fetch_optional(&mut **tx)
    .await
    .map_err(unavailable)?
    .ok_or_else(|| {
        DomainError::Conflict("This Git commit already has a published artifact.".into())
    })?;
    let event = EventEnvelope::new(
        release.organization,
        Some(release.event),
        Some(release.actor),
        published.id,
        published.published_at,
        DomainEvent::ManagedReleasePublished {
            release_id: published.id,
            challenge_source_id: release.challenge.into(),
        },
    );
    persist_audit_event(
        tx,
        &event,
        "challenge.release.publish",
        "managed_challenge_release",
        &published.id.to_string(),
    )
    .await?;
    Ok(Publication {
        release: published,
        event: Some(event),
    })
}

pub(crate) async fn require_event(
    connection: &mut PgConnection,
    organization: OrganizationId,
    event: EventId,
) -> DomainResult<()> {
    sqlx::query_scalar::<_, Uuid>(
        "SELECT id FROM events WHERE id = $1 AND organization_id = $2 FOR NO KEY UPDATE",
    )
    .bind(event.0)
    .bind(organization.0)
    .fetch_optional(connection)
    .await
    .map_err(unavailable)?
    .ok_or(DomainError::NotFound)?;
    Ok(())
}

pub(crate) async fn current_release(
    connection: &mut PgConnection,
    event: EventId,
    challenge: &str,
) -> DomainResult<Option<PublishedRelease>> {
    sqlx::query_as::<_, PublishedRelease>(
        "SELECT release.id,release.source_commit,release.artifact_sha256,release.artifact,release.published_at
         FROM managed_challenge_releases release
         WHERE event_id = $1 AND challenge_source_id = $2
         AND NOT EXISTS (SELECT 1 FROM managed_challenge_releases newer
             WHERE newer.event_id = $1 AND newer.challenge_source_id = $2 AND newer.previous_id = release.id)",
    )
    .bind(event.0)
    .bind(challenge)
    .fetch_optional(connection)
    .await
    .map_err(unavailable)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{MIGRATOR, auth::AuthRepository};

    #[sqlx::test(migrator = "MIGRATOR")]
    async fn concurrent_publications_append_only_once(pool: PgPool) {
        let auth = AuthRepository::new(pool.clone());
        let organization = OrganizationId(Uuid::now_v7());
        let actor = UserId(Uuid::now_v7());
        auth.create_first_admin(
            organization,
            "Releases",
            "releases",
            actor,
            "owner@example.test",
            "Owner",
            "test",
            Utc::now(),
        )
        .await
        .unwrap();
        let event = EventId(Uuid::now_v7());
        sqlx::query(
            "INSERT INTO events (id,organization_id,name,slug,state,participation,modes,created_at,updated_at)
             VALUES ($1,$2,'Release event','release-event','draft','individual',ARRAY['jeopardy'],now(),now())",
        )
        .bind(event.0)
        .bind(organization.0)
        .execute(&pool)
        .await
        .unwrap();
        let repo = ReleaseRepository::new(&pool);
        let artifact = serde_json::json!({"runtime":"fixture"});
        let request = |source_commit, artifact_sha256, expected_previous| PublishRelease {
            organization,
            actor,
            event,
            challenge: "relay",
            source_commit,
            artifact_sha256,
            artifact: &artifact,
            expected_previous,
        };
        let first_commit = "a".repeat(40);
        let first_digest = "a".repeat(64);
        let first = repo
            .publish(request(&first_commit, &first_digest, None))
            .await
            .unwrap()
            .release;
        let next_commit = "b".repeat(40);
        let next_digest = "b".repeat(64);
        let competing_commit = "c".repeat(40);
        let competing_digest = "c".repeat(64);
        let (next, competing) = tokio::join!(
            repo.publish(request(&next_commit, &next_digest, Some(first.id))),
            repo.publish(request(
                &competing_commit,
                &competing_digest,
                Some(first.id)
            )),
        );
        let winner = match (next, competing) {
            (Ok(winner), Err(DomainError::Conflict(_)))
            | (Err(DomainError::Conflict(_)), Ok(winner)) => winner.release,
            other => panic!("unexpected concurrent publications: {other:?}"),
        };
        let replay = repo
            .publish(request(
                &winner.source_commit,
                &winner.artifact_sha256,
                Some(first.id),
            ))
            .await
            .unwrap();
        assert_eq!(replay.release.id, winner.id);
        assert!(replay.event.is_none());
        assert_eq!(
            repo.current(organization, event, "relay")
                .await
                .unwrap()
                .unwrap()
                .id,
            winner.id
        );
        assert!(matches!(
            repo.current(OrganizationId(Uuid::now_v7()), event, "relay")
                .await,
            Err(DomainError::NotFound)
        ));
        let audit_entries = sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM audit_log WHERE event_id = $1 AND action = 'challenge.release.publish'",
        )
        .bind(event.0)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(audit_entries, 2);
        let outbox_entries = sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM event_outbox WHERE event_id = $1 AND kind = 'challenge.release.published'",
        )
        .bind(event.0)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(outbox_entries, 2);
        let update =
            sqlx::query("UPDATE managed_challenge_releases SET artifact = '{}' WHERE id = $1")
                .bind(first.id)
                .execute(&pool)
                .await
                .unwrap_err();
        assert_eq!(
            update.as_database_error().unwrap().code().as_deref(),
            Some("55000")
        );
    }
}
