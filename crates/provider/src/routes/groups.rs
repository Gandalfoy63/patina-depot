//! Groups: members with roles, invites, a chat channel and a shared list of
//! games. A group answers only to its members and the people invited to
//! it; anyone else gets not found, so a group's existence never leaks.

use std::collections::HashMap;
use std::time::Duration;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use patina_core::chat::{ChatLimit, MESSAGES_PER_MINUTE, NewChatMessage, is_valid_message};
use patina_core::events::LiveEvent;
use patina_core::feed::PersonRef;
use patina_core::groups::{
    GROUP_PAGE_SIZE, GroupDetail, GroupGame, GroupGameUpdate, GroupMember, GroupMessage,
    GroupMessagePage, GroupRole, GroupRoleUpdate, GroupSummary, GroupUpdate, MAX_GROUP_GAMES,
    MAX_GROUP_MEMBERS, MAX_OWNED_GROUPS, MAX_PENDING_GROUP_INVITES, is_valid_group,
};
use patina_core::social::{PresenceGame, is_valid_game};
use serde::Deserialize;
use sqlx::SqlitePool;

use super::chat::{RATE_WINDOW_SECONDS, chat_limit};
use super::social::{active_users, invalid};
use crate::auth::Client;
use crate::db::now_seconds;
use crate::error::{ApiError, ApiResult};
use crate::live::Audience;
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/social/groups", get(list_groups).post(create_group))
        .route(
            "/social/groups/{group_id}",
            get(group_detail).put(update_group).delete(delete_group),
        )
        .route(
            "/social/groups/{group_id}/invites/{user_id}",
            post(invite).delete(cancel_invite),
        )
        .route("/social/groups/{group_id}/join", post(join))
        .route(
            "/social/groups/{group_id}/members/{user_id}",
            delete(remove_member),
        )
        .route(
            "/social/groups/{group_id}/members/{user_id}/role",
            put(set_role),
        )
        .route("/social/groups/{group_id}/games", put(update_game))
        .route(
            "/social/groups/{group_id}/messages",
            get(messages).post(send_message),
        )
        .route("/social/groups/{group_id}/read", put(mark_read))
        .route(
            "/social/groups/{group_id}/messages/{message_id}",
            delete(delete_message),
        )
}

/// The viewer's place in a group.
enum Standing {
    Member(GroupRole),
    Invited,
}

async fn standing(pool: &SqlitePool, group_id: i64, user_id: i64) -> ApiResult<Option<Standing>> {
    let role = sqlx::query_scalar!(
        "SELECT role FROM group_members WHERE group_id = ? AND user_id = ?",
        group_id,
        user_id
    )
    .fetch_optional(pool)
    .await?;
    if let Some(role) = role {
        // The table's CHECK keeps other values out.
        return Ok(Some(Standing::Member(
            GroupRole::parse(&role).unwrap_or(GroupRole::Member),
        )));
    }
    let is_invited = sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM group_invites WHERE group_id = ? AND user_id = ?) AS "is_invited!: bool""#,
        group_id,
        user_id
    )
    .fetch_one(pool)
    .await?;
    Ok(is_invited.then_some(Standing::Invited))
}

/// The viewer's role, or not found when they are not a member.
pub(super) async fn member_role(
    pool: &SqlitePool,
    group_id: i64,
    user_id: i64,
) -> ApiResult<GroupRole> {
    match standing(pool, group_id, user_id).await? {
        Some(Standing::Member(role)) => Ok(role),
        _ => Err(ApiError::NotFound),
    }
}

async fn moderator_role(pool: &SqlitePool, group_id: i64, user_id: i64) -> ApiResult<GroupRole> {
    let role = member_role(pool, group_id, user_id).await?;
    if !role.can_moderate() {
        return Err(ApiError::NotYours);
    }
    Ok(role)
}

async fn member_ids(pool: &SqlitePool, group_id: i64) -> ApiResult<Vec<i64>> {
    Ok(sqlx::query_scalar!(
        "SELECT user_id FROM group_members WHERE group_id = ?",
        group_id
    )
    .fetch_all(pool)
    .await?)
}

