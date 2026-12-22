//! Patina Depot entry point.
//!
//! `patina-depot` serves. `patina-depot owner set <username>` creates or
//! resets the owner account, reading the password from standard input.

mod access;
mod acquire;
mod announce;
#[cfg(test)]
mod api_tests;
mod auth;
mod backup;
mod config;
mod db;
mod discord_bot;
mod error;
mod health;
mod i18n;
mod imports;
mod itad;
mod library;
mod live;
mod quota;
mod requests;
mod routes;
mod screenscraper;
mod server;
mod sources;
mod state;
mod tls;
mod validate;

use std::io::BufRead;

use anyhow::{Context, bail};
use tracing_subscriber::EnvFilter;

use crate::config::Config;

const USAGE: &str = "usage: patina-depot                        serve the Depot
       patina-depot owner set <username>     create or reset the owner account;
                                             the password is read from standard input
       patina-depot backup now               back up now to PATINA_DEPOT_BACKUP_DIR
       patina-depot backup restore <folder>  replace the database and certificate with
                                             a backup's; stop the Depot first";

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    match arguments.as_slice() {
        [] => {
            let config = Config::from_env()?;
            tracing_subscriber::fmt()
                .with_env_filter(EnvFilter::new(&config.log_filter))
                .init();
            server::serve(config).await
        }
        ["owner", "set", username] => set_owner(username).await,
        ["backup", "now"] => backup_now().await,
        ["backup", "restore", folder] => restore_backup(folder).await,
        ["--help" | "-h" | "help"] => {
            println!("{USAGE}");
            Ok(())
        }
        _ => bail!("{USAGE}"),
    }
}

async fn set_owner(username: &str) -> anyhow::Result<()> {
    let config = Config::from_env()?;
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

    std::fs::create_dir_all(&config.data_dir).context("could not create the data folder")?;
    let pool = db::open(&config.data_dir)
        .await
        .context("could not open the database")?;
    auth::set_owner(&pool, &username, &hash).await?;
    eprintln!("The owner account {username} is set. Every admin session was signed out.");
    Ok(())
}

async fn backup_now() -> anyhow::Result<()> {
    let config = Config::from_env()?;
    let Some(backup) = &config.backup else {
        bail!("set PATINA_DEPOT_BACKUP_DIR to the folder backups go to");
    };
    let pool = db::open(&config.data_dir)
        .await
        .context("could not open the database")?;
    let folder = backup::create(&pool, &config.data_dir, &backup.dir).await?;
    let keep = usize::try_from(backup.keep).unwrap_or(usize::MAX);
    let backup_dir = backup.dir.clone();
    tokio::task::spawn_blocking(move || backup::prune(&backup_dir, keep)).await??;
    println!("Backup made in {}.", folder.display());
    Ok(())
}

async fn restore_backup(folder: &str) -> anyhow::Result<()> {
    let config = Config::from_env()?;
    let folder = std::path::PathBuf::from(folder);
    let data_dir = config.data_dir.clone();
    let aside = tokio::task::spawn_blocking(move || backup::restore(&folder, &data_dir)).await??;
    println!(
        "Restored. The previous database and certificate are in {}.",
        aside.display()
    );
    Ok(())
}
