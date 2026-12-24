//! Every setting the admin page can edit, with the environment variable it
//! replaces. What a value must look like is decided in `config`, for both.

use patina_core::depot_settings::{SettingGroup, SettingKind, SettingService};

use crate::config;

/// Settings that only work together. When some are wrong at a start, the
/// Depot starts without the saved values of that feature.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Feature {
    PublicAddress,
    Proxy,
    Storage,
    Shares,
    SharedUploads,
    Imports,
    /// Searching and downloading requests.
    Acquisition,
    Igdb,
    SteamGridDb,
    Steam,
    RetroAchievements,
    Modio,
    ScreenScraper,
    Itad,
    DiscordSignIn,
    DiscordBot,
    Backups,
    Log,
    WakeOnLan,
}

#[derive(Debug, Clone, Copy)]
pub struct Definition {
    /// In the API, the database and `patina-depot settings reset`.
    pub name: &'static str,
    pub variable: &'static str,
    /// The variable naming a file that holds the value (Docker secrets).
    pub file_variable: Option<&'static str>,
    pub group: SettingGroup,
    pub service: Option<SettingService>,
    pub feature: Feature,
    pub kind: SettingKind,
    pub default_value: Option<&'static str>,
    /// For numbers.
    pub range: Option<(u32, u32)>,
}

impl Definition {
    pub const fn is_secret(&self) -> bool {
        matches!(self.kind, SettingKind::Secret | SettingKind::SecretList)
    }

    pub const fn is_list(&self) -> bool {
        matches!(self.kind, SettingKind::FolderList | SettingKind::SecretList)
    }
}

pub const PUBLIC_URL: &str = "public_url";
pub const TRUSTED_PROXY: &str = "trusted_proxy";
pub const STORAGE_PATHS: &str = "storage_paths";
pub const SHARES_DIR: &str = "shares_dir";
pub const IMPORT_DIR: &str = "import_dir";
pub const RELEASED_DIR: &str = "released_dir";
pub const TOOLS_DIR: &str = "tools_dir";
pub const FINISHED_DIR: &str = "finished_dir";
pub const BACKUP_DIR: &str = "backup_dir";
pub const PROWLARR_URL: &str = "prowlarr_url";
pub const PROWLARR_API_KEY: &str = "prowlarr_api_key";
pub const TORZNAB_URLS: &str = "torznab_urls";
pub const FLARESOLVERR_URL: &str = "flaresolverr_url";
pub const QBITTORRENT_URL: &str = "qbittorrent_url";
pub const QBITTORRENT_USERNAME: &str = "qbittorrent_username";
pub const QBITTORRENT_PASSWORD: &str = "qbittorrent_password";
pub const QBITTORRENT_API_KEY: &str = "qbittorrent_api_key";

const fn plain(
    name: &'static str,
    variable: &'static str,
    group: SettingGroup,
    feature: Feature,
    kind: SettingKind,
) -> Definition {
    Definition {
        name,
        variable,
        file_variable: None,
        group,
        service: None,
        feature,
        kind,
        default_value: None,
        range: None,
    }
}

const fn secret(
    name: &'static str,
    variables: (&'static str, &'static str),
    group: SettingGroup,
    feature: Feature,
) -> Definition {
    let mut definition = plain(name, variables.0, group, feature, SettingKind::Secret);
    definition.file_variable = Some(variables.1);
    definition
}

impl Definition {
    const fn of(mut self, service: SettingService) -> Self {
        self.service = Some(service);
        self
    }

    const fn with_default(mut self, value: &'static str) -> Self {
        self.default_value = Some(value);
        self
    }

    const fn within(mut self, min: u32, max: u32) -> Self {
        self.range = Some((min, max));
        self
    }

    const fn as_kind(mut self, kind: SettingKind) -> Self {
        self.kind = kind;
        self
    }
}

/// Addresses the owner chooses, each with the secrets the Depot sends there.
pub const SENT_TO: [(&str, &[&str]); 3] = [
    (PROWLARR_URL, &[PROWLARR_API_KEY]),
    (
        QBITTORRENT_URL,
        &[QBITTORRENT_API_KEY, QBITTORRENT_PASSWORD],
    ),
    // FlareSolverr opens the feeds, with the keys in their addresses.
    (FLARESOLVERR_URL, &[TORZNAB_URLS]),
];

