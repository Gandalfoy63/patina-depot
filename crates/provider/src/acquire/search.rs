//! Search sources: Prowlarr's search API and Torznab feeds (Jackett or an
//! indexer's own). Torznab feeds behind a challenge page are fetched with
//! the cookies FlareSolverr solves for them.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use patina_core::platform::Platform;
use quick_xml::events::{BytesStart, Event};
use reqwest::StatusCode;
use reqwest::redirect::Policy;
use serde::Deserialize;

use crate::config::{SearchConfig, Secret};
use crate::redirects;

const SEARCH_TIMEOUT: Duration = Duration::from_secs(60);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// FlareSolverr runs a browser: give it its own time, plus the reply.
const FLARESOLVERR_TIMEOUT_MS: u64 = 60_000;
const FLARESOLVERR_HTTP_TIMEOUT: Duration = Duration::from_secs(90);
/// Cookies FlareSolverr solved are reused this long.
const SOLVED_COOKIES_LIFETIME: Duration = Duration::from_secs(30 * 60);
const RESULTS_PER_SOURCE: u32 = 100;
const MAX_REDIRECTS: usize = 5;
/// Torrent files are kilobytes; a few megabytes for very large games.
const MAX_TORRENT_BYTES: usize = 20 * 1024 * 1024;
/// A search answer bigger than this is not a search answer.
const MAX_RESPONSE_BYTES: usize = 16 * 1024 * 1024;
/// Newznab's top categories. Subcategories are matched by the indexers.
const CATEGORY_PC: u32 = 4000;
const CATEGORY_CONSOLE: u32 = 1000;

#[derive(Debug, thiserror::Error)]
pub enum SearchError {
    #[error("the search source did not answer: {0}")]
    Unreachable(String),
    #[error("the search source refused the key")]
    Refused,
    #[error("the search source answered something unreadable: {0}")]
    Unreadable(String),
}

/// How to get the torrent. Links can carry keys, so they are never stored
/// or logged.
#[derive(Clone, PartialEq, Eq)]
pub enum Download {
    Magnet(String),
    TorrentUrl(String),
}

impl std::fmt::Debug for Download {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::Magnet(_) => "Magnet(..)",
            Self::TorrentUrl(_) => "TorrentUrl(..)",
        })
    }
}

#[derive(Debug, Clone)]
pub struct Found {
    /// The source's name for display: the indexer, or the feed's host.
    pub source: String,
    pub guid: String,
    pub title: String,
    pub size_bytes: Option<u64>,
    pub seeders: Option<u32>,
    pub published_at: Option<i64>,
    pub download: Download,
}

/// A search source, without its key, for status and alerts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceName {
    pub kind: patina_core::acquisition::SourceKind,
    pub host: String,
    pub uses_flaresolverr: bool,
}

/// The host of a service address, never its path or query.
pub fn host_of(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    rest.split(['/', '?']).next().unwrap_or_default().to_owned()
}

pub fn categories(platform: Platform) -> u32 {
    if platform == Platform::Pc {
        CATEGORY_PC
    } else {
        CATEGORY_CONSOLE
    }
}

