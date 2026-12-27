//! `/api/v1/admin`: the owner's library, review queue and dashboard.

use std::collections::HashMap;
use std::path::Path as FsPath;
use std::sync::atomic::Ordering;

use axum::extract::{Path, Query, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use patina_core::api::{
    AdminGame, AdminSystemFile, Dashboard, DepotTool, ExecutableCandidate, GameContents,
    GameStatus, LibraryStatus, MatchKind, PendingWork, PopularGame, SetupReport, UpdateGameRequest,
    UserActivity,
};
use patina_core::manifest::SetupManifest;
use patina_core::platform::Platform;
use patina_core::system::SystemFileKind;
use serde::Deserialize;

use crate::auth::Owner;
use crate::db::now_seconds;
use crate::error::{ApiError, ApiResult};
use crate::library::{self, discover::FoundFile, executables, versions};
use crate::state::AppState;
use crate::validate;

const DASHBOARD_DAYS: i64 = 30;
const SECONDS_PER_DAY: i64 = 24 * 60 * 60;
const POPULAR_GAMES: i64 = 10;
const MAX_ARGUMENTS: usize = 64;
const MAX_VERSION_CHARACTERS: usize = 64;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/library", get(library_status))
        .route("/library/scan", post(start_scan))
        .route("/games", get(list_games))
        .route("/games/{game_id}", patch(update_game).delete(delete_game))
        .route("/games/{game_id}/executables", get(executable_candidates))
        .route("/games/{game_id}/contents", get(game_contents))
        .route("/setup-reports", get(list_setup_reports))
        .route(
            "/setup-reports/{report_id}",
            post(accept_setup_report).delete(dismiss_setup_report),
        )
        .route("/dashboard", get(dashboard))
        .route("/system-files", get(list_system_files))
        .route("/tools", get(list_tools))
        .route("/games/{game_id}/art/{kind}", get(game_art))
}

/// The parts of a game, and what was released for it that is not here.
async fn game_contents(
    State(state): State<AppState>,
    _owner: Owner,
    Path(game_id): Path<String>,
) -> ApiResult<Json<GameContents>> {
    let game = find_game(&state.pool, &game_id).await?;
    Ok(Json(
        crate::contents::of_game(&state.pool, &game.id, game.platform).await?,
    ))
}

/// A picture the Depot found for a game.
async fn game_art(
    State(state): State<AppState>,
    _owner: Owner,
    Path((game_id, kind)): Path<(String, String)>,
) -> ApiResult<Response> {
    art_response(&state, &game_id, &kind).await
}

