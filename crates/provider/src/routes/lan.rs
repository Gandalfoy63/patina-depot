//! LAN downloads: the Depot is the directory of launchers that share
//! installed builds, and the only party that can vouch for a downloader.
//! See `docs/decisions.md`, "LAN downloads between launchers".

use std::collections::HashSet;
use std::time::Instant;

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::routing::{get, post, put};
use axum::{Json, Router};
use patina_core::lan::{
    LAN_PEER_STALE_SECONDS, LAN_TICKET_SECONDS, LanPeer, LanRegistration, LanScope, LanTicketCheck,
    LanTicketGrant, MAX_LAN_ADDRESSES, MAX_LAN_PEERS, MAX_LAN_SHARED_BUILDS, is_lan_address,
    is_valid_fingerprint,
};
use serde::Deserialize;

use crate::auth::Client;
use crate::auth::secrets::sha256_hex;
use crate::db::now_seconds;
use crate::error::{ApiError, ApiResult};
use crate::routes::client::visible_builds;
use crate::state::AppState;

const MIN_PORT: u16 = 1024;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/lan/peer", put(register).delete(unregister))
        .route("/lan/peers", get(peers))
        .route("/lan/tickets/check", post(check_ticket))
}

fn invalid(message: &str) -> ApiError {
    ApiError::InvalidInput(message.to_owned())
}

/// The ids of every build this person may download.
async fn visible_build_ids(state: &AppState, user_id: i64) -> ApiResult<HashSet<String>> {
    Ok(visible_builds(&state.pool, user_id, None)
        .await?
        .into_iter()
        .map(|build| build.id)
        .collect())
}

