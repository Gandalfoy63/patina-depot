//! Save snapshots: each person's launchers upload a game's saves after
//! playing and fetch the newest before playing elsewhere. A key sees only
//! its own person's snapshots. Archives are checked (size, checksum, index)
//! but never extracted on the Depot.

use std::path::{Path as FsPath, PathBuf};
use std::time::Instant;

use axum::Json;
use axum::Router;
use axum::body::Body;
use axum::extract::{Path, Query, Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use futures_util::StreamExt;
use patina_core::saves::{
    MAX_SAVE_SNAPSHOT_BYTES, SAVE_CHECKSUM_HEADER, SAVE_SNAPSHOTS_KEPT, SaveSnapshot,
    UploadSaveQuery, is_valid_checksum, is_valid_device_name, is_valid_game_key,
};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;
use tower::ServiceExt;
use tower_http::services::ServeFile;

use crate::auth::Client;
use crate::db::now_seconds;
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

const SAVES_DIR: &str = "saves";
const PARTIAL_EXTENSION: &str = "partial";
/// Playtime beyond a century of minutes is a mistake.
const MAX_PLAYTIME_MINUTES: i64 = 100 * 365 * 24 * 60;
const MAX_FILE_COUNT: i64 = 20_000;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/saves", get(list).post(upload))
        .route("/saves/{snapshot_id}/file", get(download))
}

#[derive(Deserialize)]
struct ListQuery {
    game_key: String,
}

fn user_folder(state: &AppState, user_id: i64) -> PathBuf {
    state
        .config
        .data_dir
        .join(SAVES_DIR)
        .join(user_id.to_string())
}

fn archive_path(state: &AppState, user_id: i64, snapshot_id: &str) -> PathBuf {
    user_folder(state, user_id).join(format!("{snapshot_id}.zip"))
}

async fn list(
    State(state): State<AppState>,
    client: Client,
    Query(query): Query<ListQuery>,
) -> ApiResult<Json<Vec<SaveSnapshot>>> {
    if !is_valid_game_key(&query.game_key) {
        return Err(ApiError::InvalidInput(
            "The game key is not valid.".to_owned(),
        ));
    }
    let snapshots = sqlx::query_as!(
        SaveSnapshot,
        r#"SELECT id, game_key, created_at, saved_at, device_name, playtime_minutes, file_count,
                  size_bytes, checksum
           FROM save_snapshots WHERE user_id = ? AND game_key = ?
           ORDER BY saved_at DESC, created_at DESC"#,
        client.user_id,
        query.game_key
    )
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(snapshots))
}

fn validate(query: &UploadSaveQuery) -> ApiResult<()> {
    let is_valid = is_valid_game_key(&query.game_key)
        && is_valid_device_name(&query.device_name)
        && (0..=MAX_PLAYTIME_MINUTES).contains(&query.playtime_minutes)
        && (1..=MAX_FILE_COUNT).contains(&query.file_count)
        && query.saved_at >= 0;
    if is_valid {
        Ok(())
    } else {
        Err(ApiError::InvalidInput(
            "The snapshot details are not valid.".to_owned(),
        ))
    }
}

async fn upload(
    State(state): State<AppState>,
    client: Client,
    Query(query): Query<UploadSaveQuery>,
    headers: HeaderMap,
    body: Body,
) -> ApiResult<(StatusCode, Json<SaveSnapshot>)> {
    state
        .downloads
        .take(client.key_id, Instant::now())
        .map_err(ApiError::RateLimited)?;
    validate(&query)?;
    let checksum = headers
        .get(SAVE_CHECKSUM_HEADER)
        .and_then(|value| value.to_str().ok())
        .filter(|value| is_valid_checksum(value))
        .ok_or_else(|| ApiError::InvalidInput("The snapshot checksum is missing.".to_owned()))?
        .to_owned();

    // The same snapshot sent twice (a retry) is stored once.
    let existing = sqlx::query_as!(
        SaveSnapshot,
        r#"SELECT id, game_key, created_at, saved_at, device_name, playtime_minutes, file_count,
                  size_bytes, checksum
           FROM save_snapshots WHERE user_id = ? AND game_key = ? AND checksum = ?"#,
        client.user_id,
        query.game_key,
        checksum
    )
    .fetch_optional(&state.pool)
    .await?;
    if let Some(snapshot) = existing {
        return Ok((StatusCode::OK, Json(snapshot)));
    }

    let folder = user_folder(&state, client.user_id);
    tokio::fs::create_dir_all(&folder).await.map_err(internal)?;
    let snapshot_id = uuid::Uuid::new_v4().to_string();
    let partial = folder.join(format!("{snapshot_id}.{PARTIAL_EXTENSION}"));
    let received = receive(body, &partial, &checksum).await;
    let size_bytes = match received {
        Ok(size) => size,
        Err(error) => {
            let _ = tokio::fs::remove_file(&partial).await;
            return Err(error);
        }
    };
    let check_path = partial.clone();
    let index =
        tokio::task::spawn_blocking(move || patina_saves::snapshot::read_index(&check_path))
            .await
            .map_err(|_| ApiError::Internal)?;
    if index.is_err() {
        let _ = tokio::fs::remove_file(&partial).await;
        return Err(ApiError::InvalidInput(
            "The file is not a Patina save snapshot.".to_owned(),
        ));
    }
    let target = archive_path(&state, client.user_id, &snapshot_id);
    tokio::fs::rename(&partial, &target)
        .await
        .map_err(internal)?;

    let snapshot = SaveSnapshot {
        id: snapshot_id,
        game_key: query.game_key,
        created_at: now_seconds(),
        saved_at: query.saved_at,
        device_name: query.device_name.trim().to_owned(),
        playtime_minutes: query.playtime_minutes,
        file_count: query.file_count,
        size_bytes: i64::try_from(size_bytes).unwrap_or(i64::MAX),
        checksum,
    };
    let inserted = sqlx::query!(
        "INSERT INTO save_snapshots (id, user_id, game_key, created_at, saved_at, device_name,
             playtime_minutes, file_count, size_bytes, checksum)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        snapshot.id,
        client.user_id,
        snapshot.game_key,
        snapshot.created_at,
        snapshot.saved_at,
        snapshot.device_name,
        snapshot.playtime_minutes,
        snapshot.file_count,
        snapshot.size_bytes,
        snapshot.checksum
    )
    .execute(&state.pool)
    .await;
    if let Err(error) = inserted {
        let _ = tokio::fs::remove_file(&target).await;
        return Err(error.into());
    }
    prune(&state, client.user_id, &snapshot.game_key).await?;
    Ok((StatusCode::CREATED, Json(snapshot)))
}

