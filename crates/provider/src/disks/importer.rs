//! Brings ready items in: one worker, one item at a time. Every move is
//! written down before its first file is touched, and an interrupted one is
//! finished or taken back at the next start.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use patina_core::api::{AlertKind, DiskActivity, DiskItemKind, DiskMode, DiskProblem};
use patina_core::platform::Platform;
use patina_importers::archive::{self, ArchiveKind};

use super::decide::{self, Place};
use super::mover::{self, MoveError, MovePlan, STAGING_PREFIX};
use super::scan::{Form, ItemFile, LeftOut};
use super::store::{self, Disk, Item, Move, MoveState, NewMove, Status, Wanted};
use super::{SOON_SECONDS, files, protected, wait};
use crate::acquire::pipeline::{Held, HeldFiles};
use crate::config::{Config, ImportConfig};
use crate::db::now_seconds;
use crate::imports;
use crate::library::executables;
use crate::state::AppState;

/// A long batch shows up in the library now and then, not only at its end.
const SCAN_LIBRARY_EVERY: Duration = Duration::from_secs(5 * 60);
/// Left free on the library's disk.
const SPARE_BYTES: u64 = 1024 * 1024 * 1024;

/// What the page shows of the disk that is being imported.
#[derive(Debug, Clone)]
pub struct Batch {
    pub disk: String,
    title: String,
    done: u32,
    total: u32,
    done_bytes: i64,
    total_bytes: i64,
    /// Of the item that is going in now.
    moved: Arc<AtomicU64>,
    item_bytes: i64,
}

impl Batch {
    pub fn activity(&self) -> DiskActivity {
        let moved = i64::try_from(self.moved.load(Ordering::Relaxed)).unwrap_or(i64::MAX);
        DiskActivity::Importing {
            title: self.title.clone(),
            done: self.done,
            total: self.total,
            done_bytes: self.done_bytes.saturating_add(moved.min(self.item_bytes)),
            total_bytes: self.total_bytes,
        }
    }
}

pub enum Outcome {
    Imported,
    /// It stays on the disk, and its status says why.
    Refused,
    /// The disk cannot be imported from now: tried again at the next tick.
    Wait,
}

pub async fn run(state: &AppState) {
    if let Err(error) = find_leftovers(state).await {
        tracing::error!(%error, "could not look for folders of interrupted moves");
    }
    let mut to_show = false;
    let mut shown_at = Instant::now();
    loop {
        if state.disks.is_ending.load(Ordering::SeqCst) {
            return;
        }
        match pass(state, &mut to_show, &mut shown_at).await {
            Ok(()) => {}
            Err(error) => tracing::error!(%error, "the disk import could not go on"),
        }
        if to_show && !state.disks.is_ending.load(Ordering::SeqCst) {
            show(state).await;
            to_show = false;
        }
        if !wait(state, &state.disks.import_wake).await {
            return;
        }
    }
}

/// One library scan for the whole batch; it wakes the metadata too.
async fn show(state: &AppState) {
    tokio::select! {
        () = crate::routes::imports::scan_after_import(state) => {}
        () = state.run.stopped() => {}
    }
}

/// The page follows one batch until its end, whatever is worked out between two
/// of its items.
struct Shown<'state>(&'state AppState);

impl Shown<'_> {
    fn set(&self, batch: Option<Batch>) {
        *self.0.disks.importing.lock().expect("never poisoned") = batch;
    }
}

impl Drop for Shown<'_> {
    fn drop(&mut self) {
        self.set(None);
    }
}

/// Everything that can go in now.
async fn pass(
    state: &AppState,
    to_show: &mut bool,
    shown_at: &mut Instant,
) -> Result<(), sqlx::Error> {
    *to_show |= resume_all(state).await?;
    if state.config.import.is_none() || state.config.shares_dir.is_none() {
        return Ok(());
    }
    if let Some(config) = &state.config.import {
        // Seen while all is well, so that a share that goes away is noticed.
        library_at(state, &config.released).await?;
    }
    for disk in store::disks(&state.pool).await? {
        let shown = Shown(state);
        let (mut done, mut done_bytes) = (0, 0);
        while !state.disks.is_ending.load(Ordering::SeqCst) {
            // Read again each time: the owner can pause, stop or forget it.
            let Some(disk) = store::disk(&state.pool, &disk.name).await? else {
                break;
            };
            let (count, bytes, Some(id)) = store::queue(&state.pool, &disk.name).await? else {
                break;
            };
            let Some(item) = store::items(&state.pool, &disk.name, Some(id)).await?.pop() else {
                break;
            };
            let moved = Arc::new(AtomicU64::new(0));
            let title = item
                .reading
                .as_ref()
                .map_or_else(|| item.path.clone(), |reading| reading.guess.title.clone());
            shown.set(Some(Batch {
                disk: disk.name.clone(),
                title,
                done,
                total: done + count,
                done_bytes,
                total_bytes: done_bytes + bytes,
                moved: moved.clone(),
                item_bytes: item.size,
            }));
            match import_one(state, &disk, &item, moved).await? {
                Outcome::Wait => break,
                Outcome::Imported => {
                    *to_show = true;
                    done_bytes += item.size;
                }
                Outcome::Refused => {}
            }
            done += 1;
            let is_scanning = state.disks.is_scanning(&disk.name);
            super::decide_disk(state, &disk.name, !is_scanning).await?;
            if *to_show && shown_at.elapsed() > SCAN_LIBRARY_EVERY {
                show(state).await;
                *to_show = false;
                *shown_at = Instant::now();
            }
        }
        if done > 0 {
            note_failures(state, &disk.name).await?;
        }
    }
    Ok(())
}

