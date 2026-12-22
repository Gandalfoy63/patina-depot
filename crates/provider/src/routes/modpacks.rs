//! Modpacks: mod profiles people share, with ratings and comments.
//! Everyone with a key on the Depot reads them, as with reviews; only the
//! author changes or removes one. The Depot stores the list of mods and
//! the config files, never mod files.

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{delete, get, put};
use axum::{Json, Router};
use patina_core::feed::{Comment, MAX_COMMENT_CHARACTERS, NewComment, PersonRef, is_valid_writing};
use patina_core::modpacks::{
    Modpack, ModpackConfigFile, ModpackMod, ModpackRating, ModpackSummary, NewModpack,
    is_valid_modpack,
};
use patina_core::saves::is_valid_game_key;
use patina_core::social::PresenceGame;
use serde::Deserialize;

use super::social::invalid;
use crate::auth::Client;
use crate::db::now_seconds;
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

/// Modpacks one person may keep on the Depot.
const MAX_MODPACKS_PER_PERSON: i64 = 50;
const MAX_MODPACKS_LISTED: i64 = 100;
const MAX_COMMENTS: i64 = 200;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/modpacks", get(list).post(create))
        .route(
            "/modpacks/{modpack_id}",
            get(read).put(update).delete(remove),
        )
        .route("/modpacks/{modpack_id}/rating", put(rate))
        .route(
            "/modpacks/{modpack_id}/comments",
            get(comments).post(add_comment),
        )
        .route("/modpacks/comments/{comment_id}", delete(delete_comment))
}

#[derive(Debug, Deserialize)]
struct GameKeyQuery {
    game_key: String,
}

struct SummaryRow {
    id: i64,
    user_id: i64,
    display_name: String,
    game_key: String,
    game_title: String,
    game_platform: String,
    name: String,
    description: String,
    game_version: Option<String>,
    mod_count: i64,
    positive: i64,
    negative: i64,
    my_rating: Option<bool>,
    comment_count: i64,
    updated_at: i64,
}

fn count(value: i64) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

impl SummaryRow {
    fn summary(self, viewer_id: i64) -> ModpackSummary {
        ModpackSummary {
            is_mine: self.user_id == viewer_id,
            id: self.id,
            game: PresenceGame {
                game_key: self.game_key,
                title: self.game_title,
                platform: self.game_platform,
            },
            name: self.name,
            description: self.description,
            game_version: self.game_version,
            author: PersonRef {
                id: self.user_id,
                display_name: self.display_name,
            },
            mod_count: count(self.mod_count),
            positive: count(self.positive),
            negative: count(self.negative),
            my_rating: self.my_rating,
            comment_count: count(self.comment_count),
            updated_at: self.updated_at,
        }
    }
}

/// The game's modpacks, best rated first.
async fn list(
    State(state): State<AppState>,
    client: Client,
    Query(query): Query<GameKeyQuery>,
) -> ApiResult<Json<Vec<ModpackSummary>>> {
    if !is_valid_game_key(&query.game_key) {
        return Err(invalid("The game key is not valid."));
    }
    let rows = sqlx::query_as!(
        SummaryRow,
        r#"SELECT m.id AS "id!", m.user_id, u.display_name, m.game_key, m.game_title, m.game_platform,
                  m.name, m.description, m.game_version, m.mod_count, m.updated_at,
                  (SELECT COUNT(*) FROM modpack_ratings r WHERE r.modpack_id = m.id AND r.is_positive = 1) AS "positive!: i64",
                  (SELECT COUNT(*) FROM modpack_ratings r WHERE r.modpack_id = m.id AND r.is_positive = 0) AS "negative!: i64",
                  (SELECT r.is_positive FROM modpack_ratings r WHERE r.modpack_id = m.id AND r.user_id = ?1) AS "my_rating: bool",
                  (SELECT COUNT(*) FROM modpack_comments c WHERE c.modpack_id = m.id) AS "comment_count!: i64"
           FROM modpacks m JOIN users u ON u.id = m.user_id
           WHERE m.game_key = ?2 AND u.disabled_at IS NULL
           ORDER BY "positive!: i64" - "negative!: i64" DESC, m.updated_at DESC
           LIMIT ?3"#,
        client.user_id,
        query.game_key,
        MAX_MODPACKS_LISTED
    )
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(
        rows.into_iter()
            .map(|row| row.summary(client.user_id))
            .collect(),
    ))
}

