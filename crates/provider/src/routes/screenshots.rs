//! Screenshots: each person's launchers keep pictures here so their other
//! devices can show them. A key sees only its own person's screenshots.
//! Uploads must be PNG, JPEG or WebP by their first bytes, and are served
//! back with that type only.

use std::path::{Path as FsPath, PathBuf};
use std::time::Instant;

use axum::Json;
use axum::Router;
use axum::body::Body;
use axum::extract::{Path, Query, Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get};
use futures_util::StreamExt;
use patina_core::saves::{is_valid_checksum, is_valid_game_key};
use patina_core::screenshots::{
    DepotScreenshot, ImageFormat, MAX_SCREENSHOT_BYTES, MAX_SCREENSHOT_STORAGE_BYTES,
    SCREENSHOT_CHECKSUM_HEADER, UploadScreenshotQuery,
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

const SCREENSHOTS_DIR: &str = "screenshots";
const PARTIAL_EXTENSION: &str = "partial";
/// Bytes enough to tell PNG, JPEG and WebP apart.
const SNIFF_BYTES: usize = 12;
const MAX_LISTED: i64 = 500;
/// Pictures taken before 2000 or more than a day ahead are a wrong clock.
const EARLIEST_TAKEN_AT: i64 = 946_684_800;
const CLOCK_SLACK_SECONDS: i64 = 24 * 60 * 60;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/screenshots", get(list).post(upload))
        .route("/screenshots/{screenshot_id}", delete(remove))
        .route("/screenshots/{screenshot_id}/file", get(download))
}

#[derive(Deserialize)]
struct ListQuery {
    game_key: Option<String>,
}

fn user_folder(state: &AppState, user_id: i64) -> PathBuf {
    state
        .config
        .data_dir
        .join(SCREENSHOTS_DIR)
        .join(user_id.to_string())
}

fn file_path(state: &AppState, user_id: i64, id: &str, format: ImageFormat) -> PathBuf {
    user_folder(state, user_id).join(format!("{id}.{}", format.extension()))
}

fn internal(error: std::io::Error) -> ApiError {
    tracing::error!(%error, "screenshot storage failed");
    ApiError::Internal
}

fn format_name(format: ImageFormat) -> &'static str {
    match format {
        ImageFormat::Png => "png",
        ImageFormat::Jpeg => "jpeg",
        ImageFormat::Webp => "webp",
    }
}

fn parse_format(name: &str) -> Option<ImageFormat> {
    [ImageFormat::Png, ImageFormat::Jpeg, ImageFormat::Webp]
        .into_iter()
        .find(|format| format_name(*format) == name)
}

/// The person's screenshots, newest first, of one game or all.
async fn list(
    State(state): State<AppState>,
    client: Client,
    Query(query): Query<ListQuery>,
) -> ApiResult<Json<Vec<DepotScreenshot>>> {
    if query
        .game_key
        .as_deref()
        .is_some_and(|key| !is_valid_game_key(key))
    {
        return Err(ApiError::InvalidInput(
            "The game key is not valid.".to_owned(),
        ));
    }
    let rows = sqlx::query!(
        r#"SELECT id AS "id!", game_key, taken_at, size_bytes, format, checksum FROM screenshots
           WHERE user_id = ?1 AND (?2 IS NULL OR game_key = ?2)
           ORDER BY taken_at DESC LIMIT ?3"#,
        client.user_id,
        query.game_key,
        MAX_LISTED
    )
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(
        rows.into_iter()
            .filter_map(|row| {
                Some(DepotScreenshot {
                    format: parse_format(&row.format)?,
                    id: row.id,
                    game_key: row.game_key,
                    taken_at: row.taken_at,
                    size_bytes: row.size_bytes,
                    checksum: row.checksum,
                })
            })
            .collect(),
    ))
}

