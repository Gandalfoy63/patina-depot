//! `/api/v1/admin/diagnostics`: the checks, their text version and the
//! recent log.

use std::sync::Arc;
use std::time::Instant;

use axum::extract::{Query, State};
use axum::http::HeaderMap;
use axum::routing::get;
use axum::{Json, Router};
use patina_core::depot_settings::{DiagnosticsReport, DiagnosticsText, LogLevel, LogLine};
use serde::Deserialize;

use super::settings::{OWNER_BUDGET, locale};
use crate::auth::Owner;
use crate::db::now_seconds;
use crate::diagnostics::{self, Findings};
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

const MAX_SEARCH_CHARS: usize = 100;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/diagnostics", get(last).post(run_again))
        .route("/diagnostics/report", get(text))
        .route("/diagnostics/log", get(log))
}

/// The last findings, or new ones. Only one run at a time: whoever asks
/// meanwhile gets the same.
async fn findings(state: &AppState, is_again: bool) -> ApiResult<Arc<Findings>> {
    let mut last = state.run.last_diagnostics.lock().await;
    if let Some(findings) = last.as_ref().filter(|_| !is_again) {
        return Ok(findings.clone());
    }
    state
        .run
        .diagnostics
        .take(OWNER_BUDGET, Instant::now())
        .map_err(ApiError::RateLimited)?;
    let findings = Arc::new(diagnostics::run(state).await?);
    *last = Some(findings.clone());
    Ok(findings)
}

async fn last(
    State(state): State<AppState>,
    _owner: Owner,
    headers: HeaderMap,
) -> ApiResult<Json<DiagnosticsReport>> {
    let findings = findings(&state, false).await?;
    Ok(Json(diagnostics::report(&findings, locale(&headers))))
}

async fn run_again(
    State(state): State<AppState>,
    _owner: Owner,
    headers: HeaderMap,
) -> ApiResult<Json<DiagnosticsReport>> {
    let findings = findings(&state, true).await?;
    Ok(Json(diagnostics::report(&findings, locale(&headers))))
}

async fn text(
    State(state): State<AppState>,
    _owner: Owner,
    headers: HeaderMap,
) -> ApiResult<Json<DiagnosticsText>> {
    let findings = findings(&state, false).await?;
    let locale = locale(&headers);
    let private = diagnostics::private_values(&state).await?;
    Ok(Json(DiagnosticsText {
        text: diagnostics::text(
            &diagnostics::report(&findings, locale),
            &state.run.logs,
            &private,
            now_seconds() - state.run.started_at,
            locale,
        ),
    }))
}

#[derive(Deserialize)]
struct LogQuery {
    level: Option<LogLevel>,
    search: Option<String>,
}

async fn log(
    State(state): State<AppState>,
    _owner: Owner,
    query: Result<Query<LogQuery>, axum::extract::rejection::QueryRejection>,
) -> ApiResult<Json<Vec<LogLine>>> {
    let Query(query) =
        query.map_err(|_| ApiError::InvalidInput("A level is warning or error.".to_owned()))?;
    let search: Option<String> = query
        .search
        .map(|search| search.trim().chars().take(MAX_SEARCH_CHARS).collect())
        .filter(|search: &String| !search.is_empty());
    Ok(Json(state.run.logs.recent(query.level, search.as_deref())))
}