/// The picture of the game build `game_id` belongs to.
pub(crate) async fn art_response(
    state: &AppState,
    game_id: &str,
    kind: &str,
) -> ApiResult<Response> {
    let row = sqlx::query!(
        "SELECT a.family_id, a.cover, a.hero, a.logo FROM game_art a
         JOIN games g ON g.family_id = a.family_id WHERE g.id = ?",
        game_id
    )
    .fetch_optional(&state.pool)
    .await?
    .ok_or(ApiError::NotFound)?;
    let file = match kind {
        "cover" => row.cover,
        "hero" => row.hero,
        "logo" => row.logo,
        _ => None,
    }
    .ok_or(ApiError::NotFound)?;
    let folder = crate::recognise::art_folder(&state.config.data_dir, &row.family_id)
        .ok_or(ApiError::NotFound)?;
    let bytes = tokio::fs::read(folder.join(&file))
        .await
        .map_err(|_| ApiError::NotFound)?;
    // The type comes from the bytes, never from the service's answer.
    let content_type = match crate::recognise::image_extension(&bytes) {
        Some("jpg") => "image/jpeg",
        Some("png") => "image/png",
        Some("webp") => "image/webp",
        _ => return Err(ApiError::NotFound),
    };
    let headers = [
        (header::CONTENT_TYPE, content_type),
        (header::CACHE_CONTROL, "private, max-age=86400"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ];
    Ok((headers, bytes).into_response())
}

async fn list_tools(
    State(state): State<AppState>,
    _owner: Owner,
) -> ApiResult<Json<Vec<DepotTool>>> {
    Ok(Json(load_tools(&state.pool, false).await?))
}

/// What the tools folder holds, by name. Only what can be downloaded now
/// when `is_ready`.
pub async fn load_tools(pool: &sqlx::SqlitePool, is_ready: bool) -> ApiResult<Vec<DepotTool>> {
    Ok(sqlx::query!(
        r#"SELECT g.id AS "id!", g.title, g.updated_at,
                  COALESCE(SUM(f.size_bytes), 0) AS "size_bytes!: i64",
                  COUNT(f.path) AS "file_count!: i64", COUNT(f.blake3) AS "hashed_count!: i64"
           FROM games g JOIN game_files f ON f.game_id = g.id
           WHERE g.kind = 'tool' AND g.is_missing = 0
           GROUP BY g.id ORDER BY g.title COLLATE NOCASE"#
    )
    .fetch_all(pool)
    .await?
    .into_iter()
    .filter(|row| !is_ready || row.hashed_count == row.file_count)
    .map(|row| DepotTool {
        id: row.id,
        name: row.title,
        size_bytes: row.size_bytes,
        file_count: count(row.file_count),
        updated_at: row.updated_at,
    })
    .collect())
}

async fn load_status(state: &AppState) -> ApiResult<LibraryStatus> {
    let files_to_hash = sqlx::query_scalar!(
        r#"SELECT COUNT(*) AS "count!: i64" FROM game_files f JOIN games g ON g.id = f.game_id
           WHERE f.blake3 IS NULL AND g.is_missing = 0"#
    )
    .fetch_one(&state.pool)
    .await?;
    let paths = state.config.storage_paths.clone();
    let storage = tokio::task::spawn_blocking(move || crate::health::disk_health(&paths)).await?;
    Ok(LibraryStatus {
        is_scanning: state.library.is_scanning.load(Ordering::SeqCst),
        last_scan_at: *state.library.last_scan_at.lock().expect("never poisoned"),
        files_to_hash: u32::try_from(files_to_hash).unwrap_or(u32::MAX),
        storage,
        failures: state
            .library
            .failures
            .lock()
            .expect("never poisoned")
            .clone(),
    })
}

async fn library_status(
    State(state): State<AppState>,
    _owner: Owner,
) -> ApiResult<Json<LibraryStatus>> {
    Ok(Json(load_status(&state).await?))
}

async fn start_scan(State(state): State<AppState>, _owner: Owner) -> StatusCode {
    let scanning = state.clone();
    state.run.spawn(async move {
        library::scan(&scanning).await;
    });
    StatusCode::ACCEPTED
}

/// Every build, review first, with its game's build count and whether it is
/// the build launchers get. One build when `only` is set.
async fn load_games(pool: &sqlx::SqlitePool, only: Option<&str>) -> ApiResult<Vec<AdminGame>> {
    let rows = sqlx::query!(
        r#"SELECT g.id AS "id!", g.family_id, g.title, g.platform, g.format, g.version, g.status, g.match_kind,
                  g.is_missing AS "is_missing: bool", g.executable, g.arguments, g.setup,
                  g.storage_path, g.folder, g.added_at,
                  COALESCE(SUM(f.size_bytes), 0) AS "size_bytes!: i64",
                  COUNT(f.size_bytes) AS "file_count!: i64",
                  COUNT(f.size_bytes) - (SELECT COUNT(*) FROM game_files h
                                         WHERE h.game_id = g.id AND h.blake3 IS NULL) AS "hashed_count!: i64"
           FROM games g LEFT JOIN game_files f ON f.game_id = g.id
           WHERE g.kind = 'game'
             AND (?1 IS NULL OR g.family_id = (SELECT family_id FROM games WHERE id = ?1))
           GROUP BY g.id
           ORDER BY g.status = 'ready', g.title COLLATE NOCASE, g.added_at DESC"#,
        only
    )
    .fetch_all(pool)
    .await?;
    let mut games: Vec<AdminGame> = rows
        .into_iter()
        .map(|row| AdminGame {
            id: row.id,
            title: row.title,
            platform: library::parse_platform(&row.platform),
            format: row.format,
            version: row.version,
            status: library::parse_status(&row.status),
            match_kind: library::parse_match(&row.match_kind),
            is_missing: row.is_missing,
            size_bytes: row.size_bytes,
            file_count: u32::try_from(row.file_count).unwrap_or(u32::MAX),
            hashed_count: u32::try_from(row.hashed_count).unwrap_or(u32::MAX),
            executable: row.executable,
            arguments: serde_json::from_str(&row.arguments).unwrap_or_default(),
            setup: row
                .setup
                .as_deref()
                .and_then(|text| serde_json::from_str(text).ok()),
            location: FsPath::new(&row.storage_path)
                .join(&row.folder)
                .display()
                .to_string(),
            added_at: row.added_at,
            family_id: row.family_id,
            build_count: 0,
            is_current_build: false,
            art: Default::default(),
            contents: Default::default(),
        })
        .collect();
    let art = crate::art::all(pool).await?;
    let mut contents = crate::contents::summaries(pool, only).await?;
    for game in &mut games {
        game.contents = contents.remove(&game.id).unwrap_or_default();
        game.art = art.get(&game.family_id).copied().unwrap_or_default();
    }
    mark_current_builds(&mut games);
    if let Some(only) = only {
        games.retain(|game| game.id == only);
    }
    Ok(games)
}

/// Fills in each build's count and marks the one launchers get: the newest
/// build that is ready, present and hashed, else the newest build.
fn mark_current_builds(games: &mut [AdminGame]) {
    let mut families: HashMap<String, Vec<usize>> = HashMap::new();
    for (index, game) in games.iter().enumerate() {
        families
            .entry(game.family_id.clone())
            .or_default()
            .push(index);
    }
    for indexes in families.values() {
        let is_downloadable = |game: &AdminGame| {
            game.status == GameStatus::Ready
                && !game.is_missing
                && game.file_count > 0
                && game.hashed_count == game.file_count
        };
        let newest = |candidates: &mut dyn Iterator<Item = &usize>| {
            candidates
                .max_by(|left, right| {
                    let (left, right) = (&games[**left], &games[**right]);
                    versions::compare_builds(
                        (left.version.as_deref(), left.added_at),
                        (right.version.as_deref(), right.added_at),
                    )
                })
                .copied()
        };
        let current = newest(
            &mut indexes
                .iter()
                .filter(|index| is_downloadable(&games[**index])),
        )
        .or_else(|| newest(&mut indexes.iter()));
        let count = u32::try_from(indexes.len()).unwrap_or(u32::MAX);
        for index in indexes {
            games[*index].build_count = count;
            games[*index].is_current_build = Some(*index) == current;
        }
    }
}

async fn list_games(
    State(state): State<AppState>,
    _owner: Owner,
) -> ApiResult<Json<Vec<AdminGame>>> {
    Ok(Json(load_games(&state.pool, None).await?))
}

async fn find_game(pool: &sqlx::SqlitePool, game_id: &str) -> ApiResult<AdminGame> {
    load_games(pool, Some(game_id))
        .await?
        .into_iter()
        .next()
        .ok_or(ApiError::NotFound)
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum DeleteScope {
    /// One previous build.
    #[default]
    Build,
    /// The game with all its builds.
    Game,
}

#[derive(Debug, Deserialize)]
struct DeleteQuery {
    #[serde(default)]
    scope: DeleteScope,
}

/// Deletes files from storage, then their records: a previous build, or with
/// `scope=game` the whole game. The build launchers get, and a game's only
/// build, go only with the game.
async fn delete_game(
    State(state): State<AppState>,
    _owner: Owner,
    Path(game_id): Path<String>,
    Query(query): Query<DeleteQuery>,
) -> ApiResult<StatusCode> {
    let build = find_game(&state.pool, &game_id).await?;
    let is_whole_game = query.scope == DeleteScope::Game;
    if !is_whole_game && (build.is_current_build || build.build_count < 2) {
        return Err(ApiError::Conflict(
            "Only a previous build can be deleted without its game.".to_owned(),
        ));
    }
    // A scan running now could record the files again while they go.
    if state.library.is_scanning.swap(true, Ordering::SeqCst) {
        return Err(ApiError::Conflict(
            "The library is being scanned. Try again when it finishes.".to_owned(),
        ));
    }
    // Apart from the request: a page closed in the middle neither stops a long
    // deletion halfway nor leaves the library marked as busy.
    let (sender, receiver) = tokio::sync::oneshot::channel();
    let work_state = state.clone();
    state.run.spawn_until_done(async move {
        let result = if is_whole_game {
            delete_whole_game(&work_state, &build.family_id).await
        } else {
            delete_build(&work_state, &build.id).await
        };
        work_state
            .library
            .is_scanning
            .store(false, Ordering::SeqCst);
        // Also after a failure: some builds may be gone.
        crate::live::library_changed(&work_state);
        match &result {
            Ok(()) => {
                tracing::info!(title = %build.title, version = ?build.version, is_whole_game, "deleted from the library");
            }
            Err(error) => {
                tracing::warn!(title = %build.title, ?error, "a deletion did not finish");
            }
        }
        // Nobody waits any more when the page was closed.
        let _ = sender.send(result);
    });
    receiver
        .await
        .map_err(|_| ApiError::Conflict("The deletion was interrupted. Try again.".to_owned()))??;
    Ok(StatusCode::NO_CONTENT)
}

/// Every build, the one launchers get last: after a failure halfway, people
/// still have it.
async fn delete_whole_game(state: &AppState, family_id: &str) -> ApiResult<()> {
    let mut builds: Vec<AdminGame> = load_games(&state.pool, None)
        .await?
        .into_iter()
        .filter(|game| game.family_id == family_id)
        .collect();
    builds.sort_by_key(|build| build.is_current_build);
    for build in builds {
        delete_build(state, &build.id).await?;
    }
    forget_game(state, family_id).await
}

async fn delete_build(state: &AppState, game_id: &str) -> ApiResult<()> {
    let row = sqlx::query!(
        r#"SELECT storage_path, folder, source_key, is_missing AS "is_missing: bool" FROM games WHERE id = ?"#,
        game_id
    )
    .fetch_one(&state.pool)
    .await?;
    let paths = sqlx::query_scalar!("SELECT path FROM game_files WHERE game_id = ?", game_id)
        .fetch_all(&state.pool)
        .await?;
    let is_shared = sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM games
               WHERE id != ?1 AND storage_path = ?2
                 AND (folder = ?3 OR substr(folder, 1, length(?3) + 1) = ?3 || '/')) AS "is_shared!: bool""#,
        game_id,
        row.storage_path,
        row.folder
    )
    .fetch_one(&state.pool)
    .await?;
    // A game that is a folder goes with everything in it: a file added since
    // the last scan would bring it back at the next one.
    let is_own_folder = row.source_key == row.folder && !is_shared;
    let deleted = tokio::task::spawn_blocking(move || {
        if is_own_folder {
            library::delete_game_folder(&row.storage_path, &row.folder)
        } else {
            library::delete_build_files(&row.storage_path, &row.folder, &paths)
        }
    })
    .await?;
    match deleted {
        Ok(()) => {}
        // Deleted by hand before: only its record is left.
        Err(error) if error.kind() == std::io::ErrorKind::NotFound && row.is_missing => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err(ApiError::Conflict(
                "The game's folder was not found, so nothing was deleted. Check that its disk is connected, or scan the library if you removed it yourself."
                    .to_owned(),
            ));
        }
        Err(error) => {
            tracing::error!(%error, "could not delete a build");
            return Err(ApiError::Conflict(
                "Some files could not be deleted. Check that the storage is writable.".to_owned(),
            ));
        }
    }
    sqlx::query!("DELETE FROM games WHERE id = ?", game_id)
        .execute(&state.pool)
        .await?;
    Ok(())
}

