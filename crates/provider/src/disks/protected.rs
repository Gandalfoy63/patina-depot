//! What the disk import never touches, told by names alone: console backups,
//! memory cards, keys, saves, unfinished files, films and music.

use patina_core::api::LeftAloneReason;

/// Files of a raw console backup, in lowercase.
const BACKUP_FILES: &[&str] = &[
    "boot0",
    "boot1",
    "boot0.bin",
    "boot1.bin",
    "rawnand",
    "prodinfo",
    "prodinfo.bin",
    "prodinfo.dec",
    "prodinfof",
    "prodinfof.bin",
    "tsec_keys.bin",
    "otp.bin",
    "seeprom.bin",
    "slc.bin",
    "slccmpt.bin",
    "mlc.bin",
    "boot9.bin",
    "boot11.bin",
    "movable.sed",
    "essential.exefs",
    "eid_root_key",
    "eid_root_key.bin",
    "nand.bin",
];
const BACKUP_FILE_STARTS: &[&str] = &["rawnand.bin", "sysnand", "emunand", "fuse_cached"];
/// Two of these make a folder the root of a Switch memory card.
const CARD_MARKERS: &[&str] = &[
    "nintendo",
    "atmosphere",
    "bootloader",
    "emummc",
    "hbmenu.nro",
    "hekate_ipl.ini",
    "exosphere.ini",
    "payload.bin",
    "boot.dat",
];
/// What the console and its homebrew keep on a memory card.
const CARD_FOLDERS: &[&str] = &[
    "nintendo",
    "atmosphere",
    "bootloader",
    "emummc",
    "switch",
    "config",
    "jksv",
    "emuiibo",
    "lakka",
    "retroarch",
    "sept",
    "themes",
    "backup",
    "warmboot_mariko",
    "argon",
    "pegascape",
    "mods",
    "tinfoil",
    "sxos",
    "ultrahand",
];
const SAVE_FOLDERS: &[&str] = &[
    "save",
    "saves",
    "savedata",
    "save data",
    "savegame",
    "savegames",
    "saved games",
    "savestates",
    "states",
    "jksv",
    "checkpoint",
    "memcard",
    "memcards",
    "memory cards",
];
const SAVE_EXTENSIONS: &[&str] = &[
    "sav", "srm", "sa1", "eep", "fla", "mcr", "mcd", "ps2", "dsv", "state", "psv",
];
const PARTIAL_EXTENSIONS: &[&str] = &[
    "part",
    "partial",
    "!qb",
    "!ut",
    "crdownload",
    "download",
    "aria2",
    "tmp",
    "filepart",
    "opdownload",
];
const DOCUMENT_EXTENSIONS: &[&str] = &[
    "pdf", "doc", "docx", "odt", "rtf", "xls", "xlsx", "ods", "ppt", "pptx", "odp",
];
const PHOTO_EXTENSIONS: &[&str] = &[
    "jpg", "jpeg", "heic", "heif", "cr2", "cr3", "nef", "arw", "dng",
];
/// In the names of the documents and pictures games ship with.
const GAME_PAPERS: &[&str] = &[
    "manual",
    "readme",
    "read me",
    "guide",
    "license",
    "licence",
    "eula",
    "notes",
    "credits",
    "controls",
    "keyboard",
    "map",
    "artbook",
    "poster",
    "cover",
    "folder",
    "box",
    "background",
    "banner",
    "splash",
    "icon",
    "logo",
    "screenshot",
    "wallpaper",
];
const AUDIO_EXTENSIONS: &[&str] = &["mp3", "flac", "m4a", "ogg", "wma", "opus"];
/// Emulators and tools, as their program is named.
const PROGRAMS: &[&str] = &[
    "eden",
    "citron",
    "cemu",
    "citra",
    "yuzu",
    "suyu",
    "sudachi",
    "ryujinx",
    "ryubing",
    "azahar",
    "lime3ds",
    "dolphin",
    "rpcs3",
    "pcsx2",
    "ppsspp",
    "duckstation",
    "retroarch",
    "xenia",
    "shadps4",
    "melonds",
    "desmume",
    "mgba",
    "epsxe",
    "project64",
    "snes9x",
    "hactool",
    "tegrarcmgui",
    "nsusbloader",
    "usbhelper",
    "wiiuusbhelper",
    "wiiuhelper",
    "uwizard",
    "jnustool",
    "nusspli",
    "multiman",
    "qbittorrent",
];
/// Shorter names must be the whole name: a game can begin with one.
const MIN_PROGRAM_START: usize = 6;

fn has(list: &[&str], name: &str) -> bool {
    list.contains(&name.to_lowercase().as_str())
}

pub fn extension_of(name: &str) -> Option<String> {
    let (stem, extension) = name.rsplit_once('.')?;
    (!stem.is_empty()).then(|| extension.to_lowercase())
}

