//! Describes the games of the library by itself: texts, facts and pictures
//! from Steam's public pages, and from IGDB and SteamGridDB when the owner
//! set their keys. A game no service knows for certain stays without data
//! until the owner picks a match; what the owner typed is never replaced.

mod grid;
mod igdb;
pub mod lookup;
pub mod names;
mod pictures;
pub mod steam;
#[cfg(test)]
mod tests;

use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Duration;

use patina_core::api::{GameArt, MetadataStatus};
use patina_core::metadata::{
    AdminGameMetadata, AgeRating, DepotGameMetadata, GameDetails, MetadataChoice, MetadataMatch,
    MetadataService, MetadataState, OwnGameDetails, UnrecognisedGame,
};
use patina_core::platform::Platform;
use patina_core::sources::{SourceAnswer, SourceRequest};
use sqlx::SqlitePool;
use tokio::sync::Notify;

use crate::db::now_seconds;
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;
use lookup::Described;
use names::Wanted;
use pictures::SavedPictures;

/// How often games added or renamed are looked for, besides being told.
const INTERVAL: Duration = Duration::from_secs(60);
const DAY: i64 = 24 * 60 * 60;
/// A game no service knew, or without a cover, is looked up again after this.
const AGAIN_AFTER_SECONDS: i64 = 7 * DAY;
/// After a lookup a service did not answer; doubled each time.
const RETRY_AFTER_SECONDS: i64 = 5 * 60;
const LONGEST_RETRY_SECONDS: i64 = DAY;
/// This many games in a row without an answer means a service is away: all
/// of them wait rather than each being tried.
const FAILURES_BEFORE_PAUSE: u32 = 3;
const PAUSE: Duration = Duration::from_secs(5 * 60);
/// Launchers sync at each change: they are told once per this many games.
const GAMES_PER_EVENT: u32 = 25;
/// How long the owner waits for a chosen match. The worker does the rest.
const CHOICE_TIMEOUT: Duration = Duration::from_secs(45);
/// The worker leaves a game to the owner's request for this long.
const CHOICE_HEAD_START_SECONDS: i64 = 60;
const FILE_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_UNRECOGNISED_LISTED: i64 = 100;
const APP_ID_FILE: &str = "steam_appid.txt";
const MAX_APP_ID_BYTES: u64 = 32;

const MAX_DESCRIPTION_CHARS: usize = 5000;
const MAX_NAME_CHARS: usize = 200;
const MAX_NAMES: usize = 20;
const MAX_RATING_CHARS: usize = 5;

/// A service did not answer: ask again later.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Down;

#[derive(Default)]
pub struct Activity {
    wake: Notify,
    is_running: AtomicBool,
    finished_at: Mutex<Option<i64>>,
    /// The owner asked for a look: it does not wait for a pause to end.
    is_requested: AtomicBool,
    paused_until: Mutex<Option<i64>>,
    /// Of the pass under way.
    looked_up: AtomicU32,
    to_look_up: AtomicU32,
    /// Services whose last answer was that the owner's key is not accepted.
    refused: Mutex<Vec<MetadataService>>,
}

impl Activity {
    pub fn wake(&self) {
        self.wake.notify_one();
    }

    fn pause(&self, until: Option<i64>) {
        *self.paused_until.lock().expect("never poisoned") = until;
    }

    /// Until the owner asks. New games alone do not end a pause.
    async fn asked(&self) {
        while !self.is_requested.load(Ordering::SeqCst) {
            self.wake.notified().await;
        }
    }

    fn refused(&self) -> Vec<MetadataService> {
        self.refused.lock().expect("never poisoned").clone()
    }

    fn note_key(&self, service: MetadataService, is_refused: bool) {
        let mut refused = self.refused.lock().expect("never poisoned");
        refused.retain(|other| *other != service);
        if is_refused {
            refused.push(service);
        }
    }
}

/// The service a lookup goes to, when it needs a key of the owner.
fn keyed_service(request: &SourceRequest) -> Option<MetadataService> {
    match request {
        SourceRequest::IgdbDetails { .. } | SourceRequest::IgdbById { .. } => {
            Some(MetadataService::Igdb)
        }
        SourceRequest::SteamGridSearch { .. } | SourceRequest::SteamGridImages { .. } => {
            Some(MetadataService::Steamgriddb)
        }
        _ => None,
    }
}

/// The body of an answer; `None` when the service has no key, refuses it or
/// knows nothing. A refusal is noted in the activity.
async fn ask(state: &AppState, request: SourceRequest) -> Result<Option<String>, Down> {
    if request.problem().is_some() {
        return Ok(None);
    }
    let service = keyed_service(&request);
    let answer = state.sources.lookup(&state.config.sources, &request).await;
    let is_refused = matches!(answer, SourceAnswer::Refused);
    let is_an_answer = matches!(answer, SourceAnswer::Found { .. } | SourceAnswer::NotFound);
    if let Some(service) = service.filter(|_| is_refused || is_an_answer) {
        if is_refused {
            tracing::warn!(?service, "a metadata service refused the owner's key");
        }
        state.metadata.note_key(service, is_refused);
    }
    match answer {
        SourceAnswer::Found { body } => Ok(Some(body)),
        SourceAnswer::NotConfigured
        | SourceAnswer::NotFound
        | SourceAnswer::Private
        | SourceAnswer::Refused => Ok(None),
        SourceAnswer::Unavailable => Err(Down),
    }
}