/// In the order the page shows them.
pub static CATALOGUE: [Definition; 40] = {
    use SettingGroup as Group;
    use SettingKind as Kind;
    use SettingService as Service;
    [
        plain(
            PUBLIC_URL,
            config::PUBLIC_URL,
            Group::General,
            Feature::PublicAddress,
            Kind::WebAddress,
        ),
        plain(
            TRUSTED_PROXY,
            config::TRUSTED_PROXY,
            Group::Access,
            Feature::Proxy,
            Kind::IpAddress,
        ),
        plain(
            STORAGE_PATHS,
            config::STORAGE_PATHS,
            Group::Library,
            Feature::Storage,
            Kind::FolderList,
        ),
        plain(
            SHARES_DIR,
            config::SHARES_DIR,
            Group::Library,
            Feature::Shares,
            Kind::Folder,
        ),
        plain(
            "shared_upload_gb",
            config::SHARED_UPLOAD_GB,
            Group::Library,
            Feature::SharedUploads,
            Kind::Number,
        )
        .within(1, config::MAX_SHARED_UPLOAD_GB as u32),
        plain(
            IMPORT_DIR,
            config::IMPORT_DIR,
            Group::Imports,
            Feature::Imports,
            Kind::Folder,
        ),
        plain(
            RELEASED_DIR,
            config::RELEASED_DIR,
            Group::Imports,
            Feature::Imports,
            Kind::Folder,
        ),
        plain(
            TOOLS_DIR,
            config::TOOLS_DIR,
            Group::Imports,
            Feature::Imports,
            Kind::Folder,
        ),
        plain(
            FINISHED_DIR,
            config::FINISHED_DIR,
            Group::Imports,
            Feature::Imports,
            Kind::Folder,
        ),
        plain(
            "max_import_gb",
            config::MAX_IMPORT_GB,
            Group::Imports,
            Feature::Imports,
            Kind::Number,
        )
        .within(1, config::MAX_MAX_IMPORT_GB as u32)
        .with_default("256"),
        plain(
            PROWLARR_URL,
            config::PROWLARR_URL,
            Group::Imports,
            Feature::Acquisition,
            Kind::WebAddress,
        )
        .of(Service::Prowlarr),
        secret(
            PROWLARR_API_KEY,
            (config::PROWLARR_API_KEY, config::PROWLARR_API_KEY_FILE),
            Group::Imports,
            Feature::Acquisition,
        )
        .of(Service::Prowlarr),
        secret(
            TORZNAB_URLS,
            (config::TORZNAB_URLS, config::TORZNAB_URLS_FILE),
            Group::Imports,
            Feature::Acquisition,
        )
        .as_kind(Kind::SecretList)
        .of(Service::Torznab),
        plain(
            FLARESOLVERR_URL,
            config::FLARESOLVERR_URL,
            Group::Imports,
            Feature::Acquisition,
            Kind::WebAddress,
        )
        .of(Service::FlareSolverr),
        plain(
            QBITTORRENT_URL,
            config::QBITTORRENT_URL,
            Group::Imports,
            Feature::Acquisition,
            Kind::WebAddress,
        )
        .of(Service::Qbittorrent),
        secret(
            QBITTORRENT_API_KEY,
            (
                config::QBITTORRENT_API_KEY,
                config::QBITTORRENT_API_KEY_FILE,
            ),
            Group::Imports,
            Feature::Acquisition,
        )
        .of(Service::Qbittorrent),
        plain(
            QBITTORRENT_USERNAME,
            config::QBITTORRENT_USERNAME,
            Group::Imports,
            Feature::Acquisition,
            Kind::Text,
        )
        .of(Service::Qbittorrent),
        secret(
            QBITTORRENT_PASSWORD,
            (
                config::QBITTORRENT_PASSWORD,
                config::QBITTORRENT_PASSWORD_FILE,
            ),
            Group::Imports,
            Feature::Acquisition,
        )
        .of(Service::Qbittorrent),
        plain(
            "qbittorrent_category",
            config::QBITTORRENT_CATEGORY,
            Group::Imports,
            Feature::Acquisition,
            Kind::Text,
        )
        .of(Service::Qbittorrent)
        .with_default(config::DEFAULT_QBITTORRENT_CATEGORY),
        plain(
            "downloads_path_map",
            config::DOWNLOADS_PATH_MAP,
            Group::Imports,
            Feature::Acquisition,
            Kind::PathMap,
        )
        .of(Service::Qbittorrent),
        plain(
            "igdb_client_id",
            config::IGDB_CLIENT_ID,
            Group::Metadata,
            Feature::Igdb,
            Kind::Text,
        )
        .of(Service::Igdb),
        secret(
            "igdb_client_secret",
            (config::IGDB_CLIENT_SECRET, config::IGDB_CLIENT_SECRET_FILE),
            Group::Metadata,
            Feature::Igdb,
        )
        .of(Service::Igdb),
        secret(
            "steamgriddb_api_key",
            (
                config::STEAMGRIDDB_API_KEY,
                config::STEAMGRIDDB_API_KEY_FILE,
            ),
            Group::Metadata,
            Feature::SteamGridDb,
        )
        .of(Service::SteamGridDb),
        secret(
            "steam_api_key",
            (config::STEAM_API_KEY, config::STEAM_API_KEY_FILE),
            Group::Metadata,
            Feature::Steam,
        )
        .of(Service::Steam),
        secret(
            "retroachievements_api_key",
            (
                config::RETROACHIEVEMENTS_API_KEY,
                config::RETROACHIEVEMENTS_API_KEY_FILE,
            ),
            Group::Metadata,
            Feature::RetroAchievements,
        )
        .of(Service::RetroAchievements),
        secret(
            "modio_api_key",
            (config::MODIO_API_KEY, config::MODIO_API_KEY_FILE),
            Group::Metadata,
            Feature::Modio,
        )
        .of(Service::Modio),
        plain(
            "screenscraper_dev_id",
            config::SCREENSCRAPER_DEV_ID,
            Group::Metadata,
            Feature::ScreenScraper,
            Kind::Text,
        )
        .of(Service::ScreenScraper),
        secret(
            "screenscraper_dev_password",
            (
                config::SCREENSCRAPER_DEV_PASSWORD,
                config::SCREENSCRAPER_DEV_PASSWORD_FILE,
            ),
            Group::Metadata,
            Feature::ScreenScraper,
        )
        .of(Service::ScreenScraper),
        plain(
            "screenscraper_user",
            config::SCREENSCRAPER_USER,
            Group::Metadata,
            Feature::ScreenScraper,
            Kind::Text,
        )
        .of(Service::ScreenScraper),
        secret(
            "screenscraper_password",
            (
                config::SCREENSCRAPER_PASSWORD,
                config::SCREENSCRAPER_PASSWORD_FILE,
            ),
            Group::Metadata,
            Feature::ScreenScraper,
        )
        .of(Service::ScreenScraper),
        secret(
            "itad_api_key",
            (config::ITAD_API_KEY, config::ITAD_API_KEY_FILE),
            Group::Metadata,
            Feature::Itad,
        )
        .of(Service::Itad),
        plain(
            "discord_client_id",
            config::DISCORD_CLIENT_ID,
            Group::Discord,
            Feature::DiscordSignIn,
            Kind::Text,
        ),
        secret(
            "discord_client_secret",
            (
                config::DISCORD_CLIENT_SECRET,
                config::DISCORD_CLIENT_SECRET_FILE,
            ),
            Group::Discord,
            Feature::DiscordSignIn,
        ),
        secret(
            "discord_bot_token",
            (config::DISCORD_BOT_TOKEN, config::DISCORD_BOT_TOKEN_FILE),
            Group::Discord,
            Feature::DiscordBot,
        )
        .of(Service::Discord),
        plain(
            BACKUP_DIR,
            config::BACKUP_DIR,
            Group::Backups,
            Feature::Backups,
            Kind::Folder,
        ),
        plain(
            "backup_interval_hours",
            config::BACKUP_INTERVAL_HOURS,
            Group::Backups,
            Feature::Backups,
            Kind::Number,
        )
        .within(1, config::MAX_BACKUP_INTERVAL_HOURS)
        .with_default("24"),
        plain(
            "backup_keep",
            config::BACKUP_KEEP,
            Group::Backups,
            Feature::Backups,
            Kind::Number,
        )
        .within(1, config::MAX_BACKUP_KEEP)
        .with_default("7"),
        plain(
            "log_level",
            config::LOG_FILTER,
            Group::Advanced,
            Feature::Log,
            Kind::LogLevel,
        )
        .with_default(config::DEFAULT_LOG_FILTER),
        plain(
            "wake_on_lan",
            config::WAKE_ON_LAN,
            Group::Advanced,
            Feature::WakeOnLan,
            Kind::Switch,
        )
        .with_default("false"),
        plain(
            "wake_on_lan_broadcast",
            config::WAKE_ON_LAN_BROADCAST,
            Group::Advanced,
            Feature::WakeOnLan,
            Kind::IpAddress,
        )
        .with_default("255.255.255.255"),
    ]
};

