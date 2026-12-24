//! Whole disks, made up: what is taken, what is left alone, and what is left
//! of the files when a move stops anywhere.

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use axum::http::{Method, StatusCode};
use patina_core::api::{
    AccessMode, ApiErrorCode, DiskActivity, DiskAnswersResult, DiskItemKind, DiskItems,
    DiskMoveState, DiskMoves, DiskProblem, FolderListing, ImportDisks, LeftAloneReason,
};
use patina_core::platform::Platform;
use serde_json::json;

use super::mover::{self, MoveError, MovePlan};
use super::scan::{Form, Found, ItemFile, LeftOut, ScanProgress, Walked, walk};
use super::store::{self, Status};
use super::{files, importer, survey};
use crate::api_tests::{Depot, admin_request, body, error_code, json_request};
use crate::config::ImportConfig;

const API: &str = "/api/v1/admin";

fn put(root: &Path, path: &str, bytes: &[u8]) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
}

/// A whole Switch package holding one small file named after its ticket.
fn switch_package(title_id: &str, content: &[u8]) -> Vec<u8> {
    let name = format!("{}0000000000000000.tik\0", title_id.to_lowercase());
    let mut bytes = b"PFS0".to_vec();
    bytes.extend(1_u32.to_le_bytes());
    bytes.extend(u32::try_from(name.len()).unwrap().to_le_bytes());
    bytes.extend([0; 4]);
    bytes.extend(0_u64.to_le_bytes());
    bytes.extend((content.len() as u64).to_le_bytes());
    bytes.extend([0; 8]);
    bytes.extend(name.as_bytes());
    bytes.extend(content);
    bytes
}

fn param_sfo(entries: &[(&str, &str)]) -> Vec<u8> {
    let (mut index, mut keys, mut values) = (Vec::new(), Vec::new(), Vec::new());
    for (key, value) in entries {
        let length = u32::try_from(value.len() + 1).unwrap();
        index.extend(u16::try_from(keys.len()).unwrap().to_le_bytes());
        index.extend(0x0204_u16.to_le_bytes());
        index.extend(length.to_le_bytes());
        index.extend(length.to_le_bytes());
        index.extend(u32::try_from(values.len()).unwrap().to_le_bytes());
        keys.extend(key.as_bytes());
        keys.push(0);
        values.extend(value.as_bytes());
        values.push(0);
    }
    let keys_at = 20 + u32::try_from(index.len()).unwrap();
    let values_at = keys_at + u32::try_from(keys.len()).unwrap();
    let mut bytes = b"\0PSF".to_vec();
    bytes.extend(0x0101_u32.to_le_bytes());
    bytes.extend(keys_at.to_le_bytes());
    bytes.extend(values_at.to_le_bytes());
    bytes.extend(u32::try_from(entries.len()).unwrap().to_le_bytes());
    bytes.extend(index);
    bytes.extend(keys);
    bytes.extend(values);
    bytes
}

fn put_ps3(root: &Path, folder: &str, title: &str, id: &str) {
    let sfo = param_sfo(&[
        ("CATEGORY", "DG"),
        ("CONTENT_ID", "UP0000-NPUB00001_00-0000000000000001"),
        ("TITLE", title),
        ("TITLE_ID", id),
    ]);
    put(root, &format!("{folder}/PS3_GAME/PARAM.SFO"), &sfo);
    put(root, &format!("{folder}/PS3_GAME/USRDIR/EBOOT.BIN"), b"SCE");
}

fn put_wii_u(root: &Path, folder: &str, title: &str, id: &str, version: &str) {
    let meta = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?><menu><title_id type=\"hexBinary\" length=\"8\">{id}</title_id>\
         <title_version type=\"unsignedInt\" length=\"4\">{version}</title_version>\
         <longname_en type=\"string\" length=\"512\">{title}</longname_en></menu>"
    );
    put(root, &format!("{folder}/meta/meta.xml"), meta.as_bytes());
    put(root, &format!("{folder}/code/game.rpx"), b"ELF");
    put(root, &format!("{folder}/content/data.pack"), b"data");
}

fn look(root: &Path) -> Walked {
    walk(root, &LeftOut::default(), &ScanProgress::default()).unwrap()
}

fn item<'walked>(walked: &'walked Walked, path: &str) -> &'walked Found {
    walked
        .items
        .iter()
        .find(|item| item.path == path)
        .unwrap_or_else(|| {
            let paths: Vec<_> = walked.items.iter().map(|item| &item.path).collect();
            panic!("no item {path} in {paths:?}")
        })
}

const BASE_ID: &str = "0100ABCD12340000";
const UPDATE_ID: &str = "0100ABCD12340800";
const DLC_ID: &str = "0100ABCD12341001";

#[test]
fn a_memory_card_keeps_its_own_and_gives_its_games() {
    let disk = tempfile::tempdir().unwrap();
    let root = disk.path();
    for path in [
        "Card/Nintendo/Contents/registered/00.nca",
        "Card/atmosphere/package3",
        "Card/bootloader/hekate_ipl.ini",
        "Card/switch/tool.nro",
        "Card/JKSV/Quest/save.dat",
        "Card/config/a.ini",
        "Card/emuiibo/a.bin",
        "Card/NSP/list.txt",
        "Card/NSP/quest.torrent",
        "Backups/Sam/BOOT0",
        "Backups/Sam/rawnand.bin.00",
        "Backups/Sam/Game.nsp",
        "keys/prod.keys",
    ] {
        put(root, path, b"x");
    }
    let game = format!("Patina Quest [{BASE_ID}][v0].nsp");
    put(
        root,
        &format!("Card/NSP/{game}"),
        &switch_package(BASE_ID, b"1"),
    );
    let walked = look(root);
    let taken: Vec<_> = walked
        .items
        .iter()
        .filter(|item| item.left_alone.is_none())
        .map(|item| item.path.as_str())
        .collect();
    assert_eq!(taken, [format!("Card/NSP/{game}")]);
    for path in [
        "Card/Nintendo",
        "Card/atmosphere",
        "Card/JKSV",
        "Card/switch",
        "Backups/Sam",
        "keys/prod.keys",
    ] {
        let left = item(&walked, path);
        assert_eq!(
            left.left_alone,
            Some(LeftAloneReason::ConsoleBackup),
            "{path}"
        );
        assert!(left.files.is_empty());
    }
    assert!(
        !walked
            .items
            .iter()
            .any(|item| item.path.contains("torrent"))
    );
}

#[test]
fn a_title_is_one_item_whatever_it_holds() {
    let disk = tempfile::tempdir().unwrap();
    let root = disk.path();
    put_ps3(root, "Game/Patina Racer", "Patina Racer", "BLES01234");
    put_wii_u(
        root,
        "DATA/Patina World",
        "Patina World",
        "0005000010101010",
        "0",
    );
    put(root, "Converter/converter.exe", b"MZ");
    for library in ["a.dll", "b.dll", "Data/readme.txt"] {
        put(root, &format!("Converter/{library}"), b"x");
    }
    put(root, "Cemu/Cemu.exe", b"MZ");
    put(root, "PC/Patina Quest/bin/x64/quest.exe", b"MZ");
    put(root, "PC/Patina Quest/data.pak", b"x");
    put(root, "PC/Patina Quest/_CommonRedist/vcredist.exe", b"MZ");
    put(root, "PC/Patina Sky/sky.exe", b"MZ");
    put(
        root,
        "Roms/ps1/Discs.m3u",
        b"Discs (Disc 1).cue\nDiscs (Disc 2).cue\n",
    );
    for disc in ["Discs (Disc 1)", "Discs (Disc 2)"] {
        let sheet = format!("FILE \"{disc}.bin\" BINARY\n  TRACK 01 MODE2/2352\n");
        put(root, &format!("Roms/ps1/{disc}.cue"), sheet.as_bytes());
        put(root, &format!("Roms/ps1/{disc}.bin"), b"x");
    }
    put(root, "Split/Game.nsp/00", b"x");
    put(root, "Split/Game.nsp/01", b"x");
    put(root, "Films/film.mkv", b"x");
    put(root, "Loading/game.iso.part", b"x");
    put(root, "Encrypted/title.tmd", b"x");
    put(root, "Encrypted/00000000.app", b"x");

    let walked = look(root);
    assert_eq!(item(&walked, "Game/Patina Racer").form, Form::Ps3Folder);
    assert_eq!(item(&walked, "DATA/Patina World").form, Form::WiiUFolder);
    let quest = item(&walked, "PC/Patina Quest");
    assert_eq!((quest.form, quest.files.len()), (Form::PcFolder, 3));
    assert_eq!(item(&walked, "PC/Patina Sky").form, Form::PcFolder);
    let discs = item(&walked, "Roms/ps1/Discs (Disc 1).cue");
    assert_eq!(discs.files.len(), 5);
    for (path, reason) in [
        ("Cemu", LeftAloneReason::Program),
        ("Split/Game.nsp/00", LeftAloneReason::InParts),
        ("Films", LeftAloneReason::Media),
        ("Loading/game.iso.part", LeftAloneReason::NotFinished),
        ("Encrypted", LeftAloneReason::NotPlayable),
    ] {
        assert_eq!(item(&walked, path).left_alone, Some(reason), "{path}");
    }
    assert_eq!(walked.items.len(), 11);
}