/// Tells every member, on every launcher, that the group changed.
pub(super) async fn group_changed(
    state: &AppState,
    group_id: i64,
    author: Option<i64>,
    is_new_message: bool,
) -> ApiResult<()> {
    let members = member_ids(&state.pool, group_id).await?;
    let (others, author): (Vec<i64>, Vec<i64>) = members
        .into_iter()
        .partition(|member| Some(*member) != author);
    state.live.publish(
        Audience::Users(others),
        LiveEvent::GroupChanged {
            group_id,
            is_new_message,
        },
    );
    if !author.is_empty() {
        state.live.publish(
            Audience::Users(author),
            LiveEvent::GroupChanged {
                group_id,
                is_new_message: false,
            },
        );
    }
    Ok(())
}

pub(super) async fn names(pool: &SqlitePool) -> ApiResult<HashMap<i64, String>> {
    Ok(active_users(pool)
        .await?
        .into_iter()
        .map(|user| (user.id, user.display_name))
        .collect())
}

pub(super) fn person(names: &HashMap<i64, String>, id: i64) -> Option<PersonRef> {
    names.get(&id).map(|display_name| PersonRef {
        id,
        display_name: display_name.clone(),
    })
}

async fn summary(pool: &SqlitePool, group_id: i64, viewer: i64) -> ApiResult<GroupSummary> {
    let row = sqlx::query!(
        r#"SELECT g.id AS "id!", g.name, g.description, g.banner_game_key,
                  b.title AS "banner_title?", b.platform AS "banner_platform?",
                  (SELECT COUNT(*) FROM group_members m JOIN users u ON u.id = m.user_id
                   WHERE m.group_id = g.id AND u.disabled_at IS NULL) AS "member_count!: i64",
                  me.role AS "my_role?",
                  (SELECT COUNT(*) FROM group_messages x
                   WHERE x.group_id = g.id AND x.id > me.last_read_message_id
                     AND x.user_id <> ?2 AND x.deleted_at IS NULL) AS "unread!: i64"
           FROM groups g
           LEFT JOIN group_games b ON b.group_id = g.id AND b.game_key = g.banner_game_key
           LEFT JOIN group_members me ON me.group_id = g.id AND me.user_id = ?2
           WHERE g.id = ?1"#,
        group_id,
        viewer
    )
    .fetch_optional(pool)
    .await?
    .ok_or(ApiError::NotFound)?;
    let banner = match (row.banner_game_key, row.banner_title, row.banner_platform) {
        (Some(game_key), Some(title), Some(platform)) => Some(PresenceGame {
            game_key,
            title,
            platform,
        }),
        _ => None,
    };
    let my_role = row.my_role.as_deref().and_then(GroupRole::parse);
    Ok(GroupSummary {
        id: row.id,
        name: row.name,
        description: row.description,
        banner,
        member_count: u32::try_from(row.member_count).unwrap_or(u32::MAX),
        unread: if my_role.is_some() {
            u32::try_from(row.unread).unwrap_or(u32::MAX)
        } else {
            0
        },
        my_role,
    })
}

async fn list_groups(
    State(state): State<AppState>,
    client: Client,
) -> ApiResult<Json<Vec<GroupSummary>>> {
    let ids = sqlx::query_scalar!(
        "SELECT group_id FROM group_members WHERE user_id = ?1
         UNION SELECT group_id FROM group_invites WHERE user_id = ?1",
        client.user_id
    )
    .fetch_all(&state.pool)
    .await?;
    let mut groups = Vec::with_capacity(ids.len());
    for id in ids {
        groups.push(summary(&state.pool, id, client.user_id).await?);
    }
    groups.sort_by_key(|group| group.name.to_lowercase());
    Ok(Json(groups))
}

fn checked(update: &GroupUpdate) -> ApiResult<(String, String)> {
    if !is_valid_group(update) {
        return Err(invalid(
            "A group needs a name of one line, and a shorter description.",
        ));
    }
    Ok((
        update.name.trim().to_owned(),
        update.description.trim().to_owned(),
    ))
}

