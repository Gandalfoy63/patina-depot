//! `/api/v1/admin`: the owner's endpoints, behind the admin session.

use std::collections::BTreeMap;

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{delete, get, patch, post, put};
use axum::{Extension, Json, Router};
use axum_extra::extract::CookieJar;
use axum_extra::extract::cookie::{Cookie, SameSite};
use patina_core::api::{
    AccessMode, AdminSession, ClientKeySummary, CreateKeyRequest, CreateUserRequest, CreatedKey,
    DepotSettings, DepotUser, KeyQuotaUpdate, LoginRequest, QuotaPeriod, UpdateSettingsRequest,
    UpdateUserRequest, UserAccessRequest,
};

use patina_core::chat::{MAX_MUTE_HOURS, UpdateKeyRequest};

use crate::access::ClientIp;
use crate::auth::{self, Owner, SESSION_COOKIE, secrets};
use crate::config::TlsSource;
use crate::db::{self, now_seconds};
use crate::error::{ApiError, ApiResult};
use crate::i18n::translate;
use crate::settings::{self, store};
use crate::state::AppState;
use crate::validate;

const SECONDS_PER_HOUR: i64 = 60 * 60;

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/session",
            post(sign_in).get(current_session).delete(sign_out),
        )
        .route("/users", get(list_users).post(create_user))
        .route("/users/{user_id}", patch(update_user).delete(delete_user))
        .route("/users/{user_id}/keys", post(create_key))
        .route("/users/{user_id}/access", put(update_access))
        .route("/keys/{key_id}", delete(revoke_key).patch(update_key))
        .route("/keys/{key_id}/quota", put(set_quota))
        .route("/settings", get(read_settings).put(update_settings))
}

fn session_cookie(token: String) -> Cookie<'static> {
    Cookie::build((SESSION_COOKIE, token))
        .http_only(true)
        .secure(true)
        .same_site(SameSite::Strict)
        .path("/")
        .build()
}

async fn sign_in(
    State(state): State<AppState>,
    Extension(ClientIp(address)): Extension<ClientIp>,
    jar: CookieJar,
    Json(request): Json<LoginRequest>,
) -> ApiResult<(CookieJar, Json<AdminSession>)> {
    let username =
        auth::check_owner_password(&state, address, &request.username, request.password).await?;
    let (token, csrf_token) = auth::start_session(&state.pool).await?;
    tracing::info!(%address, "owner signed in");
    Ok((
        jar.add(session_cookie(token)),
        Json(AdminSession {
            username,
            csrf_token,
        }),
    ))
}

async fn current_session(owner: Owner) -> Json<AdminSession> {
    Json(AdminSession {
        username: owner.username,
        csrf_token: owner.csrf_token,
    })
}

async fn sign_out(
    State(state): State<AppState>,
    owner: Owner,
    jar: CookieJar,
) -> ApiResult<(CookieJar, StatusCode)> {
    sqlx::query!(
        "DELETE FROM admin_sessions WHERE token_hash = ?",
        owner.token_hash
    )
    .execute(&state.pool)
    .await?;
    Ok((
        jar.remove(Cookie::build(SESSION_COOKIE).path("/")),
        StatusCode::NO_CONTENT,
    ))
}

