//! Public profile pages: a read-only page a person shares by a secret link,
//! off by default (owner's choice, see `docs/decisions.md`). The link holds
//! 256 random bits; the Depot keeps only its SHA-256, and regenerating it
//! ends the old one. The page shows only sections set to the whole
//! community, never presence, chat or hidden games. It sets no cookies, runs
//! no scripts, and is rate-limited per address. Like every route it sits
//! behind the access-mode check, so it is reachable from outside the home
//! network only on a public Depot.

use std::sync::LazyLock;
use std::time::Instant;

use axum::extract::{Path, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::get;
use axum::{Extension, Json, Router};
use patina_core::dates::civil_from_unix;
use patina_core::social::{PublicLink, PublicLinkStatus, Visibility};

use super::social::{active_user, profile_row, stats};
use crate::access::ClientIp;
use crate::auth::Client;
use crate::auth::secrets::{new_session_token, sha256_hex};
use crate::db::now_seconds;
use crate::error::{ApiError, ApiResult};
use crate::i18n::{Argument, Locale, translate};
use crate::state::AppState;

const PAGE_PREFIX: &str = "/p/";
const TOKEN_HEX_DIGITS: usize = 64;
const MINUTES_PER_HOUR: i64 = 60;
const PAGE_STYLES: &str = include_str!("public_profile.css");
/// The design tokens, whose raw scales the page uses.
const TOKENS: &str = include_str!("../../../../shared/packages/ui/src/tokens.css");

/// The tokens' first `:root` block (the raw scales), then the page's rules.
static STYLESHEET: LazyLock<String> = LazyLock::new(|| {
    let raw_scales = raw_scales(TOKENS).unwrap_or_default();
    format!("{raw_scales}\n{PAGE_STYLES}")
});

fn raw_scales(tokens: &str) -> Option<&str> {
    let start = tokens.find(":root {")?;
    let end = start + tokens[start..].find("\n}")? + 2;
    Some(&tokens[start..end])
}

/// Under `/api/v1`, for the person's own launcher.
pub fn client_router() -> Router<AppState> {
    Router::new().route(
        "/social/public-link",
        get(link_status).put(new_link).delete(turn_off),
    )
}

/// At the Depot's root, without a client key: the token is the access.
pub fn page_router() -> Router<AppState> {
    Router::new()
        .route("/p/style.css", get(stylesheet))
        .route("/p/{token}", get(page))
}

async fn link_status(
    State(state): State<AppState>,
    client: Client,
) -> ApiResult<Json<PublicLinkStatus>> {
    let created_at = sqlx::query_scalar!(
        "SELECT created_at FROM public_links WHERE user_id = ?",
        client.user_id
    )
    .fetch_optional(&state.pool)
    .await?;
    Ok(Json(PublicLinkStatus {
        is_on: created_at.is_some(),
        created_at,
    }))
}

/// Turns the page on, or replaces the link: the old one stops working.
async fn new_link(State(state): State<AppState>, client: Client) -> ApiResult<Json<PublicLink>> {
    let token = new_session_token();
    let token_hash = sha256_hex(&token);
    let now = now_seconds();
    sqlx::query!(
        "INSERT INTO public_links (user_id, token_hash, created_at) VALUES (?, ?, ?)
         ON CONFLICT (user_id) DO UPDATE SET token_hash = excluded.token_hash, created_at = excluded.created_at",
        client.user_id,
        token_hash,
        now
    )
    .execute(&state.pool)
    .await?;
    Ok(Json(PublicLink {
        path: format!("{PAGE_PREFIX}{token}"),
    }))
}

async fn turn_off(State(state): State<AppState>, client: Client) -> ApiResult<StatusCode> {
    sqlx::query!("DELETE FROM public_links WHERE user_id = ?", client.user_id)
        .execute(&state.pool)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn stylesheet() -> Response {
    (
        [
            (header::CONTENT_TYPE, "text/css; charset=utf-8"),
            (header::CACHE_CONTROL, "public, max-age=86400"),
        ],
        STYLESHEET.as_str(),
    )
        .into_response()
}

fn is_token(text: &str) -> bool {
    text.len() == TOKEN_HEX_DIGITS
        && text
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

async fn page(
    State(state): State<AppState>,
    Extension(ClientIp(address)): Extension<ClientIp>,
    Path(token): Path<String>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let now = Instant::now();
    state
        .public_page_limiter
        .check(address, now)
        .map_err(ApiError::RateLimited)?;
    // Every view counts, found or not, so links cannot be guessed quickly.
    state.public_page_limiter.record_failure(address, now);
    if !is_token(&token) {
        return Err(ApiError::NotFound);
    }
    let token_hash = sha256_hex(&token);
    let user_id = sqlx::query_scalar!(
        "SELECT user_id FROM public_links WHERE token_hash = ?",
        token_hash
    )
    .fetch_optional(&state.pool)
    .await?
    .ok_or(ApiError::NotFound)?;
    let user = active_user(&state.pool, user_id).await?;
    let locale = Locale::from_accept_language(
        headers
            .get(header::ACCEPT_LANGUAGE)
            .and_then(|value| value.to_str().ok()),
    );
    let profile = profile_row(&state.pool, user_id).await?;
    let mut sections = Vec::new();
    if profile.privacy.profile == Visibility::Community {
        sections.push(about_section(&profile.status_message, &profile.bio));
    }
    if profile.privacy.stats == Visibility::Community {
        sections.push(stats_section(&state, locale, user_id).await?);
    }
    let name = escape(&user.display_name);
    let (year, month, day) = civil_from_unix(user.created_at);
    let since = translate(
        locale,
        "public-member-since",
        &[(
            "date",
            Argument::Text(&format!("{year}-{month:02}-{day:02}")),
        )],
    );
    let body = if sections.is_empty() {
        format!(
            "<p class=\"muted\">{}</p>",
            escape(&translate(
                locale,
                "public-nothing-shared",
                &[("name", Argument::Text(&user.display_name))]
            ))
        )
    } else {
        sections.concat()
    };
    let title = escape(&translate(
        locale,
        "public-title",
        &[("name", Argument::Text(&user.display_name))],
    ));
    let html = format!(
        "<!DOCTYPE html>\n<html lang=\"{lang}\"><head><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\
         <meta name=\"robots\" content=\"noindex, nofollow\">\
         <title>{title}</title><link rel=\"stylesheet\" href=\"/p/style.css\"></head>\
         <body><main><header><h1>{name}</h1><p class=\"muted\">{since}</p></header>{body}\
         <footer class=\"muted\">{footer}</footer></main></body></html>",
        lang = locale.tag(),
        since = escape(&since),
        footer = escape(&translate(locale, "public-footer", &[])),
    );
    let mut response = Html(html).into_response();
    let response_headers = response.headers_mut();
    response_headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response_headers.insert(
        "x-robots-tag",
        HeaderValue::from_static("noindex, nofollow"),
    );
    Ok(response)
}

fn about_section(status: &str, bio: &str) -> String {
    let mut section = String::from("<section>");
    if !status.is_empty() {
        section.push_str(&format!("<p class=\"status\">{}</p>", escape(status)));
    }
    if !bio.is_empty() {
        section.push_str(&format!("<p class=\"bio\">{}</p>", escape(bio)));
    }
    section.push_str("</section>");
    section
}

async fn stats_section(state: &AppState, locale: Locale, user_id: i64) -> ApiResult<String> {
    let stats = stats(&state.pool, user_id).await?;
    let beaten = sqlx::query_scalar!(
        r#"SELECT COUNT(*) AS "count!: i64" FROM game_progress p
           WHERE p.user_id = ?1 AND p.beaten_at IS NOT NULL
             AND NOT EXISTS (SELECT 1 FROM hidden_games h
                             WHERE h.user_id = ?1 AND h.game_key = p.game_key)"#,
        user_id
    )
    .fetch_one(&state.pool)
    .await?;
    let hours = (stats.total_minutes / MINUTES_PER_HOUR).to_string();
    let mut section = format!(
        "<section><h2>{}</h2><ul class=\"figures\"><li>{}</li><li>{}</li><li>{}</li></ul>",
        escape(&translate(locale, "public-stats", &[])),
        escape(&translate(
            locale,
            "public-playtime",
            &[("hours", Argument::Text(&hours))]
        )),
        escape(&translate(
            locale,
            "public-games-played",
            &[("count", Argument::Number(stats.games_played))]
        )),
        escape(&translate(
            locale,
            "public-games-beaten",
            &[("count", Argument::Number(beaten))]
        )),
    );
    if !stats.recent.is_empty() {
        section.push_str(&format!(
            "<h2>{}</h2><ul class=\"games\">",
            escape(&translate(locale, "public-recent", &[]))
        ));
        for game in &stats.recent {
            let hours = format!("{:.1}", game.minutes as f64 / MINUTES_PER_HOUR as f64);
            section.push_str(&format!(
                "<li><span>{}</span><span class=\"muted\">{}</span></li>",
                escape(&game.title),
                escape(&translate(
                    locale,
                    "public-recent-hours",
                    &[("hours", Argument::Text(&hours))]
                )),
            ));
        }
        section.push_str("</ul>");
    }
    section.push_str("</section>");
    Ok(section)
}

/// Escapes text for HTML content and quoted attributes.
pub(crate) fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            _ => escaped.push(character),
        }
    }
    escaped
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stylesheet_carries_the_raw_scales() {
        let block = raw_scales(TOKENS).unwrap();
        assert!(block.starts_with(":root {") && block.ends_with('}'));
        assert!(block.contains("--navy-950"));
        assert!(!block.contains("@theme"));
    }

    #[test]
    fn escapes_markup() {
        assert_eq!(
            escape("<script>alert('x')</script> & \"y\""),
            "&lt;script&gt;alert(&#39;x&#39;)&lt;/script&gt; &amp; &quot;y&quot;"
        );
    }

    #[test]
    fn tokens_are_64_lowercase_hex_digits() {
        assert!(is_token(&"a1".repeat(32)));
        assert!(!is_token(&"A1".repeat(32)));
        assert!(!is_token("../etc/passwd"));
        assert!(!is_token(&"a".repeat(63)));
    }
}
