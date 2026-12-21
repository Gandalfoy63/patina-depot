//! Direct messages between friends, blocks and reports, plus the owner's
//! moderation. The owner reads only reported messages; muting a person or
//! turning chat off for a key stops sending, never reading.

use std::collections::HashMap;
use std::time::Duration;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use patina_core::chat::{
    BlockUpdate, CHAT_PAGE_SIZE, ChatLimit, ChatMessage, ChatPage, ChatReport, ChatStatus,
    Conversation, MESSAGES_PER_MINUTE, NewChatMessage, is_valid_message,
};
use patina_core::events::LiveEvent;
use patina_core::feed::PersonRef;
use patina_core::social::PresenceGame;
use serde::Deserialize;
use sqlx::SqlitePool;

use super::social::{active_users, invalid};
use crate::auth::{Client, Owner};
use crate::db::now_seconds;
use crate::error::{ApiError, ApiResult};
use crate::live::Audience;
use crate::state::AppState;

pub(crate) const RATE_WINDOW_SECONDS: i64 = 60;
const MAX_OPEN_REPORTS: i64 = 500;

pub fn client_router() -> Router<AppState> {
    Router::new()
        .route("/chat/status", get(status))
        .route("/chat/conversations", get(conversations))
        .route(
            "/chat/conversations/{user_id}",
            get(conversation).post(send_message),
        )
        .route("/chat/conversations/{user_id}/read", put(mark_read))
        .route("/chat/messages/{message_id}", delete(delete_message))
        .route("/chat/messages/{message_id}/report", post(report_message))
        .route("/chat/blocks/{user_id}", put(update_block))
}

/// Under `/admin`.
pub fn admin_router() -> Router<AppState> {
    Router::new()
        .route("/chat/reports", get(list_reports))
        .route("/chat/reports/{report_id}", delete(dismiss_report))
        .route("/chat/messages/{message_id}", delete(remove_message))
}

/// Tells both people of a conversation, on every launcher of theirs, that it changed.
fn conversation_changed(state: &AppState, from: i64, to: i64, is_new_message: bool) {
    state.live.publish(
        Audience::Users(vec![to]),
        LiveEvent::ChatChanged {
            user_id: from,
            is_new_message,
        },
    );
    state.live.publish(
        Audience::Users(vec![from]),
        LiveEvent::ChatChanged {
            user_id: to,
            is_new_message: false,
        },
    );
}

struct MessageRow {
    id: i64,
    from_user_id: i64,
    body: String,
    game_key: Option<String>,
    game_title: Option<String>,
    game_platform: Option<String>,
    created_at: i64,
    deleted_at: Option<i64>,
}

impl MessageRow {
    fn into_message(self) -> ChatMessage {
        let game = match (self.game_key, self.game_title, self.game_platform) {
            (Some(game_key), Some(title), Some(platform)) => Some(PresenceGame {
                game_key,
                title,
                platform,
            }),
            _ => None,
        };
        ChatMessage {
            id: self.id,
            from_user_id: self.from_user_id,
            body: self.body,
            game,
            is_deleted: self.deleted_at.is_some(),
            created_at: self.created_at,
        }
    }
}

async fn is_friend(pool: &SqlitePool, first: i64, second: i64) -> ApiResult<bool> {
    let (low, high) = (first.min(second), first.max(second));
    Ok(sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM friendships WHERE user_id = ? AND friend_id = ?) AS "is_friend!: bool""#,
        low,
        high
    )
    .fetch_one(pool)
    .await?)
}

/// Whether `blocker` blocked `blocked`.
async fn has_blocked(pool: &SqlitePool, blocker: i64, blocked: i64) -> ApiResult<bool> {
    Ok(sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM chat_blocks WHERE user_id = ? AND blocked_user_id = ?) AS "has_blocked!: bool""#,
        blocker,
        blocked
    )
    .fetch_one(pool)
    .await?)
}

pub(crate) async fn can_send_between(
    pool: &SqlitePool,
    viewer: i64,
    other: i64,
) -> ApiResult<bool> {
    Ok(is_friend(pool, viewer, other).await?
        && !has_blocked(pool, viewer, other).await?
        && !has_blocked(pool, other, viewer).await?)
}

/// Why the owner stops this key sending, if they do.
pub(crate) async fn chat_limit(
    pool: &SqlitePool,
    client: &Client,
) -> ApiResult<(Option<ChatLimit>, Option<i64>)> {
    let row = sqlx::query!(
        r#"SELECT k.can_chat AS "can_chat: bool", u.chat_muted_until
           FROM client_keys k JOIN users u ON u.id = k.user_id WHERE k.id = ?"#,
        client.key_id
    )
    .fetch_one(pool)
    .await?;
    let muted_until = row.chat_muted_until.filter(|until| *until > now_seconds());
    let limit = if !row.can_chat {
        Some(ChatLimit::KeyDisabled)
    } else if muted_until.is_some() {
        Some(ChatLimit::Muted)
    } else {
        None
    };
    Ok((limit, muted_until))
}

