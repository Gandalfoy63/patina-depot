//! Backups of the database and the TLS identity (never the game files).
//!
//! A backup is a folder `depot-backup-<unix seconds>` holding `depot.db` (a
//! consistent copy made with `VACUUM INTO`, safe while the Depot runs), the
//! self-signed certificate files when there are any, and `manifest.json` with
//! a BLAKE3 checksum per file. It is written as `<name>.partial` and renamed
//! when complete, so a half-written backup never counts. Restoring keeps the
//! certificate, so linked launchers still trust the Depot.

use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

use crate::db::{self, DATABASE_FILE};
use crate::tls;

const BACKUP_PREFIX: &str = "depot-backup-";
const PARTIAL_SUFFIX: &str = ".partial";
const MANIFEST_FILE: &str = "manifest.json";
const LOCK_FILE: &str = "depot.lock";
const BEFORE_RESTORE_PREFIX: &str = "before-restore-";
const MANIFEST_VERSION: u32 = 1;
const READ_BUFFER_BYTES: usize = 64 * 1024;
/// An unfinished backup younger than this may still be under way, in another
/// process such as `patina-depot backup now`.
const UNFINISHED_SECONDS: i64 = 24 * 60 * 60;
/// SQLite files next to the database while it is open in WAL mode.
const DATABASE_SIDE_FILES: [&str; 2] = ["-wal", "-shm"];

/// Held while the Depot makes a backup and deletes old ones. For the whole
/// process: a slow one can outlast the run that started it.
pub static IN_PROGRESS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[derive(Debug, thiserror::Error)]
pub enum BackupError {
    #[error("{action} {path}: {source}")]
    Io {
        action: &'static str,
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("could not copy the database: {0}")]
    Database(#[from] sqlx::Error),
    #[error("{0} is not a Patina Depot backup: its manifest is missing or not valid")]
    NotABackup(PathBuf),
    #[error("{0} is damaged: a file is missing or its checksum does not match")]
    Damaged(PathBuf),
    #[error("the Depot is running on this data folder: stop it, then restore")]
    DepotRunning,
}

fn io<'path>(
    action: &'static str,
    path: &'path Path,
) -> impl FnOnce(std::io::Error) -> BackupError + 'path {
    move |source| BackupError::Io {
        action,
        path: path.to_owned(),
        source,
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct Manifest {
    version: u32,
    created_at: i64,
    depot_version: String,
    files: Vec<ManifestFile>,
}

#[derive(Debug, Serialize, Deserialize)]
struct ManifestFile {
    /// Relative to the backup folder, '/' separated.
    path: String,
    blake3: String,
}

/// The only files a backup may hold: a manifest naming anything else is
/// refused, so a crafted backup cannot write elsewhere on restore.
fn allowed_files() -> Vec<String> {
    let mut files = vec![DATABASE_FILE.to_owned()];
    files.extend(
        tls::SELF_SIGNED_FILES
            .iter()
            .map(|name| format!("{}/{name}", tls::TLS_DIR)),
    );
    files
}

/// Holds the data folder for as long as it lives: the server takes it at
/// start, restore takes it before touching anything.
pub struct DataLock {
    _file: File,
}

pub fn lock_data_dir(data_dir: &Path) -> Result<DataLock, BackupError> {
    let path = data_dir.join(LOCK_FILE);
    let file = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&path)
        .map_err(io("could not open", &path))?;
    match file.try_lock() {
        Ok(()) => Ok(DataLock { _file: file }),
        Err(std::fs::TryLockError::WouldBlock) => Err(BackupError::DepotRunning),
        Err(std::fs::TryLockError::Error(error)) => Err(io("could not lock", &path)(error)),
    }
}

fn blake3_file(path: &Path) -> Result<String, BackupError> {
    let mut file = File::open(path).map_err(io("could not read", path))?;
    let mut hasher = blake3::Hasher::new();
    let mut buffer = vec![0; READ_BUFFER_BYTES];
    loop {
        let read = file.read(&mut buffer).map_err(io("could not read", path))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hasher.finalize().to_hex().to_string())
}

