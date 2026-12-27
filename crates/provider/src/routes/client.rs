//! Launcher endpoints, behind a client key.

use patina_core::chunks::{FileChunk, FileChunks};
use std::collections::HashMap;
use std::time::Instant;

use axum::extract::{Path, Query, Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures_util::StreamExt;
use patina_core::api::{
    DepotBuild, DepotGame, DepotGameDetail, DepotGameFile, DepotSystemFile, DepotSystemFileDetail,
    DepotTool, DepotToolDetail, MeResponse, PendingGame, SetupReportRequest,
};
use patina_core::manifest::{LaunchManifest, SetupManifest};
use patina_core::soundtrack::{self, DepotSoundtrack, DepotTrack};
use patina_core::system::SystemFileKind;
use serde::Deserialize;
use tower::ServiceExt;
use tower_http::services::ServeFile;

use crate::auth::Client;
use crate::db::{self, now_seconds};
use crate::error::{ApiError, ApiResult};
use crate::library::{self, versions};
use crate::state::AppState;

pub const CHECKSUM_HEADER: &str = "x-patina-blake3";

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/me", get(me))
        .route("/events", get(crate::live::events))
        .route("/games", get(list_games))
        .route("/games/pending", get(pending_games))
        .route("/games/{game_id}", get(game_detail))
        .route("/games/{game_id}/file", get(download_file))
        .route("/games/{game_id}/chunks", get(file_chunks))
        .route("/games/{game_id}/soundtrack", get(soundtrack))
        .route("/games/{game_id}/art/{kind}", get(game_art))
        .route("/games/{game_id}/setup-reports", post(submit_setup_report))
        .route("/tools", get(list_tools))
        .route("/tools/{tool_id}", get(tool_detail))
        .route("/tools/{tool_id}/file", get(download_tool))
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
        quota: crate::quota::quota_usage(&state.pool, client.key_id).await?,
    }))
}

/// One build the user may download.
#[derive(Debug, Clone)]
pub(crate) struct VisibleBuild {
    pub(crate) id: String,
    pub(crate) family_id: String,
    pub(crate) title: String,
    platform: String,
    format: String,
    version: Option<String>,
    has_setup: bool,
    pub(crate) size_bytes: i64,
    file_count: i64,
    added_at: i64,
    updated_at: i64,
}

impl VisibleBuild {
    fn order_key(&self) -> (Option<&str>, i64) {
        (self.version.as_deref(), self.added_at)
    }

    fn to_game(&self) -> DepotGame {
        DepotGame {
            id: self.family_id.clone(),
            build_id: self.id.clone(),
            title: self.title.clone(),
            platform: library::parse_platform(&self.platform),
            format: self.format.clone(),
            version: self.version.clone(),
            size_bytes: self.size_bytes,
            file_count: u32::try_from(self.file_count).unwrap_or(u32::MAX),
            has_setup: self.has_setup,
            updated_at: self.updated_at,
        }
    }
}

/// Every build the user may download: ready, present, fully hashed, and of a
/// game the user was given (or all games). One game when `family_id` is set.
pub(crate) async fn visible_builds(
    pool: &sqlx::SqlitePool,
    user_id: i64,
    family_id: Option<&str>,
) -> ApiResult<Vec<VisibleBuild>> {
    let rows = sqlx::query!(
        r#"SELECT g.id AS "id!", g.family_id, g.title, g.platform, g.format, g.version, g.setup,
                  g.added_at, g.updated_at,
                  COALESCE(SUM(f.size_bytes), 0) AS "size_bytes!: i64", COUNT(*) AS "file_count!: i64"
           FROM games g JOIN users u ON u.id = ?1
           JOIN game_files f ON f.game_id = g.id
           WHERE g.kind = 'game' AND g.status = 'ready' AND g.is_missing = 0
             AND (?2 IS NULL OR g.family_id = ?2)
             AND NOT EXISTS (SELECT 1 FROM game_files h WHERE h.game_id = g.id AND h.blake3 IS NULL)
             AND (u.can_see_all_games = 1
                  OR EXISTS (SELECT 1 FROM user_games ug WHERE ug.user_id = u.id AND ug.game_id = g.family_id))
           GROUP BY g.id"#,
        user_id,
        family_id
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| VisibleBuild {
            id: row.id,
            family_id: row.family_id,
            title: row.title,
            platform: row.platform,
            format: row.format,
            version: row.version,
            has_setup: row.setup.is_some(),
            size_bytes: row.size_bytes,
            file_count: row.file_count,
            added_at: row.added_at,
            updated_at: row.updated_at,
        })
        .collect())
}