/// Text without tags and with its entities read, as services send some.
fn clean_text(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(place) = rest.find(['<', '&']) {
        plain.push_str(&rest[..place]);
        rest = &rest[place..];
        let is_tag = rest.starts_with('<')
            && rest[1..].starts_with(|next: char| next.is_ascii_alphabetic() || next == '/');
        let end = if is_tag {
            rest.find('>')
        } else {
            rest.find(';')
        };
        let read = match end {
            Some(end) if is_tag => Some((" ".to_owned(), end)),
            Some(end) if rest.starts_with('&') => {
                entity(&rest[1..end]).map(|read| (read.to_string(), end))
            }
            _ => None,
        };
        match read {
            Some((read, end)) => {
                plain.push_str(&read);
                rest = &rest[end + 1..];
            }
            None => {
                plain.push_str(&rest[..1]);
                rest = &rest[1..];
            }
        }
    }
    plain.push_str(rest);
    plain.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn entity(name: &str) -> Option<char> {
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => ' ',
        "rsquo" => '\u{2019}',
        "lsquo" => '\u{2018}',
        "ldquo" => '\u{201C}',
        "rdquo" => '\u{201D}',
        "hellip" => '\u{2026}',
        "ndash" => '\u{2013}',
        "mdash" => '\u{2014}',
        _ => {
            let number = name.strip_prefix('#')?;
            let code = match number.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                None => number.parse().ok()?,
            };
            char::from_u32(code).filter(|character| !character.is_control())?
        }
    })
}

fn date_of(seconds: i64) -> Option<(i64, u32, u32)> {
    let date = patina_core::dates::civil_from_unix(seconds);
    (1950..=2100).contains(&date.0).then_some(date)
}

fn year_text(seconds: i64) -> Option<i32> {
    date_of(seconds).and_then(|(year, ..)| i32::try_from(year).ok())
}

fn date_text(seconds: i64) -> Option<String> {
    date_of(seconds).map(|(year, month, day)| format!("{year:04}-{month:02}-{day:02}"))
}

/// A rating as its board writes it: services say `t`, `Eighteen` or `USK_16`.
fn age_rating(board: &str, rating: &str) -> Option<AgeRating> {
    let upper = rating.trim().to_uppercase();
    let short = upper
        .strip_prefix(board)
        .unwrap_or(&upper)
        .trim_matches(['_', ' ']);
    let rating = match short {
        "" | "RP" => return None,
        "THREE" => "3",
        "SEVEN" => "7",
        "TWELVE" => "12",
        "SIXTEEN" => "16",
        "EIGHTEEN" => "18",
        "E10" => "E10+",
        other => other,
    };
    (rating.len() <= MAX_RATING_CHARS).then(|| AgeRating {
        board: board.to_owned(),
        rating: rating.to_owned(),
    })
}

/// Keeps what a service sent to a sensible size.
fn tidy(details: &mut GameDetails) {
    let cut = |text: &mut String, limit: usize| {
        if let Some((end, _)) = text.char_indices().nth(limit) {
            text.truncate(end);
        }
    };
    let description = &mut details.description;
    for text in [&mut description.en, &mut description.fr]
        .into_iter()
        .flatten()
    {
        cut(text, MAX_DESCRIPTION_CHARS);
    }
    if let Some(title) = &mut details.title {
        cut(title, MAX_NAME_CHARS);
    }
    for names in [
        &mut details.genres.en,
        &mut details.genres.fr,
        &mut details.developers,
        &mut details.publishers,
    ] {
        names.retain(|name| !name.trim().is_empty());
        names.truncate(MAX_NAMES);
        for name in names {
            cut(name, MAX_NAME_CHARS);
        }
    }
}

fn service_text(service: MetadataService) -> &'static str {
    match service {
        MetadataService::Steam => "steam",
        MetadataService::Igdb => "igdb",
        MetadataService::Steamgriddb => "steamgriddb",
    }
}

fn parse_service(text: &str) -> Option<MetadataService> {
    Some(match text {
        "steam" => MetadataService::Steam,
        "igdb" => MetadataService::Igdb,
        "steamgriddb" => MetadataService::Steamgriddb,
        _ => return None,
    })
}

const WAITING: &str = "waiting";
const RECOGNISED: &str = "recognised";
const UNRECOGNISED: &str = "unrecognised";
const FAILED: &str = "failed";

fn parse_state(text: &str) -> MetadataState {
    match text {
        RECOGNISED => MetadataState::Recognised,
        UNRECOGNISED => MetadataState::Unrecognised,
        FAILED => MetadataState::Failed,
        _ => MetadataState::Waiting,
    }
}