/// Makes one backup in `backup_dir` and returns its folder.
pub async fn create(
    pool: &SqlitePool,
    data_dir: &Path,
    backup_dir: &Path,
) -> Result<PathBuf, BackupError> {
    let created_at = db::now_seconds();
    let name = format!("{BACKUP_PREFIX}{created_at}");
    let partial = backup_dir.join(format!("{name}{PARTIAL_SUFFIX}"));
    let finished = backup_dir.join(&name);
    {
        let partial = partial.clone();
        tokio::task::spawn_blocking(move || {
            std::fs::create_dir_all(&partial).map_err(io("could not create", &partial))
        })
        .await
        .map_err(|error| io("could not create", backup_dir)(std::io::Error::other(error)))??;
    }

    let database_copy = partial.join(DATABASE_FILE);
    let target = database_copy.to_string_lossy().into_owned();
    // VACUUM INTO writes a consistent snapshot even while other connections write.
    sqlx::query("VACUUM INTO ?")
        .bind(target)
        .execute(pool)
        .await?;

    let data_dir = data_dir.to_owned();
    tokio::task::spawn_blocking(move || {
        let mut files = vec![ManifestFile {
            path: DATABASE_FILE.to_owned(),
            blake3: blake3_file(&database_copy)?,
        }];
        let tls_source = data_dir.join(tls::TLS_DIR);
        if tls_source.is_dir() {
            let tls_target = partial.join(tls::TLS_DIR);
            std::fs::create_dir_all(&tls_target).map_err(io("could not create", &tls_target))?;
            for file_name in tls::SELF_SIGNED_FILES {
                let source = tls_source.join(file_name);
                if !source.is_file() {
                    continue;
                }
                let target = tls_target.join(file_name);
                std::fs::copy(&source, &target).map_err(io("could not copy", &source))?;
                files.push(ManifestFile {
                    path: format!("{}/{file_name}", tls::TLS_DIR),
                    blake3: blake3_file(&target)?,
                });
            }
        }
        let manifest = Manifest {
            version: MANIFEST_VERSION,
            created_at,
            depot_version: env!("CARGO_PKG_VERSION").to_owned(),
            files,
        };
        let manifest_path = partial.join(MANIFEST_FILE);
        let text = serde_json::to_string_pretty(&manifest).expect("the manifest serializes");
        std::fs::write(&manifest_path, text).map_err(io("could not write", &manifest_path))?;
        std::fs::rename(&partial, &finished).map_err(io("could not finish", &finished))?;
        Ok(finished)
    })
    .await
    .map_err(|error| io("could not finish", backup_dir)(std::io::Error::other(error)))?
}

/// Complete backups in `backup_dir`, oldest first.
fn list(backup_dir: &Path) -> Result<Vec<(i64, PathBuf)>, BackupError> {
    let entries = match std::fs::read_dir(backup_dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(io("could not list", backup_dir)(error)),
    };
    let mut backups: Vec<(i64, PathBuf)> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name().to_str()?.to_owned();
            let seconds = name.strip_prefix(BACKUP_PREFIX)?.parse::<i64>().ok()?;
            entry.path().is_dir().then(|| (seconds, entry.path()))
        })
        .collect();
    backups.sort();
    Ok(backups)
}

/// Whether an unfinished backup may still be written.
fn is_recent_partial(name: &str) -> bool {
    name.strip_prefix(BACKUP_PREFIX)
        .and_then(|rest| rest.strip_suffix(PARTIAL_SUFFIX))
        .and_then(|seconds| seconds.parse::<i64>().ok())
        .is_some_and(|started| (0..UNFINISHED_SECONDS).contains(&(db::now_seconds() - started)))
}

/// Deletes all but the newest `keep` backups, and older ones that never
/// finished. Blocking.
pub fn prune(backup_dir: &Path, keep: usize) -> Result<usize, BackupError> {
    let mut removed = 0;
    if let Ok(entries) = std::fs::read_dir(backup_dir) {
        for entry in entries.filter_map(Result::ok) {
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            let is_partial = name.starts_with(BACKUP_PREFIX) && name.ends_with(PARTIAL_SUFFIX);
            if is_partial && !is_recent_partial(name) {
                let path = entry.path();
                std::fs::remove_dir_all(&path).map_err(io("could not delete", &path))?;
                removed += 1;
            }
        }
    }
    let backups = list(backup_dir)?;
    let excess = backups.len().saturating_sub(keep);
    for (_, path) in backups.into_iter().take(excess) {
        std::fs::remove_dir_all(&path).map_err(io("could not delete", &path))?;
        removed += 1;
    }
    Ok(removed)
}

