//! Challenges for a group (set by its moderators) or the whole Depot (set
//! by the owner in the admin UI). Results are built on every read from
//! reported progress and the play the Depot saw, with each person's stats
//! visibility and hidden games applied for the viewer.

use std::collections::HashMap;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use patina_core::challenges::{
    Challenge, ChallengeGoal, DepotChallenge, ENDED_CHALLENGE_DAYS, MAX_OPEN_CHALLENGES,
    NewChallenge, is_valid_challenge,
};
use patina_core::events::LiveEvent;
use patina_core::feed::PersonRef;
use patina_core::platform::{Platform, merge_key};
use patina_core::progress::{LeaderboardEntry, rank};
use patina_core::social::PresenceGame;
use sqlx::SqlitePool;

use super::groups::{member_role, names, person};
use super::social::{Directory, active_users, invalid};
use crate::auth::{Client, Owner};
use crate::db::now_seconds;
use crate::error::{ApiError, ApiResult};
use crate::live::Audience;
use crate::state::AppState;

const SECONDS_PER_DAY: i64 = 24 * 60 * 60;
const SECONDS_PER_MINUTE: i64 = 60;

pub fn client_router() -> Router<AppState> {
    Router::new()
        .route("/social/challenges", get(visible_challenges))
        .route(
            "/social/groups/{group_id}/challenges",
            post(create_group_challenge),
        )
        .route(
            "/social/challenges/{challenge_id}",
            delete(delete_group_challenge),
        )
}

/// Under `/admin`.
pub fn admin_router() -> Router<AppState> {
    Router::new()
        .route(
            "/challenges",
            get(list_depot_challenges).post(create_depot_challenge),
        )
        .route("/challenges/{challenge_id}", delete(delete_depot_challenge))
        .route("/challenges/games", get(challenge_games))
}

struct ChallengeRow {
    id: i64,
    group_id: Option<i64>,
    group_name: Option<String>,
    created_by: Option<i64>,
    title: String,
    goal: String,
    starts_at: i64,
    ends_at: i64,
}

fn parse_goal(goal: &str) -> Option<ChallengeGoal> {
    // Stored by this module from a validated goal.
    serde_json::from_str(goal).ok()
}

/// Each person's raw result: minutes for playtime, the moment otherwise.
async fn raw_results(
    pool: &SqlitePool,
    goal: &ChallengeGoal,
    starts_at: i64,
    ends_at: i64,
) -> ApiResult<Vec<(i64, String, i64)>> {
    let now = now_seconds();
    let rows = match goal {
        ChallengeGoal::BeatGame { game } => sqlx::query!(
            r#"SELECT user_id, game_key, beaten_at AS "beaten_at!: i64" FROM game_progress
               WHERE game_key = ? AND beaten_at >= ? AND beaten_at <= ?"#,
            game.game_key,
            starts_at,
            ends_at
        )
        .fetch_all(pool)
        .await?
        .into_iter()
        .map(|row| (row.user_id, row.game_key, row.beaten_at))
        .collect(),
        ChallengeGoal::UnlockAchievement { game, api_name, .. } => sqlx::query!(
            "SELECT user_id AS \"user_id!: i64\", game_key AS \"game_key!: String\", MIN(unlocked_at) AS \"unlocked_at!: i64\" FROM progress_achievements
             WHERE game_key = ? AND api_name = ? AND unlocked_at >= ? AND unlocked_at <= ?
             GROUP BY user_id, game_key",
            game.game_key,
            api_name,
            starts_at,
            ends_at
        )
        .fetch_all(pool)
        .await?
        .into_iter()
        .map(|row| (row.user_id, row.game_key, row.unlocked_at))
        .collect(),
        ChallengeGoal::MostPlaytime { game } => {
            let game_key = game.as_ref().map(|game| game.game_key.as_str());
            let until = ends_at.min(now);
            sqlx::query!(
                r#"SELECT user_id, game_key,
                          SUM(MIN(ended_at, ?2) - MAX(started_at, ?1)) AS "seconds!: i64"
                   FROM play_sessions
                   WHERE ended_at > ?1 AND started_at < ?2 AND (?3 IS NULL OR game_key = ?3)
                   GROUP BY user_id, game_key"#,
                starts_at,
                until,
                game_key
            )
            .fetch_all(pool)
            .await?
            .into_iter()
            .map(|row| (row.user_id, row.game_key, row.seconds / SECONDS_PER_MINUTE))
            .collect()
        }
    };
    Ok(rows)
}

