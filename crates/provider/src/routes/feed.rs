//! The activity feed (automatic events, posts, reactions, comments) and
//! reviews. Entries are stored once and built for each viewer: an author's
//! activity visibility, hidden games and game access are applied here on
//! every read, so changing a setting changes the past feed too.

use std::collections::{HashMap, HashSet};

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{delete, get, put};
use axum::{Json, Router};
use patina_core::events::LiveEvent;
use patina_core::feed::{
    Activity, ActivityKind, Comment, FEED_PAGE_SIZE, FeedCursor, FeedPage, GameReviews,
    MAX_COMMENT_CHARACTERS, NewComment, NewPost, PersonRef, Reaction, ReactionCount,
    ReactionUpdate, Review, ReviewUpdate, is_valid_post, is_valid_review, is_valid_writing,
};
use patina_core::saves::is_valid_game_key;
use patina_core::social::PresenceGame;
use serde::Deserialize;
use sqlx::SqlitePool;

use super::social::{Directory, active_users, invalid, visibility};
use crate::auth::Client;
use crate::db::now_seconds;
use crate::error::{ApiError, ApiResult};
use crate::live::Audience;
use crate::state::AppState;

/// Entries read from the database at a time while filling a page.
const BATCH_SIZE: i64 = 100;
/// Play this short makes no feed entry of its own, only adds to one.
const MIN_PLAYED_ENTRY_SECONDS: i64 = 5 * 60;
/// Sessions of one game closer than this belong to the same evening's entry.
const EVENING_GAP_SECONDS: i64 = 3 * 60 * 60;
/// Friends must overlap this long on a game to have played together.
const MIN_TOGETHER_SECONDS: i64 = 10 * 60;
const SECONDS_PER_MINUTE: i64 = 60;
const MAX_COMMENTS: i64 = 200;
const MAX_REVIEWS: i64 = 200;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/social/feed", get(feed))
        .route("/social/posts", axum::routing::post(create_post))
        .route("/social/activity/{activity_id}", delete(remove_activity))
        .route("/social/activity/{activity_id}/reactions", put(react))
        .route(
            "/social/activity/{activity_id}/comments",
            get(comments).post(add_comment),
        )
        .route("/social/comments/{comment_id}", delete(delete_comment))
        .route(
            "/social/reviews",
            get(reviews).put(save_review).delete(delete_review),
        )
}

fn feed_changed(state: &AppState) {
    state
        .live
        .publish(Audience::Everyone, LiveEvent::FeedChanged);
}

#[derive(Debug, Clone)]
struct ActivityRow {
    id: i64,
    kind: String,
    user_id: Option<i64>,
    game_key: Option<String>,
    game_title: Option<String>,
    game_platform: Option<String>,
    depot_game_id: Option<String>,
    body: String,
    visibility: Option<String>,
    minutes: Option<i64>,
    together_id: Option<i64>,
    created_at: i64,
}

impl ActivityRow {
    fn game(&self) -> Option<PresenceGame> {
        Some(PresenceGame {
            game_key: self.game_key.clone()?,
            title: self.game_title.clone()?,
            platform: self.game_platform.clone()?,
        })
    }
}

/// Rows by id, in no order. `ids` is a JSON array.
async fn rows_by_id(pool: &SqlitePool, ids: &str) -> ApiResult<Vec<ActivityRow>> {
    Ok(sqlx::query_as!(
        ActivityRow,
        "SELECT id, kind, user_id, game_key, game_title, game_platform, depot_game_id, body,
                visibility, minutes, together_id, created_at
         FROM activity WHERE id IN (SELECT value FROM json_each(?))",
        ids
    )
    .fetch_all(pool)
    .await?)
}

fn json_ids(ids: impl IntoIterator<Item = i64>) -> String {
    serde_json::Value::from(ids.into_iter().collect::<Vec<_>>()).to_string()
}

