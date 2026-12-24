//! What was released for Switch games, from titledb, a public list on GitHub
//! (MIT). The whole list is fetched, so nobody learns what the library holds.

use std::collections::HashMap;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::time::Duration;

use futures_util::StreamExt;
use patina_importers::console_title::{TitlePart, switch_title};
use reqwest::{StatusCode, header};
use serde::Deserialize;
use serde::de::{DeserializeOwned, Deserializer, MapAccess, Visitor};
use sqlx::SqlitePool;
use tokio::io::AsyncWriteExt;

use crate::db::now_seconds;
use crate::state::AppState;

const SOURCE: &str = "https://raw.githubusercontent.com/blawar/titledb/master";
/// Every update of every game, with its date.
const VERSIONS: &str = "versions.json";
/// Every package that exists: this is where DLC is.
const PACKAGES: &str = "cnmts.json";
/// The store's pages: names and dates of DLC.
const STORE: &str = "US.en.json";
const FILES: [&str; 3] = [VERSIONS, PACKAGES, STORE];

const FIRST_LOOK_AFTER: Duration = Duration::from_secs(60);
const LOOK_EVERY: Duration = Duration::from_secs(60 * 60);
const FRESH_SECONDS: i64 = 24 * 60 * 60;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const READ_TIMEOUT: Duration = Duration::from_secs(60);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(30 * 60);
/// The largest is about 90 MB today.
const MAX_FILE_BYTES: u64 = 400 * 1024 * 1024;
/// Fewer than this is not the list.
const MIN_TITLES: usize = 1000;
const MAX_NAME_CHARS: usize = 200;

