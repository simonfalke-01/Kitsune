//! Player-safe challenge solve standings.

use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderValue, header},
};
use chrono::{DateTime, Utc};
use kitsune_core::identity::{ChallengeId, EventId};
use kitsune_db::submissions::{ChallengeStandingEntry, SubmissionRepository};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::{Actor, ApiResult, AppState, ErrorBody};

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub(crate) struct StandingsQuery {
    /// Rank from next_after in the preceding page.
    after: Option<u32>,
}

#[derive(Serialize, ToSchema)]
struct StandingEntry {
    rank: i64,
    competitor_id: Uuid,
    competitor_name: String,
    solved_at: DateTime<Utc>,
    first_solved_at: DateTime<Utc>,
    is_self: bool,
}

impl From<ChallengeStandingEntry> for StandingEntry {
    fn from(row: ChallengeStandingEntry) -> Self {
        Self {
            rank: row.rank,
            competitor_id: row.competitor_id,
            competitor_name: row.competitor_name,
            solved_at: row.solved_at,
            first_solved_at: row.first_solved_at,
            is_self: row.is_self,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub struct StandingsResponse {
    hidden: bool,
    frozen: bool,
    /// Visible solve count. Null when the board is hidden.
    total_solves: Option<i64>,
    entries: Vec<StandingEntry>,
    /// The caller's visible placement, including when it is outside the returned page.
    self_entry: Option<StandingEntry>,
    next_after: Option<i64>,
}

/// Read one page of visible solves in score ledger order.
#[utoipa::path(
    get, path = "/api/v1/events/{event_id}/challenges/{challenge_id}/solves", tag = "scoreboard",
    operation_id = "list_challenge_solves",
    params(("event_id" = Uuid, Path), ("challenge_id" = Uuid, Path), StandingsQuery),
    responses((status = 200, body = StandingsResponse), (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody), (status = 404, body = ErrorBody))
)]
pub(crate) async fn list(
    State(state): State<AppState>,
    actor: Actor,
    Path((event, challenge)): Path<(Uuid, Uuid)>,
    Query(query): Query<StandingsQuery>,
) -> ApiResult<(
    [(axum::http::HeaderName, HeaderValue); 1],
    Json<StandingsResponse>,
)> {
    actor.require("challenge_read")?;
    actor.require("scoreboard_read")?;
    let account = actor.session.account;
    let standings = SubmissionRepository::new(state.db.pool().clone())
        .challenge_standings(
            account.organization_id,
            EventId(event),
            ChallengeId(challenge),
            account.user_id,
            query.after.unwrap_or_default(),
            Utc::now(),
        )
        .await?;
    Ok((
        [(header::CACHE_CONTROL, HeaderValue::from_static("no-store"))],
        Json(StandingsResponse {
            hidden: standings.hidden,
            frozen: standings.frozen,
            total_solves: standings.total,
            entries: standings.entries.into_iter().map(Into::into).collect(),
            self_entry: standings.self_entry.map(Into::into),
            next_after: standings.next_after,
        }),
    ))
}
