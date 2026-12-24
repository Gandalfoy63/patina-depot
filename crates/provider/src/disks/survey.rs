//! Scans a disk: walks it, reads what is new, asks the services for the
//! names it cannot tell, and keeps the plan up to date meanwhile, so that
//! certain games go in while the scan goes on.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use patina_core::api::{DiskProblem, RecognisedGame};
use patina_core::platform::Platform;

use super::scan::{Found, LeftOut, ScanProgress, Walked};
use super::shares::{self, ShareError};
use super::store::{self, Decided, Disk, Status};
use super::{SCAN_INTERVAL_SECONDS, SOON_SECONDS, decide, problem, read, scan, wait};
use crate::db::now_seconds;
use crate::metadata;
use crate::state::AppState;

/// A walk with no new file for this long is on a share that went away.
const STALL: Duration = Duration::from_secs(5 * 60);
/// One item: a large disc image is hashed from a slow share.
const READ_TIMEOUT: Duration = Duration::from_secs(60 * 60);
const DECIDE_EVERY: Duration = Duration::from_secs(5);
const LOOKUP_PACE: Duration = Duration::from_secs(2);
const LOOKUP_TIMEOUT: Duration = Duration::from_secs(90);
const MAX_LOOKUP_FAILURES: u32 = 3;

pub async fn run(state: &AppState) {
    if state.config.import.is_none() || state.config.shares_dir.is_none() {
        return;
    }
    if let Err(error) = store::ask_new_services(&state.pool, &metadata::services(state)).await {
        tracing::error!(%error, "could not ask new services about the open questions");
    }
    loop {
        match store::disks(&state.pool).await {
            Ok(disks) => {
                let now = now_seconds();
                let due = disks.iter().filter(|disk| disk.is_scan_due(now));
                if !scan_round(state, due.collect()).await {
                    return;
                }
            }
            Err(error) => tracing::error!(%error, "could not read the disks"),
        }
        if !wait(state, &state.disks.scan_wake).await {
            return;
        }
    }
}

