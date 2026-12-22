//! Shared emulator data (section 8.14): shader caches and per-game emulator
//! settings. Everyone with a key reads them, like modpacks; only the
//! uploader or author removes or changes theirs.
//!
//! Caches are stored as uploaded and never opened here: the launcher checks
//! the BLAKE3 sum and unpacks them with its archive limits. There is no
//! size limit per cache (the owner's choice); an upload stops at the
//! person's allowance, when the owner set one, and when the Depot's disk is
//! almost full. A cache is listed only for the emulator version it was made
//! with, and for driver-specific caches only for the same GPU family.

use std::path::PathBuf;
use std::time::Instant;

use axum::body::Body;
use axum::extract::{Path, Query, Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, put};
use axum::{Json, Router};
use futures_util::StreamExt;
use patina_core::api::Rating;
use patina_core::emulator_data::{
    ConfigVariant, EmulatorConfig, GpuFamily, GpuVendor, NewEmulatorConfig,
    SHADER_CACHE_CHECKSUM_HEADER, ShaderCache, ShaderCacheQuery, ShaderCacheUpload,
    is_valid_blake3, is_valid_config, is_valid_emulator_id, is_valid_emulator_version,
    is_valid_gpu_driver, is_valid_serial,
};
use serde::Deserialize;
use tokio::io::AsyncWriteExt;
use tower::ServiceExt;
use tower_http::services::ServeFile;

use super::social::invalid;
use crate::auth::Client;
use crate::db::now_seconds;
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

const CACHES_DIR: &str = "shader-caches";
const PARTIAL_EXTENSION: &str = "partial";
const MAX_CACHES_LISTED: i64 = 50;
const MAX_CONFIGS_LISTED: i64 = 100;
/// Settings one person may keep on the Depot.
const MAX_CONFIGS_PER_PERSON: i64 = 200;

/// Small requests, under the JSON body limit.
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/shader-caches", get(list_caches))
        .route(
            "/shader-caches/{cache_id}",
            axum::routing::delete(remove_cache),
        )
        .route("/shader-caches/{cache_id}/file", get(download_cache))
        .route("/emulator-configs", get(list_configs).post(create_config))
        .route(
            "/emulator-configs/{config_id}",
            put(update_config).delete(remove_config),
        )
        .route("/emulator-configs/{config_id}/rating", put(rate_config))
}

/// Cache uploads: the body streams to disk, outside the JSON body limit.
pub fn upload_router() -> Router<AppState> {
    Router::new().route("/shader-caches", axum::routing::post(upload_cache))
}

fn internal(error: std::io::Error) -> ApiError {
    tracing::error!(%error, "shader cache storage failed");
    ApiError::Internal
}

fn cache_path(state: &AppState, cache_id: i64) -> PathBuf {
    state
        .config
        .data_dir
        .join(CACHES_DIR)
        .join(format!("{cache_id}.cache"))
}

struct CacheRow {
    id: i64,
    user_id: i64,
    display_name: String,
    emulator_id: String,
    emulator_version: String,
    serial: String,
    gpu_vendor: Option<String>,
    gpu_driver: Option<String>,
    size_bytes: i64,
    blake3: String,
    created_at: i64,
}

impl CacheRow {
    fn cache(self, viewer_id: i64) -> ShaderCache {
        let gpu = self
            .gpu_vendor
            .as_deref()
            .and_then(GpuVendor::parse)
            .zip(self.gpu_driver)
            .map(|(vendor, driver)| GpuFamily { vendor, driver });
        ShaderCache {
            id: self.id,
            emulator_id: self.emulator_id,
            emulator_version: self.emulator_version,
            serial: self.serial,
            gpu,
            size_bytes: self.size_bytes,
            blake3: self.blake3,
            uploader_name: self.display_name,
            is_mine: self.user_id == viewer_id,
            created_at: self.created_at,
        }
    }
}