/// The people in played-together entries, by entry.
async fn people_of(pool: &SqlitePool, ids: &str) -> ApiResult<HashMap<i64, Vec<i64>>> {
    let rows = sqlx::query!(
        "SELECT activity_id, user_id FROM activity_people
         WHERE activity_id IN (SELECT value FROM json_each(?)) ORDER BY user_id",
        ids
    )
    .fetch_all(pool)
    .await?;
    let mut people: HashMap<i64, Vec<i64>> = HashMap::new();
    for row in rows {
        people.entry(row.activity_id).or_default().push(row.user_id);
    }
    Ok(people)
}

/// What one viewer may see of the feed.
struct FeedView {
    directory: Directory,
    names: HashMap<i64, String>,
    /// Depot game families the viewer may download.
    families: HashSet<String>,
}

impl FeedView {
    async fn load(pool: &SqlitePool, viewer: i64) -> ApiResult<Self> {
        let names = active_users(pool)
            .await?
            .into_iter()
            .map(|user| (user.id, user.display_name))
            .collect();
        let families = super::client::visible_builds(pool, viewer, None)
            .await?
            .into_iter()
            .map(|build| build.family_id)
            .collect();
        Ok(Self {
            directory: Directory::load(pool, viewer).await?,
            names,
            families,
        })
    }

    fn viewer(&self) -> i64 {
        self.directory.viewer
    }

    fn person(&self, user_id: i64) -> Option<PersonRef> {
        Some(PersonRef {
            id: user_id,
            display_name: self.names.get(&user_id)?.clone(),
        })
    }

    fn shows_activity(&self, user_id: i64) -> bool {
        let privacy = self.directory.profile(user_id).privacy;
        self.directory.allows(user_id, privacy.activity)
    }

    /// The people of a played-together entry the viewer may see; fewer than
    /// two means the entry is not shown at all.
    fn together_people(&self, row: &ActivityRow, people: &[i64]) -> Vec<PersonRef> {
        let Some(game_key) = row.game_key.as_deref() else {
            return Vec::new();
        };
        people
            .iter()
            .filter(|&&user_id| {
                let privacy = self.directory.profile(user_id).privacy;
                self.directory.allows(user_id, privacy.played_together)
                    && !self.directory.hides(user_id, game_key)
            })
            .filter_map(|&user_id| self.person(user_id))
            .collect()
    }

    /// The entry as the viewer sees it, without reactions and comments.
    fn build(&self, row: &ActivityRow, people: &HashMap<i64, Vec<i64>>) -> Option<Activity> {
        let author = match row.user_id {
            Some(user_id) => Some(self.person(user_id)?),
            None => None,
        };
        let author_id = author.as_ref().map(|author| author.id);
        let is_author = author_id == Some(self.viewer());
        let (kind, can_remove) = match row.kind.as_str() {
            "played" => {
                let game = row.game()?;
                let author_id = author_id?;
                if !self.shows_activity(author_id)
                    || self.directory.hides(author_id, &game.game_key)
                {
                    return None;
                }
                let minutes = row.minutes.unwrap_or(0);
                (ActivityKind::Played { game, minutes }, is_author)
            }
            "played_together" => {
                let in_entry = people.get(&row.id).map(Vec::as_slice).unwrap_or_default();
                let visible = self.together_people(row, in_entry);
                if visible.len() < 2 {
                    return None;
                }
                let can_remove = in_entry.contains(&self.viewer());
                let kind = ActivityKind::PlayedTogether {
                    game: row.game()?,
                    people: visible,
                    minutes: row.minutes.unwrap_or(0),
                };
                (kind, can_remove)
            }
            "new_game" | "request_fulfilled" => {
                let depot_game_id = row.depot_game_id.clone()?;
                if !self.families.contains(&depot_game_id) {
                    return None;
                }
                let title = row.game_title.clone()?;
                let platform = row.game_platform.clone()?;
                if row.kind == "new_game" {
                    let kind = ActivityKind::NewGame {
                        depot_game_id,
                        title,
                        platform,
                    };
                    (kind, false)
                } else {
                    if !self.shows_activity(author_id?) {
                        return None;
                    }
                    let kind = ActivityKind::RequestFulfilled {
                        depot_game_id,
                        title,
                        platform,
                    };
                    (kind, is_author)
                }
            }
            "post" => {
                let post_visibility = visibility(row.visibility.as_deref().unwrap_or_default());
                if !self.directory.allows(author_id?, post_visibility) {
                    return None;
                }
                let kind = ActivityKind::Post {
                    body: row.body.clone(),
                    game: row.game(),
                    visibility: post_visibility,
                };
                (kind, is_author)
            }
            _ => return None,
        };
        Some(Activity {
            id: row.id,
            author,
            kind,
            created_at: row.created_at,
            reactions: Vec::new(),
            comment_count: 0,
            can_remove,
        })
    }
}

