//! The Discord bot, inside the Depot (owner's choice, `docs/decisions.md`).
//! It runs only when a bot token is configured. Slash commands answer only
//! people whose Discord account the owner linked, and only to them
//! (ephemeral replies), with what that person may see on the Depot. Channel
//! posts (see `posts`) show only what the whole community may see.
//!
//! serenity uses its native-tls backend (system OpenSSL): its rustls
//! backend pins rustls 0.22, which has open advisories.

mod commands;
mod posts;
mod text;

use std::sync::atomic::Ordering;
use std::time::Duration;

use patina_core::discord::DiscordBotSettings;
use poise::serenity_prelude as serenity;
use sqlx::SqlitePool;

use crate::state::AppState;

const SETTINGS_KEY: &str = "discord_bot";
/// Waits between reconnection attempts, doubling up to the maximum.
const FIRST_RETRY_DELAY: Duration = Duration::from_secs(30);
const MAX_RETRY_DELAY: Duration = Duration::from_secs(30 * 60);
/// Every call to Discord outside the gateway gives up after this.
pub(crate) const DISCORD_CALL_TIMEOUT: Duration = Duration::from_secs(15);

/// For the bot to leave Discord when the Depot restarts.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(10);

pub(crate) type Error = Box<dyn std::error::Error + Send + Sync>;
pub(crate) type Context<'a> = poise::Context<'a, Data, Error>;

pub(crate) struct Data {
    state: AppState,
}

/// Starts the bot and its poster when a token is configured.
pub fn start(state: &AppState) {
    let Some(token) = state.config.discord_bot_token.as_ref() else {
        return;
    };
    let token = token.expose().to_owned();
    // Ends by itself: its connections run apart and must be told to close.
    state
        .run
        .spawn_until_done(run(state.clone(), token.clone()));
    state
        .run
        .spawn(posts::run(state.clone(), serenity::Http::new(&token)));
}

async fn run(state: AppState, token: String) {
    let mut delay = FIRST_RETRY_DELAY;
    loop {
        match connect(&state, &token).await {
            Ok(()) => tracing::info!("Discord bot stopped"),
            Err(error) => tracing::warn!(%error, "Discord bot could not connect"),
        }
        state.discord_bot_connected.store(false, Ordering::Relaxed);
        tokio::select! {
            () = tokio::time::sleep(delay) => {}
            () = state.run.stopped() => return,
        }
        delay = (delay * 2).min(MAX_RETRY_DELAY);
    }
}

async fn connect(state: &AppState, token: &str) -> Result<(), serenity::Error> {
    let setup_state = state.clone();
    let framework = poise::Framework::builder()
        .options(poise::FrameworkOptions {
            commands: commands::all(),
            on_error: |error| Box::pin(commands::on_error(error)),
            ..Default::default()
        })
        .setup(move |context, _ready, framework| {
            Box::pin(async move {
                poise::builtins::register_globally(context, &framework.options().commands).await?;
                setup_state
                    .discord_bot_connected
                    .store(true, Ordering::Relaxed);
                tracing::info!("Discord bot signed in");
                Ok(Data { state: setup_state })
            })
        })
        .build();
    // Slash commands need no privileged intent and no message content.
    let mut client = tokio::select! {
        client = serenity::ClientBuilder::new(token, serenity::GatewayIntents::GUILDS)
            .framework(framework) => client?,
        () = state.run.stopped() => return Ok(()),
    };
    let shards = client.shard_manager.clone();
    let mut connection = std::pin::pin!(client.start());
    tokio::select! {
        ended = &mut connection => ended,
        // Two bots with one token would answer everything twice.
        () = state.run.stopped() => {
            let closed = tokio::time::timeout(CLOSE_TIMEOUT, async {
                shards.shutdown_all().await;
                connection.await
            })
            .await;
            if closed.is_err() {
                tracing::warn!("the Discord bot did not close in time");
            }
            Ok(())
        }
    }
}

pub(crate) async fn load_settings(pool: &SqlitePool) -> Result<DiscordBotSettings, sqlx::Error> {
    let value = sqlx::query_scalar!("SELECT value FROM settings WHERE key = ?", SETTINGS_KEY)
        .fetch_optional(pool)
        .await?;
    Ok(value
        .and_then(|json| {
            serde_json::from_str(&json)
                .map_err(|error| tracing::warn!(%error, "Discord bot settings reset"))
                .ok()
        })
        .unwrap_or_default())
}

pub(crate) async fn save_settings(
    pool: &SqlitePool,
    settings: &DiscordBotSettings,
) -> Result<(), sqlx::Error> {
    let json = serde_json::to_string(settings).expect("settings always serialize");
    sqlx::query!(
        "INSERT INTO settings (key, value) VALUES (?, ?) ON CONFLICT (key) DO UPDATE SET value = excluded.value",
        SETTINGS_KEY,
        json
    )
    .execute(pool)
    .await?;
    Ok(())
}
