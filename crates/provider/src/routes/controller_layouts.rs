//! Shared controller layouts (section 8.14): people publish a game's
//! remapping per kind of controller, and everyone with a key reads and
//! rates them. Only the author changes or removes theirs. A layout is
//! data only; the server checks it before storing it.

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{get, put};
use axum::{Json, Router};
use patina_core::api::Rating;
use patina_core::controller::{ControllerFamily, ControllerLayout, NewSharedLayout, SharedLayout};
use patina_core::saves::is_valid_game_key;
use serde::Deserialize;

use super::social::invalid;
use crate::auth::Client;
use crate::db::now_seconds;
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

const MAX_LAYOUTS_LISTED: i64 = 100;
/// Layouts one person may keep on the Depot.
const MAX_LAYOUTS_PER_PERSON: i64 = 200;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/controller-layouts", get(list_layouts).post(create_layout))
        .route(
            "/controller-layouts/{layout_id}",
            put(update_layout).delete(remove_layout),
        )
        .route("/controller-layouts/{layout_id}/rating", put(rate_layout))
}

#[derive(Deserialize)]
struct LayoutQuery {
    game_key: String,
    /// Leave out for every kind of controller.
    family: Option<ControllerFamily>,
}

fn family_name(family: ControllerFamily) -> &'static str {
    match family {
        ControllerFamily::Xbox => "xbox",
        ControllerFamily::PlayStation => "play_station",
        ControllerFamily::Nintendo => "nintendo",
        ControllerFamily::SteamDeck => "steam_deck",
        ControllerFamily::Other => "other",
    }
}

fn parse_family(name: &str) -> Option<ControllerFamily> {
    [
        ControllerFamily::Xbox,
        ControllerFamily::PlayStation,
        ControllerFamily::Nintendo,
        ControllerFamily::SteamDeck,
        ControllerFamily::Other,
    ]
    .into_iter()
    .find(|family| family_name(*family) == name)
}

struct LayoutRow {
    id: i64,
    user_id: i64,
    display_name: String,
    game_key: String,
    family: String,
    title: String,
    notes: String,
    layout: String,
    positive: i64,
    negative: i64,
    my_rating: Option<bool>,
    updated_at: i64,
}

fn count(value: i64) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

impl LayoutRow {
    fn shared(self, viewer_id: i64) -> ApiResult<SharedLayout> {
        let layout: ControllerLayout = serde_json::from_str(&self.layout).map_err(|error| {
            tracing::error!(%error, "a stored controller layout does not parse");
            ApiError::Internal
        })?;
        let family = parse_family(&self.family).ok_or(ApiError::Internal)?;
        Ok(SharedLayout {
            id: self.id,
            game_key: self.game_key,
            family,
            title: self.title,
            notes: self.notes,
            layout,
            author_name: self.display_name,
            is_mine: self.user_id == viewer_id,
            positive: count(self.positive),
            negative: count(self.negative),
            my_rating: self.my_rating,
            updated_at: self.updated_at,
        })
    }
}

/// A game's shared layouts, best rated first.
async fn list_layouts(
    State(state): State<AppState>,
    client: Client,
    Query(query): Query<LayoutQuery>,
) -> ApiResult<Json<Vec<SharedLayout>>> {
    if !is_valid_game_key(&query.game_key) {
        return Err(invalid("The game is not valid."));
    }
    let family = query.family.map(family_name);
    let rows = sqlx::query_as!(
        LayoutRow,
        r#"SELECT l.id AS "id!", l.user_id, u.display_name, l.game_key, l.family, l.title,
                  l.notes, l.layout,
                  (SELECT COUNT(*) FROM controller_layout_ratings r WHERE r.layout_id = l.id AND r.is_positive = 1) AS "positive!: i64",
                  (SELECT COUNT(*) FROM controller_layout_ratings r WHERE r.layout_id = l.id AND r.is_positive = 0) AS "negative!: i64",
                  (SELECT r.is_positive FROM controller_layout_ratings r WHERE r.layout_id = l.id AND r.user_id = ?1) AS "my_rating: bool",
                  l.updated_at
           FROM controller_layouts l JOIN users u ON u.id = l.user_id
           WHERE l.game_key = ?2 AND (?3 IS NULL OR l.family = ?3) AND u.disabled_at IS NULL
           ORDER BY (SELECT COALESCE(SUM(CASE WHEN r.is_positive = 1 THEN 1 ELSE -1 END), 0)
                     FROM controller_layout_ratings r WHERE r.layout_id = l.id) DESC,
                    l.updated_at DESC
           LIMIT ?4"#,
        client.user_id,
        query.game_key,
        family,
        MAX_LAYOUTS_LISTED
    )
    .fetch_all(&state.pool)
    .await?;
    let layouts = rows
        .into_iter()
        .map(|row| row.shared(client.user_id))
        .collect::<ApiResult<Vec<_>>>()?;
    Ok(Json(layouts))
}