/// Builds rows for the viewer: drops what they may not see, and a played
/// entry that a played-together entry they see already tells.
async fn build_rows(
    pool: &SqlitePool,
    view: &FeedView,
    rows: &[ActivityRow],
) -> ApiResult<Vec<Activity>> {
    let together_ids: Vec<i64> = rows.iter().filter_map(|row| row.together_id).collect();
    let together_rows: HashMap<i64, ActivityRow> = rows_by_id(pool, &json_ids(together_ids))
        .await?
        .into_iter()
        .map(|row| (row.id, row))
        .collect();
    let all_ids = json_ids(rows.iter().chain(together_rows.values()).map(|row| row.id));
    let people = people_of(pool, &all_ids).await?;
    let mut built = Vec::new();
    for row in rows {
        let is_told_together = row
            .together_id
            .and_then(|id| together_rows.get(&id))
            .and_then(|together| view.build(together, &people))
            .is_some_and(|together| match (&together.kind, row.user_id) {
                (ActivityKind::PlayedTogether { people, .. }, Some(author)) => {
                    people.iter().any(|person| person.id == author)
                }
                _ => false,
            });
        if is_told_together {
            continue;
        }
        if let Some(activity) = view.build(row, &people) {
            built.push(activity);
        }
    }
    add_reactions_and_comments(pool, view.viewer(), &mut built).await?;
    Ok(built)
}

async fn add_reactions_and_comments(
    pool: &SqlitePool,
    viewer: i64,
    activities: &mut [Activity],
) -> ApiResult<()> {
    let ids = json_ids(activities.iter().map(|activity| activity.id));
    let reactions = sqlx::query!(
        r#"SELECT r.activity_id AS "activity_id!", r.reaction AS "reaction!", COUNT(*) AS "count!: i64",
                  MAX(r.user_id = ?1) AS "is_mine!: bool"
           FROM activity_reactions r JOIN users u ON u.id = r.user_id
           WHERE u.disabled_at IS NULL AND r.activity_id IN (SELECT value FROM json_each(?2))
           GROUP BY r.activity_id, r.reaction"#,
        viewer,
        ids
    )
    .fetch_all(pool)
    .await?;
    let comments = sqlx::query!(
        r#"SELECT c.activity_id AS "activity_id!", COUNT(*) AS "count!: i64"
           FROM activity_comments c JOIN users u ON u.id = c.user_id
           WHERE u.disabled_at IS NULL AND c.activity_id IN (SELECT value FROM json_each(?))
           GROUP BY c.activity_id"#,
        ids
    )
    .fetch_all(pool)
    .await?;
    let comment_counts: HashMap<i64, i64> = comments
        .into_iter()
        .map(|row| (row.activity_id, row.count))
        .collect();
    for activity in activities.iter_mut() {
        for reaction in Reaction::ALL {
            let Some(row) = reactions
                .iter()
                .find(|row| row.activity_id == activity.id && row.reaction == reaction.as_str())
            else {
                continue;
            };
            activity.reactions.push(ReactionCount {
                reaction,
                count: u32::try_from(row.count).unwrap_or(u32::MAX),
                is_mine: row.is_mine,
            });
        }
        let comment_count = comment_counts.get(&activity.id).copied().unwrap_or(0);
        activity.comment_count = u32::try_from(comment_count).unwrap_or(u32::MAX);
    }
    Ok(())
}

