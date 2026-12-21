//! Yearly recaps: a person's year as the Depot saw it, and the Depot's own
//! year. The Depot recap names and counts only people whose stats are open
//! to the whole community; hidden games never count anywhere.

use std::collections::{HashMap, HashSet};

use axum::extract::{Query, State};
use axum::routing::get;
use axum::{Json, Router};
use patina_core::recap::{
    DepotRecap, PersonalRecap, RECAP_LIST_SIZE, RareAchievement, RecapGame, RecapPerson,
    is_recap_open, year_bounds,
};
use patina_core::social::{PresenceGame, Visibility};
use serde::Deserialize;
use sqlx::SqlitePool;

use super::groups::{names, person};
use super::social::{Directory, active_users, invalid};
use crate::auth::Client;
use crate::db::now_seconds;
use crate::error::ApiResult;
use crate::state::AppState;

const SECONDS_PER_MINUTE: i64 = 60;
/// An achievement only one person has played for is not "rare".
const MIN_RARITY_PLAYERS: i64 = 2;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/social/recap", get(personal))
        .route("/social/depot-recap", get(depot))
}

#[derive(Debug, Deserialize)]
struct YearQuery {
    year: i32,
}

fn checked_year(year: i32) -> ApiResult<(i64, i64)> {
    if !is_recap_open(year, now_seconds()) {
        return Err(invalid(
            "That year's recap is not open: past years, and this year from December.",
        ));
    }
    Ok(year_bounds(year))
}

async fn personal(
    State(state): State<AppState>,
    client: Client,
    Query(query): Query<YearQuery>,
) -> ApiResult<Json<PersonalRecap>> {
    let (start, end) = checked_year(query.year)?;
    let pool = &state.pool;
    let directory = Directory::load(pool, client.user_id).await?;
    Ok(Json(PersonalRecap {
        year: query.year,
        most_played_with: most_played_with(pool, &directory, client.user_id, start, end).await?,
        rarest_achievement: rarest(pool, &directory, client.user_id, start, end).await?,
    }))
}

async fn most_played_with(
    pool: &SqlitePool,
    directory: &Directory,
    viewer: i64,
    start: i64,
    end: i64,
) -> ApiResult<Option<RecapPerson>> {
    let rows = sqlx::query!(
        r#"SELECT other.user_id AS "user_id!: i64", a.game_key AS "game_key!: String",
                  SUM(a.minutes) AS "minutes!: i64"
           FROM activity a
           JOIN activity_people me ON me.activity_id = a.id AND me.user_id = ?1
           JOIN activity_people other ON other.activity_id = a.id AND other.user_id <> ?1
           WHERE a.kind = 'played_together' AND a.started_at >= ?2 AND a.started_at <= ?3
           GROUP BY other.user_id, a.game_key"#,
        viewer,
        start,
        end
    )
    .fetch_all(pool)
    .await?;
    let mut totals: HashMap<i64, i64> = HashMap::new();
    for row in rows {
        let is_hidden =
            directory.hides(viewer, &row.game_key) || directory.hides(row.user_id, &row.game_key);
        let may_show = directory.allows(
            row.user_id,
            directory.profile(row.user_id).privacy.played_together,
        );
        if !is_hidden && may_show {
            *totals.entry(row.user_id).or_default() += row.minutes;
        }
    }
    let names = names(pool).await?;
    Ok(totals
        .into_iter()
        .filter_map(|(user_id, minutes)| {
            Some(RecapPerson {
                person: person(&names, user_id)?,
                minutes,
            })
        })
        .max_by(|first, second| {
            first
                .minutes
                .cmp(&second.minutes)
                .then_with(|| second.person.display_name.cmp(&first.person.display_name))
        }))
}