/// Removes what is kept per game once its last build is gone.
async fn forget_game(state: &AppState, family_id: &str) -> ApiResult<()> {
    let now = now_seconds();
    let mut transaction = state.pool.begin().await?;
    sqlx::query!("DELETE FROM user_games WHERE game_id = ?", family_id)
        .execute(&mut *transaction)
        .await?;
    sqlx::query!("DELETE FROM game_metadata WHERE family_id = ?", family_id)
        .execute(&mut *transaction)
        .await?;
    sqlx::query!("DELETE FROM game_art WHERE family_id = ?", family_id)
        .execute(&mut *transaction)
        .await?;
    sqlx::query!(
        "DELETE FROM activity WHERE depot_game_id = ? AND kind IN ('new_game', 'request_fulfilled')",
        family_id
    )
    .execute(&mut *transaction)
    .await?;
    sqlx::query!(
        "UPDATE requests SET game_id = NULL WHERE game_id = ?",
        family_id
    )
    .execute(&mut *transaction)
    .await?;
    sqlx::query!(
        "UPDATE remote_installs SET state = 'cancelled', updated_at = ? WHERE game_id = ? AND state = 'queued'",
        now,
        family_id
    )
    .execute(&mut *transaction)
    .await?;
    transaction.commit().await?;
    if let Some(folder) = crate::recognise::art_folder(&state.config.data_dir, family_id)
        && let Err(error) = tokio::fs::remove_dir_all(&folder).await
        && error.kind() != std::io::ErrorKind::NotFound
    {
        tracing::warn!(%error, "could not delete a deleted game's pictures");
    }
    Ok(())
}

