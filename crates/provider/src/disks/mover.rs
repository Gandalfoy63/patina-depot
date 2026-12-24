//! Moves one item, so that a crash at any moment leaves at least one whole
//! copy of every file. Everything here blocks.
//!
//! 1. Staging: each file goes to a hidden folder beside its destination,
//!    renamed on the same file system, copied and compared elsewhere.
//! 2. Placing: the hidden folder gets its real name.
//! 3. Clearing: only now, only these files leave the disk.
//!
//! The caller records which step is under way before it begins. A stopped
//! staging is taken back, the two others are finished: each step can be run
//! again from any point of itself.

use std::collections::{BTreeSet, HashSet};
use std::fs::File;
use std::path::{Component, Path, PathBuf};

use patina_core::api::DiskProblem;
use serde::{Deserialize, Serialize};

use super::scan::{self, ItemFile};
use super::{files, problem};

pub const STAGING_PREFIX: &str = ".patina-disk-";
/// Between two reports of progress.
const COPY_STEP: u64 = 64 * 1024 * 1024;
/// A share may write a file's time down a little after the file.
const TIME_SLACK_SECONDS: i64 = 10;

/// The page's sentence comes from [`MoveError::problem`]; this text is what the
/// log and refusals say.
#[derive(Debug, thiserror::Error)]
pub enum MoveError {
    #[error("The files changed while they were being moved. They are looked at again.")]
    SourceChanged,
    #[error("A copy did not match its original, so nothing was moved. Check the disks.")]
    CopyDiffers,
    #[error("The library already has something in that place.")]
    DestinationTaken,
    #[error("The files are no longer in the library as they were moved.")]
    LibraryChanged,
    #[error("Something else is now where the files were on the disk.")]
    SourceTaken,
    #[error("Something was added to this game since. Undo that first, or take it out.")]
    HasMore,
    #[error("The archive holds a console's backup or keys, which are never brought in.")]
    Protected,
    #[error("The archive is damaged, or does not unpack safely.")]
    Archive(#[from] patina_importers::archive::ArchiveError),
    #[error("{}", problem::sentence(io_problem(.0)))]
    Io(#[from] std::io::Error),
    /// The Depot is ending: the next start takes the move from where it is.
    #[error("The Depot stopped in the middle of the move.")]
    Stopped,
    /// The move waits where it is until the library is back.
    #[error("The library's folder is not there now.")]
    LibraryAway,
    /// Another move's folder: nothing in it is this move's to remove.
    #[error("The library holds a hidden folder of another move.")]
    StagingTaken,
    #[error("Some files could not go back, and stay in a hidden folder of the library.")]
    FilesKept,
}

impl MoveError {
    pub fn problem(&self) -> DiskProblem {
        match self {
            Self::SourceChanged => DiskProblem::SourceChanged,
            Self::CopyDiffers => DiskProblem::CopyDiffers,
            Self::DestinationTaken => DiskProblem::DestinationTaken,
            Self::LibraryChanged => DiskProblem::LibraryChanged,
            Self::SourceTaken => DiskProblem::SourceTaken,
            Self::HasMore => DiskProblem::HasMore,
            Self::Protected => DiskProblem::Protected,
            Self::Archive(_) => DiskProblem::ArchiveDamaged,
            Self::Io(error) => io_problem(error),
            Self::Stopped => DiskProblem::Interrupted,
            Self::LibraryAway => DiskProblem::LibraryAway,
            Self::StagingTaken => DiskProblem::Other,
            Self::FilesKept => DiskProblem::FilesKept,
        }
    }
}

fn io_problem(error: &std::io::Error) -> DiskProblem {
    match error.kind() {
        std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::ReadOnlyFilesystem => {
            DiskProblem::NotWritable
        }
        std::io::ErrorKind::StorageFull | std::io::ErrorKind::QuotaExceeded => DiskProblem::NoSpace,
        std::io::ErrorKind::NotFound => DiskProblem::FileMissing,
        std::io::ErrorKind::AlreadyExists => DiskProblem::DestinationTaken,
        _ => DiskProblem::Other,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MovePlan {
    /// The disk's folder, in full.
    pub disk: PathBuf,
    /// Of that folder when the move began: less now means it is not mounted.
    pub mount_depth: usize,
    /// The library folder the destination is in, and its mounts likewise.
    pub library: PathBuf,
    pub library_depth: usize,
    /// The game's folder, in full.
    pub destination: PathBuf,
    /// Hidden, beside the destination, under a name no other move has.
    pub staging: PathBuf,
    pub files: Vec<ItemFile>,
    /// The item is a folder of its own, relative to the disk.
    pub folder: Option<String>,
    /// What stays in that folder because the owner left it out. Relative to
    /// the disk.
    pub left_out: Vec<String>,
    /// The main file of a ROM: what belongs to it is worked out again before
    /// the move.
    pub rom: Option<String>,
    /// False: the files stay on the disk too.
    pub takes_files: bool,
    /// Files join a game that is in the library already.
    pub is_addition: bool,
    /// The archive these files were unpacked from, relative to the disk.
    pub archive: Option<String>,
    /// That archive's volumes as they were unpacked. An undo needs them
    /// unchanged: they are the other copy.
    pub archive_files: Vec<ItemFile>,
    /// The manifest the Depot writes for a new game.
    pub manifest: Option<String>,
}

/// Called with the bytes done since the last call. An error stops the move
/// where it is.
pub type Report<'report> = &'report mut dyn FnMut(u64) -> Result<(), MoveError>;

fn manifest_path(folder: &Path) -> PathBuf {
    folder
        .join(patina_core::manifest::MANIFEST_DIR)
        .join(patina_core::manifest::MANIFEST_FILE)
}

/// A plan comes from the database: its paths are checked again.
fn inside(base: &Path, relative: &str) -> Result<PathBuf, MoveError> {
    let is_plain = !relative.is_empty()
        && Path::new(relative)
            .components()
            .all(|component| matches!(component, Component::Normal(_)));
    if !is_plain {
        return Err(MoveError::Io(std::io::ErrorKind::InvalidInput.into()));
    }
    Ok(base.join(relative))
}

/// A regular file at `path`, never a link. `None` when nothing is there.
fn file_at(path: &Path) -> Result<Option<std::fs::Metadata>, MoveError> {
    match std::fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_file() => Ok(Some(metadata)),
        Ok(_) => Err(MoveError::Io(std::io::ErrorKind::InvalidInput.into())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

/// Whether the folders above `path` still lead there without a link.
fn is_really_inside(base: &Path, path: &Path) -> bool {
    let (Ok(base), Some(Ok(parent))) = (base.canonicalize(), path.parent().map(Path::canonicalize))
    else {
        return false;
    };
    parent.starts_with(base)
}

fn is_as_scanned(file: &ItemFile, metadata: &std::fs::Metadata) -> bool {
    metadata.len() == file.size && files::changed_at(metadata) == file.changed_at
}

/// Writes what a folder holds to the disk, where the file system can.
fn sync_folder(folder: &Path) {
    if let Err(error) = File::open(folder).and_then(|folder| folder.sync_all()) {
        // Network shares often refuse this for folders; files are synced.
        tracing::debug!(%error, "could not sync a folder");
    }
}

fn hash(path: &Path) -> std::io::Result<blake3::Hash> {
    let mut hasher = blake3::Hasher::new();
    hasher.update_reader(File::open(path)?)?;
    Ok(hasher.finalize())
}

/// Copies to a name that is not taken, flushes, and compares both sides.
fn copy_checked(from: &Path, to: &Path, report: Report) -> Result<(), MoveError> {
    let source = File::open(from)?;
    let length = source.metadata()?.len();
    let mut target = File::create_new(to)?;
    let mut copied = 0;
    while copied < length {
        // Between two files the kernel copies by itself where it can, which
        // keeps the bytes on the server when both are on one share.
        let step = std::io::copy(&mut std::io::Read::take(&source, COPY_STEP), &mut target)?;
        if step == 0 {
            break;
        }
        copied += step;
        report(step)?;
    }
    target.sync_all()?;
    drop(target);
    let is_same =
        copied == length && std::fs::metadata(to)?.len() == length && hash(from)? == hash(to)?;
    if is_same {
        Ok(())
    } else {
        Err(MoveError::CopyDiffers)
    }
}

/// Renames, or copies to another file system. Never replaces a file.
/// Returns whether the original is still there.
fn transfer(from: &Path, to: &Path, may_rename: bool, report: Report) -> Result<bool, MoveError> {
    if may_rename {
        match files::rename_new(from, to) {
            Ok(()) => {
                report(std::fs::metadata(to)?.len())?;
                return Ok(false);
            }
            Err(error) if error.kind() == std::io::ErrorKind::CrossesDevices => {}
            Err(error) => return Err(error.into()),
        }
    }
    copy_checked(from, to, report)?;
    Ok(true)
}

/// Checks every file before the first is touched.
pub fn check_sources(plan: &MovePlan) -> Result<(), MoveError> {
    if plan.archive.is_some() {
        return check_archive(plan);
    }
    for file in &plan.files {
        let path = inside(&plan.disk, &file.from)?;
        let is_same = file_at(&path)?.is_some_and(|found| is_as_scanned(file, &found));
        if !is_same || !is_really_inside(&plan.disk, &path) {
            return Err(MoveError::SourceChanged);
        }
    }
    Ok(())
}

/// The archive is as it was scanned, every volume of it.
pub fn check_archive(plan: &MovePlan) -> Result<(), MoveError> {
    let mut is_same = !plan.archive_files.is_empty();
    for file in &plan.archive_files {
        let found = file_at(&inside(&plan.disk, &file.from)?)?;
        is_same &= found.is_some_and(|found| is_as_scanned(file, &found));
    }
    if is_same {
        Ok(())
    } else {
        Err(MoveError::SourceChanged)
    }
}

/// Files that belong to the item and are not in its plan came after the scan:
/// moving the others would tear the game in two.
fn check_nothing_new(plan: &MovePlan) -> Result<(), MoveError> {
    let known: HashSet<&str> = plan.files.iter().map(|file| file.from.as_str()).collect();
    if let Some(folder) = &plan.folder {
        let left_out: HashSet<PathBuf> = plan
            .left_out
            .iter()
            .map(|path| plan.disk.join(path))
            .collect();
        let entries = walkdir::WalkDir::new(inside(&plan.disk, folder)?)
            .follow_links(false)
            .into_iter()
            .filter_entry(|entry| !left_out.contains(entry.path()));
        for entry in entries {
            let entry = entry.map_err(std::io::Error::other)?;
            // Links and special files stay, as the scan said.
            if !entry.file_type().is_file() {
                continue;
            }
            let relative = scan::relative_to(&plan.disk, entry.path());
            if !relative.is_some_and(|path| known.contains(path.as_str())) {
                return Err(MoveError::SourceChanged);
            }
        }
    }
    if let Some(main) = &plan.rom {
        let main = inside(&plan.disk, main)?;
        // Renamed already: its parts went with it in the same moment.
        if file_at(&main)?.is_some() {
            let set = scan::rom_set(&main)?;
            let is_same = set.files.len() == plan.files.len()
                && set.files.iter().all(|path| {
                    scan::relative_to(&plan.disk, path)
                        .is_some_and(|path| known.contains(path.as_str()))
                });
            if set.is_unfinished || !is_same {
                return Err(MoveError::SourceChanged);
            }
        }
    }
    Ok(())
}

/// Whether the library is there, and not the empty folder its share is
/// mounted on. Files put there would be hidden once the share is back.
pub fn is_library_there(plan: &MovePlan) -> bool {
    files::is_there(&plan.library, plan.library_depth)
}

fn check_library(plan: &MovePlan) -> Result<(), MoveError> {
    if is_library_there(plan) {
        Ok(())
    } else {
        Err(MoveError::LibraryAway)
    }
}

/// Makes the hidden folder, which must be new. Returns what it is known by.
pub fn make_staging(plan: &MovePlan) -> Result<Option<files::Identity>, MoveError> {
    check_library(plan)?;
    if !plan.staging.starts_with(&plan.library) {
        return Err(MoveError::Io(std::io::ErrorKind::InvalidInput.into()));
    }
    let parent = plan
        .staging
        .parent()
        .ok_or(MoveError::Io(std::io::ErrorKind::InvalidInput.into()))?;
    std::fs::create_dir_all(parent)?;
    match std::fs::create_dir(&plan.staging) {
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            return Err(MoveError::StagingTaken);
        }
        made => made?,
    }
    for folder in plan.staging.ancestors().skip(1) {
        sync_folder(folder);
        if folder == plan.library {
            break;
        }
    }
    Ok(files::identity(&plan.staging))
}

/// Whether the disk is there, and not the empty folder it is mounted on.
pub fn is_disk_there(plan: &MovePlan) -> bool {
    files::is_there(&plan.disk, plan.mount_depth)
}

/// Step 1. Nothing in the library changes yet.
pub fn stage(plan: &MovePlan, report: Report) -> Result<(), MoveError> {
    check_library(plan)?;
    check_sources(plan)?;
    if !plan.is_addition && std::fs::symlink_metadata(&plan.destination).is_ok() {
        return Err(MoveError::DestinationTaken);
    }
    check_nothing_new(plan)?;
    let staging = make_staging(plan)?;
    for file in &plan.files {
        if files::identity(&plan.staging) != staging {
            // The share went away in the middle: nothing is made under it.
            return Err(MoveError::LibraryAway);
        }
        let from = inside(&plan.disk, &file.from)?;
        let to = inside(&plan.staging, &file.to)?;
        if plan.is_addition
            && std::fs::symlink_metadata(inside(&plan.destination, &file.to)?).is_ok()
        {
            return Err(MoveError::DestinationTaken);
        }
        std::fs::create_dir_all(to.parent().expect("a file inside the staging folder"))?;
        let is_copied = transfer(&from, &to, plan.takes_files, report)?;
        // Written to while it was copied: the copy may be of two halves.
        if is_copied && !file_at(&from)?.is_some_and(|found| is_as_scanned(file, &found)) {
            return Err(MoveError::SourceChanged);
        }
    }
    // A long copy leaves time for more files to arrive.
    check_nothing_new(plan)?;
    write_manifest(plan)
}

/// Ends step 1: the staging folder is then all the game's folder will be.
pub fn write_manifest(plan: &MovePlan) -> Result<(), MoveError> {
    if let Some(manifest) = &plan.manifest {
        let path = manifest_path(&plan.staging);
        // A folder can bring its own, from a Patina library.
        if file_at(&path)?.is_none() {
            std::fs::create_dir_all(path.parent().expect("inside the staging folder"))?;
            std::fs::write(&path, manifest)?;
            File::open(&path)?.sync_all()?;
        }
    }
    if plan.archive.is_some() {
        // Copies were flushed one by one; the unpacker does not do that.
        for file in &plan.files {
            File::open(inside(&plan.staging, &file.to)?)?.sync_all()?;
        }
    }
    sync_parents(&plan.staging, plan)
}

/// Writes down every folder under `top` that holds a file of the plan, then
/// `top` and the folder it is in.
fn sync_parents(top: &Path, plan: &MovePlan) -> Result<(), MoveError> {
    let mut folders: BTreeSet<PathBuf> = BTreeSet::from([top.to_owned()]);
    for file in &plan.files {
        let path = inside(top, &file.to)?;
        folders.extend(
            path.ancestors()
                .skip(1)
                .take_while(|folder| folder.starts_with(top))
                .map(Path::to_owned),
        );
    }
    let manifest = manifest_path(top);
    folders.extend(
        manifest
            .parent()
            .filter(|folder| folder.is_dir())
            .map(Path::to_owned),
    );
    // The deepest first.
    for folder in folders.iter().rev() {
        sync_folder(folder);
    }
    if let Some(parent) = top.parent() {
        sync_folder(parent);
    }
    Ok(())
}

/// Takes a stopped step 1 back: renamed files return, copies go. What may be
/// the only copy of a file never goes.
pub fn take_back(plan: &MovePlan) -> Result<(), MoveError> {
    if std::fs::symlink_metadata(&plan.staging).is_err() {
        return Ok(());
    }
    if plan.archive.is_some() {
        // Only what was unpacked: the archive never left the disk.
        std::fs::remove_dir_all(&plan.staging)?;
        return Ok(());
    }
    let mut is_kept = false;
    for file in &plan.files {
        let staged = inside(&plan.staging, &file.to)?;
        let source = inside(&plan.disk, &file.from)?;
        if file_at(&staged)?.is_none() {
            continue;
        }
        let is_full = file_at(&staged)?.is_some_and(|found| found.len() == file.size);
        match file_at(&source)? {
            // The original is there and whole: this one was a copy.
            Some(original) if is_as_scanned(file, &original) => std::fs::remove_file(&staged)?,
            Some(original) if original.len() == file.size => {
                // Touched since. The two are compared before one goes.
                if is_full && hash(&source)? != hash(&staged)? {
                    is_kept = true;
                } else {
                    std::fs::remove_file(&staged)?;
                }
            }
            // Something else is there now. A piece of a copy is no loss.
            Some(_) if !is_full && !plan.takes_files => std::fs::remove_file(&staged)?,
            Some(_) => is_kept = true,
            None if is_full && plan.takes_files => {
                std::fs::create_dir_all(source.parent().expect("a file on the disk"))?;
                // Only a rename takes an original away before the end, so a
                // rename brings it back. Where that cannot be, this is a copy
                // and its original is somewhere else: both stay.
                match files::rename_new(&staged, &source) {
                    Err(error) if error.kind() == std::io::ErrorKind::CrossesDevices => {
                        is_kept = true;
                    }
                    renamed => renamed?,
                }
            }
            // The owner took the original away while it was copied: a piece
            // must not take its name.
            None if !is_full && !plan.takes_files => std::fs::remove_file(&staged)?,
            None => is_kept = true,
        }
    }
    remove_own_manifest(plan, &plan.staging)?;
    remove_empty_folders(&plan.staging)?;
    if is_kept {
        return Err(MoveError::FilesKept);
    }
    Ok(())
}

/// Step 2: the game appears in the library, whole.
pub fn place(plan: &MovePlan) -> Result<(), MoveError> {
    check_library(plan)?;
    if std::fs::symlink_metadata(&plan.staging).is_err() {
        // Placed before a crash.
        return if plan.destination.is_dir() {
            Ok(())
        } else {
            Err(MoveError::LibraryChanged)
        };
    }
    if !plan.is_addition {
        files::rename_new(&plan.staging, &plan.destination).map_err(|error| {
            if error.kind() == std::io::ErrorKind::AlreadyExists {
                MoveError::DestinationTaken
            } else {
                MoveError::from(error)
            }
        })?;
        // Written down before an original goes: a power cut must not keep the
        // deletion and lose the new name.
        if let Some(parent) = plan.destination.parent() {
            sync_folder(parent);
        }
        return Ok(());
    }
    for file in &plan.files {
        let staged = inside(&plan.staging, &file.to)?;
        if file_at(&staged)?.is_none() {
            continue;
        }
        let target = inside(&plan.destination, &file.to)?;
        std::fs::create_dir_all(target.parent().expect("a file in the game's folder"))?;
        files::rename_new(&staged, &target).map_err(|error| {
            if error.kind() == std::io::ErrorKind::AlreadyExists {
                MoveError::DestinationTaken
            } else {
                error.into()
            }
        })?;
    }
    sync_parents(&plan.destination, plan)?;
    remove_empty_folders(&plan.staging)?;
    Ok(())
}

/// Takes a refused step 2 back to the staging folder, then to the disk.
pub fn unplace(plan: &MovePlan) -> Result<(), MoveError> {
    if plan.is_addition {
        for file in &plan.files {
            let staged = inside(&plan.staging, &file.to)?;
            let target = inside(&plan.destination, &file.to)?;
            // Still staged: the file in the library is someone else's.
            if file_at(&staged)?.is_some() {
                continue;
            }
            if file_at(&target)?.is_some_and(|found| found.len() == file.size) {
                std::fs::create_dir_all(staged.parent().expect("inside the staging folder"))?;
                files::rename_new(&target, &staged)?;
            }
        }
    }
    take_back(plan)
}

/// Step 3: the originals go, those that are as they were scanned and whose
/// copy is in the library. Then the folders this left empty.
pub fn clear(plan: &MovePlan) -> Result<(), MoveError> {
    check_library(plan)?;
    if !plan.destination.is_dir() {
        return Err(MoveError::LibraryChanged);
    }
    if !plan.takes_files || plan.archive.is_some() {
        return Ok(());
    }
    for file in &plan.files {
        let source = inside(&plan.disk, &file.from)?;
        let Some(original) = file_at(&source)? else {
            continue;
        };
        let placed = file_at(&inside(&plan.destination, &file.to)?)?;
        let is_placed = placed.is_some_and(|placed| placed.len() == file.size);
        if is_placed && is_as_scanned(file, &original) && is_really_inside(&plan.disk, &source) {
            std::fs::remove_file(&source)?;
        } else {
            tracing::warn!("a file changed on the disk after its copy: it stays there");
        }
    }
    if let Some(folder) = &plan.folder {
        let folder = inside(&plan.disk, folder)?;
        if folder.is_dir() {
            remove_empty_folders(&folder)?;
        }
    }
    // Only the folders these files were in: an empty one beside them was
    // empty before.
    let mut left: Vec<PathBuf> = Vec::new();
    for file in &plan.files {
        if let Some(folder) = inside(&plan.disk, &file.from)?.parent()
            && folder != plan.disk
            && !left.iter().any(|known| known == folder)
        {
            left.push(folder.to_owned());
        }
    }
    for folder in left {
        remove_empty_folder(&folder)?;
    }
    Ok(())
}

/// Whether the move can be undone now: the files are in the library as they
/// were put there, and their places on the disk are free.
pub fn check_undo(plan: &MovePlan) -> Result<(), MoveError> {
    check_library(plan)?;
    if plan.archive.is_some() && check_archive(plan).is_err() {
        // The unpacked game may then be the only copy.
        return Err(MoveError::SourceTaken);
    }
    for file in &plan.files {
        let placed = file_at(&inside(&plan.destination, &file.to)?)?;
        let is_placed = placed
            .as_ref()
            .is_some_and(|placed| placed.len() == file.size);
        if plan.archive.is_some() {
            if !placed.is_some_and(|placed| is_as_unpacked(file, &placed)) {
                return Err(MoveError::LibraryChanged);
            }
            continue;
        }
        match file_at(&inside(&plan.disk, &file.from)?)? {
            _ if !is_placed => return Err(MoveError::LibraryChanged),
            None => {}
            Some(original) if original.len() == file.size => {}
            Some(_) => return Err(MoveError::SourceTaken),
        }
    }
    if !plan.is_addition && has_more(plan) {
        return Err(MoveError::HasMore);
    }
    Ok(())
}

/// A patched file of the same size is no longer what the archive holds.
fn is_as_unpacked(file: &ItemFile, found: &std::fs::Metadata) -> bool {
    found.len() == file.size
        && files::changed_at(found).abs_diff(file.changed_at) <= TIME_SLACK_SECONDS.unsigned_abs()
}

/// Files in the game's folder that this move did not put there.
fn has_more(plan: &MovePlan) -> bool {
    let known: std::collections::HashSet<PathBuf> = plan
        .files
        .iter()
        .map(|file| plan.destination.join(&file.to))
        .collect();
    walkdir::WalkDir::new(&plan.destination)
        .into_iter()
        .filter_entry(|entry| entry.file_name() != patina_core::manifest::MANIFEST_DIR)
        .filter_map(Result::ok)
        .any(|entry| !entry.file_type().is_dir() && !known.contains(entry.path()))
}

/// Puts the files back where they were. Can be run again after a crash.
pub fn put_back(plan: &MovePlan, report: Report) -> Result<(), MoveError> {
    check_library(plan)?;
    if plan.archive.is_some() && check_archive(plan).is_err() {
        return Err(MoveError::SourceTaken);
    }
    for file in &plan.files {
        let placed = inside(&plan.destination, &file.to)?;
        let Some(found) = file_at(&placed)? else {
            // Back already, or the caller's check would have refused.
            continue;
        };
        if plan.archive.is_some() {
            if !is_as_unpacked(file, &found) {
                return Err(MoveError::LibraryChanged);
            }
            std::fs::remove_file(&placed)?;
            continue;
        }
        let source = inside(&plan.disk, &file.from)?;
        if let Some(original) = file_at(&source)? {
            if original.len() != file.size || hash(&source)? != hash(&placed)? {
                return Err(MoveError::SourceTaken);
            }
            std::fs::remove_file(&placed)?;
            continue;
        }
        let folder = source.parent().expect("a file on the disk");
        std::fs::create_dir_all(folder)?;
        if !is_really_inside(&plan.disk, &source) {
            return Err(MoveError::SourceTaken);
        }
        match files::rename_new(&placed, &source) {
            Ok(()) => report(file.size)?,
            Err(error) if error.kind() == std::io::ErrorKind::CrossesDevices => {
                // Under a hidden name until it is whole.
                let name = plan.staging.file_name().unwrap_or_default();
                let partial = folder.join(name);
                if file_at(&partial)?.is_some() {
                    std::fs::remove_file(&partial)?;
                }
                copy_checked(&placed, &partial, report)?;
                files::rename_new(&partial, &source)?;
                sync_folder(folder);
                std::fs::remove_file(&placed)?;
            }
            Err(error) => return Err(error.into()),
        }
    }
    if plan.destination.is_dir() && !plan.is_addition && !has_more(plan) {
        let metadata = plan.destination.join(patina_core::manifest::MANIFEST_DIR);
        remove_own_manifest(plan, &plan.destination)?;
        if metadata.is_dir() {
            remove_empty_folders(&metadata)?;
        }
    }
    if plan.destination.is_dir() {
        remove_empty_folders(&plan.destination)?;
    }
    Ok(())
}

/// Removes the manifest when it is the one this move wrote.
fn remove_own_manifest(plan: &MovePlan, folder: &Path) -> Result<(), MoveError> {
    let path = manifest_path(folder);
    let is_an_item = plan.files.iter().any(|file| folder.join(&file.to) == path);
    if plan.manifest.is_some() && !is_an_item && file_at(&path)?.is_some() {
        std::fs::remove_file(path)?;
    }
    Ok(())
}

/// Removes `folder` and the folders in it that hold nothing. One with
/// anything in it stays.
fn remove_empty_folders(folder: &Path) -> std::io::Result<()> {
    for entry in walkdir::WalkDir::new(folder)
        .contents_first(true)
        .follow_links(false)
    {
        let entry = entry.map_err(std::io::Error::other)?;
        if !entry.file_type().is_dir() {
            continue;
        }
        remove_empty_folder(entry.path())?;
    }
    Ok(())
}

/// Refused by the system when anything is in it, which is fine.
fn remove_empty_folder(folder: &Path) -> std::io::Result<()> {
    match std::fs::remove_dir(folder) {
        Err(error)
            if !matches!(
                error.kind(),
                std::io::ErrorKind::DirectoryNotEmpty | std::io::ErrorKind::NotFound
            ) =>
        {
            Err(error)
        }
        _ => Ok(()),
    }
}
