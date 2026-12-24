//! State shared by every request.

use std::sync::Arc;

use patina_core::api::AccessMode;
use sqlx::SqlitePool;

use crate::auth::limiter::{self, DownloadBudget, Limiter};
use crate::config::Config;
use crate::imports::DatMatches;
use crate::library::LibraryActivity;
use crate::routes::imports::ImportActivity;
use crate::runtime::Run;

#[derive(Clone)]
pub struct AppState(Arc<Inner>);

pub struct Inner {
    pub pool: SqlitePool,
    pub config: Config,
    /// The mode read at startup. A change in the settings applies on restart.
    pub access_mode: AccessMode,
    /// SHA-256 of the self-signed certificate, written into link URLs.
    pub certificate_fingerprint: Option<String>,
    pub owner_limiter: Limiter,
    pub key_limiter: Limiter,
    pub discord_limiter: Limiter,
    pub public_page_limiter: Limiter,
    pub downloads: DownloadBudget,
    pub library: LibraryActivity,
    pub import_activity: ImportActivity,
    pub dat_matches: DatMatches,
    /// What waits to be imported, as last read.
    pub intake: crate::intake::Intake,
    /// Folders of the shares tree the Depot looks through for games.
    pub disks: crate::disks::Disks,
    pub recogniser: crate::recognise::Recogniser,
    pub live: crate::live::Hub,
    pub metadata: crate::metadata::Activity,
    /// Searching and downloading, when configured.
    pub acquisition: Option<Arc<crate::acquire::pipeline::Acquisition>>,
    /// Whether the Discord bot is signed in now.
    pub discord_bot_connected: std::sync::atomic::AtomicBool,
    /// Spaces the Depot's ScreenScraper requests.
    pub screenscraper: crate::screenscraper::Throttle,
    pub itad: crate::itad::Throttle,
    /// Lookups at services the owner has keys for.
    pub sources: crate::sources::Sources,
    pub lookups: DownloadBudget,
    /// This start: its background work, activity and settings.
    pub run: Run,
}

impl std::ops::Deref for AppState {
    type Target = Inner;

    fn deref(&self) -> &Inner {
        &self.0
    }
}

impl AppState {
    /// How many tasks and requests hold this state, the caller included.
    #[cfg(test)]
    pub fn holders(&self) -> usize {
        Arc::strong_count(&self.0)
    }

    #[cfg(test)]
    pub fn new(
        pool: SqlitePool,
        config: Config,
        access_mode: AccessMode,
        certificate_fingerprint: Option<String>,
    ) -> Self {
        let run = Run::for_tests(&config.data_dir, access_mode);
        Self::for_run(pool, config, access_mode, certificate_fingerprint, run)
    }

    pub fn for_run(
        pool: SqlitePool,
        config: Config,
        access_mode: AccessMode,
        certificate_fingerprint: Option<String>,
        run: Run,
    ) -> Self {
        let acquisition = match (&config.acquisition, &config.import) {
            (Some(acquisition), Some(import)) => Some(Arc::new(
                crate::acquire::pipeline::Acquisition::new(acquisition.clone(), import.clone()),
            )),
            _ => None,
        };
        let key_policy = if access_mode == AccessMode::Public {
            limiter::CLIENT_KEYS_PUBLIC
        } else {
            limiter::CLIENT_KEYS_PRIVATE
        };
        Self(Arc::new(Inner {
            pool,
            config,
            access_mode,
            certificate_fingerprint,
            owner_limiter: Limiter::new(limiter::OWNER_LOGIN),
            key_limiter: Limiter::new(key_policy),
            discord_limiter: Limiter::new(limiter::DISCORD_LOGIN),
            public_page_limiter: Limiter::new(limiter::PUBLIC_PAGES),
            downloads: DownloadBudget::new(limiter::DOWNLOADS),
            library: LibraryActivity::default(),
            import_activity: ImportActivity::default(),
            dat_matches: DatMatches::default(),
            intake: crate::intake::Intake::default(),
            disks: crate::disks::Disks::default(),
            recogniser: crate::recognise::Recogniser::default(),
            live: crate::live::Hub::default(),
            metadata: crate::metadata::Activity::default(),
            discord_bot_connected: std::sync::atomic::AtomicBool::new(false),
            screenscraper: crate::screenscraper::Throttle::default(),
            itad: crate::itad::Throttle::default(),
            sources: crate::sources::Sources::default(),
            lookups: DownloadBudget::new(limiter::LOOKUPS),
            acquisition,
            run,
        }))
    }
}
