//! Optimistic-concurrent mode-state persistence for game-mode engines.
//!
//! Every mode transition loads the current aggregate, applies the pure mode
//! engine off-process, and persists the replacement document under a
//! compare-and-swap version check. Score ledger entries, the audit record, and
//! outbox events commit atomically with the state change.

use chrono::{DateTime, Utc};
use kitsune_core::{
    DomainError, DomainResult, EventEnvelope,
    events::AuditEntry,
    identity::{EventId, OrganizationId},
    modes::{AttackDefenseMode, GameMode, JeopardyMode, KothMode, WorkshopMode},
    scoring::{CompetitorId, ScoreEntry},
};
use serde::Serialize;
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

/// First-party engines available without plugin configuration.
const FIRST_PARTY_MODES: [&dyn GameMode; 4] =
    [&JeopardyMode, &KothMode, &AttackDefenseMode, &WorkshopMode];

/// Registered mode keys known to this build.
pub fn first_party_mode_keys() -> Vec<&'static str> {
    FIRST_PARTY_MODES.iter().map(|mode| mode.key()).collect()
}

/// Initial engine document for a registered mode key.
pub fn initial_state_for(mode_key: &str, event_id: EventId) -> Option<serde_json::Value> {
    FIRST_PARTY_MODES
        .iter()
        .find(|mode| mode.key() == mode_key)
        .map(|mode| mode.initial_state(event_id))
}

/// Persisted mode-state aggregate.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ModeStateRecord {
    /// Engine registration key.
    pub mode_key: String,
    /// Monotonic optimistic-concurrency version.
    pub version: u64,
    /// Serialized engine document.
    pub state: serde_json::Value,
    /// Last transition time.
    pub updated_at: DateTime<Utc>,
}

/// Optimistic-concurrent mode-state transition.
pub struct ModeStateWrite<'a> {
    /// Tenant boundary.
    pub organization_id: OrganizationId,
    /// Event boundary.
    pub event_id: EventId,
    /// Engine registration key.
    pub mode_key: &'a str,
    /// Required current version; `None` initializes a new aggregate.
    pub expected_version: Option<u64>,
    /// Replacement serialized engine document.
    pub state: serde_json::Value,
    /// Score ledger entries appended atomically with the transition.
    pub scores: &'a [ScoreEntry],
    /// Outbox events published after the commit.
    pub events: Vec<EventEnvelope>,
    /// Audit record for the transition.
    pub audit: AuditEntry,
    /// Timestamp.
    pub now: DateTime<Utc>,
}

/// PostgreSQL mode-state repository.
#[derive(Debug, Clone)]
pub struct ModeStateRepository {
    pool: PgPool,
}

impl ModeStateRepository {
    /// Wraps a pool.
    pub const fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Loads one aggregate without locks.
    ///
    /// # Errors
    ///
    /// Returns `Unavailable` when PostgreSQL fails.
    pub async fn load(
        &self,
        event_id: EventId,
        mode_key: &str,
    ) -> DomainResult<Option<ModeStateRecord>> {
        let row = sqlx::query!(
            r#"
            SELECT mode_key, version, state, updated_at
            FROM mode_state
            WHERE event_id = $1 AND mode_key = $2
            "#,
            event_id.0,
            mode_key,
        )
        .fetch_optional(&self.pool)
        .await
        .map_err(unavailable)?;

        Ok(row.map(|row| ModeStateRecord {
            mode_key: row.mode_key,
            version: u64::try_from(row.version).unwrap_or(u64::MAX),
            state: row.state,
            updated_at: row.updated_at,
        }))
    }

    /// Applies one transition under optimistic concurrency.
    ///
    /// # Errors
    ///
    /// Returns `Conflict` when the expected version does not match the stored
    /// aggregate, and `Validation` when the mode key or score entries are
    /// malformed.
    pub async fn apply(&self, write: ModeStateWrite<'_>) -> DomainResult<ModeStateRecord> {
        validate_mode_key(write.mode_key)?;
        for entry in write.scores {
            if entry.event_id != write.event_id {
                return Err(DomainError::Validation(
                    "score entry does not belong to this event".into(),
                ));
            }
        }

        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        let version = upsert_state(&mut tx, &write).await?;

        for entry in write.scores {
            append_score_entry(&mut tx, write.event_id, entry).await?;
        }

        sqlx::query!(
            r#"
            INSERT INTO audit_log (
                id, organization_id, event_id, actor_id, action, resource_type,
                resource_id, metadata, correlation_id, occurred_at
            ) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)
            "#,
            write.audit.id,
            write.audit.organization_id.0,
            write.audit.event_id.map(|id| id.0),
            write.audit.actor_id.map(|id| id.0),
            write.audit.action,
            write.audit.resource_type,
            write.audit.resource_id,
            write.audit.metadata,
            write.audit.correlation_id,
            write.audit.occurred_at,
        )
        .execute(&mut *tx)
        .await
        .map_err(unavailable)?;