#[derive(Debug, Deserialize)]
struct FeedQuery {
    /// Only one kind of entry, such as `new_game`.
    kind: Option<String>,
    before_time: Option<i64>,
    before_id: Option<i64>,
}

async fn feed(
    State(state): State<AppState>,
    client: Client,
    Query(query): Query<FeedQuery>,
) -> ApiResult<Json<FeedPage>> {
    let view = FeedView::load(&state.pool, client.user_id).await?;
    let mut cursor = match (query.before_time, query.before_id) {
        (Some(time), Some(id)) => Some((time, id)),
        (None, None) => None,
        _ => return Err(invalid("Give both before_time and before_id, or neither.")),
    };
    let mut items = Vec::new();
    loop {
        let (before_time, before_id) = cursor.unzip();
        let rows = sqlx::query_as!(
            ActivityRow,
            "SELECT id, kind, user_id, game_key, game_title, game_platform, depot_game_id, body,
                    visibility, minutes, together_id, created_at
             FROM activity
             WHERE (?1 IS NULL OR created_at < ?1 OR (created_at = ?1 AND id < ?2))
               AND (?4 IS NULL OR kind = ?4)
             ORDER BY created_at DESC, id DESC LIMIT ?3",
            before_time,
            before_id,
            BATCH_SIZE,
            query.kind
        )
        .fetch_all(&state.pool)
        .await?;
        let Some(last) = rows.last() else {
            break;
        };
        cursor = Some((last.created_at, last.id));
        for activity in build_rows(&state.pool, &view, &rows).await? {
            items.push(activity);
            if items.len() == FEED_PAGE_SIZE {
                break;
            }
        }
        if items.len() == FEED_PAGE_SIZE || i64::try_from(rows.len()).unwrap_or(0) < BATCH_SIZE {
            break;
        }
    }
    let next_before = (items.len() == FEED_PAGE_SIZE)
        .then(|| items.last())
        .flatten()
        .map(|last| FeedCursor {
            created_at: last.created_at,
            id: last.id,
        });
    Ok(Json(FeedPage { items, next_before }))
}

/// The entry as the viewer sees it; not found when they may not see it.
async fn visible_activity(pool: &SqlitePool, viewer: i64, activity_id: i64) -> ApiResult<Activity> {
    let view = FeedView::load(pool, viewer).await?;
    let rows = rows_by_id(pool, &json_ids([activity_id])).await?;
    build_rows(pool, &view, &rows)
        .await?
        .pop()
        .ok_or(ApiError::NotFound)
}

async fn create_post(
    State(state): State<AppState>,
    client: Client,
    Json(post): Json<NewPost>,
) -> ApiResult<Json<Activity>> {
    if !is_valid_post(&post) {
        return Err(invalid("The post is empty, too long or not valid."));
    }
    let body = post.body.trim();
    let post_visibility = post.visibility.as_str();
    let game = post.game.as_ref();
    let (game_key, game_title, game_platform) = (
        game.map(|game| game.game_key.as_str()),
        game.map(|game| game.title.trim()),
        game.map(|game| game.platform.as_str()),
    );
    let now = now_seconds();
    let id = sqlx::query_scalar!(
        "INSERT INTO activity (kind, user_id, game_key, game_title, game_platform, body, visibility, created_at)
         VALUES ('post', ?, ?, ?, ?, ?, ?, ?) RETURNING id",
        client.user_id,
        game_key,
        game_title,
        game_platform,
        body,
        post_visibility,
        now
    )
    .fetch_one(&state.pool)
    .await?;
    feed_changed(&state);
    Ok(Json(
        visible_activity(&state.pool, client.user_id, id).await?,
    ))
}

