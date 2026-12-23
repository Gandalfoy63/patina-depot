//! Social features between people on the Depot: profiles, friend requests,
//! presence, privacy and hidden games. Every answer is built for its viewer:
//! a section someone hid from them is left out here, not in the UI.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use patina_core::events::LiveEvent;
use patina_core::feed::PersonRef;
use patina_core::saves::is_valid_game_key;
use patina_core::social::{
    Friendship, HiddenGameUpdate, MAX_AVATAR_BYTES, MAX_BIO_CHARACTERS, MAX_HIDDEN_GAMES,
    MAX_STATUS_CHARACTERS, MyProfile, PRESENCE_STALE_SECONDS, People, Person, PersonProfile,
    Presence, PresenceGame, PresenceReport, PresenceState, PrivacySettings, ProfileStats,
    ProfileUpdate, RecentGame, RetroProfile, RetroUnlock, RetroUserUpdate, Visibility,
    is_valid_presence, is_valid_text,
};
use patina_core::sources::{SourceAnswer, SourceRequest, is_retro_user};
use sqlx::SqlitePool;
use tower_http::limit::RequestBodyLimitLayer;

use crate::auth::Client;
use crate::db::now_seconds;
use crate::error::{ApiError, ApiResult};
use crate::live::Audience;
use crate::state::AppState;

/// Pending requests one person may have sent.
const MAX_OUTGOING_REQUESTS: i64 = 100;
/// Shorter play is not worth a session.
const MIN_SESSION_SECONDS: i64 = 60;
const RECENT_GAMES: i64 = 10;
const MAX_RETRO_UNLOCKS: usize = 20;
pub(crate) const SWEEP_INTERVAL: Duration = Duration::from_secs(60);

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/social/me", get(my_profile).put(update_profile))
        .route("/social/privacy", put(update_privacy))
        .route("/social/hidden-games", put(update_hidden_game))
        .route("/social/presence", put(report_presence))
        .route("/social/me/retroachievements", put(set_retro_user))
        .route("/social/people/{user_id}/avatar", get(avatar))
        .route("/social/people/{user_id}/retroachievements", get(retro))
        .route("/social/people", get(people))
        .route("/social/people/{user_id}", get(profile))
        .route(
            "/social/friends/{user_id}",
            post(add_friend).delete(remove_friend),
        )
}

/// The picture upload, under its own cap.
pub fn upload_router() -> Router<AppState> {
    Router::new()
        .route("/social/me/avatar", put(set_avatar).delete(remove_avatar))
        .layer(RequestBodyLimitLayer::new(MAX_AVATAR_BYTES))
}

pub(crate) fn invalid(message: &str) -> ApiError {
    ApiError::InvalidInput(message.to_owned())
}

pub(crate) fn visibility(value: &str) -> Visibility {
    // The table's CHECK keeps other values out.
    Visibility::parse(value).unwrap_or_default()
}

#[derive(Debug, Clone, Default)]
pub(crate) struct ProfileRow {
    pub(crate) status_message: String,
    pub(crate) bio: String,
    retro_user: Option<String>,
    avatar_changed_at: Option<i64>,
    pub(crate) privacy: PrivacySettings,
}

async fn profile_rows(pool: &SqlitePool) -> ApiResult<HashMap<i64, ProfileRow>> {
    let rows = sqlx::query!(
        r#"SELECT p.user_id AS "user_id!", status_message, bio, retro_user,
                  a.changed_at AS "avatar_changed_at?", profile_visibility, stats_visibility,
                  activity_visibility, played_together_visibility,
                  is_invisible AS "is_invisible: bool"
           FROM profiles p LEFT JOIN avatars a ON a.user_id = p.user_id"#
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| {
            let profile = ProfileRow {
                status_message: row.status_message,
                bio: row.bio,
                retro_user: row.retro_user,
                avatar_changed_at: row.avatar_changed_at,
                privacy: PrivacySettings {
                    profile: visibility(&row.profile_visibility),
                    stats: visibility(&row.stats_visibility),
                    activity: visibility(&row.activity_visibility),
                    played_together: visibility(&row.played_together_visibility),
                    is_invisible: row.is_invisible,
                },
            };
            (row.user_id, profile)
        })
        .collect())
}

pub(crate) async fn profile_row(pool: &SqlitePool, user_id: i64) -> ApiResult<ProfileRow> {
    Ok(profile_rows(pool)
        .await?
        .remove(&user_id)
        .unwrap_or_default())
}

