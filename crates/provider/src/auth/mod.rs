//! Who is asking: a client key (launchers) or the owner's session (admin UI).

pub mod limiter;
pub mod password;
pub mod secrets;

use std::time::Instant;

use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use axum::http::{Method, header};
use axum_extra::extract::CookieJar;
use sqlx::SqlitePool;

use crate::access::ClientIp;
use crate::db::now_seconds;
use crate::error::ApiError;
use crate::state::AppState;

pub const SESSION_COOKIE: &str = "patina_admin";
pub const CSRF_HEADER: &str = "x-csrf-token";
/// A session unused this long is signed out.
pub const SESSION_IDLE_SECONDS: i64 = 12 * 60 * 60;
/// `last_seen_at` is written at most this often, to spare the database.
const LAST_SEEN_RESOLUTION_SECONDS: i64 = 60;

fn client_ip(parts: &Parts) -> Result<ClientIp, ApiError> {
    // Set by `access::enforce` on every route; a missing value is a wiring bug.
    parts.extensions.get::<ClientIp>().copied().ok_or_else(|| {
        tracing::error!("request reached a handler without a client address");
        ApiError::Internal
    })
}

/// A launcher authenticated by its client key.
#[derive(Debug, Clone)]
pub struct Client {
    pub user_id: i64,
    pub key_id: i64,
    pub username: String,
    pub display_name: String,
}

impl FromRequestParts<AppState> for Client {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        let ClientIp(address) = client_ip(parts)?;
        let now = Instant::now();
        state
            .key_limiter
            .check(address, now)
            .map_err(ApiError::RateLimited)?;

        let key = parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.strip_prefix("Bearer "))
            .and_then(|token| secrets::parse_client_key(token.trim()));
        let Some(key) = key else {
            state.key_limiter.record_failure(address, now);
            return Err(ApiError::InvalidKey);
        };
        let key_hash = secrets::sha256_hex(&key.hyphenated().to_string());
        let row = sqlx::query!(
            r#"SELECT k.id AS "key_id!", k.last_seen_at, u.id AS "user_id!", u.username, u.display_name
               FROM client_keys k JOIN users u ON u.id = k.user_id
               WHERE k.key_hash = ? AND k.revoked_at IS NULL AND u.disabled_at IS NULL"#,
            key_hash
        )
        .fetch_optional(&state.pool)
        .await?;
        let Some(row) = row else {
            state.key_limiter.record_failure(address, now);
            return Err(ApiError::InvalidKey);
        };
        state.key_limiter.record_success(address);

        let seconds = now_seconds();
        if row
            .last_seen_at
            .is_none_or(|seen| seconds - seen >= LAST_SEEN_RESOLUTION_SECONDS)
        {
            sqlx::query!(
                "UPDATE client_keys SET last_seen_at = ? WHERE id = ?",
                seconds,
                row.key_id
            )
            .execute(&state.pool)
            .await?;
        }
        Ok(Self {
            user_id: row.user_id,
            key_id: row.key_id,
            username: row.username,
            display_name: row.display_name,
        })
    }
}

/// The owner, signed in to the admin UI. Requests that change anything must
/// carry the session's CSRF token.
#[derive(Debug, Clone)]
pub struct Owner {
    pub username: String,
    pub csrf_token: String,
    pub token_hash: String,
}

fn is_safe_method(method: &Method) -> bool {
    matches!(*method, Method::GET | Method::HEAD | Method::OPTIONS)
}

impl FromRequestParts<AppState> for Owner {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        let jar = CookieJar::from_headers(&parts.headers);
        let token = jar
            .get(SESSION_COOKIE)
            .map(|cookie| cookie.value().to_owned())
            .ok_or(ApiError::NotSignedIn)?;
        let token_hash = secrets::sha256_hex(&token);
        let now = now_seconds();
        let oldest = now - SESSION_IDLE_SECONDS;
        let session = sqlx::query!(
            r#"SELECT s.csrf_token, s.last_seen_at, o.username
               FROM admin_sessions s, owner o
               WHERE s.token_hash = ? AND s.last_seen_at > ?"#,
            token_hash,
            oldest
        )
        .fetch_optional(&state.pool)
        .await?
        .ok_or(ApiError::NotSignedIn)?;