async fn summary(state: &AppState, client: &Client, modpack_id: i64) -> ApiResult<ModpackSummary> {
    sqlx::query_as!(
        SummaryRow,
        r#"SELECT m.id AS "id!", m.user_id, u.display_name, m.game_key, m.game_title, m.game_platform,
                  m.name, m.description, m.game_version, m.mod_count, m.updated_at,
                  (SELECT COUNT(*) FROM modpack_ratings r WHERE r.modpack_id = m.id AND r.is_positive = 1) AS "positive!: i64",
                  (SELECT COUNT(*) FROM modpack_ratings r WHERE r.modpack_id = m.id AND r.is_positive = 0) AS "negative!: i64",
                  (SELECT r.is_positive FROM modpack_ratings r WHERE r.modpack_id = m.id AND r.user_id = ?1) AS "my_rating: bool",
                  (SELECT COUNT(*) FROM modpack_comments c WHERE c.modpack_id = m.id) AS "comment_count!: i64"
           FROM modpacks m JOIN users u ON u.id = m.user_id
           WHERE m.id = ?2 AND u.disabled_at IS NULL"#,
        client.user_id,
        modpack_id
    )
    .fetch_optional(&state.pool)
    .await?
    .map(|row| row.summary(client.user_id))
    .ok_or(ApiError::NotFound)
}

/// Internal details are logged here and never reach the body.
fn json_error(error: &serde_json::Error) -> ApiError {
    tracing::error!(%error, "a modpack could not be read or written as JSON");
    ApiError::Internal
}

fn to_json<T: serde::Serialize>(value: &T) -> ApiResult<String> {
    serde_json::to_string(value).map_err(|error| json_error(&error))
}

/// The modpack's mods and config files as stored, once it is checked.
fn checked(modpack: &NewModpack) -> ApiResult<(String, String)> {
    if !is_valid_modpack(modpack) {
        return Err(invalid("The modpack is empty, too large or not valid."));
    }
    Ok((to_json(&modpack.mods)?, to_json(&modpack.config_files)?))
}

async fn create(
    State(state): State<AppState>,
    client: Client,
    Json(modpack): Json<NewModpack>,
) -> ApiResult<(StatusCode, Json<ModpackSummary>)> {
    let (mods, config_files) = checked(&modpack)?;
    let owned = sqlx::query_scalar!(
        "SELECT COUNT(*) FROM modpacks WHERE user_id = ?",
        client.user_id
    )
    .fetch_one(&state.pool)
    .await?;
    if owned >= MAX_MODPACKS_PER_PERSON {
        return Err(ApiError::Conflict(
            "You have shared as many modpacks as the Depot keeps.".to_owned(),
        ));
    }
    let now = now_seconds();
    let mod_count = i64::try_from(modpack.mods.len()).unwrap_or(i64::MAX);
    let name = modpack.name.trim();
    let description = modpack.description.trim();
    let title = modpack.game.title.trim();
    let id = sqlx::query_scalar!(
        r#"INSERT INTO modpacks (user_id, game_key, game_title, game_platform, name, description,
                                 game_version, mods, mod_count, config_files, created_at, updated_at)
           VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?11) RETURNING id AS "id!""#,
        client.user_id,
        modpack.game.game_key,
        title,
        modpack.game.platform,
        name,
        description,
        modpack.game_version,
        mods,
        mod_count,
        config_files,
        now
    )
    .fetch_one(&state.pool)
    .await?;
    Ok((
        StatusCode::CREATED,
        Json(summary(&state, &client, id).await?),
    ))
}

async fn read(
    State(state): State<AppState>,
    client: Client,
    Path(modpack_id): Path<i64>,
) -> ApiResult<Json<Modpack>> {
    let summary = summary(&state, &client, modpack_id).await?;
    let row = sqlx::query!(
        "SELECT mods, config_files FROM modpacks WHERE id = ?",
        modpack_id
    )
    .fetch_one(&state.pool)
    .await?;
    let mods: Vec<ModpackMod> =
        serde_json::from_str(&row.mods).map_err(|error| json_error(&error))?;
    let config_files: Vec<ModpackConfigFile> =
        serde_json::from_str(&row.config_files).map_err(|error| json_error(&error))?;
    Ok(Json(Modpack {
        summary,
        mods,
        config_files,
    }))
}

/// The author of a modpack, or not found.
async fn author_of(state: &AppState, modpack_id: i64) -> ApiResult<i64> {
    sqlx::query_scalar!("SELECT user_id FROM modpacks WHERE id = ?", modpack_id)
        .fetch_optional(&state.pool)
        .await?
        .ok_or(ApiError::NotFound)
}

async fn update(
    State(state): State<AppState>,
    client: Client,
    Path(modpack_id): Path<i64>,
    Json(modpack): Json<NewModpack>,
) -> ApiResult<Json<ModpackSummary>> {
    let (mods, config_files) = checked(&modpack)?;
    if author_of(&state, modpack_id).await? != client.user_id {
        return Err(ApiError::NotYours);
    }
    let now = now_seconds();
    let mod_count = i64::try_from(modpack.mods.len()).unwrap_or(i64::MAX);
    let name = modpack.name.trim();
    let description = modpack.description.trim();
    let title = modpack.game.title.trim();
    sqlx::query!(
        "UPDATE modpacks SET game_key = ?1, game_title = ?2, game_platform = ?3, name = ?4,
             description = ?5, game_version = ?6, mods = ?7, mod_count = ?8, config_files = ?9,
             updated_at = ?10
         WHERE id = ?11 AND user_id = ?12",
        modpack.game.game_key,
        title,
        modpack.game.platform,
        name,
        description,
        modpack.game_version,
        mods,
        mod_count,
        config_files,
        now,
        modpack_id,
        client.user_id
    )
    .execute(&state.pool)
    .await?;
    Ok(Json(summary(&state, &client, modpack_id).await?))
}