/// One alert for a disk, not one for each of its items.
async fn note_failures(state: &AppState, disk: &str) -> Result<(), sqlx::Error> {
    if store::counts(&state.pool, disk).await?.failed > 0 {
        crate::health::raise(&state.pool, AlertKind::ImportFailed, disk).await
    } else {
        crate::health::resolve(&state.pool, AlertKind::ImportFailed, disk).await
    }
}

async fn refuse(
    state: &AppState,
    item: &Item,
    problem: DiskProblem,
) -> Result<Outcome, sqlx::Error> {
    store::set_status(&state.pool, item.id, Status::Failed, Some(problem)).await?;
    Ok(Outcome::Refused)
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, MoveError> + Send + 'static,
) -> Result<T, MoveError> {
    tokio::task::spawn_blocking(work)
        .await
        .unwrap_or_else(|error| Err(std::io::Error::other(error).into()))
}

/// The nearest folder above `path` that is there.
fn existing_parent(path: &Path) -> Option<&Path> {
    path.ancestors().find(|folder| folder.is_dir())
}

/// Blocking. Whether every file can be taken off the disk.
fn can_take(root: &Path, item: &Item) -> bool {
    let folders: HashSet<PathBuf> = item
        .files
        .iter()
        .filter_map(|file| Some(root.join(&file.from).parent()?.to_owned()))
        .collect();
    folders.iter().all(|folder| files::is_writable(folder))
}

/// Blocking. A move by rename needs no room.
fn has_space(root: &Path, destination: &Path, item: &Item, takes_files: bool) -> bool {
    let Some(target) = existing_parent(destination) else {
        return false;
    };
    if takes_files && item.form != Form::Archive && files::is_one_mount(root, target) {
        return true;
    }
    let size = u64::try_from(item.size).unwrap_or(u64::MAX);
    files::free_bytes(target).is_none_or(|free| free >= size.saturating_add(SPARE_BYTES))
}

/// The storage, released or tools folder that `folder` is in.
fn library_of(folder: &Path, config: &Config, import: &ImportConfig) -> Option<PathBuf> {
    let roots = config.storage_paths.iter().chain([&import.released]);
    roots
        .chain(&import.tools)
        .filter(|root| folder.starts_with(root))
        .max_by_key(|root| root.components().count())
        .cloned()
}