/// The viewer's friends, and the requests they sent and received.
struct Relations {
    friends: HashSet<i64>,
    sent: HashSet<i64>,
    received: HashSet<i64>,
}

impl Relations {
    fn of(&self, viewer: i64, other: i64) -> Friendship {
        if viewer == other {
            Friendship::Me
        } else if self.friends.contains(&other) {
            Friendship::Friends
        } else if self.sent.contains(&other) {
            Friendship::RequestSent
        } else if self.received.contains(&other) {
            Friendship::RequestReceived
        } else {
            Friendship::None
        }
    }
}

async fn relations(pool: &SqlitePool, viewer: i64) -> ApiResult<Relations> {
    let friends = sqlx::query_scalar!(
        r#"SELECT CASE WHEN user_id = ?1 THEN friend_id ELSE user_id END AS "id!: i64"
           FROM friendships WHERE user_id = ?1 OR friend_id = ?1"#,
        viewer
    )
    .fetch_all(pool)
    .await?;
    let sent = sqlx::query_scalar!(
        "SELECT to_user_id FROM friend_requests WHERE from_user_id = ?",
        viewer
    )
    .fetch_all(pool)
    .await?;
    let received = sqlx::query_scalar!(
        "SELECT from_user_id FROM friend_requests WHERE to_user_id = ?",
        viewer
    )
    .fetch_all(pool)
    .await?;
    Ok(Relations {
        friends: friends.into_iter().collect(),
        sent: sent.into_iter().collect(),
        received: received.into_iter().collect(),
    })
}

struct PresenceRow {
    state: String,
    game: Option<PresenceGame>,
    since: i64,
    reported_at: i64,
}

async fn presence_rows(pool: &SqlitePool) -> ApiResult<HashMap<i64, PresenceRow>> {
    let rows = sqlx::query!(
        "SELECT user_id, state, game_key, game_title, game_platform, since, reported_at FROM presence"
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| {
            let game = match (row.game_key, row.game_title, row.game_platform) {
                (Some(game_key), Some(title), Some(platform)) => Some(PresenceGame {
                    game_key,
                    title,
                    platform,
                }),
                _ => None,
            };
            let presence = PresenceRow {
                state: row.state,
                game,
                since: row.since,
                reported_at: row.reported_at,
            };
            (row.user_id, presence)
        })
        .collect())
}

async fn hidden_games(pool: &SqlitePool) -> ApiResult<HashSet<(i64, String)>> {
    let rows = sqlx::query!("SELECT user_id, game_key FROM hidden_games")
        .fetch_all(pool)
        .await?;
    Ok(rows
        .into_iter()
        .map(|row| (row.user_id, row.game_key))
        .collect())
}

fn presence_state(value: &str) -> PresenceState {
    match value {
        "playing" => PresenceState::Playing,
        "away" => PresenceState::Away,
        _ => PresenceState::Online,
    }
}

/// Someone's presence as one viewer may see it: none when stale, invisible
/// or hidden from them; a hidden game shows as plain online.
fn visible_presence(
    row: Option<&PresenceRow>,
    privacy: &PrivacySettings,
    can_see_activity: bool,
    is_game_hidden: impl Fn(&str) -> bool,
    now: i64,
) -> Option<Presence> {
    let row = row?;
    if privacy.is_invisible || !can_see_activity || now - row.reported_at > PRESENCE_STALE_SECONDS {
        return None;
    }
    let state = presence_state(&row.state);
    match &row.game {
        Some(game) if state == PresenceState::Playing && !is_game_hidden(&game.game_key) => {
            Some(Presence {
                state,
                game: Some(game.clone()),
                since: row.since,
            })
        }
        _ if state == PresenceState::Playing => Some(Presence {
            state: PresenceState::Online,
            game: None,
            since: row.since,
        }),
        _ => Some(Presence {
            state,
            game: None,
            since: row.since,
        }),
    }
}

/// Everything needed to show people to one viewer, read once.
pub(crate) struct Directory {
    pub(crate) viewer: i64,
    relations: Relations,
    profiles: HashMap<i64, ProfileRow>,
    presence: HashMap<i64, PresenceRow>,
    hidden: HashSet<(i64, String)>,
    now: i64,
}

impl Directory {
    pub(crate) async fn load(pool: &SqlitePool, viewer: i64) -> ApiResult<Self> {
        Ok(Self {
            viewer,
            relations: relations(pool, viewer).await?,
            profiles: profile_rows(pool).await?,
            presence: presence_rows(pool).await?,
            hidden: hidden_games(pool).await?,
            now: now_seconds(),
        })
    }

