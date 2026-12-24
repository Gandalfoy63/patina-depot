//! Reads one item: its title, platform, version and ids, and whether that is
//! certain without asking anyone. Blocking.

use std::collections::HashMap;
use std::path::Path;

use patina_core::api::{DiskItemKind, ExecutableCandidate, ImportGuess, LeftAloneReason};
use patina_core::platform::Platform;
use patina_core::system::SystemFileKind;
use patina_importers::archive;
use patina_importers::console_title::{self, TitlePart};
use patina_importers::rom_folder::{clean_title, switch_title_id};
use serde::{Deserialize, Serialize};

use super::protected;
use super::scan::{Form, Found, GENERIC_FOLDERS, HELPER_FOLDERS};
use crate::imports;
use crate::library::discover::DatIndex;
use crate::library::executables;
use crate::release_name;

/// A disc image is hashed in the background, so it may be large.
const MAX_HASH_BYTES: u64 = 10 * 1024 * 1024 * 1024;
/// How much likelier than the next one a program must be to be the game's.
const CLEAR_LEAD: i32 = 25;
const LIKELY_SCORE: i32 = 60;

/// What the files say.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reading {
    pub guess: ImportGuess,
    pub kind: DiskItemKind,
    /// The console's id of this title.
    pub title_id: Option<String>,
    /// The id of the game an update or DLC is for; the game's own id for a
    /// game.
    pub game_id: Option<String>,
    /// The game is exactly known: a title id or a DAT checksum.
    pub is_known: bool,
    /// Something keeps it from going in by itself, whatever its name.
    pub needs_look: bool,
    /// The file to start, relative to the game's folder.
    pub executable: Option<String>,
    pub left_alone: Option<LeftAloneReason>,
    /// A year in the name, and the app a PC game says it is: they tell two
    /// games of one name apart.
    #[serde(default)]
    pub year: Option<i32>,
    #[serde(default)]
    pub steam_app: Option<u32>,
    /// A PC game whose programs are not named like it: that a game of this
    /// name exists is then not enough to be certain.
    #[serde(default)]
    pub needs_proof: bool,
}

impl Reading {
    fn new(guess: ImportGuess) -> Self {
        Self {
            guess,
            kind: DiskItemKind::Game,
            title_id: None,
            game_id: None,
            is_known: false,
            needs_look: false,
            executable: None,
            left_alone: None,
            year: None,
            steam_app: None,
            needs_proof: false,
        }
    }
}

fn plain_guess(title: String, platform: Option<Platform>, format: Option<&str>) -> ImportGuess {
    ImportGuess {
        title,
        platform,
        format: format.map(str::to_owned),
        version: None,
        is_verified: false,
        system_kind: None,
    }
}