async fn upload(
    State(state): State<AppState>,
    client: Client,
    Query(query): Query<UploadScreenshotQuery>,
    headers: HeaderMap,
    body: Body,
) -> ApiResult<(StatusCode, Json<DepotScreenshot>)> {
    state
        .downloads
        .take(client.key_id, Instant::now())
        .map_err(ApiError::RateLimited)?;
    if !is_valid_game_key(&query.game_key)
        || query.taken_at < EARLIEST_TAKEN_AT
        || query.taken_at > now_seconds() + CLOCK_SLACK_SECONDS
    {
        return Err(ApiError::InvalidInput(
            "The game or date is not valid.".to_owned(),
        ));
    }
    let checksum = headers
        .get(SCREENSHOT_CHECKSUM_HEADER)
        .and_then(|value| value.to_str().ok())
        .filter(|value| is_valid_checksum(value))
        .ok_or_else(|| ApiError::InvalidInput("The screenshot checksum is missing.".to_owned()))?
        .to_owned();

    // The same picture sent twice (a retry, a second device) is kept once.
    if let Some(existing) = find_by_checksum(&state, client.user_id, &checksum).await? {
        return Ok((StatusCode::OK, Json(existing)));
    }
    let used = used_bytes(&state, client.user_id).await?;
    if used >= MAX_SCREENSHOT_STORAGE_BYTES {
        return Err(ApiError::QuotaReached);
    }

    let folder = user_folder(&state, client.user_id);
    tokio::fs::create_dir_all(&folder).await.map_err(internal)?;
    let id = uuid::Uuid::new_v4().to_string();
    let partial = folder.join(format!("{id}.{PARTIAL_EXTENSION}"));
    let (size, format) = match receive(body, &partial, &checksum).await {
        Ok(received) => received,
        Err(error) => {
            let _ = tokio::fs::remove_file(&partial).await;
            return Err(error);
        }
    };
    let size_bytes = i64::try_from(size).unwrap_or(i64::MAX);
    if used.saturating_add(size_bytes) > MAX_SCREENSHOT_STORAGE_BYTES {
        let _ = tokio::fs::remove_file(&partial).await;
        return Err(ApiError::QuotaReached);
    }
    let target = file_path(&state, client.user_id, &id, format);
    tokio::fs::rename(&partial, &target)
        .await
        .map_err(internal)?;

    let screenshot = DepotScreenshot {
        id,
        game_key: query.game_key,
        taken_at: query.taken_at,
        size_bytes,
        format,
        checksum,
    };
    let name = format_name(format);
    let now = now_seconds();
    let inserted = sqlx::query!(
        "INSERT INTO screenshots (id, user_id, game_key, taken_at, uploaded_at, size_bytes, format, checksum)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        screenshot.id,
        client.user_id,
        screenshot.game_key,
        screenshot.taken_at,
        now,
        screenshot.size_bytes,
        name,
        screenshot.checksum
    )
    .execute(&state.pool)
    .await;
    if let Err(error) = inserted {
        let _ = tokio::fs::remove_file(&target).await;
        // Two uploads of the same picture at once: the other one won.
        if error
            .as_database_error()
            .is_some_and(|error| error.is_unique_violation())
            && let Some(existing) =
                find_by_checksum(&state, client.user_id, &screenshot.checksum).await?
        {
            return Ok((StatusCode::OK, Json(existing)));
        }
        return Err(error.into());
    }
    Ok((StatusCode::CREATED, Json(screenshot)))
}

async fn find_by_checksum(
    state: &AppState,
    user_id: i64,
    checksum: &str,
) -> ApiResult<Option<DepotScreenshot>> {
    let row = sqlx::query!(
        r#"SELECT id AS "id!", game_key, taken_at, size_bytes, format, checksum
           FROM screenshots WHERE user_id = ? AND checksum = ?"#,
        user_id,
        checksum
    )
    .fetch_optional(&state.pool)
    .await?;
    Ok(row.and_then(|row| {
        Some(DepotScreenshot {
            format: parse_format(&row.format)?,
            id: row.id,
            game_key: row.game_key,
            taken_at: row.taken_at,
            size_bytes: row.size_bytes,
            checksum: row.checksum,
        })
    }))
}

async fn used_bytes(state: &AppState, user_id: i64) -> ApiResult<i64> {
    Ok(sqlx::query_scalar!(
        r#"SELECT coalesce(sum(size_bytes), 0) AS "used!: i64" FROM screenshots WHERE user_id = ?"#,
        user_id
    )
    .fetch_one(&state.pool)
    .await?)
}