    pub(crate) fn allows(&self, user_id: i64, section: Visibility) -> bool {
        section.allows(
            user_id == self.viewer,
            self.relations.friends.contains(&user_id),
        )
    }

    pub(crate) fn profile(&self, user_id: i64) -> ProfileRow {
        self.profiles.get(&user_id).cloned().unwrap_or_default()
    }

    pub(crate) fn hides(&self, user_id: i64, game_key: &str) -> bool {
        self.hidden.contains(&(user_id, game_key.to_owned()))
    }

    fn person(&self, id: i64, username: String, display_name: String) -> Person {
        let profile = self.profile(id);
        let presence = visible_presence(
            self.presence.get(&id),
            &profile.privacy,
            self.allows(id, profile.privacy.activity),
            |game_key| self.hidden.contains(&(id, game_key.to_owned())),
            self.now,
        );
        Person {
            id,
            username,
            display_name,
            avatar_changed_at: profile
                .avatar_changed_at
                .filter(|_| self.allows(id, profile.privacy.profile)),
            friendship: self.relations.of(self.viewer, id),
            presence,
            status_message: if self.allows(id, profile.privacy.profile) {
                profile.status_message
            } else {
                String::new()
            },
        }
    }
}

pub(crate) struct UserRow {
    pub(crate) id: i64,
    pub(crate) username: String,
    pub(crate) display_name: String,
    pub(crate) created_at: i64,
}

pub(crate) async fn active_users(pool: &SqlitePool) -> ApiResult<Vec<UserRow>> {
    Ok(sqlx::query_as!(
        UserRow,
        "SELECT id, username, display_name, created_at FROM users WHERE disabled_at IS NULL ORDER BY display_name COLLATE NOCASE"
    )
    .fetch_all(pool)
    .await?)
}

pub(crate) async fn active_user(pool: &SqlitePool, user_id: i64) -> ApiResult<UserRow> {
    sqlx::query_as!(
        UserRow,
        "SELECT id, username, display_name, created_at FROM users WHERE id = ? AND disabled_at IS NULL",
        user_id
    )
    .fetch_optional(pool)
    .await?
    .ok_or(ApiError::NotFound)
}

