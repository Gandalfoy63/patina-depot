//! Games from the owner's disks: folders of the shares tree the Depot looks
//! through by itself, again and again. What it knows for certain goes to the
//! right folder of the library; the rest waits for an answer, or is left
//! alone.

mod decide;
mod files;
mod importer;
mod mover;
mod problem;
mod protected;
mod read;
mod scan;
pub mod shares;
pub mod store;
mod survey;
#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use patina_core::api::{DiskActivity, FolderUse, LeftAloneReason};
use tokio::sync::{Notify, Semaphore};

use crate::state::AppState;
use decide::Library;
use scan::ScanProgress;
use shares::{ShareError, UsedFolder};

/// A whole share is slow to walk.
pub const SCAN_INTERVAL_SECONDS: i64 = 6 * 60 * 60;
/// Something was still being written, or a service did not answer.
const SOON_SECONDS: i64 = 15 * 60;
/// Files this old are not being written any more.
const SETTLE_SECONDS: i64 = 10 * 60;
const TICK: Duration = Duration::from_secs(60);
/// A sleeping share takes a while to spin up.
const SHARE_TIMEOUT: Duration = Duration::from_secs(20);
const CHECK_TIMEOUT: Duration = Duration::from_secs(3);
const MAX_SHARE_READS: usize = 4;

/// The disks at work, for the page and between the workers.
pub struct Disks {
    scanning: Mutex<HashMap<String, Arc<ScanProgress>>>,
    importing: Mutex<Option<importer::Batch>>,
    /// Moves that could not go on, tried again after a scan.
    waiting_moves: Mutex<HashSet<i64>>,
    /// Hidden folders of moves nothing knows any more, for the page.
    leftovers: Mutex<Vec<String>>,
    scan_wake: Notify,
    import_wake: Notify,
    is_ending: Arc<AtomicBool>,
    /// Threads on a share that does not answer cannot be stopped: never more
    /// than a few.
    share_reads: Arc<Semaphore>,
    /// Plans are worked out one at a time.
    deciding: tokio::sync::Mutex<()>,
    settle_seconds: AtomicI64,
    /// Tests answer for the services.
    #[cfg(test)]
    known_games: Mutex<Option<Vec<(patina_core::platform::Platform, String)>>>,
}

impl Default for Disks {
    fn default() -> Self {
        Self {
            scanning: Mutex::default(),
            importing: Mutex::default(),
            waiting_moves: Mutex::default(),
            leftovers: Mutex::default(),
            scan_wake: Notify::new(),
            import_wake: Notify::new(),
            is_ending: Arc::default(),
            share_reads: Arc::new(Semaphore::new(MAX_SHARE_READS)),
            deciding: tokio::sync::Mutex::default(),
            settle_seconds: AtomicI64::new(SETTLE_SECONDS),
            #[cfg(test)]
            known_games: Mutex::default(),
        }
    }
}

impl Disks {
    pub fn wake_scan(&self) {
        self.scan_wake.notify_one();
    }

    pub fn wake_import(&self) {
        self.import_wake.notify_one();
    }

    /// Tries the moves that wait again.
    pub fn retry_moves(&self) {
        self.waiting_moves.lock().expect("never poisoned").clear();
        self.wake_import();
    }

    pub fn is_scanning(&self, disk: &str) -> bool {
        let scanning = self.scanning.lock().expect("never poisoned");
        scanning.contains_key(disk)
    }

    pub fn leftovers(&self) -> Vec<String> {
        self.leftovers.lock().expect("never poisoned").clone()
    }

    pub fn stop_scan(&self, disk: &str) {
        let scanning = self.scanning.lock().expect("never poisoned");
        if let Some(progress) = scanning.get(disk) {
            progress.stop.store(true, Ordering::SeqCst);
        }
    }

    fn end(&self) {
        self.is_ending.store(true, Ordering::SeqCst);
        let scanning = self.scanning.lock().expect("never poisoned");
        for progress in scanning.values() {
            progress.stop.store(true, Ordering::SeqCst);
        }
    }