/// Streams the body to `path`, capped, and checks its SHA-256.
async fn receive(body: Body, path: &FsPath, checksum: &str) -> ApiResult<u64> {
    let too_large = || {
        ApiError::InvalidInput(format!(
            "The snapshot is larger than {} MB.",
            MAX_SAVE_SNAPSHOT_BYTES / 1_000_000
        ))
    };
    let mut file = tokio::fs::File::create_new(path).await.map_err(internal)?;
    let mut stream = body.into_data_stream();
    let mut hasher = Sha256::new();
    let mut written: u64 = 0;
    while let Some(chunk) = stream.next().await {
        let chunk =
            chunk.map_err(|_| ApiError::InvalidInput("The upload was interrupted.".to_owned()))?;
        written += chunk.len() as u64;
        if written > MAX_SAVE_SNAPSHOT_BYTES {
            return Err(too_large());
        }
        hasher.update(&chunk);
        file.write_all(&chunk).await.map_err(internal)?;
    }
    file.sync_all().await.map_err(internal)?;
    let actual: String = hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    if actual != checksum {
        return Err(ApiError::InvalidInput(
            "The snapshot does not match its checksum. Try again.".to_owned(),
        ));
    }
    Ok(written)
}

/// Keeps the newest snapshots of a game for a person.
async fn prune(state: &AppState, user_id: i64, game_key: &str) -> ApiResult<()> {
    let old = sqlx::query_scalar!(
        "SELECT id FROM save_snapshots WHERE user_id = ? AND game_key = ?
         ORDER BY saved_at DESC, created_at DESC LIMIT -1 OFFSET ?",
        user_id,
        game_key,
        SAVE_SNAPSHOTS_KEPT
    )
    .fetch_all(&state.pool)
    .await?;
    for snapshot_id in old {
        sqlx::query!("DELETE FROM save_snapshots WHERE id = ?", snapshot_id)
            .execute(&state.pool)
            .await?;
        if let Err(error) = tokio::fs::remove_file(archive_path(state, user_id, &snapshot_id)).await
        {
            tracing::warn!(%error, "could not remove an old save snapshot");
        }
    }
    Ok(())
}

async fn download(
    State(state): State<AppState>,
    client: Client,
    Path(snapshot_id): Path<String>,
    request: Request,
) -> ApiResult<Response> {
    state
        .downloads
        .take(client.key_id, Instant::now())
        .map_err(ApiError::RateLimited)?;
    if uuid::Uuid::parse_str(&snapshot_id).is_err() {
        return Err(ApiError::NotFound);
    }
    let checksum = sqlx::query_scalar!(
        "SELECT checksum FROM save_snapshots WHERE id = ? AND user_id = ?",
        snapshot_id,
        client.user_id
    )
    .fetch_optional(&state.pool)
    .await?
    .ok_or(ApiError::NotFound)?;
    let path = archive_path(&state, client.user_id, &snapshot_id);
    let mut response = ServeFile::new(path)
        .oneshot(request)
        .await
        .map_err(|_| ApiError::Internal)?
        .into_response();
    if response.status() == StatusCode::NOT_FOUND {
        return Err(ApiError::NotFound);
    }
    if let Ok(value) = HeaderValue::from_str(&checksum) {
        response.headers_mut().insert(SAVE_CHECKSUM_HEADER, value);
    }
    Ok(response)
}

/// Removes a person's snapshot folder, when the person is deleted.
pub async fn remove_user_saves(state: &AppState, user_id: i64) {
    let folder = user_folder(state, user_id);
    if let Err(error) = tokio::fs::remove_dir_all(&folder).await
        && error.kind() != std::io::ErrorKind::NotFound
    {
        tracing::warn!(%error, "could not remove a deleted person's save snapshots");
    }
}

fn internal(error: std::io::Error) -> ApiError {
    tracing::error!(%error, "save snapshot storage error");
    ApiError::Internal
}
