//! Walks a whole disk and decides what one item is: a PC game's folder, a
//! ROM with its parts, a console title's folder, an archive. It only reads:
//! names and sizes, and the header of a disc image that several consoles
//! could have made. Links are never followed. Everything here blocks.

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use patina_core::api::{DiskItemKind, LeftAloneReason};
use patina_core::platform::Platform;
use patina_importers::LaunchTarget;
use patina_importers::archive::ArchiveKind;
use patina_importers::rom_folder::{RomFolderSource, referenced_parts, strip_disc_number};
use serde::{Deserialize, Serialize};

use super::files::{self, Identity};
use super::protected;

const MAX_DEPTH: usize = 24;
/// How deep a program can be under folders such as `bin/x64`.
const PROGRAM_DEPTH: usize = 3;
/// How deep the titles beside a tool can be, as in `DATA/<title>`.
const TITLE_DEPTH: usize = 1;
const MAX_LOOK_ENTRIES: usize = 500;
/// A console's firmware has over two hundred of these.
const FIRMWARE_FILES: usize = 50;
const SWITCH_EXTENSIONS: &[&str] = &["nsp", "nsz", "xci", "xcz"];
const DISC_EXTENSIONS: &[&str] = &["iso", "chd", "cso", "rvz", "gcz", "cue", "gdi"];
/// Extensions other files use too: taken only when the header agrees.
const COMMON_EXTENSIONS: &[&str] = &["bin", "md", "gen"];
/// Files an emulator reads beside a ROM of the same name: protection data and
/// sub channels of a disc, patches and cheats. Nothing else goes with it.
const COMPANION_EXTENSIONS: &[&str] = &["sbi", "sub", "ccd", "ips", "bps", "ups", "xdelta", "cht"];
const PLAYLIST_EXTENSIONS: &[&str] = &["cue", "gdi", "m3u"];
pub const GENERIC_FOLDERS: &[&str] = &[
    "bin", "binaries", "win", "win32", "win64", "windows", "x64", "x86", "game", "build",
    "release", "system",
];
pub const HELPER_FOLDERS: &[&str] = &[
    "_commonredist",
    "_redist",
    "redist",
    "redistributables",
    "directx",
    "dotnet",
    "vcredist",
    "support",
    "engine",
    "tools",
    "__installer",
    "easyanticheat",
    "battleye",
    "crack",
];

/// One file of an item: where it is on the disk and in the game's folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemFile {
    /// Relative to the disk, `/` separated.
    pub from: String,
    /// Relative to the game's folder.
    pub to: String,
    pub size: u64,
    pub changed_at: i64,
}

/// How an item is read afterwards.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Form {
    PcFolder,
    /// One or more programs with no folder of their own.
    PcFile,
    Ps3Folder,
    WiiUFolder,
    Xbox360Folder,
    SwitchFile,
    /// The platform the header or the folders gave.
    Rom {
        platform: Option<Platform>,
    },
    /// A PlayStation package.
    Package,
    Archive,
    Firmware,
    /// Left alone: not read.
    None,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// The folder or main file, relative to the disk.
    pub path: String,
    pub form: Form,
    pub kind: DiskItemKind,
    pub files: Vec<ItemFile>,
    pub size: u64,
    pub left_alone: Option<LeftAloneReason>,
    /// The latest change of any file.
    pub changed_at: i64,
    /// Holds saves, or something else to look at before it goes.
    pub needs_look: bool,
}

impl Found {
    /// Changes when a file is added, taken away or written to.
    pub fn shape(&self) -> String {
        let mut hasher = blake3::Hasher::new();
        for file in &self.files {
            hasher.update(file.from.as_bytes());
            hasher.update(&[0]);
            hasher.update(&file.size.to_le_bytes());
            hasher.update(&file.changed_at.to_le_bytes());
        }
        hasher.update(&self.size.to_le_bytes());
        hasher.finalize().to_hex()[..32].to_owned()
    }
}

/// Shared with the page and the stop button.
#[derive(Debug, Default)]
pub struct ScanProgress {
    pub files: AtomicU32,
    pub stop: AtomicBool,
}

/// What the owner and the settings leave out.
#[derive(Debug, Clone, Default)]
pub struct LeftOut {
    /// Relative to the disk, chosen by the owner.
    pub skipped: HashSet<String>,
    /// The Depot's own folders, in full.
    pub paths: Vec<PathBuf>,
    pub identities: HashSet<Identity>,
}

