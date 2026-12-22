//! Remote installs (`patina_core::remote`): launchers report themselves
//! and their drives, and any of a person's devices (a phone, another PC)
//! asks one of that person's PCs to install a Depot game. Everything here
//! is scoped to the asking person: nobody sees or drives another's PCs.

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{get, post, put};
use axum::{Json, Router};
use patina_core::events::LiveEvent;
use patina_core::remote::{
    Device, DevicePlatform, DeviceReport, DriveReport, NewRemoteInstall, RemoteInstall,
    RemoteInstallState, RemoteInstallUpdate, is_valid_device_report, is_valid_update, magic_packet,
    parse_mac,
};

use super::client::{newest_first, visible_builds};
use super::social::invalid;
use crate::auth::Client;
use crate::db::now_seconds;
use crate::error::{ApiError, ApiResult};
use crate::live::Audience;
use crate::state::AppState;

/// Installs a person keeps listed; finished ones beyond this are dropped.
const MAX_LISTED: i64 = 100;
/// Installs waiting or running at once, per person.
const MAX_ACTIVE: i64 = 50;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/devices", get(devices))
        .route("/devices/me", put(report_device).delete(forget_device))
        .route("/devices/{key_id}/wake", post(wake))
        .route("/remote-installs", get(list).post(create))
        .route("/remote-installs/queue", get(queue))
        .route("/remote-installs/{install_id}", put(update).delete(cancel))
}

fn changed(state: &AppState, user_id: i64) {
    state.live.publish(
        Audience::Users(vec![user_id]),
        LiveEvent::RemoteInstallsChanged,
    );
}

fn internal(error: &serde_json::Error) -> ApiError {
    tracing::error!(%error, "a device report could not be read or written");
    ApiError::Internal
}