/// The services this Depot can ask, to notice a key set since. One that
/// refuses its key is marked, so what was asked meanwhile is asked again once
/// the key is right.
pub fn services(state: &AppState) -> String {
    let config = &state.config.sources;
    let refused = state.metadata.refused();
    let mut services = vec![service_text(MetadataService::Steam).to_owned()];
    for (service, has_key) in [
        (MetadataService::Igdb, config.igdb.is_some()),
        (MetadataService::Steamgriddb, config.steamgriddb.is_some()),
    ] {
        if has_key {
            let mark = if refused.contains(&service) { "!" } else { "" };
            services.push(format!("{}{mark}", service_text(service)));
        }
    }
    services.join(",")
}

/// What a row of `game_metadata` holds.
#[derive(Debug, Clone)]
struct Kept {
    title: String,
    platform: String,
    state: String,
    is_chosen: bool,
    chosen: Option<(MetadataService, u64, String)>,
    revision: i64,
    found: Option<GameDetails>,
    matches: Vec<MetadataMatch>,
    own: OwnGameDetails,
    attempts: i64,
    looked_up_at: Option<i64>,
    next_try_at: Option<i64>,
}

/// Reads stored JSON; damaged JSON counts as absent and is found again.
fn read_json<T: serde::de::DeserializeOwned>(text: Option<&str>) -> Option<T> {
    serde_json::from_str(text?)
        .map_err(|error| tracing::error!(%error, "stored metadata is damaged"))
        .ok()
}

async fn kept(pool: &SqlitePool, family_id: &str) -> ApiResult<Option<Kept>> {
    let row = sqlx::query!(
        r#"SELECT title, platform, state, is_chosen AS "is_chosen: bool", chosen_service, chosen_id, chosen_title,
                  revision, found, matches, own, attempts, looked_up_at, next_try_at
           FROM game_metadata WHERE family_id = ?"#,
        family_id
    )
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|row| Kept {
        chosen: row
            .chosen_service
            .as_deref()
            .and_then(parse_service)
            .zip(row.chosen_id.and_then(|id| u64::try_from(id).ok()))
            .map(|(service, id)| (service, id, row.chosen_title.unwrap_or_default())),
        title: row.title,
        platform: row.platform,
        state: row.state,
        is_chosen: row.is_chosen,
        revision: row.revision,
        found: read_json(row.found.as_deref()),
        matches: read_json(Some(&row.matches)).unwrap_or_default(),
        own: read_json(row.own.as_deref()).unwrap_or_default(),
        attempts: row.attempts,
        looked_up_at: row.looked_up_at,
        next_try_at: row.next_try_at,
    }))
}

/// A game of the library, whatever its builds.
struct Game {
    family_id: String,
    title: String,
    platform: String,
}

async fn game(pool: &SqlitePool, family_id: &str) -> ApiResult<Option<Game>> {
    let row = sqlx::query!(
        r#"SELECT MAX(title) AS "title: String", MAX(platform) AS "platform: String"
           FROM games WHERE family_id = ? AND kind = 'game' AND is_missing = 0"#,
        family_id
    )
    .fetch_one(pool)
    .await?;
    Ok(row.title.zip(row.platform).map(|(title, platform)| Game {
        family_id: family_id.to_owned(),
        title,
        platform,
    }))
}

/// The next game to look up: new ones first, then the ones waiting longest.
async fn next_due(state: &AppState) -> ApiResult<Option<Game>> {
    let now = now_seconds();
    let services = services(state);
    let row = sqlx::query!(
        r#"SELECT g.family_id AS "family_id!: String", MAX(g.title) AS "title!: String",
                  MAX(g.platform) AS "platform!: String"
           FROM games g LEFT JOIN game_metadata m ON m.family_id = g.family_id
           WHERE g.kind = 'game' AND g.is_missing = 0
           GROUP BY g.family_id
           HAVING m.family_id IS NULL
               OR m.next_try_at <= ?1
               OR (m.is_chosen = 0 AND (m.title != MAX(g.title) OR m.platform != MAX(g.platform)
                                        OR (m.state IN ('unrecognised', 'failed') AND m.services != '' AND m.services != ?2)))
           ORDER BY m.family_id IS NOT NULL, m.next_try_at LIMIT 1"#,
        now,
        services
    )
    .fetch_optional(&state.pool)
    .await?;
    Ok(row.map(|row| Game {
        family_id: row.family_id,
        title: row.title,
        platform: row.platform,
    }))
}

