//! The Depot's game library: scans, review status, checksums, visibility.

pub mod discover;
pub mod executables;

use std::collections::{HashMap, HashSet};
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use patina_core::api::{GameStatus, MatchKind};
use patina_core::platform::Platform;
use patina_importers::dat;
use sqlx::SqlitePool;

use crate::db::now_seconds;
use crate::state::AppState;
use discover::{DatIndex, FoundGame};

/// DAT files (No-Intro, Redump) the owner drops in the data folder.
pub const DAT_DIR: &str = "dats";
/// Files hashed per batch before progress is saved.
const HASH_BATCH: i64 = 64;

/// What the dashboard shows about scans and hashing.
#[derive(Debug, Default)]
pub struct LibraryActivity {
    pub is_scanning: AtomicBool,
    pub last_scan_at: Mutex<Option<i64>>,
    pub failures: Mutex<Vec<String>>,
    pub is_hashing: AtomicBool,
}

pub fn status_text(status: GameStatus) -> &'static str {
    match status {
        GameStatus::Review => "review",
        GameStatus::Ready => "ready",
    }
}

pub fn parse_status(text: &str) -> GameStatus {
    if text == "ready" {
        GameStatus::Ready
    } else {
        GameStatus::Review
    }
}

pub fn match_text(kind: MatchKind) -> &'static str {
    match kind {
        MatchKind::Hash => "hash",
        MatchKind::Manual => "manual",
        MatchKind::Title => "title",
    }
}

pub fn parse_match(text: &str) -> MatchKind {
    match text {
        "hash" => MatchKind::Hash,
        "manual" => MatchKind::Manual,
        _ => MatchKind::Title,
    }
}

pub fn parse_platform(folder: &str) -> Platform {
    Platform::from_folder(folder).unwrap_or(Platform::Pc)
}

/// Blocking: reads every DAT in `<data>/dats`. A broken DAT is skipped.
pub fn load_dats(data_dir: &Path) -> (DatIndex, Vec<String>) {
    let mut dats = Vec::new();
    let mut failures = Vec::new();
    let Ok(entries) = std::fs::read_dir(data_dir.join(DAT_DIR)) else {
        return (DatIndex::default(), failures);
    };
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        let is_dat = path.extension().is_some_and(|extension| {
            extension.eq_ignore_ascii_case("dat") || extension.eq_ignore_ascii_case("xml")
        });
        if !is_dat {
            continue;
        }
        let parsed = std::fs::File::open(&path)
            .map_err(|error| error.to_string())
            .and_then(|file| dat::parse(BufReader::new(file)).map_err(|error| error.to_string()));
        match parsed {
            Ok(parsed) => dats.push(parsed),
            Err(error) => failures.push(format!("{}: {error}", path.display())),
        }
    }
    (DatIndex::new(&dats), failures)
}

/// The `kind` of a row that is a game; other rows hold system files.
pub const GAME_KIND: &str = "game";

/// Scans every storage path, then hashes new or changed files. Only one scan
/// runs at a time; a second call while one runs returns `false`.
pub async fn scan(state: &AppState) -> bool {
    if state.library.is_scanning.swap(true, Ordering::SeqCst) {
        return false;
    }
    let result = scan_inner(state).await;
    if let Err(error) = &result {
        tracing::error!(%error, "library scan failed");
    }
    *state.library.last_scan_at.lock().expect("never poisoned") = Some(now_seconds());
    state.library.is_scanning.store(false, Ordering::SeqCst);
    let has_failures = result.is_err()
        || !state
            .library
            .failures
            .lock()
            .expect("never poisoned")
            .is_empty();
    if let Err(error) = crate::health::check_after_scan(state, has_failures).await {
        tracing::error!(%error, "could not record the health check");
    }
    let hashing_state = state.clone();
    tokio::spawn(async move { hash_pending(&hashing_state).await });
    true
}

