//! Posts to the channels the owner chose: sessions, played-together
//! entries, new games and fulfilled requests from the feed, and the Depot's
//! year on 1 January. A channel is seen by people who may not be friends,
//! so a post shows only what the whole community may see: activity of
//! people who opened that section to the community, and games every
//! account on the Depot may download. Nothing is posted twice.

use std::collections::HashMap;
use std::time::Duration;

use patina_core::discord::{BotLanguage, DiscordBotSettings};
use patina_core::recap::DepotRecap;
use poise::serenity_prelude as serenity;
use sqlx::SqlitePool;

use super::text::{escape, fit, playtime, ranked};
use super::{DISCORD_CALL_TIMEOUT, load_settings};
use crate::db::now_seconds;
use crate::error::ApiResult;
use crate::i18n::{Argument, Locale, translate};
use crate::routes::recap::{depot_recap, latest_open_year};
use crate::routes::social::Directory;
use crate::state::AppState;

const POST_INTERVAL: Duration = Duration::from_secs(60);
/// A session is posted once it has not grown for this long.
const SETTLE_SECONDS: i64 = 15 * 60;
const BATCH_SIZE: i64 = 50;
const CURSOR_KEY: &str = "discord_bot_cursor";
const RECAP_KEY: &str = "discord_bot_recap_year";
/// No one is this viewer: what it may see is what the community may see.
const STRANGER: i64 = 0;
const RECAP_LINES: usize = 3;

pub(super) async fn run(state: AppState, http: serenity::Http) {
    loop {
        if let Err(error) = post_once(&state.pool, &http).await {
            tracing::warn!(?error, "Discord bot could not post");
        }
        tokio::time::sleep(POST_INTERVAL).await;
    }
}

fn locale(settings: &DiscordBotSettings) -> Locale {
    match settings.language {
        BotLanguage::En => Locale::En,
        BotLanguage::Fr => Locale::Fr,
    }
}

async fn read_number(pool: &SqlitePool, key: &str) -> ApiResult<Option<i64>> {
    let value = sqlx::query_scalar!("SELECT value FROM settings WHERE key = ?", key)
        .fetch_optional(pool)
        .await?;
    Ok(value.and_then(|value| value.parse().ok()))
}

async fn write_number(pool: &SqlitePool, key: &str, value: i64) -> ApiResult<()> {
    let value = value.to_string();
    sqlx::query!(
        "INSERT INTO settings (key, value) VALUES (?, ?) ON CONFLICT (key) DO UPDATE SET value = excluded.value",
        key,
        value
    )
    .execute(pool)
    .await?;
    Ok(())
}

async fn post_once(pool: &SqlitePool, http: &serenity::Http) -> ApiResult<()> {
    let settings = load_settings(pool).await?;
    let locale = locale(&settings);
    for (channel, message) in pending_feed(pool, &settings, locale).await? {
        send(http, &channel, message).await;
    }
    if let Some(channel) = &settings.recaps_channel
        && let Some(recap) = pending_recap(pool).await?
    {
        send(http, channel, recap_message(locale, &recap)).await;
    }
    Ok(())
}

/// Sends one message, never pinging anyone. A failure is logged and the
/// post skipped: retrying could post twice.
async fn send(http: &serenity::Http, channel: &str, message: String) {
    let Ok(id) = channel.parse::<u64>() else {
        return;
    };
    let builder = serenity::CreateMessage::new()
        .content(fit(message))
        .allowed_mentions(serenity::CreateAllowedMentions::new());
    let sent = tokio::time::timeout(
        DISCORD_CALL_TIMEOUT,
        serenity::ChannelId::new(id).send_message(http, builder),
    )
    .await;
    match sent {
        Ok(Ok(_)) => {}
        Ok(Err(error)) => tracing::warn!(%error, "Discord refused a bot post"),
        Err(_) => tracing::warn!("Discord did not answer a bot post in time"),
    }
}

struct Entry {
    id: i64,
    kind: String,
    user_id: Option<i64>,
    game_key: Option<String>,
    title: Option<String>,
    depot_game_id: Option<String>,
    minutes: i64,
    settled_at: i64,
}