#[cfg(unix)]
#[test]
fn a_tool_beside_console_titles_does_not_hide_them() {
    let disk = tempfile::tempdir().unwrap();
    let root = disk.path();
    put(root, "wii u/WiiU USB Helper.exe", b"MZ");
    put(root, "wii u/zlib.dll", b"MZ");
    put_wii_u(root, "wii u/DATA/Kart", "Kart", "000500001010EC00", "0");
    put(root, "Cemu/Cemu.exe", b"MZ");
    put_wii_u(
        root,
        "Cemu/mlc01/usr/title/00050000/1010ed00",
        "Kart",
        "000500001010ED00",
        "0",
    );
    let walked = look(root);
    let tool = item(&walked, "wii u/WiiU USB Helper.exe");
    assert_eq!(tool.left_alone, Some(LeftAloneReason::Program));
    let title = item(&walked, "wii u/DATA/Kart");
    assert_eq!((title.form, title.left_alone), (Form::WiiUFolder, None));
    let emulator = item(&walked, "Cemu");
    assert_eq!(emulator.left_alone, Some(LeftAloneReason::Program));
    assert_eq!(walked.items.len(), 3);
}

#[cfg(unix)]
#[test]
fn a_game_with_links_inside_waits() {
    let disk = tempfile::tempdir().unwrap();
    put(disk.path(), "Quest/quest.exe", b"MZ");
    put(disk.path(), "Quest/lib.so.1", b"ELF");
    std::os::unix::fs::symlink("lib.so.1", disk.path().join("Quest/lib.so")).unwrap();
    assert!(item(&look(disk.path()), "Quest").needs_look);
}

#[test]
fn links_and_odd_names_are_not_followed() {
    use std::os::unix::ffi::OsStrExt;

    let outside = tempfile::tempdir().unwrap();
    put(outside.path(), "Private/secret.exe", b"MZ");
    let disk = tempfile::tempdir().unwrap();
    let root = disk.path();
    std::os::unix::fs::symlink(outside.path(), root.join("link")).unwrap();
    std::os::unix::fs::symlink(
        outside.path().join("Private/secret.exe"),
        root.join("a.exe"),
    )
    .unwrap();
    std::fs::write(root.join(std::ffi::OsStr::from_bytes(b"bad\xff.nsp")), b"x").unwrap();
    put(root, "It's \"odd\"\n%2e%2e & co/game.exe", b"MZ");
    let walked = look(root);
    let paths: Vec<_> = walked.items.iter().map(|item| item.path.as_str()).collect();
    assert_eq!(paths, ["It's \"odd\"\n%2e%2e & co"]);
    assert_eq!(walked.failures, 1);
}

#[test]
fn licences_follow_their_game_or_stay() {
    let disk = tempfile::tempdir().unwrap();
    let root = disk.path();
    put_ps3(root, "Game/Patina Racer", "Patina Racer", "NPUB00001");
    put(
        root,
        "Raps/UP0000-NPUB00001_00-0000000000000001.rap",
        b"0123456789abcdef",
    );
    put(
        root,
        "Raps/UP0000-NPUB00002_00-0000000000000002.rap",
        b"0123456789abcdef",
    );
    let walked = look(root);
    let game = item(&walked, "Game/Patina Racer");
    assert!(
        game.files
            .iter()
            .any(|file| file.from.ends_with("01.rap") && !file.to.contains('/'))
    );
    let left = item(&walked, "Raps");
    assert_eq!(left.left_alone, Some(LeftAloneReason::GameMissing));
}

#[test]
fn a_library_inside_the_disk_is_left_out() {
    let disk = tempfile::tempdir().unwrap();
    let root = disk.path().canonicalize().unwrap();
    for folder in ["Released/pc/native/Mine", "Skipped/Theirs", "New"] {
        put(&root, &format!("{folder}/game.exe"), b"MZ");
    }
    let mut left_out = LeftOut::default();
    left_out.add(&root.join("Released"));
    left_out.skipped.insert("Skipped".to_owned());
    let walked = walk(&root, &left_out, &ScanProgress::default()).unwrap();
    let paths: Vec<_> = walked.items.iter().map(|item| item.path.as_str()).collect();
    assert_eq!(paths, ["New"]);

    let progress = ScanProgress::default();
    progress.stop.store(true, Ordering::SeqCst);
    assert!(walk(&root, &left_out, &progress).unwrap().was_stopped);
}

/// A disk and a library, on two file systems where there are two.
struct Places {
    disk: tempfile::TempDir,
    library: tempfile::TempDir,
}

impl Places {
    fn new(is_one_file_system: bool) -> Self {
        let target = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target");
        std::fs::create_dir_all(&target).unwrap();
        Self {
            disk: if is_one_file_system {
                tempfile::tempdir_in(&target).unwrap()
            } else {
                tempfile::tempdir().unwrap()
            },
            library: tempfile::tempdir_in(&target).unwrap(),
        }
    }

    fn plan(&self, takes_files: bool) -> MovePlan {
        let root = self.disk.path();
        let files = [
            "Quest/quest.exe",
            "Quest/data/one.pak",
            "Quest/data/two.pak",
        ]
        .iter()
        .map(|from| {
            let metadata = std::fs::metadata(root.join(from)).unwrap();
            ItemFile {
                from: (*from).to_owned(),
                to: from.trim_start_matches("Quest/").to_owned(),
                size: metadata.len(),
                changed_at: files::changed_at(&metadata),
            }
        })
        .collect();
        MovePlan {
            disk: root.to_owned(),
            mount_depth: files::mount_depth(root),
            destination: self.library.path().join("pc/native/Quest"),
            staging: self.library.path().join("pc/native/.patina-disk-1"),
            library: self.library.path().to_owned(),
            library_depth: files::mount_depth(self.library.path()),
            files,
            folder: Some("Quest".to_owned()),
            left_out: Vec::new(),
            rom: None,
            takes_files,
            is_addition: false,
            archive: None,
            archive_files: Vec::new(),
            manifest: Some("{}".to_owned()),
        }
    }

    fn fill(&self) {
        put(self.disk.path(), "Quest/quest.exe", b"MZ quest");
        put(self.disk.path(), "Quest/data/one.pak", b"one");
        put(self.disk.path(), "Quest/data/two.pak", b"two two");
    }
}

const CONTENTS: [(&str, &[u8]); 3] = [
    ("quest.exe", b"MZ quest"),
    ("data/one.pak", b"one"),
    ("data/two.pak", b"two two"),
];

fn is_whole(folder: &Path) -> bool {
    CONTENTS
        .iter()
        .all(|(path, bytes)| std::fs::read(folder.join(path)).is_ok_and(|read| read == *bytes))
}

/// Every file is whole somewhere.
fn nothing_is_lost(plan: &MovePlan) -> bool {
    CONTENTS.iter().all(|(path, bytes)| {
        [&plan.disk.join("Quest"), &plan.staging, &plan.destination]
            .iter()
            .any(|folder| std::fs::read(folder.join(path)).is_ok_and(|read| read == *bytes))
    })
}