async fn scan_inner(state: &AppState) -> Result<(), sqlx::Error> {
    let data_dir = state.config.data_dir.clone();
    let roots = state.config.storage_paths.clone();
    let results = tokio::task::spawn_blocking(move || {
        let (dats, mut failures) = load_dats(&data_dir);
        let mut found = Vec::new();
        for root in roots {
            if !root.is_dir() {
                failures.push(format!("{}: not available", root.display()));
                continue;
            }
            let discovery = discover::discover(&root, &dats);
            failures.extend(discovery.failures);
            found.push((root, discovery.games));
        }
        (found, failures)
    })
    .await;
    let (found, failures) = match results {
        Ok(results) => results,
        Err(error) => {
            tracing::error!(%error, "the scan thread failed");
            return Ok(());
        }
    };
    let mut seen_roots = Vec::new();
    for (root, games) in &found {
        merge(&state.pool, root, games).await?;
        seen_roots.push(root.display().to_string());
    }
    tracing::info!(
        games = found.iter().map(|(_, games)| games.len()).sum::<usize>(),
        failures = failures.len(),
        "library scan finished"
    );
    *state.library.failures.lock().expect("never poisoned") = failures;
    Ok(())
}

/// Brings the database in line with one storage path's scan. Games no
/// longer found are marked missing, never deleted: a drive may be unplugged.
pub async fn merge(pool: &SqlitePool, root: &Path, games: &[FoundGame]) -> Result<(), sqlx::Error> {
    let root_text = root.display().to_string();
    let now = now_seconds();
    let mut transaction = pool.begin().await?;
    let existing = sqlx::query!(
        r#"SELECT id AS "id!", source_key FROM games WHERE storage_path = ?"#,
        root_text
    )
    .fetch_all(&mut *transaction)
    .await?;
    let mut by_key: HashMap<String, String> = existing
        .into_iter()
        .map(|row| (row.source_key, row.id))
        .collect();

    let mut found_ids = HashSet::new();
    for game in games {
        let platform = game.platform.info().folder;
        let id = match by_key.remove(&game.source_key) {
            Some(id) => {
                sqlx::query!(
                    "UPDATE games SET folder = ?, is_missing = 0, updated_at = ? WHERE id = ?",
                    game.folder,
                    now,
                    id
                )
                .execute(&mut *transaction)
                .await?;
                id
            }
            None => {
                let id = game
                    .manifest_id
                    .clone()
                    .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
                let status = match game.match_kind {
                    MatchKind::Hash | MatchKind::Manual => GameStatus::Ready,
                    MatchKind::Title => GameStatus::Review,
                };
                // A PC game cannot be ready without an executable.
                let status = if game.platform == Platform::Pc && game.executable.is_none() {
                    GameStatus::Review
                } else {
                    status
                };
                let status = status_text(status);
                let match_kind = match_text(game.match_kind);
                let kind = game
                    .system_kind
                    .map_or(GAME_KIND, patina_core::system::SystemFileKind::as_text);
                let arguments = serde_json::to_string(&game.arguments).expect("strings serialize");
                let setup = game
                    .setup
                    .as_ref()
                    .map(|setup| serde_json::to_string(setup).expect("setup serializes"));
                let inserted = sqlx::query!(
                    "INSERT INTO games (id, title, platform, format, storage_path, folder, source_key, version,
                         executable, arguments, setup, status, match_kind, kind, added_at, updated_at)
                     VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
                     ON CONFLICT (id) DO NOTHING",
                    id,
                    game.title,
                    platform,
                    game.format,
                    root_text,
                    game.folder,
                    game.source_key,
                    game.version,
                    game.executable,
                    arguments,
                    setup,
                    status,
                    match_kind,
                    kind,
                    now,
                    now
                )
                .execute(&mut *transaction)
                .await?;
                if inserted.rows_affected() == 0 {
                    // The same manifest id in two places: a copied folder.
                    tracing::warn!(folder = %game.folder, "skipping a copy of a game already in the library");
                    continue;
                }
                id
            }
        };
        merge_files(&mut transaction, &id, game).await?;
        found_ids.insert(id);
    }
    for missing_id in by_key.into_values() {
        sqlx::query!(
            "UPDATE games SET is_missing = 1, updated_at = ? WHERE id = ? AND is_missing = 0",
            now,
            missing_id
        )
        .execute(&mut *transaction)
        .await?;
    }
    transaction.commit().await
}

