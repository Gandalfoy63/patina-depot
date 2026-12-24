//! The shares tree: one level of folders at a time, never above the tree,
//! never through a link, and never a file's name. Everything here blocks.

use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant};

use patina_core::api::{FolderListing, FolderUse, LeftAloneReason, ShareFolder};

use super::files;
use super::protected;
use crate::config::Config;

const MAX_FOLDERS: usize = 500;
/// The quick look before a folder is added.
const LOOK_DEPTH: usize = 3;
const LOOK_ENTRIES: usize = 3000;
const LOOK_TIME: Duration = Duration::from_secs(4);

#[derive(Debug, thiserror::Error)]
pub enum ShareError {
    #[error("Set the shares folder first: the one folder that holds your shares.")]
    NoTree,
    #[error("This folder is not in the shares folder, or is a link.")]
    Outside,
    #[error("This folder is not there now. Its share may be asleep or not mounted.")]
    Away,
    #[error("The Depot may not read this folder.")]
    Unreadable,
    #[error("{0}")]
    Taken(String),
}

/// A folder the Depot uses, and what for.
#[derive(Debug, Clone)]
pub struct UsedFolder {
    pub path: PathBuf,
    pub usage: FolderUse,
}

/// The Depot's own folders, from its settings.
pub fn used_folders(config: &Config) -> Vec<UsedFolder> {
    let mut used: Vec<UsedFolder> = Vec::new();
    let mut add = |path: &Path, usage| {
        used.push(UsedFolder {
            path: path.to_owned(),
            usage,
        });
    };
    for path in &config.storage_paths {
        add(path, FolderUse::Library);
    }
    if let Some(import) = &config.import {
        if !config.storage_paths.contains(&import.released) {
            add(&import.released, FolderUse::Library);
        }
        add(&import.dir, FolderUse::Import);
        if let Some(tools) = &import.tools {
            add(tools, FolderUse::Tools);
        }
        if let Some(finished) = &import.finished {
            add(finished, FolderUse::Finished);
        }
    }
    if let Some(backup) = &config.backup {
        add(&backup.dir, FolderUse::Backup);
    }
    add(&config.data_dir, FolderUse::Data);
    used
}

/// A path as the page sends it: plain folder names, `/` between them.
pub fn clean_relative(path: &str) -> Result<PathBuf, ShareError> {
    let path = Path::new(path.trim_matches('/'));
    let is_plain = path
        .components()
        .all(|component| matches!(component, Component::Normal(_)));
    let has_control = path.to_string_lossy().chars().any(char::is_control);
    if !is_plain || has_control {
        return Err(ShareError::Outside);
    }
    Ok(path.components().collect())
}

/// Where a folder of the tree really is. Refuses links on the way: they
/// could lead anywhere.
pub fn resolve(tree: Option<&Path>, relative: &str) -> Result<PathBuf, ShareError> {
    let relative = clean_relative(relative)?;
    let tree = tree.ok_or(ShareError::NoTree)?;
    let tree = tree.canonicalize().map_err(|_| ShareError::Away)?;
    // Joining an empty path would add a slash.
    let wanted = if relative.as_os_str().is_empty() {
        tree
    } else {
        tree.join(relative)
    };
    match wanted.canonicalize() {
        Ok(real) if real != wanted => Err(ShareError::Outside),
        Ok(real) if real.is_dir() => Ok(real),
        Ok(_) => Err(ShareError::Outside),
        Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => {
            Err(ShareError::Unreadable)
        }
        Err(_) => Err(ShareError::Away),
    }
}

fn real(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_owned())
}

