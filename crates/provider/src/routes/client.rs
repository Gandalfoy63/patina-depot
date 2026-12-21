//! Launcher endpoints, behind a client key.

use std::time::Instant;

use axum::extract::{Path, Query, Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use patina_core::api::{
    DepotGame, DepotGameDetail, DepotGameFile, DepotSystemFile, DepotSystemFileDetail, MeResponse,
    SetupReportRequest,
};
use patina_core::manifest::{LaunchManifest, SetupManifest};
use patina_core::system::SystemFileKind;
use serde::Deserialize;
use tower::ServiceExt;
use tower_http::services::ServeFile;

use crate::auth::Client;
use crate::db::{self, now_seconds};
use crate::error::{ApiError, ApiResult};
use crate::library;
use crate::state::AppState;

pub const CHECKSUM_HEADER: &str = "x-patina-blake3";

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/me", get(me))
        .route("/games", get(list_games))
        .route("/games/{game_id}", get(game_detail))
        .route("/games/{game_id}/file", get(download_file))
        .route("/games/{game_id}/setup-reports", post(submit_setup_report))
        .route("/system-files", get(list_system_files))
        .route("/system-files/{system_file_id}", get(system_file_detail))
        .route(
            "/system-files/{system_file_id}/file",
            get(download_system_file),
        )
}

async fn me(State(state): State<AppState>, client: Client) -> ApiResult<Json<MeResponse>> {
    let settings = db::load_settings(&state.pool).await?;
    Ok(Json(MeResponse {
        username: client.username,
        display_name: client.display_name,
        depot_name: settings.name,
        depot_version: env!("CARGO_PKG_VERSION").to_owned(),
    }))
}

/// Every game the user may see, in one query: the same rules as
/// `library::is_visible`.
async fn visible_games(pool: &sqlx::SqlitePool, user_id: i64) -> ApiResult<Vec<DepotGame>> {
    let rows = sqlx::query!(
        r#"SELECT g.id AS "id!", g.title, g.platform, g.format, g.version, g.setup, g.updated_at,
                  COALESCE(SUM(f.size_bytes), 0) AS "size_bytes!: i64", COUNT(f.path) AS "file_count!: i64"
           FROM games g JOIN users u ON u.id = ?
           JOIN game_files f ON f.game_id = g.id
           WHERE g.kind = 'game' AND g.status = 'ready' AND g.is_missing = 0
             AND NOT EXISTS (SELECT 1 FROM game_files h WHERE h.game_id = g.id AND h.blake3 IS NULL)
             AND (u.can_see_all_games = 1
                  OR EXISTS (SELECT 1 FROM user_games ug WHERE ug.user_id = u.id AND ug.game_id = g.id))
           GROUP BY g.id
           ORDER BY g.title COLLATE NOCASE"#,
        user_id
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| DepotGame {
            id: row.id,
            title: row.title,
            platform: library::parse_platform(&row.platform),
            format: row.format,
            version: row.version,
            size_bytes: row.size_bytes,
            file_count: u32::try_from(row.file_count).unwrap_or(u32::MAX),
            has_setup: row.setup.is_some(),
            updated_at: row.updated_at,
        })
        .collect())
}

async fn list_games(
    State(state): State<AppState>,
    client: Client,
) -> ApiResult<Json<Vec<DepotGame>>> {
    Ok(Json(visible_games(&state.pool, client.user_id).await?))
}

async fn game_detail(
    State(state): State<AppState>,
    client: Client,
    Path(game_id): Path<String>,
) -> ApiResult<Json<DepotGameDetail>> {
    if !library::is_visible(&state.pool, client.user_id, &game_id).await? {
        return Err(ApiError::NotFound);
    }
    let game = visible_games(&state.pool, client.user_id)
        .await?
        .into_iter()
        .find(|game| game.id == game_id)
        .ok_or(ApiError::NotFound)?;
    let row = sqlx::query!(
        "SELECT executable, arguments, setup FROM games WHERE id = ?",
        game_id
    )
    .fetch_one(&state.pool)
    .await?;
    let files = recorded_files(&state.pool, &game_id).await?;
    let arguments: Vec<String> = serde_json::from_str(&row.arguments).unwrap_or_default();
    let setup: Option<SetupManifest> = row
        .setup
        .as_deref()
        .and_then(|text| serde_json::from_str(text).ok());
    Ok(Json(DepotGameDetail {
        game,
        files,
        launch: LaunchManifest {
            executable: row.executable,
            arguments,
            working_directory: None,
        },
        setup,
    }))
}