/// Feed entries since the last post, as (channel, message), moving the
/// cursor past them. The first run starts from now, not the whole history.
async fn pending_feed(
    pool: &SqlitePool,
    settings: &DiscordBotSettings,
    locale: Locale,
) -> ApiResult<Vec<(String, String)>> {
    let Some(cursor) = read_number(pool, CURSOR_KEY).await? else {
        let latest =
            sqlx::query_scalar!(r#"SELECT COALESCE(MAX(id), 0) AS "id!: i64" FROM activity"#)
                .fetch_one(pool)
                .await?;
        write_number(pool, CURSOR_KEY, latest).await?;
        return Ok(Vec::new());
    };
    let rows = sqlx::query_as!(
        Entry,
        r#"SELECT id AS "id!: i64", kind, user_id, game_key, game_title AS title, depot_game_id,
                  COALESCE(minutes, 0) AS "minutes!: i64",
                  COALESCE(ended_at, created_at) AS "settled_at!: i64"
           FROM activity WHERE id > ? ORDER BY id LIMIT ?"#,
        cursor,
        BATCH_SIZE
    )
    .fetch_all(pool)
    .await?;
    let now = now_seconds();
    let directory = Directory::load(pool, STRANGER).await?;
    let names = crate::routes::social::names(pool).await?;
    let mut messages = Vec::new();
    let mut last = cursor;
    for entry in rows {
        // Sessions still growing wait; everything after them waits too, so
        // the cursor never skips one.
        let is_growing = matches!(entry.kind.as_str(), "played" | "played_together");
        if is_growing && now - entry.settled_at < SETTLE_SECONDS {
            break;
        }
        last = entry.id;
        if let Some(message) =
            message_for(pool, settings, locale, &directory, &names, &entry).await?
        {
            messages.push(message);
        }
    }
    if last != cursor {
        write_number(pool, CURSOR_KEY, last).await?;
    }
    Ok(messages)
}

/// Whether every active account may download this game family.
async fn is_open_to_everyone(pool: &SqlitePool, family_id: &str) -> ApiResult<bool> {
    let restricted = sqlx::query_scalar!(
        r#"SELECT COUNT(*) AS "count!: i64" FROM users u
           WHERE u.disabled_at IS NULL AND u.can_see_all_games = 0
             AND NOT EXISTS (SELECT 1 FROM user_games g WHERE g.user_id = u.id AND g.game_id = ?)"#,
        family_id
    )
    .fetch_one(pool)
    .await?;
    Ok(restricted == 0)
}

async fn message_for(
    pool: &SqlitePool,
    settings: &DiscordBotSettings,
    locale: Locale,
    directory: &Directory,
    names: &HashMap<i64, String>,
    entry: &Entry,
) -> ApiResult<Option<(String, String)>> {
    let title = escape(entry.title.as_deref().unwrap_or_default());
    let game_key = entry.game_key.as_deref().unwrap_or_default();
    let name_of = |user_id: i64| names.get(&user_id).map(|name| escape(name));
    let message = match entry.kind.as_str() {
        "played" => {
            let (Some(channel), Some(user_id)) = (&settings.activity_channel, entry.user_id) else {
                return Ok(None);
            };
            let privacy = directory.profile(user_id).privacy;
            if !directory.allows(user_id, privacy.activity) || directory.hides(user_id, game_key) {
                return Ok(None);
            }
            let Some(name) = name_of(user_id) else {
                return Ok(None);
            };
            let time = playtime(locale, entry.minutes);
            let text = translate(
                locale,
                "bot-post-played",
                &[
                    ("name", Argument::Text(&name)),
                    ("title", Argument::Text(&title)),
                    ("playtime", Argument::Text(&time)),
                ],
            );
            (channel.clone(), text)
        }
        "played_together" => {
            let Some(channel) = &settings.played_together_channel else {
                return Ok(None);
            };
            let people = sqlx::query_scalar!(
                "SELECT user_id FROM activity_people WHERE activity_id = ? ORDER BY user_id",
                entry.id
            )
            .fetch_all(pool)
            .await?;
            let everyone_shares = people.iter().all(|user_id| {
                let privacy = directory.profile(*user_id).privacy;
                directory.allows(*user_id, privacy.played_together)
                    && !directory.hides(*user_id, game_key)
            });
            let people: Vec<String> = people.into_iter().filter_map(name_of).collect();
            if !everyone_shares || people.len() < 2 {
                return Ok(None);
            }
            let time = playtime(locale, entry.minutes);
            let text = translate(
                locale,
                "bot-post-together",
                &[
                    ("names", Argument::Text(&people.join(", "))),
                    ("title", Argument::Text(&title)),
                    ("playtime", Argument::Text(&time)),
                ],
            );
            (channel.clone(), text)
        }
        "new_game" => {
            let (Some(channel), Some(family_id)) =
                (&settings.new_games_channel, entry.depot_game_id.as_deref())
            else {
                return Ok(None);
            };
            if !is_open_to_everyone(pool, family_id).await? {
                return Ok(None);
            }
            let text = translate(
                locale,
                "bot-post-new-game",
                &[("title", Argument::Text(&title))],
            );
            (channel.clone(), text)
        }
        "request_fulfilled" => {
            let (Some(channel), Some(family_id), Some(user_id)) = (
                &settings.requests_channel,
                entry.depot_game_id.as_deref(),
                entry.user_id,
            ) else {
                return Ok(None);
            };
            let privacy = directory.profile(user_id).privacy;
            if !directory.allows(user_id, privacy.activity)
                || !is_open_to_everyone(pool, family_id).await?
            {
                return Ok(None);
            }
            let Some(name) = name_of(user_id) else {
                return Ok(None);
            };
            let text = translate(
                locale,
                "bot-post-request",
                &[
                    ("name", Argument::Text(&name)),
                    ("title", Argument::Text(&title)),
                ],
            );
            (channel.clone(), text)
        }
        _ => return Ok(None),
    };
    Ok(Some(message))
}

/// Last year's recap, once, from 1 January.
async fn pending_recap(pool: &SqlitePool) -> ApiResult<Option<DepotRecap>> {
    let now = now_seconds();
    let current = i32::try_from(patina_core::dates::civil_from_unix(now).0).unwrap_or(i32::MAX);
    let year = current.saturating_sub(1);
    if latest_open_year(now) < year {
        return Ok(None);
    }
    let posted = read_number(pool, RECAP_KEY).await?;
    if posted.is_some_and(|posted| posted >= i64::from(year)) {
        return Ok(None);
    }
    write_number(pool, RECAP_KEY, i64::from(year)).await?;
    // The first run only marks the year: a new bot does not post old news.
    if posted.is_none() {
        return Ok(None);
    }
    let recap = depot_recap(pool, year).await?;
    Ok((recap.players > 0).then_some(recap))
}

pub(crate) fn recap_message(locale: Locale, recap: &DepotRecap) -> String {
    let year = recap.year.to_string();
    let total = playtime(locale, recap.total_minutes);
    let mut parts = vec![translate(
        locale,
        "bot-recap-heading",
        &[
            ("year", Argument::Text(&year)),
            ("playtime", Argument::Text(&total)),
            ("players", Argument::Number(i64::from(recap.players))),
            ("games", Argument::Number(i64::from(recap.new_games))),
            (
                "requests",
                Argument::Number(i64::from(recap.requests_fulfilled)),
            ),
        ],
    )];
    let games: Vec<String> = recap
        .most_played
        .iter()
        .take(RECAP_LINES)
        .map(|game| {
            format!(
                "{} ({})",
                escape(&game.game.title),
                playtime(locale, game.minutes)
            )
        })
        .collect();
    if !games.is_empty() {
        parts.push(ranked(&translate(locale, "bot-recap-games", &[]), &games));
    }
    let people: Vec<String> = recap
        .most_active
        .iter()
        .take(RECAP_LINES)
        .map(|entry| {
            format!(
                "{} ({})",
                escape(&entry.person.display_name),
                playtime(locale, entry.minutes)
            )
        })
        .collect();
    if !people.is_empty() {
        parts.push(ranked(&translate(locale, "bot-recap-people", &[]), &people));
    }
    let together: Vec<String> = recap
        .played_together
        .iter()
        .take(RECAP_LINES)
        .map(|game| escape(&game.game.title))
        .collect();
    if !together.is_empty() {
        parts.push(ranked(
            &translate(locale, "bot-recap-together", &[]),
            &together,
        ));
    }
    parts.join("\n\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;

    async fn add_user(pool: &SqlitePool, name: &str, can_see_all_games: bool) -> i64 {
        sqlx::query_scalar(
            "INSERT INTO users (username, display_name, can_see_all_games, created_at)
             VALUES (?, ?, ?, 0) RETURNING id",
        )
        .bind(name)
        .bind(name)
        .bind(can_see_all_games)
        .fetch_one(pool)
        .await
        .unwrap()
    }

    /// Opens Sam's activity to the whole community.
    async fn share_activity(pool: &SqlitePool, user_id: i64) {
        sqlx::query(
            "INSERT INTO profiles (user_id, updated_at, activity_visibility) VALUES (?, 0, 'community')
             ON CONFLICT (user_id) DO UPDATE SET activity_visibility = 'community'",
        )
        .bind(user_id)
        .execute(pool)
        .await
        .unwrap();
    }

    async fn played(pool: &SqlitePool, user_id: i64, title: &str, ended_at: i64) {
        sqlx::query(
            "INSERT INTO activity (kind, user_id, game_key, game_title, game_platform, started_at, ended_at, minutes, created_at)
             VALUES ('played', ?, ?, ?, 'pc', ?, ?, 90, ?)",
        )
        .bind(user_id)
        .bind(format!("pc:{}", title.to_lowercase()))
        .bind(title)
        .bind(ended_at - 5400)
        .bind(ended_at)
        .bind(ended_at)
        .execute(pool)
        .await
        .unwrap();
    }

    fn channels() -> DiscordBotSettings {
        DiscordBotSettings {
            activity_channel: Some("111".to_owned()),
            new_games_channel: Some("222".to_owned()),
            ..DiscordBotSettings::default()
        }
    }

    #[tokio::test]
    async fn posts_only_what_the_community_may_see_once() {
        let pool = db::test_pool().await;
        let settings = channels();
        let sam = add_user(&pool, "Sam", true).await;
        let alex = add_user(&pool, "Alex", true).await;
        // The first run starts from now.
        played(&pool, sam, "Old", now_seconds() - 7200).await;
        assert!(
            pending_feed(&pool, &settings, Locale::En)
                .await
                .unwrap()
                .is_empty()
        );

        share_activity(&pool, sam).await;
        let settled = now_seconds() - 2 * SETTLE_SECONDS;
        played(&pool, sam, "Celeste", settled).await;
        played(&pool, alex, "Hades", settled).await;
        let posts = pending_feed(&pool, &settings, Locale::En).await.unwrap();
        assert_eq!(posts.len(), 1, "Alex's activity is for friends");
        assert_eq!(posts[0].0, "111");
        assert!(posts[0].1.contains("Sam") && posts[0].1.contains("Celeste"));
        assert!(
            pending_feed(&pool, &settings, Locale::En)
                .await
                .unwrap()
                .is_empty()
        );

        // A session still growing waits, and so does what follows it.
        played(&pool, sam, "Tunic", now_seconds()).await;
        played(&pool, sam, "Celeste", settled).await;
        assert!(
            pending_feed(&pool, &settings, Locale::En)
                .await
                .unwrap()
                .is_empty()
        );
    }

    #[tokio::test]
    async fn new_games_post_only_when_everyone_may_download_them() {
        let pool = db::test_pool().await;
        let settings = channels();
        pending_feed(&pool, &settings, Locale::En).await.unwrap();
        add_user(&pool, "Sam", true).await;
        let kid = add_user(&pool, "Kid", false).await;
        let new_game = |family: &'static str| {
            let pool = pool.clone();
            async move {
                sqlx::query(
                    "INSERT INTO activity (kind, depot_game_id, game_title, game_platform, created_at)
                     VALUES ('new_game', ?, ?, 'pc', 0)",
                )
                .bind(family)
                .bind(family)
                .execute(&pool)
                .await
                .unwrap();
            }
        };
        new_game("Doom").await;
        assert!(
            pending_feed(&pool, &settings, Locale::En)
                .await
                .unwrap()
                .is_empty()
        );
        sqlx::query("INSERT INTO user_games (user_id, game_id) VALUES (?, 'Celeste')")
            .bind(kid)
            .execute(&pool)
            .await
            .unwrap();
        new_game("Celeste").await;
        let posts = pending_feed(&pool, &settings, Locale::Fr).await.unwrap();
        assert_eq!(posts.len(), 1);
        assert!(posts[0].1.contains("Celeste"));
    }

    #[test]
    fn the_recap_names_its_leaders() {
        let recap = DepotRecap {
            year: 2026,
            total_minutes: 600,
            players: 2,
            most_played: vec![patina_core::recap::RecapGame {
                game: patina_core::social::PresenceGame {
                    game_key: "pc:celeste".to_owned(),
                    title: "Celeste".to_owned(),
                    platform: "pc".to_owned(),
                },
                minutes: 400,
                players: 2,
            }],
            most_active: Vec::new(),
            played_together: Vec::new(),
            new_games: 3,
            requests_fulfilled: 1,
        };
        let message = recap_message(Locale::En, &recap);
        assert!(message.contains("2026"));
        assert!(message.contains("1. Celeste (6 h 40 min)"));
    }
}