/// One line, without trademark signs.
fn plain_title(title: &str) -> String {
    title
        .replace(['\u{2122}', '\u{ae}', '\u{a9}'], "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Whether something is left of a name once its tags are gone.
fn is_title(title: &str) -> bool {
    title.chars().any(char::is_alphanumeric) && !title.starts_with(['[', '(', '{'])
}

/// The texts of a PlayStation 3 title's `PARAM.SFO`.
pub fn ps3_texts(folder: &Path) -> Option<HashMap<String, String>> {
    ["PS3_GAME/PARAM.SFO", "PARAM.SFO"]
        .iter()
        .find_map(|path| console_title::param_sfo(&folder.join(path)))
}

/// Reads `found` on the disk at `root`.
pub fn read(root: &Path, found: &Found, dats: &DatIndex) -> Reading {
    let path = root.join(&found.path);
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut reading = match found.form {
        Form::PcFolder => read_pc_folder(&path, &name, found),
        Form::PcFile => read_pc_file(&name),
        Form::Ps3Folder => read_ps3(&path, &name, found),
        Form::WiiUFolder => read_wii_u(&path, &name, found),
        Form::Xbox360Folder => {
            let named = release_name::read(&name);
            let mut reading = Reading::new(plain_guess(
                named.title,
                Some(Platform::Xbox360),
                Some("xex"),
            ));
            reading.executable = file_named(found, "default.xex");
            reading
        }
        Form::SwitchFile => read_switch(&path, &name),
        Form::Rom { platform } => read_rom(&path, &name, platform, found, dats),
        Form::Package => read_package(&path, &name),
        Form::Archive => read_archive(&path, &name),
        Form::Firmware => {
            let mut reading = Reading::new(plain_guess(name.clone(), Some(Platform::Switch), None));
            reading.kind = DiskItemKind::System;
            reading.guess.system_kind = Some(SystemFileKind::SwitchFirmware);
            reading
        }
        Form::None => Reading::new(plain_guess(name.clone(), None, None)),
    };
    reading.needs_look |= found.needs_look;
    reading.left_alone = found.left_alone.or(reading.left_alone);
    reading.year = crate::metadata::names::year_in_brackets(&name);
    reading
}

/// The number in a `steam_appid.txt`, which most Steam games ship with.
fn steam_app(folder: &Path, found: &Found) -> Option<u32> {
    let file = found
        .files
        .iter()
        .find(|file| file.size < 32 && file.to.to_lowercase().ends_with("steam_appid.txt"))?;
    let text = std::fs::read_to_string(folder.join(&file.to)).ok()?;
    text.trim().parse().ok()
}

fn file_named(found: &Found, name: &str) -> Option<String> {
    found
        .files
        .iter()
        .find(|file| file.to.eq_ignore_ascii_case(name))
        .map(|file| file.to.clone())
}

fn read_pc_folder(path: &Path, name: &str, found: &Found) -> Reading {
    let mut reading = Reading::new(imports::guess(path, name, true));
    // A folder with programs is a PC game, whatever else is in it.
    reading.guess.platform = Some(Platform::Pc);
    reading.guess.format = Some("native".to_owned());
    reading.guess.system_kind = None;
    let files: Vec<_> = found
        .files
        .iter()
        .map(|file| crate::library::discover::FoundFile {
            path: file.to.clone(),
            size_bytes: file.size,
            modified_at: file.changed_at,
        })
        .collect();
    let ranked = executables::rank(&files, &reading.guess.title);
    // Only installers: this is not the game, but what installs it.
    reading.needs_look = !ranked.iter().any(|one| one.score >= LIKELY_SCORE);
    reading.executable = clear_program(&ranked);
    reading.steam_app = steam_app(path, found);
    let names: Vec<&str> = found.files.iter().map(|file| file.to.as_str()).collect();
    reading.needs_proof = !has_program_named(&names, &reading.guess.title);
    reading.needs_look |= holds_personal_files(&names) || holds_another_game(&ranked);
    reading
}

/// Films anywhere a game would not have them, and documents or photos at the
/// top of the folder.
fn holds_personal_files(names: &[&str]) -> bool {
    names.iter().any(|path| {
        let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
        let is_film = crate::release_name::is_video(Path::new(name))
            && (folder.is_empty() || protected::extension_of(name).as_deref() == Some("mkv"));
        is_film || (folder.is_empty() && protected::is_personal_file(name))
    })
}

/// A likely program in a folder of its own, beside another one elsewhere.
fn holds_another_game(ranked: &[ExecutableCandidate]) -> bool {
    let folder_of = |candidate: &ExecutableCandidate| {
        let (folder, _) = candidate.path.rsplit_once('/').unwrap_or(("", ""));
        folder.to_lowercase()
    };
    let likely: Vec<String> = ranked
        .iter()
        .filter(|candidate| candidate.score >= LIKELY_SCORE)
        .map(folder_of)
        .collect();
    likely.iter().any(|folder| {
        let parts: Vec<&str> = folder.split('/').collect();
        let is_own = !folder.is_empty()
            && !parts.iter().any(|part| HELPER_FOLDERS.contains(part))
            && parts
                .last()
                .is_some_and(|last| !GENERIC_FOLDERS.contains(last));
        let is_inside =
            |other: &String| other == folder || other.starts_with(&format!("{folder}/"));
        is_own && likely.iter().any(|other| !is_inside(other))
    })
}

/// Names of programs that say nothing about the game.
const PLAIN_PROGRAMS: &[&str] = &[
    "game", "launcher", "launch", "start", "play", "main", "client", "app", "run", "setup",
    "install", "viewer", "player", "server", "editor",
];
/// What builds add to a program's name.
const BUILD_WORDS: &[&str] = &[
    "win64", "win32", "windows", "shipping", "x64", "x86", "dx11", "dx12", "vulkan", "linux",
];

/// Whether one of these programs is named like the game: `quest.exe`,
/// `PatinaQuest-Win64-Shipping.exe` or `pq2.exe` for Patina Quest 2.
fn has_program_named(paths: &[&str], title: &str) -> bool {
    let words_of = |text: &str| -> Vec<String> {
        text.to_lowercase()
            .split(|character: char| !character.is_alphanumeric())
            .filter(|word| !word.is_empty())
            .map(str::to_owned)
            .collect()
    };
    let title_words = words_of(title);
    let whole_title = title_words.concat();
    let initials: String = title_words
        .iter()
        .filter_map(|word| {
            let is_number = word.chars().all(|character| character.is_ascii_digit());
            Some(if is_number {
                word.clone()
            } else {
                word.chars().next()?.to_string()
            })
        })
        .collect();
    paths
        .iter()
        .filter_map(|path| {
            let name = path.rsplit('/').next()?;
            let (stem, extension) = name.rsplit_once('.')?;
            ["exe", "x86_64"]
                .contains(&extension.to_lowercase().as_str())
                .then_some(stem)
        })
        .any(|stem| {
            let words: Vec<String> = words_of(stem)
                .into_iter()
                .filter(|word| !BUILD_WORDS.contains(&word.as_str()))
                .filter(|word| !PLAIN_PROGRAMS.contains(&word.as_str()))
                .collect();
            let whole = words.concat();
            let count = |text: &str| text.chars().count();
            (count(&whole) >= 4 && whole_title.contains(&whole))
                || (count(&whole_title) >= 3 && whole.contains(&whole_title))
                || (count(&whole) >= 3 && whole == initials)
                || words
                    .iter()
                    .any(|word| count(word) >= 3 && word != "the" && title_words.contains(word))
        })
}

/// The game's program, when it is clearly one of them. The owner chooses
/// otherwise, in the library.
pub fn clear_program(ranked: &[ExecutableCandidate]) -> Option<String> {
    let likely: Vec<_> = ranked
        .iter()
        .filter(|candidate| candidate.score >= LIKELY_SCORE)
        .collect();
    match likely.as_slice() {
        [only] => Some(only.path.clone()),
        [first, second, ..] if first.score >= second.score + CLEAR_LEAD => Some(first.path.clone()),
        _ => None,
    }
}

/// `Quest Setup 1` installs `Quest`.
fn installed_title(title: &str) -> String {
    let words: Vec<&str> = title.split_whitespace().collect();
    let is_installer =
        |word: &&str| ["setup", "install", "installer"].contains(&word.to_lowercase().as_str());
    match words.iter().rposition(is_installer) {
        Some(place)
            if place > 0
                && words[place + 1..]
                    .iter()
                    .all(|word| word.chars().all(|c| c.is_ascii_digit())) =>
        {
            words[..place].join(" ")
        }
        _ => title.to_owned(),
    }
}

fn read_pc_file(name: &str) -> Reading {
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    let named = release_name::read(stem);
    let title = installed_title(&named.title);
    let mut guess = plain_guess(title, Some(Platform::Pc), Some("native"));
    guess.version = named.version;
    let mut reading = Reading::new(guess);
    // A lone program is an installer more often than a game.
    reading.needs_look = true;
    reading.executable = Some(name.to_owned());
    reading
}

fn read_ps3(path: &Path, name: &str, found: &Found) -> Reading {
    let texts = ps3_texts(path).unwrap_or_default();
    let named = release_name::read(name);
    let title = texts.get("TITLE").map(|title| plain_title(title));
    let title = title.filter(|title| is_title(title));
    let title_id = texts
        .get("TITLE_ID")
        .filter(|id| id.len() == 9 && id.bytes().all(|byte| byte.is_ascii_alphanumeric()))
        .cloned();
    let executable = file_named(found, "PS3_GAME/USRDIR/EBOOT.BIN")
        .or_else(|| file_named(found, "USRDIR/EBOOT.BIN"));
    let mut reading = Reading::new(plain_guess(
        title.clone().unwrap_or(named.title),
        Some(Platform::Ps3),
        Some("folder"),
    ));
    reading.is_known = title.is_some() && title_id.is_some() && executable.is_some();
    reading.game_id = title_id.clone();
    reading.title_id = title_id;
    // Installed data of a game that is somewhere else, or a copy cut short.
    if texts.get("CATEGORY").map(String::as_str) == Some("GD") {
        reading.left_alone = Some(LeftAloneReason::NotPlayable);
    } else if executable.is_none() {
        reading.left_alone = Some(LeftAloneReason::NotFinished);
    }
    reading.executable = executable;
    reading
}

fn read_wii_u(path: &Path, name: &str, found: &Found) -> Reading {
    let title = console_title::wii_u_title(&path.join("meta/meta.xml"));
    let part = title.as_ref().and_then(console_title::WiiUTitle::part);
    let named = release_name::read(name).title;
    let known = title.as_ref().and_then(|title| title.name.clone());
    let known = known.map(|name| plain_title(&name));
    let mut reading = Reading::new(plain_guess(
        known.clone().unwrap_or(named),
        Some(Platform::WiiU),
        Some("rpx"),
    ));
    reading.kind = kind_of(part);
    reading.executable = found
        .files
        .iter()
        .map(|file| &file.to)
        .find(|file| {
            let lower = file.to_lowercase();
            lower.starts_with("code/") && lower.ends_with(".rpx")
        })
        .cloned();
    let is_game = part == Some(TitlePart::Game);
    if is_game && reading.executable.is_none() {
        reading.left_alone = Some(LeftAloneReason::NotFinished);
    }
    reading.is_known = known.is_some() && part.is_some();
    if let Some(title) = title {
        if !is_game {
            reading.guess.version = title.version.clone();
        }
        reading.game_id = part.map(|_| title.game_id());
        reading.title_id = Some(title.title_id);
    }
    reading
}

fn kind_of(part: Option<TitlePart>) -> DiskItemKind {
    match part {
        Some(TitlePart::Update) => DiskItemKind::Update,
        Some(TitlePart::Dlc) => DiskItemKind::Dlc,
        _ => DiskItemKind::Game,
    }
}

fn read_switch(path: &Path, name: &str) -> Reading {
    let extension = protected::extension_of(name).unwrap_or_default();
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    let named = release_name::read(stem);
    let header = console_title::switch_file(path);
    let in_name = switch_title_id(path);
    let in_file = header.as_ref().and_then(|header| header.title_id.clone());
    // DLC packages carry the game's own ticket at times: only a name and a
    // ticket about two different games disagree.
    let game_of = |id: &str| console_title::switch_title(id).map(|(_, game)| game);
    let is_disputed = match (&in_name, &in_file) {
        (Some(name), Some(file)) => game_of(name) != game_of(file),
        _ => false,
    };
    let title_id = in_name.or(in_file);
    let known = title_id.as_deref().and_then(console_title::switch_title);
    let title = plain_title(&named.title);
    let mut reading = Reading::new(plain_guess(
        title.clone(),
        Some(Platform::Switch),
        Some(&extension),
    ));
    reading.kind = kind_of(known.as_ref().map(|(part, _)| *part));
    // `[v0]` is what every first release is called.
    reading.guess.version = named.version.filter(|version| version != "0");
    reading.is_known = known.is_some() && is_title(&title) && !is_disputed;
    reading.needs_look = is_disputed;
    reading.title_id = title_id;
    reading.game_id = known.map(|(_, game)| game);
    reading.executable = Some(name.to_owned());
    // Cut short, or not what its name says.
    if !header.is_some_and(|header| header.is_whole) {
        reading.left_alone = Some(LeftAloneReason::NotFinished);
    }
    reading
}

fn read_rom(
    path: &Path,
    name: &str,
    platform: Option<Platform>,
    found: &Found,
    dats: &DatIndex,
) -> Reading {
    let extension = protected::extension_of(name).unwrap_or_default();
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    let named = release_name::read(stem);
    let mut guess = plain_guess(named.title, platform, Some(&extension));
    guess.version = named.version;
    if platform.is_some() && !dats.is_empty() && found.size <= MAX_HASH_BYTES {
        // A cue sheet is rarely in a DAT as it is: its first track is.
        let tracks = found
            .files
            .iter()
            .filter(|file| extension == "cue" && file.to.to_lowercase().ends_with(".bin"))
            .take(1)
            .map(|file| path.with_file_name(&file.to));
        let verified = std::iter::once(path.to_owned())
            .chain(tracks)
            .find_map(|file| dats.find(&file));
        if let Some(name) = verified {
            guess.title = clean_title(&name);
            guess.is_verified = true;
        }
    }
    let mut reading = Reading::new(guess);
    reading.is_known = reading.guess.is_verified;
    reading.executable = Some(name.to_owned());
    reading
}

fn read_package(path: &Path, name: &str) -> Reading {
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    let named = release_name::read(stem);
    let package = console_title::playstation_package(path);
    let platform = package.as_ref().map(|(platform, _)| *platform);
    let mut guess = plain_guess(named.title, platform, Some("pkg"));
    guess.version = named.version;
    let mut reading = Reading::new(guess);
    let title_id = package
        .as_ref()
        .and_then(|(_, id)| console_title::title_of_content(id));
    // A disc game's id on a package is its update or DLC.
    if title_id.is_some_and(|id| id.starts_with("BL") || id.starts_with("BC")) {
        reading.kind = DiskItemKind::Update;
        reading.is_known = true;
    }
    reading.title_id = title_id.map(str::to_owned);
    reading.game_id = reading.title_id.clone();
    reading.executable = Some(name.to_owned());
    if package.is_none() {
        reading.needs_look = true;
    }
    reading
}

fn read_archive(path: &Path, name: &str) -> Reading {
    let names = archive::entry_names(path);
    let is_backup = names.iter().any(|entry| {
        entry.iter().any(|part| {
            let part = part.to_string_lossy();
            protected::is_backup_file(&part) || protected::is_key_file(&part)
        })
    });
    let guess = imports::guess(path, name, false);
    let mut reading = Reading::new(guess);
    if is_backup {
        reading.left_alone = Some(LeftAloneReason::ConsoleBackup);
    } else if names.is_empty() {
        reading.left_alone = Some(LeftAloneReason::NotFinished);
    }
    // Inside, a file's extension is all there is.
    reading.needs_look = reading.guess.system_kind.is_some();
    if reading.guess.platform == Some(Platform::Pc) {
        let inside = names_inside(&names);
        let inside: Vec<&str> = inside.iter().map(String::as_str).collect();
        reading.needs_proof = !has_program_named(&inside, &reading.guess.title);
        reading.needs_look |= holds_personal_files(&inside);
    }
    if reading.guess.system_kind.is_some() {
        reading.kind = DiskItemKind::System;
    }
    reading
}

/// The names in an archive without the folders that wrap all of them.
fn names_inside(names: &[std::path::PathBuf]) -> Vec<String> {
    let mut paths: Vec<Vec<String>> = names
        .iter()
        .map(|name| {
            name.iter()
                .map(|part| part.to_string_lossy().into_owned())
                .collect()
        })
        .collect();
    loop {
        let first = paths.iter().find_map(|parts| parts.first().cloned());
        let is_wrapped = first.is_some_and(|first| {
            paths.iter().any(|parts| parts.len() > 1)
                && paths.iter().all(|parts| parts.first() == Some(&first))
        });
        if !is_wrapped {
            break;
        }
        for parts in &mut paths {
            parts.remove(0);
        }
        // The wrapping folder itself can be an entry.
        paths.retain(|parts| !parts.is_empty());
    }
    paths.into_iter().map(|parts| parts.join("/")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_tells_whose_folder_it_is() {
        for (program, title) in [
            ("quest.exe", "Patina Quest"),
            ("bin/x64/PatinaQuest-Win64-Shipping.exe", "Patina Quest"),
            ("pq2.exe", "Patina Quest 2"),
            ("witcher3.exe", "The Witcher 3: Wild Hunt"),
            ("quest_launcher.exe", "Patina Quest"),
        ] {
            assert!(has_program_named(&[program], title), "{program}");
        }
        for program in ["viewer.exe", "game.exe", "the.exe", "data/quest.pak"] {
            assert!(!has_program_named(&[program], "Patina Quest"), "{program}");
        }
    }

    #[test]
    fn a_wrapping_folder_does_not_hide_what_is_inside() {
        let names: Vec<std::path::PathBuf> = ["Quest/", "Quest/quest.exe", "Quest/data/a.pak"]
            .iter()
            .map(Into::into)
            .collect();
        assert_eq!(names_inside(&names), ["quest.exe", "data/a.pak"]);
    }

    #[test]
    fn an_installer_is_named_after_what_it_installs() {
        for (name, title) in [
            ("Patina Quest Setup 1", "Patina Quest"),
            ("Patina Quest installer", "Patina Quest"),
            ("Setup", "Setup"),
            ("Setup Simulator", "Setup Simulator"),
            ("The Install of Doom", "The Install of Doom"),
        ] {
            assert_eq!(installed_title(name), title);
        }
    }
}