pub(crate) async fn names(pool: &SqlitePool) -> ApiResult<HashMap<i64, String>> {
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

fn social_changed(state: &AppState) {
    state
        .live
        .publish(Audience::Everyone, LiveEvent::SocialChanged);
}

/// Replaces the viewer's picture with the body.
async fn set_avatar(
    State(state): State<AppState>,
    client: Client,
    body: Bytes,
) -> ApiResult<StatusCode> {
    if body.len() > MAX_AVATAR_BYTES || crate::recognise::image_extension(&body).is_none() {
        return Err(invalid(
            "The picture is a JPEG, PNG or WebP file of up to 256 KB.",
        ));
    }
    ensure_profile(&state.pool, client.user_id).await?;
    let image = body.as_ref();
    let now = now_seconds();
    // Two changes in one second still give two addresses.
    sqlx::query!(
        "INSERT INTO avatars (user_id, image, changed_at) VALUES (?, ?, ?)
         ON CONFLICT (user_id) DO UPDATE SET image = excluded.image,
             changed_at = MAX(excluded.changed_at, avatars.changed_at + 1)",
        client.user_id,
        image,
        now
    )
    .execute(&state.pool)
    .await?;
    social_changed(&state);
    Ok(StatusCode::NO_CONTENT)
}

async fn remove_avatar(State(state): State<AppState>, client: Client) -> ApiResult<StatusCode> {
    sqlx::query!("DELETE FROM avatars WHERE user_id = ?", client.user_id)
        .execute(&state.pool)
        .await?;
    social_changed(&state);
    Ok(StatusCode::NO_CONTENT)
}

/// Someone's picture, for those who may see their profile.
async fn avatar(
    State(state): State<AppState>,
    client: Client,
    Path(user_id): Path<i64>,
) -> ApiResult<Response> {
    active_user(&state.pool, user_id).await?;
    let directory = Directory::load(&state.pool, client.user_id).await?;
    if !directory.allows(user_id, directory.profile(user_id).privacy.profile) {
        return Err(ApiError::NotFound);
    }
    let image = sqlx::query_scalar!("SELECT image FROM avatars WHERE user_id = ?", user_id)
        .fetch_optional(&state.pool)
        .await?
        .ok_or(ApiError::NotFound)?;
    let content_type = match crate::recognise::image_extension(&image) {
        Some("jpg") => "image/jpeg",
        Some("png") => "image/png",
        Some("webp") => "image/webp",
        _ => return Err(ApiError::NotFound),
    };
    let headers = [
        (header::CONTENT_TYPE, content_type),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ];
    Ok((headers, image).into_response())
}

/// Saves the viewer's RetroAchievements username once the service knows it.
/// When it cannot be asked, the name is saved as typed.
async fn set_retro_user(
    State(state): State<AppState>,
    client: Client,
    Json(update): Json<RetroUserUpdate>,
) -> ApiResult<StatusCode> {
    let user = update.user.as_deref().map(str::trim);
    let user = user.filter(|user| !user.is_empty());
    if let Some(user) = user {
        if !is_retro_user(user) {
            return Err(invalid("That is not a RetroAchievements username."));
        }
        let request = SourceRequest::RetroUser {
            user: user.to_owned(),
        };
        let answer = state.sources.lookup(&state.config.sources, &request).await;
        if matches!(answer, SourceAnswer::NotFound) {
            return Err(invalid("RetroAchievements does not know this username."));
        }
    }
    ensure_profile(&state.pool, client.user_id).await?;
    sqlx::query!(
        "UPDATE profiles SET retro_user = ? WHERE user_id = ?",
        user,
        client.user_id
    )
    .execute(&state.pool)
    .await?;
    social_changed(&state);
    Ok(StatusCode::NO_CONTENT)
}

/// RetroAchievements writes some numbers as text.
fn number(value: &serde_json::Value) -> i64 {
    value
        .as_i64()
        .or_else(|| value.as_str()?.parse().ok())
        .unwrap_or(0)
}

fn parse_retro(user: &str, profile: &str, recent: &str) -> Option<RetroProfile> {
    let profile: serde_json::Value = serde_json::from_str(profile).ok()?;
    let recent: Vec<serde_json::Value> = serde_json::from_str(recent).ok()?;
    let text = |value: &serde_json::Value| value.as_str().unwrap_or_default().to_owned();
    let mut recent: Vec<RetroUnlock> = recent
        .iter()
        .map(|unlock| RetroUnlock {
            title: text(&unlock["Title"]),
            description: text(&unlock["Description"]),
            game_title: text(&unlock["GameTitle"]),
            console: text(&unlock["ConsoleName"]),
            points: u32::try_from(number(&unlock["Points"])).unwrap_or(0),
            is_hardcore: number(&unlock["HardcoreMode"]) == 1,
            unlocked_at: text(&unlock["Date"]),
        })
        .collect();
    // The dates sort as text.
    recent.sort_by(|left, right| right.unlocked_at.cmp(&left.unlocked_at));
    recent.truncate(MAX_RETRO_UNLOCKS);
    Some(RetroProfile {
        user: user.to_owned(),
        points: number(&profile["TotalPoints"]),
        softcore_points: number(&profile["TotalSoftcorePoints"]),
        recent,
    })
}

/// Someone's RetroAchievements, read with the Depot's key. Empty when they
/// share none, or the service cannot be asked.
async fn retro(
    State(state): State<AppState>,
    client: Client,
    Path(user_id): Path<i64>,
) -> ApiResult<Json<Option<RetroProfile>>> {
    active_user(&state.pool, user_id).await?;
    let directory = Directory::load(&state.pool, client.user_id).await?;
    let row = directory.profile(user_id);
    if !directory.allows(user_id, row.privacy.stats) {
        return Ok(Json(None));
    }
    let Some(user) = row.retro_user else {
        return Ok(Json(None));
    };
    let ask = async |request: SourceRequest| match state
        .sources
        .lookup(&state.config.sources, &request)
        .await
    {
        SourceAnswer::Found { body } => Some(body),
        _ => None,
    };
    let profile = ask(SourceRequest::RetroUser { user: user.clone() }).await;
    let recent = ask(SourceRequest::RetroRecent { user: user.clone() }).await;
    let (Some(profile), Some(recent)) = (profile, recent) else {
        return Ok(Json(None));
    };
    Ok(Json(parse_retro(&user, &profile, &recent)))
}

async fn people(State(state): State<AppState>, client: Client) -> ApiResult<Json<People>> {
    let directory = Directory::load(&state.pool, client.user_id).await?;
    let mut people = People {
        friends: Vec::new(),
        incoming: Vec::new(),
        outgoing: Vec::new(),
        community: Vec::new(),
    };
    for user in active_users(&state.pool).await? {
        if user.id == client.user_id {
            continue;
        }
        let person = directory.person(user.id, user.username, user.display_name);
        match person.friendship {
            Friendship::Friends => people.friends.push(person),
            Friendship::RequestReceived => people.incoming.push(person),
            Friendship::RequestSent => people.outgoing.push(person),
            Friendship::None | Friendship::Me => people.community.push(person),
        }
    }
    // Friends in game first, then online, then the rest.
    people.friends.sort_by_key(|person| match &person.presence {
        Some(presence) if presence.state == PresenceState::Playing => 0,
        Some(_) => 1,
        None => 2,
    });
    Ok(Json(people))
}

/// Playtime and recent games from the Depot's sessions, without hidden games.
pub(crate) async fn stats(pool: &SqlitePool, user_id: i64) -> ApiResult<ProfileStats> {
    let totals = sqlx::query!(
        r#"SELECT COALESCE(SUM(ended_at - started_at), 0) AS "seconds!: i64",
                  COUNT(DISTINCT game_key) AS "games!: i64"
           FROM play_sessions s
           WHERE user_id = ?1
             AND NOT EXISTS (SELECT 1 FROM hidden_games h
                             WHERE h.user_id = ?1 AND h.game_key = s.game_key)"#,
        user_id
    )
    .fetch_one(pool)
    .await?;
    let recent = sqlx::query!(
        r#"SELECT game_key AS "game_key!: String", MAX(game_title) AS "title!: String",
                  MAX(game_platform) AS "platform!: String",
                  SUM(ended_at - started_at) AS "seconds!: i64",
                  MAX(ended_at) AS "last_played!: i64"
           FROM play_sessions s
           WHERE user_id = ?1
             AND NOT EXISTS (SELECT 1 FROM hidden_games h
                             WHERE h.user_id = ?1 AND h.game_key = s.game_key)
           GROUP BY game_key ORDER BY MAX(ended_at) DESC LIMIT ?2"#,
        user_id,
        RECENT_GAMES
    )
    .fetch_all(pool)
    .await?;
    Ok(ProfileStats {
        total_minutes: totals.seconds / 60,
        games_played: totals.games,
        recent: recent
            .into_iter()
            .map(|row| RecentGame {
                game_key: row.game_key,
                title: row.title,
                platform: row.platform,
                minutes: row.seconds / 60,
                last_played: row.last_played,
            })
            .collect(),
    })
}

async fn build_profile(state: &AppState, viewer: i64, user: UserRow) -> ApiResult<PersonProfile> {
    let directory = Directory::load(&state.pool, viewer).await?;
    let row = directory.profile(user.id);
    let (stats, progression) = if directory.allows(user.id, row.privacy.stats) {
        (
            Some(stats(&state.pool, user.id).await?),
            super::progression::summary_of(&state.pool, user.id).await?,
        )
    } else {
        (None, None)
    };
    let bio = if directory.allows(user.id, row.privacy.profile) {
        row.bio
    } else {
        String::new()
    };
    Ok(PersonProfile {
        member_since: user.created_at,
        person: directory.person(user.id, user.username, user.display_name),
        bio,
        stats,
        progression,
    })
}

async fn profile(
    State(state): State<AppState>,
    client: Client,
    Path(user_id): Path<i64>,
) -> ApiResult<Json<PersonProfile>> {
    let user = active_user(&state.pool, user_id).await?;
    Ok(Json(build_profile(&state, client.user_id, user).await?))
}

async fn my_profile(State(state): State<AppState>, client: Client) -> ApiResult<Json<MyProfile>> {
    let user = active_user(&state.pool, client.user_id).await?;
    let row = profile_row(&state.pool, client.user_id).await?;
    let hidden_games = sqlx::query_scalar!(
        "SELECT game_key FROM hidden_games WHERE user_id = ? ORDER BY game_key",
        client.user_id
    )
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(MyProfile {
        profile: build_profile(&state, client.user_id, user).await?,
        privacy: row.privacy,
        retro_user: row.retro_user,
        hidden_games,
    }))
}