async fn rarest(
    pool: &SqlitePool,
    directory: &Directory,
    viewer: i64,
    start: i64,
    end: i64,
) -> ApiResult<Option<RareAchievement>> {
    let rows = sqlx::query!(
        r#"SELECT a.game_key, p.game_title, p.game_platform, a.title,
                  (SELECT COUNT(*) FROM progress_achievements b
                   WHERE b.game_key = a.game_key AND b.source = a.source AND b.api_name = a.api_name)
                      AS "unlocked_by!: i64",
                  (SELECT COUNT(*) FROM game_progress q WHERE q.game_key = a.game_key) AS "players!: i64"
           FROM progress_achievements a
           JOIN game_progress p ON p.user_id = a.user_id AND p.game_key = a.game_key
           WHERE a.user_id = ? AND a.unlocked_at >= ? AND a.unlocked_at <= ?"#,
        viewer,
        start,
        end
    )
    .fetch_all(pool)
    .await?;
    let rarest = rows
        .into_iter()
        .filter(|row| row.players >= MIN_RARITY_PLAYERS && !directory.hides(viewer, &row.game_key))
        // Fewest holders per player; a cross-multiplied compare avoids floats.
        .min_by(|first, second| {
            (first.unlocked_by * second.players)
                .cmp(&(second.unlocked_by * first.players))
                .then_with(|| first.unlocked_by.cmp(&second.unlocked_by))
        });
    Ok(rarest.map(|row| RareAchievement {
        game: PresenceGame {
            game_key: row.game_key,
            title: row.game_title,
            platform: row.game_platform,
        },
        title: row.title,
        unlocked_by: u32::try_from(row.unlocked_by).unwrap_or(u32::MAX),
        players: u32::try_from(row.players).unwrap_or(u32::MAX),
    }))
}

