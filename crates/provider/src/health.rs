//! Health alerts for the owner: raised when something needs attention,
//! cleared by the next check that finds it fixed.

use std::path::{Path, PathBuf};
use std::time::Duration;

use patina_core::api::{AlertKind, BackupStatus, HealthAlert, StorageHealth};
use sqlx::SqlitePool;

use crate::backup;
use crate::db::now_seconds;
use crate::state::AppState;

/// A disk counts as almost full below this share of free space.
const LOW_DISK_FREE_FRACTION: f64 = 0.05;
/// How often the backup schedule is checked.
const BACKUP_CHECK_INTERVAL: Duration = Duration::from_secs(10 * 60);
const SECONDS_PER_HOUR: i64 = 60 * 60;

fn kind_text(kind: AlertKind) -> &'static str {
    match kind {
        AlertKind::DiskLow => "disk_low",
        AlertKind::StorageUnavailable => "storage_unavailable",
        AlertKind::ScanFailed => "scan_failed",
        AlertKind::BackupFailed => "backup_failed",
        AlertKind::ImportFailed => "import_failed",
        AlertKind::SearchUnavailable => "search_unavailable",
        AlertKind::DownloaderUnavailable => "downloader_unavailable",
    }
}

pub(crate) fn parse_kind(text: &str) -> Option<AlertKind> {
    match text {
        "disk_low" => Some(AlertKind::DiskLow),
        "storage_unavailable" => Some(AlertKind::StorageUnavailable),
        "scan_failed" => Some(AlertKind::ScanFailed),
        "backup_failed" => Some(AlertKind::BackupFailed),
        "import_failed" => Some(AlertKind::ImportFailed),
        "search_unavailable" => Some(AlertKind::SearchUnavailable),
        "downloader_unavailable" => Some(AlertKind::DownloaderUnavailable),
        _ => None,
    }
}

/// Opens an alert unless the same one is already open.
pub async fn raise(pool: &SqlitePool, kind: AlertKind, subject: &str) -> Result<(), sqlx::Error> {
    let kind = kind_text(kind);
    let now = now_seconds();
    let inserted = sqlx::query!(
        "INSERT INTO alerts (kind, subject, raised_at) VALUES (?, ?, ?)
         ON CONFLICT (kind, subject) WHERE resolved_at IS NULL DO NOTHING",
        kind,
        subject,
        now
    )
    .execute(pool)
    .await?;
    if inserted.rows_affected() > 0 {
        tracing::warn!(kind, subject, "health alert raised");
    }
    Ok(())
}

pub async fn resolve(pool: &SqlitePool, kind: AlertKind, subject: &str) -> Result<(), sqlx::Error> {
    let kind = kind_text(kind);
    let now = now_seconds();
    sqlx::query!(
        "UPDATE alerts SET resolved_at = ? WHERE kind = ? AND subject = ? AND resolved_at IS NULL",
        now,
        kind,
        subject
    )
    .execute(pool)
    .await?;
    Ok(())
}

async fn set(
    pool: &SqlitePool,
    kind: AlertKind,
    subject: &str,
    is_raised: bool,
) -> Result<(), sqlx::Error> {
    if is_raised {
        raise(pool, kind, subject).await
    } else {
        resolve(pool, kind, subject).await
    }
}

pub async fn open_alerts(pool: &SqlitePool) -> Result<Vec<HealthAlert>, sqlx::Error> {
    let rows = sqlx::query!(
        r#"SELECT id AS "id!", kind, subject, raised_at FROM alerts
           WHERE resolved_at IS NULL ORDER BY raised_at DESC, id DESC"#
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .filter_map(|row| {
            Some(HealthAlert {
                id: row.id,
                kind: parse_kind(&row.kind)?,
                subject: row.subject,
                raised_at: row.raised_at,
            })
        })
        .collect())
}

/// Blocking: free and total space of the disk holding each path.
pub fn disk_health(paths: &[PathBuf]) -> Vec<StorageHealth> {
    let disks = sysinfo::Disks::new_with_refreshed_list()
        .map_err(|error| tracing::warn!(%error, "could not list disks"))
        .ok();
    paths
        .iter()
        .map(|path| {
            let disk = disks
                .iter()
                .flat_map(|disks| disks.iter())
                .filter(|disk| path.starts_with(disk.mount_point()))
                .max_by_key(|disk| disk.mount_point().as_os_str().len());
            StorageHealth {
                path: path.display().to_string(),
                is_available: path.is_dir(),
                free_bytes: disk
                    .map(|disk| i64::try_from(disk.available_space()).unwrap_or(i64::MAX)),
                total_bytes: disk.map(|disk| i64::try_from(disk.total_space()).unwrap_or(i64::MAX)),
            }
        })
        .collect()
}

pub fn is_disk_low(health: &StorageHealth) -> bool {
    match (health.free_bytes, health.total_bytes) {
        #[allow(
            clippy::cast_precision_loss,
            reason = "a share of the disk needs no precision"
        )]
        (Some(free), Some(total)) if total > 0 => {
            (free as f64) < (total as f64) * LOW_DISK_FREE_FRACTION
        }
        _ => false,
    }
}