/// What is seen of a library folder, and what was known of it.
#[derive(Debug, Clone, Copy)]
struct Seen {
    is_dir: bool,
    depth: usize,
    known_depth: Option<usize>,
    has_games: bool,
    /// One of its games is where the Depot last saw it.
    has_game_there: bool,
    /// It can only be missing because it was never made.
    can_be_new: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Verdict {
    There,
    New,
    Away,
}

/// An unmounted share leaves an empty folder that looks like a library. Games
/// put in it would be hidden once the share is back, and look lost.
fn judge(seen: Seen) -> Verdict {
    match (seen.is_dir, seen.known_depth) {
        // The mounts changed, and the library is there all the same.
        (true, _) if seen.has_game_there => Verdict::There,
        (true, Some(known)) if seen.depth >= known => Verdict::There,
        (true, None) if !seen.has_games => Verdict::There,
        (false, None) if !seen.has_games && seen.can_be_new => Verdict::New,
        _ => Verdict::Away,
    }
}

/// How many mounts lie on the way to a library folder that is there. `None`
/// while it is away.
async fn library_at(state: &AppState, library: &Path) -> Result<Option<usize>, sqlx::Error> {
    let Some(name) = library.to_str() else {
        return Ok(None);
    };
    let known_depth = store::known_depth(&state.pool, name).await?;
    let games = store::some_game_folders(&state.pool, name).await?;
    let (path, tree) = (library.to_owned(), state.config.shares_dir.clone());
    let looked = super::on_share(state, super::SHARE_TIMEOUT, move || {
        let depth = files::mount_depth(&path);
        let seen = Seen {
            is_dir: path.is_dir(),
            depth,
            known_depth,
            has_games: !games.is_empty(),
            has_game_there: games.iter().any(|game| path.join(game).is_dir()),
            // A folder of the shares was picked, so it was there.
            can_be_new: !tree.is_some_and(|tree| path.starts_with(tree))
                && path.parent().is_some_and(Path::is_dir),
        };
        let verdict = judge(seen);
        if verdict == Verdict::New {
            std::fs::create_dir(&path).map_err(|error| {
                tracing::warn!(%error, "the library's folder could not be made");
                super::shares::ShareError::Away
            })?;
        }
        Ok((verdict != Verdict::Away).then_some(depth))
    });
    let depth = looked.await.unwrap_or(None);
    if let Some(depth) = depth
        && known_depth != Some(depth)
    {
        store::save_depth(&state.pool, name, depth).await?;
    }
    Ok(depth)
}

/// Hidden folders no move under way knows: after a database was restored, or
/// from another Depot. They may hold the only copy of a file, so they are
/// shown and never touched.
pub async fn find_leftovers(state: &AppState) -> Result<(), sqlx::Error> {
    /// `<platform>/<format>/<staging>`, and one more for games kept deeper.
    const DEPTH: usize = 4;
    let wanted = Wanted {
        is_unfinished: true,
        ..Wanted::default()
    };
    let known: HashSet<PathBuf> = store::moves(&state.pool, wanted, i64::MAX)
        .await?
        .into_iter()
        .map(|one| one.plan.staging)
        .collect();
    let mut roots = state.config.storage_paths.clone();
    if let Some(import) = &state.config.import {
        roots.push(import.released.clone());
        roots.extend(import.tools.clone());
    }
    roots.sort();
    roots.dedup();
    let looking = super::on_share(state, super::SHARE_TIMEOUT, move || {
        let mut found = Vec::new();
        for root in &roots {
            let name = root.file_name().unwrap_or_default().to_string_lossy();
            let entries = walkdir::WalkDir::new(root)
                .max_depth(DEPTH)
                .follow_links(false);
            for entry in entries.into_iter().filter_map(Result::ok) {
                let is_staging = entry.file_type().is_dir()
                    && entry
                        .file_name()
                        .to_string_lossy()
                        .starts_with(STAGING_PREFIX);
                if is_staging
                    && !known.contains(entry.path())
                    && let Some(path) = super::scan::relative_to(root, entry.path())
                {
                    found.push(format!("{name}/{path}"));
                }
            }
        }
        found.sort();
        found.dedup();
        Ok(found)
    });
    // A library that sleeps is looked through at the next start.
    if let Ok(found) = looking.await {
        if !found.is_empty() {
            tracing::warn!(
                folders = found.len(),
                "hidden folders of interrupted moves are in the library"
            );
        }
        *state.disks.leftovers.lock().expect("never poisoned") = found;
    }
    Ok(())
}

/// Where a game goes, for its plan.
struct Target<'place> {
    place: &'place Place,
    library: PathBuf,
    library_depth: usize,
    takes_files: bool,
    left_out: Vec<String>,
}

fn plan_for(root: &Path, item: &Item, target: Target<'_>) -> MovePlan {
    let place = target.place;
    let is_archive = item.form == Form::Archive;
    let files = if is_archive {
        // Known once it is unpacked.
        Vec::new()
    } else {
        item.files
            .iter()
            .map(|file| ItemFile {
                to: match &place.inside {
                    Some(folder) => format!("{folder}/{}", file.to),
                    None => file.to.clone(),
                },
                ..file.clone()
            })
            .collect()
    };
    let is_folder = matches!(
        item.form,
        Form::PcFolder | Form::Ps3Folder | Form::WiiUFolder | Form::Xbox360Folder | Form::Firmware
    );
    MovePlan {
        disk: root.to_owned(),
        mount_depth: files::mount_depth(root),
        library: target.library,
        library_depth: target.library_depth,
        destination: place.folder.clone(),
        // A number from the database comes again after a restore, and two
        // Depots can share a library.
        staging: place
            .folder
            .with_file_name(format!("{STAGING_PREFIX}{}", uuid::Uuid::new_v4())),
        files,
        folder: is_folder.then(|| item.path.clone()),
        left_out: target.left_out,
        rom: matches!(item.form, Form::Rom { .. }).then(|| item.path.clone()),
        takes_files: target.takes_files,
        is_addition: place.is_addition,
        archive: is_archive.then(|| item.path.clone()),
        archive_files: if is_archive {
            item.files.clone()
        } else {
            Vec::new()
        },
        manifest: place.game.as_ref().map(|(platform, format, version)| {
            let executable = item
                .reading
                .as_ref()
                .and_then(|reading| reading.executable.as_deref());
            manifest(
                &place.title,
                *platform,
                format,
                version.as_deref(),
                executable,
            )
        }),
    }
}