fn count(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

/// The top entries by minutes, most first, ties by title.
fn top_games(mut games: Vec<RecapGame>) -> Vec<RecapGame> {
    games.sort_by(|first, second| {
        second
            .minutes
            .cmp(&first.minutes)
            .then_with(|| first.game.title.cmp(&second.game.title))
    });
    games.truncate(RECAP_LIST_SIZE);
    games
}

async fn depot(
    State(state): State<AppState>,
    _client: Client,
    Query(query): Query<YearQuery>,
) -> ApiResult<Json<DepotRecap>> {
    checked_year(query.year)?;
    Ok(Json(depot_recap(&state.pool, query.year).await?))
}

/// The latest year whose recap is open: this year from December, else last year.
pub(crate) fn latest_open_year(now: i64) -> i32 {
    let year = i32::try_from(patina_core::dates::civil_from_unix(now).0).unwrap_or(i32::MAX);
    if is_recap_open(year, now) {
        year
    } else {
        year.saturating_sub(1)
    }
}

/// The Depot's year, counting only people who share their stats with the
/// whole community. Also posted by the Discord bot.
pub(crate) async fn depot_recap(pool: &SqlitePool, year: i32) -> ApiResult<DepotRecap> {
    let (start, end) = year_bounds(year);
    let profiles = sqlx::query!("SELECT user_id, stats_visibility FROM profiles")
        .fetch_all(pool)
        .await?;
    let sharing: HashSet<i64> = profiles
        .into_iter()
        .filter(|row| Visibility::parse(&row.stats_visibility) == Some(Visibility::Community))
        .map(|row| row.user_id)
        .collect();
    let active: HashSet<i64> = active_users(pool)
        .await?
        .into_iter()
        .map(|user| user.id)
        .collect();
    let counts = |user_id: &i64| sharing.contains(user_id) && active.contains(user_id);
    // Anyone's directory answers `hides` the same way; the viewer does not matter here.
    let directory = Directory::load(pool, 0).await?;
    let names = names(pool).await?;

    let sessions = sqlx::query!(
        r#"SELECT user_id AS "user_id!: i64", game_key AS "game_key!: String", MAX(game_title) AS "title!: String",
                  MAX(game_platform) AS "platform!: String",
                  SUM(MIN(ended_at, ?2) - MAX(started_at, ?1)) AS "seconds!: i64"
           FROM play_sessions WHERE ended_at > ?1 AND started_at < ?2
           GROUP BY user_id, game_key"#,
        start,
        end
    )
    .fetch_all(pool)
    .await?;
    let mut games: HashMap<String, RecapGame> = HashMap::new();
    let mut people: HashMap<i64, i64> = HashMap::new();
    for row in sessions {
        if !counts(&row.user_id) || directory.hides(row.user_id, &row.game_key) {
            continue;
        }
        let minutes = row.seconds / SECONDS_PER_MINUTE;
        *people.entry(row.user_id).or_default() += minutes;
        let game = games.entry(row.game_key.clone()).or_insert(RecapGame {
            game: PresenceGame {
                game_key: row.game_key,
                title: row.title,
                platform: row.platform,
            },
            minutes: 0,
            players: 0,
        });
        game.minutes += minutes;
        game.players += 1;
    }
    let total_minutes = people.values().sum();
    let players = count(people.len());
    let mut most_active: Vec<RecapPerson> = people
        .into_iter()
        .filter_map(|(user_id, minutes)| {
            Some(RecapPerson {
                person: person(&names, user_id)?,
                minutes,
            })
        })
        .collect();
    most_active.sort_by(|first, second| {
        second
            .minutes
            .cmp(&first.minutes)
            .then_with(|| first.person.display_name.cmp(&second.person.display_name))
    });
    most_active.truncate(RECAP_LIST_SIZE);

    let together = sqlx::query!(
        r#"SELECT a.id, a.game_key AS "game_key!: String", a.game_title AS "title!: String",
                  a.game_platform AS "platform!: String", a.minutes AS "minutes!: i64", p.user_id AS "user_id!: i64"
           FROM activity a JOIN activity_people p ON p.activity_id = a.id
           WHERE a.kind = 'played_together' AND a.started_at >= ? AND a.started_at <= ?"#,
        start,
        end
    )
    .fetch_all(pool)
    .await?;
    // An entry counts only when everyone in it shares and shows the game.
    let mut entries: HashMap<i64, (PresenceGame, i64, Vec<i64>)> = HashMap::new();
    for row in together {
        let entry = entries.entry(row.id).or_insert_with(|| {
            (
                PresenceGame {
                    game_key: row.game_key.clone(),
                    title: row.title.clone(),
                    platform: row.platform.clone(),
                },
                row.minutes,
                Vec::new(),
            )
        });
        entry.2.push(row.user_id);
    }
    let mut together_games: HashMap<String, (RecapGame, HashSet<i64>)> = HashMap::new();
    for (game, minutes, people) in entries.into_values() {
        let is_shared = people
            .iter()
            .all(|user_id| counts(user_id) && !directory.hides(*user_id, &game.game_key));
        if !is_shared {
            continue;
        }
        let entry = together_games
            .entry(game.game_key.clone())
            .or_insert_with(|| {
                (
                    RecapGame {
                        game,
                        minutes: 0,
                        players: 0,
                    },
                    HashSet::new(),
                )
            });
        entry.0.minutes += minutes;
        entry.1.extend(people);
    }
    let played_together = top_games(
        together_games
            .into_values()
            .map(|(mut game, people)| {
                game.players = count(people.len());
                game
            })
            .collect(),
    );

    let new_games = sqlx::query_scalar!(
        r#"SELECT COUNT(DISTINCT family_id) AS "count!: i64" FROM games
           WHERE kind = 'game' AND status = 'ready' AND added_at >= ? AND added_at <= ?"#,
        start,
        end
    )
    .fetch_one(pool)
    .await?;
    let requests_fulfilled = sqlx::query_scalar!(
        r#"SELECT COUNT(*) AS "count!: i64" FROM requests
           WHERE status = 'ready' AND updated_at >= ? AND updated_at <= ?"#,
        start,
        end
    )
    .fetch_one(pool)
    .await?;
    Ok(DepotRecap {
        year,
        total_minutes,
        players,
        most_played: top_games(games.into_values().collect()),
        most_active,
        played_together,
        new_games: u32::try_from(new_games).unwrap_or(u32::MAX),
        requests_fulfilled: u32::try_from(requests_fulfilled).unwrap_or(u32::MAX),
    })
}