#[derive(Debug, thiserror::Error)]
enum ListError {
    #[error("the list could not be fetched: {0}")]
    Http(#[from] reqwest::Error),
    #[error("the list answered {0}")]
    Status(StatusCode),
    #[error("the list is too large")]
    TooLarge,
    #[error("the list holds too little")]
    TooSmall,
    #[error("the list could not be read: {0}")]
    Json(#[from] serde_json::Error),
    #[error("the list could not be kept: {0}")]
    Io(#[from] std::io::Error),
    #[error("the list could not be saved: {0}")]
    Database(#[from] sqlx::Error),
    #[error("reading the list stopped")]
    Stopped(#[from] tokio::task::JoinError),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Title {
    pub base_id: String,
    pub part: TitlePart,
    pub version: u32,
    pub released: Option<String>,
    pub name: Option<String>,
}

/// Keeps the list up to date for as long as the Depot runs.
pub async fn run(state: AppState) {
    let http = reqwest::Client::builder()
        .user_agent("Patina")
        .connect_timeout(CONNECT_TIMEOUT)
        .read_timeout(READ_TIMEOUT)
        .timeout(DOWNLOAD_TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .expect("a client with static settings builds");
    tokio::time::sleep(FIRST_LOOK_AFTER).await;
    loop {
        match refresh(&state.pool, &state.config.data_dir, &http).await {
            Ok(Some(count)) => tracing::info!(count, "the list of Switch releases is up to date"),
            Ok(None) => {}
            // The list before it stays in use.
            Err(error) => tracing::warn!(%error, "the list of Switch releases was not refreshed"),
        }
        tokio::time::sleep(LOOK_EVERY).await;
    }
}

/// `Some` titles when a list was read. Nothing is fetched while there are no
/// Switch games, or while the last look is recent.
async fn refresh(
    pool: &SqlitePool,
    data_dir: &Path,
    http: &reqwest::Client,
) -> Result<Option<usize>, ListError> {
    let has_games = sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM games WHERE platform = 'switch' AND kind = 'game') AS "has!: bool""#
    )
    .fetch_one(pool)
    .await?;
    let known = sqlx::query!("SELECT etags, checked_at FROM title_list_state WHERE id = 1")
        .fetch_optional(pool)
        .await?;
    let now = now_seconds();
    let is_fresh = known
        .as_ref()
        .is_some_and(|known| (0..FRESH_SECONDS).contains(&(now - known.checked_at)));
    if !has_games || is_fresh {
        return Ok(None);
    }
    let etags: HashMap<String, String> = known
        .and_then(|known| serde_json::from_str(&known.etags).ok())
        .unwrap_or_default();
    if !etags.is_empty() && !has_changed(http, &etags).await? {
        sqlx::query!(
            "UPDATE title_list_state SET checked_at = ? WHERE id = 1",
            now
        )
        .execute(pool)
        .await?;
        return Ok(None);
    }
    let folder = data_dir.join("title-list");
    // A run cut short may have left some.
    remove(&folder).await?;
    tokio::fs::create_dir_all(&folder).await?;
    let read = fetch_and_read(http, &folder).await;
    remove(&folder).await?;
    let (titles, etags) = read?;
    save(pool, &titles, &etags).await?;
    Ok(Some(titles.len()))
}

async fn remove(folder: &Path) -> std::io::Result<()> {
    match tokio::fs::remove_dir_all(folder).await {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

async fn has_changed(
    http: &reqwest::Client,
    etags: &HashMap<String, String>,
) -> Result<bool, ListError> {
    for file in FILES {
        let Some(etag) = etags.get(file) else {
            return Ok(true);
        };
        let answer = http
            .head(format!("{SOURCE}/{file}"))
            .header(header::IF_NONE_MATCH, etag)
            .send()
            .await?;
        match answer.status() {
            StatusCode::NOT_MODIFIED => {}
            StatusCode::OK => return Ok(true),
            status => return Err(ListError::Status(status)),
        }
    }
    Ok(false)
}

async fn fetch_and_read(
    http: &reqwest::Client,
    folder: &Path,
) -> Result<(HashMap<String, Title>, HashMap<String, String>), ListError> {
    let mut etags = HashMap::new();
    for file in FILES {
        if let Some(etag) = fetch(http, file, &folder.join(file)).await? {
            etags.insert(file.to_owned(), etag);
        }
    }
    let folder: PathBuf = folder.to_owned();
    let titles = tokio::task::spawn_blocking(move || {
        let open = |file: &str| std::fs::File::open(folder.join(file)).map(BufReader::new);
        read_titles(open(VERSIONS)?, open(PACKAGES)?, open(STORE)?)
    })
    .await??;
    if titles.len() < MIN_TITLES {
        return Err(ListError::TooSmall);
    }
    Ok((titles, etags))
}

async fn fetch(
    http: &reqwest::Client,
    file: &str,
    target: &Path,
) -> Result<Option<String>, ListError> {
    let answer = http.get(format!("{SOURCE}/{file}")).send().await?;
    if answer.status() != StatusCode::OK {
        return Err(ListError::Status(answer.status()));
    }
    let etag = answer
        .headers()
        .get(header::ETAG)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let mut output = tokio::fs::File::create(target).await?;
    let mut written = 0;
    let mut chunks = answer.bytes_stream();
    while let Some(chunk) = chunks.next().await {
        let chunk = chunk?;
        written += chunk.len() as u64;
        if written > MAX_FILE_BYTES {
            return Err(ListError::TooLarge);
        }
        output.write_all(&chunk).await?;
    }
    output.flush().await?;
    Ok(etag)
}

/// Hands every entry of a JSON object to `each`, one at a time: the files are
/// too large to hold whole.
fn each_entry<T: DeserializeOwned>(
    reader: impl Read,
    each: impl FnMut(String, T),
) -> Result<(), serde_json::Error> {
    struct Entries<T, F>(F, std::marker::PhantomData<T>);
    impl<'de, T: DeserializeOwned, F: FnMut(String, T)> Visitor<'de> for Entries<T, F> {
        type Value = ();
        fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
            formatter.write_str("an object")
        }
        fn visit_map<A: MapAccess<'de>>(mut self, mut map: A) -> Result<(), A::Error> {
            while let Some((key, value)) = map.next_entry()? {
                (self.0)(key, value);
            }
            Ok(())
        }
    }
    let mut deserializer = serde_json::Deserializer::from_reader(reader);
    deserializer.deserialize_map(Entries(each, std::marker::PhantomData))
}

#[derive(Deserialize)]
struct StorePage {
    id: Option<String>,
    name: Option<String>,
    /// `20190726`.
    #[serde(rename = "releaseDate")]
    release_date: Option<u32>,
}

fn store_date(date: u32) -> Option<String> {
    let (year, month, day) = (date / 10_000, date / 100 % 100, date % 100);
    let is_date =
        (2017..2100).contains(&year) && (1..=12).contains(&month) && (1..=31).contains(&day);
    is_date.then(|| format!("{year:04}-{month:02}-{day:02}"))
}

fn is_date(text: &str) -> bool {
    text.len() == 10
        && text
            .bytes()
            .all(|byte| byte.is_ascii_digit() || byte == b'-')
}

fn highest<T>(versions: &HashMap<String, T>) -> Option<(u32, &T)> {
    versions
        .iter()
        .filter_map(|(version, value)| Some((version.parse().ok()?, value)))
        .max_by_key(|(version, _)| *version)
}

/// Raises a title to `version` when it is newer than what is known.
fn note(titles: &mut HashMap<String, Title>, id: &str, version: u32, released: Option<&str>) {
    let Some((part, base_id)) = switch_title(id) else {
        return;
    };
    let title = titles
        .entry(id.to_ascii_uppercase())
        .or_insert_with(|| Title {
            base_id: base_id.to_ascii_uppercase(),
            part,
            version,
            released: None,
            name: None,
        });
    if version > title.version {
        title.version = version;
        title.released = None;
    }
    if version == title.version && title.released.is_none() {
        title.released = released.filter(|date| is_date(date)).map(str::to_owned);
    }
}

fn read_titles(
    versions: impl Read,
    packages: impl Read,
    store: impl Read,
) -> Result<HashMap<String, Title>, ListError> {
    let mut titles = HashMap::new();
    each_entry(versions, |id: String, dates: HashMap<String, String>| {
        let Some((version, date)) = highest(&dates) else {
            return;
        };
        // The updates of a game are listed under the game.
        let id = match switch_title(&id) {
            Some((TitlePart::Game, _)) if version > 0 => format!("{}800", &id[..id.len() - 3]),
            _ => id,
        };
        note(&mut titles, &id, version, Some(date));
    })?;
    each_entry(
        packages,
        |id: String, versions: HashMap<String, serde::de::IgnoredAny>| {
            if let Some((version, _)) = highest(&versions) {
                note(&mut titles, &id, version, None);
            }
        },
    )?;
    each_entry(store, |_: String, page: StorePage| {
        let Some(id) = page.id else { return };
        // A page of the store alone does not make a game's update.
        if !matches!(switch_title(&id), Some((TitlePart::Dlc, _))) {
            return;
        }
        note(&mut titles, &id, 0, None);
        let Some(title) = titles.get_mut(&id.to_ascii_uppercase()) else {
            return;
        };
        title.name = page
            .name
            .map(|name| name.trim().chars().take(MAX_NAME_CHARS).collect::<String>())
            .filter(|name| !name.is_empty());
        if title.released.is_none() {
            title.released = page.release_date.and_then(store_date);
        }
    })?;
    Ok(titles)
}

fn part_text(part: TitlePart) -> &'static str {
    match part {
        TitlePart::Game => "base",
        TitlePart::Update => "update",
        TitlePart::Dlc => "dlc",
    }
}

async fn save(
    pool: &SqlitePool,
    titles: &HashMap<String, Title>,
    etags: &HashMap<String, String>,
) -> Result<(), ListError> {
    let etags = serde_json::to_string(etags)?;
    let now = now_seconds();
    let mut transaction = pool.begin().await?;
    sqlx::query!("DELETE FROM title_list")
        .execute(&mut *transaction)
        .await?;
    for (id, title) in titles {
        let part = part_text(title.part);
        sqlx::query!(
            "INSERT INTO title_list (title_id, base_id, part, version, released, name)
             VALUES (?, ?, ?, ?, ?, ?)",
            id,
            title.base_id,
            part,
            title.version,
            title.released,
            title.name
        )
        .execute(&mut *transaction)
        .await?;
    }
    sqlx::query!(
        "INSERT INTO title_list_state (id, etags, checked_at) VALUES (1, ?, ?)
         ON CONFLICT (id) DO UPDATE SET etags = excluded.etags, checked_at = excluded.checked_at",
        etags,
        now
    )
    .execute(&mut *transaction)
    .await?;
    transaction.commit().await?;
    Ok(())
}

#[cfg(test)]
pub mod tests {
    use super::*;

    const VERSIONS: &str = r#"{"010042000a986000":{"65536":"2019-07-10","393216":"2024-08-21"},
        "0100000000010000":{"0":"2017-10-26"},"nonsense":{"x":"y"}}"#;
    const PACKAGES: &str = r#"{"010042000a986000":{"0":{"titleType":128}},
        "010042000a986800":{"131072":{"titleType":129},"393216":{}},
        "010042000a987001":{"0":{"titleType":130},"65536":{"titleType":130}},
        "010042000a987005":{"0":{}}}"#;
    const STORE: &str = r#"{"70010000000001":{"id":"010042000A986000","name":"Builders","releaseDate":20190712},
        "70050000000001":{"id":"010042000A987001","name":" Hotto Stuff Pack ","releaseDate":20190726,"languages":["en"]},
        "70050000000002":{"id":null,"name":null,"releaseDate":null}}"#;

