//! Patina levels, badges and goals. The launcher works them out and reports
//! them; the Depot keeps the latest and shows it on the profile to whoever
//! may see the person's stats. It also tells the launcher how long the
//! person played with others, which only the Depot knows.

use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::{get, put};
use axum::{Json, Router};
use patina_core::progression::{ProgressionSummary, TogetherMinutes, is_valid_summary};
use sqlx::SqlitePool;

use super::social::invalid;
use crate::auth::Client;
use crate::db::now_seconds;
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/social/progression", put(save))
        .route("/social/progression/together", get(together))
}

async fn save(
    State(state): State<AppState>,
    client: Client,
    Json(summary): Json<ProgressionSummary>,
) -> ApiResult<StatusCode> {
    if !is_valid_summary(&summary) {
        return Err(invalid("The progression is not valid."));
    }
    let text = serde_json::to_string(&summary).map_err(|_| ApiError::Internal)?;
    let now = now_seconds();
    sqlx::query!(
        "INSERT INTO user_progression (user_id, summary, updated_at) VALUES (?, ?, ?)
         ON CONFLICT (user_id) DO UPDATE SET summary = excluded.summary, updated_at = excluded.updated_at",
        client.user_id,
        text,
        now
    )
    .execute(&state.pool)
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Minutes in the viewer's played-together entries, all time.
async fn together(
    State(state): State<AppState>,
    client: Client,
) -> ApiResult<Json<TogetherMinutes>> {
    let minutes = sqlx::query_scalar!(
        r#"SELECT COALESCE(SUM(a.minutes), 0) AS "minutes!: i64"
           FROM activity a JOIN activity_people me ON me.activity_id = a.id AND me.user_id = ?
           WHERE a.kind = 'played_together'"#,
        client.user_id
    )
    .fetch_one(&state.pool)
    .await?;
    Ok(Json(TogetherMinutes { minutes }))
}

/// The stored summary, or `None`; one that no longer reads is left out.
pub async fn summary_of(pool: &SqlitePool, user_id: i64) -> ApiResult<Option<ProgressionSummary>> {
    let text = sqlx::query_scalar!(
        "SELECT summary FROM user_progression WHERE user_id = ?",
        user_id
    )
    .fetch_optional(pool)
    .await?;
    Ok(text.and_then(|text| serde_json::from_str(&text).ok()))
}