        if !is_safe_method(&parts.method) {
            let sent = parts
                .headers
                .get(CSRF_HEADER)
                .and_then(|value| value.to_str().ok())
                .unwrap_or_default();
            if !secrets::is_equal_constant_time(sent, &session.csrf_token) {
                return Err(ApiError::Csrf);
            }
        }
        if now - session.last_seen_at >= LAST_SEEN_RESOLUTION_SECONDS {
            sqlx::query!(
                "UPDATE admin_sessions SET last_seen_at = ? WHERE token_hash = ?",
                now,
                token_hash
            )
            .execute(&state.pool)
            .await?;
        }
        state.run.owner_was_here();
        Ok(Self {
            username: session.username,
            csrf_token: session.csrf_token,
            token_hash,
        })
    }
}

/// Creates a session after a correct password. Returns the cookie token and
/// the CSRF token.
pub async fn start_session(pool: &SqlitePool) -> Result<(String, String), ApiError> {
    let token = secrets::new_session_token();
    let csrf = secrets::new_csrf_token();
    let token_hash = secrets::sha256_hex(&token);
    let now = now_seconds();
    let oldest = now - SESSION_IDLE_SECONDS;
    sqlx::query!("DELETE FROM admin_sessions WHERE last_seen_at <= ?", oldest)
        .execute(pool)
        .await?;
    sqlx::query!(
        "INSERT INTO admin_sessions (token_hash, csrf_token, created_at, last_seen_at) VALUES (?, ?, ?, ?)",
        token_hash,
        csrf,
        now,
        now
    )
    .execute(pool)
    .await?;
    Ok((token, csrf))
}

/// Checks the owner's credentials, with the sign-in limiter.
pub async fn check_owner_password(
    state: &AppState,
    address: std::net::IpAddr,
    username: &str,
    password: String,
) -> Result<String, ApiError> {
    let now = Instant::now();
    state
        .owner_limiter
        .check(address, now)
        .map_err(ApiError::RateLimited)?;
    let owner = sqlx::query!("SELECT username, password_hash FROM owner WHERE id = 1")
        .fetch_optional(&state.pool)
        .await?;
    let Some(owner) = owner else {
        return Err(ApiError::NoOwner);
    };
    let is_username_right = owner.username.eq_ignore_ascii_case(username.trim());
    let stored = owner.password_hash;
    let is_correct = tokio::task::spawn_blocking(move || {
        if is_username_right {
            password::is_password_correct(&password, &stored)
        } else {
            password::spend_verification_time(&password);
            false
        }
    })
    .await?;
    if !is_correct {
        state.owner_limiter.record_failure(address, now);
        tracing::info!(%address, "failed owner sign-in");
        return Err(ApiError::WrongPassword);
    }
    state.owner_limiter.record_success(address);
    state.run.owner_was_here();
    Ok(owner.username)
}

/// Creates or replaces the owner account and signs out every session.
pub async fn set_owner(
    pool: &SqlitePool,
    username: &str,
    password_hash: &str,
) -> Result<(), sqlx::Error> {
    let now = now_seconds();
    let mut transaction = pool.begin().await?;
    sqlx::query!(
        "INSERT INTO owner (id, username, password_hash, updated_at) VALUES (1, ?, ?, ?)
         ON CONFLICT (id) DO UPDATE SET username = excluded.username,
             password_hash = excluded.password_hash, updated_at = excluded.updated_at",
        username,
        password_hash,
        now
    )
    .execute(&mut *transaction)
    .await?;
    sqlx::query!("DELETE FROM admin_sessions")
        .execute(&mut *transaction)
        .await?;
    transaction.commit().await
}
