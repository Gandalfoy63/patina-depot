//! Depot configuration, read once at each start through a lookup: what the
//! owner saved in the admin page first, then the environment (`settings`).
//! Both obey the rules here.
//!
//! Every variable is listed in `.env.example`. Errors name the variables that
//! are missing or invalid, never their values, because some of them are
//! secrets.

use std::env::VarError;
use std::fmt;
use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;

use patina_core::depot_settings::SettingService;
use tracing_subscriber::EnvFilter;

pub(crate) const BIND_ADDR: &str = "PATINA_DEPOT_BIND_ADDR";
/// Holds the key that encrypts saved secrets, instead of the data folder.
pub(crate) const SETTINGS_KEY_FILE: &str = "PATINA_DEPOT_SETTINGS_KEY_FILE";
pub(crate) const LOG_FILTER: &str = "PATINA_DEPOT_LOG";
pub(crate) const DATA_DIR: &str = "PATINA_DEPOT_DATA_DIR";
pub(crate) const STORAGE_PATHS: &str = "PATINA_DEPOT_STORAGE_PATHS";
pub(crate) const PUBLIC_URL: &str = "PATINA_DEPOT_PUBLIC_URL";
pub(crate) const TLS_CERT_FILE: &str = "PATINA_DEPOT_TLS_CERT_FILE";
pub(crate) const TLS_KEY_FILE: &str = "PATINA_DEPOT_TLS_KEY_FILE";
pub(crate) const TRUSTED_PROXY: &str = "PATINA_DEPOT_TRUSTED_PROXY";
pub(crate) const ADMIN_DIR: &str = "PATINA_DEPOT_ADMIN_DIR";
pub(crate) const IMPORT_DIR: &str = "PATINA_DEPOT_IMPORT_DIR";
pub(crate) const RELEASED_DIR: &str = "PATINA_DEPOT_RELEASED_DIR";
pub(crate) const TOOLS_DIR: &str = "PATINA_DEPOT_TOOLS_DIR";
pub(crate) const FINISHED_DIR: &str = "PATINA_DEPOT_FINISHED_DIR";
/// The one tree of shares the owner lets the Depot browse.
pub(crate) const SHARES_DIR: &str = "PATINA_DEPOT_SHARES_DIR";
/// Used when nothing is set and the container has it.
const DEFAULT_SHARES_DIR: &str = "/shares";
pub(crate) const MAX_IMPORT_GB: &str = "PATINA_DEPOT_MAX_IMPORT_GB";
pub(crate) const DEFAULT_MAX_IMPORT_GB: u64 = 256;
pub(crate) const MAX_MAX_IMPORT_GB: u64 = 16 * 1024;
const BYTES_PER_GB: u64 = 1_000_000_000;
pub(crate) const SHARED_UPLOAD_GB: &str = "PATINA_DEPOT_SHARED_UPLOAD_GB";
pub(crate) const MAX_SHARED_UPLOAD_GB: u64 = 16 * 1024;
pub(crate) const BACKUP_DIR: &str = "PATINA_DEPOT_BACKUP_DIR";
pub(crate) const BACKUP_INTERVAL_HOURS: &str = "PATINA_DEPOT_BACKUP_INTERVAL_HOURS";
pub(crate) const BACKUP_KEEP: &str = "PATINA_DEPOT_BACKUP_KEEP";

pub(crate) const DEFAULT_BACKUP_INTERVAL_HOURS: u32 = 24;
pub(crate) const MAX_BACKUP_INTERVAL_HOURS: u32 = 24 * 30;
pub(crate) const DEFAULT_BACKUP_KEEP: u32 = 7;
pub(crate) const MAX_BACKUP_KEEP: u32 = 365;

pub(crate) const PROWLARR_URL: &str = "PATINA_DEPOT_PROWLARR_URL";
pub(crate) const PROWLARR_API_KEY: &str = "PATINA_DEPOT_PROWLARR_API_KEY";
pub(crate) const PROWLARR_API_KEY_FILE: &str = "PATINA_DEPOT_PROWLARR_API_KEY_FILE";
pub(crate) const TORZNAB_URLS: &str = "PATINA_DEPOT_TORZNAB_URLS";
pub(crate) const TORZNAB_URLS_FILE: &str = "PATINA_DEPOT_TORZNAB_URLS_FILE";
pub(crate) const FLARESOLVERR_URL: &str = "PATINA_DEPOT_FLARESOLVERR_URL";
pub(crate) const QBITTORRENT_URL: &str = "PATINA_DEPOT_QBITTORRENT_URL";
pub(crate) const QBITTORRENT_API_KEY: &str = "PATINA_DEPOT_QBITTORRENT_API_KEY";
pub(crate) const QBITTORRENT_API_KEY_FILE: &str = "PATINA_DEPOT_QBITTORRENT_API_KEY_FILE";
pub(crate) const QBITTORRENT_USERNAME: &str = "PATINA_DEPOT_QBITTORRENT_USERNAME";
pub(crate) const QBITTORRENT_PASSWORD: &str = "PATINA_DEPOT_QBITTORRENT_PASSWORD";
pub(crate) const QBITTORRENT_PASSWORD_FILE: &str = "PATINA_DEPOT_QBITTORRENT_PASSWORD_FILE";
pub(crate) const QBITTORRENT_CATEGORY: &str = "PATINA_DEPOT_QBITTORRENT_CATEGORY";
pub(crate) const DOWNLOADS_PATH_MAP: &str = "PATINA_DEPOT_DOWNLOADS_PATH_MAP";

pub(crate) const DISCORD_CLIENT_ID: &str = "PATINA_DEPOT_DISCORD_CLIENT_ID";
pub(crate) const DISCORD_CLIENT_SECRET: &str = "PATINA_DEPOT_DISCORD_CLIENT_SECRET";
pub(crate) const DISCORD_CLIENT_SECRET_FILE: &str = "PATINA_DEPOT_DISCORD_CLIENT_SECRET_FILE";
pub(crate) const DISCORD_BOT_TOKEN: &str = "PATINA_DEPOT_DISCORD_BOT_TOKEN";
pub(crate) const DISCORD_BOT_TOKEN_FILE: &str = "PATINA_DEPOT_DISCORD_BOT_TOKEN_FILE";
pub(crate) const DISCORD_API: &str = "https://discord.com/api/v10";
const DISCORD_AUTHORIZE: &str = "https://discord.com/oauth2/authorize";
/// Discord ids are snowflakes: up to 20 digits.
const MAX_SNOWFLAKE_DIGITS: usize = 20;

pub(crate) const WAKE_ON_LAN: &str = "PATINA_DEPOT_WAKE_ON_LAN";
pub(crate) const WAKE_ON_LAN_BROADCAST: &str = "PATINA_DEPOT_WAKE_ON_LAN_BROADCAST";
const DEFAULT_WAKE_BROADCAST: std::net::Ipv4Addr = std::net::Ipv4Addr::BROADCAST;

pub(crate) const SCREENSCRAPER_DEV_ID: &str = "PATINA_DEPOT_SCREENSCRAPER_DEV_ID";
pub(crate) const SCREENSCRAPER_DEV_PASSWORD: &str = "PATINA_DEPOT_SCREENSCRAPER_DEV_PASSWORD";
pub(crate) const SCREENSCRAPER_DEV_PASSWORD_FILE: &str =
    "PATINA_DEPOT_SCREENSCRAPER_DEV_PASSWORD_FILE";
pub(crate) const SCREENSCRAPER_USER: &str = "PATINA_DEPOT_SCREENSCRAPER_USER";
pub(crate) const SCREENSCRAPER_PASSWORD: &str = "PATINA_DEPOT_SCREENSCRAPER_PASSWORD";
pub(crate) const SCREENSCRAPER_PASSWORD_FILE: &str = "PATINA_DEPOT_SCREENSCRAPER_PASSWORD_FILE";
const SCREENSCRAPER_API: &str = "https://api.screenscraper.fr/api2";
const MAX_SCREENSCRAPER_NAME_CHARACTERS: usize = 64;
pub(crate) const ITAD_API_KEY: &str = "PATINA_DEPOT_ITAD_API_KEY";
pub(crate) const ITAD_API_KEY_FILE: &str = "PATINA_DEPOT_ITAD_API_KEY_FILE";
const ITAD_API: &str = "https://api.isthereanydeal.com";
const MAX_ITAD_KEY_CHARACTERS: usize = 128;