/// Streams the body to `path`, capped, checks that it starts like an image
/// and that it matches its SHA-256.
async fn receive(body: Body, path: &FsPath, checksum: &str) -> ApiResult<(u64, ImageFormat)> {
    let mut file = tokio::fs::File::create_new(path).await.map_err(internal)?;
    let mut stream = body.into_data_stream();
    let mut hasher = Sha256::new();
    let mut written: u64 = 0;
    let mut header: Vec<u8> = Vec::with_capacity(SNIFF_BYTES);
    while let Some(chunk) = stream.next().await {
        let chunk =
            chunk.map_err(|_| ApiError::InvalidInput("The upload was interrupted.".to_owned()))?;
        written += chunk.len() as u64;
        if written > MAX_SCREENSHOT_BYTES {
            return Err(ApiError::InvalidInput(format!(
                "The screenshot is larger than {} MB.",
                MAX_SCREENSHOT_BYTES / (1024 * 1024)
            )));
        }
        if header.len() < SNIFF_BYTES {
            let wanted = (SNIFF_BYTES - header.len()).min(chunk.len());
            header.extend_from_slice(&chunk[..wanted]);
        }
        hasher.update(&chunk);
        file.write_all(&chunk).await.map_err(internal)?;
    }
    file.sync_all().await.map_err(internal)?;
    let format = ImageFormat::sniff(&header).ok_or_else(|| {
        ApiError::InvalidInput("The file is not a PNG, JPEG or WebP picture.".to_owned())
    })?;
    let actual: String = hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    if actual != checksum {
        return Err(ApiError::InvalidInput(
            "The screenshot does not match its checksum. Try again.".to_owned(),
        ));
    }
    Ok((written, format))
}

async fn owned_format(state: &AppState, user_id: i64, id: &str) -> ApiResult<ImageFormat> {
    if uuid::Uuid::parse_str(id).is_err() {
        return Err(ApiError::NotFound);
    }
    let format = sqlx::query_scalar!(
        "SELECT format FROM screenshots WHERE id = ? AND user_id = ?",
        id,
        user_id
    )
    .fetch_optional(&state.pool)
    .await?
    .ok_or(ApiError::NotFound)?;
    parse_format(&format).ok_or(ApiError::Internal)
}

async fn download(
    State(state): State<AppState>,
    client: Client,
    Path(screenshot_id): Path<String>,
    request: Request,
) -> ApiResult<Response> {
    state
        .downloads
        .take(client.key_id, Instant::now())
        .map_err(ApiError::RateLimited)?;
    let format = owned_format(&state, client.user_id, &screenshot_id).await?;
    let path = file_path(&state, client.user_id, &screenshot_id, format);
    let mut response = ServeFile::new(path)
        .oneshot(request)
        .await
        .map_err(|_| ApiError::Internal)?
        .into_response();
    if response.status() == StatusCode::NOT_FOUND {
        return Err(ApiError::NotFound);
    }
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(format.mime_type()),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    Ok(response)
}

async fn remove(
    State(state): State<AppState>,
    client: Client,
    Path(screenshot_id): Path<String>,
) -> ApiResult<StatusCode> {
    let format = owned_format(&state, client.user_id, &screenshot_id).await?;
    sqlx::query!(
        "DELETE FROM screenshots WHERE id = ? AND user_id = ?",
        screenshot_id,
        client.user_id
    )
    .execute(&state.pool)
    .await?;
    let path = file_path(&state, client.user_id, &screenshot_id, format);
    if let Err(error) = tokio::fs::remove_file(path).await
        && error.kind() != std::io::ErrorKind::NotFound
    {
        tracing::warn!(%error, "could not remove a deleted screenshot");
    }
    Ok(StatusCode::NO_CONTENT)
}

/// Removes a person's screenshots, when the person is deleted.
pub async fn remove_user_screenshots(state: &AppState, user_id: i64) {
    let folder = user_folder(state, user_id);
    if let Err(error) = tokio::fs::remove_dir_all(&folder).await
        && error.kind() != std::io::ErrorKind::NotFound
    {
        tracing::warn!(%error, "could not remove a deleted person's screenshots");
    }
}