async fn has_file(pool: &sqlx::SqlitePool, game_id: &str, path: &str) -> ApiResult<bool> {
    Ok(sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM game_files WHERE game_id = ? AND path = ?) AS "exists!: bool""#,
        game_id,
        path
    )
    .fetch_one(pool)
    .await?)
}

async fn update_game(
    State(state): State<AppState>,
    _owner: Owner,
    Path(game_id): Path<String>,
    Json(request): Json<UpdateGameRequest>,
) -> ApiResult<Json<AdminGame>> {
    let current = find_game(&state.pool, &game_id).await?;
    let title = match &request.title {
        Some(title) => validate::name(title, "title")?,
        None => current.title.clone(),
    };
    let version = match &request.version {
        Some(version) if version.trim().is_empty() => None,
        Some(version) => {
            let version = version.trim();
            if version.chars().count() > MAX_VERSION_CHARACTERS
                || version.chars().any(char::is_control)
            {
                return Err(ApiError::InvalidInput(
                    "The version is too long or has control characters.".to_owned(),
                ));
            }
            Some(version.to_owned())
        }
        None => current.version.clone(),
    };
    let executable = match &request.executable {
        Some(path) if path.is_empty() => None,
        Some(path) => {
            if !has_file(&state.pool, &game_id, path).await? {
                return Err(ApiError::InvalidInput(
                    "Pick a file of this game as the executable.".to_owned(),
                ));
            }
            Some(path.clone())
        }
        None => current.executable.clone(),
    };
    let arguments = request
        .arguments
        .clone()
        .unwrap_or_else(|| current.arguments.clone());
    if arguments.len() > MAX_ARGUMENTS
        || arguments
            .iter()
            .any(|argument| argument.chars().any(char::is_control))
    {
        return Err(ApiError::InvalidInput(
            "The launch arguments are not valid.".to_owned(),
        ));
    }
    let setup: Option<SetupManifest> = match &request.setup {
        Some(setup) if setup.steps.is_empty() => None,
        Some(setup) => {
            setup
                .validate()
                .map_err(|error| ApiError::InvalidInput(error.to_string()))?;
            Some(setup.clone())
        }
        None => current.setup.clone(),
    };
    let status = request.status.unwrap_or(current.status);
    if status == GameStatus::Ready && current.platform == Platform::Pc && executable.is_none() {
        return Err(ApiError::InvalidInput(
            "Choose the executable before making this game available.".to_owned(),
        ));
    }
    let is_confirmation = request.title.is_some() || request.status == Some(GameStatus::Ready);
    let match_kind = if is_confirmation && current.match_kind == MatchKind::Title {
        MatchKind::Manual
    } else {
        current.match_kind
    };

    let arguments = serde_json::to_string(&arguments).expect("strings serialize");
    let setup = setup.map(|setup| serde_json::to_string(&setup).expect("setup serializes"));
    let status = library::status_text(status);
    let match_kind = library::match_text(match_kind);
    let now = now_seconds();
    let is_version_manual = request.version.is_some();
    let mut transaction = state.pool.begin().await?;
    sqlx::query!(
        "UPDATE games SET version = ?, is_version_manual = MAX(is_version_manual, ?), executable = ?,
             arguments = ?, setup = ?, status = ?, match_kind = ?, updated_at = ?
         WHERE id = ? AND kind = 'game'",
        version,
        is_version_manual,
        executable,
        arguments,
        setup,
        status,
        match_kind,
        now,
        game_id
    )
    .execute(&mut *transaction)
    .await?;
    // Launchers show one title per game: every build carries it.
    sqlx::query!(
        "UPDATE games SET title = ?, updated_at = ? WHERE family_id = ? AND kind = 'game'",
        title,
        now,
        current.family_id
    )
    .execute(&mut *transaction)
    .await?;
    // Hidden or shown, a game is so with all its builds.
    if request.status == Some(GameStatus::Hidden) {
        sqlx::query!(
            "UPDATE games SET status = 'hidden' WHERE family_id = ? AND kind = 'game'",
            current.family_id
        )
        .execute(&mut *transaction)
        .await?;
    } else if request.status.is_some() && current.status == GameStatus::Hidden {
        sqlx::query!(
            "UPDATE games SET status = CASE WHEN platform = 'pc' AND executable IS NULL
                 THEN 'review' ELSE 'ready' END
             WHERE family_id = ? AND kind = 'game' AND status = 'hidden'",
            current.family_id
        )
        .execute(&mut *transaction)
        .await?;
    }
    transaction.commit().await?;
    crate::live::library_changed(&state);
    Ok(Json(find_game(&state.pool, &game_id).await?))
}

