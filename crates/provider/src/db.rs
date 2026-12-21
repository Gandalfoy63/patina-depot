//! The Depot's SQLite database: connection, migrations and settings.

use std::path::Path;
use std::str::FromStr;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use patina_core::api::AccessMode;
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};

const MAX_CONNECTIONS: u32 = 8;
const BUSY_TIMEOUT: Duration = Duration::from_secs(5);
const SETTINGS_KEY: &str = "depot";
pub const DATABASE_FILE: &str = "depot.db";
const DEFAULT_NAME: &str = "Patina Depot";

pub static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

pub async fn open(data_dir: &Path) -> Result<SqlitePool, sqlx::Error> {
    let path = data_dir.join(DATABASE_FILE);
    let options = SqliteConnectOptions::from_str(&format!("sqlite://{}", path.display()))?
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal)
        .foreign_keys(true)
        .busy_timeout(BUSY_TIMEOUT);
    let pool = SqlitePoolOptions::new()
        .max_connections(MAX_CONNECTIONS)
        .connect_with(options)
        .await?;
    MIGRATOR.run(&pool).await?;
    Ok(pool)
}

pub fn now_seconds() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| i64::try_from(elapsed.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

/// Settings the owner changes in the admin UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub name: String,
    pub access_mode: AccessMode,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            name: DEFAULT_NAME.to_owned(),
            access_mode: AccessMode::Lan,
        }
    }
}

pub async fn load_settings(pool: &SqlitePool) -> Result<Settings, sqlx::Error> {
    let value = sqlx::query_scalar!("SELECT value FROM settings WHERE key = ?", SETTINGS_KEY)
        .fetch_optional(pool)
        .await?;
    Ok(value
        .and_then(|json| {
            serde_json::from_str(&json)
                .map_err(|error| tracing::warn!(%error, "settings reset to defaults"))
                .ok()
        })
        .unwrap_or_default())
}

pub async fn save_settings(pool: &SqlitePool, settings: &Settings) -> Result<(), sqlx::Error> {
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

#[cfg(test)]
pub async fn test_pool() -> SqlitePool {
    let options = SqliteConnectOptions::from_str("sqlite::memory:")
        .expect("memory url")
        .foreign_keys(true);
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await
        .expect("memory database");
    MIGRATOR.run(&pool).await.expect("migrations");
    pool
}