async fn create_group(
    State(state): State<AppState>,
    client: Client,
    Json(update): Json<GroupUpdate>,
) -> ApiResult<(StatusCode, Json<GroupSummary>)> {
    let (name, description) = checked(&update)?;
    let owned = sqlx::query_scalar!(
        r#"SELECT COUNT(*) AS "count!: i64" FROM group_members WHERE user_id = ? AND role = 'owner'"#,
        client.user_id
    )
    .fetch_one(&state.pool)
    .await?;
    if owned >= MAX_OWNED_GROUPS {
        return Err(ApiError::Conflict(format!(
            "You own {MAX_OWNED_GROUPS} groups already. Delete one or hand it over first."
        )));
    }
    let now = now_seconds();
    let mut transaction = state.pool.begin().await?;
    let group_id = sqlx::query_scalar!(
        r#"INSERT INTO groups (name, description, created_at, updated_at) VALUES (?, ?, ?, ?)
           RETURNING id AS "id!""#,
        name,
        description,
        now,
        now
    )
    .fetch_one(&mut *transaction)
    .await?;
    sqlx::query!(
        "INSERT INTO group_members (group_id, user_id, role, joined_at) VALUES (?, ?, 'owner', ?)",
        group_id,
        client.user_id,
        now
    )
    .execute(&mut *transaction)
    .await?;
    transaction.commit().await?;
    let created = summary(&state.pool, group_id, client.user_id).await?;
    Ok((StatusCode::CREATED, Json(created)))
}

async fn group_detail(
    State(state): State<AppState>,
    client: Client,
    Path(group_id): Path<i64>,
) -> ApiResult<Json<GroupDetail>> {
    let pool = &state.pool;
    let can_moderate = match standing(pool, group_id, client.user_id).await? {
        Some(Standing::Member(role)) => role.can_moderate(),
        Some(Standing::Invited) => false,
        None => return Err(ApiError::NotFound),
    };
    let names = names(pool).await?;
    let mut members: Vec<GroupMember> = sqlx::query!(
        "SELECT user_id, role, joined_at FROM group_members WHERE group_id = ?",
        group_id
    )
    .fetch_all(pool)
    .await?
    .into_iter()
    .filter_map(|row| {
        Some(GroupMember {
            person: person(&names, row.user_id)?,
            role: GroupRole::parse(&row.role)?,
            joined_at: row.joined_at,
        })
    })
    .collect();
    members.sort_by(|first, second| {
        second.role.cmp(&first.role).then_with(|| {
            first
                .person
                .display_name
                .to_lowercase()
                .cmp(&second.person.display_name.to_lowercase())
        })
    });
    let games = sqlx::query!(
        "SELECT game_key, title, platform, added_by, added_at FROM group_games
         WHERE group_id = ? ORDER BY title COLLATE NOCASE",
        group_id
    )
    .fetch_all(pool)
    .await?
    .into_iter()
    .filter_map(|row| {
        Some(GroupGame {
            added_by: person(&names, row.added_by)?,
            game: PresenceGame {
                game_key: row.game_key,
                title: row.title,
                platform: row.platform,
            },
            added_at: row.added_at,
        })
    })
    .collect();
    let invited = if can_moderate {
        sqlx::query_scalar!(
            "SELECT user_id FROM group_invites WHERE group_id = ? ORDER BY created_at",
            group_id
        )
        .fetch_all(pool)
        .await?
        .into_iter()
        .filter_map(|id| person(&names, id))
        .collect()
    } else {
        Vec::new()
    };
    Ok(Json(GroupDetail {
        summary: summary(pool, group_id, client.user_id).await?,
        members,
        games,
        invited,
    }))
}