    pub fn activity(&self, disk: &store::Disk) -> DiskActivity {
        let importing = self.importing.lock().expect("never poisoned");
        if let Some(batch) = importing.as_ref().filter(|batch| batch.disk == disk.name) {
            return batch.activity();
        }
        drop(importing);
        let scanning = self.scanning.lock().expect("never poisoned");
        if let Some(progress) = scanning.get(&disk.name) {
            return DiskActivity::Scanning {
                files: progress.files.load(Ordering::Relaxed),
            };
        }
        match &disk.failure {
            Some(code) => DiskActivity::Failed {
                reason: problem::sentence(*code).to_owned(),
                code: *code,
            },
            None => DiskActivity::Idle,
        }
    }
}

/// Runs for the life of the Depot. Moves an earlier run began are finished
/// or taken back first, whatever the settings are now.
pub async fn run(state: AppState) {
    let ending = async {
        state.run.stopped().await;
        state.disks.end();
    };
    tokio::join!(ending, importer::run(&state), survey::run(&state));
}

/// Waits for a call, the clock, or the end. False at the end.
async fn wait(state: &AppState, wake: &Notify) -> bool {
    tokio::select! {
        () = tokio::time::sleep(TICK) => true,
        () = wake.notified() => true,
        () = state.run.stopped() => false,
    }
}

/// Reads a share off the runtime, and gives up on one that does not answer.
pub async fn on_share<T: Send + 'static>(
    state: &AppState,
    timeout: Duration,
    work: impl FnOnce() -> Result<T, ShareError> + Send + 'static,
) -> Result<T, ShareError> {
    let turns = state.disks.share_reads.clone();
    let reading = async move {
        let turn = turns.acquire_owned().await.map_err(|_| ShareError::Away)?;
        tokio::task::spawn_blocking(move || {
            let _turn = turn;
            work()
        })
        .await
        .map_err(|error| {
            tracing::error!(%error, "a thread reading a share failed");
            ShareError::Away
        })?
    };
    tokio::time::timeout(timeout, reading)
        .await
        .unwrap_or(Err(ShareError::Away))
}

/// The Depot's own folders, and the disks except `but`.
pub async fn used_folders(
    state: &AppState,
    but: Option<&str>,
) -> Result<Vec<UsedFolder>, sqlx::Error> {
    let mut used = shares::used_folders(&state.config);
    let Some(tree) = &state.config.shares_dir else {
        return Ok(used);
    };
    for disk in store::disks(&state.pool).await? {
        if but != Some(disk.name.as_str()) {
            used.push(UsedFolder {
                path: tree.join(&disk.path),
                usage: FolderUse::Disk { name: disk.name },
            });
        }
    }
    Ok(used)
}

pub async fn list_folder(
    state: &AppState,
    path: String,
) -> Result<Result<patina_core::api::FolderListing, ShareError>, sqlx::Error> {
    let used = used_folders(state, None).await?;
    let tree = state.config.shares_dir.clone();
    Ok(on_share(state, SHARE_TIMEOUT, move || {
        shares::list(tree.as_deref(), &path, &used)
    })
    .await)
}

/// Checks a folder before it becomes a disk. Returns its path in the tree.
pub async fn check_new_disk(
    state: &AppState,
    path: String,
) -> Result<Result<String, ShareError>, sqlx::Error> {
    let used = used_folders(state, None).await?;
    let tree = state.config.shares_dir.clone();
    Ok(on_share(state, SHARE_TIMEOUT, move || {
        let clean = shares::clean_relative(&path)?;
        let clean = clean.to_str().ok_or(ShareError::Outside)?.to_owned();
        if clean.is_empty() {
            return Err(ShareError::Taken(
                "Choose one folder in the shares folder, not all of it.".to_owned(),
            ));
        }
        let folder = shares::resolve(tree.as_deref(), &clean)?;
        std::fs::read_dir(&folder).map_err(|_| ShareError::Unreadable)?;
        shares::check_free(&folder, &used)?;
        Ok(clean)
    })
    .await)
}