async fn find_layout(state: &AppState, viewer_id: i64, layout_id: i64) -> ApiResult<SharedLayout> {
    let row = sqlx::query_as!(
        LayoutRow,
        r#"SELECT l.id AS "id!", l.user_id, u.display_name, l.game_key, l.family, l.title,
                  l.notes, l.layout,
                  (SELECT COUNT(*) FROM controller_layout_ratings r WHERE r.layout_id = l.id AND r.is_positive = 1) AS "positive!: i64",
                  (SELECT COUNT(*) FROM controller_layout_ratings r WHERE r.layout_id = l.id AND r.is_positive = 0) AS "negative!: i64",
                  (SELECT r.is_positive FROM controller_layout_ratings r WHERE r.layout_id = l.id AND r.user_id = ?1) AS "my_rating: bool",
                  l.updated_at
           FROM controller_layouts l JOIN users u ON u.id = l.user_id
           WHERE l.id = ?2 AND u.disabled_at IS NULL"#,
        viewer_id,
        layout_id
    )
    .fetch_optional(&state.pool)
    .await?
    .ok_or(ApiError::NotFound)?;
    row.shared(viewer_id)
}

fn checked(layout: NewSharedLayout) -> ApiResult<(NewSharedLayout, String)> {
    if let Some(problem) = layout.problem() {
        return Err(invalid(&format!("The layout is not valid: {problem}.")));
    }
    let text = serde_json::to_string(&layout.layout).map_err(|_| ApiError::Internal)?;
    Ok((layout, text))
}

async fn create_layout(
    State(state): State<AppState>,
    client: Client,
    Json(layout): Json<NewSharedLayout>,
) -> ApiResult<(StatusCode, Json<SharedLayout>)> {
    let (layout, text) = checked(layout)?;
    let owned = sqlx::query_scalar!(
        r#"SELECT COUNT(*) AS "count!: i64" FROM controller_layouts WHERE user_id = ?"#,
        client.user_id
    )
    .fetch_one(&state.pool)
    .await?;
    if owned >= MAX_LAYOUTS_PER_PERSON {
        return Err(ApiError::Conflict(format!(
            "You can share up to {MAX_LAYOUTS_PER_PERSON} layouts. Remove one first."
        )));
    }
    let title = layout.title.trim();
    let family = family_name(layout.family);
    let now = now_seconds();
    let id = sqlx::query_scalar!(
        r#"INSERT INTO controller_layouts (user_id, game_key, family, title, notes, layout,
               created_at, updated_at)
           VALUES (?, ?, ?, ?, ?, ?, ?, ?) RETURNING id AS "id!""#,
        client.user_id,
        layout.game_key,
        family,
        title,
        layout.notes,
        text,
        now,
        now
    )
    .fetch_one(&state.pool)
    .await?;
    Ok((
        StatusCode::CREATED,
        Json(find_layout(&state, client.user_id, id).await?),
    ))
}

async fn update_layout(
    State(state): State<AppState>,
    client: Client,
    Path(layout_id): Path<i64>,
    Json(layout): Json<NewSharedLayout>,
) -> ApiResult<Json<SharedLayout>> {
    let (layout, text) = checked(layout)?;
    let title = layout.title.trim();
    let family = family_name(layout.family);
    let now = now_seconds();
    // The game stays what it was: a layout does not move to another game.
    let updated = sqlx::query!(
        "UPDATE controller_layouts SET family = ?, title = ?, notes = ?, layout = ?, updated_at = ?
         WHERE id = ? AND user_id = ? AND game_key = ?",
        family,
        title,
        layout.notes,
        text,
        now,
        layout_id,
        client.user_id,
        layout.game_key
    )
    .execute(&state.pool)
    .await?;
    if updated.rows_affected() == 0 {
        return Err(ApiError::NotFound);
    }
    Ok(Json(find_layout(&state, client.user_id, layout_id).await?))
}

async fn remove_layout(
    State(state): State<AppState>,
    client: Client,
    Path(layout_id): Path<i64>,
) -> ApiResult<StatusCode> {
    let removed = sqlx::query!(
        "DELETE FROM controller_layouts WHERE id = ? AND user_id = ?",
        layout_id,
        client.user_id
    )
    .execute(&state.pool)
    .await?;
    if removed.rows_affected() == 0 {
        return Err(ApiError::NotFound);
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn rate_layout(
    State(state): State<AppState>,
    client: Client,
    Path(layout_id): Path<i64>,
    Json(rating): Json<Rating>,
) -> ApiResult<Json<SharedLayout>> {
    // Layouts of a disabled person do not exist for others.
    find_layout(&state, client.user_id, layout_id).await?;
    match rating.is_positive {
        Some(is_positive) => {
            let now = now_seconds();
            sqlx::query!(
                "INSERT INTO controller_layout_ratings (layout_id, user_id, is_positive, updated_at)
                 VALUES (?, ?, ?, ?)
                 ON CONFLICT (layout_id, user_id) DO UPDATE SET is_positive = excluded.is_positive,
                     updated_at = excluded.updated_at",
                layout_id,
                client.user_id,
                is_positive,
                now
            )
            .execute(&state.pool)
            .await?;
        }
        None => {
            sqlx::query!(
                "DELETE FROM controller_layout_ratings WHERE layout_id = ? AND user_id = ?",
                layout_id,
                client.user_id
            )
            .execute(&state.pool)
            .await?;
        }
    }
    Ok(Json(find_layout(&state, client.user_id, layout_id).await?))
}