fn manifest(
    title: &str,
    platform: Platform,
    format: &str,
    version: Option<&str>,
    executable: Option<&str>,
) -> String {
    imports::new_manifest(title, platform, format, version, executable).to_json()
}

/// What qBittorrent has to do with an item.
enum Torrents {
    None,
    /// Still writing, or its request brings the files in.
    Busy {
        is_sure: bool,
    },
    /// These hold the files, and are done with them.
    Done(Vec<String>),
    /// One that is done has this name, and its folder is not known here. The
    /// files stay for it.
    Unsure,
}

/// `None` when qBittorrent did not answer.
async fn torrents_of(state: &AppState, root: &Path, item: &Item) -> Option<Torrents> {
    let Some(acquisition) = &state.acquisition else {
        return Some(Torrents::None);
    };
    let held = acquisition
        .torrents_holding(HeldFiles {
            root: root.to_owned(),
            path: item.path.clone(),
            files: item.files.iter().map(|file| file.from.clone()).collect(),
            size: u64::try_from(item.size).unwrap_or(0),
        })
        .await;
    let held = match held {
        Ok(held) => held,
        Err(error) => {
            tracing::warn!(%error, "qBittorrent did not say whether files on a disk are finished");
            return None;
        }
    };
    let is_busy = |one: &Held| !one.torrent.is_complete() || one.torrent.is_for_request();
    let is_sure = |one: &Held| one.is_sure;
    Some(if held.iter().any(is_busy) {
        Torrents::Busy {
            is_sure: held.iter().filter(|one| is_busy(one)).any(is_sure),
        }
    } else if held.is_empty() {
        Torrents::None
    } else if held.iter().all(is_sure) {
        Torrents::Done(held.into_iter().map(|one| one.torrent.hash).collect())
    } else {
        Torrents::Unsure
    })
}

/// The item is not touched now, and is looked at again before long.
async fn look_again(state: &AppState, disk: &Disk, item: i64) -> Result<Outcome, sqlx::Error> {
    store::forget_reading(&state.pool, item).await?;
    store::scan_by(&state.pool, &disk.name, now_seconds() + SOON_SECONDS).await?;
    Ok(Outcome::Refused)
}