async fn report_device(
    State(state): State<AppState>,
    client: Client,
    Json(report): Json<DeviceReport>,
) -> ApiResult<StatusCode> {
    if !is_valid_device_report(&report) {
        return Err(invalid("The device name or its drives are not valid."));
    }
    let drives = serde_json::to_string(&report.drives).map_err(|error| internal(&error))?;
    let mac_addresses =
        serde_json::to_string(&report.mac_addresses).map_err(|error| internal(&error))?;
    let name = report.name.trim();
    let platform = report.platform.as_str();
    let now = now_seconds();
    sqlx::query!(
        "INSERT INTO device_reports (key_id, name, platform, drives, mac_addresses, reported_at)
         VALUES (?, ?, ?, ?, ?, ?)
         ON CONFLICT (key_id) DO UPDATE SET name = excluded.name, platform = excluded.platform,
             drives = excluded.drives, mac_addresses = excluded.mac_addresses,
             reported_at = excluded.reported_at",
        client.key_id,
        name,
        platform,
        drives,
        mac_addresses,
        now
    )
    .execute(&state.pool)
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// A launcher that stops offering itself, such as one signing out.
async fn forget_device(State(state): State<AppState>, client: Client) -> ApiResult<StatusCode> {
    sqlx::query!("DELETE FROM device_reports WHERE key_id = ?", client.key_id)
        .execute(&state.pool)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

struct DeviceRow {
    key_id: i64,
    name: String,
    platform: String,
    drives: String,
    mac_addresses: String,
    last_seen_at: Option<i64>,
    reported_at: i64,
}

fn usable_macs(stored: &str) -> Vec<[u8; 6]> {
    serde_json::from_str::<Vec<String>>(stored)
        .unwrap_or_default()
        .iter()
        .filter_map(|mac| parse_mac(mac))
        .collect()
}

/// The person's PCs that reported themselves, with keys still valid.
async fn own_devices(state: &AppState, client: &Client) -> ApiResult<Vec<Device>> {
    let rows = sqlx::query_as!(
        DeviceRow,
        r#"SELECT d.key_id AS "key_id!", d.name, d.platform, d.drives, d.mac_addresses,
                  k.last_seen_at, d.reported_at
           FROM device_reports d JOIN client_keys k ON k.id = d.key_id
           WHERE k.user_id = ? AND k.revoked_at IS NULL
           ORDER BY d.name, d.key_id"#,
        client.user_id
    )
    .fetch_all(&state.pool)
    .await?;
    rows.into_iter()
        .map(|row| {
            let drives: Vec<DriveReport> =
                serde_json::from_str(&row.drives).map_err(|error| internal(&error))?;
            Ok(Device {
                can_wake: state.config.wake_on_lan.is_some()
                    && !usable_macs(&row.mac_addresses).is_empty(),
                is_this_device: row.key_id == client.key_id,
                key_id: row.key_id,
                name: row.name,
                platform: DevicePlatform::from_text(&row.platform).ok_or(ApiError::Internal)?,
                drives,
                last_seen_at: row.last_seen_at,
                reported_at: row.reported_at,
            })
        })
        .collect()
}

async fn devices(State(state): State<AppState>, client: Client) -> ApiResult<Json<Vec<Device>>> {
    Ok(Json(own_devices(&state, &client).await?))
}

/// Wakes one of the person's own PCs with a magic packet per adapter it
/// reported. Another person's PC, or a revoked key's, is not found.
async fn wake(
    State(state): State<AppState>,
    client: Client,
    Path(key_id): Path<i64>,
) -> ApiResult<StatusCode> {
    state
        .downloads
        .take(client.key_id, std::time::Instant::now())
        .map_err(ApiError::RateLimited)?;
    let Some(broadcast) = state.config.wake_on_lan else {
        return Err(ApiError::Conflict(
            "Wake-on-LAN is off on this Depot.".to_owned(),
        ));
    };
    let stored = sqlx::query_scalar!(
        "SELECT d.mac_addresses FROM device_reports d JOIN client_keys k ON k.id = d.key_id
         WHERE d.key_id = ? AND k.user_id = ? AND k.revoked_at IS NULL",
        key_id,
        client.user_id
    )
    .fetch_optional(&state.pool)
    .await?
    .ok_or(ApiError::NotFound)?;
    let macs = usable_macs(&stored);
    if macs.is_empty() {
        return Err(ApiError::Conflict(
            "This PC has not told the Depot its network adapters yet.".to_owned(),
        ));
    }
    send_magic_packets(broadcast, &macs)
        .await
        .map_err(|error| {
            tracing::warn!(%error, "a Wake-on-LAN packet could not be sent");
            ApiError::Internal
        })?;
    Ok(StatusCode::ACCEPTED)
}

const WAKE_PORT: u16 = 9;

async fn send_magic_packets(
    broadcast: std::net::Ipv4Addr,
    macs: &[[u8; 6]],
) -> std::io::Result<()> {
    let socket = tokio::net::UdpSocket::bind((std::net::Ipv4Addr::UNSPECIFIED, 0)).await?;
    socket.set_broadcast(true)?;
    for mac in macs {
        socket
            .send_to(&magic_packet(*mac), (broadcast, WAKE_PORT))
            .await?;
    }
    Ok(())
}

struct InstallRow {
    id: i64,
    device_key_id: i64,
    device_name: Option<String>,
    game_id: String,
    game_title: String,
    drive_id: String,
    drive_label: String,
    state: String,
    progress_bytes: i64,
    total_bytes: i64,
    error: Option<String>,
    created_at: i64,
    updated_at: i64,
}

impl InstallRow {
    fn install(self) -> ApiResult<RemoteInstall> {
        Ok(RemoteInstall {
            id: self.id,
            device_key_id: self.device_key_id,
            device_name: self.device_name.unwrap_or_default(),
            game_id: self.game_id,
            game_title: self.game_title,
            drive_id: self.drive_id,
            drive_label: self.drive_label,
            state: RemoteInstallState::from_text(&self.state).ok_or(ApiError::Internal)?,
            progress_bytes: self.progress_bytes,
            total_bytes: self.total_bytes,
            error: self.error,
            created_at: self.created_at,
            updated_at: self.updated_at,
        })
    }
}

/// The person's installs, newest first; `device_key_id` keeps one PC's
/// waiting and running ones.
async fn installs(
    state: &AppState,
    user_id: i64,
    queue_of: Option<i64>,
) -> ApiResult<Vec<RemoteInstall>> {
    let rows = sqlx::query_as!(
        InstallRow,
        r#"SELECT r.id AS "id!", r.device_key_id, d.name AS "device_name?", r.game_id, r.game_title,
                  r.drive_id, r.drive_label, r.state, r.progress_bytes, r.total_bytes, r.error,
                  r.created_at, r.updated_at
           FROM remote_installs r LEFT JOIN device_reports d ON d.key_id = r.device_key_id
           WHERE r.user_id = ?1
             AND (?2 IS NULL OR (r.device_key_id = ?2 AND r.state IN ('queued', 'downloading')))
           ORDER BY r.created_at DESC, r.id DESC
           LIMIT ?3"#,
        user_id,
        queue_of,
        MAX_LISTED
    )
    .fetch_all(&state.pool)
    .await?;
    rows.into_iter().map(InstallRow::install).collect()
}

async fn list(
    State(state): State<AppState>,
    client: Client,
) -> ApiResult<Json<Vec<RemoteInstall>>> {
    Ok(Json(installs(&state, client.user_id, None).await?))
}

/// What this PC was asked to install.
async fn queue(
    State(state): State<AppState>,
    client: Client,
) -> ApiResult<Json<Vec<RemoteInstall>>> {
    Ok(Json(
        installs(&state, client.user_id, Some(client.key_id)).await?,
    ))
}

async fn create(
    State(state): State<AppState>,
    client: Client,
    Json(request): Json<NewRemoteInstall>,
) -> ApiResult<(StatusCode, Json<RemoteInstall>)> {
    // Another person's PC, or a revoked one, is as unknown as a missing one.
    let device = own_devices(&state, &client)
        .await?
        .into_iter()
        .find(|device| device.key_id == request.device_key_id)
        .ok_or(ApiError::NotFound)?;
    let drive = device
        .drives
        .iter()
        .find(|drive| drive.id == request.drive_id)
        .ok_or_else(|| invalid("That PC has no such drive."))?;
    // The newest build the person may download; the PC picks it again.
    let build =
        newest_first(visible_builds(&state.pool, client.user_id, Some(&request.game_id)).await?)
            .into_iter()
            .next()
            .ok_or(ApiError::NotFound)?;
    let active = sqlx::query_scalar!(
        "SELECT COUNT(*) FROM remote_installs WHERE user_id = ? AND state IN ('queued', 'downloading')",
        client.user_id
    )
    .fetch_one(&state.pool)
    .await?;
    if active >= MAX_ACTIVE {
        return Err(ApiError::Conflict(
            "Too many installs are waiting already.".to_owned(),
        ));
    }
    let is_duplicate = sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM remote_installs WHERE device_key_id = ? AND game_id = ?
                          AND state IN ('queued', 'downloading')) AS "is_duplicate!: bool""#,
        device.key_id,
        build.family_id
    )
    .fetch_one(&state.pool)
    .await?;
    if is_duplicate {
        return Err(ApiError::Conflict(
            "That PC is already installing this game.".to_owned(),
        ));
    }
    let now = now_seconds();
    let id = sqlx::query_scalar!(
        r#"INSERT INTO remote_installs (user_id, device_key_id, game_id, game_title, drive_id, drive_label,
                                        total_bytes, created_at, updated_at)
           VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8) RETURNING id AS "id!""#,
        client.user_id,
        device.key_id,
        build.family_id,
        build.title,
        drive.id,
        drive.label,
        build.size_bytes,
        now
    )
    .fetch_one(&state.pool)
    .await?;
    sqlx::query!(
        "DELETE FROM remote_installs WHERE user_id = ?1 AND id NOT IN
             (SELECT id FROM remote_installs WHERE user_id = ?1 ORDER BY created_at DESC, id DESC LIMIT ?2)",
        client.user_id,
        MAX_LISTED
    )
    .execute(&state.pool)
    .await?;
    changed(&state, client.user_id);
    let install = installs(&state, client.user_id, None)
        .await?
        .into_iter()
        .find(|install| install.id == id)
        .ok_or(ApiError::Internal)?;
    Ok((StatusCode::CREATED, Json(install)))
}