async fn update_group(
    State(state): State<AppState>,
    client: Client,
    Path(group_id): Path<i64>,
    Json(update): Json<GroupUpdate>,
) -> ApiResult<Json<GroupSummary>> {
    moderator_role(&state.pool, group_id, client.user_id).await?;
    let (name, description) = checked(&update)?;
    if let Some(game_key) = &update.banner_game_key {
        let is_listed = sqlx::query_scalar!(
            r#"SELECT EXISTS (SELECT 1 FROM group_games WHERE group_id = ? AND game_key = ?) AS "is_listed!: bool""#,
            group_id,
            game_key
        )
        .fetch_one(&state.pool)
        .await?;
        if !is_listed {
            return Err(invalid("The banner must be a game from the group's list."));
        }
    }
    let now = now_seconds();
    sqlx::query!(
        "UPDATE groups SET name = ?, description = ?, banner_game_key = ?, updated_at = ? WHERE id = ?",
        name,
        description,
        update.banner_game_key,
        now,
        group_id
    )
    .execute(&state.pool)
    .await?;
    group_changed(&state, group_id, Some(client.user_id), false).await?;
    Ok(Json(summary(&state.pool, group_id, client.user_id).await?))
}

async fn delete_group(
    State(state): State<AppState>,
    client: Client,
    Path(group_id): Path<i64>,
) -> ApiResult<StatusCode> {
    if member_role(&state.pool, group_id, client.user_id).await? != GroupRole::Owner {
        return Err(ApiError::NotYours);
    }
    let members = member_ids(&state.pool, group_id).await?;
    sqlx::query!("DELETE FROM groups WHERE id = ?", group_id)
        .execute(&state.pool)
        .await?;
    state.live.publish(
        Audience::Users(members),
        LiveEvent::GroupChanged {
            group_id,
            is_new_message: false,
        },
    );
    Ok(StatusCode::NO_CONTENT)
}

async fn invite(
    State(state): State<AppState>,
    client: Client,
    Path((group_id, user_id)): Path<(i64, i64)>,
) -> ApiResult<StatusCode> {
    let pool = &state.pool;
    moderator_role(pool, group_id, client.user_id).await?;
    let is_active = active_users(pool)
        .await?
        .iter()
        .any(|user| user.id == user_id);
    if !is_active {
        return Err(ApiError::NotFound);
    }
    if standing(pool, group_id, user_id).await?.is_some() {
        return Err(ApiError::Conflict(
            "This person is already in the group or invited.".to_owned(),
        ));
    }
    let row = sqlx::query!(
        r#"SELECT (SELECT COUNT(*) FROM group_members WHERE group_id = ?1) AS "members!: i64",
                  (SELECT COUNT(*) FROM group_invites WHERE group_id = ?1) AS "invites!: i64""#,
        group_id
    )
    .fetch_one(pool)
    .await?;
    if row.members + row.invites >= MAX_GROUP_MEMBERS || row.invites >= MAX_PENDING_GROUP_INVITES {
        return Err(ApiError::Conflict(
            "The group is full, counting the people already invited.".to_owned(),
        ));
    }
    let now = now_seconds();
    sqlx::query!(
        "INSERT INTO group_invites (group_id, user_id, invited_by, created_at) VALUES (?, ?, ?, ?)",
        group_id,
        user_id,
        client.user_id,
        now
    )
    .execute(pool)
    .await?;
    state.live.publish(
        Audience::Users(vec![user_id]),
        LiveEvent::GroupInviteReceived { group_id },
    );
    group_changed(&state, group_id, Some(client.user_id), false).await?;
    Ok(StatusCode::CREATED)
}