/// Deletes the viewer's own entry, or takes them out of a played-together one.
async fn remove_activity(
    State(state): State<AppState>,
    client: Client,
    Path(activity_id): Path<i64>,
) -> ApiResult<StatusCode> {
    let activity = visible_activity(&state.pool, client.user_id, activity_id).await?;
    if !activity.can_remove {
        return Err(ApiError::NotYours);
    }
    let mut transaction = state.pool.begin().await?;
    if matches!(activity.kind, ActivityKind::PlayedTogether { .. }) {
        sqlx::query!(
            "DELETE FROM activity_people WHERE activity_id = ? AND user_id = ?",
            activity_id,
            client.user_id
        )
        .execute(&mut *transaction)
        .await?;
        sqlx::query!(
            "DELETE FROM activity WHERE id = ?1
               AND (SELECT COUNT(*) FROM activity_people WHERE activity_id = ?1) < 2",
            activity_id
        )
        .execute(&mut *transaction)
        .await?;
    } else {
        sqlx::query!(
            "DELETE FROM activity WHERE id = ? AND user_id = ?",
            activity_id,
            client.user_id
        )
        .execute(&mut *transaction)
        .await?;
    }
    transaction.commit().await?;
    feed_changed(&state);
    Ok(StatusCode::NO_CONTENT)
}

async fn react(
    State(state): State<AppState>,
    client: Client,
    Path(activity_id): Path<i64>,
    Json(update): Json<ReactionUpdate>,
) -> ApiResult<StatusCode> {
    visible_activity(&state.pool, client.user_id, activity_id).await?;
    let reaction = update.reaction.as_str();
    if update.is_on {
        sqlx::query!(
            "INSERT OR IGNORE INTO activity_reactions (activity_id, user_id, reaction) VALUES (?, ?, ?)",
            activity_id,
            client.user_id,
            reaction
        )
        .execute(&state.pool)
        .await?;
    } else {
        sqlx::query!(
            "DELETE FROM activity_reactions WHERE activity_id = ? AND user_id = ? AND reaction = ?",
            activity_id,
            client.user_id,
            reaction
        )
        .execute(&state.pool)
        .await?;
    }
    feed_changed(&state);
    Ok(StatusCode::NO_CONTENT)
}