/// A build the user may download, without its size: cheap enough to look up
/// for every file of a download.
#[derive(Debug)]
pub(crate) struct AllowedBuild {
    pub(crate) id: String,
    pub(crate) family_id: String,
    version: Option<String>,
    added_at: i64,
}

/// The same builds as [`visible_builds`]. This one never reads a game's files
/// one by one, which made each file of a large game cost as much as the game.
pub(crate) async fn allowed_builds(
    pool: &sqlx::SqlitePool,
    user_id: i64,
    family_id: Option<&str>,
) -> ApiResult<Vec<AllowedBuild>> {
    Ok(sqlx::query_as!(
        AllowedBuild,
        r#"SELECT g.id AS "id!", g.family_id, g.version, g.added_at
           FROM games g JOIN users u ON u.id = ?1
           WHERE g.kind = 'game' AND g.status = 'ready' AND g.is_missing = 0
             AND (?2 IS NULL OR g.family_id = ?2)
             AND EXISTS (SELECT 1 FROM game_files f WHERE f.game_id = g.id)
             AND NOT EXISTS (SELECT 1 FROM game_files h INDEXED BY game_files_unhashed_by_game
                             WHERE h.game_id = g.id AND h.blake3 IS NULL)
             AND (u.can_see_all_games = 1
                  OR EXISTS (SELECT 1 FROM user_games ug WHERE ug.user_id = u.id AND ug.game_id = g.family_id))"#,
        user_id,
        family_id
    )
    .fetch_all(pool)
    .await?)
}

/// The id of the build to serve: the one asked for, else the newest. Not
/// found when the user may not see it.
async fn allowed_build(
    pool: &sqlx::SqlitePool,
    user_id: i64,
    family_id: &str,
    build_id: Option<&str>,
) -> ApiResult<String> {
    let builds = allowed_builds(pool, user_id, Some(family_id)).await?;
    let chosen = match build_id {
        Some(build_id) => builds.into_iter().find(|build| build.id == build_id),
        None => builds.into_iter().max_by(|left, right| {
            versions::compare_builds(
                (left.version.as_deref(), left.added_at),
                (right.version.as_deref(), right.added_at),
            )
        }),
    };
    chosen.map(|build| build.id).ok_or(ApiError::NotFound)
}

/// Builds of one game, newest first.
pub(crate) fn newest_first(mut builds: Vec<VisibleBuild>) -> Vec<VisibleBuild> {
    builds.sort_by(|left, right| versions::compare_builds(right.order_key(), left.order_key()));
    builds
}

/// Every game the user may see, each as its newest build, by title.
async fn visible_games(pool: &sqlx::SqlitePool, user_id: i64) -> ApiResult<Vec<DepotGame>> {
    let mut families: HashMap<String, Vec<VisibleBuild>> = HashMap::new();
    for build in visible_builds(pool, user_id, None).await? {
        families
            .entry(build.family_id.clone())
            .or_default()
            .push(build);
    }
    let mut games: Vec<DepotGame> = families
        .into_values()
        .filter_map(|builds| newest_first(builds).first().map(VisibleBuild::to_game))
        .collect();
    games.sort_by_cached_key(|game| game.title.to_lowercase());
    Ok(games)
}

/// The build to serve: the one asked for, else the newest, with every build
/// of the game newest first. Not found when the user may not see it.
async fn resolve_build(
    pool: &sqlx::SqlitePool,
    user_id: i64,
    family_id: &str,
    build_id: Option<&str>,
) -> ApiResult<(VisibleBuild, Vec<VisibleBuild>)> {
    let builds = newest_first(visible_builds(pool, user_id, Some(family_id)).await?);
    let chosen = match build_id {
        Some(build_id) => builds.iter().find(|build| build.id == build_id),
        None => builds.first(),
    }
    .cloned()
    .ok_or(ApiError::NotFound)?;
    Ok((chosen, builds))
}

async fn list_games(
    State(state): State<AppState>,
    client: Client,
) -> ApiResult<Json<Vec<DepotGame>>> {
    Ok(Json(visible_games(&state.pool, client.user_id).await?))
}