/// Why `folder` cannot be a disk, given what is used already. A folder
/// around the library is fine: the scan leaves the library out.
pub fn check_free(folder: &Path, used: &[UsedFolder]) -> Result<(), ShareError> {
    let identity = files::identity(folder);
    for other in used {
        let path = real(&other.path);
        let is_same = path == folder || (identity.is_some() && files::identity(&path) == identity);
        let is_inside = is_same || folder.starts_with(&path);
        let holds = !is_inside && path.starts_with(folder);
        let name = match &other.usage {
            FolderUse::Library => "the library".to_owned(),
            FolderUse::Tools => "the tools folder".to_owned(),
            FolderUse::Import => "the import folder".to_owned(),
            FolderUse::Finished => "the finished downloads folder".to_owned(),
            FolderUse::Backup => "the backup folder".to_owned(),
            FolderUse::Data => "the Depot's data folder".to_owned(),
            FolderUse::Disk { name } => format!("the disk {name}"),
        };
        if is_inside {
            return Err(ShareError::Taken(format!(
                "This folder is {name}, or is inside it. Choose another one."
            )));
        }
        if holds && other.usage != FolderUse::Library {
            return Err(ShareError::Taken(format!(
                "This folder holds {name}. Choose a folder that does not."
            )));
        }
    }
    Ok(())
}

fn describe(tree: &Path, path: &Path, used: &[UsedFolder]) -> Option<ShareFolder> {
    let relative = path.strip_prefix(tree).ok()?.to_str()?.to_owned();
    let name = path.file_name()?.to_str()?.to_owned();
    let is_readable = std::fs::read_dir(path).is_ok();
    let used_for = used
        .iter()
        .filter(|other| real(&other.path) == path)
        .map(|other| other.usage.clone())
        .collect();
    Some(ShareFolder {
        name,
        can_be_disk: is_readable && !relative.is_empty() && check_free(path, used).is_ok(),
        path: relative,
        full_path: path.to_str()?.to_owned(),
        is_readable,
        is_writable: files::is_writable(path),
        free_bytes: files::free_bytes(path).and_then(|bytes| i64::try_from(bytes).ok()),
        used_for,
    })
}

/// One level of the tree.
pub fn list(
    tree: Option<&Path>,
    relative: &str,
    used: &[UsedFolder],
) -> Result<FolderListing, ShareError> {
    let folder = resolve(tree, relative)?;
    let tree = resolve(tree, "")?;
    let entries = std::fs::read_dir(&folder).map_err(|error| match error.kind() {
        std::io::ErrorKind::PermissionDenied => ShareError::Unreadable,
        _ => ShareError::Away,
    })?;
    let mut paths: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        // The type of the entry itself: a link is never a folder here.
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter(|entry| !protected::is_hidden(&entry.file_name().to_string_lossy()))
        .map(|entry| entry.path())
        .collect();
    paths.sort_by_key(|path| path.to_string_lossy().to_lowercase());
    let is_truncated = paths.len() > MAX_FOLDERS;
    paths.truncate(MAX_FOLDERS);
    let parent = (folder != tree).then(|| {
        folder
            .parent()
            .and_then(|parent| parent.strip_prefix(&tree).ok())
            .map(|parent| parent.to_string_lossy().into_owned())
            .unwrap_or_default()
    });
    Ok(FolderListing {
        left_alone: if parent.is_some() {
            quick_look(&folder)
        } else {
            Vec::new()
        },
        folder: describe(&tree, &folder, used).ok_or(ShareError::Outside)?,
        parent,
        folders: paths
            .iter()
            .filter_map(|path| describe(&tree, path, used))
            .collect(),
        is_truncated,
    })
}

