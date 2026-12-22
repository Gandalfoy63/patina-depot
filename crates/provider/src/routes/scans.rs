//! Box art, scans and manuals from ScreenScraper (section 8.16). Any key
//! may look up a game file: the answer is public artwork, not a Depot game.
//! Answers are kept (found for 90 days, unknown for 7) and each medium is
//! fetched once, then served from the Depot with its BLAKE3 sum.

use std::path::PathBuf;
use std::time::Instant;

use axum::extract::{Path, Query, Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use patina_core::emulator_data::SHADER_CACHE_CHECKSUM_HEADER;
use patina_core::scans::{
    ScanFormat, ScanKind, ScanLookup, ScanMedia, ScanQuery, ScanUnavailable, screenscraper_system,
};
use tower::ServiceExt;
use tower_http::services::ServeFile;

use super::social::invalid;
use crate::auth::Client;
use crate::db::now_seconds;
use crate::error::{ApiError, ApiResult};
use crate::screenscraper::{self, GameFile, Lookup, ScreenScraperError};
use crate::state::AppState;

const SCANS_DIR: &str = "scans";
const FOUND_KEPT_SECONDS: i64 = 90 * 24 * 60 * 60;
const NOT_FOUND_KEPT_SECONDS: i64 = 7 * 24 * 60 * 60;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/scans", get(look_up))
        .route("/scans/media/{media_id}/file", get(media_file))
}

fn media_path(state: &AppState, media_id: i64, format: ScanFormat) -> PathBuf {
    state
        .config
        .data_dir
        .join(SCANS_DIR)
        .join(format!("{media_id}.{}", format.extension()))
}

struct MediaRow {
    id: i64,
    kind: String,
    region: String,
    format: String,
}

fn scan_media(rows: Vec<MediaRow>) -> Vec<ScanMedia> {
    rows.into_iter()
        .filter_map(|row| {
            Some(ScanMedia {
                id: row.id,
                kind: ScanKind::parse(&row.kind)?,
                region: row.region,
                format: ScanFormat::parse(&row.format)?,
            })
        })
        .collect()
}

/// A kept answer that is still fresh.
async fn kept(
    state: &AppState,
    system_id: i64,
    query: &ScanQuery,
    size_bytes: i64,
) -> ApiResult<Option<ScanLookup>> {
    let Some(row) = sqlx::query!(
        r#"SELECT id AS "id!", title, fetched_at FROM screenscraper_games
           WHERE system_id = ? AND rom_crc32 = ? AND size_bytes = ?"#,
        system_id,
        query.rom_crc32,
        size_bytes
    )
    .fetch_optional(&state.pool)
    .await?
    else {
        return Ok(None);
    };
    let kept_for = if row.title.is_some() {
        FOUND_KEPT_SECONDS
    } else {
        NOT_FOUND_KEPT_SECONDS
    };
    if now_seconds() - row.fetched_at > kept_for {
        forget(state, row.id).await?;
        return Ok(None);
    }
    let Some(title) = row.title else {
        return Ok(Some(ScanLookup::NotFound));
    };
    let media = sqlx::query_as!(
        MediaRow,
        r#"SELECT id AS "id!", kind, region, format FROM screenscraper_media
           WHERE game_row_id = ? ORDER BY id"#,
        row.id
    )
    .fetch_all(&state.pool)
    .await?;
    Ok(Some(ScanLookup::Found {
        title,
        media: scan_media(media),
    }))
}

/// Drops an old answer and the files the Depot kept for it.
async fn forget(state: &AppState, game_row_id: i64) -> ApiResult<()> {
    let media = sqlx::query!(
        r#"SELECT id AS "id!", format FROM screenscraper_media WHERE game_row_id = ?"#,
        game_row_id
    )
    .fetch_all(&state.pool)
    .await?;
    for item in media {
        if let Some(format) = ScanFormat::parse(&item.format) {
            match tokio::fs::remove_file(media_path(state, item.id, format)).await {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                    tracing::warn!(%error, "an old scan file stayed");
                }
                _ => {}
            }
        }
    }
    sqlx::query!(
        "DELETE FROM screenscraper_media WHERE game_row_id = ?",
        game_row_id
    )
    .execute(&state.pool)
    .await?;
    sqlx::query!("DELETE FROM screenscraper_games WHERE id = ?", game_row_id)
        .execute(&state.pool)
        .await?;
    Ok(())
}