/// How many games [`next_due`] would still give.
async fn count_due(state: &AppState) -> ApiResult<u32> {
    let now = now_seconds();
    let services = services(state);
    let count = sqlx::query_scalar!(
        r#"SELECT COUNT(*) AS "count!: i64" FROM (
               SELECT g.family_id
               FROM games g LEFT JOIN game_metadata m ON m.family_id = g.family_id
               WHERE g.kind = 'game' AND g.is_missing = 0
               GROUP BY g.family_id
               HAVING m.family_id IS NULL
                   OR m.next_try_at <= ?1
                   OR (m.is_chosen = 0 AND (m.title != MAX(g.title) OR m.platform != MAX(g.platform)
                                            OR (m.state IN ('unrecognised', 'failed') AND m.services != '' AND m.services != ?2))))"#,
        now,
        services
    )
    .fetch_one(&state.pool)
    .await?;
    Ok(u32::try_from(count).unwrap_or(u32::MAX))
}

/// The game to look for, with what its folders and files add to its name.
async fn wanted(state: &AppState, game: &Game) -> ApiResult<Wanted> {
    let platform = crate::library::parse_platform(&game.platform);
    let builds = sqlx::query!(
        r#"SELECT id AS "id!", storage_path, folder, source_key FROM games
           WHERE family_id = ? AND kind = 'game' AND is_missing = 0"#,
        game.family_id
    )
    .fetch_all(&state.pool)
    .await?;
    let mut years: Vec<i32> = builds
        .iter()
        .flat_map(|build| [&build.folder, &build.source_key])
        .filter_map(|path| Path::new(path).file_name()?.to_str())
        .filter_map(names::year_in_brackets)
        .collect();
    years.sort_unstable();
    years.dedup();
    let mut apps = Vec::new();
    if platform == Platform::Pc {
        for build in builds {
            let files = sqlx::query_scalar!(
                "SELECT path FROM game_files WHERE game_id = ? AND path LIKE '%steam_appid.txt'",
                build.id
            )
            .fetch_all(&state.pool)
            .await?;
            for path in files {
                let is_app_id = path.rsplit('/').next() == Some(APP_ID_FILE);
                if is_app_id {
                    apps.extend(read_app_id(&build.storage_path, &build.folder, &path).await);
                }
            }
        }
        apps.sort_unstable();
        apps.dedup();
    }
    Ok(Wanted {
        title: game.title.clone(),
        platform,
        // Two years or two ids say nothing.
        year: <[i32; 1]>::try_from(years).ok().map(|[year]| year),
        steam_app: <[u32; 1]>::try_from(apps).ok().map(|[app]| app),
    })
}

async fn read_app_id(storage_path: &str, folder: &str, path: &str) -> Option<u32> {
    use std::io::Read;

    let (storage_path, folder, path) =
        (storage_path.to_owned(), folder.to_owned(), path.to_owned());
    let read = tokio::task::spawn_blocking(move || {
        let file = crate::library::resolve_file(&storage_path, &folder, &path)?;
        let mut text = String::new();
        std::fs::File::open(file)
            .and_then(|file| file.take(MAX_APP_ID_BYTES).read_to_string(&mut text))
            .map_err(|error| tracing::debug!(%error, "could not read a game's Steam app id"))
            .ok()?;
        text.lines().next()?.trim().parse().ok()
    });
    // A sleeping share must not hold up the other games.
    tokio::time::timeout(FILE_TIMEOUT, read).await.ok()?.ok()?
}

/// How a lookup ended, for the worker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ended {
    Done { has_changed: bool },
    NoAnswer,
}

fn retry_at(now: i64, attempts: i64) -> i64 {
    let doublings = u32::try_from(attempts.clamp(0, 16)).unwrap_or(0);
    now + (RETRY_AFTER_SECONDS << doublings).min(LONGEST_RETRY_SECONDS)
}

/// Looks one game up and keeps what it gave, unless the owner chose
/// something else meanwhile.
async fn process(state: &AppState, game: &Game) -> ApiResult<Ended> {
    sqlx::query!(
        "INSERT OR IGNORE INTO game_metadata (family_id, title, platform, state) VALUES (?, ?, ?, 'waiting')",
        game.family_id,
        game.title,
        game.platform
    )
    .execute(&state.pool)
    .await?;
    let before = kept(&state.pool, &game.family_id)
        .await?
        .ok_or(ApiError::Internal)?;
    let wanted = wanted(state, game).await?;
    let answered = match (&before.chosen, before.is_chosen) {
        // None is right: nothing to look up.
        (None, true) => {
            sqlx::query!(
                "UPDATE game_metadata SET next_try_at = NULL WHERE family_id = ? AND revision = ?",
                game.family_id,
                before.revision
            )
            .execute(&state.pool)
            .await?;
            return Ok(Ended::Done { has_changed: false });
        }
        (Some((service, id, title)), true) => {
            lookup::by_choice(state, &wanted, *service, *id, title)
                .await
                // The close matches stay, to choose another.
                .map(|found| (found, before.matches.clone()))
        }
        (_, false) => lookup::look_up(state, &wanted)
            .await
            .map(|looked| (looked.found, looked.matches)),
    };
    match answered {
        Ok((Some(described), matches)) => {
            save_found(state, game, &before, described, &matches).await
        }
        // Not the same as unknown: a service was not really asked. What is
        // there stays, and the right key brings the game up again.
        Ok((None, _)) if !state.metadata.refused().is_empty() => {
            save_failure(state, game, &before, now_seconds() + AGAIN_AFTER_SECONDS).await?;
            Ok(Ended::Done { has_changed: false })
        }
        Ok((None, matches)) => save_unknown(state, game, &before, &matches).await,
        Err(Down) => {
            let next_try_at = retry_at(now_seconds(), before.attempts);
            save_failure(state, game, &before, next_try_at).await?;
            Ok(Ended::NoAnswer)
        }
    }
}