async fn results(
    pool: &SqlitePool,
    directory: &Directory,
    names: &HashMap<i64, String>,
    people: &[i64],
    goal: &ChallengeGoal,
    starts_at: i64,
    ends_at: i64,
) -> ApiResult<Vec<LeaderboardEntry>> {
    let mut totals: HashMap<i64, i64> = HashMap::new();
    for (user_id, game_key, value) in raw_results(pool, goal, starts_at, ends_at).await? {
        if !people.contains(&user_id) || directory.hides(user_id, &game_key) {
            continue;
        }
        *totals.entry(user_id).or_default() += value;
    }
    let is_earliest_first = !matches!(goal, ChallengeGoal::MostPlaytime { .. });
    let values: Vec<(PersonRef, i64)> = totals
        .into_iter()
        .filter(|(user_id, value)| {
            *value > 0 && directory.allows(*user_id, directory.profile(*user_id).privacy.stats)
        })
        .filter_map(|(user_id, value)| {
            // Earliest first ranks the negated moment, then restores it.
            let value = if is_earliest_first { -value } else { value };
            Some((person(names, user_id)?, value))
        })
        .collect();
    let mut entries = rank(values);
    if is_earliest_first {
        for entry in &mut entries {
            entry.value = -entry.value;
        }
    }
    Ok(entries)
}

async fn visible_challenges(
    State(state): State<AppState>,
    client: Client,
) -> ApiResult<Json<Vec<Challenge>>> {
    let pool = &state.pool;
    let listed_after = now_seconds() - ENDED_CHALLENGE_DAYS * SECONDS_PER_DAY;
    let rows = sqlx::query_as!(
        ChallengeRow,
        r#"SELECT c.id AS "id!", c.group_id, g.name AS "group_name?", c.created_by, c.title, c.goal,
                  c.starts_at, c.ends_at
           FROM challenges c LEFT JOIN groups g ON g.id = c.group_id
           WHERE c.ends_at > ?1
             AND (c.group_id IS NULL OR EXISTS (
                 SELECT 1 FROM group_members m WHERE m.group_id = c.group_id AND m.user_id = ?2))
           ORDER BY c.ends_at"#,
        listed_after,
        client.user_id
    )
    .fetch_all(pool)
    .await?;
    let directory = Directory::load(pool, client.user_id).await?;
    let names = names(pool).await?;
    let everyone: Vec<i64> = active_users(pool)
        .await?
        .into_iter()
        .map(|user| user.id)
        .collect();
    let mut members: HashMap<i64, (Vec<i64>, bool)> = HashMap::new();
    let mut challenges = Vec::with_capacity(rows.len());
    for row in rows {
        let Some(goal) = parse_goal(&row.goal) else {
            continue;
        };
        let (people, can_moderate) = match row.group_id {
            Some(group_id) => match members.entry(group_id) {
                std::collections::hash_map::Entry::Occupied(entry) => entry.get().clone(),
                std::collections::hash_map::Entry::Vacant(entry) => {
                    let ids = sqlx::query_scalar!(
                        "SELECT user_id FROM group_members WHERE group_id = ?",
                        group_id
                    )
                    .fetch_all(pool)
                    .await?;
                    let role = member_role(pool, group_id, client.user_id).await?;
                    entry.insert((ids, role.can_moderate())).clone()
                }
            },
            None => (everyone.clone(), false),
        };
        challenges.push(Challenge {
            id: row.id,
            group_id: row.group_id,
            group_name: row.group_name,
            results: results(
                pool,
                &directory,
                &names,
                &people,
                &goal,
                row.starts_at,
                row.ends_at,
            )
            .await?,
            can_delete: row.group_id.is_some()
                && (can_moderate || row.created_by == Some(client.user_id)),
            created_by: row.created_by.and_then(|id| person(&names, id)),
            title: row.title,
            goal,
            starts_at: row.starts_at,
            ends_at: row.ends_at,
        });
    }
    Ok(Json(challenges))
}

/// Checks a new challenge and the open-challenge cap of its group or the Depot.
async fn checked(
    pool: &SqlitePool,
    group_id: Option<i64>,
    challenge: &NewChallenge,
) -> ApiResult<String> {
    let now = now_seconds();
    if !is_valid_challenge(challenge, now) {
        return Err(invalid(
            "A challenge needs a one-line title, a goal, and a window of up to 90 days that has not ended.",
        ));
    }
    let open = sqlx::query_scalar!(
        r#"SELECT COUNT(*) AS "count!: i64" FROM challenges WHERE group_id IS ? AND ends_at > ?"#,
        group_id,
        now
    )
    .fetch_one(pool)
    .await?;
    if open >= MAX_OPEN_CHALLENGES {
        return Err(ApiError::Conflict(format!(
            "{MAX_OPEN_CHALLENGES} challenges are open already. Wait for one to end or remove one."
        )));
    }
    serde_json::to_string(&challenge.goal).map_err(|error| {
        tracing::error!(%error, "could not store a challenge goal");
        ApiError::Internal
    })
}

async fn insert(
    pool: &SqlitePool,
    group_id: Option<i64>,
    created_by: Option<i64>,
    challenge: &NewChallenge,
    goal: &str,
) -> ApiResult<i64> {
    let title = challenge.title.trim();
    let now = now_seconds();
    Ok(sqlx::query_scalar!(
        r#"INSERT INTO challenges (group_id, created_by, title, goal, starts_at, ends_at, created_at)
           VALUES (?, ?, ?, ?, ?, ?, ?) RETURNING id AS "id!""#,
        group_id,
        created_by,
        title,
        goal,
        challenge.starts_at,
        challenge.ends_at,
        now
    )
    .fetch_one(pool)
    .await?)
}