/// Caches that fit the asking computer: same emulator version, and the same
/// GPU family for driver-specific ones. Newest first.
async fn list_caches(
    State(state): State<AppState>,
    client: Client,
    Query(query): Query<ShaderCacheQuery>,
) -> ApiResult<Json<Vec<ShaderCache>>> {
    if !is_valid_emulator_id(&query.emulator_id)
        || !is_valid_emulator_version(&query.emulator_version)
        || !is_valid_serial(&query.serial)
        || !is_valid_gpu_driver(&query.gpu_driver)
    {
        return Err(invalid("The emulator, game or GPU is not valid."));
    }
    let vendor = query.gpu_vendor.as_str();
    let rows = sqlx::query_as!(
        CacheRow,
        r#"SELECT c.id AS "id!", c.user_id, u.display_name, c.emulator_id, c.emulator_version,
                  c.serial, c.gpu_vendor, c.gpu_driver, c.size_bytes, c.blake3, c.created_at
           FROM shader_caches c JOIN users u ON u.id = c.user_id
           WHERE c.emulator_id = ? AND c.emulator_version = ? AND c.serial = ?
             AND u.disabled_at IS NULL
             AND (c.gpu_vendor IS NULL OR (c.gpu_vendor = ? AND c.gpu_driver = ?))
           ORDER BY c.created_at DESC, c.id DESC
           LIMIT ?"#,
        query.emulator_id,
        query.emulator_version,
        query.serial,
        vendor,
        query.gpu_driver,
        MAX_CACHES_LISTED
    )
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(
        rows.into_iter()
            .map(|row| row.cache(client.user_id))
            .collect(),
    ))
}

async fn find_cache(state: &AppState, viewer_id: i64, cache_id: i64) -> ApiResult<ShaderCache> {
    let row = sqlx::query_as!(
        CacheRow,
        r#"SELECT c.id AS "id!", c.user_id, u.display_name, c.emulator_id, c.emulator_version,
                  c.serial, c.gpu_vendor, c.gpu_driver, c.size_bytes, c.blake3, c.created_at
           FROM shader_caches c JOIN users u ON u.id = c.user_id
           WHERE c.id = ? AND u.disabled_at IS NULL"#,
        cache_id
    )
    .fetch_optional(&state.pool)
    .await?
    .ok_or(ApiError::NotFound)?;
    Ok(row.cache(viewer_id))
}

fn is_valid_upload(upload: &ShaderCacheUpload) -> bool {
    let is_gpu_ok = match (&upload.gpu_vendor, &upload.gpu_driver) {
        (None, None) => true,
        (Some(_), Some(driver)) => is_valid_gpu_driver(driver),
        _ => false,
    };
    is_valid_emulator_id(&upload.emulator_id)
        && is_valid_emulator_version(&upload.emulator_version)
        && is_valid_serial(&upload.serial)
        && is_gpu_ok
}

/// Whether `extra` more bytes leave the data disk above the low mark.
pub(crate) async fn has_room(state: &AppState, extra: u64) -> ApiResult<bool> {
    let data_dir = state.config.data_dir.clone();
    let health = tokio::task::spawn_blocking(move || {
        crate::health::disk_health(std::slice::from_ref(&data_dir))
    })
    .await
    .map_err(|_| ApiError::Internal)?;
    let Some(mut disk) = health.into_iter().next() else {
        return Ok(true);
    };
    let extra = i64::try_from(extra).unwrap_or(i64::MAX);
    disk.free_bytes = disk.free_bytes.map(|free| free.saturating_sub(extra));
    Ok(!crate::health::is_disk_low(&disk))
}

/// Shader caches and save states this person keeps on the Depot.
async fn used_bytes(state: &AppState, user_id: i64) -> ApiResult<i64> {
    Ok(sqlx::query_scalar!(
        r#"SELECT (SELECT coalesce(sum(size_bytes), 0) FROM shader_caches WHERE user_id = ?1)
                + (SELECT coalesce(sum(size_bytes), 0) FROM shared_save_states WHERE sender_id = ?1)
           AS "used!: i64""#,
        user_id
    )
    .fetch_one(&state.pool)
    .await?)
}

/// What this person may still upload, or `None` without an allowance.
pub(crate) async fn allowance_left(state: &AppState, user_id: i64) -> ApiResult<Option<u64>> {
    let Some(allowance) = state.config.shared_upload_bytes else {
        return Ok(None);
    };
    let used = u64::try_from(used_bytes(state, user_id).await?).unwrap_or(0);
    Ok(Some(allowance.saturating_sub(used)))
}