async fn import_one(
    state: &AppState,
    disk: &Disk,
    item: &Item,
    moved: Arc<AtomicU64>,
) -> Result<Outcome, sqlx::Error> {
    let pool = &state.pool;
    let Some(config) = state.config.import.clone() else {
        return Ok(Outcome::Wait);
    };
    let Ok(_importing) = state.run.begin_import() else {
        return Ok(Outcome::Wait);
    };
    let Ok((root, _)) = super::look_at(state, disk).await else {
        return Ok(Outcome::Wait);
    };
    let library = super::library(state).await?;
    let Some(place) = decide::place(item, &library, &config) else {
        // Its game left the library in between.
        store::set_status(pool, item.id, Status::Found, None).await?;
        return Ok(Outcome::Refused);
    };
    let torrents = match torrents_of(state, &root, item).await {
        Some(Torrents::Busy { is_sure }) => {
            if !is_sure {
                store::set_failure(pool, &disk.name, Some(DiskProblem::TorrentPaths)).await?;
            }
            return look_again(state, disk, item.id).await;
        }
        Some(torrents) => torrents,
        None => {
            store::set_failure(pool, &disk.name, Some(DiskProblem::TorrentClientAway)).await?;
            return Ok(Outcome::Wait);
        }
    };
    let is_unsure = matches!(torrents, Torrents::Unsure);
    if is_unsure {
        store::set_failure(pool, &disk.name, Some(DiskProblem::TorrentPaths)).await?;
    }

    let Some(library) = library_of(&place.folder, &state.config, &config) else {
        return refuse(state, item, DiskProblem::LibraryChanged).await;
    };
    let Some(library_depth) = library_at(state, &library).await? else {
        store::set_failure(pool, &disk.name, Some(DiskProblem::LibraryAway)).await?;
        return Ok(Outcome::Wait);
    };
    let used = super::used_folders(state, Some(&disk.name)).await?;
    let checked = {
        let (root, item, folder) = (root.clone(), item.clone(), place.folder.clone());
        let wants_move = disk.mode == DiskMode::Move && item.form != Form::Archive && !is_unsure;
        let skipped = disk.skipped_folders.clone();
        blocking(move || {
            let takes_files = wants_move && can_take(&root, &item);
            // Only a folder the owner answered for can hold some.
            let has_left_out = item.form != Form::Archive
                && item.reading.as_ref().is_some_and(|one| one.needs_look);
            let left_out = if has_left_out {
                LeftOut::new(skipped, &used).inside(&root, &root.join(&item.path))
            } else {
                Vec::new()
            };
            let has_space = has_space(&root, &folder, &item, takes_files);
            Ok((takes_files, left_out, has_space))
        })
        .await
    };
    let (takes_files, left_out) = match checked {
        Ok((_, _, false)) => {
            store::set_failure(pool, &disk.name, Some(DiskProblem::NoSpace)).await?;
            return Ok(Outcome::Wait);
        }
        Ok((takes_files, left_out, _)) => (takes_files, left_out),
        Err(error) => {
            tracing::warn!(%error, "a game on a disk could not be looked at");
            return refuse(state, item, error.problem()).await;
        }
    };
    if let (true, Torrents::Done(hashes), Some(acquisition)) =
        (takes_files, torrents, &state.acquisition)
    {
        // Moving the files of a torrent would make it download them again.
        for hash in hashes {
            if let Err(error) = acquisition.forget_torrent(&hash).await {
                tracing::warn!(%error, "qBittorrent did not let go of files on a disk");
                store::set_failure(pool, &disk.name, Some(DiskProblem::TorrentClientAway)).await?;
                return Ok(Outcome::Wait);
            }
        }
    }
    // What a scan says of the paths stays until the next one.
    if disk
        .failure
        .is_some_and(|problem| problem != DiskProblem::TorrentPaths)
        && !is_unsure
    {
        store::set_failure(pool, &disk.name, None).await?;
    }

    let target = Target {
        place: &place,
        library,
        library_depth,
        takes_files,
        left_out,
    };
    let plan = plan_for(&root, item, target);
    let reading = item.reading.as_ref();
    let version = reading.and_then(|reading| reading.guess.version.as_deref());
    // On a PlayStation package this is the id of its game.
    let is_own_id = !(item.kind != DiskItemKind::Game && item.form == Form::Package);
    let title_id = reading
        .and_then(|reading| reading.title_id.as_deref())
        .filter(|_| is_own_id);
    let new = NewMove {
        disk,
        item,
        title: &place.title,
        title_id,
        version,
        plan: &plan,
        was_copied: !takes_files,
    };
    let Some(id) = store::begin_move(pool, new).await? else {
        // The owner changed something meanwhile: the queue is read again.
        return Ok(Outcome::Refused);
    };

    let staged = if plan.archive.is_some() {
        unpack(state, id, &place, plan.clone(), config.max_bytes).await?
    } else {
        let (plan, is_ending) = (plan.clone(), state.disks.is_ending.clone());
        blocking(move || {
            mover::stage(&plan, &mut |bytes| {
                moved.fetch_add(bytes, Ordering::Relaxed);
                if is_ending.load(Ordering::SeqCst) {
                    return Err(MoveError::Stopped);
                }
                Ok(())
            })
            .map(|()| plan)
        })
        .await
    };
    let plan = match staged {
        Ok(plan) => plan,
        // The next start takes it from there.
        Err(MoveError::Stopped) => return Ok(Outcome::Wait),
        Err(MoveError::LibraryAway) => {
            store::set_failure(pool, &disk.name, Some(DiskProblem::LibraryAway)).await?;
            return Ok(Outcome::Wait);
        }
        Err(error) => {
            return give_up(state, id, item.id, &plan, error, false).await;
        }
    };
    store::set_move_state(pool, id, MoveState::Placing, None).await?;
    finish(state, id, item.id, plan).await
}

/// From a whole staging folder to the end.
async fn finish(
    state: &AppState,
    id: i64,
    item: i64,
    plan: MovePlan,
) -> Result<Outcome, sqlx::Error> {
    let placing = plan.clone();
    match blocking(move || mover::place(&placing)).await {
        Ok(()) => {}
        // Whole in its hidden folder: it goes on when the library is back.
        Err(MoveError::LibraryAway) => return Ok(Outcome::Wait),
        Err(error) => return give_up(state, id, item, &plan, error, true).await,
    }
    store::set_move_state(&state.pool, id, MoveState::Clearing, None).await?;
    clear(state, id, item, plan).await
}

