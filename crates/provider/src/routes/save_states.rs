//! Save states sent to a friend (section 8.16). Only friends can send to
//! each other; only the sender and the recipient see, download or remove a
//! state. Files are untrusted data: stored as received, checked against
//! their BLAKE3 sum, never opened here. They count in the sender's shared
//! upload allowance and stop when the Depot's disk is almost full.

use std::path::PathBuf;
use std::time::Instant;

use axum::body::Body;
use axum::extract::{Path, Query, Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use patina_core::emulator_data::{SHADER_CACHE_CHECKSUM_HEADER, is_valid_blake3};
use patina_core::events::LiveEvent;
use patina_core::feed::PersonRef;
use patina_core::save_states::{MAX_WAITING_PER_RECIPIENT, SaveStateUpload, SharedSaveState};
use tower::ServiceExt;
use tower_http::services::ServeFile;

use super::emulator_data::{allowance_left, has_room, receive};
use super::social::invalid;
use crate::auth::Client;
use crate::db::now_seconds;
use crate::error::{ApiError, ApiResult};
use crate::live::Audience;
use crate::state::AppState;

const STATES_DIR: &str = "save-states";
const PARTIAL_EXTENSION: &str = "partial";
const MAX_LISTED: i64 = 200;

/// Listing, downloading and removing: small requests.
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/save-states", get(list))
        .route("/save-states/{state_id}", delete(remove))
        .route("/save-states/{state_id}/file", get(download))
}

/// Sending: the body streams to disk.
pub fn upload_router() -> Router<AppState> {
    Router::new().route("/save-states", post(upload))
}

fn state_path(state: &AppState, state_id: i64) -> PathBuf {
    state
        .config
        .data_dir
        .join(STATES_DIR)
        .join(format!("{state_id}.state"))
}

fn internal(error: std::io::Error) -> ApiError {
    tracing::error!(%error, "save state storage failed");
    ApiError::Internal
}

struct Row {
    id: i64,
    sender_id: i64,
    sender_name: String,
    recipient_id: i64,
    recipient_name: String,
    game_key: String,
    title: String,
    rom_crc32: String,
    emulator_id: String,
    emulator_version: String,
    note: String,
    size_bytes: i64,
    blake3: String,
    created_at: i64,
}

impl Row {
    fn shared(self, viewer_id: i64) -> SharedSaveState {
        SharedSaveState {
            id: self.id,
            is_sent_by_me: self.sender_id == viewer_id,
            sender: PersonRef {
                id: self.sender_id,
                display_name: self.sender_name,
            },
            recipient: PersonRef {
                id: self.recipient_id,
                display_name: self.recipient_name,
            },
            game_key: self.game_key,
            title: self.title,
            rom_crc32: self.rom_crc32,
            emulator_id: self.emulator_id,
            emulator_version: self.emulator_version,
            note: self.note,
            size_bytes: self.size_bytes,
            blake3: self.blake3,
            created_at: self.created_at,
        }
    }
}

/// A state the viewer sent or received, from people still enabled.
async fn find(state: &AppState, viewer_id: i64, state_id: i64) -> ApiResult<SharedSaveState> {
    let row = sqlx::query_as!(
        Row,
        r#"SELECT s.id AS "id!", s.sender_id, sender.display_name AS sender_name,
                  s.recipient_id, recipient.display_name AS recipient_name, s.game_key, s.title,
                  s.rom_crc32, s.emulator_id, s.emulator_version, s.note, s.size_bytes, s.blake3,
                  s.created_at
           FROM shared_save_states s
           JOIN users sender ON sender.id = s.sender_id
           JOIN users recipient ON recipient.id = s.recipient_id
           WHERE s.id = ?1 AND (s.sender_id = ?2 OR s.recipient_id = ?2)
             AND sender.disabled_at IS NULL AND recipient.disabled_at IS NULL"#,
        state_id,
        viewer_id
    )
    .fetch_optional(&state.pool)
    .await?
    .ok_or(ApiError::NotFound)?;
    Ok(row.shared(viewer_id))
}

async fn list(
    State(state): State<AppState>,
    client: Client,
) -> ApiResult<Json<Vec<SharedSaveState>>> {
    let rows = sqlx::query_as!(
        Row,
        r#"SELECT s.id AS "id!", s.sender_id, sender.display_name AS sender_name,
                  s.recipient_id, recipient.display_name AS recipient_name, s.game_key, s.title,
                  s.rom_crc32, s.emulator_id, s.emulator_version, s.note, s.size_bytes, s.blake3,
                  s.created_at
           FROM shared_save_states s
           JOIN users sender ON sender.id = s.sender_id
           JOIN users recipient ON recipient.id = s.recipient_id
           WHERE (s.sender_id = ?1 OR s.recipient_id = ?1)
             AND sender.disabled_at IS NULL AND recipient.disabled_at IS NULL
           ORDER BY s.created_at DESC, s.id DESC
           LIMIT ?2"#,
        client.user_id,
        MAX_LISTED
    )
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(
        rows.into_iter()
            .map(|row| row.shared(client.user_id))
            .collect(),
    ))
}