async fn executable_candidates(
    State(state): State<AppState>,
    _owner: Owner,
    Path(game_id): Path<String>,
) -> ApiResult<Json<Vec<ExecutableCandidate>>> {
    let game = find_game(&state.pool, &game_id).await?;
    let files: Vec<FoundFile> = sqlx::query!(
        "SELECT path, size_bytes, modified_at FROM game_files WHERE game_id = ?",
        game_id
    )
    .fetch_all(&state.pool)
    .await?
    .into_iter()
    .map(|row| FoundFile {
        path: row.path,
        size_bytes: u64::try_from(row.size_bytes).unwrap_or(0),
        modified_at: row.modified_at,
    })
    .collect();
    Ok(Json(executables::rank(&files, &game.title)))
}

async fn list_setup_reports(
    State(state): State<AppState>,
    _owner: Owner,
) -> ApiResult<Json<Vec<SetupReport>>> {
    let rows = sqlx::query!(
        r#"SELECT r.id AS "id!", r.game_id, g.title, u.username AS "username?", r.setup, r.created_at
           FROM setup_reports r JOIN games g ON g.id = r.game_id
           LEFT JOIN users u ON u.id = r.user_id
           WHERE r.resolved_at IS NULL
           ORDER BY r.created_at"#
    )
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(
        rows.into_iter()
            .filter_map(|row| {
                Some(SetupReport {
                    id: row.id,
                    game_id: row.game_id,
                    game_title: row.title,
                    username: row.username,
                    setup: serde_json::from_str(&row.setup).ok()?,
                    created_at: row.created_at,
                })
            })
            .collect(),
    ))
}

