//! Slash commands. Every reply is ephemeral, seen only by the person who
//! asked, and shows only what that person may see on the Depot. Someone
//! whose Discord account the owner has not linked gets only a hint.

use patina_core::platform::{PLATFORMS, Platform};
use patina_core::recap::RECAP_LIST_SIZE;
use patina_core::requests::{CreateRequest, RequestKind};
use poise::serenity_prelude as serenity;

use super::text::{escape, playtime, ranked};
use super::{Context, Data, Error};
use crate::db::now_seconds;
use crate::error::ApiError;
use crate::i18n::{Argument, Locale, translate};
use crate::routes::recap::{depot_recap, latest_open_year};
use crate::routes::social::{Directory, active_user, profile_row, stats};

const MAX_LISTED: usize = 10;
const MAX_TITLE_CHARACTERS: usize = 200;
const MAX_AUTOCOMPLETE_CHOICES: usize = 25;

pub(super) fn all() -> Vec<poise::Command<Data, Error>> {
    vec![request(), status(), recap(), whoplays(), profile()]
}

fn locale(context: Context<'_>) -> Locale {
    Locale::from_accept_language(context.locale())
}

async fn reply(context: Context<'_>, text: String) -> Result<(), Error> {
    context
        .send(
            poise::CreateReply::default()
                .content(super::text::fit(text))
                .ephemeral(true)
                .allowed_mentions(serenity::CreateAllowedMentions::new()),
        )
        .await?;
    Ok(())
}

/// The Depot account linked to a Discord user, if it is active.
async fn account(data: &Data, discord_id: serenity::UserId) -> Result<Option<i64>, Error> {
    let discord_id = discord_id.get().to_string();
    Ok(sqlx::query_scalar!(
        "SELECT id FROM users WHERE discord_id = ? AND disabled_at IS NULL",
        discord_id
    )
    .fetch_optional(&data.state.pool)
    .await?)
}

/// The caller's account, or `None` after telling them to link one.
async fn caller(context: Context<'_>) -> Result<Option<i64>, Error> {
    let user_id = account(context.data(), context.author().id).await?;
    if user_id.is_none() {
        reply(context, translate(locale(context), "bot-not-linked", &[])).await?;
    }
    Ok(user_id)
}

/// Errors reach the person as a short sentence; details stay in the log.
pub(super) async fn on_error(error: poise::FrameworkError<'_, Data, Error>) {
    match error {
        poise::FrameworkError::Command { error, ctx, .. } => {
            tracing::warn!(%error, command = %ctx.command().name, "Discord command failed");
            let text = translate(locale(ctx), "bot-failed", &[]);
            if let Err(error) = reply(ctx, text).await {
                tracing::warn!(%error, "Discord command error could not be told");
            }
        }
        other => {
            if let Err(error) = poise::builtins::on_error(other).await {
                tracing::warn!(%error, "Discord bot error could not be handled");
            }
        }
    }
}

async fn platform_choices(
    _context: Context<'_>,
    partial: &str,
) -> serenity::CreateAutocompleteResponse {
    let partial = partial.to_lowercase();
    let choices = PLATFORMS
        .iter()
        .filter(|info| {
            info.name.to_lowercase().contains(&partial) || info.folder.contains(&partial)
        })
        .take(MAX_AUTOCOMPLETE_CHOICES)
        .map(|info| serenity::AutocompleteChoice::new(info.name, info.folder))
        .collect();
    serenity::CreateAutocompleteResponse::new().set_choices(choices)
}

/// Ask the Depot's owner for a game.
#[poise::command(
    slash_command,
    description_localized("fr", "Demander un jeu au propriétaire du Depot")
)]
async fn request(
    context: Context<'_>,
    #[description = "The game's title"]
    #[description_localized("fr", "Le titre du jeu")]
    game: String,
    #[description = "Its platform, PC when empty"]
    #[description_localized("fr", "Sa plateforme, PC si vide")]
    #[autocomplete = "platform_choices"]
    platform: Option<String>,
) -> Result<(), Error> {
    let Some(user_id) = caller(context).await? else {
        return Ok(());
    };
    let locale = locale(context);
    let title = game.trim();
    let platform = match platform.as_deref() {
        None => Some(Platform::Pc),
        Some(folder) => Platform::from_folder(folder),
    };
    let (Some(platform), false) = (
        platform,
        title.is_empty() || title.chars().count() > MAX_TITLE_CHARACTERS,
    ) else {
        return reply(context, translate(locale, "bot-request-invalid", &[])).await;
    };
    let new = CreateRequest {
        kind: RequestKind::Game,
        title: title.to_owned(),
        platform,
        catalog_key: None,
        system_kind: None,
        note: None,
    };
    let state = &context.data().state;
    let id = match crate::requests::create(&state.pool, user_id, &new).await {
        Ok(id) => id,
        Err(ApiError::InvalidInput(_)) => {
            return reply(context, translate(locale, "bot-request-invalid", &[])).await;
        }
        Err(ApiError::Conflict(_) | ApiError::QuotaReached) => {
            return reply(context, translate(locale, "bot-request-refused", &[])).await;
        }
        Err(error) => return Err(error.into()),
    };
    crate::live::request_changed(state, id).await;
    let id = id.to_string();
    let text = translate(
        locale,
        "bot-request-sent",
        &[
            ("title", Argument::Text(&escape(title))),
            ("id", Argument::Text(&id)),
        ],
    );
    reply(context, text).await
}