async fn announce(state: &AppState, group_id: Option<i64>) -> ApiResult<()> {
    let audience = match group_id {
        Some(group_id) => Audience::Users(
            sqlx::query_scalar!(
                "SELECT user_id FROM group_members WHERE group_id = ?",
                group_id
            )
            .fetch_all(&state.pool)
            .await?,
        ),
        None => Audience::Everyone,
    };
    state.live.publish(audience, LiveEvent::ChallengesChanged);
    Ok(())
}

async fn create_group_challenge(
    State(state): State<AppState>,
    client: Client,
    Path(group_id): Path<i64>,
    Json(challenge): Json<NewChallenge>,
) -> ApiResult<StatusCode> {
    if !member_role(&state.pool, group_id, client.user_id)
        .await?
        .can_moderate()
    {
        return Err(ApiError::NotYours);
    }
    let goal = checked(&state.pool, Some(group_id), &challenge).await?;
    insert(
        &state.pool,
        Some(group_id),
        Some(client.user_id),
        &challenge,
        &goal,
    )
    .await?;
    announce(&state, Some(group_id)).await?;
    Ok(StatusCode::CREATED)
}

/// A group challenge goes with its creator or a moderator; the owner's
/// Depot-wide ones only from the admin UI.
async fn delete_group_challenge(
    State(state): State<AppState>,
    client: Client,
    Path(challenge_id): Path<i64>,
) -> ApiResult<StatusCode> {
    let row = sqlx::query!(
        "SELECT group_id, created_by FROM challenges WHERE id = ?",
        challenge_id
    )
    .fetch_optional(&state.pool)
    .await?
    .ok_or(ApiError::NotFound)?;
    let Some(group_id) = row.group_id else {
        return Err(ApiError::NotYours);
    };
    let role = member_role(&state.pool, group_id, client.user_id).await?;
    if !role.can_moderate() && row.created_by != Some(client.user_id) {
        return Err(ApiError::NotYours);
    }
    sqlx::query!("DELETE FROM challenges WHERE id = ?", challenge_id)
        .execute(&state.pool)
        .await?;
    announce(&state, Some(group_id)).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// The Depot's games, keyed as launchers name them, for the owner's goals.
async fn challenge_games(
    State(state): State<AppState>,
    _owner: Owner,
) -> ApiResult<Json<Vec<PresenceGame>>> {
    let rows = sqlx::query!(
        "SELECT DISTINCT title, platform FROM games WHERE status = 'ready' AND is_missing = 0
         ORDER BY title COLLATE NOCASE"
    )
    .fetch_all(&state.pool)
    .await?;
    let mut games: Vec<PresenceGame> = rows
        .into_iter()
        .filter_map(|row| {
            let platform = Platform::from_folder(&row.platform)?;
            Some(PresenceGame {
                game_key: merge_key(&row.title, platform),
                title: row.title,
                platform: row.platform,
            })
        })
        .collect();
    games.dedup_by(|first, second| first.game_key == second.game_key);
    Ok(Json(games))
}

async fn list_depot_challenges(
    State(state): State<AppState>,
    _owner: Owner,
) -> ApiResult<Json<Vec<DepotChallenge>>> {
    let listed_after = now_seconds() - ENDED_CHALLENGE_DAYS * SECONDS_PER_DAY;
    let rows = sqlx::query!(
        r#"SELECT id AS "id!", title, goal, starts_at, ends_at FROM challenges
           WHERE group_id IS NULL AND ends_at > ? ORDER BY ends_at"#,
        listed_after
    )
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(
        rows.into_iter()
            .filter_map(|row| {
                Some(DepotChallenge {
                    goal: parse_goal(&row.goal)?,
                    id: row.id,
                    title: row.title,
                    starts_at: row.starts_at,
                    ends_at: row.ends_at,
                })
            })
            .collect(),
    ))
}

async fn create_depot_challenge(
    State(state): State<AppState>,
    _owner: Owner,
    Json(challenge): Json<NewChallenge>,
) -> ApiResult<StatusCode> {
    let goal = checked(&state.pool, None, &challenge).await?;
    insert(&state.pool, None, None, &challenge, &goal).await?;
    announce(&state, None).await?;
    Ok(StatusCode::CREATED)
}

async fn delete_depot_challenge(
    State(state): State<AppState>,
    _owner: Owner,
    Path(challenge_id): Path<i64>,
) -> ApiResult<StatusCode> {
    let removed = sqlx::query!(
        "DELETE FROM challenges WHERE id = ? AND group_id IS NULL",
        challenge_id
    )
    .execute(&state.pool)
    .await?;
    if removed.rows_affected() == 0 {
        return Err(ApiError::NotFound);
    }
    announce(&state, None).await?;
    Ok(StatusCode::NO_CONTENT)
}
