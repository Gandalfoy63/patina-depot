//! Price history from IsThereAnyDeal (section 8.16). Any key may ask: the
//! answer is public store prices, not a Depot game. Answers are kept per
//! game and country (found for 12 hours, unknown for 7 days), so many
//! launchers asking cost one set of requests.

use std::time::Instant;

use axum::extract::{Query, State};
use axum::routing::get;
use axum::{Json, Router};
use patina_core::prices::{PriceHistory, PriceQuery};

use super::social::invalid;
use crate::auth::Client;
use crate::db::now_seconds;
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

const FOUND_KEPT_SECONDS: i64 = 12 * 60 * 60;
const NOT_FOUND_KEPT_SECONDS: i64 = 7 * 24 * 60 * 60;

pub fn router() -> Router<AppState> {
    Router::new().route("/prices", get(price_history))
}

async fn kept(state: &AppState, cache_key: &str, now: i64) -> ApiResult<Option<PriceHistory>> {
    let Some(row) = sqlx::query!(
        "SELECT answer, fetched_at FROM itad_prices WHERE cache_key = ?",
        cache_key
    )
    .fetch_optional(&state.pool)
    .await?
    else {
        return Ok(None);
    };
    // A stored answer that no longer parses is fetched again.
    let Ok(answer) = serde_json::from_str::<PriceHistory>(&row.answer) else {
        return Ok(None);
    };
    let kept_for = match answer {
        PriceHistory::Found { .. } => FOUND_KEPT_SECONDS,
        _ => NOT_FOUND_KEPT_SECONDS,
    };
    Ok((now - row.fetched_at <= kept_for).then_some(answer))
}

async fn keep(state: &AppState, cache_key: &str, answer: &PriceHistory, now: i64) -> ApiResult<()> {
    let text = serde_json::to_string(answer).map_err(|_| ApiError::Internal)?;
    sqlx::query!(
        "INSERT INTO itad_prices (cache_key, answer, fetched_at) VALUES (?, ?, ?)
         ON CONFLICT (cache_key) DO UPDATE SET answer = excluded.answer, fetched_at = excluded.fetched_at",
        cache_key,
        text,
        now
    )
    .execute(&state.pool)
    .await?;
    Ok(())
}

async fn price_history(
    State(state): State<AppState>,
    client: Client,
    Query(query): Query<PriceQuery>,
) -> ApiResult<Json<PriceHistory>> {
    state
        .downloads
        .take(client.key_id, Instant::now())
        .map_err(ApiError::RateLimited)?;
    if let Some(problem) = query.problem() {
        return Err(invalid(problem));
    }
    let Some(config) = state.config.itad.as_ref() else {
        return Ok(Json(PriceHistory::NotConfigured));
    };
    let cache_key = query.cache_key();
    let now = now_seconds();
    if let Some(answer) = kept(&state, &cache_key, now).await? {
        return Ok(Json(answer));
    }
    match crate::itad::price_history(config, &state.itad, &query, now).await {
        Ok(answer) => {
            keep(&state, &cache_key, &answer, now).await?;
            Ok(Json(answer))
        }
        Err(error) => {
            tracing::warn!(%error, "an IsThereAnyDeal lookup failed");
            Ok(Json(PriceHistory::Unavailable))
        }
    }
}