/// Creates the profile row with defaults when there is none.
async fn ensure_profile(pool: &SqlitePool, user_id: i64) -> ApiResult<()> {
    sqlx::query!(
        "INSERT INTO profiles (user_id, updated_at) VALUES (?, ?) ON CONFLICT (user_id) DO NOTHING",
        user_id,
        0_i64
    )
    .execute(pool)
    .await?;
    Ok(())
}

async fn update_profile(
    State(state): State<AppState>,
    client: Client,
    Json(update): Json<ProfileUpdate>,
) -> ApiResult<StatusCode> {
    let status = update.status_message.trim();
    let bio = update.bio.trim();
    if !is_valid_text(status, MAX_STATUS_CHARACTERS, false)
        || !is_valid_text(bio, MAX_BIO_CHARACTERS, true)
    {
        return Err(invalid(
            "The status is up to 120 characters on one line, the bio up to 1000.",
        ));
    }
    ensure_profile(&state.pool, client.user_id).await?;
    let now = now_seconds();
    sqlx::query!(
        "UPDATE profiles SET status_message = ?, bio = ?, updated_at = ? WHERE user_id = ?",
        status,
        bio,
        now,
        client.user_id
    )
    .execute(&state.pool)
    .await?;
    state
        .live
        .publish(Audience::Everyone, LiveEvent::SocialChanged);
    Ok(StatusCode::NO_CONTENT)
}