impl LeftOut {
    pub fn new(skipped: Vec<String>, used: &[super::shares::UsedFolder]) -> Self {
        let mut left_out = Self {
            skipped: skipped.into_iter().collect(),
            ..Self::default()
        };
        for folder in used {
            left_out.add(&folder.path);
        }
        left_out
    }

    pub fn add(&mut self, path: &Path) {
        self.identities.extend(files::identity(path));
        self.paths
            .push(path.canonicalize().unwrap_or_else(|_| path.to_owned()));
    }

    fn holds(&self, root: &Path, path: &Path) -> bool {
        relative_to(root, path).is_some_and(|path| self.skipped.contains(&path))
            || self.paths.iter().any(|other| other == path)
            || (!self.identities.is_empty()
                && files::identity(path)
                    .is_some_and(|identity| self.identities.contains(&identity)))
    }

    /// The folders left out inside `folder`, relative to the disk at `root`.
    pub fn inside(&self, root: &Path, folder: &Path) -> Vec<String> {
        let mut found = Vec::new();
        let mut entries = walkdir::WalkDir::new(folder)
            .min_depth(1)
            .follow_links(false)
            .into_iter();
        while let Some(entry) = entries.next() {
            let Ok(entry) = entry else { continue };
            if entry.file_type().is_dir() && self.holds(root, entry.path()) {
                found.extend(relative_to(root, entry.path()));
                entries.skip_current_dir();
            }
        }
        found
    }
}

#[derive(Debug, Default)]
pub struct Walked {
    pub items: Vec<Found>,
    /// Folders or names that could not be read: what was known in the plan
    /// is then kept.
    pub failures: u32,
    pub was_stopped: bool,
}

#[derive(Debug, Clone)]
struct Entry {
    name: String,
    path: PathBuf,
    size: u64,
    changed_at: i64,
}

#[derive(Debug, Default)]
struct Listing {
    folders: Vec<(String, PathBuf)>,
    files: Vec<Entry>,
    /// Links and special files, which stay where they are.
    has_others: bool,
}

struct Walker<'scan> {
    root: &'scan Path,
    left_out: &'scan LeftOut,
    progress: &'scan ScanProgress,
    walked: Walked,
    /// Licences by content id.
    licences: HashMap<String, ItemFile>,
}

/// Walks the disk at `root`. Fails only when the disk itself cannot be read.
pub fn walk(root: &Path, left_out: &LeftOut, progress: &ScanProgress) -> std::io::Result<Walked> {
    // A share that went away can leave an empty folder behind.
    std::fs::read_dir(root)?;
    let mut walker = Walker {
        root,
        left_out,
        progress,
        walked: Walked::default(),
        licences: HashMap::new(),
    };
    walker.visit(root, 0);
    walker.attach_licences();
    walker.question_shared_files();
    walker.walked.was_stopped = progress.stop.load(Ordering::SeqCst);
    Ok(walker.walked)
}

/// `path` as the plan writes it. `None` for a name that is not plain text.
pub fn relative_to(root: &Path, path: &Path) -> Option<String> {
    let inside = path.strip_prefix(root).ok()?;
    let parts: Option<Vec<&str>> = inside.iter().map(|part| part.to_str()).collect();
    Some(parts?.join("/"))
}

/// The files that go with one ROM.
#[derive(Debug, Default)]
pub struct RomSet {
    pub files: HashSet<PathBuf>,
    /// A playlist names a file that is not beside it.
    pub has_missing: bool,
    /// A part of it is still being written.
    pub is_unfinished: bool,
}

/// The files of one folder, ordered so that a folder of thousands of ROMs is
/// gone through once.
struct Siblings {
    all: HashSet<PathBuf>,
    by_stem: HashMap<OsString, Vec<PathBuf>>,
    /// By the game's name without the disc's number, and extension.
    discs: HashMap<(String, Option<String>), Vec<PathBuf>>,
    /// Lists of discs with what they name.
    lists: Vec<(PathBuf, HashSet<PathBuf>)>,
    /// Names something unfinished will have, with and without disc numbers.
    arriving: HashSet<String>,
}

