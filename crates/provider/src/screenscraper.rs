//! The ScreenScraper client (section 8.16). The Depot makes every request
//! with the accounts from its config; launchers get media ids, and the
//! Depot fetches and keeps each file the first time someone opens it.
//!
//! Account values travel only in ScreenScraper's query strings. They are
//! removed from media URLs before those are stored, and errors are logged
//! without their URL.

use std::time::{Duration, Instant};

use patina_core::scans::{ScanFormat, ScanKind, ScanUnavailable};
use reqwest::{StatusCode, Url};
use serde::Deserialize;
use tokio::sync::Mutex;

use crate::config::ScreenScraperConfig;
use crate::redirects;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const LOOKUP_TIMEOUT: Duration = Duration::from_secs(60);
const MEDIA_TIMEOUT: Duration = Duration::from_secs(300);
/// ScreenScraper asks for slow clients; one request at a time, spaced.
const REQUEST_SPACING: Duration = Duration::from_millis(1200);
const SOFTNAME: &str = concat!("Patina-", env!("CARGO_PKG_VERSION"));
const MAX_LOOKUP_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_IMAGE_BYTES: u64 = 32 * 1024 * 1024;
pub const MAX_MANUAL_BYTES: u64 = 300 * 1024 * 1024;
const MAX_MEDIA_PER_GAME: usize = 80;
const ACCOUNT_PARAMETERS: [&str; 6] = [
    "devid",
    "devpassword",
    "softname",
    "ssid",
    "sspassword",
    "output",
];
/// Title regions in the order a name is picked.
const TITLE_REGIONS: [&str; 5] = ["wor", "us", "eu", "ss", "jp"];
const MAX_REGION_CHARS: usize = 8;

/// One request at a time, at most one every [`REQUEST_SPACING`].
#[derive(Default)]
pub struct Throttle(Mutex<Option<Instant>>);