async fn upload_cache(
    State(state): State<AppState>,
    client: Client,
    Query(upload): Query<ShaderCacheUpload>,
    headers: HeaderMap,
    body: Body,
) -> ApiResult<(StatusCode, Json<ShaderCache>)> {
    state
        .downloads
        .take(client.key_id, Instant::now())
        .map_err(ApiError::RateLimited)?;
    if !is_valid_upload(&upload) {
        return Err(invalid("The emulator, game or GPU is not valid."));
    }
    let checksum = headers
        .get(SHADER_CACHE_CHECKSUM_HEADER)
        .and_then(|value| value.to_str().ok())
        .filter(|value| is_valid_blake3(value))
        .ok_or_else(|| invalid("The cache checksum is missing."))?
        .to_owned();
    let declared = headers
        .get(header::CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(0);

    let left = allowance_left(&state, client.user_id).await?;
    if left.is_some_and(|left| left == 0 || declared > left) {
        return Err(ApiError::SharingAllowanceReached);
    }
    if !has_room(&state, declared).await? {
        return Err(ApiError::StorageFull);
    }

    let folder = state.config.data_dir.join(CACHES_DIR);
    tokio::fs::create_dir_all(&folder).await.map_err(internal)?;
    let partial = folder.join(format!("{}.{PARTIAL_EXTENSION}", uuid::Uuid::new_v4()));
    let received = receive(body, &partial, &checksum, left).await;
    let size = match received {
        Ok(size) => size,
        Err(error) => {
            let _ = tokio::fs::remove_file(&partial).await;
            return Err(error);
        }
    };
    if !has_room(&state, 0).await? {
        let _ = tokio::fs::remove_file(&partial).await;
        return Err(ApiError::StorageFull);
    }

    let size_bytes = i64::try_from(size).unwrap_or(i64::MAX);
    let vendor = upload.gpu_vendor.map(GpuVendor::as_str);
    let now = now_seconds();
    let inserted = sqlx::query_scalar!(
        r#"INSERT INTO shader_caches (user_id, emulator_id, emulator_version, serial, gpu_vendor,
               gpu_driver, size_bytes, blake3, created_at)
           VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?) RETURNING id AS "id!""#,
        client.user_id,
        upload.emulator_id,
        upload.emulator_version,
        upload.serial,
        vendor,
        upload.gpu_driver,
        size_bytes,
        checksum,
        now
    )
    .fetch_one(&state.pool)
    .await;
    let cache_id = match inserted {
        Ok(id) => id,
        Err(error) => {
            let _ = tokio::fs::remove_file(&partial).await;
            // The same cache sent twice by this person is kept once.
            if error
                .as_database_error()
                .is_some_and(|error| error.is_unique_violation())
            {
                return Err(ApiError::Conflict(
                    "You already shared this cache.".to_owned(),
                ));
            }
            return Err(error.into());
        }
    };
    if let Err(error) = tokio::fs::rename(&partial, cache_path(&state, cache_id)).await {
        let _ = tokio::fs::remove_file(&partial).await;
        sqlx::query!("DELETE FROM shader_caches WHERE id = ?", cache_id)
            .execute(&state.pool)
            .await?;
        return Err(internal(error));
    }
    let cache = find_cache(&state, client.user_id, cache_id).await?;
    Ok((StatusCode::CREATED, Json(cache)))
}

/// Streams the body to `path`, stops past the allowance, and checks it
/// matches its BLAKE3 sum.
pub(crate) async fn receive(
    body: Body,
    path: &std::path::Path,
    checksum: &str,
    allowance: Option<u64>,
) -> ApiResult<u64> {
    let mut file = tokio::fs::File::create_new(path).await.map_err(internal)?;
    let mut stream = body.into_data_stream();
    let mut hasher = blake3::Hasher::new();
    let mut written: u64 = 0;
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|_| invalid("The upload was interrupted."))?;
        written += chunk.len() as u64;
        if allowance.is_some_and(|allowance| written > allowance) {
            return Err(ApiError::SharingAllowanceReached);
        }
        hasher.update(&chunk);
        file.write_all(&chunk).await.map_err(internal)?;
    }
    if written == 0 {
        return Err(invalid("The file is empty."));
    }
    file.sync_all().await.map_err(internal)?;
    if hasher.finalize().to_hex().as_str() != checksum {
        return Err(invalid("The file does not match its checksum. Try again."));
    }
    Ok(written)
}

async fn download_cache(
    State(state): State<AppState>,
    client: Client,
    Path(cache_id): Path<i64>,
    request: Request,
) -> ApiResult<Response> {
    state
        .downloads
        .take(client.key_id, Instant::now())
        .map_err(ApiError::RateLimited)?;
    let cache = find_cache(&state, client.user_id, cache_id).await?;
    let mut response = ServeFile::new(cache_path(&state, cache_id))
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
        HeaderValue::from_static("application/octet-stream"),
    );
    if let Ok(value) = HeaderValue::from_str(&cache.blake3) {
        headers.insert(SHADER_CACHE_CHECKSUM_HEADER, value);
    }
    Ok(response)
}