async fn accept_setup_report(
    State(state): State<AppState>,
    _owner: Owner,
    Path(report_id): Path<i64>,
) -> ApiResult<StatusCode> {
    let report = sqlx::query!(
        "SELECT game_id, setup FROM setup_reports WHERE id = ? AND resolved_at IS NULL",
        report_id
    )
    .fetch_optional(&state.pool)
    .await?
    .ok_or(ApiError::NotFound)?;
    let now = now_seconds();
    let mut transaction = state.pool.begin().await?;
    sqlx::query!(
        "UPDATE games SET setup = ?, updated_at = ? WHERE id = ?",
        report.setup,
        now,
        report.game_id
    )
    .execute(&mut *transaction)
    .await?;
    sqlx::query!(
        "UPDATE setup_reports SET resolved_at = ? WHERE game_id = ? AND resolved_at IS NULL",
        now,
        report.game_id
    )
    .execute(&mut *transaction)
    .await?;
    transaction.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn dismiss_setup_report(
    State(state): State<AppState>,
    _owner: Owner,
    Path(report_id): Path<i64>,
) -> ApiResult<StatusCode> {
    let now = now_seconds();
    let dismissed = sqlx::query!(
        "UPDATE setup_reports SET resolved_at = ? WHERE id = ? AND resolved_at IS NULL",
        now,
        report_id
    )
    .execute(&state.pool)
    .await?;
    if dismissed.rows_affected() == 0 {
        return Err(ApiError::NotFound);
    }
    Ok(StatusCode::NO_CONTENT)
}

fn count(value: i64) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

/// Every system file set the scans found, for the owner.
async fn list_system_files(
    State(state): State<AppState>,
    _owner: Owner,
) -> ApiResult<Json<Vec<AdminSystemFile>>> {
    let rows = sqlx::query!(
        r#"SELECT g.id AS "id!", g.kind, g.storage_path, g.folder, g.is_missing AS "is_missing: bool",
                  COALESCE(SUM(f.size_bytes), 0) AS "size_bytes!: i64",
                  COUNT(f.path) AS "file_count!: i64",
                  COUNT(f.blake3) AS "hashed_count!: i64"
           FROM games g LEFT JOIN game_files f ON f.game_id = g.id
           WHERE g.kind NOT IN ('game', 'tool')
           GROUP BY g.id
           ORDER BY g.kind, g.storage_path"#
    )
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(
        rows.into_iter()
            .filter_map(|row| {
                Some(AdminSystemFile {
                    id: row.id,
                    kind: SystemFileKind::from_text(&row.kind)?,
                    location: FsPath::new(&row.storage_path)
                        .join(&row.folder)
                        .display()
                        .to_string(),
                    size_bytes: row.size_bytes,
                    file_count: u32::try_from(row.file_count).unwrap_or(u32::MAX),
                    is_hashed: row.hashed_count == row.file_count,
                    is_missing: row.is_missing,
                })
            })
            .collect(),
    ))
}