pub async fn load_users(pool: &sqlx::SqlitePool) -> ApiResult<Vec<DepotUser>> {
    let users = sqlx::query!(
        r#"SELECT id AS "id!", username, display_name, created_at, disabled_at,
                  can_see_all_games AS "can_see_all_games: bool",
                  receives_alerts AS "receives_alerts: bool", chat_muted_until, discord_name
           FROM users ORDER BY username"#
    )
    .fetch_all(pool)
    .await?;
    let now = now_seconds();
    let day = QuotaPeriod::Day.window_seconds();
    let month = QuotaPeriod::Month.window_seconds();
    // Usage over the key's own window; 30 days for a key without a quota.
    let keys = sqlx::query!(
        r#"SELECT k.id AS "id!", k.user_id, k.label, k.created_at, k.last_seen_at, k.revoked_at,
                  k.can_chat AS "can_chat: bool", k.quota_bytes, k.quota_period,
                  (SELECT COALESCE(SUM(d.bytes), 0) FROM downloads d
                   WHERE d.key_id = k.id
                     AND d.requested_at > ?1 - CASE k.quota_period WHEN 'day' THEN ?2 ELSE ?3 END)
                    AS "used_bytes!: i64"
           FROM client_keys k ORDER BY k.created_at"#,
        now,
        day,
        month
    )
    .fetch_all(pool)
    .await?;
    let grants = sqlx::query!("SELECT user_id, game_id FROM user_games ORDER BY game_id")
        .fetch_all(pool)
        .await?;
    let mut games_by_user: BTreeMap<i64, Vec<String>> = BTreeMap::new();
    for grant in grants {
        games_by_user
            .entry(grant.user_id)
            .or_default()
            .push(grant.game_id);
    }
    let mut keys_by_user: BTreeMap<i64, Vec<ClientKeySummary>> = BTreeMap::new();
    for key in keys {
        keys_by_user
            .entry(key.user_id)
            .or_default()
            .push(ClientKeySummary {
                id: key.id,
                label: key.label,
                created_at: key.created_at,
                last_seen_at: key.last_seen_at,
                revoked_at: key.revoked_at,
                can_chat: key.can_chat,
                quota: crate::quota::from_columns(key.quota_bytes, key.quota_period.as_deref()),
                used_bytes: key.used_bytes,
            });
    }
    Ok(users
        .into_iter()
        .map(|user| DepotUser {
            keys: keys_by_user.remove(&user.id).unwrap_or_default(),
            game_ids: games_by_user.remove(&user.id).unwrap_or_default(),
            can_see_all_games: user.can_see_all_games,
            receives_alerts: user.receives_alerts,
            chat_muted_until: user.chat_muted_until.filter(|until| *until > now_seconds()),
            discord_name: user.discord_name,
            id: user.id,
            username: user.username,
            display_name: user.display_name,
            is_disabled: user.disabled_at.is_some(),
            created_at: user.created_at,
        })
        .collect())
}

async fn find_user(pool: &sqlx::SqlitePool, user_id: i64) -> ApiResult<DepotUser> {
    load_users(pool)
        .await?
        .into_iter()
        .find(|user| user.id == user_id)
        .ok_or(ApiError::NotFound)
}

async fn list_users(
    State(state): State<AppState>,
    _owner: Owner,
) -> ApiResult<Json<Vec<DepotUser>>> {
    Ok(Json(load_users(&state.pool).await?))
}

async fn create_user(
    State(state): State<AppState>,
    _owner: Owner,
    Json(request): Json<CreateUserRequest>,
) -> ApiResult<(StatusCode, Json<DepotUser>)> {
    let username = validate::username(&request.username)?;
    let display_name = validate::name(&request.display_name, "display name")?;
    let now = now_seconds();
    let inserted = sqlx::query!(
        "INSERT INTO users (username, display_name, created_at) VALUES (?, ?, ?) ON CONFLICT (username) DO NOTHING",
        username,
        display_name,
        now
    )
    .execute(&state.pool)
    .await?;
    if inserted.rows_affected() == 0 {
        return Err(ApiError::Conflict(format!(
            "The username {username} is taken."
        )));
    }
    let user = find_user(&state.pool, inserted.last_insert_rowid()).await?;
    Ok((StatusCode::CREATED, Json(user)))
}

async fn update_user(
    State(state): State<AppState>,
    _owner: Owner,
    Path(user_id): Path<i64>,
    Json(request): Json<UpdateUserRequest>,
) -> ApiResult<Json<DepotUser>> {
    find_user(&state.pool, user_id).await?;
    if let Some(display_name) = &request.display_name {
        let display_name = validate::name(display_name, "display name")?;
        sqlx::query!(
            "UPDATE users SET display_name = ? WHERE id = ?",
            display_name,
            user_id
        )
        .execute(&state.pool)
        .await?;
    }
    if let Some(is_disabled) = request.is_disabled {
        let disabled_at = is_disabled.then(now_seconds);
        sqlx::query!(
            "UPDATE users SET disabled_at = ? WHERE id = ?",
            disabled_at,
            user_id
        )
        .execute(&state.pool)
        .await?;
    }
    if let Some(hours) = request.mute_chat_hours {
        if hours > MAX_MUTE_HOURS {
            return Err(ApiError::InvalidInput(format!(
                "Mute for at most {MAX_MUTE_HOURS} hours."
            )));
        }
        let muted_until = (hours > 0).then(|| now_seconds() + i64::from(hours) * SECONDS_PER_HOUR);
        sqlx::query!(
            "UPDATE users SET chat_muted_until = ? WHERE id = ?",
            muted_until,
            user_id
        )
        .execute(&state.pool)
        .await?;
    }
    if let Some(receives_alerts) = request.receives_alerts {
        sqlx::query!(
            "UPDATE users SET receives_alerts = ? WHERE id = ?",
            receives_alerts,
            user_id
        )
        .execute(&state.pool)
        .await?;
    }
    Ok(Json(find_user(&state.pool, user_id).await?))
}