/// Every disk is looked through before the names of any are asked for: that
/// can take many minutes, and holds up no game that needs no name. False when
/// the Depot ends.
pub async fn scan_round(state: &AppState, due: Vec<&Disk>) -> bool {
    let mut with_names = Vec::new();
    let has_others = due.len() > 1;
    for disk in due {
        if state.disks.is_ending.load(Ordering::SeqCst) {
            return false;
        }
        match scan(state, disk, has_others).await {
            Ok(Scanned::Whole) => {}
            Ok(Scanned::WithoutNames) => with_names.push(disk),
            Err(error) => tracing::error!(%error, disk = disk.name, "a disk scan failed"),
        }
    }
    for disk in with_names {
        if state.disks.is_ending.load(Ordering::SeqCst) {
            return false;
        }
        // The owner can have changed it, or forgotten it, in the meantime.
        let scanned = match store::disk(&state.pool, &disk.name).await {
            Ok(Some(disk)) => scan(state, &disk, false).await.map(|_| ()),
            Ok(None) => Ok(()),
            Err(error) => Err(error),
        };
        if let Err(error) = scanned {
            tracing::error!(%error, disk = disk.name, "a disk scan failed");
        }
    }
    true
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scanned {
    Whole,
    /// The scan stays due: its names are still to be asked for.
    WithoutNames,
}

#[cfg(test)]
pub async fn scan_disk(state: &AppState, disk: &Disk) -> Result<(), sqlx::Error> {
    scan(state, disk, false).await.map(|_| ())
}

/// One scan, with its entry in the activity.
pub async fn scan(
    state: &AppState,
    disk: &Disk,
    puts_names_off: bool,
) -> Result<Scanned, sqlx::Error> {
    let progress = Arc::new(ScanProgress::default());
    {
        let mut scanning = state.disks.scanning.lock().expect("never poisoned");
        scanning.insert(disk.name.clone(), progress.clone());
    }
    let result = scan_inner(state, disk, &progress, puts_names_off).await;
    let mut scanning = state.disks.scanning.lock().expect("never poisoned");
    scanning.remove(&disk.name);
    result
}

async fn scan_inner(
    state: &AppState,
    disk: &Disk,
    progress: &Arc<ScanProgress>,
    puts_names_off: bool,
) -> Result<Scanned, sqlx::Error> {
    let pool = &state.pool;
    let used = super::used_folders(state, Some(&disk.name)).await?;
    let (tree, path) = (state.config.shares_dir.clone(), disk.path.clone());
    let known_depth = store::known_depth(pool, &disk.path).await?;
    let checked = super::on_share(state, super::SHARE_TIMEOUT, move || {
        let root = shares::resolve(tree.as_deref(), &path)?;
        shares::check_free(&root, &used)?;
        if super::files::is_empty_mount(&root, known_depth) {
            return Err(ShareError::Away);
        }
        Ok((root, used))
    });
    let (root, used) = match checked.await {
        Ok(checked) => checked,
        // Away: the plan stays, and the scan is due until it is back.
        Err(ShareError::Away) => return Ok(Scanned::Whole),
        Err(error) => {
            let next = now_seconds() + SCAN_INTERVAL_SECONDS;
            let failure = Some(problem::of_share(&error));
            store::finish_scan(pool, &disk.name, next, failure).await?;
            return Ok(Scanned::Whole);
        }
    };

    let started_at = now_seconds();
    let walked = {
        let (root, progress) = (root.clone(), progress.clone());
        let skipped = disk.skipped_folders.clone();
        let walking = tokio::task::spawn_blocking(move || {
            let left_out = LeftOut::new(skipped, &used);
            scan::walk(&root, &left_out, &progress)
        });
        watch(walking, progress_of(state, disk)).await
    };
    let next_soon = || now_seconds() + SOON_SECONDS;
    let walked = match walked {
        Ok(walked) => walked,
        Err(reason) => {
            store::finish_scan(pool, &disk.name, next_soon(), Some(reason)).await?;
            return Ok(Scanned::Whole);
        }
    };
    let known = store::items(pool, &disk.name, None).await?;
    let has_open = known
        .iter()
        .any(|item| !matches!(item.plan.status, Status::Imported | Status::Importing));
    if walked.items.is_empty() && walked.failures == 0 && !walked.was_stopped && has_open {
        // An empty folder is what an unmounted share leaves behind.
        tracing::warn!(
            disk = disk.name,
            "a disk is suddenly empty: its plan is kept"
        );
        store::finish_scan(pool, &disk.name, next_soon(), None).await?;
        return Ok(Scanned::Whole);
    }
    if store::disk(pool, &disk.name).await?.is_none() {
        return Ok(Scanned::Whole);
    }
    if !walked.items.is_empty() {
        let root = root.clone();
        let depth = super::on_share(state, super::SHARE_TIMEOUT, move || {
            Ok(super::files::mount_depth(&root))
        });
        if let Ok(depth) = depth.await {
            store::save_depth(pool, &disk.path, depth).await?;
        }
    }
    let is_whole = walked.failures == 0 && !walked.was_stopped;
    let disk_path = root.to_string_lossy().into_owned();
    let has_later = store::save_walk(
        pool,
        &disk.name,
        &disk_path,
        &walked.items,
        is_whole,
        started_at,
    )
    .await?;

    let has_unsettled = read_items(state, disk, &root, walked, progress).await?;
    if puts_names_off && !progress.stop.load(Ordering::SeqCst) {
        let services = metadata::services(state);
        let items = store::items(pool, &disk.name, None).await?;
        if items
            .iter()
            .any(|item| decide::needs_lookup(item, &services))
        {
            return Ok(Scanned::WithoutNames);
        }
    }
    let has_unknown = look_up_names(state, disk, progress).await?;
    if progress.stop.load(Ordering::SeqCst) {
        // At the end of the Depot, the scan stays due and starts again.
        if !state.disks.is_ending.load(Ordering::SeqCst) {
            super::decide_disk(state, &disk.name, true).await?;
            let next = now_seconds() + SCAN_INTERVAL_SECONDS;
            store::finish_scan(pool, &disk.name, next, None).await?;
        }
        return Ok(Scanned::Whole);
    }
    super::decide_disk(state, &disk.name, true).await?;
    // A move found these changed while the scan went on.
    let has_changed = store::items(pool, &disk.name, None)
        .await?
        .iter()
        .any(|item| item.shape.is_empty());
    let next = if has_unsettled || has_unknown || has_later || has_changed {
        next_soon()
    } else {
        now_seconds() + SCAN_INTERVAL_SECONDS
    };
    store::finish_scan(pool, &disk.name, next, None).await?;
    // Moves that waited for this disk can go on.
    state.disks.retry_moves();
    Ok(Scanned::Whole)
}

fn progress_of(state: &AppState, disk: &Disk) -> Arc<ScanProgress> {
    let scanning = state.disks.scanning.lock().expect("never poisoned");
    scanning.get(&disk.name).cloned().unwrap_or_default()
}

/// Waits for a walk as long as it finds something.
async fn watch(
    mut walking: tokio::task::JoinHandle<std::io::Result<Walked>>,
    progress: Arc<ScanProgress>,
) -> Result<Walked, DiskProblem> {
    let mut last = 0;
    loop {
        match tokio::time::timeout(STALL, &mut walking).await {
            Ok(Ok(Ok(walked))) => return Ok(walked),
            Ok(Ok(Err(error))) => {
                tracing::warn!(%error, "a disk could not be read");
                return Err(DiskProblem::Unreadable);
            }
            Ok(Err(error)) => {
                tracing::error!(%error, "the disk scan thread failed");
                return Err(DiskProblem::Other);
            }
            Err(_) => {
                let files = progress.files.load(Ordering::Relaxed);
                if files == last {
                    // The thread ends by itself if the share ever answers.
                    progress.stop.store(true, Ordering::SeqCst);
                    return Err(DiskProblem::DiskSilent);
                }
                last = files;
            }
        }
    }
}

/// Reads what changed. Returns whether something is still being written.
async fn read_items(
    state: &AppState,
    disk: &Disk,
    root: &std::path::Path,
    walked: Walked,
    progress: &ScanProgress,
) -> Result<bool, sqlx::Error> {
    let settle = state.disks.settle_seconds.load(Ordering::Relaxed);
    let items = store::items(&state.pool, &disk.name, None).await?;
    let mut waiting: std::collections::HashMap<String, store::Item> = items
        .into_iter()
        .filter(|item| {
            item.reading.is_none()
                && !matches!(
                    item.plan.status,
                    Status::Importing | Status::Imported | Status::Failed
                )
        })
        .map(|item| (item.path.clone(), item))
        .collect();
    let mut to_read: Vec<(store::Item, Found)> = walked
        .items
        .into_iter()
        .filter_map(|found| Some((waiting.remove(&found.path)?, found)))
        // Changed again since: the next scan sees it whole.
        .filter(|(item, found)| item.shape == found.shape())
        .collect();
    // What needs no reading first, then what is quick.
    to_read.sort_by_key(|(_, found)| {
        (
            found.left_alone.is_none(),
            found.form == scan::Form::Archive,
        )
    });

    let data_dir = state.config.data_dir.clone();
    let dats =
        tokio::task::spawn_blocking(move || Arc::new(crate::library::load_dats(&data_dir).0))
            .await
            .map_err(|error| sqlx::Error::Io(std::io::Error::other(error)))?;
    let mut has_unsettled = false;
    let mut decided_at = Instant::now();
    for (item, found) in to_read {
        if progress.stop.load(Ordering::SeqCst) {
            break;
        }
        let quiet_since = now_seconds() - settle;
        // A clock that runs ahead must not keep a file waiting for ever.
        let is_settled = found.changed_at <= quiet_since || item.shape_since <= quiet_since;
        if !is_settled && found.left_alone.is_none() {
            has_unsettled = true;
            let plan = Decided::left_alone(patina_core::api::LeftAloneReason::NotFinished);
            store::save_plan(&state.pool, item.id, item.plan.status, &plan).await?;
            continue;
        }
        has_unsettled |= found.left_alone == Some(patina_core::api::LeftAloneReason::NotFinished);
        let (root, dats) = (root.to_owned(), dats.clone());
        let reading = tokio::task::spawn_blocking(move || read::read(&root, &found, &dats));
        match tokio::time::timeout(READ_TIMEOUT, reading).await {
            Ok(Ok(reading)) => {
                store::save_reading(&state.pool, item.id, &item.shape, &reading).await?;
            }
            Ok(Err(error)) => tracing::error!(%error, "could not read something on a disk"),
            Err(_) => {
                tracing::warn!("a disk stopped answering while something on it was read");
                return Ok(true);
            }
        }
        if decided_at.elapsed() > DECIDE_EVERY {
            super::decide_disk(state, &disk.name, false).await?;
            decided_at = Instant::now();
        }
    }
    super::decide_disk(state, &disk.name, false).await?;
    Ok(has_unsettled)
}

/// Asks for the names, each once, a little at a time. Returns whether some
/// were not answered: they are asked again later, and the owner can answer
/// first.
async fn look_up_names(
    state: &AppState,
    disk: &Disk,
    progress: &ScanProgress,
) -> Result<bool, sqlx::Error> {
    let items = store::items(&state.pool, &disk.name, None).await?;
    let services = metadata::services(state);
    let mut names: Vec<(Wanted, Vec<i64>)> = Vec::new();
    for item in items
        .iter()
        .filter(|item| decide::needs_lookup(item, &services))
    {
        let Some(wanted) = Wanted::of(item) else {
            continue;
        };
        match names.iter_mut().find(|(name, _)| *name == wanted) {
            Some((_, ids)) => ids.push(item.id),
            None => names.push((wanted, vec![item.id])),
        }
    }
    let mut failures = 0;
    let mut has_unknown = false;
    let mut decided_at = Instant::now();
    for (wanted, ids) in names {
        if progress.stop.load(Ordering::SeqCst) {
            break;
        }
        if failures >= MAX_LOOKUP_FAILURES {
            return Ok(true);
        }
        let Some(matches) = look_up(state, &wanted).await? else {
            failures += 1;
            has_unknown = true;
            continue;
        };
        failures = 0;
        for id in ids {
            // Read after the answer: a key can turn out to be refused.
            let services = metadata::services(state);
            store::save_matches(&state.pool, id, &matches, &services).await?;
        }
        if decided_at.elapsed() > DECIDE_EVERY {
            super::decide_disk(state, &disk.name, false).await?;
            decided_at = Instant::now();
        }
    }
    Ok(has_unknown)
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Wanted {
    title: String,
    platform: Platform,
    year: Option<i32>,
    steam_app: Option<u32>,
    /// The files do not say that they are this game: see [`read::Reading`].
    needs_proof: bool,
}

impl Wanted {
    fn of(item: &store::Item) -> Option<Self> {
        let reading = item.reading.as_ref()?;
        Some(Self {
            title: reading.guess.title.trim().to_owned(),
            platform: reading.guess.platform?,
            year: reading.year,
            steam_app: reading.steam_app,
            needs_proof: reading.needs_proof,
        })
    }

    fn key(&self) -> String {
        let number = |number: Option<i64>| number.map(|n| n.to_string()).unwrap_or_default();
        format!(
            "{}|{}|{}|{}",
            self.title.to_lowercase(),
            number(self.year.map(i64::from)),
            number(self.steam_app.map(i64::from)),
            if self.needs_proof { "name only" } else { "" }
        )
    }
}

/// `None` when a service did not answer.
async fn look_up(
    state: &AppState,
    wanted: &Wanted,
) -> Result<Option<Vec<RecognisedGame>>, sqlx::Error> {
    let platform = wanted.platform.info().folder;
    let key = wanted.key();
    if let Some(known) =
        store::cached_lookup(&state.pool, platform, &key, &metadata::services(state)).await?
    {
        return Ok(Some(known));
    }
    let Some(matches) = ask(state, wanted).await else {
        return Ok(None);
    };
    let services = metadata::services(state);
    store::cache_lookup(&state.pool, platform, &key, &services, &matches).await?;
    Ok(Some(matches))
}

#[cfg(test)]
fn known_for_tests(state: &AppState, wanted: &Wanted) -> Option<Vec<RecognisedGame>> {
    let known = state.disks.known_games.lock().expect("never poisoned");
    let same: Vec<_> = known
        .as_ref()?
        .iter()
        .filter(|(platform, title)| {
            *platform == wanted.platform && title.eq_ignore_ascii_case(&wanted.title)
        })
        .collect();
    Some(
        same.iter()
            .map(|(_, title)| RecognisedGame {
                title: title.clone(),
                is_certain: same.len() == 1 && !wanted.needs_proof,
            })
            .collect(),
    )
}

async fn ask(state: &AppState, wanted: &Wanted) -> Option<Vec<RecognisedGame>> {
    use crate::metadata::{lookup, names};
    use patina_core::metadata::MetadataService;

    #[cfg(test)]
    if let Some(known) = known_for_tests(state, wanted) {
        return Some(known);
    }
    tokio::time::sleep(LOOKUP_PACE).await;
    let name = names::Wanted {
        title: wanted.title.clone(),
        platform: wanted.platform,
        year: wanted.year,
        steam_app: wanted.steam_app,
    };
    let answered = tokio::time::timeout(LOOKUP_TIMEOUT, lookup::look_up(state, &name)).await;
    let answered = answered.ok()?.ok()?;
    // Steam only knows its own games: for a console, IGDB must say that the
    // game came out there.
    let says_platform = |service: MetadataService| match service {
        MetadataService::Igdb => true,
        MetadataService::Steam => wanted.platform == Platform::Pc,
        MetadataService::Steamgriddb => false,
    };
    let is_proven = |found: &lookup::Described| {
        let steam_id = found
            .details
            .ids
            .iter()
            .find(|id| id.service == MetadataService::Steam);
        // The folder may say that it is another game of that name.
        let is_other = wanted
            .steam_app
            .zip(steam_id)
            .is_some_and(|(app, found)| u64::from(app) != found.id);
        !is_other && (!wanted.needs_proof || answered.is_well_known)
    };
    let certain = answered.found.as_ref().filter(|found| is_proven(found));
    let certain = certain.and_then(|_| {
        answered
            .matches
            .iter()
            .position(|found| found.is_same_name && says_platform(found.service))
    });
    let mut games: Vec<RecognisedGame> = Vec::new();
    for (place, found) in answered.matches.iter().enumerate() {
        let is_certain = certain == Some(place);
        if let Some(known) = games.iter_mut().find(|game| game.title == found.title) {
            known.is_certain |= is_certain;
            continue;
        }
        games.push(RecognisedGame {
            title: found.title.clone(),
            is_certain,
        });
    }
    Some(games)
}