async fn register(
    State(state): State<AppState>,
    client: Client,
    Json(registration): Json<LanRegistration>,
) -> ApiResult<StatusCode> {
    let addresses: Vec<String> = registration
        .addresses
        .iter()
        .map(|address| address.trim().to_owned())
        .collect();
    let is_valid = !addresses.is_empty()
        && addresses.len() <= MAX_LAN_ADDRESSES
        && addresses.iter().all(|address| is_lan_address(address))
        && registration.port >= MIN_PORT
        && is_valid_fingerprint(&registration.fingerprint)
        && registration.build_ids.len() <= MAX_LAN_SHARED_BUILDS;
    if !is_valid {
        return Err(invalid("The sharing details are not valid."));
    }
    // A launcher can only offer builds its person may download.
    let visible = visible_build_ids(&state, client.user_id).await?;
    let builds: HashSet<&String> = registration
        .build_ids
        .iter()
        .filter(|build| visible.contains(*build))
        .collect();
    let addresses = serde_json::to_string(&addresses).map_err(|_| ApiError::Internal)?;
    let now = now_seconds();
    let port = i64::from(registration.port);
    let scope = registration.scope.as_str();
    let mut transaction = state.pool.begin().await?;
    sqlx::query!(
        "INSERT INTO lan_peers (key_id, user_id, addresses, port, fingerprint, scope, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT (key_id) DO UPDATE SET user_id = excluded.user_id, addresses = excluded.addresses,
             port = excluded.port, fingerprint = excluded.fingerprint, scope = excluded.scope,
             updated_at = excluded.updated_at",
        client.key_id,
        client.user_id,
        addresses,
        port,
        registration.fingerprint,
        scope,
        now
    )
    .execute(&mut *transaction)
    .await?;
    sqlx::query!(
        "DELETE FROM lan_peer_builds WHERE key_id = ?",
        client.key_id
    )
    .execute(&mut *transaction)
    .await?;
    for build in builds {
        sqlx::query!(
            "INSERT INTO lan_peer_builds (key_id, build_id) VALUES (?, ?)",
            client.key_id,
            build
        )
        .execute(&mut *transaction)
        .await?;
    }
    transaction.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn unregister(State(state): State<AppState>, client: Client) -> ApiResult<StatusCode> {
    sqlx::query!("DELETE FROM lan_peers WHERE key_id = ?", client.key_id)
        .execute(&state.pool)
        .await?;
    sqlx::query!(
        "DELETE FROM lan_tickets WHERE peer_key_id = ?",
        client.key_id
    )
    .execute(&state.pool)
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct PeersQuery {
    build_id: String,
}

/// Peers that have the build and let this person download it, each with a
/// fresh ticket for that peer only.
async fn peers(
    State(state): State<AppState>,
    client: Client,
    Query(query): Query<PeersQuery>,
) -> ApiResult<Json<Vec<LanPeer>>> {
    state
        .downloads
        .take(client.key_id, Instant::now())
        .map_err(ApiError::RateLimited)?;
    if !visible_build_ids(&state, client.user_id)
        .await?
        .contains(&query.build_id)
    {
        return Err(ApiError::NotFound);
    }
    let now = now_seconds();
    let fresh_after = now - LAN_PEER_STALE_SECONDS;
    sqlx::query!("DELETE FROM lan_tickets WHERE expires_at < ?", now)
        .execute(&state.pool)
        .await?;
    let limit = i64::try_from(MAX_LAN_PEERS).unwrap_or(i64::MAX);
    let rows = sqlx::query!(
        r#"SELECT p.key_id, p.user_id, p.addresses, p.port, p.fingerprint, p.scope
           FROM lan_peers p
           JOIN lan_peer_builds b ON b.key_id = p.key_id AND b.build_id = ?
           JOIN client_keys k ON k.id = p.key_id AND k.revoked_at IS NULL
           JOIN users u ON u.id = p.user_id AND u.disabled_at IS NULL
           WHERE p.key_id != ? AND p.updated_at >= ?
           ORDER BY p.updated_at DESC
           LIMIT ?"#,
        query.build_id,
        client.key_id,
        fresh_after,
        limit
    )
    .fetch_all(&state.pool)
    .await?;
    let expires_at = now + LAN_TICKET_SECONDS;
    let mut found = Vec::new();
    for row in rows {
        let allows = match LanScope::parse(&row.scope) {
            Some(LanScope::OwnDevices) => row.user_id == client.user_id,
            Some(LanScope::DepotPeople) => true,
            None => false,
        };
        let Ok(addresses) = serde_json::from_str::<Vec<String>>(&row.addresses) else {
            continue;
        };
        let Ok(port) = u16::try_from(row.port) else {
            continue;
        };
        if !allows {
            continue;
        }
        let ticket = uuid::Uuid::new_v4().to_string();
        let ticket_hash = sha256_hex(&ticket);
        sqlx::query!(
            "INSERT INTO lan_tickets (ticket_hash, requester_key_id, peer_key_id, build_id, expires_at)
             VALUES (?, ?, ?, ?, ?)",
            ticket_hash,
            client.key_id,
            row.key_id,
            query.build_id,
            expires_at
        )
        .execute(&state.pool)
        .await?;
        found.push(LanPeer {
            addresses,
            port,
            fingerprint: row.fingerprint,
            ticket,
            expires_at,
        });
    }
    Ok(Json(found))
}

/// A sharer checks a ticket it was given. Good only for the peer it was
/// made for, before it expires, while the downloader may still download
/// the build.
async fn check_ticket(
    State(state): State<AppState>,
    client: Client,
    Json(check): Json<LanTicketCheck>,
) -> ApiResult<Json<LanTicketGrant>> {
    state
        .downloads
        .take(client.key_id, Instant::now())
        .map_err(ApiError::RateLimited)?;
    let ticket_hash = sha256_hex(check.ticket.trim());
    let now = now_seconds();
    let row = sqlx::query!(
        r#"SELECT t.build_id, t.expires_at, k.user_id AS requester_user_id
           FROM lan_tickets t
           JOIN client_keys k ON k.id = t.requester_key_id AND k.revoked_at IS NULL
           JOIN users u ON u.id = k.user_id AND u.disabled_at IS NULL
           WHERE t.ticket_hash = ? AND t.peer_key_id = ? AND t.expires_at >= ?"#,
        ticket_hash,
        client.key_id,
        now
    )
    .fetch_optional(&state.pool)
    .await?
    .ok_or(ApiError::NotFound)?;
    if !visible_build_ids(&state, row.requester_user_id)
        .await?
        .contains(&row.build_id)
    {
        return Err(ApiError::NotFound);
    }
    Ok(Json(LanTicketGrant {
        build_id: row.build_id,
        expires_at: row.expires_at,
    }))
}
