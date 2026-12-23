//! One start of the Depot. A restart from the admin page ends a run and
//! begins the next one in the same process (`server::run`): its background
//! work stops, its connections close, the port is released and bound again.

use std::future::Future;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use patina_core::api::AccessMode;
use sqlx::SqlitePool;
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;

use crate::auth::limiter::{self, DownloadBudget};
use crate::db::now_seconds;
use crate::error::ApiError;
use crate::i18n::{Locale, translate};
use crate::logs::Logs;
use crate::proxies::SeenProxies;
use crate::settings::vault::Vault;
use crate::settings::{self, Environment, Values, store};

/// How often a waiting restart looks whether the work it waits for is done.
const WORK_CHECK_INTERVAL: Duration = Duration::from_millis(200);

/// Why this run is not what the owner asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartProblem {
    /// These saved settings are not used: together they are not valid.
    LeftOut(Vec<&'static str>),
    /// The saved settings did not start; the last ones that did are used.
    PreviousSettings,
    /// Neither did those: only the environment is used.
    EnvironmentOnly,
    ImportFolderUnusable,
    /// Runs as LAN until there is a certificate or a proxy.
    PublicNeedsCertificate,
    /// The owner did not come back after these changed.
    Undone(Vec<&'static str>),
}

/// Counts something until it drops.
pub struct ActivityGuard(Arc<AtomicU32>);

impl ActivityGuard {
    fn new(counter: &Arc<AtomicU32>) -> Self {
        counter.fetch_add(1, Ordering::SeqCst);
        Self(counter.clone())
    }
}

impl Drop for ActivityGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Refused, because the Depot is about to restart.
#[derive(Debug)]
pub struct Restarting;

impl Restarting {
    pub fn worded_in(self, locale: Locale) -> ApiError {
        ApiError::Conflict(translate(locale, "error-restarting", &[])).worded_in(locale)
    }
}

#[derive(Default)]
struct Activity {
    downloads: Arc<AtomicU32>,
    uploads: Arc<AtomicU32>,
    imports: Arc<AtomicU32>,
    grabs: Arc<AtomicU32>,
}

/// The settings a run started with.
pub struct StartedWith {
    /// What the configuration was read from.
    pub used: Values,
    /// Every setting as it resolved, whether it was used or not: what a
    /// change is compared with to know if it waits for a restart.
    pub effective: Values,
    /// The access mode in the settings, which may not be the one in use.
    pub access_mode: AccessMode,
    pub problems: Vec<StartProblem>,
}

pub struct Run {
    pub number: u32,
    pub started_at: i64,
    pub environment: Environment,
    pub vault: Arc<Vault>,
    pub logs: Arc<Logs>,
    pub started_with: StartedWith,
    pub proxies: Arc<SeenProxies>,
    /// Held while settings are checked and saved.
    pub saving: tokio::sync::Mutex<()>,
    pub tests: DownloadBudget,
    pub diagnostics: DownloadBudget,
    /// The last diagnostics, in no language yet.
    pub last_diagnostics: tokio::sync::Mutex<Option<Arc<crate::diagnostics::Findings>>>,
    activity: Activity,
    stop: CancellationToken,
    tasks: TaskTracker,
    restart: Notify,
    is_restarting: AtomicBool,
    undone: Mutex<Vec<&'static str>>,
    /// Unix seconds; zero when there is nothing to confirm.
    confirm_before: AtomicI64,
    owner_came: Notify,
}

impl Run {
    pub fn new(
        number: u32,
        environment: Environment,
        vault: Arc<Vault>,
        logs: Arc<Logs>,
        started_with: StartedWith,
        proxies: Arc<SeenProxies>,
    ) -> Self {
        Self {
            number,
            started_at: now_seconds(),
            environment,
            vault,
            logs,
            started_with,
            proxies,
            saving: tokio::sync::Mutex::default(),
            tests: DownloadBudget::new(limiter::SERVICE_TESTS),
            diagnostics: DownloadBudget::new(limiter::DIAGNOSTICS),
            last_diagnostics: tokio::sync::Mutex::default(),
            activity: Activity::default(),
            stop: CancellationToken::new(),
            tasks: TaskTracker::new(),
            restart: Notify::new(),
            is_restarting: AtomicBool::new(false),
            undone: Mutex::default(),
            confirm_before: AtomicI64::new(0),
            owner_came: Notify::new(),
        }
    }

    /// Background work that may stop anywhere: it is dropped when the run ends.
    pub fn spawn(&self, work: impl Future<Output = ()> + Send + 'static) {
        let stop = self.stop.clone();
        self.tasks.spawn(async move {
            stop.run_until_cancelled_owned(work).await;
        });
    }

    /// Background work that watches [`Self::stopped`] and ends by itself.
    pub fn spawn_until_done(&self, work: impl Future<Output = ()> + Send + 'static) {
        self.tasks.spawn(work);
    }

    /// Resolves when the run ends.
    pub async fn stopped(&self) {
        self.stop.cancelled().await;
    }

    /// Ends all background work and waits for it, up to `grace`.
    pub async fn stop_work(&self, grace: Duration) {
        self.stop.cancel();
        self.tasks.close();
        if tokio::time::timeout(grace, self.tasks.wait())
            .await
            .is_err()
        {
            tracing::warn!(
                left = self.tasks.len(),
                "background work did not stop in time"
            );
        }
    }

    pub fn end(&self) {
        self.stop.cancel();
    }

    pub fn is_restarting(&self) -> bool {
        self.is_restarting.load(Ordering::SeqCst)
    }

    pub fn ask_restart(&self) {
        self.is_restarting.store(true, Ordering::SeqCst);
        self.restart.notify_one();
    }

    /// Resolves once a restart was asked for and no import or grab runs. An
    /// import cut short would leave a half-moved game, and a grab cut short a
    /// torrent the Depot forgets, so both are waited for; new ones are
    /// refused meanwhile.
    pub async fn restart_asked(&self) {
        self.restart.notified().await;
        while self.active_imports() > 0 || self.activity.grabs.load(Ordering::SeqCst) > 0 {
            tokio::time::sleep(WORK_CHECK_INTERVAL).await;
        }
    }

    pub fn begin_download(&self) -> ActivityGuard {
        ActivityGuard::new(&self.activity.downloads)
    }

    pub fn begin_upload(&self) -> ActivityGuard {
        ActivityGuard::new(&self.activity.uploads)
    }

    /// Refused while a restart waits.
    pub fn begin_import(&self) -> Result<ActivityGuard, Restarting> {
        self.begin(&self.activity.imports)
    }

    /// Held from handing a release to qBittorrent until the Depot has noted
    /// it. Refused while a restart waits.
    pub fn begin_grab(&self) -> Result<ActivityGuard, Restarting> {
        self.begin(&self.activity.grabs)
    }

    fn begin(&self, counter: &Arc<AtomicU32>) -> Result<ActivityGuard, Restarting> {
        // Counted first: the restart looks at the count after its flag.
        let guard = ActivityGuard::new(counter);
        if self.is_restarting() {
            return Err(Restarting);
        }
        Ok(guard)
    }

    pub fn active_downloads(&self) -> u32 {
        self.activity.downloads.load(Ordering::SeqCst)
    }

    pub fn active_uploads(&self) -> u32 {
        self.activity.uploads.load(Ordering::SeqCst)
    }

    pub fn active_imports(&self) -> u32 {
        self.activity.imports.load(Ordering::SeqCst)
    }

    pub fn confirm_before(&self) -> Option<i64> {
        Some(self.confirm_before.load(Ordering::SeqCst)).filter(|at| *at > 0)
    }

    /// The owner reached the Depot with the settings it runs with.
    pub fn owner_was_here(&self) {
        if self.confirm_before.swap(0, Ordering::SeqCst) != 0 {
            self.owner_came.notify_one();
        }
    }

    /// A saved access mode or proxy can shut the owner out. They must use
    /// the admin page within `patience`, or those settings go back to what
    /// worked and the Depot restarts.
    pub fn expect_owner(&self, patience: Duration) {
        let seconds = i64::try_from(patience.as_secs()).unwrap_or(i64::MAX);
        self.confirm_before.store(
            now_seconds().saturating_add(seconds).max(1),
            Ordering::SeqCst,
        );
    }

    /// Whether the owner came within `patience`.
    pub async fn did_owner_come(&self, patience: Duration) -> bool {
        tokio::time::timeout(patience, self.owner_came.notified())
            .await
            .is_ok()
    }

    /// Puts back the settings of [`Self::expect_owner`], for the next run.
    /// Returns whether a restart brings them back: without a difference, it
    /// would only start the same way again.
    pub async fn undo(
        &self,
        pool: &SqlitePool,
        names: Vec<&'static str>,
        working_mode: AccessMode,
    ) -> Result<bool, sqlx::Error> {
        let _saving = self.saving.lock().await;
        for name in &names {
            if *name == ACCESS_MODE {
                let mut settings = crate::db::load_settings(pool).await?;
                settings.access_mode = working_mode;
                crate::db::save_settings(pool, &settings).await?;
            } else {
                store::restore_working(pool, name).await?;
            }
        }
        let saved = store::load(pool, &self.vault, store::Stage::Saved).await?;
        let now = settings::effective_values(&saved.values, &self.environment);
        let started_with = &self.started_with;
        let is_different = names.iter().any(|name| {
            if *name == ACCESS_MODE {
                working_mode != started_with.access_mode
            } else {
                now.get(name) != started_with.effective.get(name)
            }
        });
        if is_different {
            *self.undone.lock().expect("never poisoned") = names;
        }
        Ok(is_different)
    }

    pub fn take_undone(&self) -> Vec<&'static str> {
        std::mem::take(&mut *self.undone.lock().expect("never poisoned"))
    }
}

