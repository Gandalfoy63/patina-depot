//! Compatibility reports: how well a game runs in an emulator. Everyone on
//! the Depot reads them; each person keeps one per game and emulator.

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::routing::get;
use axum::{Json, Router};
use patina_core::compat::{
    CompatRating, CompatReport, CompatReportUpdate, GameCompatibility, is_valid_emulator_id,
    is_valid_report,
};
use patina_core::feed::PersonRef;
use patina_core::saves::is_valid_game_key;
use serde::Deserialize;

use super::social::invalid;
use crate::auth::Client;
use crate::db::now_seconds;
use crate::error::ApiResult;
use crate::state::AppState;

const MAX_REPORTS: i64 = 200;

pub fn router() -> Router<AppState> {
    Router::new().route(
        "/social/compatibility",
        get(reports).put(save_report).delete(delete_report),
    )
}

#[derive(Deserialize)]
struct GameQuery {
    game_key: String,
}

#[derive(Deserialize)]
struct ReportQuery {
    game_key: String,
    emulator_id: String,
}

async fn reports(
    State(state): State<AppState>,
    client: Client,
    Query(query): Query<GameQuery>,
) -> ApiResult<Json<GameCompatibility>> {
    if !is_valid_game_key(&query.game_key) {
        return Err(invalid("The game key is not valid."));
    }
    let rows = sqlx::query!(
        r#"SELECT c.user_id, u.display_name, c.emulator_id, c.rating, c.note, c.updated_at
           FROM compat_reports c JOIN users u ON u.id = c.user_id
           WHERE c.game_key = ? AND u.disabled_at IS NULL
           ORDER BY c.updated_at DESC LIMIT ?"#,
        query.game_key,
        MAX_REPORTS
    )
    .fetch_all(&state.pool)
    .await?;
    let mut compatibility = GameCompatibility {
        reports: Vec::new(),
        mine: Vec::new(),
    };
    for row in rows {
        // Rows are written through `CompatRating`; an unknown one is skipped, not guessed.
        let Some(rating) = CompatRating::parse(&row.rating) else {
            continue;
        };
        let report = CompatReport {
            author: PersonRef {
                id: row.user_id,
                display_name: row.display_name,
            },
            emulator_id: row.emulator_id,
            rating,
            note: row.note,
            updated_at: row.updated_at,
        };
        if row.user_id == client.user_id {
            compatibility.mine.push(report);
        } else {
            compatibility.reports.push(report);
        }
    }
    Ok(Json(compatibility))
}

async fn save_report(
    State(state): State<AppState>,
    client: Client,
    Json(report): Json<CompatReportUpdate>,
) -> ApiResult<StatusCode> {
    if !is_valid_report(&report) {
        return Err(invalid("The report is too long or not valid."));
    }
    let title = report.game.title.trim();
    let note = report.note.trim();
    let rating = report.rating.as_str();
    let now = now_seconds();
    sqlx::query!(
        "INSERT INTO compat_reports (user_id, game_key, game_title, game_platform, emulator_id, rating, note, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8)
         ON CONFLICT (user_id, game_key, emulator_id) DO UPDATE SET game_title = excluded.game_title,
             game_platform = excluded.game_platform, rating = excluded.rating,
             note = excluded.note, updated_at = excluded.updated_at",
        client.user_id,
        report.game.game_key,
        title,
        report.game.platform,
        report.emulator_id,
        rating,
        note,
        now
    )
    .execute(&state.pool)
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn delete_report(
    State(state): State<AppState>,
    client: Client,
    Query(query): Query<ReportQuery>,
) -> ApiResult<StatusCode> {
    if !is_valid_game_key(&query.game_key) || !is_valid_emulator_id(&query.emulator_id) {
        return Err(invalid("The game or emulator is not valid."));
    }
    sqlx::query!(
        "DELETE FROM compat_reports WHERE user_id = ? AND game_key = ? AND emulator_id = ?",
        client.user_id,
        query.game_key,
        query.emulator_id
    )
    .execute(&state.pool)
    .await?;
    Ok(StatusCode::NO_CONTENT)
}