async fn keep(
    state: &AppState,
    system_id: i64,
    query: &ScanQuery,
    size_bytes: i64,
    found: Option<(&str, &[screenscraper::FoundMedia])>,
) -> ApiResult<ScanLookup> {
    let mut transaction = state.pool.begin().await?;
    let title = found.map(|(title, _)| title);
    let now = now_seconds();
    let game_row_id = sqlx::query_scalar!(
        r#"INSERT INTO screenscraper_games (system_id, rom_crc32, size_bytes, title, fetched_at)
           VALUES (?, ?, ?, ?, ?)
           ON CONFLICT (system_id, rom_crc32, size_bytes)
           DO UPDATE SET title = excluded.title, fetched_at = excluded.fetched_at
           RETURNING id AS "id!""#,
        system_id,
        query.rom_crc32,
        size_bytes,
        title,
        now
    )
    .fetch_one(&mut *transaction)
    .await?;
    let Some((title, media)) = found else {
        transaction.commit().await?;
        return Ok(ScanLookup::NotFound);
    };
    for item in media {
        let kind = item.kind.as_str();
        let format = item.format.extension();
        sqlx::query!(
            "INSERT INTO screenscraper_media (game_row_id, kind, region, format, url)
             VALUES (?, ?, ?, ?, ?) ON CONFLICT (game_row_id, kind, region) DO NOTHING",
            game_row_id,
            kind,
            item.region,
            format,
            item.url
        )
        .execute(&mut *transaction)
        .await?;
    }
    let rows = sqlx::query_as!(
        MediaRow,
        r#"SELECT id AS "id!", kind, region, format FROM screenscraper_media
           WHERE game_row_id = ? ORDER BY id"#,
        game_row_id
    )
    .fetch_all(&mut *transaction)
    .await?;
    transaction.commit().await?;
    Ok(ScanLookup::Found {
        title: title.to_owned(),
        media: scan_media(rows),
    })
}

async fn look_up(
    State(state): State<AppState>,
    client: Client,
    Query(query): Query<ScanQuery>,
) -> ApiResult<Json<ScanLookup>> {
    state
        .downloads
        .take(client.key_id, Instant::now())
        .map_err(ApiError::RateLimited)?;
    if let Some(problem) = query.problem() {
        return Err(invalid(problem));
    }
    let Some(config) = state.config.screenscraper.as_ref() else {
        return Ok(Json(ScanLookup::NotConfigured));
    };
    let system = screenscraper_system(query.platform).ok_or(ApiError::NotFound)?;
    let system_id = i64::from(system);
    let size_bytes =
        i64::try_from(query.size_bytes).map_err(|_| invalid("The game file is too large."))?;
    if let Some(answer) = kept(&state, system_id, &query, size_bytes).await? {
        return Ok(Json(answer));
    }
    let file = GameFile {
        system_id: system,
        rom_crc32: &query.rom_crc32,
        size_bytes: query.size_bytes,
        file_name: query.file_name.trim(),
        serial: query.serial.as_deref(),
    };
    let answer = match screenscraper::look_up(config, &state.screenscraper, &file).await {
        Ok(Lookup::Found { title, media }) => {
            keep(
                &state,
                system_id,
                &query,
                size_bytes,
                Some((&title, &media)),
            )
            .await?
        }
        Ok(Lookup::NotFound) => keep(&state, system_id, &query, size_bytes, None).await?,
        Ok(Lookup::Unavailable(reason)) => {
            if reason == ScanUnavailable::Refused {
                tracing::warn!("ScreenScraper refused the Depot's accounts");
            }
            ScanLookup::Unavailable { reason }
        }
        Err(error) => {
            tracing::warn!(%error, "a ScreenScraper lookup failed");
            ScanLookup::Unavailable {
                reason: ScanUnavailable::Closed,
            }
        }
    };
    Ok(Json(answer))
}