async fn is_friend(state: &AppState, first: i64, second: i64) -> ApiResult<bool> {
    let (low, high) = (first.min(second), first.max(second));
    Ok(sqlx::query_scalar!(
        r#"SELECT EXISTS (
               SELECT 1 FROM friendships f JOIN users u ON u.id = ?3
               WHERE f.user_id = ?1 AND f.friend_id = ?2 AND u.disabled_at IS NULL
           ) AS "is_friend!: bool""#,
        low,
        high,
        second
    )
    .fetch_one(&state.pool)
    .await?)
}

async fn upload(
    State(state): State<AppState>,
    client: Client,
    Query(upload): Query<SaveStateUpload>,
    headers: HeaderMap,
    body: Body,
) -> ApiResult<(StatusCode, Json<SharedSaveState>)> {
    state
        .downloads
        .take(client.key_id, Instant::now())
        .map_err(ApiError::RateLimited)?;
    if let Some(problem) = upload.problem() {
        return Err(invalid(problem));
    }
    // A stranger and a friend who left look the same: not found.
    if upload.recipient_id == client.user_id
        || !is_friend(&state, client.user_id, upload.recipient_id).await?
    {
        return Err(ApiError::NotFound);
    }
    let waiting = sqlx::query_scalar!(
        r#"SELECT count(*) AS "count!: i64" FROM shared_save_states WHERE recipient_id = ?"#,
        upload.recipient_id
    )
    .fetch_one(&state.pool)
    .await?;
    if waiting >= MAX_WAITING_PER_RECIPIENT {
        return Err(ApiError::Conflict(
            "Your friend has too many save states waiting.".to_owned(),
        ));
    }
    let checksum = headers
        .get(SHADER_CACHE_CHECKSUM_HEADER)
        .and_then(|value| value.to_str().ok())
        .filter(|value| is_valid_blake3(value))
        .ok_or_else(|| invalid("The save state checksum is missing."))?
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

    let folder = state.config.data_dir.join(STATES_DIR);
    tokio::fs::create_dir_all(&folder).await.map_err(internal)?;
    let partial = folder.join(format!("{}.{PARTIAL_EXTENSION}", uuid::Uuid::new_v4()));
    let size = match receive(body, &partial, &checksum, left).await {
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
    let title = upload.title.trim();
    let note = upload.note.trim();
    let now = now_seconds();
    let inserted = sqlx::query_scalar!(
        r#"INSERT INTO shared_save_states (sender_id, recipient_id, game_key, title, rom_crc32,
               emulator_id, emulator_version, note, size_bytes, blake3, created_at)
           VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?) RETURNING id AS "id!""#,
        client.user_id,
        upload.recipient_id,
        upload.game_key,
        title,
        upload.rom_crc32,
        upload.emulator_id,
        upload.emulator_version,
        note,
        size_bytes,
        checksum,
        now
    )
    .fetch_one(&state.pool)
    .await;
    let state_id = match inserted {
        Ok(id) => id,
        Err(error) => {
            let _ = tokio::fs::remove_file(&partial).await;
            return Err(error.into());
        }
    };
    if let Err(error) = tokio::fs::rename(&partial, state_path(&state, state_id)).await {
        let _ = tokio::fs::remove_file(&partial).await;
        sqlx::query!("DELETE FROM shared_save_states WHERE id = ?", state_id)
            .execute(&state.pool)
            .await?;
        return Err(internal(error));
    }
    state.live.publish(
        Audience::Users(vec![upload.recipient_id]),
        LiveEvent::SaveStatesChanged { is_new: true },
    );
    let shared = find(&state, client.user_id, state_id).await?;
    Ok((StatusCode::CREATED, Json(shared)))
}

async fn download(
    State(state): State<AppState>,
    client: Client,
    Path(state_id): Path<i64>,
    request: Request,
) -> ApiResult<Response> {
    state
        .downloads
        .take(client.key_id, Instant::now())
        .map_err(ApiError::RateLimited)?;
    let shared = find(&state, client.user_id, state_id).await?;
    let mut response = ServeFile::new(state_path(&state, state_id))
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
    if let Ok(value) = HeaderValue::from_str(&shared.blake3) {
        headers.insert(SHADER_CACHE_CHECKSUM_HEADER, value);
    }
    Ok(response)
}

/// The sender takes a state back, or the recipient is done with it.
async fn remove(
    State(state): State<AppState>,
    client: Client,
    Path(state_id): Path<i64>,
) -> ApiResult<StatusCode> {
    let removed = sqlx::query!(
        "DELETE FROM shared_save_states WHERE id = ?1 AND (sender_id = ?2 OR recipient_id = ?2)
         RETURNING sender_id, recipient_id",
        state_id,
        client.user_id
    )
    .fetch_optional(&state.pool)
    .await?
    .ok_or(ApiError::NotFound)?;
    match tokio::fs::remove_file(state_path(&state, state_id)).await {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            tracing::warn!(%error, "a removed save state's file stayed");
        }
        _ => {}
    }
    let other = if removed.sender_id == client.user_id {
        removed.recipient_id
    } else {
        removed.sender_id
    };
    state.live.publish(
        Audience::Users(vec![other]),
        LiveEvent::SaveStatesChanged { is_new: false },
    );
    Ok(StatusCode::NO_CONTENT)
}
