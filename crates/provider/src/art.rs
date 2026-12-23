//! The pictures the Depot keeps for its own library, found by title.

use patina_core::api::GameArt;

use crate::db::now_seconds;
use crate::error::ApiResult;
use crate::recognise::{self, SavedArt};
use crate::state::AppState;

/// A game no service knew is looked up again after this.
const AGAIN_AFTER_SECONDS: i64 = 7 * 24 * 60 * 60;
/// Games looked up in one pass.
const BATCH: i64 = 20;

/// Looks up games without pictures, and games with a new title.
pub async fn fill_missing(state: &AppState) {
    if let Err(error) = fill(state).await {
        tracing::warn!(?error, "could not look for games' pictures");
    }
}

async fn fill(state: &AppState) -> ApiResult<()> {
    let before = now_seconds() - AGAIN_AFTER_SECONDS;
    let games = sqlx::query!(
        r#"SELECT g.family_id AS "family_id!: String", MAX(g.title) AS "title!: String", MAX(g.platform) AS "platform!: String"
           FROM games g LEFT JOIN game_art a ON a.family_id = g.family_id
           WHERE g.kind = 'game' AND g.is_missing = 0
             AND (a.family_id IS NULL OR a.title != (SELECT MAX(o.title) FROM games o
                                 WHERE o.family_id = g.family_id AND o.kind = 'game' AND o.is_missing = 0)
                  OR (a.cover IS NULL AND a.looked_up_at < ?))
           GROUP BY g.family_id LIMIT ?"#,
        before,
        BATCH
    )
    .fetch_all(&state.pool)
    .await?;
    let mut has_new = false;
    for game in games {
        let platform = crate::library::parse_platform(&game.platform);
        let found = recognise::fetch_art(state, &game.family_id, &game.title, platform).await;
        // A service failed: try at the next pass.
        let Some(SavedArt { cover, hero, logo }) = found else {
            continue;
        };
        has_new |= cover.is_some();
        let now = now_seconds();
        sqlx::query!(
            "INSERT INTO game_art (family_id, title, cover, hero, logo, looked_up_at)
             VALUES (?, ?, ?, ?, ?, ?)
             ON CONFLICT (family_id) DO UPDATE SET title = excluded.title, cover = excluded.cover,
                 hero = excluded.hero, logo = excluded.logo, looked_up_at = excluded.looked_up_at",
            game.family_id,
            game.title,
            cover,
            hero,
            logo,
            now
        )
        .execute(&state.pool)
        .await?;
    }
    if has_new {
        crate::live::library_changed(state);
    }
    Ok(())
}

/// Which pictures each game has, by game.
pub async fn all(pool: &sqlx::SqlitePool) -> ApiResult<std::collections::HashMap<String, GameArt>> {
    Ok(sqlx::query!(
        r#"SELECT family_id, cover IS NOT NULL AS "has_cover!: bool", hero IS NOT NULL AS "has_hero!: bool",
                  logo IS NOT NULL AS "has_logo!: bool", looked_up_at FROM game_art"#
    )
    .fetch_all(pool)
    .await?
    .into_iter()
    .map(|row| {
        let art = GameArt {
            has_cover: row.has_cover,
            has_hero: row.has_hero,
            has_logo: row.has_logo,
            changed_at: row.looked_up_at,
        };
        (row.family_id, art)
    })
    .collect())
}