async fn merge_files(
    transaction: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    game_id: &str,
    game: &FoundGame,
) -> Result<(), sqlx::Error> {
    let existing = sqlx::query!(
        "SELECT path, size_bytes, modified_at FROM game_files WHERE game_id = ?",
        game_id
    )
    .fetch_all(&mut **transaction)
    .await?;
    let known: HashMap<String, (i64, i64)> = existing
        .into_iter()
        .map(|row| (row.path, (row.size_bytes, row.modified_at)))
        .collect();
    let current: HashSet<&str> = game.files.iter().map(|file| file.path.as_str()).collect();
    for path in known.keys().filter(|path| !current.contains(path.as_str())) {
        sqlx::query!(
            "DELETE FROM game_files WHERE game_id = ? AND path = ?",
            game_id,
            path
        )
        .execute(&mut **transaction)
        .await?;
    }
    for file in &game.files {
        let size = i64::try_from(file.size_bytes).unwrap_or(i64::MAX);
        if known.get(&file.path) == Some(&(size, file.modified_at)) {
            continue;
        }
        // New or changed: the checksum is computed again.
        sqlx::query!(
            "INSERT INTO game_files (game_id, path, size_bytes, modified_at, blake3) VALUES (?, ?, ?, ?, NULL)
             ON CONFLICT (game_id, path) DO UPDATE SET size_bytes = excluded.size_bytes,
                 modified_at = excluded.modified_at, blake3 = NULL",
            game_id,
            file.path,
            size,
            file.modified_at
        )
        .execute(&mut **transaction)
        .await?;
    }
    Ok(())
}

/// Absolute path of a game file, checked to be a regular file inside the
/// game folder after resolving links.
pub fn resolve_file(storage_path: &str, folder: &str, path: &str) -> Option<PathBuf> {
    if !patina_core::manifest::is_contained_relative_path(path) {
        return None;
    }
    let game_dir = Path::new(storage_path).join(folder).canonicalize().ok()?;
    let full = game_dir.join(path).canonicalize().ok()?;
    let is_inside = full.starts_with(&game_dir);
    (is_inside && full.is_file()).then_some(full)
}

/// Blocking: BLAKE3 of a whole file, streamed.
fn blake3_file(path: &Path) -> std::io::Result<String> {
    let mut hasher = blake3::Hasher::new();
    hasher.update_reader(std::fs::File::open(path)?)?;
    Ok(hasher.finalize().to_hex().to_string())
}

/// Hashes every file without a checksum, one at a time in the background.
pub async fn hash_pending(state: &AppState) {
    if state.library.is_hashing.swap(true, Ordering::SeqCst) {
        return;
    }
    if let Err(error) = hash_loop(state).await {
        tracing::error!(%error, "hashing stopped");
    }
    state.library.is_hashing.store(false, Ordering::SeqCst);
}

async fn hash_loop(state: &AppState) -> Result<(), sqlx::Error> {
    let mut failed: HashSet<(String, String)> = HashSet::new();
    loop {
        let batch = sqlx::query!(
            r#"SELECT f.game_id, f.path, f.size_bytes, f.modified_at, g.storage_path, g.folder
               FROM game_files f JOIN games g ON g.id = f.game_id
               WHERE f.blake3 IS NULL AND g.is_missing = 0
               ORDER BY g.status = 'ready' DESC, f.size_bytes
               LIMIT ?"#,
            HASH_BATCH
        )
        .fetch_all(&state.pool)
        .await?;
        let batch: Vec<_> = batch
            .into_iter()
            .filter(|row| !failed.contains(&(row.game_id.clone(), row.path.clone())))
            .collect();
        if batch.is_empty() {
            return Ok(());
        }
        for row in batch {
            let Some(full) = resolve_file(&row.storage_path, &row.folder, &row.path) else {
                failed.insert((row.game_id, row.path));
                continue;
            };
            let hashed = tokio::task::spawn_blocking(move || blake3_file(&full)).await;
            match hashed {
                Ok(Ok(hex)) => {
                    // Only if the file did not change while it was hashed.
                    sqlx::query!(
                        "UPDATE game_files SET blake3 = ? WHERE game_id = ? AND path = ? AND size_bytes = ? AND modified_at = ?",
                        hex,
                        row.game_id,
                        row.path,
                        row.size_bytes,
                        row.modified_at
                    )
                    .execute(&state.pool)
                    .await?;
                }
                Ok(Err(error)) => {
                    tracing::warn!(%error, path = %row.path, "could not hash a game file");
                    failed.insert((row.game_id, row.path));
                }
                Err(error) => {
                    tracing::error!(%error, "hashing thread failed");
                    failed.insert((row.game_id, row.path));
                }
            }
        }
    }
}