/// Folders of the system, its bins and thumbnails, and hidden ones.
pub fn is_hidden(name: &str) -> bool {
    name.starts_with('.')
        || has(
            &[
                "$recycle.bin",
                "system volume information",
                "@eadir",
                "#recycle",
                "#snapshot",
                "@recycle",
                "lost+found",
                "node_modules",
            ],
            name,
        )
}

pub fn is_backup_file(name: &str) -> bool {
    let lower = name.to_lowercase();
    BACKUP_FILES.contains(&lower.as_str())
        || BACKUP_FILE_STARTS
            .iter()
            .any(|start| lower.starts_with(start))
}

/// `prod.keys` and the like: never read, shown only as left alone.
pub fn is_key_file(name: &str) -> bool {
    extension_of(name).as_deref() == Some("keys")
}

pub fn is_save_folder(name: &str) -> bool {
    has(SAVE_FOLDERS, name)
}

pub fn is_save_file(name: &str) -> bool {
    extension_of(name).is_some_and(|extension| SAVE_EXTENSIONS.contains(&extension.as_str()))
}

pub fn is_partial_file(name: &str) -> bool {
    extension_of(name).is_some_and(|extension| PARTIAL_EXTENSIONS.contains(&extension.as_str()))
}

pub fn is_media_file(name: &str) -> bool {
    crate::release_name::is_video(std::path::Path::new(name))
        || extension_of(name)
            .is_some_and(|extension| AUDIO_EXTENSIONS.contains(&extension.as_str()))
}

/// A document or a photo that a game would not ship with, by its name.
pub fn is_personal_file(name: &str) -> bool {
    let is_paper = extension_of(name).is_some_and(|extension| {
        DOCUMENT_EXTENSIONS.contains(&extension.as_str())
            || PHOTO_EXTENSIONS.contains(&extension.as_str())
    });
    let lower = name.to_lowercase();
    is_paper && !GAME_PAPERS.iter().any(|word| lower.contains(word))
}

/// Whether these names are the root of a Switch memory card.
pub fn is_memory_card<'names>(names: impl Iterator<Item = &'names str>) -> bool {
    names.filter(|name| has(CARD_MARKERS, name)).count() >= 2
}

pub fn is_card_folder(name: &str) -> bool {
    has(CARD_FOLDERS, name)
}

/// A folder that is never entered, wherever it is.
pub fn is_console_folder(name: &str) -> bool {
    has(&["emummc", "jksv", "atmosphere"], name) || is_save_folder(name)
}

/// An emulator or a tool rather than a game, by its program's name.
pub fn is_program(name: &str) -> bool {
    let plain: String = name
        .strip_suffix(".exe")
        .or_else(|| name.strip_suffix(".EXE"))
        .unwrap_or(name)
        .chars()
        .filter(|character| character.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect();
    PROGRAMS.iter().any(|program| {
        plain == *program || (program.len() >= MIN_PROGRAM_START && plain.starts_with(program))
    })
}

/// For the quick look before a disk is added.
pub fn folder_reason(name: &str) -> Option<LeftAloneReason> {
    (is_console_folder(name) || has(&["nintendo", "bootloader"], name))
        .then_some(LeftAloneReason::ConsoleBackup)
}

/// For the quick look before a disk is added.
pub fn file_reason(name: &str) -> Option<LeftAloneReason> {
    if is_backup_file(name) || is_key_file(name) {
        Some(LeftAloneReason::ConsoleBackup)
    } else if is_partial_file(name) {
        Some(LeftAloneReason::NotFinished)
    } else if is_media_file(name) {
        Some(LeftAloneReason::Media)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_backups_keys_saves_and_programs() {
        for name in ["BOOT0", "rawnand.bin.03", "PRODINFO", "boot1.BIN"] {
            assert!(is_backup_file(name), "{name}");
        }
        assert!(!is_backup_file("Boots of Patina.nsp"));
        assert!(is_key_file("prod.keys"));
        assert!(is_save_folder("Saves") && is_save_file("Patina.sav"));
        assert!(is_partial_file("game.nsp.!qB") && is_partial_file("game.iso.part"));
        for name in [
            "Cemu.exe",
            "RPCS3",
            "WiiU USB Helper",
            "duckstation-qt-x64.exe",
        ] {
            assert!(is_program(name), "{name}");
        }
        for name in ["Eden Quest.exe", "Citra of the Seas"] {
            assert!(!is_program(name), "{name}");
        }
        let card = ["Nintendo", "atmosphere", "NSP"];
        assert!(is_memory_card(card.into_iter()));
        assert!(!is_memory_card(["Nintendo", "Sony"].into_iter()));
    }
}