async fn comments(
    State(state): State<AppState>,
    client: Client,
    Path(activity_id): Path<i64>,
) -> ApiResult<Json<Vec<Comment>>> {
    let activity = visible_activity(&state.pool, client.user_id, activity_id).await?;
    let is_entry_author = activity
        .author
        .as_ref()
        .is_some_and(|author| author.id == client.user_id);
    let rows = sqlx::query!(
        "SELECT c.id, c.user_id, u.display_name, c.body, c.created_at
         FROM activity_comments c JOIN users u ON u.id = c.user_id
         WHERE c.activity_id = ? AND u.disabled_at IS NULL
         ORDER BY c.created_at, c.id LIMIT ?",
        activity_id,
        MAX_COMMENTS
    )
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(
        rows.into_iter()
            .map(|row| Comment {
                id: row.id,
                can_delete: is_entry_author || row.user_id == client.user_id,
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
    Path(activity_id): Path<i64>,
    Json(comment): Json<NewComment>,
) -> ApiResult<StatusCode> {
    if !is_valid_writing(&comment.body, MAX_COMMENT_CHARACTERS) {
        return Err(invalid("The comment is empty, too long or not valid."));
    }
    visible_activity(&state.pool, client.user_id, activity_id).await?;
    let count = sqlx::query_scalar!(
        r#"SELECT COUNT(*) AS "count!: i64" FROM activity_comments WHERE activity_id = ?"#,
        activity_id
    )
    .fetch_one(&state.pool)
    .await?;
    if count >= MAX_COMMENTS {
        return Err(ApiError::Conflict(
            "This entry has as many comments as it can hold.".to_owned(),
        ));
    }
    let body = comment.body.trim();
    let now = now_seconds();
    sqlx::query!(
        "INSERT INTO activity_comments (activity_id, user_id, body, created_at) VALUES (?, ?, ?, ?)",
        activity_id,
        client.user_id,
        body,
        now
    )
    .execute(&state.pool)
    .await?;
    feed_changed(&state);
    Ok(StatusCode::CREATED)
}

async fn delete_comment(
    State(state): State<AppState>,
    client: Client,
    Path(comment_id): Path<i64>,
) -> ApiResult<StatusCode> {
    let row = sqlx::query!(
        "SELECT c.user_id, c.activity_id, a.user_id AS entry_author
         FROM activity_comments c JOIN activity a ON a.id = c.activity_id WHERE c.id = ?",
        comment_id
    )
    .fetch_optional(&state.pool)
    .await?
    .ok_or(ApiError::NotFound)?;
    // A comment on an entry the viewer cannot see does not exist for them.
    visible_activity(&state.pool, client.user_id, row.activity_id).await?;
    if row.user_id != client.user_id && row.entry_author != Some(client.user_id) {
        return Err(ApiError::NotYours);
    }
    sqlx::query!("DELETE FROM activity_comments WHERE id = ?", comment_id)
        .execute(&state.pool)
        .await?;
    feed_changed(&state);
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize)]
struct GameKeyQuery {
    game_key: String,
}

fn checked_game_key(query: &GameKeyQuery) -> ApiResult<&str> {
    if !is_valid_game_key(&query.game_key) {
        return Err(invalid("The game key is not valid."));
    }
    Ok(&query.game_key)
}

/// Reviews are posts about a game: everyone on the Depot reads them.
async fn reviews(
    State(state): State<AppState>,
    client: Client,
    Query(query): Query<GameKeyQuery>,
) -> ApiResult<Json<GameReviews>> {
    let game_key = checked_game_key(&query)?;
    let rows = sqlx::query!(
        r#"SELECT r.user_id, u.display_name, r.is_positive AS "is_positive: bool", r.body, r.updated_at
           FROM reviews r JOIN users u ON u.id = r.user_id
           WHERE r.game_key = ? AND u.disabled_at IS NULL
           ORDER BY r.updated_at DESC LIMIT ?"#,
        game_key,
        MAX_REVIEWS
    )
    .fetch_all(&state.pool)
    .await?;
    let mut summary = GameReviews {
        positive: 0,
        negative: 0,
        reviews: Vec::new(),
        mine: None,
    };
    for row in rows {
        if row.is_positive {
            summary.positive += 1;
        } else {
            summary.negative += 1;
        }
        let review = Review {
            author: PersonRef {
                id: row.user_id,
                display_name: row.display_name,
            },
            is_positive: row.is_positive,
            body: row.body,
            updated_at: row.updated_at,
        };
        if row.user_id == client.user_id {
            summary.mine = Some(review);
        } else {
            summary.reviews.push(review);
        }
    }
    Ok(Json(summary))
}

async fn save_review(
    State(state): State<AppState>,
    client: Client,
    Json(review): Json<ReviewUpdate>,
) -> ApiResult<StatusCode> {
    if !is_valid_review(&review) {
        return Err(invalid("The review is too long or not valid."));
    }
    let body = review.body.trim();
    let title = review.game.title.trim();
    let now = now_seconds();
    sqlx::query!(
        "INSERT INTO reviews (user_id, game_key, game_title, game_platform, is_positive, body, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)
         ON CONFLICT (user_id, game_key) DO UPDATE SET game_title = excluded.game_title,
             game_platform = excluded.game_platform, is_positive = excluded.is_positive,
             body = excluded.body, updated_at = excluded.updated_at",
        client.user_id,
        review.game.game_key,
        title,
        review.game.platform,
        review.is_positive,
        body,
        now
    )
    .execute(&state.pool)
    .await?;
    feed_changed(&state);
    Ok(StatusCode::NO_CONTENT)
}

async fn delete_review(
    State(state): State<AppState>,
    client: Client,
    Query(query): Query<GameKeyQuery>,
) -> ApiResult<StatusCode> {
    let game_key = checked_game_key(&query)?;
    sqlx::query!(
        "DELETE FROM reviews WHERE user_id = ? AND game_key = ?",
        client.user_id,
        game_key
    )
    .execute(&state.pool)
    .await?;
    feed_changed(&state);
    Ok(StatusCode::NO_CONTENT)
}

/// One finished play session, as the presence reports saw it.
pub(crate) struct PlayedSession<'a> {
    pub(crate) user_id: i64,
    pub(crate) game: &'a PresenceGame,
    pub(crate) started_at: i64,
    pub(crate) ended_at: i64,
}

/// Turns a finished session into feed entries: the author's played entry
/// for the evening, and played together with friends on the same game.
/// Returns whether the feed changed. Hidden games and invisible mode make
/// no entries.
pub(crate) async fn record_session(
    pool: &SqlitePool,
    session: &PlayedSession<'_>,
) -> ApiResult<bool> {
    let user_id = session.user_id;
    let game_key = session.game.game_key.as_str();
    let is_private = sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM hidden_games WHERE user_id = ?1 AND game_key = ?2)
               OR EXISTS (SELECT 1 FROM profiles WHERE user_id = ?1 AND is_invisible = 1)
           AS "is_private!: bool""#,
        user_id,
        game_key
    )
    .fetch_one(pool)
    .await?;
    if is_private {
        return Ok(false);
    }
    let played = record_played(pool, session).await?;
    let together = record_together(pool, session).await?;
    if let Some(together_id) = together {
        sqlx::query!(
            "UPDATE activity SET together_id = ?1
             WHERE kind = 'played' AND game_key = ?2 AND together_id IS NULL
               AND user_id IN (SELECT user_id FROM activity_people WHERE activity_id = ?1)
               AND ended_at >= (SELECT started_at FROM activity WHERE id = ?1)
               AND started_at <= (SELECT ended_at FROM activity WHERE id = ?1)",
            together_id,
            game_key
        )
        .execute(pool)
        .await?;
    }
    Ok(played || together.is_some())
}

