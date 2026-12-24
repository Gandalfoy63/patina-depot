//! Finds games in one storage path. Blocking: reads the disk.
//!
//! Three kinds of game, checked in this order:
//! 1. folders with a `.patina/game.json`, written by the Depot or a launcher;
//! 2. PC games, one folder each under `pc/<store>/`;
//! 3. ROMs and disc images anywhere else, grouped the way the launcher does.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use patina_core::api::MatchKind;
use patina_core::manifest::{GameManifest, MANIFEST_DIR, MANIFEST_FILE};
use patina_core::platform::Platform;
use patina_core::system::{SYSTEM_FOLDER, SystemFileKind};
use patina_importers::dat::Dat;
use patina_importers::rom_folder::{RomFolderSource, clean_title, game_files};
use patina_importers::{LaunchTarget, LibrarySource, hashing};

use super::{executables, versions};

const PC_FOLDER: &str = "pc";
/// `<root>/<platform>/<format>/<game>/.patina/game.json`.
const MANIFEST_DEPTH: usize = 5;
/// Deep enough for game files inside nested engine folders.
const MAX_GAME_DEPTH: usize = 16;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundFile {
    /// Relative to the game folder, `/` separated.
    pub path: String,
    pub size_bytes: u64,
    pub modified_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundGame {
    /// Set when a `.patina/game.json` gives the id.
    pub manifest_id: Option<String>,
    /// The main file or folder, relative to the storage path.
    pub source_key: String,
    /// The game folder, relative to the storage path.
    pub folder: String,
    pub title: String,
    pub platform: Platform,
    pub format: String,
    pub version: Option<String>,
    pub executable: Option<String>,
    pub arguments: Vec<String>,
    pub setup: Option<patina_core::manifest::SetupManifest>,
    pub match_kind: MatchKind,
    pub files: Vec<FoundFile>,
    /// Set for system files (keys, firmware, BIOS) rather than a game.
    pub system_kind: Option<SystemFileKind>,
    /// Anything else in the tools folder.
    pub is_tool: bool,
    /// What stays the same between builds of the game: its title or file
    /// name without the version, lowercase. Empty when builds are found by
    /// manifest id instead.
    pub build_key: String,
}

#[derive(Debug, Default)]
pub struct Discovery {
    pub games: Vec<FoundGame>,
    pub failures: Vec<String>,
}

/// SHA-1 to verified game name, from every DAT the owner provided.
#[derive(Debug, Default)]
pub struct DatIndex {
    by_sha1: HashMap<String, String>,
}

impl DatIndex {
    pub fn new(dats: &[Dat]) -> Self {
        let by_sha1 = dats
            .iter()
            .flat_map(|dat| &dat.entries)
            .filter_map(|entry| Some((entry.sha1.clone()?, entry.game.clone())))
            .collect();
        Self { by_sha1 }
    }

    pub fn is_empty(&self) -> bool {
        self.by_sha1.is_empty()
    }

    pub fn find(&self, path: &Path) -> Option<String> {
        if self.is_empty() {
            return None;
        }
        let hashes = hashing::hash_file(path).ok()?;
        if let Some(name) = self.by_sha1.get(&hashes.sha1) {
            return Some(name.clone());
        }
        let headerless = hashing::hash_without_nes_header(path).ok()??;
        self.by_sha1.get(&headerless.sha1).cloned()
    }
}

/// `/` separated, relative to `base`. `None` when `path` is outside it or
/// not valid UTF-8: such names cannot be served portably.
fn relative(base: &Path, path: &Path) -> Option<String> {
    let inside = path.strip_prefix(base).ok()?;
    let parts: Option<Vec<&str>> = inside
        .components()
        .map(|component| match component {
            std::path::Component::Normal(part) => part.to_str(),
            _ => None,
        })
        .collect();
    let parts = parts?;
    (!parts.is_empty()).then(|| parts.join("/"))
}

fn file_entry(base: &Path, path: &Path) -> Option<FoundFile> {
    let metadata = std::fs::symlink_metadata(path).ok()?;
    // Links could point anywhere; only real files are served.
    if !metadata.is_file() {
        return None;
    }
    let modified_at = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |elapsed| {
            i64::try_from(elapsed.as_secs()).unwrap_or(i64::MAX)
        });
    Some(FoundFile {
        path: relative(base, path)?,
        size_bytes: metadata.len(),
        modified_at,
    })
}