        for event in &write.events {
            let envelope = serde_json::to_value(event)
                .map_err(|error| DomainError::Validation(error.to_string()))?;
            sqlx::query!(
                r#"
                INSERT INTO event_outbox (
                    id, organization_id, event_id, kind, envelope, occurred_at, created_at
                ) VALUES ($1,$2,$3,$4,$5,$6,$7)
                "#,
                event.id,
                event.organization_id.map(|id| id.0),
                event.event_id.map(|id| id.0),
                event.kind(),
                envelope,
                event.occurred_at,
                Utc::now(),
            )
            .execute(&mut *tx)
            .await
            .map_err(unavailable)?;
        }

        tx.commit().await.map_err(unavailable)?;
        Ok(ModeStateRecord {
            mode_key: write.mode_key.to_owned(),
            version,
            state: write.state,
            updated_at: write.now,
        })
    }
}

/// Inserts initial first-party mode documents for a new event.
pub(crate) async fn initialize_first_party_modes(
    tx: &mut Transaction<'_, Postgres>,
    event_id: EventId,
    mode_keys: &[String],
    now: DateTime<Utc>,
) -> DomainResult<()> {
    for mode_key in mode_keys {
        let Some(state) = initial_state_for(mode_key, event_id) else {
            continue;
        };
        sqlx::query!(
            r#"
            INSERT INTO mode_state (event_id, mode_key, version, state, updated_at)
            VALUES ($1,$2,0,$3,$4)
            ON CONFLICT (event_id, mode_key) DO NOTHING
            "#,
            event_id.0,
            mode_key,
            state,
            now,
        )
        .execute(&mut **tx)
        .await
        .map_err(unavailable)?;
    }
    Ok(())
}

async fn upsert_state(
    tx: &mut Transaction<'_, Postgres>,
    write: &ModeStateWrite<'_>,
) -> DomainResult<u64> {
    let Some(expected) = write.expected_version else {
        let initialized = sqlx::query_scalar!(
            r#"
            INSERT INTO mode_state (event_id, mode_key, version, state, updated_at)
            VALUES ($1,$2,0,$3,$4)
            ON CONFLICT (event_id, mode_key) DO NOTHING
            RETURNING version
            "#,
            write.event_id.0,
            write.mode_key,
            write.state,
            write.now,
        )
        .fetch_optional(&mut **tx)
        .await
        .map_err(unavailable)?;
        return initialized
            .map(|version| u64::try_from(version).unwrap_or(u64::MAX))
            .ok_or_else(|| DomainError::Conflict("mode state already initialized".into()));
    };

    let expected_version = i64::try_from(expected)
        .map_err(|_| DomainError::Validation("mode state version is too large".into()))?;
    let replaced = sqlx::query_scalar!(
        r#"
        UPDATE mode_state
        SET state = $3, version = version + 1, updated_at = $4
        WHERE event_id = $1 AND mode_key = $2 AND version = $5
        RETURNING version
        "#,
        write.event_id.0,
        write.mode_key,
        write.state,
        write.now,
        expected_version,
    )
    .fetch_optional(&mut **tx)
    .await
    .map_err(unavailable)?;

    replaced
        .map(|version| u64::try_from(version).unwrap_or(u64::MAX))
        .ok_or_else(|| DomainError::Conflict("mode state was modified concurrently".into()))
}