async fn delete_user(
    State(state): State<AppState>,
    _owner: Owner,
    Path(user_id): Path<i64>,
) -> ApiResult<StatusCode> {
    let deleted = sqlx::query!("DELETE FROM users WHERE id = ?", user_id)
        .execute(&state.pool)
        .await?;
    if deleted.rows_affected() == 0 {
        return Err(ApiError::NotFound);
    }
    crate::routes::saves::remove_user_saves(&state, user_id).await;
    crate::routes::screenshots::remove_user_screenshots(&state, user_id).await;
    Ok(StatusCode::NO_CONTENT)
}

const MAX_GRANTS: usize = 10_000;

async fn update_access(
    State(state): State<AppState>,
    _owner: Owner,
    Path(user_id): Path<i64>,
    Json(request): Json<UserAccessRequest>,
) -> ApiResult<Json<DepotUser>> {
    find_user(&state.pool, user_id).await?;
    if request.game_ids.len() > MAX_GRANTS {
        return Err(ApiError::InvalidInput(
            "Too many games in one request.".to_owned(),
        ));
    }
    let mut transaction = state.pool.begin().await?;
    sqlx::query!(
        "UPDATE users SET can_see_all_games = ? WHERE id = ?",
        request.can_see_all_games,
        user_id
    )
    .execute(&mut *transaction)
    .await?;
    sqlx::query!("DELETE FROM user_games WHERE user_id = ?", user_id)
        .execute(&mut *transaction)
        .await?;
    for game_id in &request.game_ids {
        // Unknown ids are ignored rather than stored.
        sqlx::query!(
            "INSERT OR IGNORE INTO user_games (user_id, game_id)
             SELECT DISTINCT ?, family_id FROM games WHERE family_id = ? AND kind = 'game'",
            user_id,
            game_id
        )
        .execute(&mut *transaction)
        .await?;
    }
    transaction.commit().await?;
    crate::live::library_changed(&state);
    Ok(Json(find_user(&state.pool, user_id).await?))
}

/// `patina://depot/link?url=...&key=...[&fingerprint=...]`
pub fn link_url(launcher_url: &str, key: &str, fingerprint: Option<&str>) -> String {
    let mut link = format!(
        "patina://depot/link?url={}&key={}",
        validate::percent_encode(launcher_url),
        validate::percent_encode(key)
    );
    if let Some(fingerprint) = fingerprint {
        link.push_str("&fingerprint=");
        link.push_str(&validate::percent_encode(fingerprint));
    }
    link
}

/// A new client key for `user_id`: its id, the secret shown once, and when.
/// Only the key's hash is stored.
pub(crate) async fn issue_key(
    pool: &sqlx::SqlitePool,
    user_id: i64,
    label: &str,
) -> ApiResult<(i64, String, i64)> {
    let secret = secrets::new_client_key().hyphenated().to_string();
    let key_hash = secrets::sha256_hex(&secret);
    let now = now_seconds();
    let inserted = sqlx::query!(
        "INSERT INTO client_keys (user_id, key_hash, label, created_at) VALUES (?, ?, ?, ?)",
        user_id,
        key_hash,
        label,
        now
    )
    .execute(pool)
    .await?;
    Ok((inserted.last_insert_rowid(), secret, now))
}

async fn create_key(
    State(state): State<AppState>,
    _owner: Owner,
    Path(user_id): Path<i64>,
    Json(request): Json<CreateKeyRequest>,
) -> ApiResult<(StatusCode, Json<CreatedKey>)> {
    let label = validate::name(&request.label, "label")?;
    let user = find_user(&state.pool, user_id).await?;
    if user.is_disabled {
        return Err(ApiError::InvalidInput(
            "Enable this person before adding a key.".to_owned(),
        ));
    }
    let (key_id, secret, now) = issue_key(&state.pool, user_id, &label).await?;
    tracing::info!(user = %user.username, "client key created");
    let link = link_url(
        &state.config.launcher_url(),
        &secret,
        state.certificate_fingerprint.as_deref(),
    );
    Ok((
        StatusCode::CREATED,
        Json(CreatedKey {
            key: ClientKeySummary {
                id: key_id,
                label,
                created_at: now,
                last_seen_at: None,
                revoked_at: None,
                can_chat: true,
                quota: None,
                used_bytes: 0,
            },
            secret,
            link,
        }),
    ))
}