/// Every file of a game or system file set, with its checksum. Only called
/// for fully hashed entries.
async fn recorded_files(pool: &sqlx::SqlitePool, game_id: &str) -> ApiResult<Vec<DepotGameFile>> {
    Ok(sqlx::query!(
        r#"SELECT path, size_bytes, blake3 AS "blake3!" FROM game_files WHERE game_id = ? ORDER BY path"#,
        game_id
    )
    .fetch_all(pool)
    .await?
    .into_iter()
    .map(|file| DepotGameFile {
        path: file.path,
        size_bytes: file.size_bytes,
        blake3: file.blake3,
    })
    .collect())
}

#[derive(Debug, Deserialize)]
struct FileQuery {
    path: String,
}

/// Serves one file, with HTTP ranges so a download can resume. Only paths
/// recorded by a scan are served, and only inside the game folder.
async fn download_file(
    State(state): State<AppState>,
    client: Client,
    Path(game_id): Path<String>,
    Query(query): Query<FileQuery>,
    request: Request,
) -> ApiResult<Response> {
    state
        .downloads
        .take(client.key_id, Instant::now())
        .map_err(ApiError::RateLimited)?;
    if !library::is_visible(&state.pool, client.user_id, &game_id).await? {
        return Err(ApiError::NotFound);
    }
    serve_recorded_file(&state, &client, game_id, query.path, request).await
}

/// Serves a file a scan recorded and hashed, for a game or system files the
/// caller has already checked the key may see.
async fn serve_recorded_file(
    state: &AppState,
    client: &Client,
    game_id: String,
    path: String,
    request: Request,
) -> ApiResult<Response> {
    let row = sqlx::query!(
        r#"SELECT g.storage_path, g.folder, f.blake3 AS "blake3!"
           FROM game_files f JOIN games g ON g.id = f.game_id
           WHERE f.game_id = ? AND f.path = ? AND f.blake3 IS NOT NULL"#,
        game_id,
        path
    )
    .fetch_optional(&state.pool)
    .await?
    .ok_or(ApiError::NotFound)?;
    let (storage_path, folder) = (row.storage_path, row.folder);
    let full = tokio::task::spawn_blocking(move || {
        library::resolve_file(&storage_path, &folder, &path)
    })
    .await?
    .ok_or_else(|| {
        tracing::warn!(game = %game_id, "a recorded game file is gone or outside its folder");
        ApiError::NotFound
    })?;

    let mut response = ServeFile::new(full)
        .oneshot(request)
        .await
        .map_err(|error| {
            tracing::error!(%error, "could not serve a game file");
            ApiError::Internal
        })?
        .into_response();
    if !(response.status().is_success()) && response.status() != StatusCode::RANGE_NOT_SATISFIABLE {
        return Err(ApiError::NotFound);
    }
    let headers = response.headers_mut();
    if let Ok(value) = HeaderValue::from_str(&row.blake3) {
        headers.insert(CHECKSUM_HEADER, value);
    }
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    let bytes = headers
        .get(header::CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<i64>().ok())
        .unwrap_or(0);
    let now = now_seconds();
    sqlx::query!(
        "INSERT INTO downloads (user_id, key_id, game_id, bytes, requested_at) VALUES (?, ?, ?, ?, ?)",
        client.user_id,
        client.key_id,
        game_id,
        bytes,
        now
    )
    .execute(&state.pool)
    .await?;
    Ok(response)
}