/// The originals go. A game that is not in its place is never called done.
async fn clear(
    state: &AppState,
    id: i64,
    item: i64,
    plan: MovePlan,
) -> Result<Outcome, sqlx::Error> {
    let pool = &state.pool;
    let destination = plan.destination.clone();
    match blocking(move || mover::clear(&plan)).await {
        Ok(()) => {
            tracing::info!(folder = %destination.display(), "a game from a disk is in the library");
        }
        Err(MoveError::LibraryAway) => return Ok(Outcome::Wait),
        Err(error @ MoveError::LibraryChanged) => {
            tracing::error!(%error, "a game left the library before its move ended");
            let problem = Some(error.problem());
            store::set_move_state(pool, id, MoveState::Failed, problem).await?;
            store::set_status(pool, item, Status::Failed, problem).await?;
            return Ok(Outcome::Refused);
        }
        Err(error) => {
            // Whole on both sides: nothing is lost, and nothing is retried.
            tracing::warn!(%error, "files stay on a disk after they were copied");
            store::set_was_copied(pool, id).await?;
        }
    }
    store::set_status(pool, item, Status::Imported, None).await?;
    store::set_move_state(pool, id, MoveState::Done, None).await?;
    Ok(Outcome::Imported)
}

/// Takes a move back that cannot be finished.
async fn give_up(
    state: &AppState,
    id: i64,
    item: i64,
    plan: &MovePlan,
    error: MoveError,
    was_placing: bool,
) -> Result<Outcome, sqlx::Error> {
    let pool = &state.pool;
    tracing::warn!(%error, "a game on a disk could not be brought in");
    let mut problem = error.problem();
    // What is in another move's folder is not this one's to take back.
    if !matches!(error, MoveError::StagingTaken) {
        let taken = plan.clone();
        let taken_back = blocking(move || {
            if was_placing {
                mover::unplace(&taken)
            } else {
                mover::take_back(&taken)
            }
        })
        .await;
        match taken_back {
            Ok(()) => {}
            Err(MoveError::FilesKept) => {
                problem = DiskProblem::FilesKept;
                find_leftovers_after(state, id, problem).await?;
            }
            Err(failure) => {
                tracing::error!(error = %failure, "a move could not be taken back yet");
                // What was placed is taken back again only from its own state.
                let state_now = if was_placing {
                    MoveState::Placing
                } else {
                    MoveState::Staging
                };
                store::set_move_state(pool, id, state_now, Some(DiskProblem::FilesKept)).await?;
                let mut waiting = state.disks.waiting_moves.lock().expect("never poisoned");
                waiting.insert(id);
                return Ok(Outcome::Refused);
            }
        }
    }
    store::set_move_state(pool, id, MoveState::Failed, Some(problem)).await?;
    if problem == DiskProblem::SourceChanged {
        store::forget_reading(pool, item).await?;
        if let Some(one) = move_of(state, id).await? {
            store::scan_by(pool, &one.disk, now_seconds() + SOON_SECONDS).await?;
        }
    } else {
        store::set_status(pool, item, Status::Failed, Some(problem)).await?;
    }
    Ok(Outcome::Refused)
}

async fn move_of(state: &AppState, id: i64) -> Result<Option<Move>, sqlx::Error> {
    let wanted = Wanted {
        id: Some(id),
        ..Wanted::default()
    };
    Ok(store::moves(&state.pool, wanted, 1).await?.pop())
}

/// The move is over, and its hidden folder stays: the page shows it.
async fn find_leftovers_after(
    state: &AppState,
    id: i64,
    problem: DiskProblem,
) -> Result<(), sqlx::Error> {
    store::set_move_state(&state.pool, id, MoveState::Failed, Some(problem)).await?;
    find_leftovers(state).await
}

/// Unpacks an archive into the staging folder. The archive stays on the disk.
async fn unpack(
    state: &AppState,
    id: i64,
    place: &Place,
    plan: MovePlan,
    max_bytes: u64,
) -> Result<Result<MovePlan, MoveError>, sqlx::Error> {
    let (game, title) = (place.game.clone(), place.title.clone());
    let unpacked = blocking(move || {
        mover::check_archive(&plan)?;
        if std::fs::symlink_metadata(&plan.destination).is_ok() {
            return Err(MoveError::DestinationTaken);
        }
        let archive = plan.disk.join(plan.archive.as_deref().unwrap_or_default());
        let kind = ArchiveKind::of(&archive).ok_or(MoveError::SourceChanged)?;
        mover::make_staging(&plan)?;
        archive::unpack(kind, &archive, &plan.staging, max_bytes)?;
        unwrap_folder(&plan.staging)?;
        let unpacked = list_unpacked(&plan.staging)?;
        let manifest = game.map(|(platform, format, version)| {
            let executable = executable_in(&unpacked, platform, &format, &title);
            manifest(
                &title,
                platform,
                &format,
                version.as_deref(),
                executable.as_deref(),
            )
        });
        Ok(MovePlan {
            files: unpacked,
            manifest,
            ..plan
        })
    })
    .await;
    let plan = match unpacked {
        Ok(plan) => plan,
        Err(error) => return Ok(Err(error)),
    };
    // The files are what an undo removes: written down before they are placed.
    store::set_move_plan(&state.pool, id, &plan).await?;
    let writing = plan.clone();
    let written = blocking(move || mover::write_manifest(&writing).map(|()| writing)).await;
    Ok(written)
}