async fn unread_total(pool: &SqlitePool, user_id: i64) -> ApiResult<i64> {
    Ok(sqlx::query_scalar!(
        r#"SELECT COUNT(*) AS "count!: i64" FROM messages m JOIN users u ON u.id = m.from_user_id
           WHERE m.to_user_id = ? AND m.read_at IS NULL AND m.deleted_at IS NULL
             AND u.disabled_at IS NULL"#,
        user_id
    )
    .fetch_one(pool)
    .await?)
}

fn count(value: i64) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

async fn status(State(state): State<AppState>, client: Client) -> ApiResult<Json<ChatStatus>> {
    let (limit, muted_until) = chat_limit(&state.pool, &client).await?;
    Ok(Json(ChatStatus {
        limit,
        muted_until,
        unread: count(unread_total(&state.pool, client.user_id).await?),
    }))
}

/// Friends, and anyone the viewer has messages with, latest message first.
async fn conversations(
    State(state): State<AppState>,
    client: Client,
) -> ApiResult<Json<Vec<Conversation>>> {
    let viewer = client.user_id;
    let names: HashMap<i64, String> = active_users(&state.pool)
        .await?
        .into_iter()
        .map(|user| (user.id, user.display_name))
        .collect();
    let partners = sqlx::query_scalar!(
        r#"SELECT CASE WHEN user_id = ?1 THEN friend_id ELSE user_id END AS "id!: i64"
           FROM friendships WHERE user_id = ?1 OR friend_id = ?1
           UNION
           SELECT CASE WHEN from_user_id = ?1 THEN to_user_id ELSE from_user_id END
           FROM messages WHERE from_user_id = ?1 OR to_user_id = ?1"#,
        viewer
    )
    .fetch_all(&state.pool)
    .await?;
    let mut list = Vec::new();
    for partner in partners {
        let Some(display_name) = names.get(&partner) else {
            continue;
        };
        let last_message = sqlx::query_as!(
            MessageRow,
            "SELECT id, from_user_id, body, game_key, game_title, game_platform, created_at, deleted_at
             FROM messages
             WHERE (from_user_id = ?1 AND to_user_id = ?2) OR (from_user_id = ?2 AND to_user_id = ?1)
             ORDER BY id DESC LIMIT 1",
            viewer,
            partner
        )
        .fetch_optional(&state.pool)
        .await?
        .map(MessageRow::into_message);
        let unread = sqlx::query_scalar!(
            r#"SELECT COUNT(*) AS "count!: i64" FROM messages
               WHERE from_user_id = ? AND to_user_id = ? AND read_at IS NULL AND deleted_at IS NULL"#,
            partner,
            viewer
        )
        .fetch_one(&state.pool)
        .await?;
        list.push(Conversation {
            person: PersonRef {
                id: partner,
                display_name: display_name.clone(),
            },
            last_message,
            unread: count(unread),
            can_send: can_send_between(&state.pool, viewer, partner).await?,
            is_blocked: has_blocked(&state.pool, viewer, partner).await?,
        });
    }
    list.sort_by(|first, second| {
        let time = |conversation: &Conversation| {
            conversation
                .last_message
                .as_ref()
                .map_or(0, |message| message.created_at)
        };
        time(second).cmp(&time(first)).then_with(|| {
            first
                .person
                .display_name
                .to_lowercase()
                .cmp(&second.person.display_name.to_lowercase())
        })
    });
    Ok(Json(list))
}

/// The other person, when active; a disabled person's messages are gone with them.
async fn other_person(state: &AppState, viewer: i64, user_id: i64) -> ApiResult<()> {
    if user_id == viewer {
        return Err(invalid("A conversation needs someone else."));
    }
    let is_active = active_users(&state.pool)
        .await?
        .iter()
        .any(|user| user.id == user_id);
    if !is_active {
        return Err(ApiError::NotFound);
    }
    Ok(())
}

#[derive(Debug, Deserialize)]
struct PageQuery {
    before_id: Option<i64>,
}

async fn conversation(
    State(state): State<AppState>,
    client: Client,
    Path(user_id): Path<i64>,
    Query(query): Query<PageQuery>,
) -> ApiResult<Json<ChatPage>> {
    other_person(&state, client.user_id, user_id).await?;
    let page_size = i64::try_from(CHAT_PAGE_SIZE).unwrap_or(i64::MAX);
    let mut rows = sqlx::query_as!(
        MessageRow,
        "SELECT id, from_user_id, body, game_key, game_title, game_platform, created_at, deleted_at
         FROM messages
         WHERE ((from_user_id = ?1 AND to_user_id = ?2) OR (from_user_id = ?2 AND to_user_id = ?1))
           AND (?3 IS NULL OR id < ?3)
         ORDER BY id DESC LIMIT ?4",
        client.user_id,
        user_id,
        query.before_id,
        page_size
    )
    .fetch_all(&state.pool)
    .await?;
    let next_before = (rows.len() == CHAT_PAGE_SIZE)
        .then(|| rows.last().map(|row| row.id))
        .flatten();
    rows.reverse();
    Ok(Json(ChatPage {
        messages: rows.into_iter().map(MessageRow::into_message).collect(),
        next_before,
    }))
}