/// Games the user may have once their files are checked. One with another
/// build that is ready is not waiting.
async fn pending_games(
    State(state): State<AppState>,
    client: Client,
) -> ApiResult<Json<Vec<PendingGame>>> {
    let rows = sqlx::query!(
        r#"SELECT g.family_id, g.title, g.platform,
                  SUM(f.size_bytes) AS "size_bytes!: i64",
                  SUM(CASE WHEN f.blake3 IS NULL THEN 0 ELSE f.size_bytes END) AS "checked_bytes!: i64"
           FROM games g JOIN users u ON u.id = ?1
           JOIN game_files f ON f.game_id = g.id
           WHERE g.kind = 'game' AND g.status = 'ready' AND g.is_missing = 0
             AND (u.can_see_all_games = 1
                  OR EXISTS (SELECT 1 FROM user_games ug WHERE ug.user_id = u.id AND ug.game_id = g.family_id))
             AND NOT EXISTS (
                 SELECT 1 FROM games o
                 WHERE o.family_id = g.family_id AND o.status = 'ready' AND o.is_missing = 0
                   AND EXISTS (SELECT 1 FROM game_files h WHERE h.game_id = o.id)
                   AND NOT EXISTS (SELECT 1 FROM game_files h WHERE h.game_id = o.id AND h.blake3 IS NULL))
           GROUP BY g.family_id
           ORDER BY g.title COLLATE NOCASE"#,
        client.user_id
    )
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(
        rows.into_iter()
            .map(|row| PendingGame {
                id: row.family_id,
                title: row.title,
                platform: library::parse_platform(&row.platform),
                size_bytes: row.size_bytes,
                checked_bytes: row.checked_bytes,
            })
            .collect(),
    ))
}

#[derive(Debug, Deserialize)]
struct BuildQuery {
    build: Option<String>,
}