/// Archives often wrap the game in one folder, or several.
fn unwrap_folder(staging: &Path) -> std::io::Result<()> {
    const MAX_WRAPPERS: usize = 4;
    for _ in 0..MAX_WRAPPERS {
        let root = imports::content_root(staging)?;
        if root == staging {
            return Ok(());
        }
        // Under a name nothing in it has, so that nothing is replaced.
        let wrapper = staging.join(format!(".patina-{}", uuid::Uuid::new_v4()));
        std::fs::rename(&root, &wrapper)?;
        for entry in std::fs::read_dir(&wrapper)? {
            let entry = entry?;
            std::fs::rename(entry.path(), staging.join(entry.file_name()))?;
        }
        std::fs::remove_dir(&wrapper)?;
    }
    Ok(())
}

fn list_unpacked(staging: &Path) -> Result<Vec<ItemFile>, MoveError> {
    let mut files = Vec::new();
    for entry in walkdir::WalkDir::new(staging).follow_links(false) {
        let entry = entry.map_err(std::io::Error::other)?;
        let name = entry.file_name().to_string_lossy();
        if protected::is_backup_file(&name) || protected::is_key_file(&name) {
            return Err(MoveError::Protected);
        }
        if !entry.file_type().is_file() {
            continue;
        }
        let metadata = std::fs::symlink_metadata(entry.path())?;
        let inside = entry
            .path()
            .strip_prefix(staging)
            .map_err(std::io::Error::other)?;
        let parts: Option<Vec<&str>> = inside.iter().map(|part| part.to_str()).collect();
        let to = parts.ok_or(MoveError::Io(std::io::ErrorKind::InvalidData.into()))?;
        files.push(ItemFile {
            from: String::new(),
            to: to.join("/"),
            size: metadata.len(),
            changed_at: files::changed_at(&metadata),
        });
    }
    if files.is_empty() {
        return Err(MoveError::Io(std::io::ErrorKind::InvalidData.into()));
    }
    Ok(files)
}

/// The file to start among what was unpacked, when there is one clear answer.
fn executable_in(
    files: &[ItemFile],
    platform: Platform,
    format: &str,
    title: &str,
) -> Option<String> {
    if platform != Platform::Pc {
        let mut fitting = files.iter().filter(|file| {
            protected::extension_of(&file.to).is_some_and(|extension| extension == format)
        });
        let first = fitting.next()?;
        return fitting.next().is_none().then(|| first.to.clone());
    }
    let found: Vec<_> = files
        .iter()
        .map(|file| crate::library::discover::FoundFile {
            path: file.to.clone(),
            size_bytes: file.size,
            modified_at: file.changed_at,
        })
        .collect();
    super::read::clear_program(&executables::rank(&found, title))
}

/// Finishes or takes back every interrupted move whose disk is there.
/// Returns whether the library changed.
async fn resume_all(state: &AppState) -> Result<bool, sqlx::Error> {
    let wanted = Wanted {
        is_unfinished: true,
        ..Wanted::default()
    };
    let mut has_changed = false;
    for one in store::moves(&state.pool, wanted, i64::MAX).await? {
        let is_waiting = {
            let waiting = state.disks.waiting_moves.lock().expect("never poisoned");
            waiting.contains(&one.id)
        };
        if is_waiting || state.disks.is_ending.load(Ordering::SeqCst) {
            continue;
        }
        let plan = one.plan.clone();
        let is_there = super::on_share(state, super::SHARE_TIMEOUT, move || {
            Ok(mover::is_disk_there(&plan) && mover::is_library_there(&plan))
        });
        if !is_there.await.unwrap_or(false) {
            // Its files are whole on one side: it goes on when both are back.
            continue;
        }
        let Ok(_importing) = state.run.begin_import() else {
            return Ok(has_changed);
        };
        let id = one.id;
        has_changed |= resume(state, one).await?;
        let is_unfinished = move_of(state, id).await?.is_some_and(|one| {
            !matches!(
                one.state,
                MoveState::Done | MoveState::Undone | MoveState::Failed
            )
        });
        if is_unfinished {
            // Not again at every look: after the next scan, or when asked.
            let mut waiting = state.disks.waiting_moves.lock().expect("never poisoned");
            waiting.insert(id);
        }
    }
    Ok(has_changed)
}