/// Adds the session to the author's entry for this game and evening, or
/// starts one when the session is long enough.
async fn record_played(pool: &SqlitePool, session: &PlayedSession<'_>) -> ApiResult<bool> {
    let minutes = (session.ended_at - session.started_at) / SECONDS_PER_MINUTE;
    let evening_start = session.started_at - EVENING_GAP_SECONDS;
    let extended = sqlx::query!(
        "UPDATE activity SET ended_at = MAX(ended_at, ?1), minutes = minutes + ?2
         WHERE id = (SELECT id FROM activity
                     WHERE kind = 'played' AND user_id = ?3 AND game_key = ?4 AND ended_at >= ?5
                     ORDER BY ended_at DESC LIMIT 1)",
        session.ended_at,
        minutes,
        session.user_id,
        session.game.game_key,
        evening_start
    )
    .execute(pool)
    .await?;
    if extended.rows_affected() > 0 {
        return Ok(true);
    }
    if session.ended_at - session.started_at < MIN_PLAYED_ENTRY_SECONDS {
        return Ok(false);
    }
    sqlx::query!(
        "INSERT INTO activity (kind, user_id, game_key, game_title, game_platform, started_at, ended_at, minutes, created_at)
         VALUES ('played', ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?6)",
        session.user_id,
        session.game.game_key,
        session.game.title,
        session.game.platform,
        session.started_at,
        session.ended_at,
        minutes
    )
    .execute(pool)
    .await?;
    Ok(true)
}

