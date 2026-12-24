//! Imports: files and archives the owner uploads or drops in the inbox
//! become games in the Depot's own library.
//!
//! The import folder (`PATINA_DEPOT_IMPORT_DIR`) holds `inbox/` (uploads and
//! dropped items) and `work/` (unpacking). Imported games go to the released
//! folder, in the launcher layout, scanned like any storage path: `library/`
//! in the import folder unless the owner chose one. Tools and system files go
//! to the tools folder when there is one. Games can also come from the folder
//! where another program puts its finished downloads. The Depot writes nowhere
//! else: the owner's storage paths stay read-only. Uploads are untrusted:
//! names are checked, archives unpack through the safe extraction (no `..`,
//! no absolute paths, no links, a size cap) and nothing from an import runs.

use std::path::{Path, PathBuf};

use patina_core::api::{ImportGuess, ImportOrigin, ImportPlatform, ImportRequest};
use patina_core::game::Store;
use patina_core::manifest::{
    CURRENT_SCHEMA_VERSION, GameManifest, LaunchManifest, MANIFEST_DIR, MANIFEST_FILE,
};
use patina_core::platform::{PLATFORMS, Platform};
use patina_core::system::{SYSTEM_FOLDER, SystemFileKind};
use patina_importers::archive::{self, ArchiveError, ArchiveKind};
use patina_importers::library_folder::{folder_name, game_folder};
use patina_importers::rom_detect;
use patina_importers::rom_folder::clean_title;

use crate::config::ImportConfig;
use crate::library::discover::DatIndex;
use crate::library::{executables, versions};
use crate::release_name;

pub const INBOX_DIR: &str = "inbox";
pub const WORK_DIR: &str = "work";
pub const LIBRARY_DIR: &str = "library";
/// Uploads in progress: hidden from the inbox listing.
pub const UPLOAD_PREFIX: &str = ".upload-";
const MAX_NAME_CHARACTERS: usize = 200;
const MAX_TITLE_CHARACTERS: usize = 200;
const PC_FORMAT: &str = "native";
const CONTENT_DIR: &str = "content";
/// Copies in progress beside their final place: hidden, so scans skip them.
const PARTIAL_PREFIX: &str = ".patina-";
/// Where replaced system files wait until the new ones are in place.
const PREVIOUS_DIR: &str = "previous";
/// Larger files are not hashed for the inbox: a disc image of several GB
/// would hold the page for too long. They are matched by name only.
const MAX_DAT_HASH_BYTES: u64 = 1024 * 1024 * 1024;
/// How deep a dropped folder is searched for a program or a ROM.
const GUESS_DEPTH: usize = 4;