struct Owned {
    device_key_id: i64,
    state: RemoteInstallState,
}

/// An install of this person, or not found.
async fn owned(state: &AppState, client: &Client, install_id: i64) -> ApiResult<Owned> {
    let row = sqlx::query!(
        "SELECT device_key_id, state FROM remote_installs WHERE id = ? AND user_id = ?",
        install_id,
        client.user_id
    )
    .fetch_optional(&state.pool)
    .await?
    .ok_or(ApiError::NotFound)?;
    Ok(Owned {
        device_key_id: row.device_key_id,
        state: RemoteInstallState::from_text(&row.state).ok_or(ApiError::Internal)?,
    })
}

/// Progress from the PC doing the install, and only from it.
async fn update(
    State(state): State<AppState>,
    client: Client,
    Path(install_id): Path<i64>,
    Json(report): Json<RemoteInstallUpdate>,
) -> ApiResult<StatusCode> {
    if !is_valid_update(&report) {
        return Err(invalid("The progress is not valid."));
    }
    let install = owned(&state, &client, install_id).await?;
    if install.device_key_id != client.key_id {
        return Err(ApiError::NotYours);
    }
    if install.state != report.state && !install.state.can_become(report.state) {
        return Err(ApiError::Conflict(
            "This install has already ended.".to_owned(),
        ));
    }
    let next = report.state.as_str();
    let error = report.error.as_deref().map(str::trim);
    let now = now_seconds();
    sqlx::query!(
        "UPDATE remote_installs SET state = ?, progress_bytes = ?, total_bytes = ?, error = ?, updated_at = ?
         WHERE id = ?",
        next,
        report.progress_bytes,
        report.total_bytes,
        error,
        now,
        install_id
    )
    .execute(&state.pool)
    .await?;
    changed(&state, client.user_id);
    Ok(StatusCode::NO_CONTENT)
}

/// Any of the person's devices cancels a waiting or running install, or
/// clears one that ended.
async fn cancel(
    State(state): State<AppState>,
    client: Client,
    Path(install_id): Path<i64>,
) -> ApiResult<StatusCode> {
    let install = owned(&state, &client, install_id).await?;
    if install.state.is_final() {
        sqlx::query!("DELETE FROM remote_installs WHERE id = ?", install_id)
            .execute(&state.pool)
            .await?;
    } else {
        let now = now_seconds();
        sqlx::query!(
            "UPDATE remote_installs SET state = 'cancelled', updated_at = ? WHERE id = ?",
            now,
            install_id
        )
        .execute(&state.pool)
        .await?;
    }
    changed(&state, client.user_id);
    Ok(StatusCode::NO_CONTENT)
}