/// One interrupted move. Every step can be run again from any point of it.
pub async fn resume(state: &AppState, one: Move) -> Result<bool, sqlx::Error> {
    let pool = &state.pool;
    let item = store::find_item(pool, &one.disk, &one.item_path).await?;
    match one.state {
        MoveState::Staging => {
            let plan = one.plan.clone();
            match blocking(move || mover::take_back(&plan)).await {
                Ok(()) => {}
                Err(MoveError::FilesKept) => {
                    find_leftovers_after(state, one.id, DiskProblem::FilesKept).await?;
                    if let Some(item) = item {
                        let problem = Some(DiskProblem::FilesKept);
                        store::set_status(pool, item, Status::Failed, problem).await?;
                    }
                    return Ok(false);
                }
                Err(error) => {
                    tracing::error!(%error, "an interrupted move could not be taken back yet");
                    return Ok(false);
                }
            }
            let problem = DiskProblem::Interrupted;
            store::set_move_state(pool, one.id, MoveState::Failed, Some(problem)).await?;
            if let Some(item) = item {
                // Renamed files have new times: the next scan reads them.
                store::forget_reading(pool, item).await?;
                store::request_rescan(pool, &one.disk).await?;
                state.disks.wake_scan();
            }
            Ok(false)
        }
        MoveState::Placing => {
            let outcome = finish(state, one.id, item.unwrap_or(-1), one.plan).await?;
            Ok(matches!(outcome, Outcome::Imported))
        }
        MoveState::Clearing => {
            // After a power cut the new name can be missing: it is given again.
            let outcome = finish(state, one.id, item.unwrap_or(-1), one.plan).await?;
            Ok(matches!(outcome, Outcome::Imported))
        }
        MoveState::Undoing => {
            let plan = one.plan.clone();
            let is_ending = state.disks.is_ending.clone();
            let undone = blocking(move || {
                mover::put_back(&plan, &mut |_| {
                    if is_ending.load(Ordering::SeqCst) {
                        return Err(MoveError::Stopped);
                    }
                    Ok(())
                })
            })
            .await;
            if let Err(error) = undone {
                if !matches!(error, MoveError::Stopped) {
                    tracing::error!(%error, "a move could not be undone yet");
                    let problem = Some(error.problem());
                    store::set_move_state(pool, one.id, MoveState::Undoing, problem).await?;
                }
                return Ok(true);
            }
            store::set_move_state(pool, one.id, MoveState::Undone, None).await?;
            store::leave_item(pool, &one.disk, &one.item_path).await?;
            Ok(true)
        }
        MoveState::Done | MoveState::Undone | MoveState::Failed => Ok(false),
    }
}

#[cfg(test)]
pub async fn work_once(state: &AppState) -> Result<(), sqlx::Error> {
    let mut to_show = false;
    pass(state, &mut to_show, &mut Instant::now()).await?;
    if to_show {
        show(state).await;
    }
    Ok(())
}

#[cfg(test)]
pub async fn import_for_tests(
    state: &AppState,
    disk: &Disk,
    item: &Item,
) -> Result<Outcome, sqlx::Error> {
    import_one(state, disk, item, Arc::default()).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_mount_folder_is_not_the_library() {
        let seen = Seen {
            is_dir: true,
            depth: 3,
            known_depth: Some(3),
            has_games: true,
            has_game_there: true,
            can_be_new: false,
        };
        assert_eq!(judge(seen), Verdict::There);
        let unmounted = Seen {
            depth: 2,
            has_game_there: false,
            ..seen
        };
        assert_eq!(judge(unmounted), Verdict::Away);
        // Never seen well by this Depot, but its games are known.
        let never = Seen {
            known_depth: None,
            ..unmounted
        };
        assert_eq!(judge(never), Verdict::Away);
        // Moved to a disk of the computer itself: the games say so.
        let moved = Seen { depth: 1, ..seen };
        assert_eq!(judge(moved), Verdict::There);
        // Emptied by the owner, with its share there.
        let emptied = Seen {
            has_game_there: false,
            ..seen
        };
        assert_eq!(judge(emptied), Verdict::There);
        let gone = Seen {
            is_dir: false,
            ..emptied
        };
        assert_eq!(judge(gone), Verdict::Away);
        let fresh = Seen {
            known_depth: None,
            has_games: false,
            can_be_new: true,
            ..gone
        };
        assert_eq!(judge(fresh), Verdict::New);
        // A folder of the shares was picked: missing, it is away.
        let picked = Seen {
            can_be_new: false,
            ..fresh
        };
        assert_eq!(judge(picked), Verdict::Away);
    }
}