async fn update_privacy(
    State(state): State<AppState>,
    client: Client,
    Json(privacy): Json<PrivacySettings>,
) -> ApiResult<StatusCode> {
    ensure_profile(&state.pool, client.user_id).await?;
    let (profile, stats, activity, played_together) = (
        privacy.profile.as_str(),
        privacy.stats.as_str(),
        privacy.activity.as_str(),
        privacy.played_together.as_str(),
    );
    let now = now_seconds();
    sqlx::query!(
        "UPDATE profiles SET profile_visibility = ?, stats_visibility = ?, activity_visibility = ?,
                played_together_visibility = ?, is_invisible = ?, updated_at = ?
         WHERE user_id = ?",
        profile,
        stats,
        activity,
        played_together,
        privacy.is_invisible,
        now,
        client.user_id
    )
    .execute(&state.pool)
    .await?;
    state
        .live
        .publish(Audience::Everyone, LiveEvent::SocialChanged);
    Ok(StatusCode::NO_CONTENT)
}

async fn update_hidden_game(
    State(state): State<AppState>,
    client: Client,
    Json(update): Json<HiddenGameUpdate>,
) -> ApiResult<StatusCode> {
    if !is_valid_game_key(&update.game_key) {
        return Err(invalid("The game key is not valid."));
    }
    if update.is_hidden {
        let count = sqlx::query_scalar!(
            r#"SELECT COUNT(*) AS "count!: i64" FROM hidden_games WHERE user_id = ?"#,
            client.user_id
        )
        .fetch_one(&state.pool)
        .await?;
        if count >= MAX_HIDDEN_GAMES as i64 {
            return Err(invalid("Too many hidden games."));
        }
        sqlx::query!(
            "INSERT INTO hidden_games (user_id, game_key) VALUES (?, ?) ON CONFLICT DO NOTHING",
            client.user_id,
            update.game_key
        )
        .execute(&state.pool)
        .await?;
    } else {
        sqlx::query!(
            "DELETE FROM hidden_games WHERE user_id = ? AND game_key = ?",
            client.user_id,
            update.game_key
        )
        .execute(&state.pool)
        .await?;
    }
    state
        .live
        .publish(Audience::Everyone, LiveEvent::SocialChanged);
    Ok(StatusCode::NO_CONTENT)
}

/// Ends the stored game session when the person stopped or switched games.
/// A stale report ends where the launcher was last heard from. Returns
/// whether the feed changed.
async fn close_session(
    pool: &SqlitePool,
    user_id: i64,
    row: &PresenceRow,
    now: i64,
) -> ApiResult<bool> {
    let Some(game) = row.game.as_ref().filter(|_| row.state == "playing") else {
        return Ok(false);
    };
    let ended_at = if now - row.reported_at > PRESENCE_STALE_SECONDS {
        row.reported_at
    } else {
        now
    };
    if ended_at - row.since < MIN_SESSION_SECONDS {
        return Ok(false);
    }
    sqlx::query!(
        "INSERT INTO play_sessions (user_id, game_key, game_title, game_platform, started_at, ended_at)
         VALUES (?, ?, ?, ?, ?, ?)",
        user_id,
        game.game_key,
        game.title,
        game.platform,
        row.since,
        ended_at
    )
    .execute(pool)
    .await?;
    let session = super::feed::PlayedSession {
        user_id,
        game,
        started_at: row.since,
        ended_at,
    };
    super::feed::record_session(pool, &session).await
}