/// Every regular file under `folder`. Blocking.
pub fn files_in(folder: &Path) -> Vec<FoundFile> {
    folder_files(folder, &mut Vec::new())
}

/// Every regular file under `folder`, without `.patina` and without links.
fn folder_files(folder: &Path, failures: &mut Vec<String>) -> Vec<FoundFile> {
    let mut files = Vec::new();
    for entry in walkdir::WalkDir::new(folder)
        .max_depth(MAX_GAME_DEPTH)
        .follow_links(false)
        .into_iter()
        .filter_entry(|entry| entry.file_name() != MANIFEST_DIR)
    {
        match entry {
            Ok(entry) if entry.file_type().is_file() => {
                if let Some(file) = file_entry(folder, entry.path()) {
                    files.push(file);
                } else {
                    failures.push(entry.path().display().to_string());
                }
            }
            Ok(_) => {}
            Err(error) => failures.push(error.to_string()),
        }
    }
    files.sort_by(|left, right| left.path.cmp(&right.path));
    files
}

fn manifest_games(root: &Path, discovery: &mut Discovery) -> Vec<PathBuf> {
    let mut claimed = Vec::new();
    let manifests = walkdir::WalkDir::new(root)
        .min_depth(MANIFEST_DEPTH)
        .max_depth(MANIFEST_DEPTH)
        .follow_links(false)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|entry| {
            entry.file_type().is_file()
                && entry.file_name() == MANIFEST_FILE
                && entry.path().parent().and_then(Path::file_name) == Some(MANIFEST_DIR.as_ref())
        });
    for entry in manifests {
        let game_dir = entry
            .path()
            .parent()
            .and_then(Path::parent)
            .expect("the manifest sits two levels inside the game folder")
            .to_path_buf();
        let manifest = std::fs::read_to_string(entry.path())
            .map_err(|error| error.to_string())
            .and_then(|text| GameManifest::parse(&text).map_err(|error| error.to_string()));
        let manifest = match manifest {
            Ok(manifest) => manifest,
            Err(error) => {
                discovery
                    .failures
                    .push(format!("{}: {error}", entry.path().display()));
                continue;
            }
        };
        let Some(folder) = relative(root, &game_dir) else {
            continue;
        };
        // A hidden folder is a game that is still being copied.
        if folder
            .rsplit('/')
            .next()
            .is_some_and(|name| name.starts_with('.'))
        {
            continue;
        }
        claimed.push(game_dir.clone());
        let files = folder_files(&game_dir, &mut discovery.failures);
        discovery.games.push(FoundGame {
            manifest_id: Some(manifest.id),
            source_key: folder.clone(),
            folder,
            build_key: versions::split_title(&manifest.title).0.to_lowercase(),
            title: manifest.title,
            platform: manifest.platform,
            format: manifest.format,
            version: manifest.version,
            executable: manifest.launch.executable,
            arguments: manifest.launch.arguments,
            setup: manifest.setup,
            match_kind: MatchKind::Manual,
            files,
            system_kind: None,
            is_tool: false,
        });
    }
    claimed
}

fn pc_games(root: &Path, claimed: &[PathBuf], discovery: &mut Discovery) {
    let stores = match std::fs::read_dir(root.join(PC_FOLDER)) {
        Ok(stores) => stores,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return,
        Err(error) => {
            discovery.failures.push(format!("{PC_FOLDER}: {error}"));
            return;
        }
    };
    for store in stores.filter_map(Result::ok) {
        if !store.file_type().is_ok_and(|kind| kind.is_dir()) {
            continue;
        }
        let Ok(games) = std::fs::read_dir(store.path()) else {
            discovery.failures.push(store.path().display().to_string());
            continue;
        };
        let format = store.file_name().to_string_lossy().into_owned();
        for game in games.filter_map(Result::ok) {
            let game_dir = game.path();
            let is_folder = game.file_type().is_ok_and(|kind| kind.is_dir());
            let is_hidden = game.file_name().to_string_lossy().starts_with('.');
            if !is_folder || is_hidden || claimed.contains(&game_dir) {
                continue;
            }
            let Some(folder) = relative(root, &game_dir) else {
                continue;
            };
            let files = folder_files(&game_dir, &mut discovery.failures);
            if files.is_empty() {
                continue;
            }
            let folder_name = game.file_name().to_string_lossy().into_owned();
            let (title, title_version) = versions::split_title(&clean_title(&folder_name));
            let version = title_version
                .or_else(|| versions::version_from_tags(&folder_name))
                .or_else(|| versions::version_from_file(&game_dir))
                .or_else(|| likely_executable_version(&game_dir, &files, &title));
            discovery.games.push(FoundGame {
                manifest_id: None,
                source_key: folder.clone(),
                folder,
                build_key: title.to_lowercase(),
                title,
                platform: Platform::Pc,
                format: format.clone(),
                version,
                executable: None,
                arguments: Vec::new(),
                setup: None,
                match_kind: MatchKind::Title,
                files,
                system_kind: None,
                is_tool: false,
            });
        }
    }
}