async fn remove_cache(
    State(state): State<AppState>,
    client: Client,
    Path(cache_id): Path<i64>,
) -> ApiResult<StatusCode> {
    let removed = sqlx::query!(
        "DELETE FROM shader_caches WHERE id = ? AND user_id = ?",
        cache_id,
        client.user_id
    )
    .execute(&state.pool)
    .await?;
    if removed.rows_affected() == 0 {
        // Someone else's cache, or none: the same answer, so ids reveal nothing.
        return Err(ApiError::NotFound);
    }
    match tokio::fs::remove_file(cache_path(&state, cache_id)).await {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            tracing::warn!(%error, "a removed shader cache's file stayed");
        }
        _ => {}
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize)]
struct ConfigQuery {
    emulator_id: String,
    serial: String,
}

struct ConfigRow {
    id: i64,
    user_id: i64,
    display_name: String,
    emulator_id: String,
    serial: String,
    title: String,
    notes: String,
    variants: String,
    positive: i64,
    negative: i64,
    my_rating: Option<bool>,
    updated_at: i64,
}

fn count(value: i64) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

impl ConfigRow {
    fn config(self, viewer_id: i64) -> ApiResult<EmulatorConfig> {
        let variants: Vec<ConfigVariant> =
            serde_json::from_str(&self.variants).map_err(|error| {
                tracing::error!(%error, "stored emulator settings do not parse");
                ApiError::Internal
            })?;
        Ok(EmulatorConfig {
            id: self.id,
            emulator_id: self.emulator_id,
            serial: self.serial,
            title: self.title,
            notes: self.notes,
            variants,
            author_name: self.display_name,
            is_mine: self.user_id == viewer_id,
            positive: count(self.positive),
            negative: count(self.negative),
            my_rating: self.my_rating,
            updated_at: self.updated_at,
        })
    }
}

/// A game's shared settings for an emulator, best rated first.
async fn list_configs(
    State(state): State<AppState>,
    client: Client,
    Query(query): Query<ConfigQuery>,
) -> ApiResult<Json<Vec<EmulatorConfig>>> {
    if !is_valid_emulator_id(&query.emulator_id) || !is_valid_serial(&query.serial) {
        return Err(invalid("The emulator or game is not valid."));
    }
    let rows = sqlx::query_as!(
        ConfigRow,
        r#"SELECT e.id AS "id!", e.user_id, u.display_name, e.emulator_id, e.serial, e.title,
                  e.notes, e.variants,
                  (SELECT COUNT(*) FROM emulator_config_ratings r WHERE r.config_id = e.id AND r.is_positive = 1) AS "positive!: i64",
                  (SELECT COUNT(*) FROM emulator_config_ratings r WHERE r.config_id = e.id AND r.is_positive = 0) AS "negative!: i64",
                  (SELECT r.is_positive FROM emulator_config_ratings r WHERE r.config_id = e.id AND r.user_id = ?1) AS "my_rating: bool",
                  e.updated_at
           FROM emulator_configs e JOIN users u ON u.id = e.user_id
           WHERE e.emulator_id = ?2 AND e.serial = ?3 AND u.disabled_at IS NULL
           ORDER BY (SELECT COALESCE(SUM(CASE WHEN r.is_positive = 1 THEN 1 ELSE -1 END), 0)
                     FROM emulator_config_ratings r WHERE r.config_id = e.id) DESC,
                    e.updated_at DESC
           LIMIT ?4"#,
        client.user_id,
        query.emulator_id,
        query.serial,
        MAX_CONFIGS_LISTED
    )
    .fetch_all(&state.pool)
    .await?;
    let configs = rows
        .into_iter()
        .map(|row| row.config(client.user_id))
        .collect::<ApiResult<Vec<_>>>()?;
    Ok(Json(configs))
}

async fn find_config(
    state: &AppState,
    viewer_id: i64,
    config_id: i64,
) -> ApiResult<EmulatorConfig> {
    let row = sqlx::query_as!(
        ConfigRow,
        r#"SELECT e.id AS "id!", e.user_id, u.display_name, e.emulator_id, e.serial, e.title,
                  e.notes, e.variants,
                  (SELECT COUNT(*) FROM emulator_config_ratings r WHERE r.config_id = e.id AND r.is_positive = 1) AS "positive!: i64",
                  (SELECT COUNT(*) FROM emulator_config_ratings r WHERE r.config_id = e.id AND r.is_positive = 0) AS "negative!: i64",
                  (SELECT r.is_positive FROM emulator_config_ratings r WHERE r.config_id = e.id AND r.user_id = ?1) AS "my_rating: bool",
                  e.updated_at
           FROM emulator_configs e JOIN users u ON u.id = e.user_id
           WHERE e.id = ?2 AND u.disabled_at IS NULL"#,
        viewer_id,
        config_id
    )
    .fetch_optional(&state.pool)
    .await?
    .ok_or(ApiError::NotFound)?;
    row.config(viewer_id)
}

