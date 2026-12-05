//! Event-scoped Git catalogue import and draft publication.

use std::collections::BTreeMap;

use sqlx::PgConnection;

use super::{
    ChallengeId, DomainError, DomainEvent, DomainResult, EventEnvelope, EventId, NewChallenge,
    OrganizationId, ResourceRepository, Uuid, lock_owned_event, persist_audit_event, unavailable,
};

/// A validated challenge tied to a stable ID in an event's Git source.
pub struct NewGitChallenge<'a> {
    pub source_id: &'a str,
    pub manifest_path: &'a str,
    /// Managed delivery mode and provider required of a published release.
    pub managed_delivery: Option<(&'a str, &'a str)>,
    pub challenge: NewChallenge<'a>,
}

#[derive(sqlx::FromRow)]
pub struct GitImportStatus {
    source_id: String,
    pub challenge_id: Option<Uuid>,
    imported_commit: Option<String>,
    is_draft: bool,
    release_commit: Option<String>,
    delivery: Option<String>,
    provider: Option<String>,
}

impl GitImportStatus {
    pub fn is_draft_at(&self, commit: &str) -> bool {
        self.is_draft && self.imported_commit.as_deref() == Some(commit)
    }

    pub fn has_release(&self, commit: &str, mode: &str, provider: &str) -> bool {
        self.release_commit.as_deref() == Some(commit)
            && self.delivery.as_deref() == Some(mode)
            && self.provider.as_deref() == Some(provider)
    }
}

#[derive(Default)]
pub struct GitImportResult {
    pub imported: usize,
    pub published_drafts: usize,
    pub events: Vec<EventEnvelope>,
}

impl ResourceRepository {
    pub async fn git_import_statuses(
        &self,
        organization_id: OrganizationId,
        event_id: EventId,
        source_ids: &[String],
    ) -> DomainResult<BTreeMap<String, GitImportStatus>> {
        if !self.owns_event(organization_id, event_id).await? {
            return Err(DomainError::NotFound);
        }
        let mut connection = self.pool.acquire().await.map_err(unavailable)?;
        git_import_statuses(&mut connection, event_id, source_ids).await
    }

    /// Inserts new sources and publishes eligible managed drafts in one transaction.
    /// The event lock also serializes managed release publication.
    pub async fn import_challenges(
        &self,
        organization_id: OrganizationId,
        event_id: EventId,
        source_commit: &str,
        challenges: Vec<NewGitChallenge<'_>>,
    ) -> DomainResult<GitImportResult> {
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        lock_owned_event(&mut tx, organization_id, event_id).await?;
        let ids = challenges
            .iter()
            .map(|entry| entry.source_id.to_owned())
            .collect::<Vec<_>>();
        let statuses = git_import_statuses(&mut tx, event_id, &ids).await?;
        let mut position = sqlx::query_scalar::<_, i32>(
            "SELECT COALESCE(MAX(position), -1) FROM challenges WHERE event_id = $1",
        )
        .bind(event_id.0)
        .fetch_one(&mut *tx)
        .await
        .map_err(unavailable)?;
        let mut result = GitImportResult::default();
        for entry in challenges {
            let status = &statuses[entry.source_id];
            let mut challenge = entry.challenge;
            let verified = match entry.managed_delivery {
                Some((mode, provider)) => status.has_release(source_commit, mode, provider),
                None => true,
            };
            if let Some(id) = status.challenge_id {
                if challenge.state == "published"
                    && entry.managed_delivery.is_some()
                    && status.is_draft_at(source_commit)
                    && verified
                {
                    let updated = sqlx::query(
                        "UPDATE challenges SET state = 'published', updated_at = $3
                         WHERE event_id = $1 AND id = $2 AND state = 'draft'",
                    )
                    .bind(event_id.0)
                    .bind(id)
                    .bind(challenge.now)
                    .execute(&mut *tx)
                    .await
                    .map_err(unavailable)?;
                    if updated.rows_affected() == 0 {
                        continue;
                    }
                    let event = EventEnvelope::new(
                        organization_id,
                        Some(event_id),
                        Some(challenge.created_by),
                        Uuid::now_v7(),
                        challenge.now,
                        DomainEvent::ChallengeChanged {
                            challenge_id: ChallengeId(id),
                        },
                    );
                    persist_audit_event(
                        &mut tx,
                        &event,
                        "challenge.publish",
                        "challenge",
                        &id.to_string(),
                    )
                    .await?;
                    result.published_drafts += 1;
                    result.events.push(event);
                }
                continue;
            }
            if !verified {
                challenge.state = "draft";
            }
            challenge.event_id = event_id;
            position = position
                .checked_add(1)
                .ok_or_else(|| DomainError::LimitExceeded("challenge position".into()))?;
            challenge.position = position;
            let (row, envelope) =
                Self::insert_challenge(&mut tx, organization_id, challenge).await?;
            sqlx::query(
                "INSERT INTO challenge_git_imports (event_id,source_id,challenge_id,source_commit,manifest_path) VALUES ($1,$2,$3,$4,$5)",
            )
            .bind(event_id.0)
            .bind(entry.source_id)
            .bind(row.id)
            .bind(source_commit)
            .bind(entry.manifest_path)
            .execute(&mut *tx)
            .await
            .map_err(unavailable)?;
            result.imported += 1;
            result.events.push(envelope);
        }
        tx.commit().await.map_err(unavailable)?;
        Ok(result)
    }
}

async fn git_import_statuses(
    connection: &mut PgConnection,
    event_id: EventId,
    source_ids: &[String],
) -> DomainResult<BTreeMap<String, GitImportStatus>> {
    let entries = sqlx::query_as::<_, GitImportStatus>(
        "SELECT source.id AS source_id, git.challenge_id,
                git.source_commit AS imported_commit,
                COALESCE(c.state = 'draft' AND c.scoring->>'kind' <> 'plugin', false) AS is_draft,
                release.source_commit AS release_commit,
                release.artifact->>'delivery' AS delivery, release.artifact->>'provider' AS provider
         FROM unnest($2::text[]) AS source(id)
         LEFT JOIN challenge_git_imports git ON git.event_id = $1 AND git.source_id = source.id
         LEFT JOIN challenges c ON c.event_id = git.event_id AND c.id = git.challenge_id
         LEFT JOIN managed_challenge_releases release
           ON release.event_id = $1 AND release.challenge_source_id = source.id
          AND NOT EXISTS (SELECT 1 FROM managed_challenge_releases newer
               WHERE newer.event_id = $1 AND newer.challenge_source_id = source.id AND newer.previous_id = release.id)
          AND jsonb_typeof(release.artifact->'pools') = 'array'
          AND release.artifact->'pools'->0 IS NOT NULL",
    )
    .bind(event_id.0)
    .bind(source_ids)
    .fetch_all(connection)
    .await
    .map_err(unavailable)?;
    Ok(entries
        .into_iter()
        .map(|entry| (entry.source_id.clone(), entry))
        .collect())
}