/// What to type into a search box: the title without punctuation that
/// indexers read as operators.
pub fn query_for(title: &str) -> String {
    let cleaned: String = title
        .chars()
        .map(|character| match character {
            ':' | '-' | '\u{2013}' | '\u{2014}' | '!' | '?' | '"' | '(' | ')' | '[' | ']' | ','
            | '.' | '/' | '\\' => ' ',
            '\u{2122}' | '\u{00ae}' | '\u{00a9}' | '\'' | '\u{2019}' => '\0',
            other => other,
        })
        .filter(|character| *character != '\0')
        .collect();
    cleaned.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProwlarrRelease {
    #[serde(default)]
    guid: String,
    title: String,
    #[serde(default)]
    size: Option<i64>,
    #[serde(default)]
    seeders: Option<i64>,
    #[serde(default)]
    indexer: Option<String>,
    #[serde(default)]
    publish_date: Option<String>,
    #[serde(default)]
    download_url: Option<String>,
    #[serde(default)]
    magnet_url: Option<String>,
    #[serde(default)]
    protocol: Option<String>,
}

#[derive(Debug, Deserialize)]
struct FlareSolverrAnswer {
    status: String,
    #[serde(default)]
    message: String,
    solution: Option<FlareSolverrSolution>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FlareSolverrSolution {
    #[serde(default)]
    cookies: Vec<FlareSolverrCookie>,
    #[serde(default)]
    user_agent: String,
}

#[derive(Debug, Deserialize)]
struct FlareSolverrCookie {
    name: String,
    value: String,
}

#[derive(Clone)]
struct SolvedCookies {
    cookie_header: String,
    user_agent: String,
    solved_at: Instant,
}

/// What a download link gave.
pub enum Torrent {
    Magnet(String),
    File(Vec<u8>),
}

pub struct Searcher {
    /// Follows no redirect: its key is in a header.
    prowlarr_http: reqwest::Client,
    http: reqwest::Client,
    /// Stops at a redirect to a magnet link instead of failing on it.
    torrent_http: reqwest::Client,
    flaresolverr: reqwest::Client,
    config: SearchConfig,
    /// By host.
    solved: Mutex<HashMap<String, SolvedCookies>>,
}

fn to_u64(value: Option<i64>) -> Option<u64> {
    value.and_then(|value| u64::try_from(value).ok())
}

fn to_u32(value: Option<i64>) -> Option<u32> {
    value.and_then(|value| u32::try_from(value).ok())
}

/// RFC 3339 (Prowlarr) or RFC 2822 (RSS) to Unix seconds, when readable.
pub(crate) fn parse_date(text: &str) -> Option<i64> {
    let text = text.trim();
    let digits: Vec<i64> = text
        .split(|character: char| !character.is_ascii_digit())
        .filter(|part| !part.is_empty())
        .filter_map(|part| part.parse().ok())
        .collect();
    let (year, month, day, hour, minute, second) = if text.get(4..5) == Some("-") {
        // 2026-12-21T17:42:00Z
        match digits.as_slice() {
            [year, month, day, hour, minute, second, ..] => {
                (*year, *month, *day, *hour, *minute, *second)
            }
            _ => return None,
        }
    } else {
        // Mon, 21 Dec 2026 17:42:00 +0000
        const MONTHS: [&str; 12] = [
            "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
        ];
        let lower = text.to_ascii_lowercase();
        let month = MONTHS.iter().position(|month| lower.contains(month))? as i64 + 1;
        match digits.as_slice() {
            [day, year, hour, minute, second, ..] => (*year, month, *day, *hour, *minute, *second),
            _ => return None,
        }
    };
    patina_core::dates::unix_seconds(
        year,
        u32::try_from(month).ok()?,
        u32::try_from(day).ok()?,
        u32::try_from(hour).ok()?,
        u32::try_from(minute).ok()?,
        u32::try_from(second).ok()?,
    )
}

/// Prowlarr's search answer: torrents only, each with a way to download it.
pub fn parse_prowlarr(body: &[u8]) -> Result<Vec<Found>, SearchError> {
    let releases: Vec<ProwlarrRelease> =
        serde_json::from_slice(body).map_err(|error| SearchError::Unreadable(error.to_string()))?;
    Ok(releases
        .into_iter()
        .filter(|release| {
            release
                .protocol
                .as_deref()
                .is_none_or(|protocol| protocol == "torrent")
        })
        .filter_map(|release| {
            let download = match (release.magnet_url, release.download_url) {
                (Some(magnet), _) if magnet.starts_with("magnet:") => Download::Magnet(magnet),
                (_, Some(url)) if url.starts_with("http") => Download::TorrentUrl(url),
                _ => return None,
            };
            Some(Found {
                source: release.indexer.unwrap_or_else(|| "Prowlarr".to_owned()),
                guid: if release.guid.is_empty() {
                    release.title.clone()
                } else {
                    release.guid
                },
                title: release.title,
                size_bytes: to_u64(release.size),
                seeders: to_u32(release.seeders),
                published_at: release.publish_date.as_deref().and_then(parse_date),
                download,
            })
        })
        .collect())
}

/// Torznab items from a feed's XML.
pub fn parse_torznab(xml: &str, source: &str) -> Result<Vec<Found>, SearchError> {
    let mut reader = quick_xml::Reader::from_str(xml);
    let mut found = Vec::new();
    let mut item: Option<TorznabItem> = None;
    let mut element = String::new();
    let mut text = String::new();
    loop {
        let event = reader
            .read_event()
            .map_err(|error| SearchError::Unreadable(error.to_string()))?;
        match event {
            Event::Start(start) => {
                let name = local_name(&start);
                if name == "item" {
                    item = Some(TorznabItem::default());
                } else if name == "error" {
                    return Err(torznab_error(&start));
                }
                element = name;
                text.clear();
            }
            Event::Empty(start) => {
                let name = local_name(&start);
                if name == "error" {
                    return Err(torznab_error(&start));
                }
                if let Some(item) = item.as_mut() {
                    item.read_empty(&name, &start);
                }
            }
            Event::Text(content) => text.push_str(&content.xml10_content()),
            Event::CData(content) => text.push_str(&content),
            Event::GeneralRef(reference) => {
                text.push_str(&patina_importers::xml::resolve_reference(&reference))
            }
            Event::End(end) => {
                let name = end.local_name().as_ref().to_owned();
                if name == "item" {
                    if let Some(done) = item.take().and_then(|item| item.finish(source)) {
                        found.push(done);
                    }
                } else if let Some(item) = item.as_mut() {
                    item.read_text(&element, text.trim());
                }
                text.clear();
            }
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(found)
}

fn local_name(start: &BytesStart<'_>) -> String {
    start.local_name().as_ref().to_owned()
}

fn attribute(start: &BytesStart<'_>, key: &str) -> Option<String> {
    start.attributes().flatten().find_map(|attribute| {
        (attribute.key.local_name().as_ref() == key).then(|| {
            attribute
                .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                .map(std::borrow::Cow::into_owned)
                .unwrap_or_default()
        })
    })
}

fn torznab_error(start: &BytesStart<'_>) -> SearchError {
    let code = attribute(start, "code").unwrap_or_default();
    // 100 to 102: the key is wrong, disabled or missing.
    if matches!(code.as_str(), "100" | "101" | "102") {
        SearchError::Refused
    } else {
        SearchError::Unreadable(format!("error {code}"))
    }
}

#[derive(Debug, Default)]
struct TorznabItem {
    title: String,
    guid: String,
    link: Option<String>,
    enclosure: Option<String>,
    magnet: Option<String>,
    size: Option<u64>,
    seeders: Option<u32>,
    published_at: Option<i64>,
    indexer: Option<String>,
}

impl TorznabItem {
    fn read_text(&mut self, element: &str, text: &str) {
        match element {
            "title" => self.title = text.to_owned(),
            "guid" => self.guid = text.to_owned(),
            "link" => self.link = Some(text.to_owned()),
            "size" => self.size = text.parse().ok(),
            "pubDate" => self.published_at = parse_date(text),
            "jackettindexer" | "prowlarrindexer" => self.indexer = Some(text.to_owned()),
            _ => {}
        }
    }

    fn read_empty(&mut self, name: &str, start: &BytesStart<'_>) {
        match name {
            "enclosure" => self.enclosure = attribute(start, "url"),
            "attr" => {
                let value = attribute(start, "value").unwrap_or_default();
                match attribute(start, "name").as_deref() {
                    Some("seeders") => self.seeders = value.parse().ok(),
                    Some("size") => self.size = self.size.or_else(|| value.parse().ok()),
                    Some("magneturl") => self.magnet = Some(value),
                    _ => {}
                }
            }
            _ => {}
        }
    }

    fn finish(self, source: &str) -> Option<Found> {
        let magnet = self
            .magnet
            .or_else(|| self.link.clone().filter(|link| link.starts_with("magnet:")));
        let download = match (magnet, self.enclosure.or(self.link)) {
            (Some(magnet), _) => Download::Magnet(magnet),
            (None, Some(url)) if url.starts_with("http") => Download::TorrentUrl(url),
            _ => return None,
        };
        if self.title.is_empty() {
            return None;
        }
        let guid = if self.guid.is_empty() {
            self.title.clone()
        } else {
            self.guid
        };
        Some(Found {
            source: self.indexer.unwrap_or_else(|| source.to_owned()),
            guid,
            title: self.title,
            size_bytes: self.size,
            seeders: self.seeders,
            published_at: self.published_at,
            download,
        })
    }
}

/// Adds `name=value` to a URL that may already have a query.
fn with_parameter(url: &str, name: &str, value: &str) -> String {
    let separator = if url.contains('?') { '&' } else { '?' };
    format!("{url}{separator}{name}={}", encode(value))
}

fn encode(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

/// The body of a test's answer. Unlike a search, a test tells a service
/// that is down from an address where something else answers.
async fn read_checked(response: reqwest::Response) -> Result<Vec<u8>, SearchError> {
    let status = response.status();
    if matches!(status, StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN) {
        Err(SearchError::Refused)
    } else if status.is_server_error() || status == StatusCode::TOO_MANY_REQUESTS {
        Err(SearchError::Unreachable(format!("status {status}")))
    } else if status.is_success() {
        read_limited(response).await
    } else {
        Err(SearchError::Unreadable(format!("status {status}")))
    }
}

impl Searcher {
    pub fn new(config: SearchConfig) -> Self {
        let build = |timeout, redirects| {
            reqwest::Client::builder()
                .user_agent(concat!("Patina-Depot/", env!("CARGO_PKG_VERSION")))
                .connect_timeout(CONNECT_TIMEOUT)
                .timeout(timeout)
                .redirect(redirects)
                .referer(false)
                .build()
                .expect("a client with static settings builds")
        };
        Self {
            // A key in a header or in the address must not follow a redirect
            // to another server.
            prowlarr_http: build(SEARCH_TIMEOUT, Policy::none()),
            http: build(SEARCH_TIMEOUT, redirects::only(redirects::stays_there)),
            torrent_http: reqwest::Client::builder()
                .user_agent(concat!("Patina-Depot/", env!("CARGO_PKG_VERSION")))
                .connect_timeout(CONNECT_TIMEOUT)
                .timeout(SEARCH_TIMEOUT)
                // Indexers do send downloads elsewhere; the address that led
                // there can hold a key.
                .referer(false)
                .redirect(Policy::custom(|attempt| {
                    if attempt.url().scheme() == "magnet" {
                        attempt.stop()
                    } else if attempt.previous().len() >= MAX_REDIRECTS {
                        attempt.error("too many redirects")
                    } else {
                        attempt.follow()
                    }
                }))
                .build()
                .expect("a client with static settings builds"),
            flaresolverr: build(FLARESOLVERR_HTTP_TIMEOUT, Policy::none()),
            config,
            solved: Mutex::new(HashMap::new()),
        }
    }

    pub fn sources(&self) -> Vec<SourceName> {
        use patina_core::acquisition::SourceKind;
        let mut sources = Vec::new();
        if let Some(prowlarr) = &self.config.prowlarr {
            sources.push(SourceName {
                kind: SourceKind::Prowlarr,
                host: host_of(&prowlarr.url),
                uses_flaresolverr: false,
            });
        }
        for feed in &self.config.torznab_feeds {
            sources.push(SourceName {
                kind: SourceKind::Torznab,
                host: host_of(feed.expose()),
                uses_flaresolverr: self.config.flaresolverr_url.is_some(),
            });
        }
        sources
    }

    /// Every source, one after another. A source that fails is reported
    /// with its host; the others still count.
    pub async fn search(
        &self,
        title: &str,
        platform: Platform,
    ) -> (Vec<Found>, Vec<(SourceName, SearchError)>) {
        let query = query_for(title);
        let category = categories(platform);
        let mut found = Vec::new();
        let mut failures = Vec::new();
        let sources = self.sources();
        let mut source_index = 0;
        if let Some(prowlarr) = &self.config.prowlarr {
            match self
                .prowlarr(&prowlarr.url, &prowlarr.api_key, &query, category)
                .await
            {
                Ok(results) => found.extend(results),
                Err(error) => failures.push((sources[source_index].clone(), error)),
            }
            source_index += 1;
        }
        for feed in &self.config.torznab_feeds {
            match self.torznab(feed, &query, category).await {
                Ok(results) => found.extend(results),
                Err(error) => failures.push((sources[source_index].clone(), error)),
            }
            source_index += 1;
        }
        (found, failures)
    }

    async fn prowlarr(
        &self,
        base: &str,
        key: &Secret,
        query: &str,
        category: u32,
    ) -> Result<Vec<Found>, SearchError> {
        let url = format!(
            "{base}/api/v1/search?query={}&type=search&categories={category}&limit={RESULTS_PER_SOURCE}",
            encode(query)
        );
        let response = self
            .prowlarr_http
            .get(url)
            .header("X-Api-Key", key.expose())
            .send()
            .await
            .map_err(|error| SearchError::Unreachable(without_url(&error)))?;
        if matches!(
            response.status(),
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN
        ) {
            return Err(SearchError::Refused);
        }
        if !response.status().is_success() {
            return Err(SearchError::Unreachable(format!(
                "status {}",
                response.status()
            )));
        }
        let body = read_limited(response).await?;
        parse_prowlarr(&body)
    }

    /// Asks Prowlarr who it is, with the key. Returns its version.
    pub async fn check_prowlarr(&self) -> Result<Option<String>, SearchError> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Status {
            app_name: String,
            version: Option<String>,
        }
        let Some(prowlarr) = &self.config.prowlarr else {
            return Ok(None);
        };
        let response = self
            .prowlarr_http
            .get(format!("{}/api/v1/system/status", prowlarr.url))
            .header("X-Api-Key", prowlarr.api_key.expose())
            .send()
            .await
            .map_err(|error| SearchError::Unreachable(without_url(&error)))?;
        let body = read_checked(response).await?;
        let status: Status = serde_json::from_slice(&body)
            .map_err(|error| SearchError::Unreadable(error.to_string()))?;
        if status.app_name != "Prowlarr" {
            return Err(SearchError::Unreadable("another application".to_owned()));
        }
        Ok(status.version)
    }

    /// An empty search on every Torznab feed, which each checks its key for.
    pub async fn check_feeds(&self) -> Result<(), SearchError> {
        for feed in &self.config.torznab_feeds {
            let url = with_parameter(feed.expose(), "t", "search");
            let url = with_parameter(&url, "limit", "1");
            let response = self.get_past_challenge(&self.http, &url).await?;
            let body = read_checked(response).await?;
            let text = String::from_utf8_lossy(&body);
            parse_torznab(&text, "")?;
            if !text.contains("<rss") {
                return Err(SearchError::Unreadable("not a feed".to_owned()));
            }
        }
        Ok(())
    }

    /// Asks FlareSolverr for its sessions: the cheapest command it has.
    pub async fn check_flaresolverr(&self) -> Result<Option<String>, SearchError> {
        #[derive(Deserialize)]
        struct Answer {
            status: String,
            version: Option<String>,
        }
        let Some(url) = &self.config.flaresolverr_url else {
            return Ok(None);
        };
        let response = self
            .flaresolverr
            .post(format!("{url}/v1"))
            .json(&serde_json::json!({ "cmd": "sessions.list" }))
            .send()
            .await
            .map_err(|error| SearchError::Unreachable(without_url(&error)))?;
        let body = read_checked(response).await?;
        let answer: Answer = serde_json::from_slice(&body)
            .map_err(|error| SearchError::Unreadable(error.to_string()))?;
        if answer.status == "ok" {
            Ok(answer.version)
        } else {
            Err(SearchError::Unreadable("an error".to_owned()))
        }
    }

    async fn torznab(
        &self,
        feed: &Secret,
        query: &str,
        category: u32,
    ) -> Result<Vec<Found>, SearchError> {
        let url = with_parameter(feed.expose(), "t", "search");
        let url = with_parameter(&url, "q", query);
        let url = with_parameter(&url, "cat", &category.to_string());
        let url = with_parameter(&url, "limit", &RESULTS_PER_SOURCE.to_string());
        let body = self.fetch(&url).await?;
        let text = String::from_utf8_lossy(&body);
        parse_torznab(&text, &host_of(feed.expose()))
    }

    /// GETs a URL; behind a challenge page, again with FlareSolverr's
    /// cookies when FlareSolverr is set up.
    pub async fn fetch(&self, url: &str) -> Result<Vec<u8>, SearchError> {
        check_and_read(self.get_past_challenge(&self.http, url).await?).await
    }

    /// The torrent behind a download link: the file, or the magnet link the
    /// source redirects to.
    pub async fn fetch_torrent(&self, url: &str) -> Result<Torrent, SearchError> {
        let response = self.get_past_challenge(&self.torrent_http, url).await?;
        if response.status().is_redirection() {
            let location = response
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|value| value.to_str().ok())
                .filter(|location| location.starts_with("magnet:"))
                .ok_or_else(|| {
                    SearchError::Unreadable("a redirect that is not a magnet link".to_owned())
                })?;
            return Ok(Torrent::Magnet(location.to_owned()));
        }
        let body = check_and_read(response).await?;
        if body.len() > MAX_TORRENT_BYTES || body.first() != Some(&b'd') {
            return Err(SearchError::Unreadable("not a torrent file".to_owned()));
        }
        Ok(Torrent::File(body))
    }

    async fn get_past_challenge(
        &self,
        client: &reqwest::Client,
        url: &str,
    ) -> Result<reqwest::Response, SearchError> {
        let host = host_of(url);
        let cached = self
            .solved
            .lock()
            .expect("never poisoned")
            .get(&host)
            .filter(|solved| solved.solved_at.elapsed() < SOLVED_COOKIES_LIFETIME)
            .cloned();
        let response = get_with(client, url, cached.as_ref()).await?;
        let is_challenge = matches!(
            response.status(),
            StatusCode::FORBIDDEN | StatusCode::SERVICE_UNAVAILABLE
        );
        if !is_challenge {
            return Ok(response);
        }
        let Some(flaresolverr) = &self.config.flaresolverr_url else {
            return Ok(response);
        };
        let solved = self.solve(flaresolverr, url).await?;
        self.solved
            .lock()
            .expect("never poisoned")
            .insert(host, solved.clone());
        get_with(client, url, Some(&solved)).await
    }

    async fn solve(&self, flaresolverr: &str, url: &str) -> Result<SolvedCookies, SearchError> {
        let answer: FlareSolverrAnswer = self
            .flaresolverr
            .post(format!("{flaresolverr}/v1"))
            .json(&serde_json::json!({
                "cmd": "request.get",
                "url": url,
                "maxTimeout": FLARESOLVERR_TIMEOUT_MS,
                "returnOnlyCookies": true,
            }))
            .send()
            .await
            .map_err(|error| {
                SearchError::Unreachable(format!("FlareSolverr: {}", without_url(&error)))
            })?
            .json()
            .await
            .map_err(|error| SearchError::Unreadable(format!("FlareSolverr: {error}")))?;
        let solution = match (answer.status.as_str(), answer.solution) {
            ("ok", Some(solution)) => solution,
            _ => {
                return Err(SearchError::Unreachable(format!(
                    "FlareSolverr could not pass the challenge: {}",
                    answer.message
                )));
            }
        };
        let cookie_header = solution
            .cookies
            .iter()
            .map(|cookie| format!("{}={}", cookie.name, cookie.value))
            .collect::<Vec<_>>()
            .join("; ");
        Ok(SolvedCookies {
            cookie_header,
            user_agent: solution.user_agent,
            solved_at: Instant::now(),
        })
    }
}

async fn get_with(
    client: &reqwest::Client,
    url: &str,
    solved: Option<&SolvedCookies>,
) -> Result<reqwest::Response, SearchError> {
    let mut request = client.get(url);
    if let Some(solved) = solved {
        request = request
            .header(reqwest::header::COOKIE, &solved.cookie_header)
            .header(reqwest::header::USER_AGENT, &solved.user_agent);
    }
    request
        .send()
        .await
        .map_err(|error| SearchError::Unreachable(without_url(&error)))
}

/// reqwest errors print the URL, which can hold a key: say only what
/// kind of failure it was.
pub fn without_url(error: &reqwest::Error) -> String {
    if error.is_timeout() {
        "timed out".to_owned()
    } else if error.is_connect() {
        "could not connect".to_owned()
    } else if error.is_decode() || error.is_body() {
        "the answer broke off".to_owned()
    } else {
        "request failed".to_owned()
    }
}

async fn check_and_read(response: reqwest::Response) -> Result<Vec<u8>, SearchError> {
    if matches!(response.status(), StatusCode::UNAUTHORIZED) {
        return Err(SearchError::Refused);
    }
    if !response.status().is_success() {
        return Err(SearchError::Unreachable(format!(
            "status {}",
            response.status()
        )));
    }
    read_limited(response).await
}

async fn read_limited(mut response: reqwest::Response) -> Result<Vec<u8>, SearchError> {
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|error| SearchError::Unreachable(without_url(&error)))?
    {
        if body.len() + chunk.len() > MAX_RESPONSE_BYTES {
            return Err(SearchError::Unreadable(
                "the answer is too large".to_owned(),
            ));
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FEED: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0" xmlns:torznab="http://torznab.com/schemas/2015/feed">
  <channel>
    <item>
      <title>Celeste-PLAZA</title>
      <guid>https://indexer.example/details/1</guid>
      <jackettindexer id="example">Example</jackettindexer>
      <pubDate>Mon, 25 Jan 2021 10:00:00 +0000</pubDate>
      <size>1200000000</size>
      <link>https://indexer.example/dl/1?passkey=k</link>
      <enclosure url="https://indexer.example/dl/1?passkey=k" length="1200000000" type="application/x-bittorrent" />
      <torznab:attr name="seeders" value="42" />
      <torznab:attr name="peers" value="50" />
    </item>
    <item>
      <title>Celeste &amp; Friends v1.4 [GOG]</title>
      <guid>2</guid>
      <torznab:attr name="magneturl" value="magnet:?xt=urn:btih:abc" />
      <torznab:attr name="size" value="900" />
    </item>
    <item>
      <title>No way to download it</title>
    </item>
  </channel>
</rss>"#;

    #[test]
    fn reads_torznab_items() {
        let found = parse_torznab(FEED, "jackett:9117").unwrap();
        assert_eq!(found.len(), 2, "an item without a link is skipped");
        assert_eq!(found[0].title, "Celeste-PLAZA");
        assert_eq!(found[0].source, "Example");
        assert_eq!(found[0].seeders, Some(42));
        assert_eq!(found[0].size_bytes, Some(1_200_000_000));
        assert_eq!(found[0].published_at, Some(1_611_568_800));
        assert!(matches!(found[0].download, Download::TorrentUrl(_)));
        assert_eq!(found[1].title, "Celeste & Friends v1.4 [GOG]");
        assert_eq!(found[1].source, "jackett:9117");
        assert_eq!(
            found[1].download,
            Download::Magnet("magnet:?xt=urn:btih:abc".to_owned())
        );
        assert_eq!(found[1].size_bytes, Some(900));
    }

    #[test]
    fn reads_prowlarr_results() {
        let body = br#"[
          {"guid":"https://indexer.example/t/1","title":"Celeste-PLAZA","size":1200000000,
           "seeders":42,"leechers":3,"indexer":"Example","indexerId":4,
           "publishDate":"2021-01-25T10:00:00Z",
           "downloadUrl":"http://prowlarr:9696/4/download?apikey=k&link=x","protocol":"torrent"},
          {"guid":"2","title":"Celeste [GOG]","magnetUrl":"magnet:?xt=urn:btih:abc","protocol":"torrent",
           "seeders":null},
          {"guid":"3","title":"Celeste NZB","downloadUrl":"http://prowlarr/nzb","protocol":"usenet"},
          {"guid":"4","title":"Celeste, no link","protocol":"torrent"}
        ]"#;
        let found = parse_prowlarr(body).unwrap();
        assert_eq!(found.len(), 2, "usenet and linkless releases are skipped");
        assert_eq!(found[0].source, "Example");
        assert_eq!(found[0].seeders, Some(42));
        assert_eq!(found[0].published_at, Some(1_611_568_800));
        assert!(matches!(found[0].download, Download::TorrentUrl(_)));
        assert_eq!(found[1].seeders, None);
        assert!(matches!(found[1].download, Download::Magnet(_)));
        assert!(
            !format!("{:?}", found[0]).contains("apikey"),
            "links never print"
        );
    }

    #[test]
    fn reads_torznab_errors() {
        let refused =
            r#"<?xml version="1.0"?><error code="100" description="Incorrect user credentials"/>"#;
        assert!(matches!(
            parse_torznab(refused, "x"),
            Err(SearchError::Refused)
        ));
        let other = r#"<error code="201" description="Incorrect parameter"/>"#;
        assert!(matches!(
            parse_torznab(other, "x"),
            Err(SearchError::Unreadable(_))
        ));
    }

    #[test]
    fn reads_dates() {
        assert_eq!(parse_date("2021-01-25T10:00:00Z"), Some(1_611_568_800));
        assert_eq!(
            parse_date("Mon, 25 Jan 2021 10:00:00 +0000"),
            Some(1_611_568_800)
        );
        assert_eq!(parse_date("soon"), None);
    }

    #[test]
    fn builds_queries_and_hosts() {
        assert_eq!(
            query_for("The Witcher 3: Wild Hunt"),
            "The Witcher 3 Wild Hunt"
        );
        assert_eq!(query_for("Marvel's Spider-Man™"), "Marvels Spider Man");
        assert_eq!(
            host_of("http://jackett:9117/api/v2.0/x?apikey=secret"),
            "jackett:9117"
        );
        assert_eq!(
            with_parameter("http://a/api?apikey=k", "q", "Celeste & co"),
            "http://a/api?apikey=k&q=Celeste%20%26%20co"
        );
        assert_eq!(categories(Platform::Pc), CATEGORY_PC);
        assert_eq!(categories(Platform::Switch), CATEGORY_CONSOLE);
    }
}