/// Fetches the medium on first use, then serves it with ranges.
async fn media_file(
    State(state): State<AppState>,
    client: Client,
    Path(media_id): Path<i64>,
    request: Request,
) -> ApiResult<Response> {
    state
        .downloads
        .take(client.key_id, Instant::now())
        .map_err(ApiError::RateLimited)?;
    let config = state
        .config
        .screenscraper
        .as_ref()
        .ok_or(ApiError::NotFound)?;
    let row = sqlx::query!(
        "SELECT format, url, blake3 FROM screenscraper_media WHERE id = ?",
        media_id
    )
    .fetch_optional(&state.pool)
    .await?
    .ok_or(ApiError::NotFound)?;
    let format = ScanFormat::parse(&row.format).ok_or(ApiError::NotFound)?;
    let path = media_path(&state, media_id, format);
    let is_kept = row.blake3.is_some() && tokio::fs::try_exists(&path).await.unwrap_or(false);
    let checksum = match row.blake3 {
        Some(checksum) if is_kept => checksum,
        _ => fetch(&state, config, media_id, &row.url, format, &path).await?,
    };
    let mut response = ServeFile::new(&path)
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
        HeaderValue::from_static(format.content_type()),
    );
    if let Ok(value) = HeaderValue::from_str(&checksum) {
        headers.insert(SHADER_CACHE_CHECKSUM_HEADER, value);
    }
    Ok(response)
}

async fn fetch(
    state: &AppState,
    config: &crate::config::ScreenScraperConfig,
    media_id: i64,
    url: &str,
    format: ScanFormat,
    path: &std::path::Path,
) -> ApiResult<String> {
    let largest = if format == ScanFormat::Pdf {
        screenscraper::MAX_MANUAL_BYTES
    } else {
        screenscraper::MAX_IMAGE_BYTES
    };
    if !super::emulator_data::has_room(state, largest).await? {
        return Err(ApiError::StorageFull);
    }
    let folder = state.config.data_dir.join(SCANS_DIR);
    tokio::fs::create_dir_all(&folder).await.map_err(|error| {
        tracing::error!(%error, "the scans folder could not be created");
        ApiError::Internal
    })?;
    let partial = folder.join(format!("{}.partial", uuid::Uuid::new_v4()));
    let downloaded =
        screenscraper::download(config, &state.screenscraper, url, format, &partial).await;
    if let Err(error) = downloaded {
        let _ = tokio::fs::remove_file(&partial).await;
        return Err(match error {
            ScreenScraperError::BadMedia => ApiError::NotFound,
            ScreenScraperError::Unavailable(_) | ScreenScraperError::Network(_) => {
                ApiError::Conflict(
                    "ScreenScraper is not answering now. Try again later.".to_owned(),
                )
            }
            other => {
                tracing::warn!(error = %other, "a ScreenScraper medium could not be kept");
                ApiError::Internal
            }
        });
    }
    let check = partial.clone();
    let checksum = tokio::task::spawn_blocking(move || -> std::io::Result<String> {
        let mut hasher = blake3::Hasher::new();
        hasher.update_reader(std::fs::File::open(&check)?)?;
        Ok(hasher.finalize().to_hex().to_string())
    })
    .await
    .map_err(|_| ApiError::Internal)?
    .map_err(|error| {
        tracing::error!(%error, "a scan could not be hashed");
        ApiError::Internal
    })?;
    if let Err(error) = tokio::fs::rename(&partial, path).await {
        let _ = tokio::fs::remove_file(&partial).await;
        tracing::error!(%error, "a scan could not be stored");
        return Err(ApiError::Internal);
    }
    sqlx::query!(
        "UPDATE screenscraper_media SET blake3 = ? WHERE id = ?",
        checksum,
        media_id
    )
    .execute(&state.pool)
    .await?;
    Ok(checksum)
}