/// After a scan: storage paths, the data disk and the scan's failures.
pub async fn check_after_scan(state: &AppState, has_failures: bool) -> Result<(), sqlx::Error> {
    let storage = state.config.storage_paths.clone();
    let data_dir = state.config.data_dir.clone();
    let checked = tokio::task::spawn_blocking(move || {
        (
            disk_health(&storage),
            disk_health(std::slice::from_ref(&data_dir)),
        )
    })
    .await;
    let Ok((storage, data)) = checked else {
        tracing::error!("the disk check thread failed");
        return Ok(());
    };
    for health in storage.iter().chain(&data) {
        let is_unavailable = !health.is_available;
        set(
            &state.pool,
            AlertKind::StorageUnavailable,
            &health.path,
            is_unavailable,
        )
        .await?;
        set(
            &state.pool,
            AlertKind::DiskLow,
            &health.path,
            is_disk_low(health),
        )
        .await?;
    }
    // Folders the owner took out of the settings.
    for alert in open_alerts(&state.pool).await? {
        let is_folder = matches!(
            alert.kind,
            AlertKind::StorageUnavailable | AlertKind::DiskLow
        );
        let is_used = storage
            .iter()
            .chain(&data)
            .any(|health| health.path == alert.subject);
        if is_folder && !is_used {
            resolve(&state.pool, alert.kind, &alert.subject).await?;
        }
    }
    set(&state.pool, AlertKind::ScanFailed, "", has_failures).await
}

pub fn backup_status(state: &AppState, last_backup_at: Option<i64>) -> BackupStatus {
    match &state.config.backup {
        Some(config) => BackupStatus {
            is_enabled: true,
            last_backup_at,
            interval_hours: config.interval_hours,
            keep: config.keep,
        },
        None => BackupStatus {
            is_enabled: false,
            last_backup_at: None,
            interval_hours: 0,
            keep: 0,
        },
    }
}

/// When the newest backup was made, or `None` without backups. Logs a
/// folder it cannot read.
pub async fn last_backup_at(backup_dir: &Path) -> Option<i64> {
    let folder = backup_dir.to_owned();
    match tokio::task::spawn_blocking(move || backup::latest(&folder)).await {
        Ok(Ok(latest)) => latest,
        Ok(Err(error)) => {
            tracing::warn!(%error, "could not read the backup folder");
            None
        }
        Err(error) => {
            tracing::error!(%error, "the backup folder thread failed");
            None
        }
    }
}

/// Makes a backup whenever the newest one is older than the interval, and
/// keeps only the newest ones. Runs for the life of the server.
pub async fn run_backup_schedule(state: AppState) {
    let Some(config) = state.config.backup.clone() else {
        return;
    };
    let interval_seconds = i64::from(config.interval_hours) * SECONDS_PER_HOUR;
    let mut ticker = tokio::time::interval(BACKUP_CHECK_INTERVAL);
    loop {
        // Only between backups, so one is never cut short.
        tokio::select! {
            _ = ticker.tick() => {}
            () = state.run.stopped() => return,
        }
        // The run before this one may still be making a backup, which then is
        // the newest.
        let _backing_up = tokio::select! {
            guard = backup::IN_PROGRESS.lock() => guard,
            () = state.run.stopped() => return,
        };
        let latest = last_backup_at(&config.dir).await;
        if latest.is_some_and(|latest| now_seconds() - latest < interval_seconds) {
            continue;
        }
        let outcome = backup::create(&state.pool, &state.config.data_dir, &config.dir).await;
        let is_failed = match outcome {
            Ok(folder) => {
                tracing::info!(folder = %folder.display(), "backup made");
                let backup_dir = config.dir.clone();
                let keep = usize::try_from(config.keep).unwrap_or(usize::MAX);
                match tokio::task::spawn_blocking(move || backup::prune(&backup_dir, keep)).await {
                    Ok(Ok(removed)) if removed > 0 => {
                        tracing::info!(removed, "old backups deleted")
                    }
                    Ok(Ok(_)) => {}
                    Ok(Err(error)) => tracing::warn!(%error, "could not delete old backups"),
                    Err(error) => tracing::error!(%error, "the backup pruning thread failed"),
                }
                false
            }
            Err(error) => {
                tracing::error!(%error, "backup failed");
                true
            }
        };
        if let Err(error) = set(&state.pool, AlertKind::BackupFailed, "", is_failed).await {
            tracing::error!(%error, "could not record the backup outcome");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn health(free: i64, total: i64) -> StorageHealth {
        StorageHealth {
            path: "/games".to_owned(),
            is_available: true,
            free_bytes: Some(free),
            total_bytes: Some(total),
        }
    }

    #[test]
    fn a_disk_is_low_under_five_percent_free() {
        assert!(is_disk_low(&health(4, 100)));
        assert!(!is_disk_low(&health(5, 100)));
        assert!(
            !is_disk_low(&health(0, 0)),
            "an unknown size is not an alert"
        );
    }

    #[tokio::test]
    async fn an_alert_opens_once_and_clears_when_fixed() {
        let data = tempfile::tempdir().unwrap();
        let pool = crate::db::open(data.path()).await.unwrap();

        raise(&pool, AlertKind::DiskLow, "/games").await.unwrap();
        raise(&pool, AlertKind::DiskLow, "/games").await.unwrap();
        raise(&pool, AlertKind::ScanFailed, "").await.unwrap();
        let open = open_alerts(&pool).await.unwrap();
        assert_eq!(open.len(), 2);

        resolve(&pool, AlertKind::DiskLow, "/games").await.unwrap();
        let open = open_alerts(&pool).await.unwrap();
        assert_eq!(open.len(), 1);
        assert_eq!(open[0].kind, AlertKind::ScanFailed);

        raise(&pool, AlertKind::DiskLow, "/games").await.unwrap();
        assert_eq!(
            open_alerts(&pool).await.unwrap().len(),
            2,
            "it can open again later"
        );
    }
}