async fn dashboard(State(state): State<AppState>, _owner: Owner) -> ApiResult<Json<Dashboard>> {
    let since = now_seconds() - DASHBOARD_DAYS * SECONDS_PER_DAY;
    let users = sqlx::query!(
        r#"SELECT u.id AS "id!", u.username, u.display_name,
                  (SELECT MAX(k.last_seen_at) FROM client_keys k WHERE k.user_id = u.id) AS "last_seen_at: i64",
                  (SELECT COUNT(DISTINCT d.game_id) FROM downloads d WHERE d.user_id = u.id AND d.requested_at >= ?1) AS "downloads!: i64",
                  (SELECT COALESCE(SUM(d.bytes), 0) FROM downloads d WHERE d.user_id = u.id AND d.requested_at >= ?1) AS "bytes!: i64"
           FROM users u ORDER BY u.username"#,
        since
    )
    .fetch_all(&state.pool)
    .await?
    .into_iter()
    .map(|row| UserActivity {
        user_id: row.id,
        username: row.username,
        display_name: row.display_name,
        last_seen_at: row.last_seen_at,
        downloads_30_days: count(row.downloads),
        bytes_30_days: row.bytes,
    })
    .collect();

    let popular = sqlx::query!(
        r#"SELECT g.family_id AS "id!", MAX(g.title) AS "title!: String", MAX(g.platform) AS "platform!: String",
                  COUNT(DISTINCT d.user_id) AS "downloaders!: i64"
           FROM downloads d JOIN games g ON g.id = d.game_id
           WHERE d.requested_at >= ? AND g.kind = 'game'
           GROUP BY g.family_id ORDER BY 4 DESC, g.title LIMIT ?"#,
        since,
        POPULAR_GAMES
    )
    .fetch_all(&state.pool)
    .await?
    .into_iter()
    .map(|row| PopularGame {
        game_id: row.id,
        title: row.title,
        platform: library::parse_platform(&row.platform),
        downloaders: count(row.downloaders),
    })
    .collect();

    let pending = sqlx::query!(
        r#"SELECT
             (SELECT COUNT(*) FROM games WHERE kind = 'game' AND status = 'review' AND is_missing = 0) AS "review!: i64",
             (SELECT COUNT(*) FROM games WHERE kind = 'game' AND platform = 'pc' AND executable IS NULL AND is_missing = 0) AS "no_executable!: i64",
             (SELECT COUNT(*) FROM games WHERE kind = 'game' AND platform = 'pc' AND setup IS NULL AND status = 'ready' AND is_missing = 0) AS "no_setup!: i64",
             (SELECT COUNT(*) FROM setup_reports WHERE resolved_at IS NULL) AS "reports!: i64",
             (SELECT COUNT(*) FROM chat_reports WHERE resolved_at IS NULL) AS "chat_reports!: i64",
             (SELECT COUNT(*) FROM discord_requests) AS "discord_requests!: i64",
             (SELECT COUNT(*) FROM games WHERE kind = 'game' AND is_missing = 0) AS "games!: i64",
             (SELECT COALESCE(SUM(f.size_bytes), 0) FROM game_files f JOIN games g ON g.id = f.game_id WHERE g.is_missing = 0) AS "bytes!: i64""#
    )
    .fetch_one(&state.pool)
    .await?;

    let last_backup_at = match &state.config.backup {
        Some(config) => crate::health::last_backup_at(&config.dir).await,
        None => None,
    };
    Ok(Json(Dashboard {
        users,
        popular,
        pending: PendingWork {
            games_to_review: count(pending.review),
            games_without_executable: count(pending.no_executable),
            games_without_setup: count(pending.no_setup),
            setup_reports: count(pending.reports),
            chat_reports: count(pending.chat_reports),
            discord_requests: count(pending.discord_requests),
            requests_to_approve: crate::requests::count_to_approve(&state.pool).await?,
        },
        library: load_status(&state).await?,
        game_count: count(pending.games),
        library_bytes: pending.bytes,
        alerts: crate::health::open_alerts(&state.pool).await?,
        backup: crate::health::backup_status(&state, last_backup_at),
    }))
}