/// See where your requests stand.
#[poise::command(
    slash_command,
    description_localized("fr", "Voir où en sont vos demandes")
)]
async fn status(
    context: Context<'_>,
    #[description = "A request number, or all your requests when empty"]
    #[description_localized("fr", "Un numéro de demande, ou toutes vos demandes si vide")]
    request: Option<i64>,
) -> Result<(), Error> {
    let Some(user_id) = caller(context).await? else {
        return Ok(());
    };
    let locale = locale(context);
    // Only requests this person follows: anyone else's are not theirs to see.
    let followed = crate::requests::for_user(&context.data().state.pool, user_id).await?;
    let shown: Vec<String> = followed
        .iter()
        .filter(|entry| request.is_none_or(|id| entry.id == id))
        .take(MAX_LISTED)
        .map(|entry| {
            let status = translate(
                locale,
                &format!("bot-status-{}", entry.status.as_text()),
                &[],
            );
            format!("#{} {}: {status}", entry.id, escape(&entry.title))
        })
        .collect();
    if shown.is_empty() {
        return reply(context, translate(locale, "bot-status-none", &[])).await;
    }
    reply(context, shown.join("\n")).await
}

/// The Depot's year, or someone's year when they let you see their stats.
#[poise::command(
    slash_command,
    description_localized(
        "fr",
        "L'année du Depot, ou celle d'une personne qui vous montre ses statistiques"
    )
)]
async fn recap(
    context: Context<'_>,
    #[description = "Someone on the Depot"]
    #[description_localized("fr", "Une personne du Depot")]
    user: Option<serenity::User>,
) -> Result<(), Error> {
    let Some(viewer) = caller(context).await? else {
        return Ok(());
    };
    let locale = locale(context);
    let pool = &context.data().state.pool;
    let year = latest_open_year(now_seconds());
    let Some(user) = user else {
        let recap = depot_recap(pool, year).await?;
        return reply(context, super::posts::recap_message(locale, &recap)).await;
    };
    let Some(target) = visible_stats_owner(context, viewer, &user).await? else {
        return Ok(());
    };
    let (start, end) = patina_core::recap::year_bounds(year);
    let rows = sqlx::query!(
        r#"SELECT MAX(game_title) AS "title!: String",
                  SUM(MIN(ended_at, ?3) - MAX(started_at, ?2)) AS "seconds!: i64"
           FROM play_sessions s
           WHERE user_id = ?1 AND ended_at > ?2 AND started_at < ?3
             AND NOT EXISTS (SELECT 1 FROM hidden_games h
                             WHERE h.user_id = ?1 AND h.game_key = s.game_key)
           GROUP BY game_key ORDER BY 2 DESC"#,
        target,
        start,
        end
    )
    .fetch_all(pool)
    .await?;
    let total: i64 = rows.iter().map(|row| row.seconds).sum::<i64>() / 60;
    let year_text = year.to_string();
    let name = escape(&active_user(pool, target).await?.display_name);
    let mut text = translate(
        locale,
        "bot-person-year",
        &[
            ("name", Argument::Text(&name)),
            ("year", Argument::Text(&year_text)),
            ("playtime", Argument::Text(&playtime(locale, total))),
            (
                "count",
                Argument::Number(i64::try_from(rows.len()).unwrap_or(i64::MAX)),
            ),
        ],
    );
    let games: Vec<String> = rows
        .iter()
        .take(RECAP_LIST_SIZE)
        .map(|row| {
            format!(
                "{} ({})",
                escape(&row.title),
                playtime(locale, row.seconds / 60)
            )
        })
        .collect();
    if !games.is_empty() {
        text.push_str("\n\n");
        text.push_str(&ranked(&translate(locale, "bot-recap-games", &[]), &games));
    }
    reply(context, text).await
}