pub(crate) const IGDB_CLIENT_ID: &str = "PATINA_DEPOT_IGDB_CLIENT_ID";
pub(crate) const IGDB_CLIENT_SECRET: &str = "PATINA_DEPOT_IGDB_CLIENT_SECRET";
pub(crate) const IGDB_CLIENT_SECRET_FILE: &str = "PATINA_DEPOT_IGDB_CLIENT_SECRET_FILE";
pub(crate) const STEAMGRIDDB_API_KEY: &str = "PATINA_DEPOT_STEAMGRIDDB_API_KEY";
pub(crate) const STEAMGRIDDB_API_KEY_FILE: &str = "PATINA_DEPOT_STEAMGRIDDB_API_KEY_FILE";
pub(crate) const STEAM_API_KEY: &str = "PATINA_DEPOT_STEAM_API_KEY";
pub(crate) const STEAM_API_KEY_FILE: &str = "PATINA_DEPOT_STEAM_API_KEY_FILE";
pub(crate) const RETROACHIEVEMENTS_API_KEY: &str = "PATINA_DEPOT_RETROACHIEVEMENTS_API_KEY";
pub(crate) const RETROACHIEVEMENTS_API_KEY_FILE: &str =
    "PATINA_DEPOT_RETROACHIEVEMENTS_API_KEY_FILE";
pub(crate) const MODIO_API_KEY: &str = "PATINA_DEPOT_MODIO_API_KEY";
pub(crate) const MODIO_API_KEY_FILE: &str = "PATINA_DEPOT_MODIO_API_KEY_FILE";
/// mod.io's keys and tokens are the longest; no service uses more.
const MAX_SOURCE_KEY_CHARACTERS: usize = 512;

pub(crate) const DEFAULT_QBITTORRENT_CATEGORY: &str = "patina";
const MAX_CATEGORY_CHARACTERS: usize = 64;

pub(crate) const DEFAULT_LOG_FILTER: &str = "info";

#[derive(Debug, Clone)]
pub struct Config {
    pub bind_addr: SocketAddr,
    pub log_filter: String,
    /// Database, certificate and work files.
    pub data_dir: PathBuf,
    /// Folders the games are stored in, in the library layout.
    pub storage_paths: Vec<PathBuf>,
    /// The address launchers use, written into link URLs. Defaults to the
    /// bind address.
    pub public_url: Option<String>,
    pub tls: TlsSource,
    /// Built admin UI. The admin UI is not served when unset.
    pub admin_dir: Option<PathBuf>,
    /// Scheduled backups; off when no folder is set.
    pub backup: Option<BackupConfig>,
    /// Uploads and imports; off when no folder is set. Its `library`
    /// folder is also in `storage_paths`.
    pub import: Option<ImportConfig>,
    /// The owner's shares, mounted once as one tree. Folders are chosen in it
    /// from the page; only the ones added as disks are ever scanned.
    pub shares_dir: Option<PathBuf>,
    /// Searching and downloading approved requests; off unless a search
    /// source, qBittorrent and the import folder are all set.
    pub acquisition: Option<AcquisitionConfig>,
    /// Signing in with Discord; off unless both are set, with a public URL.
    pub discord: Option<DiscordConfig>,
    /// The Discord bot's token; the bot runs only when it is set.
    pub discord_bot_token: Option<Secret>,
    /// What each person may keep in shared emulator data (shader caches),
    /// in bytes. `None`: no allowance, only the low disk check.
    pub shared_upload_bytes: Option<u64>,
    /// Box art, scans and manuals from ScreenScraper; off unless all four
    /// values are set.
    pub screenscraper: Option<ScreenScraperConfig>,
    /// Where Wake-on-LAN packets go; off unless the owner turns it on. The
    /// Depot must share the PCs' network (host networking in Docker).
    pub wake_on_lan: Option<std::net::Ipv4Addr>,
    /// Price history from IsThereAnyDeal; off unless the key is set.
    pub itad: Option<ItadConfig>,
    /// Keys for the lookups launchers make through the Depot.
    pub sources: SourcesConfig,
}

/// The owner's keys for IGDB, SteamGridDB, Steam, RetroAchievements and
/// mod.io, each optional. Never sent to launchers: the Depot makes every
/// request and passes the answer on.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SourcesConfig {
    pub igdb: Option<IgdbKeys>,
    pub steamgriddb: Option<Secret>,
    pub steam: Option<Secret>,
    pub retroachievements: Option<Secret>,
    pub modio: Option<Secret>,
    /// Replaces every service's address; tests point it at a local server.
    pub test_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IgdbKeys {
    pub client_id: String,
    pub client_secret: Secret,
}

/// The owner's IsThereAnyDeal API key. Never sent to launchers: the Depot
/// makes every request and serves the prices.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItadConfig {
    pub api_key: Secret,
    /// IsThereAnyDeal's API; tests point it at a local server.
    pub api_url: String,
}

/// A developer account (id and password) and the owner's own account.
/// Never sent to launchers: the Depot makes every ScreenScraper request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreenScraperConfig {
    pub dev_id: String,
    pub dev_password: Secret,
    pub user: String,
    pub password: Secret,
    /// ScreenScraper's API; tests point it at a local server.
    pub api_url: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscordConfig {
    pub client_id: String,
    pub client_secret: Secret,
    /// Discord's API and sign-in page; tests point them at a local server.
    pub api_url: String,
    pub authorize_url: String,
}

impl DiscordConfig {
    pub fn new(client_id: String, client_secret: Secret) -> Self {
        Self {
            client_id,
            client_secret,
            api_url: DISCORD_API.to_owned(),
            authorize_url: DISCORD_AUTHORIZE.to_owned(),
        }
    }
}

/// A key or password: never printed, not even in debug output.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Secret(..)")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AcquisitionConfig {
    pub prowlarr: Option<ProwlarrConfig>,
    /// Full Torznab feed URLs, keys included: secrets as a whole.
    pub torznab_feeds: Vec<Secret>,
    /// Torznab feeds go through it when set.
    pub flaresolverr_url: Option<String>,
    pub qbittorrent: QbittorrentConfig,
    /// Where qBittorrent's download folder is on the Depot's machine, when
    /// the two see it under different paths (containers).
    pub path_map: Option<PathMap>,
}

/// The search half of [`AcquisitionConfig`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchConfig {
    pub prowlarr: Option<ProwlarrConfig>,
    pub torznab_feeds: Vec<Secret>,
    pub flaresolverr_url: Option<String>,
}

impl AcquisitionConfig {
    pub fn search(&self) -> SearchConfig {
        SearchConfig {
            prowlarr: self.prowlarr.clone(),
            torznab_feeds: self.torznab_feeds.clone(),
            flaresolverr_url: self.flaresolverr_url.clone(),
        }
    }
}

