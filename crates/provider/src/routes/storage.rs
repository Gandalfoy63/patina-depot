//! Where the Depot's space goes: per storage path, platform and game, and
//! identical files kept more than once (found by their BLAKE3).

use std::collections::BTreeMap;

use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};
use patina_core::api::{
    DuplicateCopy, DuplicateFile, GameUsage, MIN_DUPLICATE_BYTES, PlatformUsage,
    STORAGE_REPORT_DUPLICATES, STORAGE_REPORT_GAMES, StoragePathUsage, StorageReport,
};

use crate::auth::Owner;
use crate::error::ApiResult;
use crate::library;
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new().route("/storage", get(report))
}

fn count(value: i64) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

async fn report(State(state): State<AppState>, _owner: Owner) -> ApiResult<Json<StorageReport>> {
    let pool = &state.pool;
    let by_path = sqlx::query!(
        r#"SELECT g.storage_path, COALESCE(SUM(f.size_bytes), 0) AS "bytes!: i64",
                  COUNT(DISTINCT g.id) AS "games!: i64"
           FROM games g JOIN game_files f ON f.game_id = g.id
           WHERE g.is_missing = 0 GROUP BY g.storage_path"#
    )
    .fetch_all(pool)
    .await?;
    let mut used: BTreeMap<String, (i64, i64)> = by_path
        .into_iter()
        .map(|row| (row.storage_path, (row.bytes, row.games)))
        .collect();
    let paths = state.config.storage_paths.clone();
    let health = tokio::task::spawn_blocking(move || crate::health::disk_health(&paths)).await?;
    let paths = health
        .into_iter()
        .map(|health| {
            let (bytes, games) = used.remove(&health.path).unwrap_or_default();
            StoragePathUsage {
                health,
                game_bytes: bytes,
                game_count: count(games),
            }
        })
        .collect();

    let platforms = sqlx::query!(
        r#"SELECT g.platform, COALESCE(SUM(f.size_bytes), 0) AS "bytes!: i64",
                  COUNT(DISTINCT g.id) AS "games!: i64"
           FROM games g JOIN game_files f ON f.game_id = g.id
           WHERE g.is_missing = 0 GROUP BY g.platform ORDER BY 2 DESC"#
    )
    .fetch_all(pool)
    .await?
    .into_iter()
    .map(|row| PlatformUsage {
        platform: library::parse_platform(&row.platform),
        bytes: row.bytes,
        game_count: count(row.games),
    })
    .collect();

    let limit = i64::try_from(STORAGE_REPORT_GAMES).unwrap_or(i64::MAX);
    let games = sqlx::query!(
        r#"SELECT g.id AS "id!", g.title, g.platform, g.version,
                  COALESCE(SUM(f.size_bytes), 0) AS "bytes!: i64"
           FROM games g JOIN game_files f ON f.game_id = g.id
           WHERE g.is_missing = 0 GROUP BY g.id ORDER BY 5 DESC LIMIT ?"#,
        limit
    )
    .fetch_all(pool)
    .await?
    .into_iter()
    .map(|row| GameUsage {
        game_id: row.id,
        title: row.title,
        platform: library::parse_platform(&row.platform),
        version: row.version,
        bytes: row.bytes,
    })
    .collect();

    let (duplicates, duplicate_bytes) = duplicates(&state).await?;
    Ok(Json(StorageReport {
        paths,
        platforms,
        games,
        duplicates,
        duplicate_bytes,
    }))
}

async fn duplicates(state: &AppState) -> ApiResult<(Vec<DuplicateFile>, i64)> {
    let pool = &state.pool;
    let groups = sqlx::query!(
        r#"SELECT f.blake3 AS "blake3!", MAX(f.size_bytes) AS "size!: i64",
                  COUNT(*) AS "copies!: i64"
           FROM game_files f JOIN games g ON g.id = f.game_id
           WHERE f.blake3 IS NOT NULL AND f.size_bytes >= ? AND g.is_missing = 0
           GROUP BY f.blake3 HAVING COUNT(*) > 1
           ORDER BY MAX(f.size_bytes) * (COUNT(*) - 1) DESC"#,
        MIN_DUPLICATE_BYTES
    )
    .fetch_all(pool)
    .await?;
    let wasted = groups
        .iter()
        .map(|group| group.size.saturating_mul(group.copies - 1))
        .fold(0_i64, i64::saturating_add);
    let mut files = Vec::new();
    for group in groups.into_iter().take(STORAGE_REPORT_DUPLICATES) {
        let copies = sqlx::query!(
            r#"SELECT g.id AS "id!", g.title, g.version, f.path
               FROM game_files f JOIN games g ON g.id = f.game_id
               WHERE f.blake3 = ? AND g.is_missing = 0 ORDER BY g.title, f.path"#,
            group.blake3
        )
        .fetch_all(pool)
        .await?
        .into_iter()
        .map(|row| DuplicateCopy {
            game_id: row.id,
            title: row.title,
            version: row.version,
            path: row.path,
        })
        .collect();
        files.push(DuplicateFile {
            blake3: group.blake3,
            size_bytes: group.size,
            copies,
        });
    }
    Ok((files, wasted))
}