async fn game_detail(
    State(state): State<AppState>,
    client: Client,
    Path(game_id): Path<String>,
    Query(query): Query<BuildQuery>,
) -> ApiResult<Json<DepotGameDetail>> {
    let (build, builds) = resolve_build(
        &state.pool,
        client.user_id,
        &game_id,
        query.build.as_deref(),
    )
    .await?;
    let row = sqlx::query!(
        "SELECT executable, arguments, setup FROM games WHERE id = ?",
        build.id
    )
    .fetch_one(&state.pool)
    .await?;
    let files = recorded_files(&state.pool, &build.id).await?;
    let arguments: Vec<String> = serde_json::from_str(&row.arguments).unwrap_or_default();
    let setup: Option<SetupManifest> = row
        .setup
        .as_deref()
        .and_then(|text| serde_json::from_str(text).ok());
    let newest_id = builds.first().map(|newest| newest.id.clone());
    Ok(Json(DepotGameDetail {
        game: build.to_game(),
        files,
        launch: LaunchManifest {
            executable: row.executable,
            arguments,
            working_directory: None,
        },
        setup,
        builds: builds
            .iter()
            .map(|other| DepotBuild {
                id: other.id.clone(),
                version: other.version.clone(),
                size_bytes: other.size_bytes,
                added_at: other.added_at,
                is_current: Some(&other.id) == newest_id.as_ref(),
            })
            .collect(),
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

/// The audio files of the build's first soundtrack folder, streamed with
/// `/games/{id}/file`. Empty when the build has none.
async fn soundtrack(
    State(state): State<AppState>,
    client: Client,
    Path(game_id): Path<String>,
    Query(query): Query<BuildQuery>,
) -> ApiResult<Json<DepotSoundtrack>> {
    let build_id = allowed_build(
        &state.pool,
        client.user_id,
        &game_id,
        query.build.as_deref(),
    )
    .await?;
    let files = recorded_files(&state.pool, &build_id).await?;
    let sizes: HashMap<&str, i64> = files
        .iter()
        .map(|file| (file.path.as_str(), file.size_bytes))
        .collect();
    let tracks = soundtrack::soundtrack_paths(sizes.keys().copied())
        .into_iter()
        .map(|path| {
            let name = path.rsplit('/').next().unwrap_or(path);
            let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
            DepotTrack {
                path: path.to_owned(),
                title: soundtrack::track_title(stem),
                size_bytes: sizes.get(path).copied().unwrap_or(0),
            }
        })
        .collect();
    Ok(Json(DepotSoundtrack { build_id, tracks }))
}

/// A game's cover, hero or logo, for the people who can see the game.
async fn game_art(
    State(state): State<AppState>,
    client: Client,
    Path((game_id, kind)): Path<(String, String)>,
) -> ApiResult<Response> {
    let build_id = allowed_build(&state.pool, client.user_id, &game_id, None).await?;
    super::library::art_response(&state, &build_id, &kind).await
}

#[derive(Debug, Deserialize)]
struct FileQuery {
    path: String,
    /// A build of the game; the newest when absent.
    build: Option<String>,
}

/// A large file's chunks, so a launcher with an older build fetches only
/// the chunks it lacks. `404` when the file is small or not chunked yet: the
/// launcher then downloads it whole.
async fn file_chunks(
    State(state): State<AppState>,
    client: Client,
    Path(game_id): Path<String>,
    Query(query): Query<FileQuery>,
) -> ApiResult<Json<FileChunks>> {
    let build_id = allowed_build(
        &state.pool,
        client.user_id,
        &game_id,
        query.build.as_deref(),
    )
    .await?;
    let row = sqlx::query!(
        r#"SELECT c.blake3, c.chunks FROM file_chunks c
           JOIN game_files f ON f.game_id = c.game_id AND f.path = c.path AND f.blake3 = c.blake3
           WHERE c.game_id = ? AND c.path = ?"#,
        build_id,
        query.path
    )
    .fetch_optional(&state.pool)
    .await?
    .ok_or(ApiError::NotFound)?;
    let chunks = patina_core::chunks::unpack(&row.chunks).ok_or_else(|| {
        tracing::error!(game = %build_id, "stored chunks are damaged");
        ApiError::Internal
    })?;
    Ok(Json(FileChunks {
        blake3: row.blake3,
        chunks: chunks.iter().map(FileChunk::from).collect(),
    }))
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
    let build_id = allowed_build(
        &state.pool,
        client.user_id,
        &game_id,
        query.build.as_deref(),
    )
    .await?;
    serve_recorded_file(&state, &client, build_id, query.path, request).await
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
    crate::quota::check(&state.pool, client.key_id).await?;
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
    // Counted until the file is sent or given up, to warn before a restart.
    // The length stays known: it is in the headers.
    let downloading = state.run.begin_download();
    Ok(response.map(|body| {
        axum::body::Body::from_stream(body.into_data_stream().inspect(move |_| {
            let _ = &downloading;
        }))
    }))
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
                  OR EXISTS (SELECT 1 FROM user_games ug JOIN games g ON g.family_id = ug.game_id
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

/// The owner's tools, for everyone with a key.
async fn list_tools(
    State(state): State<AppState>,
    _client: Client,
) -> ApiResult<Json<Vec<DepotTool>>> {
    Ok(Json(super::library::load_tools(&state.pool, true).await?))
}

async fn find_tool(state: &AppState, tool_id: &str) -> ApiResult<DepotTool> {
    super::library::load_tools(&state.pool, true)
        .await?
        .into_iter()
        .find(|tool| tool.id == tool_id)
        .ok_or(ApiError::NotFound)
}

async fn tool_detail(
    State(state): State<AppState>,
    _client: Client,
    Path(tool_id): Path<String>,
) -> ApiResult<Json<DepotToolDetail>> {
    let tool = find_tool(&state, &tool_id).await?;
    let files = recorded_files(&state.pool, &tool_id).await?;
    Ok(Json(DepotToolDetail { tool, files }))
}

async fn download_tool(
    State(state): State<AppState>,
    client: Client,
    Path(tool_id): Path<String>,
    Query(query): Query<FileQuery>,
    request: Request,
) -> ApiResult<Response> {
    state
        .downloads
        .take(client.key_id, Instant::now())
        .map_err(ApiError::RateLimited)?;
    find_tool(&state, &tool_id).await?;
    serve_recorded_file(&state, &client, tool_id, query.path, request).await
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
    // A report is about the build the player has: the newest one.
    let build_id = allowed_build(&state.pool, client.user_id, &game_id, None).await?;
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
        build_id,
        client.user_id,
        setup,
        now
    )
    .execute(&state.pool)
    .await?;
    Ok(StatusCode::CREATED)
}