/// What the scan would leave alone, seen from the names near the top.
fn quick_look(folder: &Path) -> Vec<LeftAloneReason> {
    let started = Instant::now();
    let mut reasons = Vec::new();
    for entry in walkdir::WalkDir::new(folder)
        .min_depth(1)
        .max_depth(LOOK_DEPTH)
        .follow_links(false)
        .into_iter()
        .filter_entry(|entry| !protected::is_hidden(&entry.file_name().to_string_lossy()))
        .filter_map(Result::ok)
        .take(LOOK_ENTRIES)
    {
        if started.elapsed() > LOOK_TIME {
            break;
        }
        let name = entry.file_name().to_string_lossy();
        let reason = if entry.file_type().is_dir() {
            protected::folder_reason(&name)
        } else {
            protected::file_reason(&name)
        };
        if let Some(reason) = reason
            && !reasons.contains(&reason)
        {
            reasons.push(reason);
        }
    }
    reasons
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(root: &Path, path: &str) -> PathBuf {
        let path = root.join(path);
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    fn used(path: PathBuf, usage: FolderUse) -> UsedFolder {
        UsedFolder { path, usage }
    }

    #[test]
    fn stays_inside_the_tree() {
        let outer = tempfile::tempdir().unwrap();
        let tree = folder(outer.path(), "shares");
        folder(outer.path(), "private");
        folder(&tree, "nas/Games");
        for path in ["..", "nas/../..", "/etc/../..", "nas/./../../private"] {
            assert!(
                matches!(resolve(Some(&tree), path), Err(ShareError::Outside)),
                "{path}"
            );
        }
        assert!(matches!(
            resolve(Some(&tree), "nas/None"),
            Err(ShareError::Away)
        ));
        assert!(matches!(resolve(None, "nas"), Err(ShareError::NoTree)));
        assert!(resolve(Some(&tree), "nas/Games").is_ok());
        assert!(resolve(Some(&tree), "").is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn links_are_neither_listed_nor_followed() {
        let outer = tempfile::tempdir().unwrap();
        let tree = folder(outer.path(), "shares");
        let private = folder(outer.path(), "private/inside");
        std::os::unix::fs::symlink(&private, tree.join("link")).unwrap();
        folder(&tree, "nas");
        let listing = list(Some(&tree), "", &[]).unwrap();
        let names: Vec<_> = listing.folders.iter().map(|one| &one.name).collect();
        assert_eq!(names, ["nas"]);
        for path in ["link", "link/inside"] {
            assert!(resolve(Some(&tree), path).is_err(), "{path}");
        }
    }

    #[test]
    fn lists_folders_only_and_says_what_they_are_for() {
        let outer = tempfile::tempdir().unwrap();
        let tree = folder(outer.path(), "shares");
        let library = folder(&tree, "nas/Games/Released");
        folder(&tree, "nas/Games/Jeux-Switch/JKSV");
        std::fs::write(tree.join("nas/holiday.jpg"), b"x").unwrap();
        std::fs::write(tree.join("nas/Games/BOOT0"), b"x").unwrap();
        let used = [used(library, FolderUse::Library)];

        let listing = list(Some(&tree), "nas/", &used).unwrap();
        assert_eq!(listing.folder.path, "nas");
        assert_eq!(listing.parent.as_deref(), Some(""));
        assert_eq!(listing.folders.len(), 1);
        assert_eq!(listing.left_alone, [LeftAloneReason::ConsoleBackup]);

        let listing = list(Some(&tree), "nas/Games", &used).unwrap();
        let released = &listing.folders[1];
        assert_eq!(released.path, "nas/Games/Released");
        assert_eq!(released.used_for, [FolderUse::Library]);
        assert!(!released.can_be_disk);
        assert!(listing.folders[0].can_be_disk);
        // Around the library is fine.
        assert!(listing.folder.can_be_disk);
        assert!(!serde_json::to_string(&listing).unwrap().contains("BOOT0"));
    }

    #[test]
    fn a_disk_overlaps_nothing_but_may_hold_the_library() {
        let outer = tempfile::tempdir().unwrap();
        let tree = outer.path().canonicalize().unwrap();
        let games = folder(&tree, "games");
        let inside = folder(&tree, "games/one");
        for usage in [
            FolderUse::Tools,
            FolderUse::Import,
            FolderUse::Finished,
            FolderUse::Backup,
            FolderUse::Data,
            FolderUse::Disk {
                name: "other".to_owned(),
            },
        ] {
            let used = [used(inside.clone(), usage)];
            assert!(check_free(&games, &used).is_err());
            assert!(check_free(&inside, &used).is_err());
        }
        let library = [used(inside.clone(), FolderUse::Library)];
        assert!(check_free(&games, &library).is_ok());
        assert!(check_free(&inside, &library).is_err());
        assert!(check_free(&folder(&inside, "deeper"), &library).is_err());
        assert!(check_free(&folder(&tree, "games/two"), &library).is_ok());
    }
}
