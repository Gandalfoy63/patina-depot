//! Patina Depot entry point.
//!
//! `patina-depot` serves. `patina-depot owner set <username>` creates or
//! resets the owner account, reading the password from standard input.

mod access;
#[cfg(test)]
mod api_tests;
mod auth;
mod config;
mod db;
mod error;
mod library;
mod routes;
mod server;
mod state;
mod tls;
mod validate;

use std::io::BufRead;

use anyhow::{Context, bail};
use tracing_subscriber::EnvFilter;

use crate::config::Config;

const USAGE: &str = "usage: patina-depot                        serve the Depot
       patina-depot owner set <username>     create or reset the owner account;
                                             the password is read from standard input";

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
