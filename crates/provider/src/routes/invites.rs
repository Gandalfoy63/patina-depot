//! Game invites between friends. An invite to a netplay game carries where
//! the host waits; Patina never relays the game itself.

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{delete, get};
use axum::{Json, Router};
use patina_core::events::LiveEvent;
use patina_core::feed::PersonRef;
use patina_core::netplay::{
    GameInvite, INVITE_LIFETIME_SECONDS, NetplayHost, NewInvite, is_valid_invite,
};
use patina_core::social::PresenceGame;

use super::chat::can_send_between;
use super::social::{active_users, invalid};
use crate::auth::Client;
use crate::db::now_seconds;
use crate::error::{ApiError, ApiResult};
use crate::live::Audience;
use crate::state::AppState;

/// Invites one person may send in `RATE_WINDOW_SECONDS`.
const MAX_RECENT_INVITES: i64 = 30;
const RATE_WINDOW_SECONDS: i64 = 10 * 60;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/social/invites", get(incoming).post(send))
        .route("/social/invites/{invite_id}", delete(close))
}

async fn incoming(
    State(state): State<AppState>,
    client: Client,
) -> ApiResult<Json<Vec<GameInvite>>> {
    let now = now_seconds();
    let rows = sqlx::query!(
        r#"SELECT i.id, i.from_user_id, u.display_name, i.game_key, i.game_title, i.game_platform,
                  i.netplay_address, i.netplay_port, i.created_at, i.expires_at
           FROM invites i JOIN users u ON u.id = i.from_user_id
           WHERE i.to_user_id = ? AND i.closed_at IS NULL AND i.expires_at > ?
             AND u.disabled_at IS NULL
           ORDER BY i.created_at DESC"#,
        client.user_id,
        now
    )
    .fetch_all(&state.pool)
    .await?;
    let mut invites = Vec::new();
    for row in rows {
        // Unfriending or blocking ends waiting invites too.
        if !can_send_between(&state.pool, row.from_user_id, client.user_id).await? {
            continue;
        }
        let netplay = match (row.netplay_address, row.netplay_port) {
            (Some(address), Some(port)) => u16::try_from(port)
                .ok()
                .map(|port| NetplayHost { address, port }),
            _ => None,
        };
        invites.push(GameInvite {
            id: row.id,
            from: PersonRef {
                id: row.from_user_id,
                display_name: row.display_name,
            },
            game: PresenceGame {
                game_key: row.game_key,
                title: row.game_title,
                platform: row.game_platform,
            },
            netplay,
            created_at: row.created_at,
            expires_at: row.expires_at,
        });
    }
    Ok(Json(invites))
}

async fn send(
    State(state): State<AppState>,
    client: Client,
    Json(invite): Json<NewInvite>,
) -> ApiResult<StatusCode> {
    if !is_valid_invite(&invite) {
        return Err(invalid("The invite is not valid."));
    }
    let active: Vec<i64> = active_users(&state.pool)
        .await?
        .into_iter()
        .map(|user| user.id)
        .collect();
    for &user_id in &invite.to_user_ids {
        if user_id == client.user_id || !active.contains(&user_id) {
            return Err(ApiError::NotFound);
        }
        if !can_send_between(&state.pool, client.user_id, user_id).await? {
            return Err(ApiError::Conflict(
                "You can invite friends only, and not someone either of you blocked.".to_owned(),
            ));
        }
    }
    let now = now_seconds();
    let window_start = now - RATE_WINDOW_SECONDS;
    let recent = sqlx::query_scalar!(
        r#"SELECT COUNT(*) AS "count!: i64" FROM invites WHERE from_user_id = ? AND created_at > ?"#,
        client.user_id,
        window_start
    )
    .fetch_one(&state.pool)
    .await?;
    let wanted = i64::try_from(invite.to_user_ids.len()).unwrap_or(i64::MAX);
    if recent + wanted > MAX_RECENT_INVITES {
        let wait = u64::try_from(RATE_WINDOW_SECONDS).unwrap_or(60);
        return Err(ApiError::RateLimited(std::time::Duration::from_secs(wait)));
    }
    let expires_at = now + INVITE_LIFETIME_SECONDS;
    let title = invite.game.title.trim();
    let (address, port) = match &invite.netplay {
        Some(host) => (Some(host.address.as_str()), Some(i64::from(host.port))),
        None => (None, None),
    };
    let mut transaction = state.pool.begin().await?;
    let mut sent = Vec::new();
    let mut recipients: Vec<i64> = invite.to_user_ids.clone();
    recipients.sort_unstable();
    recipients.dedup();
    for user_id in recipients {
        // A new invite to the same person for the same game replaces the old one.
        sqlx::query!(
            "UPDATE invites SET closed_at = ? WHERE from_user_id = ? AND to_user_id = ?
               AND game_key = ? AND closed_at IS NULL",
            now,
            client.user_id,
            user_id,
            invite.game.game_key
        )
        .execute(&mut *transaction)
        .await?;
        let id = sqlx::query_scalar!(
            r#"INSERT INTO invites (from_user_id, to_user_id, game_key, game_title, game_platform,
                                   netplay_address, netplay_port, created_at, expires_at)
               VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?) RETURNING id AS "id!""#,
            client.user_id,
            user_id,
            invite.game.game_key,
            title,
            invite.game.platform,
            address,
            port,
            now,
            expires_at
        )
        .fetch_one(&mut *transaction)
        .await?;
        sent.push((user_id, id));
    }
    transaction.commit().await?;
    for (user_id, invite_id) in sent {
        state.live.publish(
            Audience::Users(vec![user_id]),
            LiveEvent::InviteReceived { invite_id },
        );
    }
    Ok(StatusCode::CREATED)
}

/// The recipient accepts or declines, or the sender cancels: it stops waiting.
async fn close(
    State(state): State<AppState>,
    client: Client,
    Path(invite_id): Path<i64>,
) -> ApiResult<StatusCode> {
    let now = now_seconds();
    let closed = sqlx::query!(
        "UPDATE invites SET closed_at = COALESCE(closed_at, ?1)
         WHERE id = ?2 AND (to_user_id = ?3 OR from_user_id = ?3)",
        now,
        invite_id,
        client.user_id
    )
    .execute(&state.pool)
    .await?;
    if closed.rows_affected() == 0 {
        return Err(ApiError::NotFound);
    }
    Ok(StatusCode::NO_CONTENT)
}