/// Named with the settings in a [`StartProblem`], though it is saved with
/// the Depot's name.
pub const ACCESS_MODE: &str = "access_mode";

#[cfg(test)]
impl Run {
    pub fn for_tests(data_dir: &std::path::Path, access_mode: AccessMode) -> Self {
        let environment = crate::settings::test_environment(&[]);
        Self::with_environment(data_dir, access_mode, environment)
    }

    pub fn with_environment(
        data_dir: &std::path::Path,
        access_mode: AccessMode,
        environment: Environment,
    ) -> Self {
        let effective = crate::settings::effective_values(&Values::default(), &environment);
        Self::new(
            1,
            environment,
            Arc::new(Vault::open(data_dir, None)),
            Arc::new(Logs::default()),
            StartedWith {
                used: Values::default(),
                effective,
                access_mode,
                problems: Vec::new(),
            },
            Arc::default(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run() -> (tempfile::TempDir, Run) {
        let data = tempfile::tempdir().unwrap();
        let run = Run::for_tests(data.path(), AccessMode::Lan);
        (data, run)
    }

    #[tokio::test]
    async fn a_restart_waits_for_imports_and_refuses_new_ones() {
        let (_data, run) = run();
        let import = run.begin_import().unwrap();
        run.ask_restart();
        assert!(run.begin_import().is_err());
        assert_eq!(run.active_imports(), 1, "a refused import is not counted");
        let waiting = tokio::time::timeout(Duration::from_millis(500), run.restart_asked()).await;
        assert!(waiting.is_err(), "the import still runs");

        run.ask_restart();
        drop(import);
        tokio::time::timeout(Duration::from_secs(5), run.restart_asked())
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn a_restart_waits_for_a_grab() {
        let (_data, run) = run();
        let grab = run.begin_grab().unwrap();
        run.ask_restart();
        assert!(run.begin_grab().is_err());
        let waiting = tokio::time::timeout(Duration::from_millis(500), run.restart_asked()).await;
        assert!(waiting.is_err(), "qBittorrent may have it already");
        run.ask_restart();
        drop(grab);
        tokio::time::timeout(Duration::from_secs(5), run.restart_asked())
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn stopping_ends_every_task() {
        let (_data, run) = run();
        let alive = Arc::new(AtomicU32::new(0));
        let guard = ActivityGuard::new(&alive);
        run.spawn(async move {
            let _guard = guard;
            std::future::pending::<()>().await;
        });
        tokio::task::yield_now().await;
        assert_eq!(alive.load(Ordering::SeqCst), 1);
        run.stop_work(Duration::from_secs(5)).await;
        assert_eq!(alive.load(Ordering::SeqCst), 0);
    }
}
