//! Public solve standings for a readable challenge.

use super::{
    ChallengeId, CompetitorId, DateTime, DomainError, DomainResult, EventId, GameplayScope,
    OrganizationId, SubmissionRepository, UserId, Utc, Uuid, competitor_columns, read_challenge,
    resolve_competitor, unavailable, validate_challenge_visibility,
};

#[derive(sqlx::FromRow)]
pub struct ChallengeStandingEntry {
    pub rank: i64,
    pub competitor_id: Uuid,
    pub competitor_name: String,
    pub solved_at: DateTime<Utc>,
    pub first_solved_at: DateTime<Utc>,
    pub is_self: bool,
    total: i64,
    personal_only: bool,
}

pub struct ChallengeStandings {
    pub entries: Vec<ChallengeStandingEntry>,
    pub self_entry: Option<ChallengeStandingEntry>,
    pub hidden: bool,
    pub frozen: bool,
    pub total: Option<i64>,
    pub next_after: Option<i64>,
}

impl SubmissionRepository {
    /// Read standings under the same challenge and scoreboard rules as the player views.
    pub async fn challenge_standings(
        &self,
        organization_id: OrganizationId,
        event_id: EventId,
        challenge_id: ChallengeId,
        actor: UserId,
        after: u32,
        now: DateTime<Utc>,
    ) -> DomainResult<ChallengeStandings> {
        const PAGE_SIZE: usize = 25;
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
            .execute(&mut *tx)
            .await
            .map_err(unavailable)?;
        let scope = GameplayScope {
            organization_id,
            event_id,
            challenge_id,
            actor,
            now,
        };
        let challenge = read_challenge(&mut tx, scope).await?;
        let owner = match resolve_competitor(&mut tx, scope, &challenge).await {
            Ok(competitor) => competitor,
            Err(DomainError::Validation(_)) => CompetitorId::User(actor),
            Err(error) => return Err(error),
        };
        validate_challenge_visibility(&mut tx, scope, owner, &challenge).await?;
        let hidden: bool = sqlx::query_scalar("SELECT scoreboard_hidden FROM events WHERE id = $1")
            .bind(event_id.0)
            .fetch_one(&mut *tx)
            .await
            .map_err(unavailable)?;
        let frozen = challenge.scoreboard_frozen;
        if hidden {
            return Ok(ChallengeStandings {
                entries: Vec::new(),
                self_entry: None,
                hidden,
                frozen,
                total: None,
                next_after: None,
            });
        }
        let (user, team) = competitor_columns(owner);
        let mut rows = sqlx::query_as::<_, ChallengeStandingEntry>(
            "WITH ranked AS (
                SELECT row_number() OVER chronology AS rank, count(*) OVER() AS total,
                       first_value(se.occurred_at) OVER chronology AS first_solved_at,
                       COALESCE(se.team_id,se.user_id) AS competitor_id,
                       COALESCE(t.name,u.display_name) AS competitor_name,se.occurred_at AS solved_at,
                       (se.team_id IS NOT DISTINCT FROM $4 AND se.user_id IS NOT DISTINCT FROM $5) AS is_self
                FROM challenge_standing_entries se
                LEFT JOIN teams t ON t.id = se.team_id
                LEFT JOIN users u ON u.id = se.user_id
                WHERE se.event_id = $1 AND se.challenge_id = $2 AND (NOT $3 OR NOT se.hidden_by_freeze)
                WINDOW chronology AS (ORDER BY se.occurred_at,se.sequence)
             ), page AS (
                SELECT * FROM ranked WHERE rank > $6 ORDER BY rank LIMIT $7
             ), personal AS (
                SELECT * FROM ranked WHERE is_self ORDER BY rank LIMIT 1
             )
             SELECT page.*,false AS personal_only FROM page
             UNION ALL SELECT personal.*,true AS personal_only FROM personal
             ORDER BY personal_only,rank",
        )
        .bind(event_id.0).bind(challenge_id.0.to_string()).bind(frozen).bind(team).bind(user)
        .bind(i64::from(after)).bind(i64::try_from(PAGE_SIZE + 1).expect("page size fits in i64"))
        .fetch_all(&mut *tx).await.map_err(unavailable)?;
        let self_entry = rows
            .last()
            .is_some_and(|row| row.personal_only)
            .then(|| rows.pop())
            .flatten();
        let total = match rows.first().or(self_entry.as_ref()) {
            Some(entry) => entry.total,
            None if after == 0 => 0,
            None => sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM challenge_standing_entries
                 WHERE event_id = $1 AND challenge_id = $2 AND (NOT $3 OR NOT hidden_by_freeze)",
            )
            .bind(event_id.0)
            .bind(challenge_id.0.to_string())
            .bind(frozen)
            .fetch_one(&mut *tx)
            .await
            .map_err(unavailable)?,
        };
        let next_after = if rows.len() > PAGE_SIZE {
            rows.pop();
            rows.last().map(|entry| entry.rank)
        } else {
            None
        };
        tx.commit().await.map_err(unavailable)?;
        Ok(ChallengeStandings {
            entries: rows,
            self_entry,
            hidden,
            frozen,
            total: Some(total),
            next_after,
        })
    }
}
