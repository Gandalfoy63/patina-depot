//! Lookups at IGDB, SteamGridDB, Steam, RetroAchievements and mod.io with
//! the owner's keys (section 8.7). Any key may ask: the answers are public
//! data, not Depot games. Answers are kept for a while, so many launchers
//! asking the same thing cost one request.

use std::time::Instant;

use axum::extract::State;
use axum::routing::{get, post};
use axum::{Json, Router};
use patina_core::sources::{DepotSources, SourceAnswer, SourceRequest};
use sha2::{Digest, Sha256};

use super::social::invalid;
use crate::auth::Client;
use crate::db::now_seconds;
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

const MINUTE: i64 = 60;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;
/// Past this many kept answers, the ones that end first are dropped.
const MAX_KEPT: i64 = 20_000;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/sources", get(sources))
        .route("/sources/lookup", post(lookup))
}

async fn sources(State(state): State<AppState>, _client: Client) -> Json<DepotSources> {
    Json(crate::sources::available(&state.config.sources))
}

/// How long an answer is kept, in seconds.
fn kept_for(request: &SourceRequest) -> i64 {
    match request {
        SourceRequest::IgdbGame { .. }
        | SourceRequest::IgdbSeries { .. }
        | SourceRequest::IgdbDetails { .. }
        | SourceRequest::IgdbById { .. }
        | SourceRequest::SteamGridSearch { .. }
        | SourceRequest::SteamGridImages { .. }
        | SourceRequest::SteamSchema { .. }
        | SourceRequest::RetroHashes { .. } => 7 * DAY,
        SourceRequest::ModioGames { .. } | SourceRequest::ModioGame { .. } => DAY,
        SourceRequest::ModioMods { .. } => HOUR,
        SourceRequest::SteamPlayer { .. } | SourceRequest::RetroUser { .. } => HOUR,
        SourceRequest::SteamOwned { .. }
        | SourceRequest::RetroProgress { .. }
        | SourceRequest::RetroRecent { .. } => 5 * MINUTE,
        // Launchers watch for a new unlock every 15 seconds while playing,
        // and mod.io's download addresses end.
        SourceRequest::SteamUnlocks { .. }
        | SourceRequest::ModioMod { .. }
        | SourceRequest::ModioFile { .. } => 0,
    }
}

fn cache_key(request: &SourceRequest) -> ApiResult<String> {
    let text = serde_json::to_vec(request).map_err(|_| ApiError::Internal)?;
    Ok(Sha256::digest(&text)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

async fn kept(state: &AppState, cache_key: &str, now: i64) -> ApiResult<Option<String>> {
    Ok(sqlx::query_scalar!(
        "SELECT body FROM source_answers WHERE cache_key = ? AND expires_at > ?",
        cache_key,
        now
    )
    .fetch_optional(&state.pool)
    .await?)
}

async fn keep(state: &AppState, cache_key: &str, body: &str, now: i64, ends: i64) -> ApiResult<()> {
    sqlx::query!("DELETE FROM source_answers WHERE expires_at <= ?", now)
        .execute(&state.pool)
        .await?;
    sqlx::query!(
        "DELETE FROM source_answers WHERE cache_key IN
             (SELECT cache_key FROM source_answers ORDER BY expires_at DESC LIMIT -1 OFFSET ?)",
        MAX_KEPT
    )
    .execute(&state.pool)
    .await?;
    sqlx::query!(
        "INSERT INTO source_answers (cache_key, body, expires_at) VALUES (?, ?, ?)
         ON CONFLICT (cache_key) DO UPDATE SET body = excluded.body, expires_at = excluded.expires_at",
        cache_key,
        body,
        ends
    )
    .execute(&state.pool)
    .await?;
    Ok(())
}

async fn lookup(
    State(state): State<AppState>,
    client: Client,
    Json(request): Json<SourceRequest>,
) -> ApiResult<Json<SourceAnswer>> {
    state
        .lookups
        .take(client.key_id, Instant::now())
        .map_err(ApiError::RateLimited)?;
    if let Some(problem) = request.problem() {
        return Err(invalid(problem));
    }
    let config = &state.config.sources;
    if !crate::sources::available(config).has(request.service()) {
        return Ok(Json(SourceAnswer::NotConfigured));
    }
    let now = now_seconds();
    let kept_for = kept_for(&request);
    let cache_key = cache_key(&request)?;
    if kept_for > 0
        && let Some(body) = kept(&state, &cache_key, now).await?
    {
        return Ok(Json(SourceAnswer::Found { body }));
    }
    let answer = state.sources.lookup(config, &request).await;
    if kept_for > 0
        && let SourceAnswer::Found { body } = &answer
    {
        keep(&state, &cache_key, body, now, now + kept_for).await?;
    }
    Ok(Json(answer))
}