async fn send_message(
    State(state): State<AppState>,
    client: Client,
    Path(user_id): Path<i64>,
    Json(message): Json<NewChatMessage>,
) -> ApiResult<(StatusCode, Json<ChatMessage>)> {
    if !is_valid_message(&message) {
        return Err(invalid("The message is empty, too long or not valid."));
    }
    other_person(&state, client.user_id, user_id).await?;
    match chat_limit(&state.pool, &client).await?.0 {
        Some(ChatLimit::KeyDisabled) => {
            return Err(ApiError::Conflict(
                "The Depot owner turned chat off for this device.".to_owned(),
            ));
        }
        Some(ChatLimit::Muted) => {
            return Err(ApiError::Conflict(
                "The Depot owner muted your chat for now.".to_owned(),
            ));
        }
        None => {}
    }
    if !can_send_between(&state.pool, client.user_id, user_id).await? {
        return Err(ApiError::Conflict(
            "You can message friends only, and not someone either of you blocked.".to_owned(),
        ));
    }
    let now = now_seconds();
    let window_start = now - RATE_WINDOW_SECONDS;
    let recent = sqlx::query_scalar!(
        r#"SELECT COUNT(*) AS "count!: i64" FROM messages WHERE from_user_id = ? AND created_at > ?"#,
        client.user_id,
        window_start
    )
    .fetch_one(&state.pool)
    .await?;
    if recent >= MESSAGES_PER_MINUTE {
        let wait = u64::try_from(RATE_WINDOW_SECONDS).unwrap_or(1);
        return Err(ApiError::RateLimited(Duration::from_secs(wait)));
    }
    let body = message.body.trim();
    let game = message.game.as_ref();
    let (game_key, game_title, game_platform) = (
        game.map(|game| game.game_key.as_str()),
        game.map(|game| game.title.trim()),
        game.map(|game| game.platform.as_str()),
    );
    let row = sqlx::query_as!(
        MessageRow,
        r#"INSERT INTO messages (from_user_id, to_user_id, body, game_key, game_title, game_platform, created_at)
         VALUES (?, ?, ?, ?, ?, ?, ?)
         RETURNING id AS "id!", from_user_id, body, game_key, game_title, game_platform, created_at, deleted_at"#,
        client.user_id,
        user_id,
        body,
        game_key,
        game_title,
        game_platform,
        now
    )
    .fetch_one(&state.pool)
    .await?;
    conversation_changed(&state, client.user_id, user_id, true);
    Ok((StatusCode::CREATED, Json(row.into_message())))
}

async fn mark_read(
    State(state): State<AppState>,
    client: Client,
    Path(user_id): Path<i64>,
) -> ApiResult<StatusCode> {
    let now = now_seconds();
    let read = sqlx::query!(
        "UPDATE messages SET read_at = ? WHERE from_user_id = ? AND to_user_id = ? AND read_at IS NULL",
        now,
        user_id,
        client.user_id
    )
    .execute(&state.pool)
    .await?;
    if read.rows_affected() > 0 {
        conversation_changed(&state, user_id, client.user_id, false);
    }
    Ok(StatusCode::NO_CONTENT)
}

/// Empties a message and keeps its place, so replies still make sense.
async fn empty_message(pool: &SqlitePool, message_id: i64) -> ApiResult<()> {
    let now = now_seconds();
    sqlx::query!(
        "UPDATE messages SET body = '', game_key = NULL, game_title = NULL, game_platform = NULL,
                deleted_at = COALESCE(deleted_at, ?)
         WHERE id = ?",
        now,
        message_id
    )
    .execute(pool)
    .await?;
    sqlx::query!(
        "UPDATE chat_reports SET resolved_at = COALESCE(resolved_at, ?) WHERE message_id = ?",
        now,
        message_id
    )
    .execute(pool)
    .await?;
    Ok(())
}

async fn delete_message(
    State(state): State<AppState>,
    client: Client,
    Path(message_id): Path<i64>,
) -> ApiResult<StatusCode> {
    let row = sqlx::query!(
        "SELECT from_user_id, to_user_id FROM messages WHERE id = ? AND (from_user_id = ?2 OR to_user_id = ?2)",
        message_id,
        client.user_id
    )
    .fetch_optional(&state.pool)
    .await?
    .ok_or(ApiError::NotFound)?;
    if row.from_user_id != client.user_id {
        return Err(ApiError::NotYours);
    }
    empty_message(&state.pool, message_id).await?;
    conversation_changed(&state, row.from_user_id, row.to_user_id, false);
    Ok(StatusCode::NO_CONTENT)
}