fn to_json<T: serde::Serialize>(value: &T) -> String {
    serde_json::to_string(value).expect("metadata serializes")
}

async fn save_found(
    state: &AppState,
    game: &Game,
    before: &Kept,
    described: Described,
    matches: &[MetadataMatch],
) -> ApiResult<Ended> {
    let mut saved: SavedPictures =
        pictures::fetch(state, &game.family_id, before.revision, &described.pictures).await;
    let is_incomplete = saved.is_incomplete || described.is_incomplete;
    let is_same_game = before
        .found
        .as_ref()
        .is_some_and(|found| found.ids.first() == described.details.ids.first());
    if is_incomplete && is_same_game {
        // A host that is away must not take the pictures shown so far.
        let shown = shown_files(&state.pool, &game.family_id).await?;
        saved.cover = saved.cover.or(shown.cover);
        saved.hero = saved.hero.or(shown.hero);
        saved.logo = saved.logo.or(shown.logo);
    }
    let now = now_seconds();
    let attempts = if is_incomplete {
        before.attempts + 1
    } else {
        0
    };
    let next_try_at = if is_incomplete {
        Some(retry_at(now, before.attempts))
    } else {
        saved.cover.is_none().then_some(now + AGAIN_AFTER_SECONDS)
    };
    let found = to_json(&described.details);
    let matches = to_json(&matches);
    let services = services(state);
    let mut transaction = state.pool.begin().await?;
    let updated = sqlx::query!(
        "UPDATE game_metadata SET title = ?, platform = ?, state = 'recognised', found = ?, matches = ?,
             services = ?, attempts = ?, looked_up_at = ?, next_try_at = ?
         WHERE family_id = ? AND revision = ?",
        game.title,
        game.platform,
        found,
        matches,
        services,
        attempts,
        now,
        next_try_at,
        game.family_id,
        before.revision
    )
    .execute(&mut *transaction)
    .await?;
    if updated.rows_affected() > 0 {
        sqlx::query!(
            "INSERT INTO game_art (family_id, title, cover, hero, logo, looked_up_at)
             VALUES (?, ?, ?, ?, ?, ?)
             ON CONFLICT (family_id) DO UPDATE SET title = excluded.title, cover = excluded.cover,
                 hero = excluded.hero, logo = excluded.logo, looked_up_at = excluded.looked_up_at",
            game.family_id,
            game.title,
            saved.cover,
            saved.hero,
            saved.logo,
            now
        )
        .execute(&mut *transaction)
        .await?;
    }
    transaction.commit().await?;
    remove_old_pictures(state, &game.family_id).await?;
    Ok(Ended::Done { has_changed: true })
}

/// No service knows the game for certain: pictures an earlier version found
/// by name alone go too, since they may be another game's.
async fn save_unknown(
    state: &AppState,
    game: &Game,
    before: &Kept,
    matches: &[MetadataMatch],
) -> ApiResult<Ended> {
    let now = now_seconds();
    let next_try_at = now + AGAIN_AFTER_SECONDS;
    let matches = to_json(&matches);
    let services = services(state);
    let mut transaction = state.pool.begin().await?;
    let updated = sqlx::query!(
        "UPDATE game_metadata SET title = ?, platform = ?, state = 'unrecognised', found = NULL, matches = ?,
             services = ?, attempts = 0, looked_up_at = ?, next_try_at = ?
         WHERE family_id = ? AND revision = ?",
        game.title,
        game.platform,
        matches,
        services,
        now,
        next_try_at,
        game.family_id,
        before.revision
    )
    .execute(&mut *transaction)
    .await?;
    let mut had_pictures = false;
    if updated.rows_affected() > 0 {
        let deleted = sqlx::query!("DELETE FROM game_art WHERE family_id = ?", game.family_id)
            .execute(&mut *transaction)
            .await?;
        had_pictures = deleted.rows_affected() > 0;
    }
    transaction.commit().await?;
    remove_old_pictures(state, &game.family_id).await?;
    Ok(Ended::Done {
        has_changed: had_pictures || before.found.is_some(),
    })
}