#[test]
fn a_move_stopped_anywhere_loses_nothing() {
    for is_one_file_system in [true, false] {
        for stop_after in 1..=3 {
            let places = Places::new(is_one_file_system);
            places.fill();
            let plan = places.plan(true);
            let mut reports = 0;
            let stopped = mover::stage(&plan, &mut |_| {
                reports += 1;
                if reports == stop_after {
                    return Err(MoveError::Stopped);
                }
                Ok(())
            });
            assert!(matches!(stopped, Err(MoveError::Stopped)));
            assert!(nothing_is_lost(&plan));
            assert!(!plan.destination.exists());
            // Twice: the way back can be stopped too.
            mover::take_back(&plan).unwrap();
            mover::take_back(&plan).unwrap();
            assert!(is_whole(&plan.disk.join("Quest")));
            assert!(!plan.staging.exists());
        }
    }
}

#[test]
fn a_move_goes_on_from_every_step() {
    for is_one_file_system in [true, false] {
        let places = Places::new(is_one_file_system);
        places.fill();
        put(places.disk.path(), "Other/keep.txt", b"keep");
        let plan = places.plan(true);
        mover::stage(&plan, &mut |_| Ok(())).unwrap();
        assert!(nothing_is_lost(&plan));
        // Each step twice, as after a crash at its end.
        mover::place(&plan).unwrap();
        mover::place(&plan).unwrap();
        assert!(is_whole(&plan.destination) && nothing_is_lost(&plan));
        if !is_one_file_system {
            // A crash in the middle of the last step.
            std::fs::remove_file(plan.disk.join("Quest/quest.exe")).unwrap_or_default();
        }
        mover::clear(&plan).unwrap();
        mover::clear(&plan).unwrap();
        assert!(is_whole(&plan.destination));
        assert!(!plan.disk.join("Quest").exists());
        assert!(plan.disk.join("Other/keep.txt").exists());

        mover::check_undo(&plan).unwrap();
        mover::put_back(&plan, &mut |_| Ok(())).unwrap();
        mover::put_back(&plan, &mut |_| Ok(())).unwrap();
        assert!(is_whole(&plan.disk.join("Quest")));
        assert!(!plan.destination.exists());
    }
}

#[test]
fn only_the_files_of_the_plan_leave_the_disk() {
    for is_one_file_system in [true, false] {
        let places = Places::new(is_one_file_system);
        places.fill();
        let plan = places.plan(true);
        mover::stage(&plan, &mut |_| Ok(())).unwrap();
        put(&plan.disk, "Quest/new.sav", b"came later");
        mover::place(&plan).unwrap();
        mover::clear(&plan).unwrap();
        assert_eq!(
            std::fs::read(plan.disk.join("Quest/new.sav")).unwrap(),
            b"came later"
        );
        assert!(!plan.disk.join("Quest/quest.exe").exists());
    }
}

#[test]
fn nothing_is_replaced_on_either_side() {
    let places = Places::new(true);
    places.fill();
    let plan = places.plan(true);
    put(&plan.destination, "quest.exe", b"mine");
    let error = mover::stage(&plan, &mut |_| Ok(())).unwrap_err();
    assert!(matches!(error, MoveError::DestinationTaken));
    assert!(is_whole(&plan.disk.join("Quest")));
    std::fs::remove_dir_all(&plan.destination).unwrap();

    // It appears while the files are staged.
    mover::stage(&plan, &mut |_| Ok(())).unwrap();
    put(&plan.destination, "quest.exe", b"mine");
    assert!(matches!(
        mover::place(&plan),
        Err(MoveError::DestinationTaken)
    ));
    mover::unplace(&plan).unwrap();
    assert!(is_whole(&plan.disk.join("Quest")));
    assert_eq!(
        std::fs::read(plan.destination.join("quest.exe")).unwrap(),
        b"mine"
    );
    std::fs::remove_dir_all(&plan.destination).unwrap();

    // Renamed files have new times.
    let plan = places.plan(true);
    mover::stage(&plan, &mut |_| Ok(())).unwrap();
    mover::place(&plan).unwrap();
    mover::clear(&plan).unwrap();
    put(&plan.disk, "Quest/quest.exe", b"another one");
    assert!(matches!(
        mover::check_undo(&plan),
        Err(MoveError::SourceTaken)
    ));
    std::fs::remove_file(plan.disk.join("Quest/quest.exe")).unwrap();
    put(&plan.destination, "update.pak", b"later");
    assert!(matches!(mover::check_undo(&plan), Err(MoveError::HasMore)));
}

#[test]
fn a_changed_file_is_not_moved() {
    let places = Places::new(true);
    places.fill();
    let plan = places.plan(true);
    put(&plan.disk, "Quest/data/two.pak", b"longer than before");
    let error = mover::stage(&plan, &mut |_| Ok(())).unwrap_err();
    assert!(matches!(error, MoveError::SourceChanged));
    assert!(!plan.staging.exists());

    let mut plan = places.plan(true);
    plan.files[0].from = "../outside".to_owned();
    assert!(mover::stage(&plan, &mut |_| Ok(())).is_err());
}

#[test]
fn additions_join_a_game_and_leave_it_again() {
    let places = Places::new(true);
    places.fill();
    let mut plan = places.plan(true);
    plan.is_addition = true;
    plan.manifest = None;
    put(&plan.destination, "base.nsp", b"base");
    mover::stage(&plan, &mut |_| Ok(())).unwrap();
    mover::place(&plan).unwrap();
    mover::clear(&plan).unwrap();
    assert!(is_whole(&plan.destination) && !plan.staging.exists());
    mover::check_undo(&plan).unwrap();
    mover::put_back(&plan, &mut |_| Ok(())).unwrap();
    assert!(is_whole(&plan.disk.join("Quest")));
    assert_eq!(
        std::fs::read(plan.destination.join("base.nsp")).unwrap(),
        b"base"
    );
}

#[test]
fn files_that_came_after_the_scan_stop_the_move() {
    for is_one_file_system in [true, false] {
        for late in ["Quest/data/late.pak", "Quest/data/more.pak.part"] {
            let places = Places::new(is_one_file_system);
            places.fill();
            let mut plan = places.plan(true);
            put(&plan.disk, late, b"late");
            let error = mover::stage(&plan, &mut |_| Ok(())).unwrap_err();
            assert!(matches!(error, MoveError::SourceChanged));
            assert!(!plan.staging.exists());
            // A folder the owner left out may hold anything.
            plan.left_out = vec!["Quest/data/later".to_owned()];
            std::fs::remove_file(plan.disk.join(late)).unwrap();
            put(&plan.disk, "Quest/data/later/a.txt", b"mine");
            // It arrives while the first files are on their way.
            let error = mover::stage(&plan, &mut |_| {
                put(&plan.disk, late, b"late");
                Ok(())
            })
            .unwrap_err();
            assert!(matches!(error, MoveError::SourceChanged));
            mover::take_back(&plan).unwrap();
            assert!(is_whole(&plan.disk.join("Quest")) && !plan.staging.exists());
            assert!(plan.disk.join(late).is_file());
        }
    }
}

#[test]
fn a_library_that_is_away_gets_nothing_and_costs_nothing() {
    let places = Places::new(false);
    places.fill();
    let mut plan = places.plan(true);
    // On one file system a rename takes the originals along; a copy leaves
    // them on the disk until the end. The temp folder may be either.
    let is_renamed = files::is_one_mount(&plan.disk, &plan.library);
    let depth = plan.library_depth;
    // One mount fewer than there was: an empty mount folder.
    plan.library_depth = depth + 1;
    let away = |result| matches!(result, Err(MoveError::LibraryAway));
    assert!(away(mover::stage(&plan, &mut |_| Ok(()))));
    assert!(!plan.staging.exists() && is_whole(&plan.disk.join("Quest")));
    plan.library_depth = depth;
    mover::stage(&plan, &mut |_| Ok(())).unwrap();
    plan.library_depth = depth + 1;
    assert!(away(mover::place(&plan)));
    plan.library_depth = depth;
    mover::place(&plan).unwrap();
    plan.library_depth = depth + 1;
    assert!(away(mover::clear(&plan)));
    assert!(is_whole(&plan.destination));
    assert_ne!(is_whole(&plan.disk.join("Quest")), is_renamed);
    // The game is not where it was put: the originals stay.
    plan.library_depth = depth;
    let elsewhere = places.library.path().join("elsewhere");
    std::fs::rename(&plan.destination, &elsewhere).unwrap();
    assert!(matches!(
        mover::clear(&plan),
        Err(MoveError::LibraryChanged)
    ));
    assert!(is_whole(&elsewhere));
    assert_ne!(is_whole(&plan.disk.join("Quest")), is_renamed);
}