fn rom_games(root: &Path, dats: &DatIndex, discovery: &mut Discovery) {
    let scanned = match RomFolderSource::new(root).scan() {
        Ok(games) => games,
        Err(error) => {
            discovery.failures.push(error.to_string());
            return;
        }
    };
    let pc_root = root.join(PC_FOLDER);
    for game in scanned {
        let Some(LaunchTarget::Rom { path: main }) = game.launch else {
            continue;
        };
        if main.starts_with(&pc_root) || is_in_system_folder(root, &main) {
            continue;
        }
        let Some(folder_path) = main.parent() else {
            continue;
        };
        let (Some(folder), Some(source_key), Some(main_name)) = (
            relative(root, folder_path).or_else(|| Some(String::new())),
            relative(root, &main),
            relative(folder_path, &main),
        ) else {
            discovery.failures.push(main.display().to_string());
            continue;
        };
        let files: Vec<FoundFile> = game_files(&main)
            .files
            .iter()
            .filter_map(|file| file_entry(folder_path, file))
            .collect();
        // Switch dumps are never hashed: they are large and DATs do not list them.
        let verified = (game.platform != Platform::Switch)
            .then(|| dats.find(&main))
            .flatten();
        let (title, match_kind) = match verified {
            Some(name) => (clean_title(&name), MatchKind::Hash),
            None => (game.title, MatchKind::Title),
        };
        let version = game
            .version
            .or_else(|| versions::version_from_tags(&main_name));
        let build_key = versions::without_version_tags(&main_name).to_lowercase();
        discovery.games.push(FoundGame {
            manifest_id: None,
            source_key,
            folder,
            title,
            platform: game.platform,
            format: game.file_format.unwrap_or_default(),
            version,
            build_key,
            executable: Some(main_name),
            arguments: Vec::new(),
            setup: None,
            match_kind,
            files,
            system_kind: None,
            is_tool: false,
        });
    }
}

/// True for files under `<root>/<platform>/system/`: BIOS images and
/// firmware are not games, even when their extension looks like one.
fn is_in_system_folder(root: &Path, path: &Path) -> bool {
    path.strip_prefix(root)
        .ok()
        .and_then(|inside| inside.components().nth(1))
        .is_some_and(|second| second.as_os_str() == SYSTEM_FOLDER)
}

/// `<root>/<platform>/system/<kind>/`, one entry per kind with files in it.
fn system_files(root: &Path, discovery: &mut Discovery) {
    for kind in SystemFileKind::ALL {
        let folder_path = root
            .join(kind.platform().info().folder)
            .join(SYSTEM_FOLDER)
            .join(kind.folder());
        // A link could point anywhere: only a real folder counts.
        let is_folder = std::fs::symlink_metadata(&folder_path).is_ok_and(|meta| meta.is_dir());
        if !is_folder {
            continue;
        }
        let Some(folder) = relative(root, &folder_path) else {
            continue;
        };
        let files = folder_files(&folder_path, &mut discovery.failures);
        if files.is_empty() {
            continue;
        }
        discovery.games.push(FoundGame {
            manifest_id: None,
            source_key: folder.clone(),
            folder,
            title: kind.as_text().to_owned(),
            platform: kind.platform(),
            format: SYSTEM_FOLDER.to_owned(),
            version: None,
            executable: None,
            arguments: Vec::new(),
            setup: None,
            match_kind: MatchKind::Manual,
            files,
            system_kind: Some(kind),
            is_tool: false,
            build_key: String::new(),
        });
    }
}

/// Blocking: the version stamped in the executable Patina would suggest.
fn likely_executable_version(game_dir: &Path, files: &[FoundFile], title: &str) -> Option<String> {
    let candidate = executables::rank(files, title).into_iter().next()?;
    let is_windows_program = candidate.path.to_ascii_lowercase().ends_with(".exe");
    if !is_windows_program {
        return None;
    }
    versions::version_from_executable(&game_dir.join(&candidate.path))
}