async fn append_score_entry(
    tx: &mut Transaction<'_, Postgres>,
    event_id: EventId,
    entry: &ScoreEntry,
) -> DomainResult<()> {
    let (user_id, team_id) = competitor_columns(entry.competitor);
    let reason = serde_json::to_value(&entry.reason)
        .map_err(|error| DomainError::Validation(error.to_string()))?;
    sqlx::query!(
        r#"
        INSERT INTO score_entries (
            event_id, sequence, user_id, team_id, division_id, points,
            reason, occurred_at, hidden_by_freeze
        ) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9)
        "#,
        event_id.0,
        next_score_sequence(tx).await?,
        user_id,
        team_id,
        entry.division_id.map(|id| id.0),
        entry.points,
        reason,
        entry.occurred_at,
        entry.hidden_by_freeze,
    )
    .execute(&mut **tx)
    .await
    .map_err(unavailable)?;
    Ok(())
}

async fn next_score_sequence(tx: &mut Transaction<'_, Postgres>) -> DomainResult<i64> {
    sqlx::query_scalar!("SELECT nextval('score_entry_sequence') AS \"sequence!\"")
        .fetch_one(&mut **tx)
        .await
        .map_err(unavailable)
}

const fn competitor_columns(competitor: CompetitorId) -> (Option<Uuid>, Option<Uuid>) {
    match competitor {
        CompetitorId::User(user_id) => (Some(user_id.0), None),
        CompetitorId::Team(team_id) => (None, Some(team_id.0)),
    }
}

fn validate_mode_key(mode_key: &str) -> DomainResult<()> {
    if mode_key.trim().is_empty() || mode_key.len() > 120 {
        return Err(DomainError::Validation(
            "mode key must contain 1 to 120 characters".into(),
        ));
    }
    Ok(())
}

fn unavailable(error: impl std::fmt::Display) -> DomainError {
    DomainError::Unavailable(format!("postgres mode state: {error}"))
}

#[cfg(test)]
mod tests {
    use chrono::Utc;
    use kitsune_core::{
        DomainError,
        events::{AuditEntry, DomainEvent},
        identity::{EventId, OrganizationId, TeamId},
        scoring::{CompetitorId, ScoreEntry, ScoreReason},
    };
    use serde_json::json;
    use sqlx::PgPool;
    use uuid::Uuid;

    use super::{ModeStateRepository, ModeStateWrite};
    use crate::MIGRATOR;

    async fn seed_event(pool: &PgPool, organization_id: OrganizationId, event_id: EventId) {
        let now = Utc::now();
        sqlx::query!(
            "INSERT INTO organizations (id,name,slug,created_at) VALUES ($1,$2,$3,$4)",
            organization_id.0,
            "Mode State Test",
            format!("mode-state-{organization_id}"),
            now,
        )
        .execute(pool)
        .await
        .expect("organization");
        sqlx::query!(
            r#"
            INSERT INTO events (
                id,organization_id,name,slug,state,participation,modes,created_at,updated_at
            ) VALUES ($1,$2,'Mode Event',$3,'live','individual',$4,$5,$5)
            "#,
            event_id.0,
            organization_id.0,
            format!("mode-event-{event_id}"),
            &["jeopardy".to_owned()],
            now,
        )
        .execute(pool)
        .await
        .expect("event");
    }