#[test]
fn another_moves_hidden_folder_is_never_used() {
    let places = Places::new(true);
    places.fill();
    let plan = places.plan(true);
    put(&plan.staging, "Other Game/only copy.pak", b"only");
    let error = mover::stage(&plan, &mut |_| Ok(())).unwrap_err();
    assert!(matches!(error, MoveError::StagingTaken));
    assert!(matches!(
        mover::make_staging(&plan),
        Err(MoveError::StagingTaken)
    ));
    let kept = std::fs::read(plan.staging.join("Other Game/only copy.pak")).unwrap();
    assert_eq!(kept, b"only");
    assert!(is_whole(&plan.disk.join("Quest")));
}

#[test]
fn a_piece_of_a_copy_never_takes_the_originals_name() {
    let places = Places::new(true);
    places.fill();
    let plan = places.plan(false);
    let staged = plan.staging.join("data/two.pak");
    let original = plan.disk.join("Quest/data/two.pak");
    // Cut off in the middle, and the owner took the original away.
    put(&plan.staging, "data/two.pak", b"two");
    std::fs::remove_file(&original).unwrap();
    mover::take_back(&plan).unwrap();
    assert!(!original.exists() && !staged.exists());

    // Whole, it may be the only copy: it stays, hidden, and is said.
    put(&plan.staging, "data/two.pak", b"two two");
    assert!(matches!(mover::take_back(&plan), Err(MoveError::FilesKept)));
    assert!(!original.exists() && staged.is_file());
}

#[test]
fn an_unpacked_game_stays_when_its_archive_changed() {
    let places = Places::new(true);
    put(places.disk.path(), "Quest.zip", b"the archive");
    places.fill();
    let mut plan = places.plan(false);
    let archive = places.disk.path().join("Quest.zip");
    let metadata = std::fs::metadata(&archive).unwrap();
    plan.archive = Some("Quest.zip".to_owned());
    plan.folder = None;
    plan.archive_files = vec![ItemFile {
        from: "Quest.zip".to_owned(),
        to: "Quest.zip".to_owned(),
        size: metadata.len(),
        changed_at: files::changed_at(&metadata),
    }];
    for (path, bytes) in CONTENTS {
        put(&plan.destination, path, bytes);
    }
    mover::check_undo(&plan).unwrap();
    // Patched, with the same size.
    let game = plan.destination.join("quest.exe");
    let patched = std::fs::File::options().write(true).open(&game).unwrap();
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(3600);
    patched.set_modified(later).unwrap();
    assert!(matches!(
        mover::check_undo(&plan),
        Err(MoveError::LibraryChanged)
    ));
    std::fs::write(&game, b"MZ quest").unwrap();
    std::fs::write(&archive, b"something else entirely").unwrap();
    for refused in [
        mover::check_undo(&plan),
        mover::put_back(&plan, &mut |_| Ok(())),
    ] {
        assert!(matches!(refused, Err(MoveError::SourceTaken)));
    }
    assert!(is_whole(&plan.destination));
}

#[test]
fn a_rom_takes_only_what_belongs_to_it() {
    let disk = tempfile::tempdir().unwrap();
    let root = disk.path();
    for name in [
        "Tetris.gb",
        "Tetris.nes",
        "Tetris.mkv",
        "Tetris.pdf",
        "Tetris.keys",
        "Tetris.sav",
        "Tetris.zip",
        "Tetris.ips",
    ] {
        put(root, &format!("Roms/{name}"), b"x");
    }
    let sheet = b"FILE \"Disc.bin\" BINARY\nFILE \"Disc 02.wav\" WAVE\n";
    put(root, "Roms/Disc.cue", sheet);
    put(root, "Roms/Disc.bin", b"x");
    put(root, "Roms/Disc 02.wav", b"x");
    put(root, "Roms/Torn.cue", b"FILE \"Torn.bin\" BINARY\n");
    put(root, "Roms/Coming.gba", b"x");
    put(root, "Roms/Coming.gba.part", b"x");
    let walked = look(root);
    let files = |path: &str| {
        let mut files: Vec<_> = item(&walked, path)
            .files
            .iter()
            .map(|file| file.from.trim_start_matches("Roms/"))
            .collect();
        files.sort_unstable();
        files
    };
    // The patch is claimed by both games, so both wait.
    assert_eq!(files("Roms/Tetris.gb"), ["Tetris.gb", "Tetris.ips"]);
    assert_eq!(files("Roms/Tetris.nes"), ["Tetris.ips", "Tetris.nes"]);
    assert!(item(&walked, "Roms/Tetris.gb").needs_look);
    assert_eq!(
        files("Roms/Disc.cue"),
        ["Disc 02.wav", "Disc.bin", "Disc.cue"]
    );
    assert!(!item(&walked, "Roms/Disc.cue").needs_look);
    assert!(item(&walked, "Roms/Torn.cue").needs_look);
    assert_eq!(
        item(&walked, "Roms/Coming.gba").left_alone,
        Some(LeftAloneReason::NotFinished)
    );
    assert_eq!(
        item(&walked, "Roms/Tetris.keys").left_alone,
        Some(LeftAloneReason::ConsoleBackup)
    );
}

struct Home {
    depot: Depot,
    session: (String, String),
    tree: tempfile::TempDir,
}

impl Home {
    /// A tree with a `Games` disk and the library in `Library`.
    async fn new() -> Self {
        let target = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target");
        std::fs::create_dir_all(&target).unwrap();
        let tree = tempfile::tempdir_in(target).unwrap();
        let root = tree.path().canonicalize().unwrap();
        for folder in ["Games", "Library", "Work", "Done", "Photos"] {
            std::fs::create_dir(root.join(folder)).unwrap();
        }
        let depot = Depot::with_config(AccessMode::Lan, |config| {
            config.storage_paths = vec![root.join("Library")];
            config.shares_dir = Some(root.clone());
            config.import = Some(ImportConfig {
                dir: root.join("Work"),
                released: root.join("Library"),
                tools: None,
                finished: Some(root.join("Done")),
                max_bytes: 1024 * 1024,
            });
        })
        .await
        .with_owner()
        .await;
        let disks = &depot.state.disks;
        disks.settle_seconds.store(0, Ordering::Relaxed);
        *disks.known_games.lock().unwrap() = Some(vec![
            (Platform::Pc, "Patina Quest".to_owned()),
            (Platform::Pc, "Twins".to_owned()),
            (Platform::Pc, "Twins".to_owned()),
            (Platform::Pc, "Patina Sky".to_owned()),
        ]);
        let session = depot.sign_in().await;
        Self {
            depot,
            session,
            tree,
        }
    }

    fn path(&self, path: &str) -> PathBuf {
        self.tree.path().join(path)
    }

    async fn call(
        &self,
        method: Method,
        path: &str,
        value: Option<serde_json::Value>,
    ) -> axum::http::Response<axum::body::Body> {
        let uri = format!("{API}{path}");
        let request = admin_request(method, &uri, &self.session, value.as_ref());
        self.depot.send(request).await
    }

    async fn add(&self) {
        let added = self
            .call(Method::POST, "/disks", Some(json!({ "path": "Games" })))
            .await;
        assert_eq!(added.status(), StatusCode::CREATED);
    }

    /// One scan and everything it lets in, as the workers do.
    async fn work(&self) {
        let state = &self.depot.state;
        for disk in store::disks(&state.pool).await.unwrap() {
            if disk.is_scan_due(i64::MAX) {
                survey::scan_disk(state, &disk).await.unwrap();
            }
        }
        self.import().await;
    }

    async fn import(&self) {
        importer::work_once(&self.depot.state).await.unwrap();
    }

    async fn items(&self, status: &str) -> Vec<patina_core::api::DiskItem> {
        let path = format!("/disks/Games/items?status={status}");
        body::<DiskItems>(self.call(Method::GET, &path, None).await)
            .await
            .items
    }