async fn report_message(
    State(state): State<AppState>,
    client: Client,
    Path(message_id): Path<i64>,
) -> ApiResult<StatusCode> {
    let is_received = sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM messages WHERE id = ? AND to_user_id = ? AND deleted_at IS NULL)
           AS "is_received!: bool""#,
        message_id,
        client.user_id
    )
    .fetch_one(&state.pool)
    .await?;
    if !is_received {
        return Err(ApiError::NotFound);
    }
    let open = sqlx::query_scalar!(
        r#"SELECT COUNT(*) AS "count!: i64" FROM chat_reports WHERE resolved_at IS NULL"#
    )
    .fetch_one(&state.pool)
    .await?;
    if open >= MAX_OPEN_REPORTS {
        return Err(ApiError::Conflict(
            "The owner has too many reports waiting. Try again later.".to_owned(),
        ));
    }
    let now = now_seconds();
    sqlx::query!(
        "INSERT INTO chat_reports (message_id, reporter_id, created_at) VALUES (?, ?, ?)
         ON CONFLICT (message_id, reporter_id) DO NOTHING",
        message_id,
        client.user_id,
        now
    )
    .execute(&state.pool)
    .await?;
    tracing::info!(message_id, "a chat message was reported");
    Ok(StatusCode::NO_CONTENT)
}

async fn update_block(
    State(state): State<AppState>,
    client: Client,
    Path(user_id): Path<i64>,
    Json(update): Json<BlockUpdate>,
) -> ApiResult<StatusCode> {
    other_person(&state, client.user_id, user_id).await?;
    if update.is_blocked {
        let now = now_seconds();
        sqlx::query!(
            "INSERT OR IGNORE INTO chat_blocks (user_id, blocked_user_id, created_at) VALUES (?, ?, ?)",
            client.user_id,
            user_id,
            now
        )
        .execute(&state.pool)
        .await?;
    } else {
        sqlx::query!(
            "DELETE FROM chat_blocks WHERE user_id = ? AND blocked_user_id = ?",
            client.user_id,
            user_id
        )
        .execute(&state.pool)
        .await?;
    }
    // They learn only that they can no longer send, from their next fetch.
    conversation_changed(&state, client.user_id, user_id, false);
    Ok(StatusCode::NO_CONTENT)
}

async fn list_reports(
    State(state): State<AppState>,
    _owner: Owner,
) -> ApiResult<Json<Vec<ChatReport>>> {
    let rows = sqlx::query!(
        r#"SELECT r.id, r.message_id, r.created_at AS reported_at, m.body, m.created_at AS sent_at,
                  m.deleted_at, m.from_user_id, f.display_name AS from_name,
                  m.to_user_id, t.display_name AS to_name
           FROM chat_reports r
           JOIN messages m ON m.id = r.message_id
           JOIN users f ON f.id = m.from_user_id
           JOIN users t ON t.id = m.to_user_id
           WHERE r.resolved_at IS NULL
           ORDER BY r.created_at"#
    )
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(
        rows.into_iter()
            .map(|row| ChatReport {
                id: row.id,
                message_id: row.message_id,
                from: PersonRef {
                    id: row.from_user_id,
                    display_name: row.from_name,
                },
                to: PersonRef {
                    id: row.to_user_id,
                    display_name: row.to_name,
                },
                body: row.body,
                is_deleted: row.deleted_at.is_some(),
                sent_at: row.sent_at,
                reported_at: row.reported_at,
            })
            .collect(),
    ))
}

async fn dismiss_report(
    State(state): State<AppState>,
    _owner: Owner,
    Path(report_id): Path<i64>,
) -> ApiResult<StatusCode> {
    let now = now_seconds();
    let dismissed = sqlx::query!(
        "UPDATE chat_reports SET resolved_at = COALESCE(resolved_at, ?) WHERE id = ?",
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

async fn remove_message(
    State(state): State<AppState>,
    _owner: Owner,
    Path(message_id): Path<i64>,
) -> ApiResult<StatusCode> {
    let row = sqlx::query!(
        "SELECT from_user_id, to_user_id FROM messages WHERE id = ?",
        message_id
    )
    .fetch_optional(&state.pool)
    .await?
    .ok_or(ApiError::NotFound)?;
    empty_message(&state.pool, message_id).await?;
    tracing::info!(message_id, "the owner deleted a chat message");
    conversation_changed(&state, row.from_user_id, row.to_user_id, false);
    Ok(StatusCode::NO_CONTENT)
}
