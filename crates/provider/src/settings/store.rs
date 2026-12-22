//! Saved settings in the database, in two copies: what the page shows, and
//! what the Depot last started with.

use std::collections::BTreeSet;

use patina_core::api::AccessMode;
use sqlx::SqlitePool;

use super::catalogue::{self, Definition};
use super::vault::{Sealed, Vault, VaultError};
use super::{Values, catalogue::CATALOGUE};
use crate::db::{self, now_seconds};

const WORKING_ACCESS_MODE_KEY: &str = "working_access_mode";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Saved,
    Working,
}

impl Stage {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Saved => "saved",
            Self::Working => "working",
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum SaveError {
    #[error(transparent)]
    Database(#[from] sqlx::Error),
    #[error(transparent)]
    Vault(#[from] VaultError),
}

#[derive(Debug, Default)]
pub struct Loaded {
    pub values: Values,
    /// Secrets this Depot's key does not open.
    pub unreadable: BTreeSet<&'static str>,
}

pub async fn load(pool: &SqlitePool, vault: &Vault, stage: Stage) -> Result<Loaded, sqlx::Error> {
    let stage = stage.as_str();
    let rows = sqlx::query!(
        "SELECT name, plain_value, nonce, sealed_value FROM setting_values WHERE stage = ?",
        stage
    )
    .fetch_all(pool)
    .await?;
    let mut loaded = Loaded::default();
    for row in rows {
        // A newer Depot may have saved a setting this one does not know.
        let Some(definition) = catalogue::find(&row.name) else {
            tracing::debug!(name = row.name, "skipped an unknown saved setting");
            continue;
        };
        let value = match (row.plain_value, row.nonce, row.sealed_value) {
            // A secret in plain text was not written by the Depot.
            (Some(plain), _, _) if !definition.is_secret() => Some(plain),
            (None, Some(nonce), Some(value)) => vault
                .open_value(definition.name, &Sealed { nonce, value })
                .ok(),
            _ => None,
        };
        match value {
            Some(value) => loaded.values.set(definition, value),
            None => {
                loaded.unreadable.insert(definition.name);
            }
        }
    }
    Ok(loaded)
}

async fn insert(
    transaction: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    vault: &Vault,
    stage: Stage,
    definition: &'static Definition,
    value: &str,
) -> Result<(), SaveError> {
    let stage = stage.as_str();
    let name = definition.name;
    let now = now_seconds();
    let (plain, sealed) = if definition.is_secret() {
        (None, Some(vault.seal(name, value)?))
    } else {
        (Some(value), None)
    };
    let (nonce, sealed_value) = sealed.map(|sealed| (sealed.nonce, sealed.value)).unzip();
    sqlx::query!(
        "INSERT INTO setting_values (stage, name, plain_value, nonce, sealed_value, updated_at)
         VALUES (?, ?, ?, ?, ?, ?)
         ON CONFLICT (stage, name) DO UPDATE SET plain_value = excluded.plain_value,
             nonce = excluded.nonce, sealed_value = excluded.sealed_value,
             updated_at = excluded.updated_at",
        stage,
        name,
        plain,
        nonce,
        sealed_value,
        now
    )
    .execute(&mut **transaction)
    .await?;
    Ok(())
}

/// Saves or clears every change, or none.
pub async fn save(
    pool: &SqlitePool,
    vault: &Vault,
    changes: &[(&'static Definition, Option<String>)],
) -> Result<(), SaveError> {
    let mut transaction = pool.begin().await?;
    for (definition, value) in changes {
        match value {
            Some(value) => {
                insert(&mut transaction, vault, Stage::Saved, definition, value).await?;
            }
            None => {
                let name = definition.name;
                sqlx::query!(
                    "DELETE FROM setting_values WHERE stage = 'saved' AND name = ?",
                    name
                )
                .execute(&mut *transaction)
                .await?;
            }
        }
    }
    transaction.commit().await?;
    Ok(())
}

/// Keeps the values the Depot started with, to go back to. Not a copy of
/// what is saved now: the owner may have changed something since. The rows of
/// `kept`, which this start did not use, stay as an earlier start left them.
pub async fn mark_working(
    pool: &SqlitePool,
    vault: &Vault,
    values: &Values,
    access_mode: AccessMode,
    kept: &[&'static str],
) -> Result<(), SaveError> {
    let mode = access_mode_text(access_mode);
    let mut transaction = pool.begin().await?;
    for definition in &CATALOGUE {
        let name = definition.name;
        if kept.contains(&name) {
            continue;
        }
        sqlx::query!(
            "DELETE FROM setting_values WHERE stage = 'working' AND name = ?",
            name
        )
        .execute(&mut *transaction)
        .await?;
        if let Some(value) = values.get(definition.name) {
            insert(&mut transaction, vault, Stage::Working, definition, value).await?;
        }
    }
    sqlx::query!(
        "INSERT INTO settings (key, value) VALUES (?, ?) ON CONFLICT (key) DO UPDATE SET value = excluded.value",
        WORKING_ACCESS_MODE_KEY,
        mode
    )
    .execute(&mut *transaction)
    .await?;
    transaction.commit().await?;
    Ok(())
}

fn access_mode_text(mode: AccessMode) -> &'static str {
    match mode {
        AccessMode::Lan => "lan",
        AccessMode::Tailscale => "tailscale",
        AccessMode::Public => "public",
    }
}

/// The access mode the Depot last started with, once it has started.
pub async fn working_access_mode(pool: &SqlitePool) -> Result<Option<AccessMode>, sqlx::Error> {
    let value = sqlx::query_scalar!(
        "SELECT value FROM settings WHERE key = ?",
        WORKING_ACCESS_MODE_KEY
    )
    .fetch_optional(pool)
    .await?;
    Ok(match value.as_deref() {
        Some("lan") => Some(AccessMode::Lan),
        Some("tailscale") => Some(AccessMode::Tailscale),
        Some("public") => Some(AccessMode::Public),
        _ => None,
    })
}

/// Puts one setting back to what the Depot last started with.
pub async fn restore_working(pool: &SqlitePool, name: &str) -> Result<(), sqlx::Error> {
    let mut transaction = pool.begin().await?;
    sqlx::query!(
        "DELETE FROM setting_values WHERE stage = 'saved' AND name = ?",
        name
    )
    .execute(&mut *transaction)
    .await?;
    sqlx::query!(
        "INSERT INTO setting_values (stage, name, plain_value, nonce, sealed_value, updated_at)
         SELECT 'saved', name, plain_value, nonce, sealed_value, updated_at
         FROM setting_values WHERE stage = 'working' AND name = ?",
        name
    )
    .execute(&mut *transaction)
    .await?;
    transaction.commit().await
}

/// `patina-depot settings reset [name]`: forgets one saved value, or all of
/// them with the access mode. Returns how many were saved.
pub async fn reset(
    pool: &SqlitePool,
    definition: Option<&'static Definition>,
) -> Result<u64, sqlx::Error> {
    let removed = match definition {
        Some(definition) => {
            let name = definition.name;
            sqlx::query!(
                "DELETE FROM setting_values WHERE stage = 'saved' AND name = ?",
                name
            )
            .execute(pool)
            .await?
        }
        None => {
            reset_access_mode(pool).await?;
            sqlx::query!("DELETE FROM setting_values WHERE stage = 'saved'")
                .execute(pool)
                .await?
        }
    };
    Ok(removed.rows_affected())
}

/// Back to the local network, where a Depot always starts.
pub async fn reset_access_mode(pool: &SqlitePool) -> Result<(), sqlx::Error> {
    let mut settings = db::load_settings(pool).await?;
    settings.access_mode = AccessMode::Lan;
    db::save_settings(pool, &settings).await
}