    async fn paths(&self, status: &str) -> Vec<String> {
        let mut paths: Vec<_> = self
            .items(status)
            .await
            .into_iter()
            .map(|item| item.path)
            .collect();
        paths.sort();
        paths
    }

    async fn history(&self) -> DiskMoves {
        body(self.call(Method::GET, "/disk-history", None).await).await
    }
}

#[tokio::test]
async fn a_new_disk_goes_in_by_itself() {
    let home = Home::new().await;
    let games = home.path("Games");
    put(&games, "PC/Patina Quest/quest.exe", b"MZ quest");
    put(&games, "PC/Twins/twins.exe", b"MZ twins");
    put(&games, "PC/Unheard Of/unheard.exe", b"MZ unheard");
    put(&games, "setup_something.exe", b"MZ setup");
    put(&games, "Console/BOOT0", b"boot");
    put_ps3(&games, "Racer", "Patina Racer", "BLES01234");
    put(&home.path("Photos"), "holiday.exe", b"MZ private");
    home.add().await;
    home.work().await;

    let quest = home.path("Library/pc/native/Patina Quest");
    assert_eq!(std::fs::read(quest.join("quest.exe")).unwrap(), b"MZ quest");
    let manifest = std::fs::read_to_string(quest.join(".patina/game.json")).unwrap();
    assert!(manifest.contains("quest.exe") && manifest.contains("Patina Quest"));
    assert!(!games.join("PC/Patina Quest").exists());
    let racer = home.path("Library/ps3/folder/Patina Racer");
    assert!(racer.join("PS3_GAME/USRDIR/EBOOT.BIN").is_file());
    assert_eq!(home.paths("imported").await, ["PC/Patina Quest", "Racer"]);
    // Two games have the name, none has it, or it only installs one.
    assert_eq!(
        home.paths("needs_answer").await,
        ["PC/Twins", "PC/Unheard Of", "setup_something.exe"]
    );
    assert_eq!(home.paths("left_alone").await, ["Console"]);
    assert_eq!(std::fs::read(games.join("Console/BOOT0")).unwrap(), b"boot");
    assert!(home.path("Photos/holiday.exe").exists());

    let history = home.history().await.moves;
    assert_eq!(history.len(), 2);
    assert!(
        history
            .iter()
            .all(|one| one.state == DiskMoveState::Done && one.can_undo)
    );

    let listed: ImportDisks = body(home.call(Method::GET, "/disks", None).await).await;
    let disk = &listed.disks[0];
    assert!(disk.is_automatic && disk.is_available && disk.is_writable);
    assert_eq!((disk.counts.imported, disk.counts.to_answer), (2, 3));
    assert!(disk.scanned_at.is_some() && disk.next_scan_at.is_some());
}

#[tokio::test]
async fn updates_and_dlc_join_their_game() {
    let home = Home::new().await;
    let games = home.path("Games");
    let base = format!("Patina Quest [{BASE_ID}][v0].nsp");
    let update = format!("Patina Quest [{UPDATE_ID}][v65536].nsp");
    let dlc = format!("Patina Quest DLC [{DLC_ID}][v0].nsp");
    let lone = "Lone [0100FFFF00000800][v65536].nsp";
    put(
        &games,
        &format!("a/{update}"),
        &switch_package(UPDATE_ID, b"u"),
    );
    put(&games, &format!("b/{dlc}"), &switch_package(DLC_ID, b"d"));
    put(&games, &format!("c/{base}"), &switch_package(BASE_ID, b"g"));
    put(&games, lone, &switch_package("0100FFFF00000800", b"l"));
    let whole = switch_package("0100AAAA00000000", b"cut short");
    put(
        &games,
        "Cut [0100AAAA00000000][v0].nsp",
        &whole[..whole.len() - 3],
    );
    put_wii_u(&games, "W/World", "Patina World", "0005000010101010", "0");
    put_wii_u(
        &games,
        "W/World update",
        "Patina World",
        "0005000E10101010",
        "32",
    );
    home.add().await;
    home.work().await;

    let folder = home.path("Library/switch/nsp/Patina Quest");
    for name in [&base, &update, &dlc] {
        assert!(folder.join(name).is_file(), "{name}");
    }
    let world = home.path("Library/wiiu/rpx/Patina World");
    assert!(world.join("code/game.rpx").is_file());
    assert!(world.join("Update 32/code/game.rpx").is_file());
    let left = home.items("left_alone").await;
    let reason = |path: &str| {
        let item = left.iter().find(|item| item.path == path).unwrap();
        serde_json::to_value(&item.status).unwrap()["reason"].clone()
    };
    assert_eq!(reason(lone), "game_missing");
    assert_eq!(reason("Cut [0100AAAA00000000][v0].nsp"), "not_finished");
    let kinds = home.items("imported").await;
    assert_eq!(
        kinds
            .iter()
            .filter(|item| item.kind == DiskItemKind::Update)
            .count(),
        2
    );

    // The game cannot leave its updates behind.
    let history = home.history().await.moves;
    let game = history
        .iter()
        .find(|one| one.path.ends_with(&base))
        .unwrap();
    let undo = format!("/disk-history/{}/undo", game.id);
    let refused = home.call(Method::POST, &undo, None).await;
    assert_eq!(error_code(refused).await, ApiErrorCode::Conflict);
    let added = history.iter().find(|one| one.path.ends_with(&dlc)).unwrap();
    let undo = format!("/disk-history/{}/undo", added.id);
    assert_eq!(
        home.call(Method::POST, &undo, None).await.status(),
        StatusCode::ACCEPTED
    );
    home.import().await;
    assert!(games.join("b").join(&dlc).is_file() && !folder.join(&dlc).exists());
    assert!(folder.join(&base).is_file());
    // It stays out until the owner says otherwise.
    home.work().await;
    assert!(games.join("b").join(&dlc).is_file());
}

#[tokio::test]
async fn the_owner_picks_between_two_copies() {
    let home = Home::new().await;
    let games = home.path("Games");
    put(&games, "One/Patina Quest/quest.exe", b"MZ quest");
    put(&games, "Two/Patina Quest/quest.exe", b"MZ quest, longer");
    put(&games, "Same/Patina Sky/sky.exe", b"MZ sky");
    put(&games, "Same too/Patina Sky/sky.exe", b"MZ sky");
    home.add().await;
    home.work().await;
    // The same thing twice: one goes in, the other stays.
    assert_eq!(home.paths("imported").await, ["Same/Patina Sky"]);
    let copies = home.items("duplicate").await;
    assert_eq!(copies.len(), 3);
    let two = copies
        .iter()
        .find(|item| item.path.starts_with("Two"))
        .unwrap();
    assert_eq!(two.same_as, ["One/Patina Quest"]);

    let request = json!({ "kind": "import", "request": {
        "title": "Patina Quest", "platform": "pc", "format": "native" } });
    let path = format!("/disks/Games/items/{}", two.id);
    let answered = home.call(Method::PATCH, &path, Some(request)).await;
    assert_eq!(answered.status(), StatusCode::NO_CONTENT);
    home.import().await;
    let quest = home.path("Library/pc/native/Patina Quest/quest.exe");
    assert_eq!(std::fs::read(quest).unwrap(), b"MZ quest, longer");
    assert!(games.join("One/Patina Quest/quest.exe").exists());
    assert_eq!(
        home.paths("duplicate").await,
        ["One/Patina Quest", "Same too/Patina Sky"]
    );
}