fn name_of(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Files that go with no ROM, whatever a playlist says.
fn never_goes(name: &str) -> bool {
    protected::is_key_file(name)
        || protected::is_backup_file(name)
        || protected::is_partial_file(name)
        || protected::is_save_file(name)
        || crate::release_name::is_video(Path::new(name))
}

impl Siblings {
    fn new(files: impl Iterator<Item = PathBuf>) -> Self {
        let mut siblings = Self {
            all: files.collect(),
            by_stem: HashMap::new(),
            discs: HashMap::new(),
            lists: Vec::new(),
            arriving: HashSet::new(),
        };
        for path in &siblings.all {
            let name = name_of(path);
            if protected::is_partial_file(&name.to_lowercase()) {
                // `Game (Disc 2).iso.part`
                let whole = Path::new(&name).with_extension("");
                let stem = whole.with_extension("");
                for name in [whole, stem] {
                    let name = name.to_string_lossy().to_lowercase();
                    siblings.arriving.extend(strip_disc_number(&name));
                    siblings.arriving.insert(name);
                }
                continue;
            }
            let Some(stem) = path.file_stem() else {
                continue;
            };
            if let Some(base) = strip_disc_number(&stem.to_string_lossy()) {
                let key = (base, protected::extension_of(&name));
                siblings.discs.entry(key).or_default().push(path.clone());
            }
            let beside = siblings.by_stem.entry(stem.to_owned()).or_default();
            beside.push(path.clone());
            if extension_is(&name, &["m3u"]) {
                let named = referenced_parts(std::slice::from_ref(path));
                siblings.lists.push((path.clone(), named));
            }
        }
        siblings
    }

    /// What belongs to the ROM `main`: tracks and discs its playlists name,
    /// the other discs of the game, and companions of the same name. A list
    /// of what is taken, since the folder can hold anything under that name:
    /// another console's game, a film, documents, keys.
    fn set_of(&self, main: &Path) -> RomSet {
        let base = |path: &Path| strip_disc_number(&path.file_stem()?.to_string_lossy());
        let mut set = RomSet {
            files: HashSet::from([main.to_owned()]),
            ..RomSet::default()
        };
        if let Some(base) = base(main) {
            let key = (base, protected::extension_of(&name_of(main)));
            let discs = self.discs.get(&key).into_iter().flatten();
            set.files
                .extend(discs.filter(|path| !never_goes(&name_of(path))).cloned());
        }
        // Two rounds: a playlist lists sheets, which list tracks.
        for _ in 0..2 {
            let companions: Vec<PathBuf> = set
                .files
                .iter()
                .filter_map(|path| self.by_stem.get(path.file_stem()?))
                .flatten()
                .filter(|path| extension_is(&name_of(path), COMPANION_EXTENSIONS))
                .cloned()
                .collect();
            set.files.extend(companions);
            let sheets: Vec<PathBuf> = set
                .files
                .iter()
                .filter(|path| extension_is(&name_of(path), PLAYLIST_EXTENSIONS))
                .cloned()
                .collect();
            for part in referenced_parts(&sheets) {
                if self.all.contains(&part) && !never_goes(&name_of(&part)) {
                    set.files.insert(part);
                } else {
                    set.has_missing = true;
                }
            }
        }
        // The playlist of exactly these discs goes with them.
        for (list, discs) in &self.lists {
            if !discs.is_empty() && discs.iter().all(|disc| set.files.contains(disc)) {
                set.files.insert(list.clone());
            }
        }
        set.is_unfinished = !self.arriving.is_empty()
            && set.files.iter().any(|path| {
                let stem = path.file_stem().unwrap_or_default().to_string_lossy();
                let stem = stem.to_lowercase();
                self.arriving.contains(&stem)
                    || strip_disc_number(&stem).is_some_and(|base| self.arriving.contains(&base))
            });
        set
    }
}

/// What belongs to the ROM `main` as its folder is now.
pub fn rom_set(main: &Path) -> std::io::Result<RomSet> {
    let folder = main.parent().unwrap_or(main);
    let mut files = Vec::new();
    for entry in std::fs::read_dir(folder)? {
        let entry = entry?;
        // Links are not there for the scan.
        if entry.file_type()?.is_file() {
            files.push(entry.path());
        }
    }
    Ok(Siblings::new(files.into_iter()).set_of(main))
}

fn extension_is(name: &str, extensions: &[&str]) -> bool {
    protected::extension_of(name).is_some_and(|extension| extensions.contains(&extension.as_str()))
}

fn is_program_file(name: &str) -> bool {
    extension_is(name, &["exe", "x86_64"])
}

fn name_in(name: &str, list: &[&str]) -> bool {
    list.contains(&name.to_lowercase().as_str())
}

/// A quick look for titles of a console in the folders below. An emulator's
/// own copies lie deeper.
fn holds_console_titles(folder: &Path, depth: usize) -> bool {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return false;
    };
    let (mut folders, mut wii_u) = (Vec::new(), 0);
    for entry in entries.filter_map(Result::ok).take(MAX_LOOK_ENTRIES) {
        let name = entry.file_name().to_string_lossy().into_owned();
        match entry.file_type() {
            Ok(kind) if kind.is_file() && extension_is(&name, SWITCH_EXTENSIONS) => return true,
            Ok(kind) if kind.is_dir() => {
                if name == "PS3_GAME" {
                    return true;
                }
                wii_u += usize::from(name_in(&name, &["code", "content", "meta"]));
                folders.push(entry.path());
            }
            _ => {}
        }
    }
    wii_u == 3
        || (depth > 0
            && folders
                .iter()
                .any(|folder| holds_console_titles(folder, depth - 1)))
}