/// Decided by the container or the start command: shown, never edited.
pub const LAYOUT: [(&str, &str); 6] = [
    ("bind_addr", config::BIND_ADDR),
    ("data_dir", config::DATA_DIR),
    ("admin_dir", config::ADMIN_DIR),
    ("tls_cert_file", config::TLS_CERT_FILE),
    ("tls_key_file", config::TLS_KEY_FILE),
    ("settings_key_file", config::SETTINGS_KEY_FILE),
];

pub fn find(name: &str) -> Option<&'static Definition> {
    CATALOGUE.iter().find(|definition| definition.name == name)
}

/// The setting behind a variable, or behind the variable naming its file.
pub fn by_variable(variable: &str) -> Option<&'static Definition> {
    CATALOGUE.iter().find(|definition| {
        definition.variable == variable || definition.file_variable == Some(variable)
    })
}

/// The official page each service's setup steps talk about, checked on
/// 2026-12-22.
pub const fn service_url(service: SettingService) -> &'static str {
    match service {
        SettingService::Igdb => "https://dev.twitch.tv/console/apps",
        SettingService::SteamGridDb => "https://www.steamgriddb.com/profile/preferences/api",
        SettingService::Steam => "https://steamcommunity.com/dev/apikey",
        SettingService::RetroAchievements => "https://retroachievements.org/controlpanel.php",
        SettingService::Modio => "https://mod.io/me/access",
        SettingService::Itad => "https://isthereanydeal.com/apps/my/",
        SettingService::ScreenScraper => {
            "https://www.screenscraper.fr/forumsujets.php?frub=12&numpage=0"
        }
        SettingService::Prowlarr => "https://wiki.servarr.com/prowlarr/settings",
        SettingService::Torznab => "https://github.com/Jackett/Jackett",
        SettingService::FlareSolverr => "https://github.com/FlareSolverr/FlareSolverr",
        SettingService::Qbittorrent => "https://github.com/qbittorrent/qBittorrent/wiki",
        SettingService::Discord => "https://discord.com/developers/applications",
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn names_and_variables_are_unique() {
        let names: HashSet<_> = CATALOGUE.iter().map(|setting| setting.name).collect();
        let variables: HashSet<_> = CATALOGUE.iter().map(|setting| setting.variable).collect();
        assert_eq!(names.len(), CATALOGUE.len());
        assert_eq!(variables.len(), CATALOGUE.len());
    }

    #[test]
    fn the_catalogue_covers_every_variable_in_the_example() {
        let example = include_str!("../../../../.env.example");
        for line in example.lines() {
            let line = line.trim_start_matches("# ");
            let Some((variable, _)) = line.split_once('=') else {
                continue;
            };
            if !variable.starts_with("PATINA_DEPOT_") || variable.contains(' ') {
                continue;
            }
            let is_known = by_variable(variable).is_some()
                || LAYOUT.iter().any(|(_, layout)| *layout == variable);
            assert!(is_known, "{variable} is not a setting");
        }
    }

    #[test]
    fn every_secret_can_come_from_a_file() {
        for setting in CATALOGUE.iter().filter(|setting| setting.is_secret()) {
            assert!(setting.file_variable.is_some(), "{}", setting.name);
        }
    }
}
