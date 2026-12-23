//! Signing in with Discord. Everything here runs before the launcher has a
//! key, so each step is rate-limited per address, and what the browser
//! carries (state, code) is worthless alone: the launcher's verifier is
//! needed to turn a code into a client key.

use std::time::{Duration, Instant};

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{delete, get, post};
use axum::{Extension, Json, Router};
use patina_core::discord::{
    ApproveDiscordRequest, CODE_LIFETIME_SECONDS, DiscordAccessRequest, DiscordAdmin,
    DiscordBotSettings, DiscordBotStatus, DiscordExchange, DiscordKey, DiscordLoginInfo,
    DiscordLoginStatus, LOGIN_LIFETIME_SECONDS, LOGIN_LINK_PREFIX, is_valid_token,
};
use serde::Deserialize;

use crate::access::ClientIp;
use crate::auth::Owner;
use crate::auth::secrets::{is_equal_constant_time, new_session_token, sha256_hex};
use crate::config::DiscordConfig;
use crate::db::now_seconds;
use crate::error::{ApiError, ApiResult};
use crate::i18n::{Locale, translate};
use crate::routes::public_profile::escape;
use crate::routes::settings::locale;
use crate::state::AppState;
use crate::validate;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(8);
const TIMEOUT: Duration = Duration::from_secs(15);
/// Discord names are at most 32 characters; anything longer is cut.
const MAX_DISCORD_NAME: usize = 32;
pub(crate) const CALLBACK_PATH: &str = "/api/v1/auth/discord/callback";

pub fn client_router() -> Router<AppState> {
    Router::new()
        .route("/auth/discord", get(info))
        .route("/auth/discord/start", get(start))
        .route("/auth/discord/callback", get(callback))
        .route("/auth/discord/exchange", post(exchange))
}

pub fn admin_router() -> Router<AppState> {
    Router::new()
        .route("/discord", get(admin_status))
        .route("/discord/bot", get(bot_status).put(update_bot))
        .route("/discord/requests/{id}/approve", post(approve))
        .route("/discord/requests/{id}", delete(decline))
        .route("/users/{id}/discord", delete(unlink))
}

fn redirect_url(state: &AppState) -> String {
    format!("{}{CALLBACK_PATH}", state.config.launcher_url())
}

/// Where the browser goes back to: the launcher, through its link scheme.
fn back_to_launcher(state: &AppState, status: DiscordLoginStatus, code: Option<&str>) -> Redirect {
    let mut link = format!(
        "{LOGIN_LINK_PREFIX}url={}&status={}",
        validate::percent_encode(&state.config.launcher_url()),
        status.as_str()
    );
    if let Some(code) = code {
        link.push_str("&code=");
        link.push_str(code);
    }
    Redirect::to(&link)
}

fn discord(state: &AppState) -> ApiResult<&DiscordConfig> {
    state.config.discord.as_ref().ok_or(ApiError::NotFound)
}

fn limit(state: &AppState, address: std::net::IpAddr) -> ApiResult<()> {
    state
        .discord_limiter
        .check(address, Instant::now())
        .map_err(ApiError::RateLimited)
}

async fn info(State(state): State<AppState>) -> Json<DiscordLoginInfo> {
    Json(DiscordLoginInfo {
        is_available: state.config.discord.is_some(),
    })
}

#[derive(Deserialize)]
struct StartQuery {
    challenge: String,
    label: String,
}

async fn start(
    State(state): State<AppState>,
    Extension(ClientIp(address)): Extension<ClientIp>,
    Query(query): Query<StartQuery>,
) -> ApiResult<Redirect> {
    let config = discord(&state)?;
    limit(&state, address)?;
    // Every start counts, so nobody fills the table from one address.
    state
        .discord_limiter
        .record_failure(address, Instant::now());
    if !is_valid_token(&query.challenge) {
        return Err(ApiError::InvalidInput(
            "The sign-in is not valid.".to_owned(),
        ));
    }
    let label = validate::name(&query.label, "label")?;
    let now = now_seconds();
    let stale = now - LOGIN_LIFETIME_SECONDS;
    sqlx::query!("DELETE FROM discord_logins WHERE created_at < ?", stale)
        .execute(&state.pool)
        .await?;
    let login_state = new_session_token();
    let state_hash = sha256_hex(&login_state);
    sqlx::query!(
        "INSERT INTO discord_logins (state_hash, challenge, label, created_at) VALUES (?, ?, ?, ?)",
        state_hash,
        query.challenge,
        label,
        now
    )
    .execute(&state.pool)
    .await?;
    let url = format!(
        "{}?response_type=code&scope=identify&prompt=none&client_id={}&state={login_state}&redirect_uri={}",
        config.authorize_url,
        config.client_id,
        validate::percent_encode(&redirect_url(&state))
    );
    Ok(Redirect::to(&url))
}