#[tokio::test]
async fn paused_copied_stopped_and_left_out() {
    let home = Home::new().await;
    let games = home.path("Games");
    put(&games, "Patina Quest/quest.exe", b"MZ quest");
    put(&games, "Private/Patina Sky/sky.exe", b"MZ sky");
    home.add().await;
    let changes = json!({ "is_automatic": false, "mode": "copy", "skipped_folders": ["Private"] });
    let changed = home
        .call(Method::PATCH, "/disks/Games", Some(changes))
        .await;
    assert_eq!(changed.status(), StatusCode::NO_CONTENT);
    home.work().await;
    assert_eq!(home.paths("ready").await, ["Patina Quest"]);
    assert!(home.paths("needs_answer").await.is_empty());

    let asked = home
        .call(
            Method::POST,
            "/disks/Games/import",
            Some(json!({ "ids": [] })),
        )
        .await;
    assert_eq!(asked.status(), StatusCode::ACCEPTED);
    home.import().await;
    let copied = home.path("Library/pc/native/Patina Quest/quest.exe");
    assert!(copied.is_file() && games.join("Patina Quest/quest.exe").is_file());
    // Looked at again, it is known.
    assert_eq!(
        home.call(Method::POST, "/disks/Games/scan", None)
            .await
            .status(),
        StatusCode::ACCEPTED
    );
    home.work().await;
    assert_eq!(home.paths("imported").await, ["Patina Quest"]);

    let one = home.history().await.moves.remove(0);
    assert!(one.was_copied);
    let undo = format!("/disk-history/{}/undo", one.id);
    assert_eq!(
        home.call(Method::POST, &undo, None).await.status(),
        StatusCode::ACCEPTED
    );
    home.import().await;
    assert!(!copied.exists() && games.join("Patina Quest/quest.exe").is_file());

    // Stopped, nothing goes in by itself.
    let changes = json!({ "is_automatic": true, "skipped_folders": [] });
    home.call(Method::PATCH, "/disks/Games", Some(changes))
        .await;
    let stopped = home.call(Method::POST, "/disks/Games/stop", None).await;
    assert_eq!(stopped.status(), StatusCode::NO_CONTENT);
    home.work().await;
    assert!(games.join("Private/Patina Sky/sky.exe").is_file());
    assert_eq!(home.paths("ready").await, ["Private/Patina Sky"]);

    // An answer goes in on a stopped disk all the same, and going on ends
    // the stop.
    let id = home.items("ready").await[0].id;
    let asked = home
        .call(
            Method::POST,
            "/disks/Games/import",
            Some(json!({ "ids": [id] })),
        )
        .await;
    assert_eq!(asked.status(), StatusCode::ACCEPTED);
    home.call(Method::POST, "/disks/Games/stop", None).await;
    home.import().await;
    assert_eq!(home.paths("ready").await, ["Private/Patina Sky"]);
    let asked = home
        .call(
            Method::POST,
            "/disks/Games/import",
            Some(json!({ "ids": [id] })),
        )
        .await;
    assert_eq!(asked.status(), StatusCode::ACCEPTED);
    home.import().await;
    assert_eq!(home.paths("imported").await, ["Private/Patina Sky"]);
    put(&games, "Patina Rain/rain.exe", b"MZ rain");
    let changes = json!({ "is_automatic": true });
    home.call(Method::PATCH, "/disks/Games", Some(changes))
        .await;
    let disk = store::disk(&home.depot.state.pool, "Games").await.unwrap();
    assert_eq!(disk.unwrap().stopped_until, None);
}

#[tokio::test]
async fn a_failed_game_is_tried_again_with_its_answer() {
    let home = Home::new().await;
    put(&home.path("Games"), "Strange Thing/thing.exe", b"MZ thing");
    home.add().await;
    home.work().await;
    let id = home.items("needs_answer").await[0].id;
    // Not in the library's list, and in the way all the same.
    let taken = home.path("Library/pc/native/My Name");
    std::fs::create_dir_all(&taken).unwrap();
    let request = json!({ "title": "My Name", "platform": "pc", "format": "native",
        "system_kind": null, "is_tool": false, "version": null });
    let answered = home
        .call(
            Method::PATCH,
            &format!("/disks/Games/items/{id}"),
            Some(json!({ "kind": "import", "request": request })),
        )
        .await;
    assert_eq!(answered.status(), StatusCode::NO_CONTENT);
    home.import().await;
    assert_eq!(home.paths("failed").await, ["Strange Thing"]);

    std::fs::remove_dir(&taken).unwrap();
    let asked = home
        .call(
            Method::POST,
            "/disks/Games/import",
            Some(json!({ "ids": [id] })),
        )
        .await;
    assert_eq!(asked.status(), StatusCode::ACCEPTED);
    home.import().await;
    assert!(taken.join("thing.exe").is_file());
}

#[cfg(unix)]
#[tokio::test]
async fn a_read_only_disk_is_copied() {
    use std::os::unix::fs::PermissionsExt;

    let home = Home::new().await;
    let games = home.path("Games");
    put(&games, "Patina Quest/quest.exe", b"MZ quest");
    let set = |mode| {
        for folder in [games.join("Patina Quest"), games.clone()] {
            std::fs::set_permissions(folder, std::fs::Permissions::from_mode(mode)).unwrap();
        }
    };
    set(0o555);
    if files::is_writable(&games) {
        // Root writes anywhere: there is nothing to see here.
        return;
    }
    home.add().await;
    home.work().await;
    let copied = home
        .path("Library/pc/native/Patina Quest/quest.exe")
        .is_file();
    let is_left = games.join("Patina Quest/quest.exe").is_file();
    let history = home.history().await.moves;
    set(0o755);
    assert!(copied && is_left && history[0].was_copied);
    assert_eq!(history[0].state, DiskMoveState::Done);
}