fn checked(config: NewEmulatorConfig) -> ApiResult<(NewEmulatorConfig, String)> {
    if !is_valid_config(&config) {
        return Err(invalid(
            "The settings are not valid. Check the title, the presets and each setting.",
        ));
    }
    let variants = serde_json::to_string(&config.variants).map_err(|_| ApiError::Internal)?;
    Ok((config, variants))
}

async fn create_config(
    State(state): State<AppState>,
    client: Client,
    Json(config): Json<NewEmulatorConfig>,
) -> ApiResult<(StatusCode, Json<EmulatorConfig>)> {
    let (config, variants) = checked(config)?;
    let owned = sqlx::query_scalar!(
        r#"SELECT COUNT(*) AS "count!: i64" FROM emulator_configs WHERE user_id = ?"#,
        client.user_id
    )
    .fetch_one(&state.pool)
    .await?;
    if owned >= MAX_CONFIGS_PER_PERSON {
        return Err(ApiError::Conflict(format!(
            "You can share up to {MAX_CONFIGS_PER_PERSON} sets of settings. Remove one first."
        )));
    }
    let title = config.title.trim();
    let now = now_seconds();
    let id = sqlx::query_scalar!(
        r#"INSERT INTO emulator_configs (user_id, emulator_id, serial, title, notes, variants,
               created_at, updated_at)
           VALUES (?, ?, ?, ?, ?, ?, ?, ?) RETURNING id AS "id!""#,
        client.user_id,
        config.emulator_id,
        config.serial,
        title,
        config.notes,
        variants,
        now,
        now
    )
    .fetch_one(&state.pool)
    .await?;
    Ok((
        StatusCode::CREATED,
        Json(find_config(&state, client.user_id, id).await?),
    ))
}

async fn update_config(
    State(state): State<AppState>,
    client: Client,
    Path(config_id): Path<i64>,
    Json(config): Json<NewEmulatorConfig>,
) -> ApiResult<Json<EmulatorConfig>> {
    let (config, variants) = checked(config)?;
    let title = config.title.trim();
    let now = now_seconds();
    // The emulator and game stay what they were: settings move with neither.
    let updated = sqlx::query!(
        "UPDATE emulator_configs SET title = ?, notes = ?, variants = ?, updated_at = ?
         WHERE id = ? AND user_id = ? AND emulator_id = ? AND serial = ?",
        title,
        config.notes,
        variants,
        now,
        config_id,
        client.user_id,
        config.emulator_id,
        config.serial
    )
    .execute(&state.pool)
    .await?;
    if updated.rows_affected() == 0 {
        return Err(ApiError::NotFound);
    }
    Ok(Json(find_config(&state, client.user_id, config_id).await?))
}

async fn remove_config(
    State(state): State<AppState>,
    client: Client,
    Path(config_id): Path<i64>,
) -> ApiResult<StatusCode> {
    let removed = sqlx::query!(
        "DELETE FROM emulator_configs WHERE id = ? AND user_id = ?",
        config_id,
        client.user_id
    )
    .execute(&state.pool)
    .await?;
    if removed.rows_affected() == 0 {
        return Err(ApiError::NotFound);
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn rate_config(
    State(state): State<AppState>,
    client: Client,
    Path(config_id): Path<i64>,
    Json(rating): Json<Rating>,
) -> ApiResult<Json<EmulatorConfig>> {
    // Settings of a disabled person do not exist for others.
    find_config(&state, client.user_id, config_id).await?;
    match rating.is_positive {
        Some(is_positive) => {
            let now = now_seconds();
            sqlx::query!(
                "INSERT INTO emulator_config_ratings (config_id, user_id, is_positive, updated_at)
                 VALUES (?, ?, ?, ?)
                 ON CONFLICT (config_id, user_id) DO UPDATE SET is_positive = excluded.is_positive,
                     updated_at = excluded.updated_at",
                config_id,
                client.user_id,
                is_positive,
                now
            )
            .execute(&state.pool)
            .await?;
        }
        None => {
            sqlx::query!(
                "DELETE FROM emulator_config_ratings WHERE config_id = ? AND user_id = ?",
                config_id,
                client.user_id
            )
            .execute(&state.pool)
            .await?;
        }
    }
    Ok(Json(find_config(&state, client.user_id, config_id).await?))
}