/// The tools folder: system files in the layout every storage path has, and
/// each other file or folder at its top as one tool.
pub fn discover_tools(root: &Path) -> Discovery {
    let mut discovery = Discovery::default();
    system_files(root, &mut discovery);
    let entries = match std::fs::read_dir(root) {
        Ok(entries) => entries,
        Err(error) => {
            discovery
                .failures
                .push(format!("{}: {error}", root.display()));
            return discovery;
        }
    };
    for entry in entries.filter_map(Result::ok) {
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        let path = entry.path();
        // Hidden names are copies in progress; platform folders hold system files.
        if name.starts_with('.') || path.join(SYSTEM_FOLDER).is_dir() {
            continue;
        }
        let is_folder = entry.file_type().is_ok_and(|kind| kind.is_dir());
        let (folder, files) = if is_folder {
            (name.clone(), folder_files(&path, &mut discovery.failures))
        } else {
            (String::new(), file_entry(root, &path).into_iter().collect())
        };
        if files.is_empty() {
            continue;
        }
        discovery.games.push(FoundGame {
            manifest_id: None,
            source_key: name.clone(),
            folder,
            title: name,
            platform: Platform::Pc,
            format: "tool".to_owned(),
            version: None,
            executable: None,
            arguments: Vec::new(),
            setup: None,
            match_kind: MatchKind::Manual,
            files,
            system_kind: None,
            is_tool: true,
            build_key: String::new(),
        });
    }
    discovery
}

pub fn discover(root: &Path, dats: &DatIndex) -> Discovery {
    let mut discovery = Discovery::default();
    let claimed = manifest_games(root, &mut discovery);
    pc_games(root, &claimed, &mut discovery);
    rom_games(root, dats, &mut discovery);
    system_files(root, &mut discovery);
    discovery
}

#[cfg(test)]
mod tests {
    use patina_importers::dat::DatEntry;

    use super::*;

    fn write(path: &Path, bytes: &[u8]) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    /// A Game Boy Advance header with the fixed logo check byte and a title.
    fn gba_rom(title: &[u8]) -> Vec<u8> {
        let mut rom = vec![0_u8; 0x200];
        rom[0xA0..0xA0 + title.len()].copy_from_slice(title);
        rom[0xB2] = 0x96;
        rom
    }

    #[test]
    fn finds_pc_games_by_folder() {
        let root = tempfile::tempdir().unwrap();
        write(
            &root.path().join("pc/native/Patina Quest/bin/quest.exe"),
            b"MZ",
        );
        write(
            &root.path().join("pc/native/Patina Quest/data/level.pak"),
            b"data",
        );
        write(&root.path().join("pc/native/Empty/.keep"), b"");
        std::fs::remove_file(root.path().join("pc/native/Empty/.keep")).unwrap();

        let found = discover(root.path(), &DatIndex::default());
        assert!(found.failures.is_empty(), "{:?}", found.failures);
        assert_eq!(found.games.len(), 1);
        let game = &found.games[0];
        assert_eq!(game.title, "Patina Quest");
        assert_eq!(game.platform, Platform::Pc);
        assert_eq!(game.format, "native");
        assert_eq!(game.folder, "pc/native/Patina Quest");
        assert_eq!(game.match_kind, MatchKind::Title);
        let paths: Vec<&str> = game.files.iter().map(|file| file.path.as_str()).collect();
        assert_eq!(paths, ["bin/quest.exe", "data/level.pak"]);
    }

    #[test]
    fn a_manifest_wins_over_guessing() {
        let root = tempfile::tempdir().unwrap();
        let game_dir = root.path().join("pc/native/Folder Name");
        write(&game_dir.join("game.exe"), b"MZ");
        let manifest = GameManifest {
            schema_version: 1,
            build: None,
            id: "6f0b6f8e-3f0c-4f53-9d0e-2a7c3b1d9e10".to_owned(),
            title: "Real Title".to_owned(),
            platform: Platform::Pc,
            format: "native".to_owned(),
            store: None,
            version: Some("1.2".to_owned()),
            launch: patina_core::manifest::LaunchManifest {
                executable: Some("game.exe".to_owned()),
                ..Default::default()
            },
            checksums: Default::default(),
            metadata: Default::default(),
            setup: None,
        };
        write(
            &game_dir.join(".patina/game.json"),
            manifest.to_json().as_bytes(),
        );

        let found = discover(root.path(), &DatIndex::default());
        assert_eq!(found.games.len(), 1);
        let game = &found.games[0];
        assert_eq!(game.title, "Real Title");
        assert_eq!(game.manifest_id.as_deref(), Some(manifest.id.as_str()));
        assert_eq!(game.executable.as_deref(), Some("game.exe"));
        assert_eq!(game.match_kind, MatchKind::Manual);
        // The manifest itself is not a game file.
        assert_eq!(game.files.len(), 1);
    }