/// One outside service with everything it needs, to test it on its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServiceConfig {
    /// IGDB, SteamGridDB, Steam, RetroAchievements or mod.io.
    Lookup(SourcesConfig),
    Itad(ItadConfig),
    ScreenScraper(ScreenScraperConfig),
    /// Prowlarr, or Torznab feeds with FlareSolverr when it is set.
    Search(SearchConfig),
    FlareSolverr(String),
    Qbittorrent(QbittorrentConfig),
    DiscordBot(Secret),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProwlarrConfig {
    pub url: String,
    pub api_key: Secret,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QbittorrentConfig {
    pub url: String,
    pub auth: QbittorrentAuth,
    pub category: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QbittorrentAuth {
    /// qBittorrent 5.2 and later.
    ApiKey(Secret),
    Password {
        username: String,
        password: Secret,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathMap {
    /// The folder as qBittorrent names it.
    pub remote: String,
    pub local: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportConfig {
    /// Where uploads arrive and archives unpack.
    pub dir: PathBuf,
    /// Where imported games go: a `library` folder in `dir` by default.
    pub released: PathBuf,
    /// Where tools and system files go; with the games when not set.
    pub tools: Option<PathBuf>,
    /// Another program's finished downloads. Only games are taken from it.
    pub finished: Option<PathBuf>,
    /// Largest upload, and largest unpacked archive.
    pub max_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupConfig {
    /// A folder, such as a mounted NAS share.
    pub dir: PathBuf,
    pub interval_hours: u32,
    /// How many backups to keep; older ones are deleted.
    pub keep: u32,
}

/// Where HTTPS comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TlsSource {
    /// A certificate the Depot generates once and keeps in the data folder.
    SelfSigned,
    /// The owner's certificate and key files.
    Files { cert: PathBuf, key: PathBuf },
    /// A reverse proxy at this address terminates TLS. The Depot serves
    /// plain HTTP to it alone.
    Proxy(IpAddr),
}

#[derive(Debug, PartialEq, Eq)]
pub struct ConfigError {
    pub missing: Vec<&'static str>,
    pub invalid: Vec<&'static str>,
}

impl fmt::Display for ConfigError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "the Depot configuration is not valid.")?;
        if !self.missing.is_empty() {
            write!(formatter, " Set: {}.", self.missing.join(", "))?;
        }
        if !self.invalid.is_empty() {
            write!(formatter, " Fix: {}.", self.invalid.join(", "))?;
        }
        write!(formatter, " See .env.example for every variable.")
    }
}

impl std::error::Error for ConfigError {}

/// Collects every problem before failing, so the owner fixes them in one go.
struct Reader<F> {
    lookup: F,
    missing: Vec<&'static str>,
    invalid: Vec<&'static str>,
}

impl<F: Fn(&str) -> Result<String, VarError>> Reader<F> {
    fn optional(&mut self, name: &'static str) -> Option<String> {
        match (self.lookup)(name) {
            Ok(value) if value.trim().is_empty() => None,
            Ok(value) => Some(value),
            Err(VarError::NotPresent) => None,
            Err(VarError::NotUnicode(_)) => {
                self.invalid.push(name);
                None
            }
        }
    }

    /// A secret from `name`, or from the file `file_name` points at (Docker
    /// secrets). Both set is an error: one would be ignored.
    fn secret(&mut self, name: &'static str, file_name: &'static str) -> Option<String> {
        let direct = self.optional(name);
        let file = self.optional(file_name);
        match (direct, file) {
            (Some(_), Some(_)) => {
                self.invalid.push(file_name);
                None
            }
            (Some(value), None) => Some(value.trim().to_owned()),
            (None, Some(path)) => match std::fs::read_to_string(path.trim()) {
                Ok(value) if !value.trim().is_empty() => Some(value.trim().to_owned()),
                _ => {
                    self.invalid.push(file_name);
                    None
                }
            },
            (None, None) => None,
        }
    }

    fn required(&mut self, name: &'static str) -> Option<String> {
        let value = self.optional(name);
        if value.is_none() && !self.invalid.contains(&name) {
            self.missing.push(name);
        }
        value
    }

    fn parsed<T>(
        &mut self,
        name: &'static str,
        value: Option<String>,
        parse: impl Fn(&str) -> Option<T>,
    ) -> Option<T> {
        let value = value?;
        let parsed = parse(value.trim());
        if parsed.is_none() {
            self.invalid.push(name);
        }
        parsed
    }
}

fn absolute_path(value: &str) -> Option<PathBuf> {
    let path = PathBuf::from(value);
    path.is_absolute().then_some(path)
}

/// Folders one per line, as the admin page sends them, or separated like
/// `PATH`, as the environment gives them.
pub fn split_folders(value: &str) -> Vec<PathBuf> {
    if value.trim().contains('\n') {
        value
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(PathBuf::from)
            .collect()
    } else {
        std::env::split_paths(value.trim()).collect()
    }
}

fn https_url(value: &str) -> Option<String> {
    let rest = value.strip_prefix("https://")?;
    let is_plain_host = !rest.is_empty()
        && !rest.contains(['?', '#', '@', ' '])
        && rest.trim_end_matches('/').split('/').count() == 1;
    is_plain_host.then(|| value.trim_end_matches('/').to_owned())
}

/// An `http` or `https` service address, optionally with a base path, and
/// with no credentials, query or fragment in it.
fn service_url(value: &str) -> Option<String> {
    let rest = value
        .strip_prefix("https://")
        .or_else(|| value.strip_prefix("http://"))?;
    let host = rest.split('/').next().unwrap_or_default();
    let is_plain = !host.is_empty() && !rest.contains(['?', '#', '@', ' ']);
    is_plain.then(|| value.trim_end_matches('/').to_owned())
}

/// A Torznab feed: a service address whose query carries its key.
fn feed_url(value: &str) -> Option<String> {
    let rest = value
        .strip_prefix("https://")
        .or_else(|| value.strip_prefix("http://"))?;
    let host = rest.split(['/', '?']).next().unwrap_or_default();
    (!host.is_empty() && !host.contains('@') && !rest.contains([' ', '#']))
        .then(|| value.to_owned())
}

/// `remote=local`: qBittorrent's download folder, then the same folder here.
fn path_map(value: &str) -> Option<PathMap> {
    let (remote, local) = value.split_once('=')?;
    let remote = remote.trim();
    let local = absolute_path(local.trim())?;
    let is_remote_absolute = remote.starts_with('/')
        || remote
            .get(1..3)
            .is_some_and(|drive| drive == ":\\" || drive == ":/");
    is_remote_absolute.then(|| PathMap {
        remote: remote.trim_end_matches(['/', '\\']).to_owned(),
        local,
    })
}

fn category(value: &str) -> Option<String> {
    let is_valid = !value.is_empty()
        && value.chars().count() <= MAX_CATEGORY_CHARACTERS
        && value
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_'));
    is_valid.then(|| value.to_owned())
}

/// Prowlarr's address and key, and whether an address was given.
fn read_prowlarr<F: Fn(&str) -> Result<String, VarError>>(
    reader: &mut Reader<F>,
) -> (Option<ProwlarrConfig>, bool) {
    let value = reader.optional(PROWLARR_URL);
    let is_given = value.is_some();
    let url = reader.parsed(PROWLARR_URL, value, service_url);
    let key = reader.secret(PROWLARR_API_KEY, PROWLARR_API_KEY_FILE);
    let prowlarr = match (url, key) {
        (Some(url), Some(key)) => Some(ProwlarrConfig {
            url,
            api_key: Secret::new(key),
        }),
        (Some(_), None) => {
            reader.missing.push(PROWLARR_API_KEY);
            None
        }
        (None, Some(_)) if !is_given => {
            reader.missing.push(PROWLARR_URL);
            None
        }
        _ => None,
    };
    (prowlarr, is_given)
}

fn read_torznab_feeds<F: Fn(&str) -> Result<String, VarError>>(
    reader: &mut Reader<F>,
) -> Vec<Secret> {
    let Some(value) = reader.secret(TORZNAB_URLS, TORZNAB_URLS_FILE) else {
        return Vec::new();
    };
    let feeds: Option<Vec<Secret>> = value
        .split([',', '\n'])
        .map(str::trim)
        .filter(|feed| !feed.is_empty())
        .map(|feed| feed_url(feed).map(Secret::new))
        .collect();
    feeds.unwrap_or_else(|| {
        reader.invalid.push(TORZNAB_URLS);
        Vec::new()
    })
}

fn read_flaresolverr<F: Fn(&str) -> Result<String, VarError>>(
    reader: &mut Reader<F>,
) -> Option<String> {
    let value = reader.optional(FLARESOLVERR_URL);
    reader.parsed(FLARESOLVERR_URL, value, service_url)
}

/// qBittorrent's address, sign-in and category, and whether an address was
/// given.
fn read_qbittorrent<F: Fn(&str) -> Result<String, VarError>>(
    reader: &mut Reader<F>,
) -> (Option<QbittorrentConfig>, bool) {
    let value = reader.optional(QBITTORRENT_URL);
    let is_given = value.is_some();
    let url = reader.parsed(QBITTORRENT_URL, value, service_url);
    let api_key = reader.secret(QBITTORRENT_API_KEY, QBITTORRENT_API_KEY_FILE);
    let username = reader.optional(QBITTORRENT_USERNAME);
    let password = reader.secret(QBITTORRENT_PASSWORD, QBITTORRENT_PASSWORD_FILE);
    let auth = match (api_key, username, password) {
        (Some(key), None, None) => Some(QbittorrentAuth::ApiKey(Secret::new(key))),
        (None, Some(username), Some(password)) => Some(QbittorrentAuth::Password {
            username: username.trim().to_owned(),
            password: Secret::new(password),
        }),
        (None, None, None) => None,
        (None, Some(_), None) => {
            reader.missing.push(QBITTORRENT_PASSWORD);
            None
        }
        (None, None, Some(_)) => {
            reader.missing.push(QBITTORRENT_USERNAME);
            None
        }
        // A key and a password: one would be ignored.
        (Some(_), _, _) => {
            reader.invalid.push(QBITTORRENT_API_KEY);
            None
        }
    };
    let category = match reader.optional(QBITTORRENT_CATEGORY) {
        None => Some(DEFAULT_QBITTORRENT_CATEGORY.to_owned()),
        value => reader.parsed(QBITTORRENT_CATEGORY, value, category),
    };
    let qbittorrent = match (url, auth, category) {
        (Some(url), Some(auth), Some(category)) => Some(QbittorrentConfig {
            url,
            auth,
            category,
        }),
        (Some(_), None, _)
            if !reader.missing.contains(&QBITTORRENT_PASSWORD)
                && !reader.missing.contains(&QBITTORRENT_USERNAME)
                && !reader.invalid.contains(&QBITTORRENT_API_KEY) =>
        {
            reader.missing.push(QBITTORRENT_API_KEY);
            None
        }
        _ => None,
    };
    (qbittorrent, is_given)
}

/// Searching and downloading. qBittorrent is enough on its own, for magnet
/// links the owner adds; a search source needs it. Returns the settings and
/// whether what was given is valid.
fn read_acquisition<F: Fn(&str) -> Result<String, VarError>>(
    reader: &mut Reader<F>,
    has_import: bool,
    is_import_given: bool,
) -> (Option<AcquisitionConfig>, bool) {
    let invalid_before = reader.invalid.len();
    let missing_before = reader.missing.len();

    let (prowlarr, _) = read_prowlarr(reader);
    let torznab_feeds = read_torznab_feeds(reader);
    let flaresolverr_url = read_flaresolverr(reader);
    let (qbittorrent, is_qbittorrent_given) = read_qbittorrent(reader);
    let map_value = reader.optional(DOWNLOADS_PATH_MAP);
    let path_map = reader.parsed(DOWNLOADS_PATH_MAP, map_value, path_map);

    let has_search = prowlarr.is_some() || !torznab_feeds.is_empty();
    if has_search || is_qbittorrent_given {
        if !is_qbittorrent_given {
            reader.missing.push(QBITTORRENT_URL);
        }
        if !has_import && !is_import_given {
            reader.missing.push(IMPORT_DIR);
        }
    }
    let is_ok = reader.invalid.len() == invalid_before && reader.missing.len() == missing_before;
    let acquisition = match qbittorrent {
        Some(qbittorrent) if has_import && is_ok => Some(AcquisitionConfig {
            prowlarr,
            torznab_feeds,
            flaresolverr_url,
            qbittorrent,
            path_map,
        }),
        _ => None,
    };
    (acquisition, is_ok)
}

/// One service on its own, whatever the rest of the configuration says.
/// `None` when nothing is set for it.
pub fn read_service(
    service: SettingService,
    lookup: impl Fn(&str) -> Result<String, VarError>,
) -> Result<Option<ServiceConfig>, ConfigError> {
    let mut reader = Reader {
        lookup,
        missing: Vec::new(),
        invalid: Vec::new(),
    };
    let reader = &mut reader;
    let only = |sources: SourcesConfig| {
        (sources != SourcesConfig::default()).then_some(ServiceConfig::Lookup(sources))
    };
    let config = match service {
        SettingService::Igdb => only(SourcesConfig {
            igdb: read_igdb(reader),
            ..SourcesConfig::default()
        }),
        SettingService::SteamGridDb => only(SourcesConfig {
            steamgriddb: read_source_key(reader, STEAMGRIDDB_API_KEY, STEAMGRIDDB_API_KEY_FILE),
            ..SourcesConfig::default()
        }),
        SettingService::Steam => only(SourcesConfig {
            steam: read_source_key(reader, STEAM_API_KEY, STEAM_API_KEY_FILE),
            ..SourcesConfig::default()
        }),
        SettingService::RetroAchievements => only(SourcesConfig {
            retroachievements: read_source_key(
                reader,
                RETROACHIEVEMENTS_API_KEY,
                RETROACHIEVEMENTS_API_KEY_FILE,
            ),
            ..SourcesConfig::default()
        }),
        SettingService::Modio => only(SourcesConfig {
            modio: read_source_key(reader, MODIO_API_KEY, MODIO_API_KEY_FILE),
            ..SourcesConfig::default()
        }),
        SettingService::Itad => read_itad(reader).map(ServiceConfig::Itad),
        SettingService::ScreenScraper => {
            read_screenscraper(reader).map(ServiceConfig::ScreenScraper)
        }
        SettingService::Prowlarr => read_prowlarr(reader).0.map(|prowlarr| {
            ServiceConfig::Search(SearchConfig {
                prowlarr: Some(prowlarr),
                ..SearchConfig::default()
            })
        }),
        SettingService::Torznab => {
            let torznab_feeds = read_torznab_feeds(reader);
            let flaresolverr_url = read_flaresolverr(reader);
            (!torznab_feeds.is_empty()).then_some(ServiceConfig::Search(SearchConfig {
                prowlarr: None,
                torznab_feeds,
                flaresolverr_url,
            }))
        }
        SettingService::FlareSolverr => read_flaresolverr(reader).map(ServiceConfig::FlareSolverr),
        SettingService::Qbittorrent => read_qbittorrent(reader).0.map(ServiceConfig::Qbittorrent),
        SettingService::Discord => read_discord_bot_token(reader).map(ServiceConfig::DiscordBot),
    };
    if reader.missing.is_empty() && reader.invalid.is_empty() {
        Ok(config)
    } else {
        Err(ConfigError {
            missing: std::mem::take(&mut reader.missing),
            invalid: std::mem::take(&mut reader.invalid),
        })
    }
}

fn read_discord_bot_token<F: Fn(&str) -> Result<String, VarError>>(
    reader: &mut Reader<F>,
) -> Option<Secret> {
    reader
        .secret(DISCORD_BOT_TOKEN, DISCORD_BOT_TOKEN_FILE)
        .map(Secret::new)
}

/// Both Discord values or neither. Discord sends people back to a fixed
/// address, so it also needs the public URL.
fn read_discord<F: Fn(&str) -> Result<String, VarError>>(
    reader: &mut Reader<F>,
    has_public_url: bool,
) -> Option<DiscordConfig> {
    let id_value = reader.optional(DISCORD_CLIENT_ID);
    let secret = reader.secret(DISCORD_CLIENT_SECRET, DISCORD_CLIENT_SECRET_FILE);
    let client_id = reader.parsed(DISCORD_CLIENT_ID, id_value.clone(), |value| {
        let is_snowflake = !value.is_empty()
            && value.len() <= MAX_SNOWFLAKE_DIGITS
            && value.bytes().all(|byte| byte.is_ascii_digit());
        is_snowflake.then(|| value.to_owned())
    });
    match (id_value.is_some(), secret) {
        (false, None) => None,
        (true, None) => {
            reader.missing.push(DISCORD_CLIENT_SECRET);
            None
        }
        (false, Some(_)) => {
            reader.missing.push(DISCORD_CLIENT_ID);
            None
        }
        (true, Some(secret)) => {
            if !has_public_url {
                reader.missing.push(PUBLIC_URL);
                return None;
            }
            client_id.map(|id| DiscordConfig::new(id, Secret::new(secret)))
        }
    }
}

/// `true` turns Wake-on-LAN on, sent to the broadcast address.
fn read_wake_on_lan<F: Fn(&str) -> Result<String, VarError>>(
    reader: &mut Reader<F>,
) -> Option<std::net::Ipv4Addr> {
    let switch = reader.optional(WAKE_ON_LAN);
    let is_on = reader
        .parsed(WAKE_ON_LAN, switch, |value| match value {
            "true" => Some(true),
            "false" => Some(false),
            _ => None,
        })
        .unwrap_or(false);
    let broadcast_value = reader.optional(WAKE_ON_LAN_BROADCAST);
    let broadcast = reader.parsed(WAKE_ON_LAN_BROADCAST, broadcast_value, |value| {
        value.parse::<std::net::Ipv4Addr>().ok()
    });
    is_on.then(|| broadcast.unwrap_or(DEFAULT_WAKE_BROADCAST))
}

/// The four ScreenScraper values or none.
fn read_screenscraper<F: Fn(&str) -> Result<String, VarError>>(
    reader: &mut Reader<F>,
) -> Option<ScreenScraperConfig> {
    let is_name = |value: &str| {
        let is_valid = !value.is_empty()
            && value.chars().count() <= MAX_SCREENSCRAPER_NAME_CHARACTERS
            && !value.chars().any(char::is_control);
        is_valid.then(|| value.to_owned())
    };
    let dev_id_value = reader.optional(SCREENSCRAPER_DEV_ID);
    let user_value = reader.optional(SCREENSCRAPER_USER);
    let dev_password = reader.secret(SCREENSCRAPER_DEV_PASSWORD, SCREENSCRAPER_DEV_PASSWORD_FILE);
    let password = reader.secret(SCREENSCRAPER_PASSWORD, SCREENSCRAPER_PASSWORD_FILE);
    let given = [
        dev_id_value.is_some(),
        dev_password.is_some(),
        user_value.is_some(),
        password.is_some(),
    ];
    if given.iter().all(|is_given| !is_given) {
        return None;
    }
    let names = [
        SCREENSCRAPER_DEV_ID,
        SCREENSCRAPER_DEV_PASSWORD,
        SCREENSCRAPER_USER,
        SCREENSCRAPER_PASSWORD,
    ];
    for (name, is_given) in names.into_iter().zip(given) {
        if !is_given && !reader.invalid.contains(&name) {
            reader.missing.push(name);
        }
    }
    let dev_id = reader.parsed(SCREENSCRAPER_DEV_ID, dev_id_value, is_name);
    let user = reader.parsed(SCREENSCRAPER_USER, user_value, is_name);
    Some(ScreenScraperConfig {
        dev_id: dev_id?,
        dev_password: Secret::new(dev_password?),
        user: user?,
        password: Secret::new(password?),
        api_url: SCREENSCRAPER_API.to_owned(),
    })
}

fn read_itad<F: Fn(&str) -> Result<String, VarError>>(
    reader: &mut Reader<F>,
) -> Option<ItadConfig> {
    let value = reader.secret(ITAD_API_KEY, ITAD_API_KEY_FILE)?;
    let is_valid = !value.is_empty()
        && value.len() <= MAX_ITAD_KEY_CHARACTERS
        && value.chars().all(|character| character.is_ascii_graphic());
    if !is_valid {
        reader.invalid.push(ITAD_API_KEY);
        return None;
    }
    Some(ItadConfig {
        api_key: Secret::new(value),
        api_url: ITAD_API.to_owned(),
    })
}

/// A service key: one printable word, sent in a header or a query.
fn read_source_key<F: Fn(&str) -> Result<String, VarError>>(
    reader: &mut Reader<F>,
    name: &'static str,
    file_name: &'static str,
) -> Option<Secret> {
    let value = reader.secret(name, file_name)?;
    if !is_source_key(&value) {
        reader.invalid.push(name);
        return None;
    }
    Some(Secret::new(value))
}

fn is_source_key(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_SOURCE_KEY_CHARACTERS
        && value.chars().all(|character| character.is_ascii_graphic())
}

/// Both IGDB values or neither.
fn read_igdb<F: Fn(&str) -> Result<String, VarError>>(reader: &mut Reader<F>) -> Option<IgdbKeys> {
    let client_id = reader
        .optional(IGDB_CLIENT_ID)
        .map(|value| value.trim().to_owned());
    if client_id.as_deref().is_some_and(|id| !is_source_key(id)) {
        reader.invalid.push(IGDB_CLIENT_ID);
    }
    let client_secret = read_source_key(reader, IGDB_CLIENT_SECRET, IGDB_CLIENT_SECRET_FILE);
    match (client_id, client_secret) {
        (Some(client_id), Some(client_secret)) => Some(IgdbKeys {
            client_id,
            client_secret,
        }),
        (None, None) => None,
        (None, Some(_)) => {
            reader.missing.push(IGDB_CLIENT_ID);
            None
        }
        (Some(_), None) => {
            let is_reported = reader
                .invalid
                .iter()
                .any(|name| [IGDB_CLIENT_SECRET, IGDB_CLIENT_SECRET_FILE].contains(name));
            if !is_reported {
                reader.missing.push(IGDB_CLIENT_SECRET);
            }
            None
        }
    }
}

fn read_sources<F: Fn(&str) -> Result<String, VarError>>(reader: &mut Reader<F>) -> SourcesConfig {
    SourcesConfig {
        igdb: read_igdb(reader),
        steamgriddb: read_source_key(reader, STEAMGRIDDB_API_KEY, STEAMGRIDDB_API_KEY_FILE),
        steam: read_source_key(reader, STEAM_API_KEY, STEAM_API_KEY_FILE),
        retroachievements: read_source_key(
            reader,
            RETROACHIEVEMENTS_API_KEY,
            RETROACHIEVEMENTS_API_KEY_FILE,
        ),
        modio: read_source_key(reader, MODIO_API_KEY, MODIO_API_KEY_FILE),
        test_url: None,
    }
}

/// The data folder alone: what the rescue commands need, whatever else is
/// wrong.
pub fn read_data_dir(
    lookup: impl Fn(&str) -> Result<String, VarError>,
) -> Result<PathBuf, ConfigError> {
    let mut reader = Reader {
        lookup,
        missing: Vec::new(),
        invalid: Vec::new(),
    };
    let value = reader.required(DATA_DIR);
    let data_dir = reader.parsed(DATA_DIR, value, absolute_path);
    data_dir.ok_or(ConfigError {
        missing: reader.missing,
        invalid: reader.invalid,
    })
}

impl Config {
    /// Reads the configuration through `lookup`, so tests never touch the
    /// process environment.
    pub(crate) fn from_lookup(
        lookup: impl Fn(&str) -> Result<String, VarError>,
    ) -> Result<Self, ConfigError> {
        let mut reader = Reader {
            lookup,
            missing: Vec::new(),
            invalid: Vec::new(),
        };

        let bind_value = reader.required(BIND_ADDR);
        let bind_addr = reader.parsed(BIND_ADDR, bind_value, |value| {
            value.parse::<SocketAddr>().ok()
        });

        let log_filter = reader
            .optional(LOG_FILTER)
            .unwrap_or_else(|| DEFAULT_LOG_FILTER.to_owned());
        let log_filter = if EnvFilter::try_new(&log_filter).is_ok() {
            Some(log_filter)
        } else {
            reader.invalid.push(LOG_FILTER);
            None
        };

        let data_value = reader.required(DATA_DIR);
        let data_dir = reader.parsed(DATA_DIR, data_value, absolute_path);

        let storage_paths = match reader.optional(STORAGE_PATHS) {
            None => Some(Vec::new()),
            Some(value) => {
                let paths = split_folders(&value);
                if paths.iter().all(|path| path.is_absolute()) {
                    Some(paths)
                } else {
                    reader.invalid.push(STORAGE_PATHS);
                    None
                }
            }
        };

        let public_value = reader.optional(PUBLIC_URL);
        let public_url = reader.parsed(PUBLIC_URL, public_value.clone(), https_url);
        let is_public_url_ok = public_value.is_none() || public_url.is_some();

        let cert_value = reader.optional(TLS_CERT_FILE);
        let key_value = reader.optional(TLS_KEY_FILE);
        let cert = reader.parsed(TLS_CERT_FILE, cert_value.clone(), absolute_path);
        let key = reader.parsed(TLS_KEY_FILE, key_value.clone(), absolute_path);
        let proxy_value = reader.optional(TRUSTED_PROXY);
        let proxy = reader.parsed(TRUSTED_PROXY, proxy_value.clone(), |value| {
            value.parse::<IpAddr>().ok()
        });
        let tls = match (
            cert_value.is_some(),
            key_value.is_some(),
            proxy_value.is_some(),
        ) {
            (false, false, false) => Some(TlsSource::SelfSigned),
            (true, true, false) => cert
                .zip(key)
                .map(|(cert, key)| TlsSource::Files { cert, key }),
            (false, false, true) => proxy.map(TlsSource::Proxy),
            (true, false, _) => {
                reader.missing.push(TLS_KEY_FILE);
                None
            }
            (false, true, _) => {
                reader.missing.push(TLS_CERT_FILE);
                None
            }
            // Both a certificate and a proxy: one of them would be ignored.
            (true, true, true) => {
                reader.invalid.push(TRUSTED_PROXY);
                None
            }
        };

        let admin_value = reader.optional(ADMIN_DIR);
        let admin_dir = reader.parsed(ADMIN_DIR, admin_value.clone(), absolute_path);
        let is_admin_dir_ok = admin_value.is_none() || admin_dir.is_some();

        let import_value = reader.optional(IMPORT_DIR);
        let import_dir = reader.parsed(IMPORT_DIR, import_value.clone(), absolute_path);
        let max_import_value = reader.optional(MAX_IMPORT_GB);
        let max_import_gb = match max_import_value {
            None => Some(DEFAULT_MAX_IMPORT_GB),
            value => reader.parsed(MAX_IMPORT_GB, value, |text| {
                text.parse::<u64>()
                    .ok()
                    .filter(|gigabytes| (1..=MAX_MAX_IMPORT_GB).contains(gigabytes))
            }),
        };
        let is_import_ok =
            (import_value.is_none() || import_dir.is_some()) && max_import_gb.is_some();
        let mut is_folders_ok = true;
        let [released, tools, finished] = [RELEASED_DIR, TOOLS_DIR, FINISHED_DIR].map(|name| {
            let value = reader.optional(name);
            let folder = reader.parsed(name, value.clone(), absolute_path);
            is_folders_ok &= value.is_none() || folder.is_some();
            if value.is_some() && import_value.is_none() && !reader.missing.contains(&IMPORT_DIR) {
                reader.missing.push(IMPORT_DIR);
                is_folders_ok = false;
            }
            folder
        });
        let is_import_ok = is_import_ok && is_folders_ok;
        let import = import_dir.map(|dir| ImportConfig {
            released: released.unwrap_or_else(|| dir.join(crate::imports::LIBRARY_DIR)),
            tools,
            finished,
            dir,
            max_bytes: max_import_gb.unwrap_or(DEFAULT_MAX_IMPORT_GB) * BYTES_PER_GB,
        });
        // Imported games are scanned like any storage path.
        let storage_paths = storage_paths.map(|mut paths| {
            if let Some(import) = &import
                && !paths.contains(&import.released)
            {
                paths.push(import.released.clone());
            }
            paths
        });

        let shares_value = reader.optional(SHARES_DIR);
        let shares_dir = match shares_value {
            None => Some(PathBuf::from(DEFAULT_SHARES_DIR)).filter(|path| path.is_dir()),
            value => reader.parsed(SHARES_DIR, value, absolute_path),
        };

        let shared_upload_value = reader.optional(SHARED_UPLOAD_GB);
        let shared_upload_gb =
            reader.parsed(SHARED_UPLOAD_GB, shared_upload_value.clone(), |text| {
                text.parse::<u64>()
                    .ok()
                    .filter(|gigabytes| (1..=MAX_SHARED_UPLOAD_GB).contains(gigabytes))
            });
        let is_shared_upload_ok = shared_upload_value.is_none() || shared_upload_gb.is_some();
        let shared_upload_bytes = shared_upload_gb.map(|gigabytes| gigabytes * BYTES_PER_GB);

        let backup_value = reader.optional(BACKUP_DIR);
        let backup_dir = reader.parsed(BACKUP_DIR, backup_value.clone(), absolute_path);
        let interval_value = reader.optional(BACKUP_INTERVAL_HOURS);
        let interval_hours = match interval_value {
            None => Some(DEFAULT_BACKUP_INTERVAL_HOURS),
            value => reader.parsed(BACKUP_INTERVAL_HOURS, value, |text| {
                text.parse::<u32>()
                    .ok()
                    .filter(|hours| (1..=MAX_BACKUP_INTERVAL_HOURS).contains(hours))
            }),
        };
        let keep_value = reader.optional(BACKUP_KEEP);
        let keep = match keep_value {
            None => Some(DEFAULT_BACKUP_KEEP),
            value => reader.parsed(BACKUP_KEEP, value, |text| {
                text.parse::<u32>()
                    .ok()
                    .filter(|keep| (1..=MAX_BACKUP_KEEP).contains(keep))
            }),
        };
        let is_backup_ok = (backup_value.is_none() || backup_dir.is_some())
            && interval_hours.is_some()
            && keep.is_some();
        let backup = backup_dir.map(|dir| BackupConfig {
            dir,
            interval_hours: interval_hours.unwrap_or(DEFAULT_BACKUP_INTERVAL_HOURS),
            keep: keep.unwrap_or(DEFAULT_BACKUP_KEEP),
        });

        let (acquisition, is_acquisition_ok) =
            read_acquisition(&mut reader, import.is_some(), import_value.is_some());

        let discord = read_discord(&mut reader, public_url.is_some());
        let discord_bot_token = read_discord_bot_token(&mut reader);
        let screenscraper = read_screenscraper(&mut reader);
        let wake_on_lan = read_wake_on_lan(&mut reader);
        let itad = read_itad(&mut reader);
        let sources = read_sources(&mut reader);

        let Reader {
            missing, invalid, ..
        } = reader;
        match (bind_addr, log_filter, data_dir, storage_paths, tls) {
            (Some(bind_addr), Some(log_filter), Some(data_dir), Some(storage_paths), Some(tls))
                if is_public_url_ok
                    && is_admin_dir_ok
                    && is_backup_ok
                    && is_import_ok
                    && is_shared_upload_ok
                    && is_acquisition_ok
                    && invalid.is_empty()
                    && missing.is_empty() =>
            {
                Ok(Self {
                    bind_addr,
                    log_filter,
                    data_dir,
                    storage_paths,
                    public_url,
                    tls,
                    admin_dir,
                    backup,
                    import,
                    shares_dir,
                    acquisition,
                    discord,
                    discord_bot_token,
                    shared_upload_bytes,
                    screenscraper,
                    wake_on_lan,
                    itad,
                    sources,
                })
            }
            _ => Err(ConfigError { missing, invalid }),
        }
    }

    /// The base URL launchers use, as written into link URLs.
    pub fn launcher_url(&self) -> String {
        self.public_url
            .clone()
            .unwrap_or_else(|| format!("https://{}", self.bind_addr))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    fn lookup_from(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Result<String, VarError> + use<> {
        let values: HashMap<String, String> = pairs
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect();
        move |name| values.get(name).cloned().ok_or(VarError::NotPresent)
    }

    const MINIMAL: [(&str, &str); 2] = [(BIND_ADDR, "127.0.0.1:8787"), (DATA_DIR, "/srv/depot")];

    fn with(extra: &[(&'static str, &'static str)]) -> Vec<(&'static str, &'static str)> {
        let mut pairs = MINIMAL.to_vec();
        pairs.extend_from_slice(extra);
        pairs
    }

    #[test]
    fn reads_a_complete_configuration() {
        let config = Config::from_lookup(lookup_from(&with(&[
            (LOG_FILTER, "debug"),
            (STORAGE_PATHS, "/games:/mnt/more"),
            (PUBLIC_URL, "https://depot.example.org/"),
            (ADMIN_DIR, "/app/admin"),
        ])))
        .expect("configuration is valid");

        assert_eq!(config.bind_addr, "127.0.0.1:8787".parse().unwrap());
        assert_eq!(config.log_filter, "debug");
        assert_eq!(config.data_dir, PathBuf::from("/srv/depot"));
        assert_eq!(
            config.storage_paths,
            vec![PathBuf::from("/games"), PathBuf::from("/mnt/more")]
        );
        assert_eq!(config.launcher_url(), "https://depot.example.org");
        assert_eq!(config.tls, TlsSource::SelfSigned);
        assert_eq!(config.admin_dir, Some(PathBuf::from("/app/admin")));
    }

    #[test]
    fn defaults_the_log_filter_and_the_launcher_url() {
        let config = Config::from_lookup(lookup_from(&MINIMAL)).expect("configuration is valid");

        assert_eq!(config.log_filter, DEFAULT_LOG_FILTER);
        assert_eq!(config.launcher_url(), "https://127.0.0.1:8787");
        assert!(config.storage_paths.is_empty());
    }

    #[test]
    fn the_bot_token_is_optional_and_never_printed() {
        let config = Config::from_lookup(lookup_from(&with(&[]))).unwrap();
        assert!(config.discord_bot_token.is_none());
        let config =
            Config::from_lookup(lookup_from(&with(&[(DISCORD_BOT_TOKEN, "fake-bot-token")])))
                .unwrap();
        let token = config.discord_bot_token.unwrap();
        assert_eq!(token.expose(), "fake-bot-token");
        assert!(!format!("{token:?}").contains("fake-bot-token"));
    }

    #[test]
    fn wake_on_lan_is_off_unless_turned_on() {
        let config = Config::from_lookup(lookup_from(&with(&[]))).unwrap();
        assert_eq!(config.wake_on_lan, None);
        let config = Config::from_lookup(lookup_from(&with(&[(WAKE_ON_LAN, "true")]))).unwrap();
        assert_eq!(config.wake_on_lan, Some(std::net::Ipv4Addr::BROADCAST));
        let config = Config::from_lookup(lookup_from(&with(&[
            (WAKE_ON_LAN, "true"),
            (WAKE_ON_LAN_BROADCAST, "192.168.1.255"),
        ])))
        .unwrap();
        assert_eq!(
            config.wake_on_lan,
            Some(std::net::Ipv4Addr::new(192, 168, 1, 255))
        );
        let error = Config::from_lookup(lookup_from(&with(&[(WAKE_ON_LAN, "yes")]))).unwrap_err();
        assert_eq!(error.invalid, vec![WAKE_ON_LAN]);
    }

    #[test]
    fn itad_is_off_without_its_key_and_hides_it() {
        let config =
            Config::from_lookup(lookup_from(&with(&[(ITAD_API_KEY, "fake-itad-key")]))).unwrap();
        let itad = config.itad.unwrap();
        assert_eq!(itad.api_key.expose(), "fake-itad-key");
        assert!(!format!("{itad:?}").contains("fake-itad-key"));
        assert!(
            Config::from_lookup(lookup_from(&with(&[])))
                .unwrap()
                .itad
                .is_none()
        );
        let error =
            Config::from_lookup(lookup_from(&with(&[(ITAD_API_KEY, "two words")]))).unwrap_err();
        assert_eq!(error.invalid, vec![ITAD_API_KEY]);
    }

    #[test]
    fn source_keys_are_each_optional_and_hidden() {
        let config = Config::from_lookup(lookup_from(&with(&[
            (IGDB_CLIENT_ID, "fake-id"),
            (IGDB_CLIENT_SECRET, "fake-igdb-secret"),
            (STEAM_API_KEY, "fake-steam-key"),
            // What compose passes for a variable the owner left out.
            (MODIO_API_KEY, ""),
        ])))
        .unwrap();
        let sources = &config.sources;
        assert_eq!(sources.igdb.as_ref().unwrap().client_id, "fake-id");
        assert_eq!(sources.steam.as_ref().unwrap().expose(), "fake-steam-key");
        assert!(sources.modio.is_none() && sources.steamgriddb.is_none());
        let shown = format!("{config:?}");
        assert!(!shown.contains("fake-igdb-secret") && !shown.contains("fake-steam-key"));

        let error =
            Config::from_lookup(lookup_from(&with(&[(IGDB_CLIENT_ID, "fake-id")]))).unwrap_err();
        assert_eq!(error.missing, vec![IGDB_CLIENT_SECRET]);
        let error = Config::from_lookup(lookup_from(&with(&[(
            RETROACHIEVEMENTS_API_KEY,
            "two words",
        )])))
        .unwrap_err();
        assert_eq!(error.invalid, vec![RETROACHIEVEMENTS_API_KEY]);
    }

    #[test]
    fn screenscraper_needs_all_four_values_and_hides_its_passwords() {
        let all = [
            (SCREENSCRAPER_DEV_ID, "patina-dev"),
            (SCREENSCRAPER_DEV_PASSWORD, "fake-dev-password"),
            (SCREENSCRAPER_USER, "owner"),
            (SCREENSCRAPER_PASSWORD, "fake-user-password"),
        ];
        let config = Config::from_lookup(lookup_from(&with(&all))).unwrap();
        let screenscraper = config.screenscraper.unwrap();
        assert_eq!(screenscraper.dev_id, "patina-dev");
        assert_eq!(screenscraper.password.expose(), "fake-user-password");
        let printed = format!("{screenscraper:?}");
        assert!(!printed.contains("fake-dev-password") && !printed.contains("fake-user-password"));

        assert!(
            Config::from_lookup(lookup_from(&with(&[])))
                .unwrap()
                .screenscraper
                .is_none()
        );
        let error = Config::from_lookup(lookup_from(&with(&all[..2]))).unwrap_err();
        assert_eq!(
            error.missing,
            vec![SCREENSCRAPER_USER, SCREENSCRAPER_PASSWORD]
        );
        assert!(error.invalid.is_empty());
    }

    #[test]
    fn discord_needs_its_id_its_secret_and_a_public_url() {
        let both = [
            (DISCORD_CLIENT_ID, "1234567890"),
            (DISCORD_CLIENT_SECRET, "fake-discord-secret"),
        ];
        let mut with_url = both.to_vec();
        with_url.push((PUBLIC_URL, "https://depot.example.org"));
        let config = Config::from_lookup(lookup_from(&with(&with_url))).unwrap();
        let discord = config.discord.unwrap();
        assert_eq!(discord.client_id, "1234567890");
        assert_eq!(discord.client_secret.expose(), "fake-discord-secret");
        assert!(!format!("{discord:?}").contains("fake-discord-secret"));

        let error = Config::from_lookup(lookup_from(&with(&both))).unwrap_err();
        assert_eq!(error.missing, vec![PUBLIC_URL]);
        let error = Config::from_lookup(lookup_from(&with(&both[..1]))).unwrap_err();
        assert_eq!(error.missing, vec![DISCORD_CLIENT_SECRET]);
        let error = Config::from_lookup(lookup_from(&with(&[
            (DISCORD_CLIENT_ID, "not-digits"),
            (DISCORD_CLIENT_SECRET, "fake-discord-secret"),
            (PUBLIC_URL, "https://depot.example.org"),
        ])))
        .unwrap_err();
        assert_eq!(error.invalid, vec![DISCORD_CLIENT_ID]);
        assert!(
            Config::from_lookup(lookup_from(&MINIMAL))
                .unwrap()
                .discord
                .is_none()
        );
    }

    #[test]
    fn lists_missing_variables_by_name() {
        let error = Config::from_lookup(lookup_from(&[])).unwrap_err();

        assert_eq!(error.missing, vec![BIND_ADDR, DATA_DIR]);
        assert!(error.invalid.is_empty());
    }

    #[test]
    fn reports_invalid_variables_without_their_values() {
        let secret_looking_value = "not-an-address-3f9c";
        let error = Config::from_lookup(lookup_from(&[
            (BIND_ADDR, secret_looking_value),
            (DATA_DIR, "relative/path"),
            (PUBLIC_URL, "http://plain.example.org"),
        ]))
        .unwrap_err();

        assert_eq!(error.invalid, vec![BIND_ADDR, DATA_DIR, PUBLIC_URL]);
        assert!(!error.to_string().contains(secret_looking_value));
    }

    #[test]
    fn a_certificate_needs_its_key() {
        let error = Config::from_lookup(lookup_from(&with(&[(TLS_CERT_FILE, "/certs/depot.pem")])))
            .unwrap_err();
        assert_eq!(error.missing, vec![TLS_KEY_FILE]);

        let config = Config::from_lookup(lookup_from(&with(&[
            (TLS_CERT_FILE, "/certs/depot.pem"),
            (TLS_KEY_FILE, "/certs/depot-key.pem"),
        ])))
        .expect("configuration is valid");
        assert!(matches!(config.tls, TlsSource::Files { .. }));
    }

    #[test]
    fn a_proxy_replaces_the_certificate() {
        let config = Config::from_lookup(lookup_from(&with(&[(TRUSTED_PROXY, "172.18.0.2")])))
            .expect("configuration is valid");
        assert_eq!(config.tls, TlsSource::Proxy("172.18.0.2".parse().unwrap()));

        let error = Config::from_lookup(lookup_from(&with(&[
            (TRUSTED_PROXY, "172.18.0.2"),
            (TLS_CERT_FILE, "/certs/depot.pem"),
            (TLS_KEY_FILE, "/certs/depot-key.pem"),
        ])))
        .unwrap_err();
        assert_eq!(error.invalid, vec![TRUSTED_PROXY]);
    }

    #[test]
    fn rejects_relative_storage_paths() {
        let error = Config::from_lookup(lookup_from(&with(&[(STORAGE_PATHS, "/games:games")])))
            .unwrap_err();
        assert_eq!(error.invalid, vec![STORAGE_PATHS]);
    }

    #[test]
    fn storage_paths_can_be_one_per_line() {
        let config = Config::from_lookup(lookup_from(&with(&[(
            STORAGE_PATHS,
            "/games\n /mnt/more \n",
        )])))
        .unwrap();
        assert_eq!(
            config.storage_paths,
            vec![PathBuf::from("/games"), PathBuf::from("/mnt/more")]
        );
    }

    #[test]
    fn a_service_reads_on_its_own() {
        // Prowlarr alone is not enough to search and download, but it is
        // enough to test Prowlarr.
        let prowlarr = [
            (PROWLARR_URL, "http://prowlarr:9696"),
            (PROWLARR_API_KEY, "fake-prowlarr-key"),
        ];
        assert!(Config::from_lookup(lookup_from(&with(&prowlarr))).is_err());
        let read = read_service(SettingService::Prowlarr, lookup_from(&prowlarr)).unwrap();
        assert!(matches!(read, Some(ServiceConfig::Search(_))));
        assert!(!format!("{read:?}").contains("fake-prowlarr-key"));
        assert_eq!(
            read_service(SettingService::Steam, lookup_from(&prowlarr)).unwrap(),
            None
        );
        let error = read_service(SettingService::Prowlarr, lookup_from(&prowlarr[..1]));
        assert_eq!(error.unwrap_err().missing, vec![PROWLARR_API_KEY]);
    }

    #[test]
    fn backups_are_off_without_a_folder() {
        let config = Config::from_lookup(lookup_from(&with(&[]))).unwrap();
        assert_eq!(config.backup, None);
    }

    #[test]
    fn reads_backup_settings_with_defaults() {
        let config = Config::from_lookup(lookup_from(&with(&[(BACKUP_DIR, "/backups")]))).unwrap();
        assert_eq!(
            config.backup,
            Some(BackupConfig {
                dir: PathBuf::from("/backups"),
                interval_hours: DEFAULT_BACKUP_INTERVAL_HOURS,
                keep: DEFAULT_BACKUP_KEEP,
            })
        );
    }

    #[test]
    fn names_invalid_backup_settings() {
        let error = Config::from_lookup(lookup_from(&with(&[
            (BACKUP_DIR, "relative/backups"),
            (BACKUP_INTERVAL_HOURS, "0"),
            (BACKUP_KEEP, "many"),
        ])))
        .unwrap_err();
        assert_eq!(
            error.invalid,
            vec![BACKUP_DIR, BACKUP_INTERVAL_HOURS, BACKUP_KEEP]
        );
    }

    #[test]
    fn the_import_library_is_a_storage_path() {
        let config = Config::from_lookup(lookup_from(&with(&[
            (STORAGE_PATHS, "/games"),
            (IMPORT_DIR, "/import"),
            (MAX_IMPORT_GB, "10"),
        ])))
        .unwrap();
        assert_eq!(
            config.storage_paths,
            vec![PathBuf::from("/games"), PathBuf::from("/import/library")]
        );
        assert_eq!(
            config.import,
            Some(ImportConfig {
                dir: PathBuf::from("/import"),
                released: PathBuf::from("/import/library"),
                tools: None,
                finished: None,
                max_bytes: 10 * BYTES_PER_GB
            })
        );
    }

    #[test]
    fn games_tools_and_downloads_can_have_their_own_folders() {
        let config = Config::from_lookup(lookup_from(&with(&[
            (IMPORT_DIR, "/nas/import"),
            (RELEASED_DIR, "/nas/Released"),
            (TOOLS_DIR, "/nas/Tools"),
            (FINISHED_DIR, "/torrents/Done"),
        ])))
        .unwrap();
        let import = config.import.unwrap();
        assert_eq!(import.tools, Some(PathBuf::from("/nas/Tools")));
        assert_eq!(import.finished, Some(PathBuf::from("/torrents/Done")));
        assert!(config.storage_paths.contains(&import.released));
        let error = Config::from_lookup(lookup_from(&with(&[(RELEASED_DIR, "/nas/Released")])))
            .unwrap_err();
        assert_eq!(error.missing, vec![IMPORT_DIR]);
    }

    #[test]
    fn names_invalid_import_settings() {
        let error = Config::from_lookup(lookup_from(&with(&[
            (IMPORT_DIR, "import"),
            (MAX_IMPORT_GB, "0"),
        ])))
        .unwrap_err();
        assert_eq!(error.invalid, vec![IMPORT_DIR, MAX_IMPORT_GB]);
    }

    const SEARCH_AND_DOWNLOAD: [(&str, &str); 5] = [
        (IMPORT_DIR, "/srv/imports"),
        (PROWLARR_URL, "http://prowlarr:9696/"),
        (PROWLARR_API_KEY, "prowlarr-test-key"),
        (QBITTORRENT_URL, "http://qbittorrent:8080"),
        (QBITTORRENT_API_KEY, "qbt_testkey"),
    ];

    #[test]
    fn reads_search_and_download_settings() {
        let config = Config::from_lookup(lookup_from(&with(&SEARCH_AND_DOWNLOAD)))
            .expect("configuration is valid");
        let acquisition = config.acquisition.expect("acquisition is on");
        let prowlarr = acquisition.prowlarr.expect("Prowlarr");
        assert_eq!(prowlarr.url, "http://prowlarr:9696");
        assert_eq!(prowlarr.api_key.expose(), "prowlarr-test-key");
        assert_eq!(
            acquisition.qbittorrent.category,
            DEFAULT_QBITTORRENT_CATEGORY
        );
        assert_eq!(
            acquisition.qbittorrent.auth,
            QbittorrentAuth::ApiKey(Secret::new("qbt_testkey"))
        );
        let printed = format!("{:?}", acquisition.qbittorrent);
        assert!(!printed.contains("qbt_testkey"), "secrets never print");
    }

    #[test]
    fn acquisition_is_off_unless_configured() {
        let config = Config::from_lookup(lookup_from(&MINIMAL)).expect("configuration is valid");
        assert_eq!(config.acquisition, None);
    }

    #[test]
    fn names_what_acquisition_is_missing() {
        let error = Config::from_lookup(lookup_from(&with(&[(
            QBITTORRENT_URL,
            "http://qbittorrent:8080",
        )])))
        .unwrap_err();
        assert_eq!(error.missing, vec![QBITTORRENT_API_KEY, IMPORT_DIR]);

        let error = Config::from_lookup(lookup_from(&with(&[
            (IMPORT_DIR, "/srv/imports"),
            (
                TORZNAB_URLS,
                "http://jackett:9117/api/v2.0/indexers/all/results/torznab/api?apikey=k",
            ),
            (QBITTORRENT_URL, "http://qbittorrent:8080"),
            (QBITTORRENT_USERNAME, "admin"),
        ])))
        .unwrap_err();
        assert_eq!(error.missing, vec![QBITTORRENT_PASSWORD]);
    }

    #[test]
    fn reads_secrets_from_files_and_refuses_two_sources() {
        let folder = tempfile::tempdir().unwrap();
        let key_file = folder.path().join("prowlarr_key");
        std::fs::write(&key_file, "from-a-file\n").unwrap();
        let key_path = key_file.to_str().unwrap().to_owned();
        let mut pairs: Vec<(&str, &str)> = with(&SEARCH_AND_DOWNLOAD)
            .into_iter()
            .filter(|(name, _)| *name != PROWLARR_API_KEY)
            .collect();
        pairs.push((PROWLARR_API_KEY_FILE, &key_path));
        let config = Config::from_lookup(lookup_from(&pairs)).expect("configuration is valid");
        let prowlarr = config
            .acquisition
            .and_then(|acquisition| acquisition.prowlarr);
        assert_eq!(
            prowlarr
                .map(|prowlarr| prowlarr.api_key.expose().to_owned())
                .as_deref(),
            Some("from-a-file")
        );

        pairs.push((PROWLARR_API_KEY, "and-direct"));
        let error = Config::from_lookup(lookup_from(&pairs)).unwrap_err();
        assert_eq!(error.invalid, vec![PROWLARR_API_KEY_FILE]);
    }

    #[test]
    fn rejects_credentials_in_service_addresses() {
        let mut pairs = with(&SEARCH_AND_DOWNLOAD);
        pairs.retain(|(name, _)| *name != QBITTORRENT_URL);
        pairs.push((QBITTORRENT_URL, "http://admin:secret@qbittorrent:8080"));
        let error = Config::from_lookup(lookup_from(&pairs)).unwrap_err();
        assert_eq!(error.invalid, vec![QBITTORRENT_URL]);
        assert!(!error.to_string().contains("secret"));
    }

    #[test]
    fn reads_the_downloads_path_map() {
        let mut pairs = with(&SEARCH_AND_DOWNLOAD);
        pairs.push((DOWNLOADS_PATH_MAP, "/downloads/=/mnt/tank/downloads"));
        let config = Config::from_lookup(lookup_from(&pairs)).expect("configuration is valid");
        assert_eq!(
            config
                .acquisition
                .and_then(|acquisition| acquisition.path_map),
            Some(PathMap {
                remote: "/downloads".to_owned(),
                local: PathBuf::from("/mnt/tank/downloads"),
            })
        );
        let mut bad = with(&SEARCH_AND_DOWNLOAD);
        bad.push((DOWNLOADS_PATH_MAP, "downloads=relative"));
        assert_eq!(
            Config::from_lookup(lookup_from(&bad)).unwrap_err().invalid,
            vec![DOWNLOADS_PATH_MAP]
        );
    }
}