async fn remove(
    State(state): State<AppState>,
    client: Client,
    Path(modpack_id): Path<i64>,
) -> ApiResult<StatusCode> {
    if author_of(&state, modpack_id).await? != client.user_id {
        return Err(ApiError::NotYours);
    }
    sqlx::query!(
        "DELETE FROM modpacks WHERE id = ? AND user_id = ?",
        modpack_id,
        client.user_id
    )
    .execute(&state.pool)
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn rate(
    State(state): State<AppState>,
    client: Client,
    Path(modpack_id): Path<i64>,
    Json(rating): Json<ModpackRating>,
) -> ApiResult<Json<ModpackSummary>> {
    // A modpack of a disabled person does not exist for others.
    summary(&state, &client, modpack_id).await?;
    match rating.is_positive {
        Some(is_positive) => {
            let now = now_seconds();
            sqlx::query!(
                "INSERT INTO modpack_ratings (modpack_id, user_id, is_positive, updated_at) VALUES (?, ?, ?, ?)
                 ON CONFLICT (modpack_id, user_id) DO UPDATE SET is_positive = excluded.is_positive,
                     updated_at = excluded.updated_at",
                modpack_id,
                client.user_id,
                is_positive,
                now
            )
            .execute(&state.pool)
            .await?;
        }
        None => {
            sqlx::query!(
                "DELETE FROM modpack_ratings WHERE modpack_id = ? AND user_id = ?",
                modpack_id,
                client.user_id
            )
            .execute(&state.pool)
            .await?;
        }
    }
    Ok(Json(summary(&state, &client, modpack_id).await?))
}

async fn comments(
    State(state): State<AppState>,
    client: Client,
    Path(modpack_id): Path<i64>,
) -> ApiResult<Json<Vec<Comment>>> {
    let modpack = summary(&state, &client, modpack_id).await?;
    let is_modpack_author = modpack.author.id == client.user_id;
    let rows = sqlx::query!(
        "SELECT c.id, c.user_id, u.display_name, c.body, c.created_at
         FROM modpack_comments c JOIN users u ON u.id = c.user_id
         WHERE c.modpack_id = ? AND u.disabled_at IS NULL
         ORDER BY c.created_at, c.id LIMIT ?",
        modpack_id,
        MAX_COMMENTS
    )
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(
        rows.into_iter()
            .map(|row| Comment {
                id: row.id,
                can_delete: is_modpack_author || row.user_id == client.user_id,
                author: PersonRef {
                    id: row.user_id,
                    display_name: row.display_name,
                },
                body: row.body,
                created_at: row.created_at,
            })
            .collect(),
    ))
}

async fn add_comment(
    State(state): State<AppState>,
    client: Client,
    Path(modpack_id): Path<i64>,
    Json(comment): Json<NewComment>,
) -> ApiResult<StatusCode> {
    if !is_valid_writing(&comment.body, MAX_COMMENT_CHARACTERS) {
        return Err(invalid("The comment is empty, too long or not valid."));
    }
    summary(&state, &client, modpack_id).await?;
    let existing = sqlx::query_scalar!(
        "SELECT COUNT(*) FROM modpack_comments WHERE modpack_id = ?",
        modpack_id
    )
    .fetch_one(&state.pool)
    .await?;
    if existing >= MAX_COMMENTS {
        return Err(ApiError::Conflict(
            "This modpack has as many comments as the Depot keeps.".to_owned(),
        ));
    }
    let body = comment.body.trim();
    let now = now_seconds();
    sqlx::query!(
        "INSERT INTO modpack_comments (modpack_id, user_id, body, created_at) VALUES (?, ?, ?, ?)",
        modpack_id,
        client.user_id,
        body,
        now
    )
    .execute(&state.pool)
    .await?;
    Ok(StatusCode::CREATED)
}

async fn delete_comment(
    State(state): State<AppState>,
    client: Client,
    Path(comment_id): Path<i64>,
) -> ApiResult<StatusCode> {
    let row = sqlx::query!(
        "SELECT c.user_id, c.modpack_id, m.user_id AS modpack_author
         FROM modpack_comments c JOIN modpacks m ON m.id = c.modpack_id WHERE c.id = ?",
        comment_id
    )
    .fetch_optional(&state.pool)
    .await?
    .ok_or(ApiError::NotFound)?;
    summary(&state, &client, row.modpack_id).await?;
    if row.user_id != client.user_id && row.modpack_author != client.user_id {
        return Err(ApiError::NotYours);
    }
    sqlx::query!("DELETE FROM modpack_comments WHERE id = ?", comment_id)
        .execute(&state.pool)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