/// True when the user may see the game: ready, present, fully hashed, and
/// allowed for this user.
pub async fn is_visible(
    pool: &SqlitePool,
    user_id: i64,
    game_id: &str,
) -> Result<bool, sqlx::Error> {
    let visible = sqlx::query_scalar!(
        r#"SELECT EXISTS (
             SELECT 1 FROM games g, users u
             WHERE g.id = ? AND u.id = ? AND g.kind = 'game'
               AND g.status = 'ready' AND g.is_missing = 0
               AND NOT EXISTS (SELECT 1 FROM game_files f WHERE f.game_id = g.id AND f.blake3 IS NULL)
               AND EXISTS (SELECT 1 FROM game_files f WHERE f.game_id = g.id)
               AND (u.can_see_all_games = 1
                    OR EXISTS (SELECT 1 FROM user_games ug WHERE ug.user_id = u.id AND ug.game_id = g.id))
           ) AS "visible!: bool""#,
        game_id,
        user_id
    )
    .fetch_one(pool)
    .await?;
    Ok(visible)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::test_pool;

    fn write(path: &Path, bytes: &[u8]) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    async fn scan_root(pool: &SqlitePool, root: &Path) {
        let discovery = discover::discover(root, &DatIndex::default());
        merge(pool, root, &discovery.games).await.unwrap();
    }

    #[tokio::test]
    async fn rescans_keep_ids_and_mark_missing_games() {
        let pool = test_pool().await;
        let root = tempfile::tempdir().unwrap();
        write(&root.path().join("pc/native/Quest/quest.exe"), b"MZ");
        write(&root.path().join("gba/gba/Patina.gba"), b"rom");
        scan_root(&pool, root.path()).await;
        let first: Vec<(String, String)> =
            sqlx::query_as("SELECT id, status FROM games ORDER BY source_key")
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(first.len(), 2);
        assert!(first.iter().all(|(_, status)| status == "review"));

        std::fs::remove_dir_all(root.path().join("pc")).unwrap();
        scan_root(&pool, root.path()).await;
        let second: Vec<(String, bool)> =
            sqlx::query_as("SELECT id, is_missing FROM games ORDER BY source_key")
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(second[0].0, first[0].0);
        assert!(!second[0].1, "the ROM is still there");
        assert!(second[1].1, "the PC game is marked missing");
    }

    #[tokio::test]
    async fn changed_files_lose_their_checksum() {
        let pool = test_pool().await;
        let root = tempfile::tempdir().unwrap();
        let rom = root.path().join("gba/gba/Patina.gba");
        write(&rom, b"rom");
        scan_root(&pool, root.path()).await;
        sqlx::query("UPDATE game_files SET blake3 = 'abc'")
            .execute(&pool)
            .await
            .unwrap();

        scan_root(&pool, root.path()).await;
        let kept: Option<String> = sqlx::query_scalar("SELECT blake3 FROM game_files")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(kept.as_deref(), Some("abc"));

        write(&rom, b"a longer rom");
        scan_root(&pool, root.path()).await;
        let reset: Option<String> = sqlx::query_scalar("SELECT blake3 FROM game_files")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(reset, None);
    }

    #[test]
    fn resolves_only_files_inside_the_game_folder() {
        let root = tempfile::tempdir().unwrap();
        write(&root.path().join("pc/native/Quest/quest.exe"), b"MZ");
        write(&root.path().join("pc/native/Other/secret.txt"), b"other");
        let storage = root.path().display().to_string();

        assert!(resolve_file(&storage, "pc/native/Quest", "quest.exe").is_some());
        assert!(resolve_file(&storage, "pc/native/Quest", "../Other/secret.txt").is_none());
        assert!(resolve_file(&storage, "pc/native/Quest", "/etc/passwd").is_none());
        assert!(resolve_file(&storage, "pc/native/Quest", "missing.exe").is_none());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(
                root.path().join("pc/native/Other/secret.txt"),
                root.path().join("pc/native/Quest/link.txt"),
            )
            .unwrap();
            assert!(resolve_file(&storage, "pc/native/Quest", "link.txt").is_none());
        }
    }

    #[test]
    fn hashes_with_blake3() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("file.bin");
        std::fs::write(&path, b"patina").unwrap();
        assert_eq!(
            blake3_file(&path).unwrap(),
            blake3::hash(b"patina").to_hex().to_string()
        );
    }
}