    /// Saves the small list above.
    pub async fn fill(pool: &SqlitePool) {
        let titles = read_titles(VERSIONS.as_bytes(), PACKAGES.as_bytes(), STORE.as_bytes());
        save(pool, &titles.unwrap(), &HashMap::new()).await.unwrap();
    }

    #[test]
    fn reads_the_newest_of_each_title() {
        let titles =
            read_titles(VERSIONS.as_bytes(), PACKAGES.as_bytes(), STORE.as_bytes()).unwrap();
        let update = &titles["010042000A986800"];
        assert_eq!((update.version, update.part), (393216, TitlePart::Update));
        assert_eq!(update.released.as_deref(), Some("2024-08-21"));
        assert_eq!(update.base_id, "010042000A986000");
        let dlc = &titles["010042000A987001"];
        assert_eq!(dlc.name.as_deref(), Some("Hotto Stuff Pack"));
        assert_eq!(dlc.version, 65536);
        assert_eq!(dlc.released.as_deref(), Some("2019-07-26"));
        assert_eq!(titles["010042000A987005"].name, None);
        assert_eq!(titles["010042000A986000"].version, 0);
        assert_eq!(titles.len(), 5);
        assert!(read_titles("[]".as_bytes(), "{}".as_bytes(), "{}".as_bytes()).is_err());
    }
}