/// Keeps what was known of the same title, and tries again later.
async fn save_failure(
    state: &AppState,
    game: &Game,
    before: &Kept,
    next_try_at: i64,
) -> ApiResult<()> {
    let services = services(state);
    let is_same_title = before.title == game.title && before.platform == game.platform;
    let still_holds = before.found.is_some() && (is_same_title || before.is_chosen);
    let (next_state, found) = if still_holds {
        (RECOGNISED, before.found.as_ref().map(to_json))
    } else {
        (FAILED, None)
    };
    sqlx::query!(
        "UPDATE game_metadata SET title = ?, platform = ?, state = ?, found = ?, attempts = attempts + 1,
             services = ?, next_try_at = ?
         WHERE family_id = ? AND revision = ?",
        game.title,
        game.platform,
        next_state,
        found,
        services,
        next_try_at,
        game.family_id,
        before.revision
    )
    .execute(&state.pool)
    .await?;
    Ok(())
}

async fn shown_files(pool: &SqlitePool, family_id: &str) -> ApiResult<SavedPictures> {
    let row = sqlx::query!(
        "SELECT cover, hero, logo FROM game_art WHERE family_id = ?",
        family_id
    )
    .fetch_optional(pool)
    .await?;
    Ok(
        row.map_or_else(SavedPictures::default, |row| SavedPictures {
            cover: row.cover,
            hero: row.hero,
            logo: row.logo,
            is_incomplete: false,
        }),
    )
}

async fn remove_old_pictures(state: &AppState, family_id: &str) -> ApiResult<()> {
    let revision = sqlx::query_scalar!(
        "SELECT revision FROM game_metadata WHERE family_id = ?",
        family_id
    )
    .fetch_optional(&state.pool)
    .await?
    .unwrap_or(0);
    let shown = shown_files(&state.pool, family_id).await?;
    let shown = [shown.cover, shown.hero, shown.logo];
    let shown = shown.into_iter().flatten().collect();
    pictures::remove_others(state, family_id, revision, shown).await;
    Ok(())
}

/// Runs for the life of the Depot, one game at a time.
pub async fn run(state: AppState) {
    loop {
        let is_away = tokio::select! {
            is_away = pass(&state) => is_away,
            () = state.run.stopped() => return,
        };
        let wait = async {
            if is_away {
                let seconds = i64::try_from(PAUSE.as_secs()).unwrap_or(i64::MAX);
                state
                    .metadata
                    .pause(Some(now_seconds().saturating_add(seconds)));
                tokio::select! {
                    () = tokio::time::sleep(PAUSE) => {}
                    () = state.metadata.asked() => {}
                }
                state.metadata.pause(None);
            } else {
                tokio::select! {
                    () = tokio::time::sleep(INTERVAL) => {}
                    () = state.metadata.wake.notified() => {}
                }
            }
        };
        tokio::select! {
            () = wait => {}
            () = state.run.stopped() => return,
        }
    }
}

/// Clears the flag however the pass ends.
struct Running<'a>(&'a Activity);

impl Drop for Running<'_> {
    fn drop(&mut self) {
        self.0.is_running.store(false, Ordering::SeqCst);
    }
}

/// Looks up every game that is due. True when a service seems to be away.
async fn pass(state: &AppState) -> bool {
    let mut running = None;
    let mut looked_up = 0;
    let mut changed = 0;
    let mut failures = 0;
    let mut is_away = false;
    state.metadata.is_requested.store(false, Ordering::SeqCst);
    loop {
        let due = match next_due(state).await {
            Ok(Some(game)) => count_due(state).await.map(|count| Some((game, count))),
            Ok(None) => Ok(None),
            Err(error) => Err(error),
        };
        let (game, count) = match due {
            Ok(Some(due)) => due,
            Ok(None) => break,
            Err(error) => {
                tracing::error!(?error, "could not read which games to describe");
                is_away = true;
                break;
            }
        };
        running.get_or_insert_with(|| {
            state.metadata.is_running.store(true, Ordering::SeqCst);
            Running(&state.metadata)
        });
        let activity = &state.metadata;
        activity.looked_up.store(looked_up, Ordering::SeqCst);
        let all = looked_up.saturating_add(count);
        activity.to_look_up.store(all, Ordering::SeqCst);
        looked_up += 1;
        match process(state, &game).await {
            Ok(Ended::Done { has_changed }) => {
                failures = 0;
                changed += u32::from(has_changed);
                if changed >= GAMES_PER_EVENT {
                    changed = 0;
                    crate::live::library_changed(state);
                }
            }
            Ok(Ended::NoAnswer) => failures += 1,
            Err(error) => {
                // The same game would come up again at once.
                tracing::error!(?error, "could not keep a game's metadata");
                is_away = true;
                break;
            }
        }
        if failures >= FAILURES_BEFORE_PAUSE {
            tracing::warn!("a metadata service seems to be away: trying again later");
            is_away = true;
            break;
        }
    }
    if changed > 0 {
        crate::live::library_changed(state);
    }
    if running.is_some() {
        *state.metadata.finished_at.lock().expect("never poisoned") = Some(now_seconds());
    }
    is_away
}