/// Joins friends' sessions on the same game that overlapped this one into a
/// played-together entry, the one already told for these hours if any.
async fn record_together(pool: &SqlitePool, session: &PlayedSession<'_>) -> ApiResult<Option<i64>> {
    let overlaps = sqlx::query!(
        r#"SELECT s.user_id,
                  MAX(s.started_at, ?3) AS "from!: i64", MIN(s.ended_at, ?4) AS "to!: i64"
           FROM play_sessions s
           JOIN friendships f ON (f.user_id = MIN(s.user_id, ?1) AND f.friend_id = MAX(s.user_id, ?1))
           JOIN users u ON u.id = s.user_id AND u.disabled_at IS NULL
           WHERE s.game_key = ?2 AND s.user_id <> ?1
             AND s.started_at < ?4 AND s.ended_at > ?3
             AND NOT EXISTS (SELECT 1 FROM hidden_games h WHERE h.user_id = s.user_id AND h.game_key = ?2)"#,
        session.user_id,
        session.game.game_key,
        session.started_at,
        session.ended_at
    )
    .fetch_all(pool)
    .await?;
    let together: Vec<_> = overlaps
        .into_iter()
        .filter(|overlap| overlap.to - overlap.from >= MIN_TOGETHER_SECONDS)
        .collect();
    let (Some(from), Some(to)) = (
        together.iter().map(|overlap| overlap.from).min(),
        together.iter().map(|overlap| overlap.to).max(),
    ) else {
        return Ok(None);
    };
    let minutes = (to - from) / SECONDS_PER_MINUTE;
    let mut transaction = pool.begin().await?;
    let existing = sqlx::query_scalar!(
        "SELECT id FROM activity
         WHERE kind = 'played_together' AND game_key = ? AND started_at < ? AND ended_at > ?
         ORDER BY ended_at DESC LIMIT 1",
        session.game.game_key,
        to,
        from
    )
    .fetch_optional(&mut *transaction)
    .await?;
    let id = match existing {
        Some(id) => {
            sqlx::query!(
                "UPDATE activity SET started_at = MIN(started_at, ?1), ended_at = MAX(ended_at, ?2),
                        minutes = MAX(minutes, ?3)
                 WHERE id = ?4",
                from,
                to,
                minutes,
                id
            )
            .execute(&mut *transaction)
            .await?;
            id
        }
        None => {
            sqlx::query_scalar!(
                "INSERT INTO activity (kind, game_key, game_title, game_platform, started_at, ended_at, minutes, created_at)
                 VALUES ('played_together', ?1, ?2, ?3, ?4, ?5, ?6, ?5) RETURNING id",
                session.game.game_key,
                session.game.title,
                session.game.platform,
                from,
                to,
                minutes
            )
            .fetch_one(&mut *transaction)
            .await?
        }
    };
    let people =
        std::iter::once(session.user_id).chain(together.iter().map(|overlap| overlap.user_id));
    for user_id in people {
        sqlx::query!(
            "INSERT OR IGNORE INTO activity_people (activity_id, user_id) VALUES (?, ?)",
            id,
            user_id
        )
        .execute(&mut *transaction)
        .await?;
    }
    transaction.commit().await?;
    Ok(Some(id))
}

/// Adds a new-game entry for each game family that became downloadable.
/// The first run dates them when they were added, so an existing collection
/// fills the past of the feed, not today. Returns whether the feed changed.
pub(crate) async fn record_new_games(pool: &SqlitePool) -> ApiResult<bool> {
    let now = now_seconds();
    let added = sqlx::query!(
        "INSERT OR IGNORE INTO activity (kind, depot_game_id, game_title, game_platform, created_at)
         SELECT 'new_game', g.family_id, MIN(g.title), MIN(g.platform),
                CASE WHEN EXISTS (SELECT 1 FROM activity WHERE kind = 'new_game')
                     THEN ?1 ELSE MIN(g.added_at) END
         FROM games g
         WHERE g.kind = 'game' AND g.status = 'ready' AND g.is_missing = 0
           AND EXISTS (SELECT 1 FROM game_files f WHERE f.game_id = g.id)
           AND NOT EXISTS (SELECT 1 FROM game_files f WHERE f.game_id = g.id AND f.blake3 IS NULL)
           AND NOT EXISTS (SELECT 1 FROM activity a WHERE a.kind = 'new_game' AND a.depot_game_id = g.family_id)
         GROUP BY g.family_id",
        now
    )
    .execute(pool)
    .await?;
    Ok(added.rows_affected() > 0)
}

/// Checks for new games every minute, beside the presence sweep.
pub async fn watch_new_games(state: AppState) {
    loop {
        match record_new_games(&state.pool).await {
            Ok(true) => feed_changed(&state),
            Ok(false) => {}
            Err(error) => tracing::warn!(?error, "could not add new games to the feed"),
        }
        tokio::time::sleep(super::social::SWEEP_INTERVAL).await;
    }
}