    fn write(
        organization_id: OrganizationId,
        event_id: EventId,
        mode_key: &str,
        expected_version: Option<u64>,
        state: serde_json::Value,
    ) -> ModeStateWrite<'_> {
        ModeStateWrite {
            organization_id,
            event_id,
            mode_key,
            expected_version,
            state,
            scores: &[],
            events: vec![],
            audit: AuditEntry {
                id: Uuid::now_v7(),
                organization_id,
                event_id: Some(event_id),
                actor_id: None,
                action: "mode.apply".into(),
                resource_type: "mode_state".into(),
                resource_id: mode_key.into(),
                metadata: json!({}),
                correlation_id: Uuid::now_v7(),
                occurred_at: Utc::now(),
            },
            now: Utc::now(),
        }
    }

    #[sqlx::test(migrator = "MIGRATOR")]
    async fn initialize_then_apply_with_version_check(pool: PgPool) {
        let organization_id = OrganizationId::new();
        let event_id = EventId::new();
        seed_event(&pool, organization_id, event_id).await;
        let repository = ModeStateRepository::new(pool.clone());

        let initialized = repository
            .apply(write(
                organization_id,
                event_id,
                "jeopardy",
                None,
                json!({"challenges": {}}),
            ))
            .await
            .expect("initialize");

        assert_eq!(initialized.version, 0);
        let loaded = repository.load(event_id, "jeopardy").await.expect("load");
        let loaded = loaded.expect("record");
        assert_eq!(loaded.mode_key, initialized.mode_key);
        assert_eq!(loaded.version, initialized.version);
        assert_eq!(loaded.state, initialized.state);

        let advanced = repository
            .apply(write(
                organization_id,
                event_id,
                "jeopardy",
                Some(0),
                json!({"challenges": {}, "solves": 1}),
            ))
            .await
            .expect("apply");
        assert_eq!(advanced.version, 1);
        assert_eq!(
            repository
                .load(event_id, "jeopardy")
                .await
                .expect("load")
                .expect("record")
                .state,
            json!({"challenges": {}, "solves": 1})
        );

        let stale = repository
            .apply(write(
                organization_id,
                event_id,
                "jeopardy",
                Some(0),
                json!({"stale": true}),
            ))
            .await
            .expect_err("stale version must conflict");
        assert!(matches!(stale, DomainError::Conflict(_)));

        let duplicate = repository
            .apply(write(
                organization_id,
                event_id,
                "jeopardy",
                None,
                json!({}),
            ))
            .await
            .expect_err("reinitialization must conflict");
        assert!(matches!(duplicate, DomainError::Conflict(_)));

        let missing = repository
            .apply(write(organization_id, event_id, "koth", Some(3), json!({})))
            .await
            .expect_err("unknown aggregate must conflict");
        assert!(matches!(missing, DomainError::Conflict(_)));
    }

    #[sqlx::test(migrator = "MIGRATOR")]
    async fn transition_appends_scores_audit_and_outbox_atomically(pool: PgPool) {
        let organization_id = OrganizationId::new();
        let event_id = EventId::new();
        let team_id = TeamId::new();
        let now = Utc::now();
        seed_event(&pool, organization_id, event_id).await;
        sqlx::query!(
            r#"
            INSERT INTO teams (
                id,organization_id,name,invite_code_digest,custom_fields,created_at,updated_at
            ) VALUES ($1,$2,'Foxden',$3,'{}',$4,$4)
            "#,
            team_id.0,
            organization_id.0,
            vec![0u8; 32],
            now,
        )
        .execute(&pool)
        .await
        .expect("team");

        let repository = ModeStateRepository::new(pool.clone());
        repository
            .apply(write(
                organization_id,
                event_id,
                "koth",
                None,
                json!({"objectives": {}}),
            ))
            .await
            .expect("initialize");

        let mut transition = write(
            organization_id,
            event_id,
            "koth",
            Some(0),
            json!({"objectives": {}, "holder": 1}),
        );
        let score = ScoreEntry {
            event_id,
            competitor: CompetitorId::Team(team_id),
            division_id: None,
            sequence: 0,
            points: 150,
            reason: ScoreReason::KothTick {
                objective: "hill".into(),
            },
            occurred_at: now,
            hidden_by_freeze: false,
        };
        transition.scores = std::slice::from_ref(&score);
        transition.events = vec![kitsune_core::EventEnvelope::new(
            organization_id,
            Some(event_id),
            None,
            Uuid::now_v7(),
            now,
            DomainEvent::KothTickCompleted { tick: 4 },
        )];

        let applied = repository.apply(transition).await.expect("apply");
        assert_eq!(applied.version, 1);

        let score = sqlx::query!(
            "SELECT points, reason FROM score_entries WHERE event_id = $1",
            event_id.0,
        )
        .fetch_one(&pool)
        .await
        .expect("score entry");
        assert_eq!(score.points, 150);
        assert_eq!(score.reason, json!({"koth_tick": {"objective": "hill"}}));

        let audit = sqlx::query_scalar!(
            "SELECT count(*) AS \"count!\" FROM audit_log WHERE action = 'mode.apply'"
        )
        .fetch_one(&pool)
        .await
        .expect("audit count");
        assert_eq!(audit, 2);

        let outbox = sqlx::query_scalar!(
            "SELECT count(*) AS \"count!\" FROM event_outbox WHERE kind = 'koth.tick.completed'"
        )
        .fetch_one(&pool)
        .await
        .expect("outbox count");
        assert_eq!(outbox, 1);

        let duplicate = repository
            .apply(write(organization_id, event_id, "koth", None, json!({})))
            .await
            .expect_err("reinitialization must conflict");
        assert!(matches!(duplicate, DomainError::Conflict(_)));
    }
}
