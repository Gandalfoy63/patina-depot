//! Patina Depot entry point.
//!
//! `patina-depot` serves. `patina-depot owner set <username>` creates or
//! resets the owner account, reading the password from standard input.
//! `patina-depot settings reset` is the way back from a setting that keeps
//! the owner out of the admin page.

mod access;
mod acquire;
mod announce;
#[cfg(test)]
mod api_tests;
mod art;
mod auth;
mod backup;
mod config;
mod contents;
mod db;
mod diagnostics;
mod discord_bot;
mod disks;
mod error;
mod health;
mod i18n;
mod imports;
mod intake;
mod itad;
mod library;
mod live;
mod logs;
mod metadata;
mod proxies;
mod quota;
mod recognise;
mod redact;
mod redirects;
mod release_name;
mod requests;
mod routes;
mod runtime;
mod screenscraper;
mod server;
mod service_tests;
mod settings;
#[cfg(test)]
mod settings_tests;
mod sources;
mod state;
mod title_list;
mod tls;
mod validate;

use std::io::BufRead;
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{Context, bail};

use crate::config::Config;
use crate::logs::Logs;
use crate::settings::{catalogue, store};

const USAGE: &str = "usage: patina-depot                        serve the Depot
       patina-depot owner set <username>     create or reset the owner account;
                                             the password is read from standard input
       patina-depot backup now               back up now to the backup folder
       patina-depot backup restore <folder>  replace the database and certificate with
                                             a backup's; stop the Depot first
       patina-depot settings reset [name]    forget one setting saved in the admin page, such
                                             as trusted_proxy or access_mode, or all of them;
                                             restart the Depot afterwards";

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    match arguments.as_slice() {
        [] => {
            let logs = Arc::new(Logs::default());
            // The settings may name another level once they are read.
            logs.install(config::DEFAULT_LOG_FILTER);
            server::run(server::Options {
                environment: settings::process_environment(),
                logs,
                shutdown: server::shutdown_on_signal(),
                patience: server::OWNER_PATIENCE,
                started: None,
            })
            .await
        }
        ["owner", "set", username] => set_owner(username).await,
        ["backup", "now"] => backup_now().await,
        ["backup", "restore", folder] => restore_backup(folder).await,
        ["settings", "reset"] => reset_settings(None).await,
        ["settings", "reset", name] => reset_settings(Some(name)).await,
        ["--help" | "-h" | "help"] => {
            println!("{USAGE}");
            Ok(())
        }
        _ => bail!("{USAGE}"),
    }
}

/// The one variable these commands need: they must work when everything else
/// is wrong.
fn data_dir() -> anyhow::Result<PathBuf> {
    Ok(config::read_data_dir(|name| std::env::var(name))?)
}

/// The configuration the Depot would start with, saved settings included.
async fn load_config(data_dir: &std::path::Path) -> anyhow::Result<(sqlx::SqlitePool, Config)> {
    let environment = settings::process_environment();
    let pool = db::open(data_dir)
        .await
        .context("could not open the database")?;
    let key_file = environment(config::SETTINGS_KEY_FILE).ok();
    let vault = settings::vault::Vault::open_existing(data_dir, key_file.as_deref());
    let saved = store::load(&pool, &vault, store::Stage::Saved).await?;
    let config = settings::resolve(&saved.values, &environment)?.config;
    Ok((pool, config))
}

async fn reset_settings(name: Option<&str>) -> anyhow::Result<()> {
    let pool = db::open(&data_dir()?)
        .await
        .context("could not open the database")?;
    if name == Some(runtime::ACCESS_MODE) {
        store::reset_access_mode(&pool).await?;
        println!("The access mode is the local network again. Restart the Depot to apply it.");
        return Ok(());
    }
    let definition = match name {
        None => None,
        Some(name) => Some(catalogue::find(name).with_context(|| {
            let names: Vec<_> = catalogue::CATALOGUE
                .iter()
                .map(|definition| definition.name)
                .collect();
            format!(
                "there is no setting named {name}. Settings: {}, {}",
                runtime::ACCESS_MODE,
                names.join(", ")
            )
        })?),
    };
    let removed = store::reset(&pool, definition).await?;
    println!(
        "Saved values forgotten: {removed}. The server's environment applies again. Restart the Depot to apply it."
    );
    Ok(())
}

async fn set_owner(username: &str) -> anyhow::Result<()> {
    let data_dir = data_dir()?;
    let username = validate::username(username).map_err(|_| {
        anyhow::anyhow!("a username is 2 to 32 letters, digits, dots, dashes or underscores")
    })?;

    eprintln!(
        "Type the new owner password ({} characters or more) and press Enter:",
        auth::password::MIN_PASSWORD_LENGTH
    );
    let mut password = String::new();
    std::io::stdin()
        .lock()
        .read_line(&mut password)
        .context("could not read the password")?;
    let password = password.trim_end_matches(['\r', '\n']).to_owned();
    let hash =
        tokio::task::spawn_blocking(move || auth::password::hash_password(&password)).await??;

    std::fs::create_dir_all(&data_dir).context("could not create the data folder")?;
    let pool = db::open(&data_dir)
        .await
        .context("could not open the database")?;
    auth::set_owner(&pool, &username, &hash).await?;
    eprintln!("The owner account {username} is set. Every admin session was signed out.");
    Ok(())
}

async fn backup_now() -> anyhow::Result<()> {
    let (pool, config) = load_config(&data_dir()?).await?;
    let Some(backup) = &config.backup else {
        bail!("choose a backup folder in the admin page, or set PATINA_DEPOT_BACKUP_DIR");
    };
    let folder = backup::create(&pool, &config.data_dir, &backup.dir).await?;
    let keep = usize::try_from(backup.keep).unwrap_or(usize::MAX);
    let backup_dir = backup.dir.clone();
    tokio::task::spawn_blocking(move || backup::prune(&backup_dir, keep)).await??;
    println!("Backup made in {}.", folder.display());
    Ok(())
}

async fn restore_backup(folder: &str) -> anyhow::Result<()> {
    let folder = PathBuf::from(folder);
    let data_dir = data_dir()?;
    let aside = tokio::task::spawn_blocking(move || backup::restore(&folder, &data_dir)).await??;
    println!(
        "Restored. The previous database and certificate are in {}.",
        aside.display()
    );
    Ok(())
}