/// `game.xc0`, `game.ns1`, `game.nsp.01`, or `00` in a folder `game.nsp`:
/// a file cut for a memory card. Returns what the parts share.
fn part_of(folder: &str, name: &str) -> Option<String> {
    let (stem, extension) = name.rsplit_once('.').unwrap_or(("", name));
    let lower = extension.to_lowercase();
    let is_number = lower.len() == 2 && lower.bytes().all(|byte| byte.is_ascii_digit());
    let is_cut_extension = lower.len() == 3
        && (lower.starts_with("xc") || lower.starts_with("ns"))
        && lower.ends_with(|last: char| last.is_ascii_digit());
    let is_cut = is_cut_extension
        || (is_number && extension_is(stem, SWITCH_EXTENSIONS))
        || (is_number && stem.is_empty() && extension_is(folder, SWITCH_EXTENSIONS));
    is_cut.then(|| stem.to_lowercase())
}

impl Walker<'_> {
    fn is_stopped(&self) -> bool {
        self.progress.stop.load(Ordering::SeqCst)
    }

    fn relative(&self, path: &Path) -> Option<String> {
        relative_to(self.root, path)
    }

    fn is_left_out(&self, path: &Path) -> bool {
        self.left_out.holds(self.root, path)
    }

    /// Names, sizes and times of one folder. Links and special files are not
    /// there for the rest of the scan.
    fn list(&mut self, folder: &Path) -> Listing {
        let mut listing = Listing::default();
        let entries = match std::fs::read_dir(folder) {
            Ok(entries) => entries,
            Err(error) => {
                tracing::warn!(%error, "the disk scan could not read a folder");
                self.walked.failures += 1;
                return listing;
            }
        };
        for entry in entries {
            let Ok(entry) = entry else {
                self.walked.failures += 1;
                continue;
            };
            let path = entry.path();
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                // Launchers could not be given this name.
                self.walked.failures += 1;
                continue;
            };
            // Of the entry itself: a link is neither a file nor a folder.
            let Ok(metadata) = std::fs::symlink_metadata(&path) else {
                self.walked.failures += 1;
                continue;
            };
            if metadata.is_dir() {
                listing.folders.push((name, path));
            } else if metadata.is_file() {
                self.progress.files.fetch_add(1, Ordering::Relaxed);
                listing.files.push(Entry {
                    name,
                    path,
                    size: metadata.len(),
                    changed_at: files::changed_at(&metadata),
                });
            } else {
                listing.has_others = true;
            }
        }
        listing.folders.sort();
        listing
            .files
            .sort_by(|left, right| left.name.cmp(&right.name));
        listing
    }

    fn item_file(&self, base: &Path, entry: &Entry) -> Option<ItemFile> {
        let to = entry.path.strip_prefix(base).ok()?;
        let to: Option<Vec<&str>> = to.iter().map(|part| part.to_str()).collect();
        Some(ItemFile {
            from: self.relative(&entry.path)?,
            to: to?.join("/"),
            size: entry.size,
            changed_at: entry.changed_at,
        })
    }

    /// `None` when its name is not plain text.
    fn push(
        &mut self,
        path: &Path,
        form: Form,
        kind: DiskItemKind,
        files: Vec<ItemFile>,
    ) -> Option<&mut Found> {
        let Some(path) = self.relative(path) else {
            self.walked.failures += 1;
            return None;
        };
        self.walked.items.push(Found {
            path,
            form,
            kind,
            size: files.iter().map(|file| file.size).sum(),
            changed_at: files.iter().map(|file| file.changed_at).max().unwrap_or(0),
            left_alone: files
                .iter()
                .any(|file| file.size == 0 && files.len() == 1)
                .then_some(LeftAloneReason::NotFinished),
            files,
            needs_look: false,
        });
        self.walked.items.last_mut()
    }

    /// Something that stays. Its files are counted, not listed.
    fn leave_alone(&mut self, path: &Path, reason: LeftAloneReason, kind: DiskItemKind) {
        let Some(relative) = self.relative(path) else {
            self.walked.failures += 1;
            return;
        };
        let (mut size, mut changed_at) = (0, 0);
        for entry in walkdir::WalkDir::new(path)
            .follow_links(false)
            .into_iter()
            .take_while(|_| !self.progress.stop.load(Ordering::SeqCst))
            .filter_map(Result::ok)
        {
            if let Ok(metadata) = std::fs::symlink_metadata(entry.path())
                && metadata.is_file()
            {
                self.progress.files.fetch_add(1, Ordering::Relaxed);
                size += metadata.len();
                changed_at = changed_at.max(files::changed_at(&metadata));
            }
        }
        self.walked.items.push(Found {
            path: relative,
            form: Form::None,
            kind,
            files: Vec::new(),
            size,
            left_alone: Some(reason),
            changed_at,
            needs_look: false,
        });
    }

    /// A whole folder as one item.
    fn take_folder(&mut self, folder: &Path, form: Form, kind: DiskItemKind) {
        let mut entries = Vec::new();
        let mut waiting = vec![folder.to_owned()];
        let (mut has_backup, mut has_partial, mut has_saves) = (false, false, false);
        let mut has_left_out = false;
        let failures = self.walked.failures;
        while let Some(next) = waiting.pop() {
            if self.is_stopped() {
                return;
            }
            let listing = self.list(&next);
            // A game without its links may not start: the owner looks first.
            has_left_out |= listing.has_others;
            for (name, path) in listing.folders {
                if self.is_left_out(&path) {
                    has_left_out = true;
                    continue;
                }
                has_saves |= protected::is_save_folder(&name);
                has_backup |=
                    protected::folder_reason(&name).is_some() && !protected::is_save_folder(&name);
                waiting.push(path);
            }
            for file in listing.files {
                has_backup |=
                    protected::is_backup_file(&file.name) || protected::is_key_file(&file.name);
                has_partial |= protected::is_partial_file(&file.name);
                has_saves |= protected::is_save_file(&file.name);
                entries.push(file);
            }
        }
        if has_backup {
            self.leave_alone(folder, LeftAloneReason::ConsoleBackup, DiskItemKind::Game);
            return;
        }
        let mut files: Vec<ItemFile> = entries
            .iter()
            .filter_map(|entry| self.item_file(folder, entry))
            .collect();
        files.sort_by(|left, right| left.from.cmp(&right.from));
        let is_unreadable = self.walked.failures > failures;
        if let Some(item) = self.push(folder, form, kind, files) {
            item.needs_look = has_saves || has_left_out;
            if has_partial || is_unreadable {
                item.left_alone = Some(LeftAloneReason::NotFinished);
            }
        }
    }

    fn visit(&mut self, folder: &Path, depth: usize) {
        if depth > MAX_DEPTH || self.is_stopped() || self.is_left_out(folder) {
            return;
        }
        let folder_name = folder
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let is_root = depth == 0;
        let mut listing = self.list(folder);
        listing
            .folders
            .retain(|(name, _)| !protected::is_hidden(name));

        let has_backup = listing
            .files
            .iter()
            .any(|file| protected::is_backup_file(&file.name))
            || listing
                .folders
                .iter()
                .any(|(name, _)| extension_is(name, &["nca"]));
        if has_backup && !is_root {
            self.leave_alone(folder, LeftAloneReason::ConsoleBackup, DiskItemKind::System);
            return;
        }
        let names = listing
            .folders
            .iter()
            .map(|(name, _)| name.as_str())
            .chain(listing.files.iter().map(|file| file.name.as_str()));
        let is_card = protected::is_memory_card(names);
        if !is_root && !is_card && self.take_title(folder, &folder_name, &listing) {
            return;
        }

        let files = std::mem::take(&mut listing.files);
        self.take_files(folder, &folder_name, files, is_root);
        for (name, path) in listing.folders {
            if self.is_stopped() {
                return;
            }
            if self.is_left_out(&path) {
                continue;
            }
            if protected::is_console_folder(&name) || (is_card && protected::is_card_folder(&name))
            {
                self.leave_alone(&path, LeftAloneReason::ConsoleBackup, DiskItemKind::System);
                continue;
            }
            self.visit(&path, depth + 1);
        }
    }

    /// Whether this folder is one title, and then takes it.
    fn take_title(&mut self, folder: &Path, name: &str, listing: &Listing) -> bool {
        let has_folder = |wanted: &str| {
            listing
                .folders
                .iter()
                .any(|(name, _)| name.eq_ignore_ascii_case(wanted))
        };
        let has_file = |wanted: &str| {
            listing
                .files
                .iter()
                .any(|file| file.name.eq_ignore_ascii_case(wanted))
        };
        if has_folder("PS3_GAME") || (has_folder("USRDIR") && has_file("PARAM.SFO")) {
            self.take_folder(folder, Form::Ps3Folder, DiskItemKind::Game);
            return true;
        }
        if has_folder("code") && has_folder("content") && has_folder("meta") {
            self.take_folder(folder, Form::WiiUFolder, DiskItemKind::Game);
            return true;
        }
        if has_file("title.tmd") {
            self.leave_alone(folder, LeftAloneReason::NotPlayable, DiskItemKind::Game);
            return true;
        }
        if has_file("default.xex") {
            self.take_folder(folder, Form::Xbox360Folder, DiskItemKind::Game);
            return true;
        }
        let firmware = listing
            .files
            .iter()
            .filter(|file| extension_is(&file.name, &["nca"]))
            .count();
        if firmware >= FIRMWARE_FILES && listing.folders.is_empty() {
            self.take_folder(folder, Form::Firmware, DiskItemKind::System);
            return true;
        }
        if firmware > 0 {
            self.leave_alone(folder, LeftAloneReason::ConsoleBackup, DiskItemKind::System);
            return true;
        }

        let programs: Vec<&str> = listing
            .files
            .iter()
            .map(|file| file.name.as_str())
            .filter(|name| is_program_file(name))
            .collect();
        let has_program = !programs.is_empty()
            || listing.folders.iter().any(|(name, path)| {
                name_in(name, GENERIC_FOLDERS) && self.holds_program(path, PROGRAM_DEPTH)
            });
        if !has_program {
            return false;
        }
        let is_known_program = protected::is_program(name)
            || programs
                .iter()
                .any(|program| protected::is_program(program));
        // A folder of games can hold a stray installer: its games are items
        // of their own.
        let games_inside = listing
            .folders
            .iter()
            .filter(|(name, _)| !name_in(name, GENERIC_FOLDERS) && !name_in(name, HELPER_FOLDERS))
            .filter(|(_, path)| self.holds_program(path, 0))
            .count();
        // A tool, or an installer, often lies beside the titles it fetched.
        let holds_titles = listing
            .folders
            .iter()
            .any(|(_, path)| holds_console_titles(path, TITLE_DEPTH));
        if holds_titles {
            return false;
        }
        if is_known_program {
            self.leave_alone(folder, LeftAloneReason::Program, DiskItemKind::Tool);
            return true;
        }
        let holds_roms = listing.files.iter().any(|file| {
            extension_is(&file.name, SWITCH_EXTENSIONS)
                || extension_is(&file.name, DISC_EXTENSIONS)
                || extension_is(&file.name, &["pkg"])
        });
        if games_inside >= 2 || holds_roms {
            return false;
        }
        self.take_folder(folder, Form::PcFolder, DiskItemKind::Game);
        true
    }

    /// A quick look for a program, without counting what is seen.
    fn holds_program(&self, folder: &Path, depth: usize) -> bool {
        let Ok(entries) = std::fs::read_dir(folder) else {
            return false;
        };
        let mut folders = Vec::new();
        for entry in entries.filter_map(Result::ok) {
            let name = entry.file_name().to_string_lossy().into_owned();
            match entry.file_type() {
                Ok(kind) if kind.is_file() && is_program_file(&name) => return true,
                Ok(kind) if kind.is_dir() && name_in(&name, GENERIC_FOLDERS) => {
                    folders.push(entry.path());
                }
                _ => {}
            }
        }
        depth > 0
            && folders
                .iter()
                .any(|folder| self.holds_program(folder, depth - 1))
    }

    /// The items among the files directly in `folder`.
    fn take_files(&mut self, folder: &Path, folder_name: &str, files: Vec<Entry>, is_root: bool) {
        let mut media: Vec<&Entry> = Vec::new();
        let mut parts: HashMap<String, Vec<&Entry>> = HashMap::new();
        let mut roms: Vec<PathBuf> = Vec::new();
        let mut unclear: Vec<&Entry> = Vec::new();
        for file in &files {
            let name = file.name.as_str();
            if protected::is_hidden(name) {
                continue;
            }
            if protected::is_partial_file(name) {
                self.leave_alone(&file.path, LeftAloneReason::NotFinished, DiskItemKind::Game);
            } else if protected::is_key_file(name) || protected::is_backup_file(name) {
                self.leave_alone(
                    &file.path,
                    LeftAloneReason::ConsoleBackup,
                    DiskItemKind::System,
                );
            } else if protected::is_media_file(name) {
                media.push(file);
            } else if let Some(shared) = part_of(folder_name, name) {
                parts.entry(shared).or_default().push(file);
            } else if extension_is(name, &["rap"]) {
                if let (Some(licence), Some((content_id, _))) =
                    (self.item_file(folder, file), name.rsplit_once('.'))
                {
                    self.licences
                        .entry(content_id.to_uppercase())
                        .or_insert(licence);
                }
            } else if extension_is(name, SWITCH_EXTENSIONS) {
                self.take_file(folder, file, Form::SwitchFile);
            } else if extension_is(name, &["pkg"]) {
                self.take_file(folder, file, Form::Package);
            } else if is_program_file(name) && protected::is_program(name) {
                self.leave_alone(&file.path, LeftAloneReason::Program, DiskItemKind::Tool);
            } else if is_program_file(name) {
                self.take_file(folder, file, Form::PcFile);
            } else if ArchiveKind::of(&file.path).is_some() {
                if !crate::imports::is_later_volume(&file.path) {
                    self.take_archive(folder, file, &files);
                }
            } else if let Some(extension) = protected::extension_of(name) {
                let is_rom = !Platform::candidates_for_extension(&extension).is_empty();
                if is_rom && !protected::is_save_file(name) {
                    roms.push(file.path.clone());
                    unclear.push(file);
                }
            }
        }
        for set in parts.into_values() {
            self.leave_alone(&set[0].path, LeftAloneReason::InParts, DiskItemKind::Game);
        }
        let taken = self.take_roms(folder, &files, &roms, unclear);
        // Music that is a disc's track is not an album.
        media.retain(|file| !taken.contains(&file.path));
        self.take_media(folder, &media, is_root);
    }

    fn take_file(&mut self, folder: &Path, file: &Entry, form: Form) {
        let files = self.item_file(folder, file).into_iter().collect();
        self.push(&file.path, form, DiskItemKind::Game, files);
    }

    fn take_archive(&mut self, folder: &Path, file: &Entry, siblings: &[Entry]) {
        let volumes = patina_importers::archive::volumes(&file.path);
        let files = siblings
            .iter()
            .filter(|entry| volumes.contains(&entry.path))
            .filter_map(|entry| self.item_file(folder, entry))
            .collect();
        self.push(&file.path, Form::Archive, DiskItemKind::Game, files);
    }

    /// Films, series and music: one item per folder that holds some.
    fn take_media(&mut self, folder: &Path, media: &[&Entry], is_root: bool) {
        let Some(first) = media.first() else {
            return;
        };
        let path = if is_root { &first.path } else { folder };
        let Some(path) = self.relative(path) else {
            return;
        };
        self.walked.items.push(Found {
            path,
            form: Form::None,
            kind: DiskItemKind::Game,
            files: Vec::new(),
            size: media.iter().map(|file| file.size).sum(),
            left_alone: Some(LeftAloneReason::Media),
            changed_at: media.iter().map(|file| file.changed_at).max().unwrap_or(0),
            needs_look: false,
        });
    }

    /// Returns every file that is part of a game.
    fn take_roms(
        &mut self,
        folder: &Path,
        files: &[Entry],
        roms: &[PathBuf],
        unclear: Vec<&Entry>,
    ) -> HashSet<PathBuf> {
        if roms.is_empty() {
            return HashSet::new();
        }
        let siblings = Siblings::new(files.iter().map(|entry| entry.path.clone()));
        let mut taken = referenced_parts(roms);
        for game in RomFolderSource::new(self.root).games_among(roms) {
            let Some(LaunchTarget::Rom { path: main }) = game.launch else {
                continue;
            };
            let extension = game.file_format.unwrap_or_default();
            if COMMON_EXTENSIONS.contains(&extension.as_str())
                && !is_said_by_header(&main, &extension, game.platform)
            {
                continue;
            }
            taken.extend(self.take_rom(
                folder,
                files,
                siblings.set_of(&main),
                &main,
                Some(game.platform),
            ));
        }
        // Sheets first: they name their tracks.
        let (sheets, others): (Vec<&Entry>, Vec<&Entry>) = unclear
            .into_iter()
            .filter(|file| extension_is(&file.name, DISC_EXTENSIONS))
            .partition(|file| extension_is(&file.name, PLAYLIST_EXTENSIONS));
        for file in sheets.into_iter().chain(others) {
            if !taken.contains(&file.path) {
                taken.extend(self.take_rom(
                    folder,
                    files,
                    siblings.set_of(&file.path),
                    &file.path,
                    None,
                ));
            }
        }
        taken
    }

    /// One ROM with everything that belongs to it. Returns those files.
    fn take_rom(
        &mut self,
        folder: &Path,
        files: &[Entry],
        set: RomSet,
        main: &Path,
        platform: Option<Platform>,
    ) -> HashSet<PathBuf> {
        let entries: Vec<ItemFile> = files
            .iter()
            .filter(|entry| set.files.contains(&entry.path))
            .filter_map(|entry| self.item_file(folder, entry))
            .collect();
        // Seen by only one of the two looks: it is arriving now.
        let is_unfinished = set.is_unfinished || entries.len() != set.files.len();
        let pushed = self.push(main, Form::Rom { platform }, DiskItemKind::Game, entries);
        if let Some(item) = pushed {
            item.needs_look |= set.has_missing;
            if is_unfinished {
                item.left_alone = Some(LeftAloneReason::NotFinished);
            }
        }
        set.files
    }

    /// A file that two items claim goes with neither by itself: the first to
    /// move would take it from the other.
    fn question_shared_files(&mut self) {
        let mut claims: HashMap<&str, u32> = HashMap::new();
        for file in self.walked.items.iter().flat_map(|item| &item.files) {
            *claims.entry(file.from.as_str()).or_default() += 1;
        }
        let shared: Vec<usize> = self
            .walked
            .items
            .iter()
            .enumerate()
            .filter(|(_, item)| {
                item.files.iter().any(|file| {
                    claims
                        .get(file.from.as_str())
                        .is_some_and(|count| *count > 1)
                })
            })
            .map(|(place, _)| place)
            .collect();
        for place in shared {
            self.walked.items[place].needs_look = true;
        }
    }

    /// Licences go with the game that has their content id. The others stay,
    /// one item per folder.
    fn attach_licences(&mut self) {
        if self.licences.is_empty() || self.is_stopped() {
            return;
        }
        for item in &mut self.walked.items {
            if item.left_alone.is_some() {
                continue;
            }
            let content_id = match item.form {
                Form::Package => patina_importers::console_title::playstation_package(
                    &self.root.join(&item.path),
                )
                .map(|(_, id)| id),
                Form::Ps3Folder => super::read::ps3_texts(&self.root.join(&item.path))
                    .and_then(|texts| texts.get("CONTENT_ID").cloned()),
                _ => None,
            };
            if let Some(licence) =
                content_id.and_then(|id| self.licences.remove(&id.to_uppercase()))
            {
                item.size += licence.size;
                item.changed_at = item.changed_at.max(licence.changed_at);
                item.files.push(licence);
            }
        }
        let mut folders: HashMap<String, (u64, i64)> = HashMap::new();
        for licence in self.licences.values() {
            let folder = licence
                .from
                .rsplit_once('/')
                .map_or(licence.from.as_str(), |(folder, _)| folder);
            let sums = folders.entry(folder.to_owned()).or_default();
            sums.0 += licence.size;
            sums.1 = sums.1.max(licence.changed_at);
        }
        for (path, (size, changed_at)) in folders {
            if self.walked.items.iter().any(|item| item.path == path) {
                continue;
            }
            self.walked.items.push(Found {
                path,
                form: Form::None,
                kind: DiskItemKind::Dlc,
                files: Vec::new(),
                size,
                left_alone: Some(LeftAloneReason::GameMissing),
                changed_at,
                needs_look: false,
            });
        }
    }
}

/// `readme.md` and `data.bin` are not games because of their name.
fn is_said_by_header(path: &Path, extension: &str, platform: Platform) -> bool {
    use std::io::{Read, Seek, SeekFrom};

    if extension == "bin" {
        return patina_importers::rom_detect::detect(path, extension).platform == Some(platform);
    }
    let mut mark = [0; 4];
    std::fs::File::open(path)
        .and_then(|mut file| {
            file.seek(SeekFrom::Start(0x100))?;
            file.read_exact(&mut mark)
        })
        .is_ok_and(|()| &mark == b"SEGA")
}