/// The Depot account of `user` when the viewer may see its stats; tells the
/// viewer otherwise.
async fn visible_stats_owner(
    context: Context<'_>,
    viewer: i64,
    user: &serenity::User,
) -> Result<Option<i64>, Error> {
    let locale = locale(context);
    let pool = &context.data().state.pool;
    let Some(target) = account(context.data(), user.id).await? else {
        reply(context, translate(locale, "bot-person-unknown", &[])).await?;
        return Ok(None);
    };
    let directory = Directory::load(pool, viewer).await?;
    let privacy = directory.profile(target).privacy;
    if !directory.allows(target, privacy.stats) {
        reply(context, translate(locale, "bot-person-private", &[])).await?;
        return Ok(None);
    }
    Ok(Some(target))
}

/// Who on the Depot plays a game.
#[poise::command(
    slash_command,
    description_localized("fr", "Qui joue à un jeu sur le Depot")
)]
async fn whoplays(
    context: Context<'_>,
    #[description = "The game's title"]
    #[description_localized("fr", "Le titre du jeu")]
    game: String,
) -> Result<(), Error> {
    let Some(viewer) = caller(context).await? else {
        return Ok(());
    };
    let locale = locale(context);
    let pool = &context.data().state.pool;
    let title = game.trim().to_lowercase();
    if title.is_empty() || title.chars().count() > MAX_TITLE_CHARACTERS {
        return reply(context, translate(locale, "bot-request-invalid", &[])).await;
    }
    let rows = sqlx::query!(
        r#"SELECT user_id AS "user_id!: i64", game_key AS "game_key!: String",
                  MAX(game_title) AS "title!: String",
                  SUM(ended_at - started_at) AS "seconds!: i64"
           FROM play_sessions
           WHERE instr(lower(game_title), ?) > 0
           GROUP BY user_id, game_key ORDER BY 4 DESC"#,
        title
    )
    .fetch_all(pool)
    .await?;
    let directory = Directory::load(pool, viewer).await?;
    let names = crate::routes::social::names(pool).await?;
    let lines: Vec<String> = rows
        .iter()
        .filter(|row| {
            let privacy = directory.profile(row.user_id).privacy;
            directory.allows(row.user_id, privacy.stats)
                && !directory.hides(row.user_id, &row.game_key)
        })
        .filter_map(|row| {
            let name = names.get(&row.user_id)?;
            Some(format!(
                "{}, {} ({})",
                escape(name),
                escape(&row.title),
                playtime(locale, row.seconds / 60)
            ))
        })
        .take(MAX_LISTED)
        .collect();
    if lines.is_empty() {
        return reply(context, translate(locale, "bot-whoplays-none", &[])).await;
    }
    let heading = translate(locale, "bot-whoplays", &[]);
    reply(context, ranked(&heading, &lines)).await
}

/// A Depot profile, with what you may see of it.
#[poise::command(
    slash_command,
    description_localized("fr", "Un profil du Depot, avec ce que vous pouvez en voir")
)]
async fn profile(
    context: Context<'_>,
    #[description = "Someone on the Depot, you when empty"]
    #[description_localized("fr", "Une personne du Depot, vous si vide")]
    user: Option<serenity::User>,
) -> Result<(), Error> {
    let Some(viewer) = caller(context).await? else {
        return Ok(());
    };
    let locale = locale(context);
    let pool = &context.data().state.pool;
    let target = match &user {
        None => viewer,
        Some(user) => match account(context.data(), user.id).await? {
            Some(target) => target,
            None => return reply(context, translate(locale, "bot-person-unknown", &[])).await,
        },
    };
    let person = active_user(pool, target).await?;
    let directory = Directory::load(pool, viewer).await?;
    let row = profile_row(pool, target).await?;
    let mut lines = vec![format!("**{}**", escape(&person.display_name))];
    if directory.allows(target, row.privacy.profile) {
        if !row.status_message.is_empty() {
            lines.push(escape(&row.status_message));
        }
        if !row.bio.is_empty() {
            lines.push(escape(&row.bio));
        }
    }
    if directory.allows(target, row.privacy.stats) {
        let stats = stats(pool, target).await?;
        lines.push(translate(
            locale,
            "bot-profile-stats",
            &[
                (
                    "playtime",
                    Argument::Text(&playtime(locale, stats.total_minutes)),
                ),
                ("count", Argument::Number(stats.games_played)),
            ],
        ));
        let recent: Vec<String> = stats
            .recent
            .iter()
            .take(RECAP_LIST_SIZE)
            .map(|game| escape(&game.title))
            .collect();
        if !recent.is_empty() {
            lines.push(ranked(
                &translate(locale, "bot-profile-recent", &[]),
                &recent,
            ));
        }
    }
    if lines.len() == 1 {
        lines.push(translate(locale, "bot-person-private", &[]));
    }
    reply(context, lines.join("\n")).await
}