/// The disk's folder, and whether it can be written to. Short: the page
/// waits for it.
pub async fn look_at(state: &AppState, disk: &store::Disk) -> Result<(PathBuf, bool), ShareError> {
    let (tree, path) = (state.config.shares_dir.clone(), disk.path.clone());
    let known_depth = store::known_depth(&state.pool, &path)
        .await
        .map_err(|error| {
            tracing::error!(%error, "could not read how a disk was mounted");
            ShareError::Away
        })?;
    on_share(state, CHECK_TIMEOUT, move || {
        let folder = shares::resolve(tree.as_deref(), &path)?;
        if files::is_empty_mount(&folder, known_depth) {
            return Err(ShareError::Away);
        }
        std::fs::read_dir(&folder).map_err(|_| ShareError::Unreadable)?;
        let is_writable = files::is_writable(&folder);
        Ok((folder, is_writable))
    })
    .await
}

pub use files::identity as file_identity;
pub use problem::sentence;

async fn library(state: &AppState) -> Result<Library, sqlx::Error> {
    let games = store::library_games(&state.pool).await?;
    let files = store::switch_files(&state.pool).await?;
    let moved = store::moved_titles(&state.pool).await?;
    tokio::task::spawn_blocking(move || Library::new(&games, files, moved))
        .await
        .map_err(|error| sqlx::Error::Io(std::io::Error::other(error)))
}

/// Works the plan of a disk out again. Never during a scan with `is_over`:
/// what is not read yet is not a question yet.
pub async fn decide_disk(state: &AppState, disk: &str, is_over: bool) -> Result<(), sqlx::Error> {
    let Some(config) = state.config.import.as_ref() else {
        return Ok(());
    };
    let _turn = state.disks.deciding.lock().await;
    let library = library(state).await?;
    let services = crate::metadata::services(state);
    // An add-on follows its game, which may have changed in this very pass.
    for _ in 0..3 {
        let items = store::items(&state.pool, disk, None).await?;
        let decided = decide::decide(&items, &library, config, &services, is_over);
        if decided.is_empty() {
            break;
        }
        for (id, before, plan) in decided {
            store::save_plan(&state.pool, id, before, &plan).await?;
        }
    }
    state.disks.wake_import();
    Ok(())
}

/// Whether the owner's answer can bring this item in at all.
pub fn is_importable(item: &store::Item) -> bool {
    let reason = item
        .reading
        .as_ref()
        .and_then(|reading| reading.left_alone)
        .or_else(|| item.plan.left_alone_reason());
    !item.files.is_empty()
        && !matches!(
            reason,
            Some(LeftAloneReason::ConsoleBackup | LeftAloneReason::NotFinished)
        )
}

/// Undoes a move when its disk is there and nothing is in the way.
pub async fn check_undo(state: &AppState, one: &store::Move) -> Result<(), String> {
    let plan = one.plan.clone();
    let checked = on_share(state, SHARE_TIMEOUT, move || {
        if !mover::is_disk_there(&plan) {
            return Err(ShareError::Away);
        }
        mover::check_undo(&plan).map_err(|error| ShareError::Taken(error.to_string()))
    });
    checked.await.map_err(|error| error.to_string())
}

/// Whether the folders of a move are there, for the history's undo button.
pub fn is_undo_possible(disk_folders: &HashSet<PathBuf>, one: &store::Move) -> bool {
    one.state == store::MoveState::Done && disk_folders.contains(Path::new(&one.plan.disk))
}

/// The disk folders among `folders` that are there now.
pub async fn present_folders(state: &AppState, folders: HashSet<PathBuf>) -> HashSet<PathBuf> {
    let mut present = HashSet::new();
    for folder in folders {
        let path = folder.clone();
        let look = on_share(state, CHECK_TIMEOUT, move || Ok(path.is_dir()));
        if look.await.unwrap_or(false) {
            present.insert(folder);
        }
    }
    present
}