/// System files the user may download: present, fully hashed, and for a
/// platform the user can play (all games, or one allowed game of it).
async fn visible_system_files(
    pool: &sqlx::SqlitePool,
    user_id: i64,
) -> ApiResult<Vec<(DepotSystemFile, String)>> {
    let rows = sqlx::query!(
        r#"SELECT s.id AS "id!", s.kind, s.platform, s.updated_at,
                  COALESCE(SUM(f.size_bytes), 0) AS "size_bytes!: i64", COUNT(f.path) AS "file_count!: i64"
           FROM games s JOIN users u ON u.id = ?
           JOIN game_files f ON f.game_id = s.id
           WHERE s.kind != 'game' AND s.is_missing = 0
             AND NOT EXISTS (SELECT 1 FROM game_files h WHERE h.game_id = s.id AND h.blake3 IS NULL)
             AND (u.can_see_all_games = 1
                  OR EXISTS (SELECT 1 FROM user_games ug JOIN games g ON g.id = ug.game_id
                             WHERE ug.user_id = u.id AND g.kind = 'game' AND g.platform = s.platform
                               AND g.status = 'ready' AND g.is_missing = 0))
           GROUP BY s.id
           ORDER BY s.kind, s.storage_path"#,
        user_id
    )
    .fetch_all(pool)
    .await?;
    let mut seen = Vec::new();
    let mut files = Vec::new();
    for row in rows {
        let Some(kind) = SystemFileKind::from_text(&row.kind) else {
            continue;
        };
        // One per kind: with the same folder on two storage paths, the first wins.
        if seen.contains(&kind) {
            continue;
        }
        seen.push(kind);
        files.push((
            DepotSystemFile {
                id: row.id,
                kind,
                size_bytes: row.size_bytes,
                file_count: u32::try_from(row.file_count).unwrap_or(u32::MAX),
                updated_at: row.updated_at,
            },
            row.platform,
        ));
    }
    Ok(files)
}

async fn find_system_file(
    state: &AppState,
    client: &Client,
    system_file_id: &str,
) -> ApiResult<DepotSystemFile> {
    visible_system_files(&state.pool, client.user_id)
        .await?
        .into_iter()
        .map(|(file, _)| file)
        .find(|file| file.id == system_file_id)
        .ok_or(ApiError::NotFound)
}

async fn list_system_files(
    State(state): State<AppState>,
    client: Client,
) -> ApiResult<Json<Vec<DepotSystemFile>>> {
    let files = visible_system_files(&state.pool, client.user_id).await?;
    Ok(Json(files.into_iter().map(|(file, _)| file).collect()))
}

async fn system_file_detail(
    State(state): State<AppState>,
    client: Client,
    Path(system_file_id): Path<String>,
) -> ApiResult<Json<DepotSystemFileDetail>> {
    let system_file = find_system_file(&state, &client, &system_file_id).await?;
    let files = recorded_files(&state.pool, &system_file_id).await?;
    Ok(Json(DepotSystemFileDetail { system_file, files }))
}

async fn download_system_file(
    State(state): State<AppState>,
    client: Client,
    Path(system_file_id): Path<String>,
    Query(query): Query<FileQuery>,
    request: Request,
) -> ApiResult<Response> {
    state
        .downloads
        .take(client.key_id, Instant::now())
        .map_err(ApiError::RateLimited)?;
    find_system_file(&state, &client, &system_file_id).await?;
    serve_recorded_file(&state, &client, system_file_id, query.path, request).await
}

const MAX_OPEN_REPORTS_PER_USER: i64 = 20;

async fn submit_setup_report(
    State(state): State<AppState>,
    client: Client,
    Path(game_id): Path<String>,
    Json(request): Json<SetupReportRequest>,
) -> ApiResult<StatusCode> {
    if !library::is_visible(&state.pool, client.user_id, &game_id).await? {
        return Err(ApiError::NotFound);
    }
    request
        .setup
        .validate()
        .map_err(|error| ApiError::InvalidInput(error.to_string()))?;
    if request.setup.steps.is_empty() {
        return Err(ApiError::InvalidInput("Add at least one step.".to_owned()));
    }
    let open = sqlx::query_scalar!(
        "SELECT COUNT(*) FROM setup_reports WHERE user_id = ? AND resolved_at IS NULL",
        client.user_id
    )
    .fetch_one(&state.pool)
    .await?;
    if open >= MAX_OPEN_REPORTS_PER_USER {
        return Err(ApiError::Conflict(
            "You have many setup reports waiting. Ask the Depot owner to review them first."
                .to_owned(),
        ));
    }
    let setup = serde_json::to_string(&request.setup).expect("setup serializes");
    let now = now_seconds();
    sqlx::query!(
        "INSERT INTO setup_reports (game_id, user_id, setup, created_at) VALUES (?, ?, ?, ?)",
        game_id,
        client.user_id,
        setup,
        now
    )
    .execute(&state.pool)
    .await?;
    Ok(StatusCode::CREATED)
}