    #[test]
    fn groups_rom_files_and_verifies_against_a_dat() {
        let root = tempfile::tempdir().unwrap();
        let rom = gba_rom(b"PATINATEST");
        write(&root.path().join("gba/gba/Patina Test (World).gba"), &rom);
        write(
            &root.path().join("gba/gba/Patina Test (World).sav"),
            b"save",
        );
        let sha1 = hashing::hash_file(&root.path().join("gba/gba/Patina Test (World).gba"))
            .unwrap()
            .sha1;
        let dat = Dat {
            system: "Nintendo - Game Boy Advance".to_owned(),
            entries: vec![DatEntry {
                game: "Patina Verified (World)".to_owned(),
                file_name: "Patina Verified (World).gba".to_owned(),
                size: Some(rom.len() as u64),
                crc32: None,
                sha1: Some(sha1),
                serial: None,
            }],
        };

        let found = discover(root.path(), &DatIndex::new(&[dat]));
        assert_eq!(found.games.len(), 1, "{:?}", found.games);
        let game = &found.games[0];
        assert_eq!(game.platform, Platform::Gba);
        assert_eq!(game.title, "Patina Verified");
        assert_eq!(game.match_kind, MatchKind::Hash);
        assert_eq!(game.folder, "gba/gba");
        assert_eq!(game.source_key, "gba/gba/Patina Test (World).gba");
        assert_eq!(game.executable.as_deref(), Some("Patina Test (World).gba"));
        let paths: Vec<&str> = game.files.iter().map(|file| file.path.as_str()).collect();
        assert_eq!(
            paths,
            ["Patina Test (World).gba", "Patina Test (World).sav"]
        );

        let unverified = discover(root.path(), &DatIndex::default());
        assert_eq!(unverified.games[0].match_kind, MatchKind::Title);
        assert_eq!(unverified.games[0].title, "Patina Test");
    }

    #[cfg(unix)]
    #[test]
    fn links_are_never_listed() {
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        write(&outside.path().join("secret.txt"), b"private");
        write(&root.path().join("pc/native/Linked/game.exe"), b"MZ");
        std::os::unix::fs::symlink(
            outside.path().join("secret.txt"),
            root.path().join("pc/native/Linked/secret.txt"),
        )
        .unwrap();
        std::os::unix::fs::symlink(outside.path(), root.path().join("pc/native/Linked/dir"))
            .unwrap();

        let found = discover(root.path(), &DatIndex::default());
        let paths: Vec<&str> = found.games[0]
            .files
            .iter()
            .map(|file| file.path.as_str())
            .collect();
        assert_eq!(paths, ["game.exe"]);
    }

    #[test]
    fn finds_system_files_and_never_takes_them_for_games() {
        let root = tempfile::tempdir().unwrap();
        let bios_size = 4 * 1024 * 1024;
        write(
            &root.path().join("ps2/system/bios/scph-test.bin"),
            &vec![0_u8; bios_size],
        );
        write(
            &root.path().join("ps2/system/bios/scph-test.cue"),
            b"FILE \"scph-test.bin\" BINARY",
        );
        write(
            &root.path().join("gba/gba/Patina Test (World).gba"),
            &gba_rom(b"PATINATEST"),
        );

        let found = discover(root.path(), &DatIndex::default());
        let systems: Vec<_> = found
            .games
            .iter()
            .filter(|game| game.system_kind.is_some())
            .collect();
        assert_eq!(systems.len(), 1, "{:?}", found.games);
        let bios = systems[0];
        assert_eq!(bios.system_kind, Some(SystemFileKind::Ps2Bios));
        assert_eq!(bios.platform, Platform::Ps2);
        assert_eq!(bios.folder, "ps2/system/bios");
        assert_eq!(bios.files.len(), 2);
        let games: Vec<_> = found
            .games
            .iter()
            .filter(|game| game.system_kind.is_none())
            .collect();
        assert_eq!(games.len(), 1, "only the ROM is a game: {games:?}");
        assert_eq!(games[0].platform, Platform::Gba);
    }
}