async fn revoke_key(
    State(state): State<AppState>,
    _owner: Owner,
    Path(key_id): Path<i64>,
) -> ApiResult<StatusCode> {
    let now = now_seconds();
    let revoked = sqlx::query!(
        "UPDATE client_keys SET revoked_at = COALESCE(revoked_at, ?) WHERE id = ?",
        now,
        key_id
    )
    .execute(&state.pool)
    .await?;
    if revoked.rows_affected() == 0 {
        return Err(ApiError::NotFound);
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn update_key(
    State(state): State<AppState>,
    _owner: Owner,
    Path(key_id): Path<i64>,
    Json(request): Json<UpdateKeyRequest>,
) -> ApiResult<StatusCode> {
    let updated = sqlx::query!(
        "UPDATE client_keys SET can_chat = ? WHERE id = ?",
        request.can_chat,
        key_id
    )
    .execute(&state.pool)
    .await?;
    if updated.rows_affected() == 0 {
        return Err(ApiError::NotFound);
    }
    Ok(StatusCode::NO_CONTENT)
}

/// Applies at once: the next file request is checked against the new allowance.
async fn set_quota(
    State(state): State<AppState>,
    _owner: Owner,
    Path(key_id): Path<i64>,
    Json(request): Json<KeyQuotaUpdate>,
) -> ApiResult<StatusCode> {
    if request.quota.is_some_and(|quota| !quota.is_valid()) {
        return Err(ApiError::InvalidInput(
            "An allowance is from 1 MiB to 1 PiB.".to_owned(),
        ));
    }
    let bytes = request.quota.map(|quota| quota.bytes);
    let period = request.quota.map(|quota| quota.period.as_str());
    let updated = sqlx::query!(
        "UPDATE client_keys SET quota_bytes = ?, quota_period = ? WHERE id = ?",
        bytes,
        period,
        key_id
    )
    .execute(&state.pool)
    .await?;
    if updated.rows_affected() == 0 {
        return Err(ApiError::NotFound);
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn read_settings(
    State(state): State<AppState>,
    _owner: Owner,
) -> ApiResult<Json<DepotSettings>> {
    let settings = db::load_settings(&state.pool).await?;
    Ok(Json(DepotSettings {
        name: settings.name,
        access_mode: settings.access_mode,
        running_access_mode: state.access_mode,
    }))
}

/// Whether the Depot will have a certificate or a proxy once it restarts.
/// Without one, public mode would send keys to anyone's lookalike.
async fn can_be_public(state: &AppState) -> ApiResult<bool> {
    let saved = store::load(&state.pool, &state.run.vault, store::Stage::Saved).await?;
    let environment = state.run.environment.clone();
    let resolved =
        tokio::task::spawn_blocking(move || settings::resolve(&saved.values, &environment)).await?;
    Ok(resolved.is_ok_and(|resolved| resolved.config.tls != TlsSource::SelfSigned))
}

async fn update_settings(
    State(state): State<AppState>,
    _owner: Owner,
    headers: HeaderMap,
    Json(request): Json<UpdateSettingsRequest>,
) -> ApiResult<Json<DepotSettings>> {
    let _saving = state.run.saving.lock().await;
    if request.access_mode == AccessMode::Public && !can_be_public(&state).await? {
        let locale = super::settings::locale(&headers);
        let message = translate(locale, "setting-error-public", &[]);
        return Err(ApiError::Conflict(message).worded_in(locale));
    }
    let mut settings = db::load_settings(&state.pool).await?;
    settings.name = validate::name(&request.name, "Depot name")?;
    settings.access_mode = request.access_mode;
    db::save_settings(&state.pool, &settings).await?;
    Ok(Json(DepotSettings {
        name: settings.name,
        access_mode: settings.access_mode,
        running_access_mode: state.access_mode,
    }))
}