impl Throttle {
    async fn turn(&self) -> tokio::sync::MutexGuard<'_, Option<Instant>> {
        let mut last = self.0.lock().await;
        if let Some(previous) = *last {
            tokio::time::sleep_until((previous + REQUEST_SPACING).into()).await;
        }
        *last = Some(Instant::now());
        last
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundMedia {
    pub kind: ScanKind,
    pub region: String,
    pub format: ScanFormat,
    /// Without account values.
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lookup {
    Found {
        title: String,
        media: Vec<FoundMedia>,
    },
    NotFound,
    Unavailable(ScanUnavailable),
}

#[derive(Debug, thiserror::Error)]
pub enum ScreenScraperError {
    #[error("ScreenScraper could not be reached: {0}")]
    Network(reqwest::Error),
    #[error("ScreenScraper sent something unexpected")]
    Unexpected,
    #[error("the media is missing or not the format it claims")]
    BadMedia,
    #[error("the media is larger than allowed")]
    TooLarge,
    #[error("ScreenScraper is unavailable: {0:?}")]
    Unavailable(ScanUnavailable),
    #[error("storing the media failed: {0}")]
    Io(#[from] std::io::Error),
}

impl From<reqwest::Error> for ScreenScraperError {
    fn from(error: reqwest::Error) -> Self {
        // The URL holds account values.
        Self::Network(error.without_url())
    }
}

pub struct GameFile<'a> {
    pub system_id: u32,
    pub rom_crc32: &'a str,
    pub size_bytes: u64,
    pub file_name: &'a str,
    pub serial: Option<&'a str>,
}

fn http(timeout: Duration) -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent(SOFTNAME)
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(timeout)
        // Every address holds the account's passwords.
        .referer(false)
        .redirect(redirects::only(|from, to| {
            from.origin() == to.origin() || is_screenscraper(to)
        }))
        .build()
        .expect("a client with static settings builds")
}

fn with_accounts(url: &mut Url, config: &ScreenScraperConfig) {
    url.query_pairs_mut()
        .append_pair("devid", &config.dev_id)
        .append_pair("devpassword", config.dev_password.expose())
        .append_pair("softname", SOFTNAME)
        .append_pair("ssid", &config.user)
        .append_pair("sspassword", config.password.expose());
}

/// ScreenScraper's hosts over HTTPS, or the configured API's own origin
/// (tests); never anything else, so a stored URL cannot point inside the
/// Depot's network.
pub fn is_allowed_media_url(url: &Url, config: &ScreenScraperConfig) -> bool {
    if !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    let is_api_origin = Url::parse(&config.api_url).is_ok_and(|api| api.origin() == url.origin());
    is_screenscraper(url) || is_api_origin
}

fn is_screenscraper(url: &Url) -> bool {
    url.scheme() == "https"
        && url.port().is_none()
        && url
            .host_str()
            .is_some_and(|host| host == "screenscraper.fr" || host.ends_with(".screenscraper.fr"))
}

/// The media URL without account values, or `None` when it is not one the
/// Depot will fetch.
pub fn stored_media_url(raw: &str, config: &ScreenScraperConfig) -> Option<String> {
    let mut url = Url::parse(raw).ok()?;
    if !is_allowed_media_url(&url, config) {
        return None;
    }
    let kept: Vec<(String, String)> = url
        .query_pairs()
        .filter(|(name, _)| !ACCOUNT_PARAMETERS.contains(&name.as_ref()))
        .map(|(name, value)| (name.into_owned(), value.into_owned()))
        .collect();
    url.set_query(None);
    if !kept.is_empty() {
        url.query_pairs_mut().extend_pairs(kept);
    }
    url.set_fragment(None);
    Some(url.into())
}

#[derive(Deserialize)]
struct Envelope {
    response: Option<Response>,
}

#[derive(Deserialize)]
struct Response {
    jeu: Option<Game>,
}

#[derive(Deserialize)]
struct Game {
    #[serde(default)]
    noms: Vec<Name>,
    #[serde(default)]
    medias: Vec<Media>,
}

#[derive(Deserialize)]
struct Name {
    region: Option<String>,
    text: String,
}

#[derive(Deserialize)]
struct Media {
    #[serde(rename = "type")]
    kind: String,
    region: Option<String>,
    url: String,
    format: Option<String>,
}

fn title(names: &[Name]) -> Option<String> {
    let by_region = TITLE_REGIONS.iter().find_map(|region| {
        names
            .iter()
            .find(|name| name.region.as_deref() == Some(region))
    });
    by_region
        .or_else(|| names.first())
        .map(|name| name.text.trim().to_owned())
        .filter(|text| !text.is_empty())
}

fn clean_region(region: Option<&str>) -> String {
    let region = region.unwrap_or("wor").trim();
    let is_code = !region.is_empty()
        && region.len() <= MAX_REGION_CHARS
        && region
            .chars()
            .all(|character| character.is_ascii_alphanumeric());
    if is_code {
        region.to_ascii_lowercase()
    } else {
        "wor".to_owned()
    }
}

/// Reads a `jeuInfos` JSON answer.
pub fn parse_game(body: &[u8], config: &ScreenScraperConfig) -> Option<Lookup> {
    let envelope: Envelope = serde_json::from_slice(body).ok()?;
    let Some(game) = envelope.response.and_then(|response| response.jeu) else {
        return Some(Lookup::NotFound);
    };
    let title = title(&game.noms)?;
    let mut media: Vec<FoundMedia> = Vec::new();
    for item in game.medias {
        let Some(kind) = ScanKind::from_screenscraper(&item.kind) else {
            continue;
        };
        let Some(format) = item.format.as_deref().and_then(ScanFormat::parse) else {
            continue;
        };
        let is_manual = kind == ScanKind::Manual;
        if is_manual != (format == ScanFormat::Pdf) {
            continue;
        }
        let Some(url) = stored_media_url(&item.url, config) else {
            continue;
        };
        let region = clean_region(item.region.as_deref());
        let is_known = media
            .iter()
            .any(|found| found.kind == kind && found.region == region);
        if is_known {
            continue;
        }
        media.push(FoundMedia {
            kind,
            region,
            format,
            url,
        });
        if media.len() == MAX_MEDIA_PER_GAME {
            break;
        }
    }
    Some(Lookup::Found { title, media })
}

/// ScreenScraper's refusals, from the status and, on older answers, from
/// a plain-text body.
fn refusal(status: StatusCode, body: &[u8]) -> Option<Lookup> {
    let unavailable = |reason| Some(Lookup::Unavailable(reason));
    match status.as_u16() {
        404 => return Some(Lookup::NotFound),
        429 | 401 | 423 => return unavailable(ScanUnavailable::Closed),
        430 | 431 => return unavailable(ScanUnavailable::QuotaReached),
        403 | 426 => return unavailable(ScanUnavailable::Refused),
        _ => {}
    }
    let text = String::from_utf8_lossy(body);
    if text.contains("non trouvée") {
        Some(Lookup::NotFound)
    } else if text.contains("quota") {
        unavailable(ScanUnavailable::QuotaReached)
    } else if text.contains("blacklist") || text.contains("Erreur de login") {
        unavailable(ScanUnavailable::Refused)
    } else if text.contains("ferm") || text.contains("closed") {
        unavailable(ScanUnavailable::Closed)
    } else {
        None
    }
}

async fn read_capped(
    response: reqwest::Response,
    max_bytes: usize,
) -> Result<Vec<u8>, ScreenScraperError> {
    use futures_util::StreamExt;

    if response
        .content_length()
        .is_some_and(|length| length > max_bytes as u64)
    {
        return Err(ScreenScraperError::TooLarge);
    }
    let mut body = Vec::new();
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk?;
        if body.len() + chunk.len() > max_bytes {
            return Err(ScreenScraperError::TooLarge);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

/// Asks for the user's own account, to test all four values.
pub async fn check(config: &ScreenScraperConfig) -> Result<(), ScreenScraperError> {
    let mut url = Url::parse(&format!("{}/ssuserInfos.php", config.api_url))
        .map_err(|_| ScreenScraperError::Unexpected)?;
    with_accounts(&mut url, config);
    url.query_pairs_mut().append_pair("output", "json");
    let response = http(LOOKUP_TIMEOUT).get(url).send().await?;
    let status = response.status();
    let body = read_capped(response, MAX_LOOKUP_BYTES).await?;
    match refusal(status, &body) {
        Some(Lookup::Unavailable(reason)) => return Err(ScreenScraperError::Unavailable(reason)),
        Some(_) => return Err(ScreenScraperError::Unexpected),
        None => {}
    }
    if status.is_server_error() {
        return Err(ScreenScraperError::Unavailable(ScanUnavailable::Closed));
    }
    let answer: serde_json::Value =
        serde_json::from_slice(&body).map_err(|_| ScreenScraperError::Unexpected)?;
    let has_user = answer
        .pointer("/response/ssuser/id")
        .and_then(serde_json::Value::as_str)
        .is_some_and(|id| !id.is_empty());
    if has_user {
        Ok(())
    } else {
        Err(ScreenScraperError::Unexpected)
    }
}

pub async fn look_up(
    config: &ScreenScraperConfig,
    throttle: &Throttle,
    file: &GameFile<'_>,
) -> Result<Lookup, ScreenScraperError> {
    let mut url = Url::parse(&format!("{}/jeuInfos.php", config.api_url))
        .map_err(|_| ScreenScraperError::Unexpected)?;
    with_accounts(&mut url, config);
    url.query_pairs_mut()
        .append_pair("output", "json")
        .append_pair("systemeid", &file.system_id.to_string())
        .append_pair("romtype", "rom")
        .append_pair("crc", &file.rom_crc32.to_ascii_uppercase())
        .append_pair("romnom", file.file_name)
        .append_pair("romtaille", &file.size_bytes.to_string());
    if let Some(serial) = file.serial {
        url.query_pairs_mut().append_pair("serialnum", serial);
    }
    let response = {
        let _turn = throttle.turn().await;
        http(LOOKUP_TIMEOUT).get(url).send().await?
    };
    let status = response.status();
    let body = read_capped(response, MAX_LOOKUP_BYTES).await?;
    if let Some(refused) = refusal(status, &body) {
        return Ok(refused);
    }
    if !status.is_success() {
        tracing::warn!(%status, "ScreenScraper answered a lookup with an error");
        return Ok(Lookup::Unavailable(ScanUnavailable::Closed));
    }
    parse_game(&body, config).ok_or(ScreenScraperError::Unexpected)
}

/// Downloads a stored media URL into `destination`, checking it is the
/// format it claims.
pub async fn download(
    config: &ScreenScraperConfig,
    throttle: &Throttle,
    stored_url: &str,
    format: ScanFormat,
    destination: &std::path::Path,
) -> Result<u64, ScreenScraperError> {
    use futures_util::StreamExt;
    use tokio::io::AsyncWriteExt;

    let mut url = Url::parse(stored_url).map_err(|_| ScreenScraperError::BadMedia)?;
    if !is_allowed_media_url(&url, config) {
        return Err(ScreenScraperError::BadMedia);
    }
    with_accounts(&mut url, config);
    let max_bytes = if format == ScanFormat::Pdf {
        MAX_MANUAL_BYTES
    } else {
        MAX_IMAGE_BYTES
    };
    let _turn = throttle.turn().await;
    let response = http(MEDIA_TIMEOUT).get(url).send().await?;
    let status = response.status();
    if !status.is_success() {
        if let Some(Lookup::Unavailable(reason)) = refusal(status, &[]) {
            return Err(ScreenScraperError::Unavailable(reason));
        }
        return Err(ScreenScraperError::BadMedia);
    }
    if response
        .content_length()
        .is_some_and(|length| length > max_bytes)
    {
        return Err(ScreenScraperError::TooLarge);
    }
    let mut file = tokio::fs::File::create(destination).await?;
    let mut received: u64 = 0;
    let mut start: Vec<u8> = Vec::new();
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk?;
        received += chunk.len() as u64;
        if received > max_bytes {
            return Err(ScreenScraperError::TooLarge);
        }
        if start.len() < 8 {
            start.extend(chunk.iter().take(8 - start.len()));
        }
        file.write_all(&chunk).await?;
    }
    file.flush().await?;
    // "NOMEDIA" and other text answers are not images.
    if !format.matches(&start) {
        return Err(ScreenScraperError::BadMedia);
    }
    Ok(received)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Secret;

    fn config() -> ScreenScraperConfig {
        ScreenScraperConfig {
            dev_id: "patina-dev".to_owned(),
            dev_password: Secret::new("fake-dev-password"),
            user: "owner".to_owned(),
            password: Secret::new("fake-user-password"),
            api_url: "https://api.screenscraper.fr/api2".to_owned(),
        }
    }

    #[test]
    fn stored_urls_lose_account_values_and_stay_on_screenscraper() {
        let raw = "https://neoclone.screenscraper.fr/api2/mediaJeu.php?devid=x&devpassword=y\
                   &softname=z&ssid=owner&sspassword=secret&systemeid=4&jeuid=3&media=box-2D(us)";
        let stored = stored_media_url(raw, &config()).unwrap();
        assert!(!stored.contains("secret") && !stored.contains("devpassword"));
        assert!(stored.contains("jeuid=3") && stored.contains("media=box-2D%28us%29"));
        assert!(stored_media_url("http://neoclone.screenscraper.fr/a.png", &config()).is_none());
        assert!(
            stored_media_url("https://screenscraper.fr.evil.example/a.png", &config()).is_none()
        );
        assert!(stored_media_url("https://127.0.0.1/a.png", &config()).is_none());
        assert!(stored_media_url("https://user@www.screenscraper.fr/a.png", &config()).is_none());
    }

    #[test]
    fn games_keep_known_media_once_per_kind_and_region() {
        let body = serde_json::json!({
            "header": { "success": "true" },
            "response": { "jeu": {
                "noms": [
                    { "region": "jp", "text": "Chrono Trigger JP" },
                    { "region": "us", "text": "Chrono Trigger" }
                ],
                "medias": [
                    { "type": "box-2D", "region": "us", "format": "png",
                      "url": "https://neoclone.screenscraper.fr/api2/mediaJeu.php?devid=x&jeuid=3&media=box-2D(us)" },
                    { "type": "box-2D", "region": "us", "format": "png",
                      "url": "https://neoclone.screenscraper.fr/api2/mediaJeu.php?jeuid=3&media=box-2D(us)&again=1" },
                    { "type": "manuel", "region": "us", "format": "pdf",
                      "url": "https://neoclone.screenscraper.fr/api2/mediaManuelJeu.php?jeuid=3&media=manuel(us)" },
                    { "type": "manuel", "region": "eu", "format": "png",
                      "url": "https://neoclone.screenscraper.fr/x.png" },
                    { "type": "ss", "region": "us", "format": "png",
                      "url": "https://neoclone.screenscraper.fr/ss.png" },
                    { "type": "box-2D-back", "region": "../../x", "format": "jpg",
                      "url": "https://neoclone.screenscraper.fr/back.jpg" }
                ]
            }}
        });
        let Some(Lookup::Found { title, media }) =
            parse_game(body.to_string().as_bytes(), &config())
        else {
            panic!("the game is found");
        };
        assert_eq!(title, "Chrono Trigger");
        let kinds: Vec<(ScanKind, &str)> = media
            .iter()
            .map(|found| (found.kind, found.region.as_str()))
            .collect();
        assert_eq!(
            kinds,
            [
                (ScanKind::BoxFront, "us"),
                (ScanKind::Manual, "us"),
                (ScanKind::BoxBack, "wor")
            ]
        );
        assert!(media.iter().all(|found| !found.url.contains("devid")));
    }

    #[test]
    fn refusals_map_to_reasons() {
        assert_eq!(refusal(StatusCode::NOT_FOUND, b""), Some(Lookup::NotFound));
        assert_eq!(
            refusal(StatusCode::from_u16(430).unwrap(), b""),
            Some(Lookup::Unavailable(ScanUnavailable::QuotaReached))
        );
        assert_eq!(
            refusal(
                StatusCode::OK,
                "Erreur : Rom/Iso/Dossier non trouvée !".as_bytes()
            ),
            Some(Lookup::NotFound)
        );
        assert_eq!(refusal(StatusCode::OK, b"{\"response\":{}}"), None);
    }
}
