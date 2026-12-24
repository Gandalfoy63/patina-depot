//! The pictures kept for the library's games. `metadata` finds them.

use patina_core::api::GameArt;

use crate::error::ApiResult;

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