#[derive(Deserialize)]
struct CallbackQuery {
    state: Option<String>,
    code: Option<String>,
    error: Option<String>,
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
}

#[derive(Deserialize)]
struct DiscordUser {
    id: String,
    username: String,
    global_name: Option<String>,
}

fn http() -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent(concat!("Patina-Depot/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .expect("a client with static settings builds")
}

/// Trades Discord's code for the account it signs in. Nothing from Discord
/// reaches the logs but its status.
async fn discord_account(
    state: &AppState,
    config: &DiscordConfig,
    code: &str,
) -> Result<DiscordUser, reqwest::Error> {
    let client = http();
    let redirect = redirect_url(state);
    let token: TokenResponse = client
        .post(format!("{}/oauth2/token", config.api_url))
        .basic_auth(&config.client_id, Some(config.client_secret.expose()))
        .form(&[
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", redirect.as_str()),
        ])
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    client
        .get(format!("{}/users/@me", config.api_url))
        .bearer_auth(&token.access_token)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await
}

fn shown_name(user: &DiscordUser) -> String {
    let name = user
        .global_name
        .as_deref()
        .filter(|name| !name.trim().is_empty())
        .unwrap_or(&user.username);
    name.chars()
        .filter(|character| !character.is_control())
        .take(MAX_DISCORD_NAME)
        .collect()
}

/// For someone who opened the redirect address by hand: what it is for, and
/// how to link a launcher instead.
fn explanation(locale: Locale) -> Response {
    let text = |id: &str| escape(&translate(locale, id, &[]));
    let list = |ids: &[&str]| -> String {
        ids.iter()
            .map(|id| format!("<li>{}</li>", text(id)))
            .collect()
    };
    let title = text("discord-page-title");
    let html = format!(
        "<!DOCTYPE html>\n<html lang=\"{lang}\"><head><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\
         <meta name=\"robots\" content=\"noindex, nofollow\">\
         <title>{title}</title><link rel=\"stylesheet\" href=\"/p/style.css\"></head>\
         <body><main><header><h1>{title}</h1><p class=\"muted\">{purpose}</p></header>\
         <section><h2>{link}</h2><ol>{link_steps}</ol></section>\
         <section><h2>{owner}</h2><p>{owner_help}</p></section></main></body></html>",
        lang = locale.tag(),
        purpose = text("discord-page-purpose"),
        link = text("discord-page-link"),
        link_steps = list(&[
            "discord-page-link-1",
            "discord-page-link-2",
            "discord-page-link-3",
        ]),
        owner = text("discord-page-owner"),
        owner_help = text("discord-page-owner-help"),
    );
    let mut response = Html(html).into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

async fn callback(
    State(state): State<AppState>,
    Extension(ClientIp(address)): Extension<ClientIp>,
    headers: HeaderMap,
    Query(query): Query<CallbackQuery>,
) -> ApiResult<Response> {
    // Discord always sends one of these.
    if query.state.is_none() && query.code.is_none() && query.error.is_none() {
        return Ok(explanation(locale(&headers)));
    }
    signed_in(state, address, query)
        .await
        .map(IntoResponse::into_response)
}

async fn signed_in(
    state: AppState,
    address: std::net::IpAddr,
    query: CallbackQuery,
) -> ApiResult<Redirect> {
    let config = discord(&state)?;
    limit(&state, address)?;
    let Some(login_state) = query.state.filter(|value| is_valid_token(value)) else {
        state
            .discord_limiter
            .record_failure(address, Instant::now());
        return Ok(back_to_launcher(&state, DiscordLoginStatus::Expired, None));
    };
    let state_hash = sha256_hex(&login_state);
    let oldest = now_seconds() - LOGIN_LIFETIME_SECONDS;
    let waiting = sqlx::query_scalar!(
        "SELECT state_hash FROM discord_logins
         WHERE state_hash = ? AND created_at >= ? AND code_hash IS NULL",
        state_hash,
        oldest
    )
    .fetch_optional(&state.pool)
    .await?;
    if waiting.is_none() {
        state
            .discord_limiter
            .record_failure(address, Instant::now());
        return Ok(back_to_launcher(&state, DiscordLoginStatus::Expired, None));
    }
    let forget = || async {
        sqlx::query!(
            "DELETE FROM discord_logins WHERE state_hash = ?",
            state_hash
        )
        .execute(&state.pool)
        .await
    };
    let code = match (query.error, query.code) {
        (None, Some(code)) if !code.is_empty() && code.len() <= 256 => code,
        _ => {
            forget().await?;
            return Ok(back_to_launcher(
                &state,
                DiscordLoginStatus::Cancelled,
                None,
            ));
        }
    };
    let account = match discord_account(&state, config, &code).await {
        Ok(account) if !account.id.is_empty() && account.id.bytes().all(|b| b.is_ascii_digit()) => {
            account
        }
        Ok(_) => {
            tracing::warn!("Discord sent an account without an id");
            forget().await?;
            return Ok(back_to_launcher(&state, DiscordLoginStatus::Failed, None));
        }
        Err(error) => {
            tracing::warn!(status = ?error.status(), "Discord sign-in failed");
            forget().await?;
            return Ok(back_to_launcher(&state, DiscordLoginStatus::Failed, None));
        }
    };
    let name = shown_name(&account);
    let person = sqlx::query!(
        "SELECT id, disabled_at FROM users WHERE discord_id = ?",
        account.id
    )
    .fetch_optional(&state.pool)
    .await?;
    let Some(person) = person else {
        forget().await?;
        let now = now_seconds();
        sqlx::query!(
            "INSERT INTO discord_requests (discord_id, discord_name, created_at) VALUES (?, ?, ?)
             ON CONFLICT (discord_id) DO UPDATE SET discord_name = excluded.discord_name",
            account.id,
            name,
            now
        )
        .execute(&state.pool)
        .await?;
        return Ok(back_to_launcher(&state, DiscordLoginStatus::Pending, None));
    };
    if person.disabled_at.is_some() {
        forget().await?;
        return Ok(back_to_launcher(&state, DiscordLoginStatus::Refused, None));
    }
    sqlx::query!(
        "UPDATE users SET discord_name = ? WHERE id = ?",
        name,
        person.id
    )
    .execute(&state.pool)
    .await?;
    let one_time = new_session_token();
    let code_hash = sha256_hex(&one_time);
    let now = now_seconds();
    sqlx::query!(
        "UPDATE discord_logins SET code_hash = ?, user_id = ?, signed_in_at = ? WHERE state_hash = ?",
        code_hash,
        person.id,
        now,
        state_hash
    )
    .execute(&state.pool)
    .await?;
    Ok(back_to_launcher(
        &state,
        DiscordLoginStatus::SignedIn,
        Some(&one_time),
    ))
}

async fn exchange(
    State(state): State<AppState>,
    Extension(ClientIp(address)): Extension<ClientIp>,
    Json(request): Json<DiscordExchange>,
) -> ApiResult<(StatusCode, Json<DiscordKey>)> {
    discord(&state)?;
    limit(&state, address)?;
    let refuse = || {
        state
            .discord_limiter
            .record_failure(address, Instant::now());
        ApiError::InvalidKey
    };
    if !is_valid_token(&request.code) || !is_valid_token(&request.verifier) {
        return Err(refuse());
    }
    let code_hash = sha256_hex(&request.code);
    // One try per code, right or wrong.
    let login = sqlx::query!(
        r#"DELETE FROM discord_logins WHERE code_hash = ?
           RETURNING challenge, label, user_id AS "user_id!", signed_in_at AS "signed_in_at!""#,
        code_hash
    )
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(refuse)?;
    let is_fresh = now_seconds() - login.signed_in_at <= CODE_LIFETIME_SECONDS;
    if !is_fresh || !is_equal_constant_time(&sha256_hex(&request.verifier), &login.challenge) {
        return Err(refuse());
    }
    let is_enabled = sqlx::query_scalar!(
        r#"SELECT disabled_at IS NULL AS "is_enabled!: bool" FROM users WHERE id = ?"#,
        login.user_id
    )
    .fetch_optional(&state.pool)
    .await?
    .unwrap_or(false);
    if !is_enabled {
        return Err(refuse());
    }
    let (_, key, _) = super::admin::issue_key(&state.pool, login.user_id, &login.label).await?;
    state.discord_limiter.record_success(address);
    tracing::info!(
        user_id = login.user_id,
        "client key created through Discord"
    );
    Ok((StatusCode::CREATED, Json(DiscordKey { key })))
}

async fn admin_status(
    State(state): State<AppState>,
    _owner: Owner,
) -> ApiResult<Json<DiscordAdmin>> {
    let requests = sqlx::query_as!(
        DiscordAccessRequest,
        r#"SELECT id AS "id!", discord_name, created_at FROM discord_requests ORDER BY created_at"#
    )
    .fetch_all(&state.pool)
    .await?;
    let is_configured = state.config.discord.is_some();
    Ok(Json(DiscordAdmin {
        is_configured,
        redirect_url: is_configured.then(|| redirect_url(&state)),
        requests,
    }))
}

async fn bot_status(
    State(state): State<AppState>,
    _owner: Owner,
) -> ApiResult<Json<DiscordBotStatus>> {
    Ok(Json(DiscordBotStatus {
        is_configured: state.config.discord_bot_token.is_some(),
        is_connected: state
            .discord_bot_connected
            .load(std::sync::atomic::Ordering::Relaxed),
        settings: crate::discord_bot::load_settings(&state.pool).await?,
    }))
}

/// Channels and the posting language; the bot reads them before each post.
async fn update_bot(
    State(state): State<AppState>,
    _owner: Owner,
    Json(mut settings): Json<DiscordBotSettings>,
) -> ApiResult<StatusCode> {
    for channel in [
        &mut settings.activity_channel,
        &mut settings.played_together_channel,
        &mut settings.new_games_channel,
        &mut settings.requests_channel,
        &mut settings.recaps_channel,
    ] {
        *channel = channel
            .take()
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty());
    }
    if !settings.is_valid() {
        return Err(ApiError::InvalidInput(
            "A channel is a Discord channel id: digits only.".to_owned(),
        ));
    }
    crate::discord_bot::save_settings(&state.pool, &settings).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn approve(
    State(state): State<AppState>,
    _owner: Owner,
    Path(request_id): Path<i64>,
    Json(approval): Json<ApproveDiscordRequest>,
) -> ApiResult<StatusCode> {
    let request = sqlx::query!(
        "SELECT discord_id, discord_name FROM discord_requests WHERE id = ?",
        request_id
    )
    .fetch_optional(&state.pool)
    .await?
    .ok_or(ApiError::NotFound)?;
    let mut transaction = state.pool.begin().await?;
    let user_id = match (approval.user_id, approval.username) {
        (Some(user_id), None) => {
            let linked = sqlx::query!(
                "UPDATE users SET discord_id = ?, discord_name = ? WHERE id = ? AND discord_id IS NULL",
                request.discord_id,
                request.discord_name,
                user_id
            )
            .execute(&mut *transaction)
            .await?;
            if linked.rows_affected() == 0 {
                return Err(ApiError::Conflict(
                    "That person does not exist or already has a Discord account.".to_owned(),
                ));
            }
            user_id
        }
        (None, Some(username)) => {
            let username = validate::username(&username)?;
            let display_name = validate::name(&request.discord_name, "display name")?;
            let now = now_seconds();
            let inserted = sqlx::query!(
                "INSERT INTO users (username, display_name, created_at, discord_id, discord_name)
                 VALUES (?, ?, ?, ?, ?) ON CONFLICT (username) DO NOTHING",
                username,
                display_name,
                now,
                request.discord_id,
                request.discord_name
            )
            .execute(&mut *transaction)
            .await?;
            if inserted.rows_affected() == 0 {
                return Err(ApiError::Conflict(format!(
                    "The username {username} is taken."
                )));
            }
            inserted.last_insert_rowid()
        }
        _ => {
            return Err(ApiError::InvalidInput(
                "Choose a person or a new username.".to_owned(),
            ));
        }
    };
    sqlx::query!("DELETE FROM discord_requests WHERE id = ?", request_id)
        .execute(&mut *transaction)
        .await?;
    transaction.commit().await?;
    tracing::info!(user_id, "Discord account let in");
    Ok(StatusCode::NO_CONTENT)
}

async fn decline(
    State(state): State<AppState>,
    _owner: Owner,
    Path(request_id): Path<i64>,
) -> ApiResult<StatusCode> {
    let deleted = sqlx::query!("DELETE FROM discord_requests WHERE id = ?", request_id)
        .execute(&state.pool)
        .await?;
    if deleted.rows_affected() == 0 {
        return Err(ApiError::NotFound);
    }
    Ok(StatusCode::NO_CONTENT)
}

/// The person keeps their keys; Discord no longer signs them in.
async fn unlink(
    State(state): State<AppState>,
    _owner: Owner,
    Path(user_id): Path<i64>,
) -> ApiResult<StatusCode> {
    let unlinked = sqlx::query!(
        "UPDATE users SET discord_id = NULL, discord_name = NULL WHERE id = ?",
        user_id
    )
    .execute(&state.pool)
    .await?;
    if unlinked.rows_affected() == 0 {
        return Err(ApiError::NotFound);
    }
    Ok(StatusCode::NO_CONTENT)
}