async fn report_presence(
    State(state): State<AppState>,
    client: Client,
    Json(report): Json<PresenceReport>,
) -> ApiResult<StatusCode> {
    if !is_valid_presence(&report) {
        return Err(invalid("The presence report is not valid."));
    }
    let now = now_seconds();
    let mut current = presence_rows(&state.pool).await?;
    let previous = current.remove(&client.user_id);
    let state_name = match report.state {
        PresenceState::Online => "online",
        PresenceState::Away => "away",
        PresenceState::Playing => "playing",
    };
    let is_same = previous.as_ref().is_some_and(|row| {
        row.state == state_name
            && row.game == report.game
            && now - row.reported_at <= PRESENCE_STALE_SECONDS
    });
    if let Some(row) = previous.as_ref().filter(|_| !is_same)
        && close_session(&state.pool, client.user_id, row, now).await?
    {
        crate::live::feed_changed(&state);
    }
    let since = match (&previous, is_same) {
        (Some(row), true) => row.since,
        _ => now,
    };
    let game = report.game.as_ref();
    let (game_key, game_title, game_platform) = (
        game.map(|game| game.game_key.as_str()),
        game.map(|game| game.title.trim()),
        game.map(|game| game.platform.as_str()),
    );
    sqlx::query!(
        "INSERT INTO presence (user_id, state, game_key, game_title, game_platform, since, reported_at)
         VALUES (?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT (user_id) DO UPDATE SET state = excluded.state, game_key = excluded.game_key,
             game_title = excluded.game_title, game_platform = excluded.game_platform,
             since = excluded.since, reported_at = excluded.reported_at",
        client.user_id,
        state_name,
        game_key,
        game_title,
        game_platform,
        since,
        now
    )
    .execute(&state.pool)
    .await?;
    if !is_same {
        state
            .live
            .publish(Audience::Everyone, LiveEvent::SocialChanged);
    }
    Ok(StatusCode::NO_CONTENT)
}

/// Turns stale playing presence into sessions every minute, so a launcher
/// that went away mid-game still counts its play.
pub async fn sweep_stale_presence(state: AppState) {
    loop {
        tokio::time::sleep(SWEEP_INTERVAL).await;
        if let Err(error) = sweep_once(&state).await {
            tracing::warn!(?error, "could not close stale presence");
        }
    }
}

async fn sweep_once(state: &AppState) -> ApiResult<()> {
    let now = now_seconds();
    let stale = now - PRESENCE_STALE_SECONDS;
    let mut has_changed = false;
    for (user_id, row) in presence_rows(&state.pool).await? {
        if row.state != "playing" || row.reported_at >= stale {
            continue;
        }
        if close_session(&state.pool, user_id, &row, now).await? {
            crate::live::feed_changed(state);
        }
        sqlx::query!(
            "UPDATE presence SET state = 'online', game_key = NULL, game_title = NULL,
                    game_platform = NULL
             WHERE user_id = ?",
            user_id
        )
        .execute(&state.pool)
        .await?;
        has_changed = true;
    }
    if has_changed {
        state
            .live
            .publish(Audience::Everyone, LiveEvent::SocialChanged);
    }
    Ok(())
}

fn ordered(first: i64, second: i64) -> (i64, i64) {
    (first.min(second), first.max(second))
}

/// Sends a friend request, or accepts theirs when they already sent one.
async fn add_friend(
    State(state): State<AppState>,
    client: Client,
    Path(user_id): Path<i64>,
) -> ApiResult<Json<Friendship>> {
    if user_id == client.user_id {
        return Err(invalid("You cannot add yourself."));
    }
    active_user(&state.pool, user_id).await?;
    let current = relations(&state.pool, client.user_id).await?;
    match current.of(client.user_id, user_id) {
        Friendship::Friends | Friendship::RequestSent | Friendship::Me => {}
        Friendship::RequestReceived => {
            let (low, high) = ordered(client.user_id, user_id);
            let now = now_seconds();
            let mut transaction = state.pool.begin().await?;
            sqlx::query!(
                "DELETE FROM friend_requests WHERE (from_user_id = ?1 AND to_user_id = ?2)
                     OR (from_user_id = ?2 AND to_user_id = ?1)",
                client.user_id,
                user_id
            )
            .execute(&mut *transaction)
            .await?;
            sqlx::query!(
                "INSERT INTO friendships (user_id, friend_id, created_at) VALUES (?, ?, ?)
                 ON CONFLICT DO NOTHING",
                low,
                high,
                now
            )
            .execute(&mut *transaction)
            .await?;
            transaction.commit().await?;
            state.live.publish(
                Audience::Users(vec![client.user_id, user_id]),
                LiveEvent::SocialChanged,
            );
        }
        Friendship::None => {
            if current.sent.len() as i64 >= MAX_OUTGOING_REQUESTS {
                return Err(invalid(
                    "Too many friend requests are waiting for an answer.",
                ));
            }
            let now = now_seconds();
            sqlx::query!(
                "INSERT INTO friend_requests (from_user_id, to_user_id, created_at) VALUES (?, ?, ?)
                 ON CONFLICT DO NOTHING",
                client.user_id,
                user_id,
                now
            )
            .execute(&state.pool)
            .await?;
            state.live.publish(
                Audience::Users(vec![user_id]),
                LiveEvent::FriendRequestReceived {
                    user_id: client.user_id,
                },
            );
            state.live.publish(
                Audience::Users(vec![client.user_id, user_id]),
                LiveEvent::SocialChanged,
            );
        }
    }
    let after = relations(&state.pool, client.user_id).await?;
    Ok(Json(after.of(client.user_id, user_id)))
}

/// Removes a friend, cancels a sent request or declines a received one.
async fn remove_friend(
    State(state): State<AppState>,
    client: Client,
    Path(user_id): Path<i64>,
) -> ApiResult<StatusCode> {
    let (low, high) = ordered(client.user_id, user_id);
    let mut transaction = state.pool.begin().await?;
    sqlx::query!(
        "DELETE FROM friendships WHERE user_id = ? AND friend_id = ?",
        low,
        high
    )
    .execute(&mut *transaction)
    .await?;
    sqlx::query!(
        "DELETE FROM friend_requests WHERE (from_user_id = ?1 AND to_user_id = ?2)
             OR (from_user_id = ?2 AND to_user_id = ?1)",
        client.user_id,
        user_id
    )
    .execute(&mut *transaction)
    .await?;
    transaction.commit().await?;
    state.live.publish(
        Audience::Users(vec![client.user_id, user_id]),
        LiveEvent::SocialChanged,
    );
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_retroachievements_answers() {
        let profile = r#"{"User":"Sam_64","TotalPoints":1200,"TotalSoftcorePoints":"30"}"#;
        let recent = r#"[
            {"Date":"2026-12-01 10:00:00","HardcoreMode":0,"Title":"First","Description":"d",
             "Points":5,"GameTitle":"Super Metroid","ConsoleName":"SNES"},
            {"Date":"2026-12-02 10:00:00","HardcoreMode":1,"Title":"Second","Points":"10"}]"#;
        let read = parse_retro("Sam_64", profile, recent).unwrap();
        assert_eq!((read.points, read.softcore_points), (1200, 30));
        assert_eq!(read.recent[0].title, "Second");
        assert!(read.recent[0].is_hardcore && !read.recent[1].is_hardcore);
        assert_eq!(read.recent[0].points, 10);
        assert!(parse_retro("Sam_64", "{}", "{}").is_none());
    }

    fn row(state: &str, reported_at: i64) -> PresenceRow {
        PresenceRow {
            state: state.to_owned(),
            game: Some(PresenceGame {
                game_key: "pc:celeste".to_owned(),
                title: "Celeste".to_owned(),
                platform: "pc".to_owned(),
            }),
            since: 100,
            reported_at,
        }
    }

    #[test]
    fn presence_respects_privacy_staleness_and_hidden_games() {
        let privacy = PrivacySettings::default();
        let now = 1000;
        let fresh = row("playing", now - 10);
        let shown = visible_presence(Some(&fresh), &privacy, true, |_| false, now).unwrap();
        assert_eq!(shown.state, PresenceState::Playing);
        assert_eq!(shown.game.unwrap().title, "Celeste");

        assert!(visible_presence(Some(&fresh), &privacy, false, |_| false, now).is_none());
        let invisible = PrivacySettings {
            is_invisible: true,
            ..PrivacySettings::default()
        };
        assert!(visible_presence(Some(&fresh), &invisible, true, |_| false, now).is_none());
        let stale = row("playing", now - PRESENCE_STALE_SECONDS - 1);
        assert!(visible_presence(Some(&stale), &privacy, true, |_| false, now).is_none());

        let hidden = visible_presence(Some(&fresh), &privacy, true, |_| true, now).unwrap();
        assert_eq!(hidden.state, PresenceState::Online);
        assert!(hidden.game.is_none());
    }
}