/// When the newest complete backup was made. Blocking.
pub fn latest(backup_dir: &Path) -> Result<Option<i64>, BackupError> {
    Ok(list(backup_dir)?.last().map(|(seconds, _)| *seconds))
}

/// Reads a backup's manifest and checks every file against it. Blocking.
fn verify(backup: &Path) -> Result<Manifest, BackupError> {
    let manifest_path = backup.join(MANIFEST_FILE);
    let text = std::fs::read_to_string(&manifest_path)
        .map_err(|_| BackupError::NotABackup(backup.to_owned()))?;
    let manifest: Manifest =
        serde_json::from_str(&text).map_err(|_| BackupError::NotABackup(backup.to_owned()))?;
    let allowed = allowed_files();
    let has_database = manifest.files.iter().any(|file| file.path == DATABASE_FILE);
    if manifest.version != MANIFEST_VERSION
        || !has_database
        || manifest
            .files
            .iter()
            .any(|file| !allowed.contains(&file.path))
    {
        return Err(BackupError::NotABackup(backup.to_owned()));
    }
    for file in &manifest.files {
        let path = backup.join(&file.path);
        let is_regular = std::fs::symlink_metadata(&path).is_ok_and(|metadata| metadata.is_file());
        if !is_regular || blake3_file(&path)? != file.blake3 {
            return Err(BackupError::Damaged(backup.to_owned()));
        }
    }
    Ok(manifest)
}

/// Replaces the data folder's database and certificate with a backup's.
/// The current ones move to `before-restore-<unix seconds>` first. Blocking;
/// refuses while a Depot runs on `data_dir`.
pub fn restore(backup: &Path, data_dir: &Path) -> Result<PathBuf, BackupError> {
    let manifest = verify(backup)?;
    std::fs::create_dir_all(data_dir).map_err(io("could not create", data_dir))?;
    let _lock = lock_data_dir(data_dir)?;

    let aside = data_dir.join(format!("{BEFORE_RESTORE_PREFIX}{}", db::now_seconds()));
    std::fs::create_dir_all(&aside).map_err(io("could not create", &aside))?;
    let mut current: Vec<String> = vec![DATABASE_FILE.to_owned()];
    current.extend(
        DATABASE_SIDE_FILES
            .iter()
            .map(|suffix| format!("{DATABASE_FILE}{suffix}")),
    );
    current.push(tls::TLS_DIR.to_owned());
    for name in current {
        let source = data_dir.join(&name);
        if source.exists() {
            let target = aside.join(&name);
            std::fs::rename(&source, &target).map_err(io("could not move", &source))?;
        }
    }

    for file in &manifest.files {
        let source = backup.join(&file.path);
        let target = data_dir.join(&file.path);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(io("could not create", parent))?;
        }
        std::fs::copy(&source, &target).map_err(io("could not copy", &source))?;
        if file.path.ends_with(tls::KEY_FILE) {
            restrict_to_owner(&target)?;
        }
    }
    Ok(aside)
}