#[tokio::test]
async fn an_interrupted_move_is_taken_back_and_done_again() {
    let home = Home::new().await;
    let games = home.path("Games");
    put(&games, "Patina Quest/quest.exe", b"MZ quest");
    put(&games, "Patina Quest/data.pak", b"data");
    home.add().await;
    let state = &home.depot.state;
    let disk = store::disk(&state.pool, "Games").await.unwrap().unwrap();
    survey::scan_disk(state, &disk).await.unwrap();
    // The Depot ends after the first file.
    state.disks.is_ending.store(true, Ordering::SeqCst);
    let item = store::items(&state.pool, "Games", None)
        .await
        .unwrap()
        .remove(0);
    importer::import_for_tests(state, &disk, &item)
        .await
        .unwrap();
    let staged = std::fs::read_dir(home.path("Library/pc/native"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| path.to_string_lossy().contains("/.patina-disk-"))
        .unwrap();
    let refused = home.call(Method::DELETE, "/disks/Games", None).await;
    assert_eq!(error_code(refused).await, ApiErrorCode::Conflict);
    // A scan of the library does not take it for a game.
    crate::library::scan(state).await;
    assert!(store::library_games(&state.pool).await.unwrap().is_empty());

    state.disks.is_ending.store(false, Ordering::SeqCst);
    store::stop_until(&state.pool, "Games", None).await.unwrap();
    home.import().await;
    assert!(!staged.exists() && games.join("Patina Quest/quest.exe").is_file());
    // Seen in the second it was taken back, it could be half of it.
    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    home.work().await;
    assert!(
        home.path("Library/pc/native/Patina Quest/data.pak")
            .is_file()
    );
    let states: Vec<_> = home
        .history()
        .await
        .moves
        .into_iter()
        .map(|one| one.state)
        .collect();
    assert_eq!(states[0], DiskMoveState::Done);
    assert!(matches!(states[1], DiskMoveState::Failed { .. }));
}

#[tokio::test]
async fn files_still_written_and_a_disk_that_is_away() {
    let home = Home::new().await;
    let games = home.path("Games");
    put(&games, "Patina Quest/quest.exe", b"MZ quest");
    put(&games, "Unheard Of/unheard.exe", b"MZ");
    home.depot
        .state
        .disks
        .settle_seconds
        .store(600, Ordering::Relaxed);
    home.add().await;
    home.work().await;
    assert_eq!(
        home.paths("left_alone").await,
        ["Patina Quest", "Unheard Of"]
    );
    home.depot
        .state
        .disks
        .settle_seconds
        .store(0, Ordering::Relaxed);
    home.work().await;
    assert_eq!(home.paths("imported").await, ["Patina Quest"]);
    assert_eq!(home.paths("needs_answer").await, ["Unheard Of"]);

    // Unmounted: gone, or an empty folder. The plan stays.
    std::fs::rename(&games, home.path("Elsewhere")).unwrap();
    home.work().await;
    assert_eq!(home.paths("needs_answer").await, ["Unheard Of"]);
    std::fs::create_dir(&games).unwrap();
    home.work().await;
    assert_eq!(home.paths("needs_answer").await, ["Unheard Of"]);
    // It was seen with one mount more, so the page says that it is away.
    let pool = &home.depot.state.pool;
    let depth = store::known_depth(pool, "Games").await.unwrap().unwrap();
    store::save_depth(pool, "Games", depth + 1).await.unwrap();
    let listed: ImportDisks = body(home.call(Method::GET, "/disks", None).await).await;
    assert!(!listed.disks[0].is_available);
    put(&games, "Unheard Of/unheard.exe", b"MZ");
    let listed: ImportDisks = body(home.call(Method::GET, "/disks", None).await).await;
    assert!(listed.disks[0].is_available, "a folder with files is there");
}

#[tokio::test]
async fn an_archive_is_unpacked_and_stays() {
    use std::io::Write;

    let home = Home::new().await;
    let games = home.path("Games");
    let pack = |name: &str, files: &[(&str, &[u8])]| {
        let mut zip = zip::ZipWriter::new(std::fs::File::create(games.join(name)).unwrap());
        for (path, bytes) in files {
            zip.start_file(*path, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(bytes).unwrap();
        }
        zip.finish().unwrap();
    };
    pack(
        "Patina Quest.zip",
        &[
            ("Patina Quest/quest.exe", b"MZ"),
            ("Patina Quest/a/b.pak", b"b"),
        ],
    );
    pack(
        "Console.zip",
        &[("dump/BOOT0", b"x"), ("dump/prod.keys", b"x")],
    );
    std::fs::write(games.join("Broken.zip"), b"PK\x03\x04 cut").unwrap();
    home.add().await;
    home.work().await;
    let quest = home.path("Library/pc/native/Patina Quest");
    assert!(quest.join("quest.exe").is_file() && quest.join("a/b.pak").is_file());
    assert!(games.join("Patina Quest.zip").is_file());
    assert_eq!(
        home.paths("left_alone").await,
        ["Broken.zip", "Console.zip"]
    );
    let one = home.history().await.moves.remove(0);
    assert!(one.was_copied && one.files == 2);
    home.call(
        Method::POST,
        &format!("/disk-history/{}/undo", one.id),
        None,
    )
    .await;
    home.import().await;
    assert!(!quest.exists() && games.join("Patina Quest.zip").is_file());
}

#[tokio::test]
async fn folders_are_the_owners_and_stay_in_the_tree() {
    let home = Home::new().await;
    put(&home.path("Photos"), "2020/holiday.jpg", b"x");
    let listed = home.call(Method::GET, "/folders?path=Photos", None).await;
    let listing: FolderListing = body(listed).await;
    assert_eq!(listing.folders[0].path, "Photos/2020");
    assert!(!serde_json::to_string(&listing).unwrap().contains("holiday"));
    for path in ["../", "Photos/../../..", "%2Fetc"] {
        let refused = home
            .call(Method::GET, &format!("/folders?path={path}"), None)
            .await;
        assert_ne!(refused.status(), StatusCode::OK, "{path}");
    }
    for path in ["Library", "Done", "Work", "", "Nowhere", ".."] {
        let refused = home
            .call(Method::POST, "/disks", Some(json!({ "path": path })))
            .await;
        assert!(refused.status().is_client_error(), "{path}");
    }

    for (method, path) in [
        (Method::GET, "/disks"),
        (Method::GET, "/folders"),
        (Method::GET, "/disk-history"),
        (Method::POST, "/disks"),
        (Method::DELETE, "/disks/Games"),
        (Method::POST, "/disks/Games/scan"),
        (Method::POST, "/disk-history/1/undo"),
    ] {
        let uri = format!("{API}{path}");
        let value = json!({ "path": "Games" });
        let response = home
            .depot
            .send(json_request(method.clone(), &uri, &value))
            .await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{path}");
        if method != Method::GET {
            let no_token = (home.session.0.clone(), String::new());
            let request = admin_request(method, &uri, &no_token, Some(&value));
            let response = home.depot.send(request).await;
            assert_eq!(response.status(), StatusCode::FORBIDDEN, "{path}");
        }
    }

    // Forgetting touches no file.
    put(&home.path("Games"), "Unheard Of/unheard.exe", b"MZ");
    home.add().await;
    home.work().await;
    let again = home
        .call(
            Method::POST,
            "/disks",
            Some(json!({ "path": "Games/Unheard Of" })),
        )
        .await;
    assert_eq!(error_code(again).await, ApiErrorCode::Conflict);
    let removed = home.call(Method::DELETE, "/disks/Games", None).await;
    assert_eq!(removed.status(), StatusCode::NO_CONTENT);
    assert!(home.path("Games/Unheard Of/unheard.exe").is_file());
    let pool = &home.depot.state.pool;
    assert!(store::items(pool, "Games", None).await.unwrap().is_empty());
}

#[tokio::test]
async fn console_data_is_refused_whatever_the_answer() {
    let home = Home::new().await;
    put(&home.path("Games"), "Console/rawnand.bin", b"x");
    home.add().await;
    home.work().await;
    let item = home.items("left_alone").await.remove(0);
    let request = json!({ "kind": "import", "request": {
        "title": "Console", "platform": "switch", "format": "nsp" } });
    let path = format!("/disks/Games/items/{}", item.id);
    let refused = home.call(Method::PATCH, &path, Some(request)).await;
    assert_eq!(error_code(refused).await, ApiErrorCode::Conflict);
    assert_eq!(Status::parse("found"), None);
    assert!(home.path("Games/Console/rawnand.bin").is_file());
}

#[tokio::test]
async fn the_workers_need_nobody() {
    let home = Home::new().await;
    let state = home.depot.state.clone();
    let worker = tokio::spawn(super::run(state.clone()));
    put(&home.path("Games"), "Patina Quest/quest.exe", b"MZ quest");
    home.add().await;
    let waited = tokio::time::timeout(std::time::Duration::from_secs(30), async {
        // The library lists it too: the scan after the batch ran.
        while store::library_games(&state.pool).await.unwrap().is_empty() {
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    });
    waited.await.unwrap();
    assert_eq!(home.paths("imported").await, ["Patina Quest"]);
    state.run.stop_work(std::time::Duration::from_secs(1)).await;
    let ended = tokio::time::timeout(std::time::Duration::from_secs(10), worker).await;
    ended.unwrap().unwrap();
}

#[tokio::test]
async fn a_folder_with_private_files_or_no_proof_waits() {
    let home = Home::new().await;
    let games = home.path("Games");
    *home.depot.state.disks.known_games.lock().unwrap() = Some(
        [
            "Film", "Papers", "Photos", "Progress", "Nested", "Plain", "Good",
        ]
        .map(|name| (Platform::Pc, name.to_owned()))
        .to_vec(),
    );
    for (folder, file) in [
        ("Film", "film.mkv"),
        ("Papers", "taxes.pdf"),
        ("Photos", "holiday.jpg"),
        ("Progress", "player.sav"),
        ("Nested", "Another/another.exe"),
        ("Good", "manual.pdf"),
        ("Good", "data/intro.mp4"),
        ("Good", "bin/good.exe"),
    ] {
        put(&games, &format!("{folder}/{file}"), b"x");
        let program = format!("{folder}/{}.exe", folder.to_lowercase());
        put(&games, &program, b"MZ");
    }
    // Only the folder has the name of a game.
    put(&games, "Plain/viewer.exe", b"MZ");
    home.add().await;
    home.work().await;
    assert_eq!(home.paths("imported").await, ["Good"]);
    let waiting = home.paths("needs_answer").await;
    for folder in ["Film", "Papers", "Photos", "Progress", "Plain"] {
        assert!(waiting.iter().any(|path| path == folder), "{folder}");
    }
    assert!(games.join("Nested/Another/another.exe").is_file());
}

#[tokio::test]
async fn nothing_goes_in_while_the_library_is_away() {
    let home = Home::new().await;
    let games = home.path("Games");
    put(&games, "Patina Quest/quest.exe", b"MZ quest");
    let library = home.path("Library").canonicalize().unwrap();
    let pool = &home.depot.state.pool;
    let depth = files::mount_depth(&library);
    // It was seen with one mount more: its share is not there.
    let name = library.to_str().unwrap();
    store::save_depth(pool, name, depth + 1).await.unwrap();
    home.add().await;
    home.work().await;
    assert!(games.join("Patina Quest/quest.exe").is_file());
    assert_eq!(std::fs::read_dir(&library).unwrap().count(), 0);
    let listed: ImportDisks = body(home.call(Method::GET, "/disks", None).await).await;
    assert!(matches!(
        listed.disks[0].activity,
        DiskActivity::Failed {
            code: DiskProblem::LibraryAway,
            ..
        }
    ));
    // Taken away with its folder: it is not made again on another disk.
    std::fs::remove_dir(&library).unwrap();
    home.import().await;
    assert!(!library.exists());

    std::fs::create_dir(&library).unwrap();
    store::save_depth(pool, name, depth).await.unwrap();
    home.import().await;
    assert_eq!(home.paths("imported").await, ["Patina Quest"]);
}

#[tokio::test]
async fn a_move_begins_only_as_the_owner_last_said() {
    let home = Home::new().await;
    let games = home.path("Games");
    put(&games, "Patina Quest/quest.exe", b"MZ quest");
    home.add().await;
    let state = &home.depot.state;
    let pool = &state.pool;
    let disk = store::disk(pool, "Games").await.unwrap().unwrap();
    survey::scan_disk(state, &disk).await.unwrap();
    let item = store::items(pool, "Games", None).await.unwrap().remove(0);
    let is_still = || games.join("Patina Quest/quest.exe").is_file();
    for change in [
        json!({ "mode": "copy" }),
        json!({ "mode": "move", "is_automatic": false }),
        json!({ "is_automatic": true, "skipped_folders": ["Patina Quest"] }),
    ] {
        home.call(Method::PATCH, "/disks/Games", Some(change)).await;
        importer::import_for_tests(state, &disk, &item)
            .await
            .unwrap();
        assert!(is_still());
    }
    let change = json!({ "skipped_folders": [] });
    home.call(Method::PATCH, "/disks/Games", Some(change)).await;
    let path = format!("/disks/Games/items/{}", item.id);
    let left = Some(json!({ "kind": "leave_alone" }));
    home.call(Method::PATCH, &path, left).await;
    importer::import_for_tests(state, &disk, &item)
        .await
        .unwrap();
    assert!(is_still());
    let removed = home.call(Method::DELETE, "/disks/Games", None).await;
    assert_eq!(removed.status(), StatusCode::NO_CONTENT);
    importer::import_for_tests(state, &disk, &item)
        .await
        .unwrap();
    assert!(is_still() && home.history().await.moves.is_empty());
}

#[tokio::test]
async fn open_questions_are_asked_again_when_a_key_is_added() {
    let mut home = Home::new().await;
    put(&home.path("Games"), "Unheard Of/unheard.exe", b"MZ");
    home.add().await;
    home.work().await;
    assert_eq!(home.paths("needs_answer").await, ["Unheard Of"]);

    let mut config = home.depot.state.config.clone();
    config.sources.igdb = Some(crate::config::IgdbKeys {
        client_id: "id".to_owned(),
        client_secret: crate::config::Secret::new("fake"),
    });
    let old = &home.depot.state;
    let state = crate::state::AppState::new(old.pool.clone(), config, AccessMode::Lan, None);
    state.disks.settle_seconds.store(0, Ordering::Relaxed);
    let known = vec![(Platform::Pc, "Unheard Of".to_owned())];
    *state.disks.known_games.lock().unwrap() = Some(known);
    home.depot.state = state;
    home.session = home.depot.sign_in().await;

    let state = &home.depot.state;
    let services = crate::metadata::services(state);
    store::ask_new_services(&state.pool, &services)
        .await
        .unwrap();
    let disk = store::disk(&state.pool, "Games").await.unwrap().unwrap();
    assert!(disk.is_scan_requested);
    // Still a question while the services are asked.
    super::decide_disk(state, "Games", false).await.unwrap();
    assert_eq!(home.paths("needs_answer").await, ["Unheard Of"]);
    survey::scan_disk(state, &disk).await.unwrap();
    home.import().await;
    assert_eq!(home.paths("imported").await, ["Unheard Of"]);
}

#[tokio::test]
async fn several_answers_go_in_together_and_a_wrong_one_can_be_changed() {
    let home = Home::new().await;
    let games = home.path("Games");
    for name in ["One", "Two", "Three"] {
        put(&games, &format!("More/{name}/{name}.exe"), b"MZ");
    }
    home.add().await;
    home.work().await;
    let path = "/disks/Games/items?status=needs_answer";
    let listed: DiskItems = body(home.call(Method::GET, path, None).await).await;
    assert_eq!(listed.folders.len(), 1);
    assert_eq!(
        (listed.folders[0].folder.as_str(), listed.folders[0].count),
        ("More", 3)
    );
    let import = |title: &str| {
        json!({ "kind": "import", "request": {
            "title": title, "platform": "pc", "format": "native" } })
    };
    let id = |name: &str| {
        let found = listed.items.iter().find(|item| item.path.ends_with(name));
        found.unwrap().id
    };
    let answers = json!({ "answers": [
        { "id": 9999, "answer": import("Nobody") },
        { "id": id("One"), "answer": import("One") },
        { "id": id("Two"), "answer": { "kind": "leave_alone" } },
    ] });
    let answered = home
        .call(Method::POST, "/disks/Games/answers", Some(answers))
        .await;
    let result: DiskAnswersResult = body(answered).await;
    assert_eq!((result.answered, result.refused), (2, vec![9999]));
    let listed_disks: ImportDisks = body(home.call(Method::GET, "/disks", None).await).await;
    assert_eq!(listed_disks.disks[0].asked_for, 1);
    home.import().await;
    assert_eq!(home.paths("imported").await, ["More/One"]);
    assert!(games.join("More/Two/Two.exe").is_file());

    // The library's own list is what tells an extra copy.
    crate::library::scan(&home.depot.state).await;
    let three = format!("/disks/Games/items/{}", id("Three"));
    home.call(Method::PATCH, &three, Some(import("One"))).await;
    let copy = home.items("duplicate").await.remove(0);
    assert!(copy.is_answered);
    home.call(Method::PATCH, &three, Some(import("Three")))
        .await;
    home.import().await;
    assert!(
        home.path("Library/pc/native/Three/Three.exe").is_file(),
        "a wrong answer can be changed"
    );
    let found = home
        .call(Method::GET, "/disk-history?search=three", None)
        .await;
    assert_eq!(body::<DiskMoves>(found).await.moves.len(), 1);
}

#[tokio::test]
async fn a_hidden_folder_nothing_knows_is_shown() {
    let home = Home::new().await;
    let lost = home.path("Library/pc/native/.patina-disk-1/only copy.pak");
    std::fs::create_dir_all(lost.parent().unwrap()).unwrap();
    std::fs::write(&lost, b"only").unwrap();
    importer::find_leftovers(&home.depot.state).await.unwrap();
    let listed: ImportDisks = body(home.call(Method::GET, "/disks", None).await).await;
    assert_eq!(listed.leftovers, ["Library/pc/native/.patina-disk-1"]);
    assert!(lost.is_file());
}

#[tokio::test]
async fn no_disk_waits_for_the_names_of_another() {
    let home = Home::new().await;
    put(&home.path("Games"), "Patina Sky/sky.exe", b"MZ sky");
    put_ps3(&home.path("Photos"), "Racer", "Patina Racer", "BLES01234");
    home.add().await;
    let second = Some(json!({ "path": "Photos" }));
    let added = home.call(Method::POST, "/disks", second).await;
    assert_eq!(added.status(), StatusCode::CREATED);
    let state = &home.depot.state;
    let disks = store::disks(&state.pool).await.unwrap();
    // The first look at each asks for no name, and leaves that scan due.
    let first = disks.iter().find(|disk| disk.name == "Games").unwrap();
    let scanned = survey::scan(state, first, true).await.unwrap();
    assert_eq!(scanned, survey::Scanned::WithoutNames);
    assert!(home.paths("ready").await.is_empty());
    let kept = store::disk(&state.pool, "Games").await.unwrap().unwrap();
    assert!(kept.is_scan_due(0));
    assert!(survey::scan_round(state, disks.iter().collect()).await);
    home.import().await;
    assert_eq!(home.paths("imported").await, ["Patina Sky"]);
    assert!(home.path("Library/ps3/folder/Patina Racer").is_dir());
}