#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    #[error("not a valid name for an import")]
    InvalidName,
    #[error("nothing by that name in the inbox")]
    NotFound,
    #[error("the library already has a game in that folder")]
    AlreadyImported,
    #[error("{0}")]
    InvalidRequest(&'static str),
    #[error("the archive is damaged or in an unsupported format")]
    Unreadable,
    #[error("the archive holds a path outside its folder or a link")]
    UnsafeArchive,
    #[error("the archive unpacks to more than the import size limit")]
    TooLarge,
    #[error("could not read or write the import folder")]
    Io(#[source] std::io::Error),
}

impl From<std::io::Error> for ImportError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<ArchiveError> for ImportError {
    fn from(error: ArchiveError) -> Self {
        match error {
            ArchiveError::Io { source, .. } => Self::Io(source),
            ArchiveError::Unreadable(_) => Self::Unreadable,
            ArchiveError::UnsafeEntry(_) => Self::UnsafeArchive,
            ArchiveError::TooLarge => Self::TooLarge,
        }
    }
}

/// Whether an import made this work folder: it is named by a UUID and holds
/// nothing else than an import puts there. The owner can choose any folder
/// for imports, and it may have a `work` folder of their own.
fn is_own_work(entry: &std::fs::DirEntry) -> std::io::Result<bool> {
    let is_named_so = entry
        .file_name()
        .to_str()
        .is_some_and(|name| uuid::Uuid::try_parse(name).is_ok());
    if !is_named_so || !entry.file_type()?.is_dir() {
        return Ok(false);
    }
    for inside in std::fs::read_dir(entry.path())? {
        let name = inside?.file_name();
        if name != CONTENT_DIR && name != PREVIOUS_DIR {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Creates the import folders and clears unpacking left by a stopped
/// Depot. Uploads cut short are removed too: they cannot be resumed.
pub fn prepare(config: &ImportConfig) -> std::io::Result<()> {
    let import_dir = &config.dir;
    for folder in [INBOX_DIR, WORK_DIR] {
        std::fs::create_dir_all(import_dir.join(folder))?;
    }
    std::fs::create_dir_all(&config.released)?;
    if let Some(tools) = &config.tools {
        std::fs::create_dir_all(tools)?;
    }
    for entry in std::fs::read_dir(import_dir.join(WORK_DIR))? {
        let entry = entry?;
        if is_own_work(&entry)? {
            std::fs::remove_dir_all(entry.path())?;
        }
    }
    for entry in std::fs::read_dir(import_dir.join(INBOX_DIR))? {
        let entry = entry?;
        let is_partial_upload = entry
            .file_name()
            .to_string_lossy()
            .starts_with(UPLOAD_PREFIX);
        if is_partial_upload && entry.file_type()?.is_file() {
            std::fs::remove_file(entry.path())?;
        }
    }
    Ok(())
}

/// An inbox name: one plain path component, visible, without characters
/// Windows refuses.
pub fn is_valid_name(name: &str) -> bool {
    let length = name.chars().count();
    (1..=MAX_NAME_CHARACTERS).contains(&length)
        && !name.starts_with('.')
        && name.trim() == name
        && !name
            .chars()
            .any(|character| character.is_control() || "/\\:*?\"<>|".contains(character))
}

/// The folder items of this origin wait in.
pub fn origin_folder(config: &ImportConfig, origin: ImportOrigin) -> Option<PathBuf> {
    match origin {
        ImportOrigin::Inbox => Some(config.dir.join(INBOX_DIR)),
        ImportOrigin::Finished => config.finished.clone(),
    }
}

/// How an item is known while it is imported. A name never holds a slash, so
/// the two origins cannot collide.
pub fn activity_key(origin: ImportOrigin, name: &str) -> String {
    match origin {
        ImportOrigin::Inbox => name.to_owned(),
        ImportOrigin::Finished => format!("finished/{name}"),
    }
}

/// The waiting item called `name`, refusing links: a link could point
/// anywhere.
pub fn waiting_entry(
    config: &ImportConfig,
    origin: ImportOrigin,
    name: &str,
) -> Result<(PathBuf, std::fs::Metadata), ImportError> {
    if !is_valid_name(name) {
        return Err(ImportError::InvalidName);
    }
    let folder = origin_folder(config, origin).ok_or(ImportError::NotFound)?;
    let path = folder.join(name);
    let metadata = std::fs::symlink_metadata(&path).map_err(|_| ImportError::NotFound)?;
    if metadata.is_symlink() {
        return Err(ImportError::NotFound);
    }
    Ok((path, metadata))
}

/// Files that come with a release and are not the game.
const EXTRA_EXTENSIONS: &[&str] = &[
    "nfo", "txt", "sfv", "diz", "url", "jpg", "png", "md5", "sha1",
];

/// The one archive a folder holds beside notes and checksums, as releases
/// often come. A set of RAR volumes is one archive. Blocking.
fn only_archive_in(folder: &Path) -> Option<PathBuf> {
    let mut archives = Vec::new();
    for entry in walkdir::WalkDir::new(folder)
        .max_depth(2)
        .follow_links(false)
    {
        let entry = entry.ok()?;
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        if is_later_volume(path) {
            continue;
        }
        if ArchiveKind::of(path).is_some() {
            archives.push(path.to_owned());
        } else if !extension_of(path)
            .is_some_and(|extension| EXTRA_EXTENSIONS.contains(&extension.as_str()))
        {
            return None;
        }
    }
    match archives.as_slice() {
        [only] => Some(only.clone()),
        _ => None,
    }
}

/// `game.part2.rar` or `game.r00`, when the set's first volume is there.
pub fn is_later_volume(path: &Path) -> bool {
    archive::first_volume_of(path).is_some_and(|first| first != path)
}

fn extension_of(path: &Path) -> Option<String> {
    Some(path.extension()?.to_str()?.to_ascii_lowercase())
}

/// A name without its extension, when it is one a game file has: the end of
/// `Game.v1.2` is not an extension.
fn stem_of(name: &str) -> &str {
    let path = Path::new(name);
    let is_known = extension_of(path).is_some_and(|extension| {
        ArchiveKind::of(path).is_some()
            || extension == "exe"
            || !Platform::candidates_for_extension(&extension).is_empty()
    });
    match path.file_stem().and_then(|stem| stem.to_str()) {
        Some(stem) if is_known => stem,
        _ => name,
    }
}

/// Guesses a platform and format from file names, and for disc images from
/// their content. Blocking.
fn guess_from_files(paths: &[PathBuf]) -> (Option<Platform>, Option<String>) {
    if paths
        .iter()
        .any(|path| extension_of(path).as_deref() == Some("exe"))
    {
        return (Some(Platform::Pc), Some(PC_FORMAT.to_owned()));
    }
    for path in paths {
        let Some(extension) = extension_of(path) else {
            continue;
        };
        let candidates = Platform::candidates_for_extension(&extension);
        let platform = match candidates.as_slice() {
            [] => continue,
            [only] => Some(*only),
            _ => rom_detect::detect(path, &extension)
                .platform
                .filter(|platform| candidates.contains(platform)),
        };
        return (platform, Some(extension));
    }
    (None, None)
}

/// The one folder every entry is in, when an archive wraps the game in one.
fn single_top_folder(names: &[PathBuf]) -> Option<String> {
    // Folder entries such as `Game/` say nothing on their own.
    let files = names
        .iter()
        .filter(|name| !name.to_string_lossy().ends_with('/'));
    let mut tops = files.map(|name| {
        // An entry that would leave the folder names nothing.
        let safe = archive::safe_relative_path(name.to_str()?).ok()?;
        let mut components = safe.components();
        let first = components.next()?;
        // A file at the top has no folder around it.
        components.next()?;
        first.as_os_str().to_str().map(str::to_owned)
    });
    let first = tops.next()??;
    tops.all(|top| top.as_deref() == Some(first.as_str()))
        .then_some(first)
}

/// Whether an item is a film or a series rather than a game: videos fill
/// most of it. Blocking.
pub fn is_video_item(path: &Path) -> bool {
    let (mut video, mut total) = (0_u64, 0_u64);
    for entry in walkdir::WalkDir::new(path)
        .max_depth(GUESS_DEPTH)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_file())
    {
        let size = entry.metadata().map_or(0, |metadata| metadata.len());
        total += size;
        if release_name::is_video(entry.path()) {
            video += size;
        }
    }
    video > total / 2
}

/// What a waiting item looks like. Blocking: reads names and disc headers.
pub fn guess(path: &Path, name: &str, is_folder: bool) -> ImportGuess {
    let read = release_name::read(if is_folder { name } else { stem_of(name) });
    let mut title = read.title;
    let mut version = read.version;
    let archive_path = if is_folder {
        only_archive_in(path)
    } else {
        ArchiveKind::of(path).map(|_| path.to_owned())
    };
    let (platform, format) = match &archive_path {
        Some(archive_path) => {
            // Only names: disc headers inside an archive are not read.
            let names = archive::entry_names(archive_path);
            let folder = single_top_folder(&names).map(|folder| release_name::read(&folder));
            if let Some(folder) = folder {
                version = version.or(folder.version);
                if !is_folder {
                    title = folder.title;
                }
            }
            let (platform, format) = guess_from_files(&names);
            let is_shared_format = format
                .as_deref()
                .is_some_and(|format| Platform::candidates_for_extension(format).len() > 1);
            (if is_shared_format { None } else { platform }, format)
        }
        None if is_folder => {
            let files: Vec<PathBuf> = walkdir::WalkDir::new(path)
                .max_depth(GUESS_DEPTH)
                .into_iter()
                .filter_map(Result::ok)
                .filter(|entry| entry.file_type().is_file())
                .map(walkdir::DirEntry::into_path)
                .collect();
            guess_from_files(&files)
        }
        None => guess_from_files(&[path.to_owned()]),
    };
    if let Some(kind) = system_kind_of(path, name, is_folder) {
        return ImportGuess {
            title,
            platform: Some(kind.platform()),
            format: None,
            version: None,
            is_verified: false,
            system_kind: Some(kind),
        };
    }
    if platform == Some(Platform::Pc) && is_folder && version.is_none() {
        version = version_in(path, &title);
    }
    ImportGuess {
        title,
        platform,
        format,
        version,
        is_verified: false,
        system_kind: None,
    }
}

/// The version a PC game's own files give: a version file, else the one
/// stamped in the program Patina would start. Blocking.
pub fn version_in(folder: &Path, title: &str) -> Option<String> {
    if let Some(version) = versions::version_from_file(folder) {
        return Some(version);
    }
    let files = crate::library::discover::files_in(folder);
    let candidate = executables::rank(&files, title).into_iter().next()?;
    candidate
        .path
        .to_ascii_lowercase()
        .ends_with(".exe")
        .then(|| versions::version_from_executable(&folder.join(&candidate.path)))
        .flatten()
}

/// Key files by name, PlayStation 2 BIOS dumps by their usual `SCPH` name,
/// and firmware by its `.nca` files. Blocking: lists a folder or a zip.
fn system_kind_of(path: &Path, name: &str, is_folder: bool) -> Option<SystemFileKind> {
    let lower = name.to_ascii_lowercase();
    if !is_folder && lower.ends_with(".keys") {
        return Some(SystemFileKind::SwitchKeys);
    }
    if !is_folder && lower.contains("scph") && lower.ends_with(".bin") {
        return Some(SystemFileKind::Ps2Bios);
    }
    let names: Vec<PathBuf> = if is_folder {
        walkdir::WalkDir::new(path)
            .max_depth(GUESS_DEPTH)
            .into_iter()
            .filter_map(Result::ok)
            .map(walkdir::DirEntry::into_path)
            .collect()
    } else if ArchiveKind::of(path).is_some() {
        archive::entry_names(path)
    } else {
        return None;
    };
    let is_firmware = names.iter().any(|entry| {
        entry
            .to_string_lossy()
            .to_ascii_lowercase()
            .ends_with(".nca")
    });
    is_firmware.then_some(SystemFileKind::SwitchFirmware)
}

/// A DAT match, kept while the file keeps its size and modified time.
#[derive(Debug, Clone)]
struct CachedMatch {
    size_bytes: u64,
    modified: Option<std::time::SystemTime>,
    name: Option<String>,
}

/// Inbox files already compared with the DATs, by name: each is hashed once.
#[derive(Debug, Default)]
pub struct DatMatches(std::sync::Mutex<std::collections::HashMap<String, CachedMatch>>);

impl DatMatches {
    /// Blocking: hashes `path` unless it was hashed as it is now. `dats` is
    /// called only when a hash is needed, so DATs load only then.
    pub fn verified_name(
        &self,
        name: &str,
        path: &Path,
        metadata: &std::fs::Metadata,
        dats: impl FnOnce() -> std::sync::Arc<DatIndex>,
    ) -> Option<String> {
        let modified = metadata.modified().ok();
        let size_bytes = metadata.len();
        let cached = self.0.lock().expect("never poisoned").get(name).cloned();
        if let Some(cached) = cached
            && cached.size_bytes == size_bytes
            && cached.modified == modified
        {
            return cached.name;
        }
        let verified = dats().find(path);
        self.0.lock().expect("never poisoned").insert(
            name.to_owned(),
            CachedMatch {
                size_bytes,
                modified,
                name: verified.clone(),
            },
        );
        verified
    }
}

/// Files worth comparing with the DATs: one ROM or disc image, small enough
/// to hash while the page waits. Switch dumps are never in DATs.
pub fn is_dat_candidate(guess: &ImportGuess, metadata: &std::fs::Metadata) -> bool {
    metadata.is_file()
        && guess.system_kind.is_none()
        && metadata.len() <= MAX_DAT_HASH_BYTES
        && guess
            .platform
            .is_some_and(|platform| platform != Platform::Pc && platform != Platform::Switch)
}

/// Gives the guess the DAT's name for the game.
pub fn apply_dat_match(guess: &mut ImportGuess, verified_name: Option<String>) {
    if let Some(name) = verified_name {
        guess.title = clean_title(&name);
        guess.is_verified = true;
    }
}

/// Platforms an import can go to: the playable ones, with their formats.
pub fn platform_choices() -> Vec<ImportPlatform> {
    PLATFORMS
        .iter()
        .filter(|info| info.is_playable)
        .map(|info| ImportPlatform {
            platform: info.platform,
            formats: if info.platform == Platform::Pc {
                vec![PC_FORMAT.to_owned()]
            } else {
                info.formats
                    .iter()
                    .map(|format| (*format).to_owned())
                    .collect()
            },
        })
        .collect()
}

/// Checks the owner's choice against the platform table.
pub fn validate_request(request: &ImportRequest) -> Result<ImportTarget, ImportError> {
    if request.is_tool {
        return Ok(ImportTarget::Tool);
    }
    if let Some(kind) = request.system_kind {
        if kind.platform() != request.platform {
            return Err(ImportError::InvalidRequest(
                "These system files belong to another platform.",
            ));
        }
        return Ok(ImportTarget::SystemFiles(kind));
    }
    let title = request.title.trim().to_owned();
    if title.is_empty() || title.chars().count() > MAX_TITLE_CHARACTERS {
        return Err(ImportError::InvalidRequest(
            "A title is 1 to 200 characters.",
        ));
    }
    let format = request.format.trim().to_ascii_lowercase();
    let info = request.platform.info();
    let is_known_format = if request.platform == Platform::Pc {
        format == PC_FORMAT
    } else {
        info.formats.contains(&format.as_str())
    };
    if !info.is_playable || !is_known_format {
        return Err(ImportError::InvalidRequest(
            "Pick a format this platform uses.",
        ));
    }
    let version = request
        .version
        .as_deref()
        .map(str::trim)
        .filter(|version| !version.is_empty());
    if version.is_some_and(|version| {
        version.chars().count() > versions::MAX_VERSION_CHARACTERS
            || version.chars().any(char::is_control)
    }) {
        return Err(ImportError::InvalidRequest(
            "A version is up to 64 characters.",
        ));
    }
    Ok(ImportTarget::Game {
        title,
        format,
        version: version.map(str::to_owned),
    })
}

/// What an import becomes, once the owner's choice is checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportTarget {
    Game {
        title: String,
        format: String,
        version: Option<String>,
    },
    SystemFiles(SystemFileKind),
    /// Anything else people download from the Depot, kept as it came.
    Tool,
}

impl ImportTarget {
    /// Where it goes: the released folder, or the tools folder.
    pub fn folder(
        &self,
        config: &ImportConfig,
        platform: Platform,
        name: &str,
    ) -> Result<PathBuf, ImportError> {
        let library = &config.released;
        Ok(match self {
            Self::Game {
                title,
                format,
                version,
            } => {
                // A new version sits beside the first: `Patina Quest v1.3`.
                let name = match version.as_deref() {
                    Some(version) if version.starts_with(|c: char| c.is_ascii_digit()) => {
                        format!("{title} v{version}")
                    }
                    Some(version) => format!("{title} ({version})"),
                    None => title.clone(),
                };
                game_folder(library, platform, format, &folder_name(&name))
            }
            Self::SystemFiles(kind) => config
                .tools
                .as_ref()
                .unwrap_or(library)
                .join(platform.info().folder)
                .join(SYSTEM_FOLDER)
                .join(kind.folder()),
            Self::Tool => config
                .tools
                .as_ref()
                .ok_or(ImportError::InvalidRequest(
                    "Choose a tools folder in Settings first.",
                ))?
                .join(name),
        })
    }
}

/// A folder holding exactly one folder is that folder: archives often wrap
/// the game in one.
pub fn content_root(content: &Path) -> std::io::Result<PathBuf> {
    let entries: Vec<_> = std::fs::read_dir(content)?.collect::<Result<_, _>>()?;
    match entries.as_slice() {
        [only] if only.file_type()?.is_dir() => Ok(only.path()),
        _ => Ok(content.to_owned()),
    }
}

/// Copies a file or a folder. Contents only: a network share may refuse to
/// change permissions. Links are left out.
fn copy_tree(source: &Path, target: &Path) -> std::io::Result<()> {
    for entry in walkdir::WalkDir::new(source).follow_links(false) {
        let entry = entry.map_err(std::io::Error::other)?;
        let inside = entry
            .path()
            .strip_prefix(source)
            .map_err(std::io::Error::other)?;
        // Joining an empty path would add a slash to a file's name.
        let destination = if inside.as_os_str().is_empty() {
            target.to_owned()
        } else {
            target.join(inside)
        };
        if entry.file_type().is_dir() {
            std::fs::create_dir_all(&destination)?;
        } else if entry.file_type().is_file() {
            let mut from = std::fs::File::open(entry.path())?;
            let mut to = std::fs::File::create_new(&destination)?;
            std::io::copy(&mut from, &mut to)?;
            to.sync_all()?;
        }
    }
    Ok(())
}

fn remove_path(path: &Path) -> std::io::Result<()> {
    if std::fs::symlink_metadata(path)?.is_dir() {
        std::fs::remove_dir_all(path)
    } else {
        std::fs::remove_file(path)
    }
}

/// Moves a folder or a file, also to another disk. There, the copy grows
/// under a hidden name, so a scan never sees half a game.
fn move_path(source: &Path, target: &Path) -> std::io::Result<()> {
    match std::fs::rename(source, target) {
        Err(error) if error.kind() == std::io::ErrorKind::CrossesDevices => {}
        result => return result,
    }
    let partial = target.with_file_name(format!("{PARTIAL_PREFIX}{}", uuid::Uuid::new_v4()));
    let copied = copy_tree(source, &partial).and_then(|()| std::fs::rename(&partial, target));
    if let Err(error) = copied {
        if partial.exists() {
            let _ = remove_path(&partial);
        }
        return Err(error);
    }
    remove_path(source)
}

/// Moves or unpacks a waiting item to where its kind goes, and returns the
/// folder. The original is only removed once the game is in place; when
/// anything fails, it is where it was. Blocking; the caller runs a scan
/// afterwards.
pub fn import(
    config: &ImportConfig,
    origin: ImportOrigin,
    name: &str,
    request: &ImportRequest,
) -> Result<PathBuf, ImportError> {
    let import_target = validate_request(request)?;
    let (source, metadata) = waiting_entry(config, origin, name)?;
    let is_system_files = matches!(import_target, ImportTarget::SystemFiles(_));
    let is_tool = import_target == ImportTarget::Tool;
    let archive_path = if is_tool {
        None
    } else if metadata.is_dir() {
        only_archive_in(&source)
    } else {
        ArchiveKind::of(&source).map(|_| source.clone())
    };

    let work = config
        .dir
        .join(WORK_DIR)
        .join(uuid::Uuid::new_v4().to_string());
    let content = work.join(CONTENT_DIR);
    std::fs::create_dir_all(&work)?;
    let result = (|| -> Result<PathBuf, ImportError> {
        // What becomes the game's folder, or the tool itself.
        let mut root = source.clone();
        if let Some(archive_path) = &archive_path {
            let kind = ArchiveKind::of(archive_path).ok_or(ImportError::Unreadable)?;
            std::fs::create_dir_all(&content)?;
            archive::unpack(kind, archive_path, &content, config.max_bytes)?;
            root = content_root(&content)?;
        } else if metadata.is_dir() && !is_tool {
            root = content_root(&source)?;
        }
        let mut import_target = import_target.clone();
        if let ImportTarget::Game { title, version, .. } = &mut import_target
            && version.is_none()
            && request.platform == Platform::Pc
            && root.is_dir()
        {
            *version = version_in(&root, title);
        }
        let target = import_target.folder(config, request.platform, name)?;
        // New system files replace the old ones; a game never overwrites another.
        if target.exists() && !is_system_files {
            return Err(ImportError::AlreadyImported);
        }
        std::fs::create_dir_all(target.parent().expect("a game folder has a parent"))?;
        let previous = target.with_file_name(format!("{PARTIAL_PREFIX}{PREVIOUS_DIR}"));
        let replaces = is_system_files && std::fs::symlink_metadata(&target).is_ok();
        if replaces {
            if previous.exists() {
                remove_path(&previous)?;
            }
            std::fs::rename(&target, &previous)?;
        }
        // A single file gets a folder around it.
        let placed = if root.is_dir() || is_tool {
            move_path(&root, &target)
        } else {
            std::fs::create_dir(&target)
                .and_then(|()| move_path(&root, &target.join(root.file_name().unwrap_or_default())))
        };
        if let Err(error) = placed {
            if !root.is_dir() && !is_tool {
                // Only the empty folder made above.
                let _ = std::fs::remove_dir(&target);
            }
            if replaces {
                std::fs::rename(&previous, &target)?;
            }
            return Err(error.into());
        }
        // System files carry no manifest: the folder says what they are.
        if let ImportTarget::Game {
            title,
            format,
            version,
        } = &import_target
        {
            write_manifest(&target, title, request.platform, format, version.as_deref())?;
        }
        if replaces {
            remove_path(&previous)?;
        }
        // The game is in place: what is left of the original goes.
        if archive_path.is_some() && metadata.is_file() {
            for volume in archive::volumes(&source) {
                std::fs::remove_file(volume)?;
            }
        } else if source.exists() {
            remove_path(&source)?;
        }
        Ok(target)
    })();
    if let Err(error) = std::fs::remove_dir_all(&work) {
        tracing::warn!(%error, "could not clean up an import's work folder");
    }
    result
}

/// Gives the game its title; keeps a manifest the folder already has.
fn write_manifest(
    root: &Path,
    title: &str,
    platform: Platform,
    format: &str,
    version: Option<&str>,
) -> std::io::Result<()> {
    let folder = root.join(MANIFEST_DIR);
    let path = folder.join(MANIFEST_FILE);
    if path.exists() {
        return Ok(());
    }
    let manifest = new_manifest(title, platform, format, version, None);
    std::fs::create_dir_all(&folder)?;
    std::fs::write(path, manifest.to_json())
}

/// The manifest of a game the Depot puts in its library.
pub fn new_manifest(
    title: &str,
    platform: Platform,
    format: &str,
    version: Option<&str>,
    executable: Option<&str>,
) -> GameManifest {
    GameManifest {
        schema_version: CURRENT_SCHEMA_VERSION,
        build: None,
        id: uuid::Uuid::new_v4().to_string(),
        title: title.to_owned(),
        platform,
        format: format.to_owned(),
        store: Some(Store::Manual),
        version: version.map(str::to_owned),
        launch: LaunchManifest {
            executable: executable.map(str::to_owned),
            ..LaunchManifest::default()
        },
        checksums: Default::default(),
        metadata: Default::default(),
        setup: None,
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    const LIMIT: u64 = 1024 * 1024;

    fn config(dir: &Path, max_bytes: u64) -> ImportConfig {
        ImportConfig {
            dir: dir.to_owned(),
            released: dir.join(LIBRARY_DIR),
            tools: None,
            finished: None,
            max_bytes,
        }
    }

    fn import(
        dir: &Path,
        name: &str,
        request: &ImportRequest,
        max_bytes: u64,
    ) -> Result<PathBuf, ImportError> {
        super::import(&config(dir, max_bytes), ImportOrigin::Inbox, name, request)
    }

    fn inbox_entry(dir: &Path, name: &str) -> Result<(PathBuf, std::fs::Metadata), ImportError> {
        waiting_entry(&config(dir, LIMIT), ImportOrigin::Inbox, name)
    }

    fn prepare(dir: &Path) -> std::io::Result<()> {
        super::prepare(&config(dir, LIMIT))
    }

    #[test]
    fn a_finished_download_moves_to_its_own_folders() {
        let dir = import_dir();
        let nas = tempfile::tempdir().unwrap();
        let mut config = config(dir.path(), LIMIT);
        config.released = nas.path().join("Released");
        config.tools = Some(nas.path().join("Tools"));
        config.finished = Some(nas.path().join("Done"));
        super::prepare(&config).unwrap();
        let release = nas.path().join("Done/Patina.Quest.v1.2.Early.Access");
        std::fs::create_dir_all(&release).unwrap();
        write_zip(&release.join("quest.zip"), &[("Quest/Quest.exe", b"MZ")]);
        std::fs::write(release.join("notes.nfo"), b"hi").unwrap();
        let name = "Patina.Quest.v1.2.Early.Access";
        let guessed = guess(&release, name, true);
        assert_eq!(guessed.title, "Patina Quest");
        assert_eq!(guessed.version.as_deref(), Some("1.2"));
        assert_eq!(guessed.platform, Some(Platform::Pc));
        let mut wanted = request("Patina Quest", Platform::Pc, "native");
        wanted.version = guessed.version;
        let target = super::import(&config, ImportOrigin::Finished, name, &wanted).unwrap();
        assert_eq!(target, config.released.join("pc/native/Patina Quest v1.2"));
        assert!(target.join("Quest.exe").is_file());
        assert!(!release.exists());

        std::fs::write(nas.path().join("Done/rufus.exe"), b"MZ").unwrap();
        let mut tool = request("", Platform::Pc, "native");
        tool.is_tool = true;
        let target = super::import(&config, ImportOrigin::Finished, "rufus.exe", &tool).unwrap();
        assert_eq!(target, nas.path().join("Tools/rufus.exe"));
    }

    #[test]
    fn a_failed_import_leaves_the_original_alone() {
        let dir = import_dir();
        let game = dir.path().join(INBOX_DIR).join("My Game");
        std::fs::create_dir_all(&game).unwrap();
        std::fs::write(game.join("game.exe"), b"MZ").unwrap();
        // A file where the platform's folder should be made.
        std::fs::create_dir_all(dir.path().join(LIBRARY_DIR)).unwrap();
        std::fs::write(dir.path().join(LIBRARY_DIR).join("pc"), b"x").unwrap();
        let wanted = request("My Game", Platform::Pc, "native");
        assert!(import(dir.path(), "My Game", &wanted, LIMIT).is_err());
        assert!(game.join("game.exe").is_file());
    }

    #[test]
    fn copies_to_another_disk_keep_every_file() {
        let folder = tempfile::tempdir().unwrap();
        let source = folder.path().join("game");
        std::fs::create_dir_all(source.join("data")).unwrap();
        std::fs::write(source.join("data/a.bin"), b"abc").unwrap();
        copy_tree(&source, &folder.path().join("copy")).unwrap();
        assert_eq!(
            std::fs::read(folder.path().join("copy/data/a.bin")).unwrap(),
            b"abc"
        );
        copy_tree(&source.join("data/a.bin"), &folder.path().join("one.bin")).unwrap();
        assert!(folder.path().join("one.bin").is_file());
    }

    #[test]
    fn films_are_not_games() {
        let folder = tempfile::tempdir().unwrap();
        std::fs::write(folder.path().join("episode.mkv"), vec![0; 500]).unwrap();
        std::fs::write(folder.path().join("codec.exe"), b"MZ").unwrap();
        assert!(is_video_item(folder.path()));
        std::fs::write(folder.path().join("game.pak"), vec![0; 5000]).unwrap();
        assert!(!is_video_item(folder.path()));
    }

    fn import_dir() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join(INBOX_DIR)).unwrap();
        dir
    }

    fn write_zip(path: &Path, files: &[(&str, &[u8])]) {
        let mut writer = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
        for (name, data) in files {
            writer
                .start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            writer.write_all(data).unwrap();
        }
        writer.finish().unwrap();
    }

    fn request(title: &str, platform: Platform, format: &str) -> ImportRequest {
        ImportRequest {
            title: title.to_owned(),
            platform,
            format: format.to_owned(),
            system_kind: None,
            is_tool: false,
            version: None,
        }
    }

    #[test]
    fn accepts_only_plain_visible_names() {
        for name in ["Game.zip", "Zelda (USA).gba", "Some Game"] {
            assert!(is_valid_name(name), "{name}");
        }
        for name in [
            "",
            ".hidden",
            "../up",
            "a/b",
            "a\\b",
            "C:x",
            " padded",
            "bad\u{0}name",
        ] {
            assert!(!is_valid_name(name), "{name:?}");
        }
    }

    #[test]
    fn unpacks_an_archive_into_the_library_with_a_manifest() {
        let dir = import_dir();
        write_zip(
            &dir.path().join(INBOX_DIR).join("My Game.zip"),
            &[
                ("My Game/game.exe", b"program"),
                ("My Game/data.pak", b"data"),
            ],
        );
        let target = import(
            dir.path(),
            "My Game.zip",
            &request("My Game", Platform::Pc, "native"),
            LIMIT,
        )
        .unwrap();

        assert_eq!(target, dir.path().join("library/pc/native/My Game"));
        assert_eq!(std::fs::read(target.join("game.exe")).unwrap(), b"program");
        let manifest = std::fs::read_to_string(target.join(".patina/game.json")).unwrap();
        let manifest = GameManifest::parse(&manifest).unwrap();
        assert_eq!(manifest.title, "My Game");
        assert!(!dir.path().join(INBOX_DIR).join("My Game.zip").exists());
        assert_eq!(
            std::fs::read_dir(dir.path().join(WORK_DIR))
                .unwrap()
                .count(),
            0
        );
    }

    #[test]
    fn moves_a_rom_into_its_platform_folder() {
        let dir = import_dir();
        std::fs::write(dir.path().join(INBOX_DIR).join("tetris.gba"), b"rom").unwrap();
        let target = import(
            dir.path(),
            "tetris.gba",
            &request("Tetris", Platform::Gba, "gba"),
            LIMIT,
        )
        .unwrap();
        assert_eq!(std::fs::read(target.join("tetris.gba")).unwrap(), b"rom");
        assert!(target.starts_with(dir.path().join("library/gba/gba")));
    }

    #[test]
    fn leaves_the_inbox_untouched_when_an_archive_escapes() {
        let dir = import_dir();
        let archive = dir.path().join(INBOX_DIR).join("evil.zip");
        write_zip(&archive, &[("../../escaped.txt", b"x")]);
        let error = import(
            dir.path(),
            "evil.zip",
            &request("Evil", Platform::Pc, "native"),
            LIMIT,
        )
        .unwrap_err();
        assert!(matches!(error, ImportError::UnsafeArchive));
        assert!(archive.exists(), "the owner can still delete or inspect it");
        assert!(!dir.path().join("escaped.txt").exists());
        assert!(!dir.path().join(LIBRARY_DIR).join("pc").exists());
    }

    #[test]
    fn refuses_a_format_the_platform_does_not_use() {
        let dir = import_dir();
        std::fs::write(dir.path().join(INBOX_DIR).join("game.iso"), b"x").unwrap();
        let error = import(
            dir.path(),
            "game.iso",
            &request("Game", Platform::Gba, "iso"),
            LIMIT,
        )
        .unwrap_err();
        assert!(matches!(error, ImportError::InvalidRequest(_)));
    }

    #[test]
    fn never_overwrites_an_imported_game() {
        let dir = import_dir();
        std::fs::create_dir_all(dir.path().join("library/gba/gba/Tetris")).unwrap();
        std::fs::write(dir.path().join(INBOX_DIR).join("tetris.gba"), b"rom").unwrap();
        let error = import(
            dir.path(),
            "tetris.gba",
            &request("Tetris", Platform::Gba, "gba"),
            LIMIT,
        )
        .unwrap_err();
        assert!(matches!(error, ImportError::AlreadyImported));
    }

    #[cfg(unix)]
    #[test]
    fn ignores_links_in_the_inbox() {
        let dir = import_dir();
        let outside = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(outside.path(), dir.path().join(INBOX_DIR).join("linked"))
            .unwrap();
        assert!(matches!(
            inbox_entry(dir.path(), "linked"),
            Err(ImportError::NotFound)
        ));
    }

    #[test]
    fn guesses_pc_games_and_roms() {
        let dir = import_dir();
        let zip = dir.path().join("Some_Game-v1.zip");
        write_zip(&zip, &[("Some Game/Game.exe", b"x")]);
        let guessed = guess(&zip, "Some_Game-v1.zip", false);
        assert_eq!(
            guessed.title, "Some Game",
            "the folder inside names the game"
        );
        assert_eq!(guessed.platform, Some(Platform::Pc));
        assert_eq!(guessed.format.as_deref(), Some("native"));

        let rom = dir.path().join("Metroid Fusion (USA).gba");
        std::fs::write(&rom, b"rom").unwrap();
        let guessed = guess(&rom, "Metroid Fusion (USA).gba", false);
        assert_eq!(guessed.platform, Some(Platform::Gba));
        assert_eq!(guessed.title, "Metroid Fusion");
    }

    #[test]
    fn a_rom_in_a_dat_gets_its_verified_title_and_is_hashed_once() {
        use patina_importers::dat::{Dat, DatEntry};
        use std::sync::atomic::{AtomicUsize, Ordering};

        let dir = import_dir();
        let path = dir.path().join(INBOX_DIR).join("pv.gba");
        std::fs::write(&path, b"verified rom").unwrap();
        let sha1 = patina_importers::hashing::hash_file(&path).unwrap().sha1;
        let dat = Dat {
            system: "Nintendo - Game Boy Advance".to_owned(),
            entries: vec![DatEntry {
                game: "Patina Verified (World)".to_owned(),
                file_name: "Patina Verified (World).gba".to_owned(),
                size: None,
                crc32: None,
                sha1: Some(sha1),
                serial: None,
            }],
        };
        let index = std::sync::Arc::new(DatIndex::new(&[dat]));
        let matches = DatMatches::default();
        let loads = AtomicUsize::new(0);
        let metadata = std::fs::metadata(&path).unwrap();

        for _ in 0..2 {
            let mut guessed = guess(&path, "pv.gba", false);
            assert!(is_dat_candidate(&guessed, &metadata));
            let verified = matches.verified_name("pv.gba", &path, &metadata, || {
                loads.fetch_add(1, Ordering::SeqCst);
                index.clone()
            });
            apply_dat_match(&mut guessed, verified);
            assert_eq!(guessed.title, "Patina Verified");
            assert!(guessed.is_verified);
        }
        assert_eq!(
            loads.load(Ordering::SeqCst),
            1,
            "the second listing uses the cache"
        );
    }

    #[test]
    fn prepare_creates_folders_and_clears_leftovers() {
        let dir = tempfile::tempdir().unwrap();
        let stale = uuid::Uuid::new_v4().to_string();
        std::fs::create_dir_all(dir.path().join(WORK_DIR).join(stale).join(CONTENT_DIR)).unwrap();
        std::fs::create_dir_all(dir.path().join(INBOX_DIR)).unwrap();
        let partial = dir.path().join(INBOX_DIR).join(format!("{UPLOAD_PREFIX}1"));
        std::fs::write(&partial, b"half").unwrap();
        std::fs::write(dir.path().join(INBOX_DIR).join("kept.gba"), b"rom").unwrap();
        prepare(dir.path()).unwrap();
        assert!(dir.path().join(LIBRARY_DIR).is_dir());
        assert_eq!(
            std::fs::read_dir(dir.path().join(WORK_DIR))
                .unwrap()
                .count(),
            0
        );
        assert!(!partial.exists());
        assert!(dir.path().join(INBOX_DIR).join("kept.gba").exists());
    }

    #[test]
    fn prepare_leaves_a_work_folder_the_depot_did_not_make() {
        let dir = tempfile::tempdir().unwrap();
        let work = dir.path().join(WORK_DIR);
        let report = work.join("client/report.txt");
        let own_uuid = work.join(uuid::Uuid::new_v4().to_string()).join("photos");
        std::fs::create_dir_all(report.parent().unwrap()).unwrap();
        std::fs::create_dir_all(&own_uuid).unwrap();
        std::fs::write(&report, b"mine").unwrap();
        prepare(dir.path()).unwrap();
        assert_eq!(std::fs::read(&report).unwrap(), b"mine");
        assert!(own_uuid.is_dir());
    }

    #[test]
    fn the_top_folder_ignores_folder_entries() {
        let names: Vec<PathBuf> = ["Game/", "Game/bin/", "Game/bin/game.exe", "Game/data.pak"]
            .iter()
            .map(PathBuf::from)
            .collect();
        assert_eq!(single_top_folder(&names).as_deref(), Some("Game"));
        let loose: Vec<PathBuf> = ["Game/game.exe", "readme.txt"]
            .iter()
            .map(PathBuf::from)
            .collect();
        assert_eq!(single_top_folder(&loose), None);
        let escaping: Vec<PathBuf> = ["../../escaped.txt"].iter().map(PathBuf::from).collect();
        assert_eq!(single_top_folder(&escaping), None);
    }

    #[test]
    fn imports_system_files_into_the_system_folder_without_a_manifest() {
        let dir = import_dir();
        write_zip(
            &dir.path().join(INBOX_DIR).join("firmware.zip"),
            &[
                ("Firmware 19.0.1/a.nca", b"one"),
                ("Firmware 19.0.1/b.cnmt.nca", b"two"),
            ],
        );
        let guessed = guess(
            &dir.path().join(INBOX_DIR).join("firmware.zip"),
            "firmware.zip",
            false,
        );
        assert_eq!(guessed.system_kind, Some(SystemFileKind::SwitchFirmware));
        let request = ImportRequest {
            title: String::new(),
            platform: Platform::Switch,
            format: String::new(),
            system_kind: Some(SystemFileKind::SwitchFirmware),
            is_tool: false,
            version: None,
        };
        let target = import(dir.path(), "firmware.zip", &request, LIMIT).unwrap();
        assert_eq!(target, dir.path().join("library/switch/system/firmware"));
        assert!(target.join("a.nca").is_file());
        assert!(!target.join(MANIFEST_DIR).exists());

        // A newer firmware replaces the old one entirely.
        write_zip(
            &dir.path().join(INBOX_DIR).join("newer.zip"),
            &[("c.nca", b"three")],
        );
        let target = import(dir.path(), "newer.zip", &request, LIMIT).unwrap();
        assert!(target.join("c.nca").is_file());
        assert!(!target.join("a.nca").exists());
        assert_eq!(
            std::fs::read_dir(dir.path().join(WORK_DIR))
                .unwrap()
                .count(),
            0
        );
    }

    #[test]
    fn refuses_system_files_for_another_platform() {
        let request = ImportRequest {
            title: String::new(),
            platform: Platform::Ps2,
            format: String::new(),
            system_kind: Some(SystemFileKind::SwitchFirmware),
            is_tool: false,
            version: None,
        };
        assert!(matches!(
            validate_request(&request),
            Err(ImportError::InvalidRequest(_))
        ));
    }

    #[test]
    fn knows_key_files_and_bios_dumps_by_name() {
        // Names only: tests never write key files.
        let missing = Path::new("/nonexistent");
        assert_eq!(
            system_kind_of(missing, "prod.keys", false),
            Some(SystemFileKind::SwitchKeys)
        );
        assert_eq!(
            system_kind_of(missing, "SCPH-70012.bin", false),
            Some(SystemFileKind::Ps2Bios)
        );
        assert_eq!(system_kind_of(missing, "Game (USA).bin", false), None);
    }

    #[test]
    fn a_versioned_import_sits_beside_the_first_build() {
        let dir = import_dir();
        std::fs::write(
            dir.path()
                .join(INBOX_DIR)
                .join("Patina Racer (USA) (Rev 1).gba"),
            b"rom",
        )
        .unwrap();
        let guessed = guess(
            &dir.path()
                .join(INBOX_DIR)
                .join("Patina Racer (USA) (Rev 1).gba"),
            "Patina Racer (USA) (Rev 1).gba",
            false,
        );
        assert_eq!(guessed.version.as_deref(), Some("Rev 1"));
        let mut request = request("Patina Racer", Platform::Gba, "gba");
        request.version = Some(" Rev 1 ".to_owned());
        let target = import(
            dir.path(),
            "Patina Racer (USA) (Rev 1).gba",
            &request,
            LIMIT,
        )
        .unwrap();
        assert_eq!(
            target,
            dir.path().join("library/gba/gba/Patina Racer (Rev 1)")
        );
        let manifest =
            std::fs::read_to_string(target.join(MANIFEST_DIR).join(MANIFEST_FILE)).unwrap();
        assert!(manifest.contains("\"version\": \"Rev 1\""), "{manifest}");

        let guessed = guess(
            Path::new("/nonexistent/Patina_Quest-v1.2.zip"),
            "Patina_Quest-v1.2.zip",
            false,
        );
        assert_eq!(
            (guessed.title.as_str(), guessed.version.as_deref()),
            ("Patina Quest", Some("1.2"))
        );
    }
}