fn restrict_to_owner(path: &Path) -> Result<(), BackupError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        const OWNER_ONLY: u32 = 0o600;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(OWNER_ONLY))
            .map_err(io("could not protect", path))?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn depot_with_data(data_dir: &Path) -> SqlitePool {
        let pool = db::open(data_dir).await.unwrap();
        sqlx::query(
            "INSERT INTO users (username, display_name, created_at) VALUES ('sam', 'Sam', 1)",
        )
        .execute(&pool)
        .await
        .unwrap();
        tls::ensure_self_signed(data_dir).unwrap();
        pool
    }

    #[tokio::test]
    async fn backs_up_and_restores_the_database_and_certificate() {
        let data = tempfile::tempdir().unwrap();
        let backups = tempfile::tempdir().unwrap();
        let pool = depot_with_data(data.path()).await;
        let fingerprint = tls::ensure_self_signed(data.path()).unwrap().fingerprint;

        let backup = create(&pool, data.path(), backups.path()).await.unwrap();
        sqlx::query("DELETE FROM users")
            .execute(&pool)
            .await
            .unwrap();
        pool.close().await;

        let restored_data = tempfile::tempdir().unwrap();
        restore(&backup, restored_data.path()).unwrap();
        let restored = db::open(restored_data.path()).await.unwrap();
        let users: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users")
            .fetch_one(&restored)
            .await
            .unwrap();
        assert_eq!(users, 1);
        let restored_tls = tls::ensure_self_signed(restored_data.path()).unwrap();
        assert_eq!(
            restored_tls.fingerprint, fingerprint,
            "launchers keep trusting it"
        );
    }

    #[tokio::test]
    async fn restore_moves_the_current_data_aside() {
        let data = tempfile::tempdir().unwrap();
        let backups = tempfile::tempdir().unwrap();
        let pool = depot_with_data(data.path()).await;
        let backup = create(&pool, data.path(), backups.path()).await.unwrap();
        pool.close().await;

        let aside = restore(&backup, data.path()).unwrap();
        assert!(aside.join(DATABASE_FILE).is_file());
        assert!(aside.join(tls::TLS_DIR).is_dir());
        assert!(data.path().join(DATABASE_FILE).is_file());
    }

    #[tokio::test]
    async fn refuses_a_damaged_backup_before_touching_anything() {
        let data = tempfile::tempdir().unwrap();
        let backups = tempfile::tempdir().unwrap();
        let pool = depot_with_data(data.path()).await;
        let backup = create(&pool, data.path(), backups.path()).await.unwrap();
        pool.close().await;
        std::fs::write(backup.join(DATABASE_FILE), b"not a database").unwrap();

        let target = tempfile::tempdir().unwrap();
        let error = restore(&backup, target.path()).unwrap_err();
        assert!(matches!(error, BackupError::Damaged(_)));
        assert!(!target.path().join(DATABASE_FILE).exists());
    }

    #[test]
    fn refuses_a_manifest_naming_other_files() {
        let backup = tempfile::tempdir().unwrap();
        let manifest = Manifest {
            version: MANIFEST_VERSION,
            created_at: 1,
            depot_version: "0".to_owned(),
            files: vec![
                ManifestFile {
                    path: DATABASE_FILE.to_owned(),
                    blake3: String::new(),
                },
                ManifestFile {
                    path: "../outside".to_owned(),
                    blake3: String::new(),
                },
            ],
        };
        std::fs::write(
            backup.path().join(MANIFEST_FILE),
            serde_json::to_string(&manifest).unwrap(),
        )
        .unwrap();
        let target = tempfile::tempdir().unwrap();
        let error = restore(backup.path(), target.path()).unwrap_err();
        assert!(matches!(error, BackupError::NotABackup(_)));
    }

    #[test]
    fn refuses_a_folder_without_a_manifest() {
        let backup = tempfile::tempdir().unwrap();
        let target = tempfile::tempdir().unwrap();
        assert!(matches!(
            restore(backup.path(), target.path()).unwrap_err(),
            BackupError::NotABackup(_)
        ));
    }

    #[test]
    fn refuses_to_restore_while_the_depot_runs() {
        let data = tempfile::tempdir().unwrap();
        let _running = lock_data_dir(data.path()).unwrap();
        assert!(matches!(
            lock_data_dir(data.path()),
            Err(BackupError::DepotRunning)
        ));
    }

    #[test]
    fn keeps_the_newest_backups_and_drops_unfinished_ones() {
        let folder = tempfile::tempdir().unwrap();
        for seconds in [100, 200, 300, 400] {
            std::fs::create_dir(folder.path().join(format!("{BACKUP_PREFIX}{seconds}"))).unwrap();
        }
        std::fs::create_dir(
            folder
                .path()
                .join(format!("{BACKUP_PREFIX}500{PARTIAL_SUFFIX}")),
        )
        .unwrap();
        std::fs::create_dir(folder.path().join("not-a-backup")).unwrap();
        // Another process may be writing this one.
        let under_way = folder.path().join(format!(
            "{BACKUP_PREFIX}{}{PARTIAL_SUFFIX}",
            db::now_seconds()
        ));
        std::fs::create_dir(&under_way).unwrap();

        assert_eq!(prune(folder.path(), 2).unwrap(), 3);
        let left: Vec<i64> = list(folder.path())
            .unwrap()
            .into_iter()
            .map(|(seconds, _)| seconds)
            .collect();
        assert_eq!(left, vec![300, 400]);
        assert!(folder.path().join("not-a-backup").is_dir());
        assert!(under_way.is_dir());
        assert_eq!(latest(folder.path()).unwrap(), Some(400));
    }
}