/// Asks for a scan: what is missing, or every game again. What the owner
/// said has no match stays so.
pub async fn ask_scan(state: &AppState, is_whole: bool) -> ApiResult<()> {
    let now = now_seconds();
    sqlx::query!(
        "UPDATE game_metadata SET next_try_at = ?1, attempts = 0
         WHERE NOT (is_chosen = 1 AND chosen_service IS NULL)
           AND (?2 OR state != 'recognised'
                OR NOT EXISTS (SELECT 1 FROM game_art a
                               WHERE a.family_id = game_metadata.family_id AND a.cover IS NOT NULL))",
        now,
        is_whole
    )
    .execute(&state.pool)
    .await?;
    state.metadata.is_requested.store(true, Ordering::SeqCst);
    state.metadata.wake();
    Ok(())
}

pub async fn status(state: &AppState) -> ApiResult<MetadataStatus> {
    let counts = sqlx::query!(
        r#"SELECT COUNT(*) AS "games!: i64",
                  COALESCE(SUM(COALESCE(json_extract(m.own, '$.description.en'), json_extract(m.own, '$.description.fr'),
                                        json_extract(m.found, '$.description.en'), json_extract(m.found, '$.description.fr'))
                               IS NOT NULL), 0) AS "described!: i64",
                  COALESCE(SUM(a.cover IS NOT NULL), 0) AS "with_pictures!: i64",
                  COALESCE(SUM(m.state = 'unrecognised' AND m.is_chosen = 0 AND m.own IS NULL), 0) AS "unrecognised!: i64",
                  COALESCE(SUM(m.state = 'failed'), 0) AS "failed!: i64",
                  MAX(m.looked_up_at) AS "looked_up_at: i64"
           FROM (SELECT DISTINCT family_id FROM games WHERE kind = 'game' AND is_missing = 0) g
           LEFT JOIN game_metadata m ON m.family_id = g.family_id
           LEFT JOIN game_art a ON a.family_id = g.family_id"#
    )
    .fetch_one(&state.pool)
    .await?;
    let unrecognised_games = sqlx::query!(
        r#"SELECT g.family_id AS "family_id!: String", MAX(g.title) AS "title!: String",
                  MAX(g.platform) AS "platform!: String",
                  (SELECT n.id FROM games n WHERE n.family_id = g.family_id AND n.kind = 'game' AND n.is_missing = 0
                   ORDER BY n.added_at DESC, n.id LIMIT 1) AS "id!: String"
           FROM games g JOIN game_metadata m ON m.family_id = g.family_id
           WHERE g.kind = 'game' AND g.is_missing = 0
             AND m.state = 'unrecognised' AND m.is_chosen = 0 AND m.own IS NULL
           GROUP BY g.family_id ORDER BY 2 COLLATE NOCASE LIMIT ?"#,
        MAX_UNRECOGNISED_LISTED
    )
    .fetch_all(&state.pool)
    .await?
    .into_iter()
    .map(|row| UnrecognisedGame {
        id: row.id,
        title: row.title,
        platform: crate::library::parse_platform(&row.platform),
    })
    .collect();
    let count = |value: i64| u32::try_from(value).unwrap_or(u32::MAX);
    let activity = &state.metadata;
    let finished_at = *activity.finished_at.lock().expect("never poisoned");
    let paused_until = *activity.paused_until.lock().expect("never poisoned");
    Ok(MetadataStatus {
        is_running: state.metadata.is_running.load(Ordering::SeqCst),
        games: count(counts.games),
        described: count(counts.described),
        with_pictures: count(counts.with_pictures),
        unrecognised: count(counts.unrecognised),
        unrecognised_games,
        failed: count(counts.failed),
        has_igdb: state.config.sources.igdb.is_some(),
        refused: activity.refused(),
        looked_up: activity.looked_up.load(Ordering::SeqCst),
        to_look_up: activity.to_look_up.load(Ordering::SeqCst),
        is_requested: activity.is_requested.load(Ordering::SeqCst),
        paused_until,
        finished_at: finished_at.or(counts.looked_up_at),
    })
}

/// The owner's values over the found ones.
fn shown(own: &OwnGameDetails, found: Option<&GameDetails>) -> GameDetails {
    let mut shown = found.cloned().unwrap_or_default();
    let own = own.clone();
    shown.title = own.title.or(shown.title);
    shown.description.en = own.description.en.or(shown.description.en);
    shown.description.fr = own.description.fr.or(shown.description.fr);
    shown.genres = own.genres.unwrap_or(shown.genres);
    shown.developers = own.developers.unwrap_or(shown.developers);
    shown.publishers = own.publishers.unwrap_or(shown.publishers);
    shown.release_date = own.release_date.or(shown.release_date);
    shown
}

async fn art(pool: &SqlitePool, family_id: &str) -> ApiResult<GameArt> {
    Ok(crate::art::all(pool)
        .await?
        .remove(family_id)
        .unwrap_or_default())
}

/// What launchers show. The caller checked that the person may see the game.
pub async fn for_launcher(pool: &SqlitePool, family_id: &str) -> ApiResult<DepotGameMetadata> {
    let kept = kept(pool, family_id).await?;
    Ok(DepotGameMetadata {
        details: kept.map_or_else(GameDetails::default, |kept| {
            shown(&kept.own, kept.found.as_ref())
        }),
        art: art(pool, family_id).await?,
    })
}

