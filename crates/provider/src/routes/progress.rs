//! Progress reports from launchers, and the leaderboards built from them
//! and from the play the Depot saw. Every board applies each person's stats
//! visibility and hidden games for the viewer.

use std::collections::HashMap;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{get, put};
use axum::{Json, Router};
use patina_core::progress::{
    Leaderboard, LeaderboardMetric, LeaderboardPeriod, ProgressReport, is_valid_report, rank,
};
use patina_core::saves::is_valid_game_key;
use serde::Deserialize;
use sqlx::SqlitePool;

use super::groups::{member_role, names, person};
use super::social::{Directory, active_users, invalid};
use crate::auth::Client;
use crate::db::now_seconds;
use crate::error::ApiResult;
use crate::state::AppState;

const SECONDS_PER_MINUTE: i64 = 60;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/social/progress", put(report))
        .route("/social/leaderboard", get(game_leaderboard))
        .route(
            "/social/groups/{group_id}/leaderboard",
            get(group_leaderboard),
        )
}

async fn report(
    State(state): State<AppState>,
    client: Client,
    Json(report): Json<ProgressReport>,
) -> ApiResult<StatusCode> {
    if !is_valid_report(&report) {
        return Err(invalid("The progress report is too large or not valid."));
    }
    let now = now_seconds();
    let mut transaction = state.pool.begin().await?;
    for progress in &report.games {
        let game = &progress.game;
        let title = game.title.trim();
        sqlx::query!(
            "INSERT INTO game_progress (user_id, game_key, game_title, game_platform, achievements_total, beaten_at, reported_at)
             VALUES (?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT (user_id, game_key) DO UPDATE SET
                 game_title = excluded.game_title,
                 achievements_total = MAX(game_progress.achievements_total, excluded.achievements_total),
                 beaten_at = COALESCE(MIN(game_progress.beaten_at, excluded.beaten_at), game_progress.beaten_at, excluded.beaten_at),
                 reported_at = excluded.reported_at",
            client.user_id,
            game.game_key,
            title,
            game.platform,
            progress.achievements_total,
            progress.beaten_at,
            now
        )
        .execute(&mut *transaction)
        .await?;
        for achievement in &progress.unlocked {
            let source = achievement.source.as_str();
            // An unlock in the future is a wrong clock: count it from now.
            let unlocked_at = achievement.unlocked_at.min(now);
            sqlx::query!(
                "INSERT INTO progress_achievements (user_id, game_key, source, api_name, title, points, unlocked_at)
                 VALUES (?, ?, ?, ?, ?, ?, ?)
                 ON CONFLICT (user_id, game_key, source, api_name) DO UPDATE SET
                     title = excluded.title, points = excluded.points,
                     unlocked_at = MIN(progress_achievements.unlocked_at, excluded.unlocked_at)",
                client.user_id,
                game.game_key,
                source,
                achievement.api_name,
                achievement.title,
                achievement.points,
                unlocked_at
            )
            .execute(&mut *transaction)
            .await?;
        }
    }
    transaction.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Each person's score per game since `since`, before privacy.
pub(crate) async fn scores(
    pool: &SqlitePool,
    metric: LeaderboardMetric,
    since: Option<i64>,
    game_key: Option<&str>,
) -> ApiResult<Vec<(i64, String, i64)>> {
    let since = since.unwrap_or(0);
    let now = now_seconds();
    let rows = match metric {
        LeaderboardMetric::Playtime => sqlx::query!(
            r#"SELECT user_id, game_key,
                      SUM(MIN(ended_at, ?3) - MAX(started_at, ?1)) AS "seconds!: i64"
               FROM play_sessions
               WHERE ended_at > ?1 AND (?2 IS NULL OR game_key = ?2)
               GROUP BY user_id, game_key"#,
            since,
            game_key,
            now
        )
        .fetch_all(pool)
        .await?
        .into_iter()
        .map(|row| (row.user_id, row.game_key, row.seconds / SECONDS_PER_MINUTE))
        .collect(),
        LeaderboardMetric::Achievements => sqlx::query!(
            r#"SELECT user_id, game_key, COUNT(*) AS "count!: i64"
               FROM progress_achievements
               WHERE unlocked_at >= ?1 AND (?2 IS NULL OR game_key = ?2)
               GROUP BY user_id, game_key"#,
            since,
            game_key
        )
        .fetch_all(pool)
        .await?
        .into_iter()
        .map(|row| (row.user_id, row.game_key, row.count))
        .collect(),
        LeaderboardMetric::RetroPoints => sqlx::query!(
            r#"SELECT user_id, game_key, COALESCE(SUM(points), 0) AS "points!: i64"
               FROM progress_achievements
               WHERE source = 'retroachievements' AND unlocked_at >= ?1
                 AND (?2 IS NULL OR game_key = ?2)
               GROUP BY user_id, game_key"#,
            since,
            game_key
        )
        .fetch_all(pool)
        .await?
        .into_iter()
        .map(|row| (row.user_id, row.game_key, row.points))
        .collect(),
    };
    Ok(rows)
}

/// Totals per person among `people`, keeping only what the viewer may see.
async fn board(
    pool: &SqlitePool,
    viewer: i64,
    people: &[i64],
    metric: LeaderboardMetric,
    period: LeaderboardPeriod,
    game_key: Option<&str>,
) -> ApiResult<Leaderboard> {
    let directory = Directory::load(pool, viewer).await?;
    let names = names(pool).await?;
    let mut totals: HashMap<i64, i64> = HashMap::new();
    for (user_id, game_key, value) in
        scores(pool, metric, period.since(now_seconds()), game_key).await?
    {
        if !people.contains(&user_id) || directory.hides(user_id, &game_key) {
            continue;
        }
        *totals.entry(user_id).or_default() += value;
    }
    let values = totals
        .into_iter()
        .filter(|(user_id, value)| {
            *value > 0 && directory.allows(*user_id, directory.profile(*user_id).privacy.stats)
        })
        .filter_map(|(user_id, value)| Some((person(&names, user_id)?, value)))
        .collect();
    Ok(Leaderboard {
        metric,
        period,
        entries: rank(values),
    })
}

#[derive(Debug, Deserialize)]
struct BoardQuery {
    metric: LeaderboardMetric,
    period: LeaderboardPeriod,
}

async fn group_leaderboard(
    State(state): State<AppState>,
    client: Client,
    Path(group_id): Path<i64>,
    Query(query): Query<BoardQuery>,
) -> ApiResult<Json<Leaderboard>> {
    member_role(&state.pool, group_id, client.user_id).await?;
    let members = sqlx::query_scalar!(
        "SELECT user_id FROM group_members WHERE group_id = ?",
        group_id
    )
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(
        board(
            &state.pool,
            client.user_id,
            &members,
            query.metric,
            query.period,
            None,
        )
        .await?,
    ))
}

#[derive(Debug, Deserialize)]
struct GameBoardQuery {
    game_key: String,
    metric: LeaderboardMetric,
    period: LeaderboardPeriod,
}

/// One game's board across everyone on the Depot.
async fn game_leaderboard(
    State(state): State<AppState>,
    client: Client,
    Query(query): Query<GameBoardQuery>,
) -> ApiResult<Json<Leaderboard>> {
    if !is_valid_game_key(&query.game_key) {
        return Err(invalid("The game key is not valid."));
    }
    let people: Vec<i64> = active_users(&state.pool)
        .await?
        .into_iter()
        .map(|user| user.id)
        .collect();
    Ok(Json(
        board(
            &state.pool,
            client.user_id,
            &people,
            query.metric,
            query.period,
            Some(&query.game_key),
        )
        .await?,
    ))
}