/// A moderator takes an invite back, or the invited person declines it.
async fn cancel_invite(
    State(state): State<AppState>,
    client: Client,
    Path((group_id, user_id)): Path<(i64, i64)>,
) -> ApiResult<StatusCode> {
    if user_id != client.user_id {
        moderator_role(&state.pool, group_id, client.user_id).await?;
    }
    let removed = sqlx::query!(
        "DELETE FROM group_invites WHERE group_id = ? AND user_id = ?",
        group_id,
        user_id
    )
    .execute(&state.pool)
    .await?;
    if removed.rows_affected() == 0 {
        return Err(ApiError::NotFound);
    }
    state.live.publish(
        Audience::Users(vec![user_id]),
        LiveEvent::GroupChanged {
            group_id,
            is_new_message: false,
        },
    );
    group_changed(&state, group_id, None, false).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn join(
    State(state): State<AppState>,
    client: Client,
    Path(group_id): Path<i64>,
) -> ApiResult<Json<GroupSummary>> {
    let pool = &state.pool;
    if !matches!(
        standing(pool, group_id, client.user_id).await?,
        Some(Standing::Invited)
    ) {
        return Err(ApiError::NotFound);
    }
    let now = now_seconds();
    let newest = sqlx::query_scalar!(
        r#"SELECT COALESCE(MAX(id), 0) AS "newest!: i64" FROM group_messages WHERE group_id = ?"#,
        group_id
    )
    .fetch_one(pool)
    .await?;
    let mut transaction = pool.begin().await?;
    sqlx::query!(
        "DELETE FROM group_invites WHERE group_id = ? AND user_id = ?",
        group_id,
        client.user_id
    )
    .execute(&mut *transaction)
    .await?;
    // Joining starts with the history read, so the badge counts only what comes next.
    sqlx::query!(
        "INSERT INTO group_members (group_id, user_id, role, joined_at, last_read_message_id)
         VALUES (?, ?, 'member', ?, ?)",
        group_id,
        client.user_id,
        now,
        newest
    )
    .execute(&mut *transaction)
    .await?;
    transaction.commit().await?;
    group_changed(&state, group_id, Some(client.user_id), false).await?;
    Ok(Json(summary(pool, group_id, client.user_id).await?))
}

/// A member leaves, or a moderator removes someone of a lower role.
async fn remove_member(
    State(state): State<AppState>,
    client: Client,
    Path((group_id, user_id)): Path<(i64, i64)>,
) -> ApiResult<StatusCode> {
    let pool = &state.pool;
    let my_role = member_role(pool, group_id, client.user_id).await?;
    let their_role = member_role(pool, group_id, user_id).await?;
    if user_id == client.user_id {
        if my_role == GroupRole::Owner {
            return Err(ApiError::Conflict(
                "Hand the group to someone else or delete it before leaving.".to_owned(),
            ));
        }
    } else if !my_role.can_moderate() || their_role >= my_role {
        return Err(ApiError::NotYours);
    }
    sqlx::query!(
        "DELETE FROM group_members WHERE group_id = ? AND user_id = ?",
        group_id,
        user_id
    )
    .execute(pool)
    .await?;
    state.live.publish(
        Audience::Users(vec![user_id]),
        LiveEvent::GroupChanged {
            group_id,
            is_new_message: false,
        },
    );
    group_changed(&state, group_id, None, false).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// The owner names moderators and members, or hands the group over.
async fn set_role(
    State(state): State<AppState>,
    client: Client,
    Path((group_id, user_id)): Path<(i64, i64)>,
    Json(update): Json<GroupRoleUpdate>,
) -> ApiResult<StatusCode> {
    let pool = &state.pool;
    if member_role(pool, group_id, client.user_id).await? != GroupRole::Owner {
        return Err(ApiError::NotYours);
    }
    member_role(pool, group_id, user_id).await?;
    if user_id == client.user_id {
        return Err(invalid("Hand the group to another member instead."));
    }
    let role = update.role.as_str();
    let mut transaction = pool.begin().await?;
    if update.role == GroupRole::Owner {
        // The old owner steps down first: the index allows one owner.
        sqlx::query!(
            "UPDATE group_members SET role = 'moderator' WHERE group_id = ? AND user_id = ?",
            group_id,
            client.user_id
        )
        .execute(&mut *transaction)
        .await?;
    }
    sqlx::query!(
        "UPDATE group_members SET role = ? WHERE group_id = ? AND user_id = ?",
        role,
        group_id,
        user_id
    )
    .execute(&mut *transaction)
    .await?;
    transaction.commit().await?;
    group_changed(&state, group_id, None, false).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Any member adds a game to the list; the one who added it or a moderator removes it.
async fn update_game(
    State(state): State<AppState>,
    client: Client,
    Path(group_id): Path<i64>,
    Json(update): Json<GroupGameUpdate>,
) -> ApiResult<StatusCode> {
    let pool = &state.pool;
    let role = member_role(pool, group_id, client.user_id).await?;
    if !is_valid_game(&update.game) {
        return Err(invalid("The game is not valid."));
    }
    let game = &update.game;
    if update.is_added {
        let count = sqlx::query_scalar!(
            r#"SELECT COUNT(*) AS "count!: i64" FROM group_games WHERE group_id = ?"#,
            group_id
        )
        .fetch_one(pool)
        .await?;
        if count >= MAX_GROUP_GAMES {
            return Err(ApiError::Conflict(format!(
                "A group lists {MAX_GROUP_GAMES} games at most."
            )));
        }
        let title = game.title.trim();
        let now = now_seconds();
        sqlx::query!(
            "INSERT INTO group_games (group_id, game_key, title, platform, added_by, added_at)
             VALUES (?, ?, ?, ?, ?, ?) ON CONFLICT DO NOTHING",
            group_id,
            game.game_key,
            title,
            game.platform,
            client.user_id,
            now
        )
        .execute(pool)
        .await?;
    } else {
        let added_by = sqlx::query_scalar!(
            "SELECT added_by FROM group_games WHERE group_id = ? AND game_key = ?",
            group_id,
            game.game_key
        )
        .fetch_optional(pool)
        .await?
        .ok_or(ApiError::NotFound)?;
        if added_by != client.user_id && !role.can_moderate() {
            return Err(ApiError::NotYours);
        }
        let mut transaction = pool.begin().await?;
        sqlx::query!(
            "DELETE FROM group_games WHERE group_id = ? AND game_key = ?",
            group_id,
            game.game_key
        )
        .execute(&mut *transaction)
        .await?;
        sqlx::query!(
            "UPDATE groups SET banner_game_key = NULL WHERE id = ? AND banner_game_key = ?",
            group_id,
            game.game_key
        )
        .execute(&mut *transaction)
        .await?;
        transaction.commit().await?;
    }
    group_changed(&state, group_id, Some(client.user_id), false).await?;
    Ok(StatusCode::NO_CONTENT)
}

struct MessageRow {
    id: i64,
    user_id: i64,
    body: String,
    game_key: Option<String>,
    game_title: Option<String>,
    game_platform: Option<String>,
    created_at: i64,
    deleted_at: Option<i64>,
}

impl MessageRow {
    fn into_message(self, names: &HashMap<i64, String>) -> GroupMessage {
        let game = match (self.game_key, self.game_title, self.game_platform) {
            (Some(game_key), Some(title), Some(platform)) => Some(PresenceGame {
                game_key,
                title,
                platform,
            }),
            _ => None,
        };
        // A disabled author keeps their messages, under their name.
        let author = person(names, self.user_id).unwrap_or(PersonRef {
            id: self.user_id,
            display_name: String::new(),
        });
        GroupMessage {
            id: self.id,
            author,
            body: self.body,
            game,
            is_deleted: self.deleted_at.is_some(),
            created_at: self.created_at,
        }
    }
}

#[derive(Debug, Deserialize)]
struct PageQuery {
    before_id: Option<i64>,
}

async fn messages(
    State(state): State<AppState>,
    client: Client,
    Path(group_id): Path<i64>,
    Query(query): Query<PageQuery>,
) -> ApiResult<Json<GroupMessagePage>> {
    member_role(&state.pool, group_id, client.user_id).await?;
    let before = query.before_id.unwrap_or(i64::MAX);
    let limit = i64::try_from(GROUP_PAGE_SIZE).unwrap_or(i64::MAX) + 1;
    let mut rows = sqlx::query_as!(
        MessageRow,
        r#"SELECT m.id AS "id!", m.user_id, m.body, m.game_key, m.game_title, m.game_platform,
                  m.created_at, m.deleted_at
           FROM group_messages m WHERE m.group_id = ? AND m.id < ?
           ORDER BY m.id DESC LIMIT ?"#,
        group_id,
        before,
        limit
    )
    .fetch_all(&state.pool)
    .await?;
    let has_more = rows.len() > GROUP_PAGE_SIZE;
    rows.truncate(GROUP_PAGE_SIZE);
    let names = names(&state.pool).await?;
    let next_before = has_more.then(|| rows.last().map(|row| row.id)).flatten();
    let mut messages: Vec<GroupMessage> = rows
        .into_iter()
        .map(|row| row.into_message(&names))
        .collect();
    messages.reverse();
    Ok(Json(GroupMessagePage {
        messages,
        next_before,
    }))
}

async fn send_message(
    State(state): State<AppState>,
    client: Client,
    Path(group_id): Path<i64>,
    Json(message): Json<NewChatMessage>,
) -> ApiResult<(StatusCode, Json<GroupMessage>)> {
    let pool = &state.pool;
    member_role(pool, group_id, client.user_id).await?;
    if !is_valid_message(&message) {
        return Err(invalid("The message is empty, too long or not valid."));
    }
    match chat_limit(pool, &client).await?.0 {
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
    let now = now_seconds();
    let window_start = now - RATE_WINDOW_SECONDS;
    // One budget across direct and group messages.
    let recent = sqlx::query_scalar!(
        r#"SELECT (SELECT COUNT(*) FROM messages WHERE from_user_id = ?1 AND created_at > ?2)
                + (SELECT COUNT(*) FROM group_messages WHERE user_id = ?1 AND created_at > ?2)
           AS "count!: i64""#,
        client.user_id,
        window_start
    )
    .fetch_one(pool)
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
        r#"INSERT INTO group_messages (group_id, user_id, body, game_key, game_title, game_platform, created_at)
           VALUES (?, ?, ?, ?, ?, ?, ?)
           RETURNING id AS "id!", user_id, body, game_key, game_title, game_platform, created_at, deleted_at"#,
        group_id,
        client.user_id,
        body,
        game_key,
        game_title,
        game_platform,
        now
    )
    .fetch_one(pool)
    .await?;
    sqlx::query!(
        "UPDATE group_members SET last_read_message_id = ? WHERE group_id = ? AND user_id = ?",
        row.id,
        group_id,
        client.user_id
    )
    .execute(pool)
    .await?;
    group_changed(&state, group_id, Some(client.user_id), true).await?;
    let names = names(pool).await?;
    Ok((StatusCode::CREATED, Json(row.into_message(&names))))
}

async fn mark_read(
    State(state): State<AppState>,
    client: Client,
    Path(group_id): Path<i64>,
) -> ApiResult<StatusCode> {
    member_role(&state.pool, group_id, client.user_id).await?;
    sqlx::query!(
        "UPDATE group_members
         SET last_read_message_id = (SELECT COALESCE(MAX(id), 0) FROM group_messages WHERE group_id = ?1)
         WHERE group_id = ?1 AND user_id = ?2",
        group_id,
        client.user_id
    )
    .execute(&state.pool)
    .await?;
    state.live.publish(
        Audience::Users(vec![client.user_id]),
        LiveEvent::GroupChanged {
            group_id,
            is_new_message: false,
        },
    );
    Ok(StatusCode::NO_CONTENT)
}

/// The author or a moderator empties a message; it keeps its place.
async fn delete_message(
    State(state): State<AppState>,
    client: Client,
    Path((group_id, message_id)): Path<(i64, i64)>,
) -> ApiResult<StatusCode> {
    let pool = &state.pool;
    let role = member_role(pool, group_id, client.user_id).await?;
    let author = sqlx::query_scalar!(
        "SELECT user_id FROM group_messages WHERE id = ? AND group_id = ?",
        message_id,
        group_id
    )
    .fetch_optional(pool)
    .await?
    .ok_or(ApiError::NotFound)?;
    if author != client.user_id && !role.can_moderate() {
        return Err(ApiError::NotYours);
    }
    let now = now_seconds();
    sqlx::query!(
        "UPDATE group_messages SET body = '', game_key = NULL, game_title = NULL, game_platform = NULL,
                deleted_at = COALESCE(deleted_at, ?)
         WHERE id = ?",
        now,
        message_id
    )
    .execute(pool)
    .await?;
    group_changed(&state, group_id, None, false).await?;
    Ok(StatusCode::NO_CONTENT)
}