pub async fn for_owner(pool: &SqlitePool, family_id: &str) -> ApiResult<AdminGameMetadata> {
    let kept = kept(pool, family_id).await?;
    let art = art(pool, family_id).await?;
    let Some(kept) = kept else {
        return Ok(AdminGameMetadata {
            state: MetadataState::Waiting,
            is_chosen: false,
            found: None,
            own: OwnGameDetails::default(),
            shown: GameDetails::default(),
            art,
            matches: Vec::new(),
            looked_up_at: None,
            next_try_at: None,
        });
    };
    Ok(AdminGameMetadata {
        state: parse_state(&kept.state),
        is_chosen: kept.is_chosen,
        shown: shown(&kept.own, kept.found.as_ref()),
        found: kept.found,
        own: kept.own,
        art,
        matches: kept.matches,
        looked_up_at: kept.looked_up_at,
        next_try_at: kept.next_try_at,
    })
}

/// Close matches for a name the owner typed. Nothing is kept.
pub async fn search(
    state: &AppState,
    text: &str,
    platform: Platform,
) -> ApiResult<Vec<MetadataMatch>> {
    lookup::search(state, text, platform).await.map_err(|Down| {
        ApiError::Conflict(
            "The game services did not answer. Try again in a few minutes.".to_owned(),
        )
    })
}

/// Records the owner's own values. Nothing typed gives the found ones back.
pub async fn set_own(pool: &SqlitePool, family_id: &str, own: &OwnGameDetails) -> ApiResult<()> {
    let own = (*own != OwnGameDetails::default()).then(|| to_json(own));
    // An empty title is not the game's: it is looked up like a new one.
    sqlx::query!(
        "INSERT INTO game_metadata (family_id, title, platform, state, own) VALUES (?, '', '', ?, ?)
         ON CONFLICT (family_id) DO UPDATE SET own = excluded.own",
        family_id,
        WAITING,
        own
    )
    .execute(pool)
    .await?;
    Ok(())
}

/// Records the owner's choice and, unless it is "none", looks it up now.
/// When the services take too long, the worker does it a little later.
pub async fn choose(state: &AppState, family_id: &str, choice: &MetadataChoice) -> ApiResult<()> {
    let game = game(&state.pool, family_id)
        .await?
        .ok_or(ApiError::NotFound)?;
    let (is_chosen, service, id, title) = match choice {
        MetadataChoice::Match { service, id, title } => {
            let id = i64::try_from(*id)
                .map_err(|_| ApiError::InvalidInput("This match does not exist.".to_owned()))?;
            let config = &state.config.sources;
            let is_available = match service {
                MetadataService::Steam => true,
                MetadataService::Igdb => config.igdb.is_some(),
                MetadataService::Steamgriddb => config.steamgriddb.is_some(),
            };
            if !is_available {
                return Err(ApiError::InvalidInput(
                    "This service has no key in the settings.".to_owned(),
                ));
            }
            (true, Some(service_text(*service)), Some(id), Some(title))
        }
        MetadataChoice::Nothing => (true, None, None, None),
        MetadataChoice::Automatic => (false, None, None, None),
    };
    let is_nothing = is_chosen && service.is_none();
    let next_state = if is_nothing { UNRECOGNISED } else { WAITING };
    let next_try_at = (!is_nothing).then(|| now_seconds() + CHOICE_HEAD_START_SECONDS);
    let mut transaction = state.pool.begin().await?;
    sqlx::query!(
        "INSERT INTO game_metadata (family_id, title, platform, state, is_chosen, chosen_service, chosen_id,
                                    chosen_title, revision, next_try_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, 1, ?)
         ON CONFLICT (family_id) DO UPDATE SET title = excluded.title, platform = excluded.platform,
             state = excluded.state, is_chosen = excluded.is_chosen, chosen_service = excluded.chosen_service,
             chosen_id = excluded.chosen_id, chosen_title = excluded.chosen_title, revision = revision + 1,
             found = NULL, attempts = 0, next_try_at = excluded.next_try_at",
        family_id,
        game.title,
        game.platform,
        next_state,
        is_chosen,
        service,
        id,
        title,
        next_try_at
    )
    .execute(&mut *transaction)
    .await?;
    // The data shown until now was the wrong game's.
    sqlx::query!("DELETE FROM game_art WHERE family_id = ?", family_id)
        .execute(&mut *transaction)
        .await?;
    transaction.commit().await?;
    remove_old_pictures(state, family_id).await?;
    if is_nothing {
        return Ok(());
    }
    match tokio::time::timeout(CHOICE_TIMEOUT, process(state, &game)).await {
        Ok(Ok(_)) => Ok(()),
        Ok(Err(error)) => Err(error),
        Err(_) => {
            tracing::warn!("a chosen match takes long: the metadata worker goes on with it");
            Ok(())
        }
    }
}
