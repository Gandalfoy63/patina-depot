//! The Depot's game library: scans, review status, checksums, visibility.

pub mod discover;
pub mod executables;
pub mod versions;

use patina_core::chunks::{MIN_DELTA_FILE_BYTES, chunk_reader, pack};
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
        GameStatus::Hidden => "hidden",
    }
}

pub fn parse_status(text: &str) -> GameStatus {
    match text {
        "ready" => GameStatus::Ready,
        "hidden" => GameStatus::Hidden,
        _ => GameStatus::Review,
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

/// The `kind` of a row that is a tool.
pub const TOOL_KIND: &str = "tool";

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
    state
        .run
        .spawn(async move { hash_pending(&hashing_state).await });
    true
}

async fn scan_inner(state: &AppState) -> Result<(), sqlx::Error> {
    let data_dir = state.config.data_dir.clone();
    let roots = state.config.storage_paths.clone();
    let tools = state.config.import.as_ref();
    let tools = tools.and_then(|import| import.tools.clone());
    let known: Vec<_> = roots.iter().chain(&tools).cloned().collect();
    mark_removed_folders(&state.pool, &known).await?;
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
        if let Some(root) = tools {
            let discovery = discover::discover_tools(&root);
            failures.extend(discovery.failures);
            // A share that is away must not make its tools look deleted.
            if root.is_dir() {
                found.push((root, discovery.games));
            }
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

/// Games in folders the owner took out of the settings leave the library.
/// They come back, with their settings, if the folder does.
async fn mark_removed_folders(
    pool: &SqlitePool,
    roots: &[std::path::PathBuf],
) -> Result<(), sqlx::Error> {
    let roots: Vec<String> = roots
        .iter()
        .map(|root| root.display().to_string())
        .collect();
    let roots = serde_json::to_string(&roots).expect("strings serialize");
    let now = now_seconds();
    sqlx::query!(
        "UPDATE games SET is_missing = 1, updated_at = ?
         WHERE is_missing = 0 AND storage_path NOT IN (SELECT value FROM json_each(?))",
        now,
        roots
    )
    .execute(pool)
    .await?;
    Ok(())
}

/// Brings the database in line with one storage path's scan. Games no
/// longer found are marked missing, never deleted: a drive may be unplugged.
pub async fn merge(pool: &SqlitePool, root: &Path, games: &[FoundGame]) -> Result<(), sqlx::Error> {
    let root_text = root.display().to_string();
    let now = now_seconds();
    // It reads before it writes: a transaction that takes the write lock only
    // then fails at once when something else wrote meanwhile, as at a start.
    let mut transaction = pool.begin_with("BEGIN IMMEDIATE").await?;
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
    let mut new_games = Vec::new();
    // Known folders first, so new ones compare against fresh versions and keys.
    for game in games {
        let known = match by_key.remove(&game.source_key) {
            Some(id) => Some(id),
            None => adopt(&mut transaction, &root_text, game).await?,
        };
        let Some(id) = known else {
            new_games.push(game);
            continue;
        };
        sqlx::query!(
            "UPDATE games SET folder = ?, build_key = ?, is_missing = 0, updated_at = ?,
                 version = CASE WHEN is_version_manual = 0 AND ? IS NOT NULL THEN ? ELSE version END
             WHERE id = ?",
            game.folder,
            game.build_key,
            now,
            game.version,
            game.version,
            id
        )
        .execute(&mut *transaction)
        .await?;
        merge_files(&mut transaction, &id, game).await?;
        found_ids.insert(id);
    }
    for game in new_games {
        let Some(id) = insert_game(&mut transaction, &root_text, game, now).await? else {
            continue;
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

/// The same library reached by another path, after its folder was mounted
/// somewhere else: a missing game with the same place in it and the very same
/// files keeps its id, its settings and the installs of linked launchers.
async fn adopt(
    transaction: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    root_text: &str,
    game: &FoundGame,
) -> Result<Option<String>, sqlx::Error> {
    let missing = sqlx::query_scalar!(
        r#"SELECT id AS "id!" FROM games
           WHERE is_missing = 1 AND source_key = ? AND storage_path != ? ORDER BY updated_at DESC"#,
        game.source_key,
        root_text
    )
    .fetch_all(&mut **transaction)
    .await?;
    let found: HashSet<(&str, i64)> = game
        .files
        .iter()
        .map(|file| {
            let size = i64::try_from(file.size_bytes).unwrap_or(i64::MAX);
            (file.path.as_str(), size)
        })
        .collect();
    for id in missing {
        let files = sqlx::query!(
            "SELECT path, size_bytes FROM game_files WHERE game_id = ?",
            id
        )
        .fetch_all(&mut **transaction)
        .await?;
        let known: HashSet<(&str, i64)> = files
            .iter()
            .map(|file| (file.path.as_str(), file.size_bytes))
            .collect();
        if !known.is_empty() && known == found {
            sqlx::query!(
                "UPDATE games SET storage_path = ? WHERE id = ?",
                root_text,
                id
            )
            .execute(&mut **transaction)
            .await?;
            tracing::info!(folder = %game.folder, "a game is in the library again under another path");
            return Ok(Some(id));
        }
    }
    Ok(None)
}

/// What a new build takes from the game it belongs to.
#[derive(Debug)]
struct Family {
    id: String,
    /// The latest build found by name: the owner's title, executable,
    /// arguments and setup carry over to the new one.
    template: Option<FamilyTemplate>,
}

#[derive(Debug)]
struct FamilyTemplate {
    title: String,
    executable: Option<String>,
    arguments: String,
    setup: Option<String>,
}

/// The game a newly found folder is a later build of, if any. `None` from
/// the outer result means the folder is a copy of a build already known.
async fn find_family(
    transaction: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    game: &FoundGame,
) -> Result<Option<Option<Family>>, sqlx::Error> {
    if game.system_kind.is_some() || game.is_tool {
        return Ok(Some(None));
    }
    let known_family = match &game.manifest_id {
        Some(manifest_id) => {
            sqlx::query_scalar!("SELECT family_id FROM games WHERE id = ?", manifest_id)
                .fetch_optional(&mut **transaction)
                .await?
        }
        None => None,
    };
    // An unknown manifest id (a fresh import) can still be a build by name.
    if let Some(family_id) = known_family {
        let versions =
            sqlx::query_scalar!("SELECT version FROM games WHERE family_id = ?", family_id)
                .fetch_all(&mut **transaction)
                .await?;
        if has_version(&versions, game.version.as_deref()) {
            return Ok(None);
        }
        return Ok(Some(Some(Family {
            id: family_id,
            template: None,
        })));
    }
    let Some(version) = game.version.as_deref() else {
        return Ok(Some(None));
    };
    if game.build_key.is_empty() {
        return Ok(Some(None));
    }
    let platform = game.platform.info().folder;
    let builds = sqlx::query!(
        r#"SELECT family_id, version, title, executable, arguments, setup FROM games
           WHERE kind = 'game' AND platform = ? AND format = ? AND build_key = ?
           ORDER BY added_at DESC"#,
        platform,
        game.format,
        game.build_key
    )
    .fetch_all(&mut **transaction)
    .await?;
    // The most recently added game with this name, unless it has this version.
    let Some(latest) = builds.first() else {
        return Ok(Some(None));
    };
    let family_versions: Vec<Option<String>> = builds
        .iter()
        .filter(|build| build.family_id == latest.family_id)
        .map(|build| build.version.clone())
        .collect();
    if has_version(&family_versions, Some(version)) {
        return Ok(None);
    }
    let executable = latest
        .executable
        .clone()
        .filter(|executable| game.files.iter().any(|file| file.path == *executable));
    Ok(Some(Some(Family {
        id: latest.family_id.clone(),
        template: Some(FamilyTemplate {
            title: latest.title.clone(),
            executable,
            arguments: latest.arguments.clone(),
            setup: latest.setup.clone(),
        }),
    })))
}

fn has_version(versions: &[Option<String>], wanted: Option<&str>) -> bool {
    versions
        .iter()
        .any(|version| match (version.as_deref(), wanted) {
            (Some(version), Some(wanted)) => {
                versions::compare(version, wanted) == std::cmp::Ordering::Equal
            }
            (None, None) => true,
            _ => false,
        })
}

/// Records a newly found folder: a new game, or a new build of one. `None`
/// when it is a copy of a build already in the library.
async fn insert_game(
    transaction: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    root_text: &str,
    game: &FoundGame,
    now: i64,
) -> Result<Option<String>, sqlx::Error> {
    let Some(family) = find_family(transaction, game).await? else {
        // Same id or name and same version: a copied folder.
        tracing::warn!(folder = %game.folder, "skipping a copy of a game already in the library");
        return Ok(None);
    };
    let id = match (&game.manifest_id, &family) {
        (Some(manifest_id), None) => manifest_id.clone(),
        _ => uuid::Uuid::new_v4().to_string(),
    };
    let family_id = family
        .as_ref()
        .map_or_else(|| id.clone(), |family| family.id.clone());
    let template = family.and_then(|family| family.template);
    let title = template
        .as_ref()
        .map_or_else(|| game.title.clone(), |template| template.title.clone());
    let executable = match &template {
        Some(template) => template.executable.clone(),
        None => game.executable.clone(),
    };
    let arguments = match &template {
        Some(template) => template.arguments.clone(),
        None => serde_json::to_string(&game.arguments).expect("strings serialize"),
    };
    let setup = match &template {
        Some(template) => template.setup.clone(),
        None => game
            .setup
            .as_ref()
            .map(|setup| serde_json::to_string(setup).expect("setup serializes")),
    };
    let status = match game.match_kind {
        MatchKind::Hash | MatchKind::Manual => GameStatus::Ready,
        MatchKind::Title => GameStatus::Review,
    };
    // A PC game cannot be ready without an executable.
    let status = if game.platform == Platform::Pc && executable.is_none() {
        GameStatus::Review
    } else {
        status
    };
    // A new build of a game the owner hid stays hidden with it.
    let is_hidden = sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM games WHERE family_id = ? AND status = 'hidden') AS "is_hidden!: bool""#,
        family_id
    )
    .fetch_one(&mut **transaction)
    .await?;
    let status = status_text(if is_hidden {
        GameStatus::Hidden
    } else {
        status
    });
    let match_kind = match_text(game.match_kind);
    let kind = match game.system_kind {
        Some(kind) => kind.as_text(),
        None if game.is_tool => TOOL_KIND,
        None => GAME_KIND,
    };
    let platform = game.platform.info().folder;
    let inserted = sqlx::query!(
        "INSERT INTO games (id, family_id, build_key, title, platform, format, storage_path, folder, source_key,
             version, executable, arguments, setup, status, match_kind, kind, added_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT (id) DO NOTHING",
        id,
        family_id,
        game.build_key,
        title,
        platform,
        game.format,
        root_text,
        game.folder,
        game.source_key,
        game.version,
        executable,
        arguments,
        setup,
        status,
        match_kind,
        kind,
        now,
        now
    )
    .execute(&mut **transaction)
    .await?;
    if inserted.rows_affected() == 0 {
        tracing::warn!(folder = %game.folder, "skipping a copy of a game already in the library");
        return Ok(None);
    }
    if family_id != id {
        tracing::info!(title = %title, version = ?game.version, "found a new build");
    }
    Ok(Some(id))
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

/// `<platform>/<format>/<game>`: anything higher holds many games.
const GAME_FOLDER_DEPTH: usize = 3;

/// Blocking: removes a game's own folder and everything in it, recorded or
/// not. The caller checked that no other game lives there. Links inside are
/// removed, never followed. `NotFound` when the storage or folder is away.
pub fn delete_game_folder(storage_path: &str, folder: &str) -> std::io::Result<()> {
    let is_game_folder = patina_core::manifest::is_contained_relative_path(folder)
        && folder.split('/').count() >= GAME_FOLDER_DEPTH;
    let refused =
        || std::io::Error::other("the folder is not a game's own folder inside its storage path");
    if !is_game_folder {
        return Err(refused());
    }
    let root = Path::new(storage_path).canonicalize()?;
    let target = Path::new(storage_path).join(folder);
    let is_plain = std::fs::symlink_metadata(&target)?.is_dir();
    // The path spelled out: a link on the way could lead to another game.
    if !is_plain || target.canonicalize()? != root.join(folder) {
        return Err(refused());
    }
    std::fs::remove_dir_all(&target)
}

/// Blocking: removes a build's recorded files, then the folders this left
/// empty inside its folder. Links are never followed and nothing outside the
/// build's folder is touched, so other games sharing it keep their files.
pub fn delete_build_files(
    storage_path: &str,
    folder: &str,
    paths: &[String],
) -> std::io::Result<()> {
    let root = Path::new(storage_path).canonicalize()?;
    let game_dir = Path::new(storage_path).join(folder).canonicalize()?;
    if !game_dir.starts_with(&root) || game_dir == root {
        return Err(std::io::Error::other(
            "the build folder is not inside its storage path",
        ));
    }
    for path in paths {
        if !patina_core::manifest::is_contained_relative_path(path) {
            continue;
        }
        let full = game_dir.join(path);
        let is_inside = full
            .parent()
            .and_then(|parent| parent.canonicalize().ok())
            .is_some_and(|parent| parent.starts_with(&game_dir));
        match std::fs::symlink_metadata(&full) {
            // Removing a link deletes the link itself, never what it points to.
            Ok(metadata) if (metadata.is_file() || metadata.is_symlink()) && is_inside => {
                std::fs::remove_file(&full)?;
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    if holds_only_metadata(&game_dir) {
        remove_metadata(&game_dir)?;
    }
    let folders: Vec<PathBuf> = walkdir::WalkDir::new(&game_dir)
        .contents_first(true)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_dir())
        .map(walkdir::DirEntry::into_path)
        .collect();
    for empty_candidate in folders {
        // A folder that still holds anything stays.
        if let Err(error) = std::fs::remove_dir(&empty_candidate)
            && error.kind() != std::io::ErrorKind::DirectoryNotEmpty
            && error.kind() != std::io::ErrorKind::NotFound
        {
            return Err(error);
        }
    }
    Ok(())
}

/// Whether nothing but `.patina` is left in a build's folder. A folder that
/// other games share still holds their files.
fn holds_only_metadata(game_dir: &Path) -> bool {
    let metadata_dir = game_dir.join(patina_core::manifest::MANIFEST_DIR);
    walkdir::WalkDir::new(game_dir)
        .min_depth(1)
        .into_iter()
        .filter_entry(|entry| entry.path() != metadata_dir)
        .filter_map(Result::ok)
        .all(|entry| entry.file_type().is_dir())
}

/// Deletes the plain files under `.patina` (the manifest Patina wrote and
/// saved art): left behind, the manifest would bring a deleted build back
/// at the next scan. Links are removed, never followed.
fn remove_metadata(game_dir: &Path) -> std::io::Result<()> {
    let metadata_dir = game_dir.join(patina_core::manifest::MANIFEST_DIR);
    if !std::fs::symlink_metadata(&metadata_dir).is_ok_and(|metadata| metadata.is_dir()) {
        return Ok(());
    }
    for entry in walkdir::WalkDir::new(&metadata_dir).min_depth(1) {
        let entry = entry.map_err(std::io::Error::other)?;
        if !entry.file_type().is_dir() {
            std::fs::remove_file(entry.path())?;
        }
    }
    Ok(())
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
    match hash_loop(state).await {
        // Newly hashed files can make games or builds downloadable.
        Ok(hashed) if hashed > 0 => crate::live::library_changed(state),
        Ok(_) => {}
        Err(error) => tracing::error!(%error, "hashing stopped"),
    }
    if let Err(error) = chunk_loop(state).await {
        tracing::error!(%error, "chunking stopped");
    }
    state.library.is_hashing.store(false, Ordering::SeqCst);
}

/// BLAKE3 of the file, and its chunks when it is large enough for deltas.
fn hash_file(path: &Path, size: u64) -> std::io::Result<(String, Option<Vec<u8>>)> {
    if size < MIN_DELTA_FILE_BYTES {
        return Ok((blake3_file(path)?, None));
    }
    let chunked = chunk_reader(std::io::BufReader::new(std::fs::File::open(path)?))?;
    Ok((chunked.blake3, Some(pack(&chunked.chunks))))
}

async fn store_chunks(
    pool: &sqlx::SqlitePool,
    game_id: &str,
    path: &str,
    blake3: &str,
    chunks: &[u8],
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO file_chunks (game_id, path, blake3, chunks) VALUES (?, ?, ?, ?)
         ON CONFLICT (game_id, path) DO UPDATE SET blake3 = excluded.blake3, chunks = excluded.chunks",
        game_id,
        path,
        blake3,
        chunks
    )
    .execute(pool)
    .await?;
    Ok(())
}

/// Chunks large files hashed before chunking existed, or whose chunks are
/// for an older version of the file.
async fn chunk_loop(state: &AppState) -> Result<(), sqlx::Error> {
    let min_size = i64::try_from(MIN_DELTA_FILE_BYTES).unwrap_or(i64::MAX);
    let mut failed: HashSet<(String, String)> = HashSet::new();
    loop {
        let batch = sqlx::query!(
            r#"SELECT f.game_id, f.path, f.blake3 AS "blake3!", g.storage_path, g.folder
               FROM game_files f JOIN games g ON g.id = f.game_id
               WHERE f.blake3 IS NOT NULL AND f.size_bytes >= ? AND g.is_missing = 0
                 AND NOT EXISTS (SELECT 1 FROM file_chunks c
                                 WHERE c.game_id = f.game_id AND c.path = f.path AND c.blake3 = f.blake3)
               ORDER BY g.status = 'ready' DESC
               LIMIT ?"#,
            min_size,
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
            let key = (row.game_id.clone(), row.path.clone());
            let Some(full) = resolve_file(&row.storage_path, &row.folder, &row.path) else {
                failed.insert(key);
                continue;
            };
            let chunked = tokio::task::spawn_blocking(move || {
                chunk_reader(std::io::BufReader::new(std::fs::File::open(full)?))
            })
            .await;
            match chunked {
                Ok(Ok(chunked)) if chunked.blake3 == row.blake3 => {
                    let packed = pack(&chunked.chunks);
                    store_chunks(&state.pool, &row.game_id, &row.path, &row.blake3, &packed)
                        .await?;
                }
                // Changed on disk since it was hashed: the next scan hashes it again.
                Ok(Ok(_)) => {
                    failed.insert(key);
                }
                Ok(Err(error)) => {
                    tracing::warn!(%error, path = %row.path, "could not chunk a game file");
                    failed.insert(key);
                }
                Err(error) => {
                    tracing::error!(%error, "chunking thread failed");
                    failed.insert(key);
                }
            }
        }
    }
}

/// Returns how many files it hashed.
async fn hash_loop(state: &AppState) -> Result<usize, sqlx::Error> {
    let mut failed: HashSet<(String, String)> = HashSet::new();
    let mut hashed_count = 0;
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
            return Ok(hashed_count);
        }
        for row in batch {
            let Some(full) = resolve_file(&row.storage_path, &row.folder, &row.path) else {
                failed.insert((row.game_id, row.path));
                continue;
            };
            let size = u64::try_from(row.size_bytes).unwrap_or(0);
            let hashed = tokio::task::spawn_blocking(move || hash_file(&full, size)).await;
            match hashed {
                Ok(Ok((hex, chunks))) => {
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
                    if let Some(chunks) = chunks {
                        store_chunks(&state.pool, &row.game_id, &row.path, &hex, &chunks).await?;
                    }
                    hashed_count += 1;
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
    async fn a_library_mounted_elsewhere_keeps_its_games() {
        let pool = test_pool().await;
        let base = tempfile::tempdir().unwrap();
        let (old, new) = (base.path().join("nas"), base.path().join("shares/nas"));
        let manifest = br#"{"schema_version":1,"id":"6f0f3d1e-8f43-4d0a-9c65-0d9a4a3a7c11","title":"Quest","platform":"pc","format":"native","launch":{"executable":"quest.exe"}}"#;
        write(&old.join("pc/native/Quest/quest.exe"), b"MZ");
        write(&old.join("pc/native/Quest/.patina/game.json"), manifest);
        scan_root(&pool, &old).await;
        let before: (String, String) = sqlx::query_as("SELECT id, status FROM games")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(before.0, "6f0f3d1e-8f43-4d0a-9c65-0d9a4a3a7c11");
        sqlx::query("UPDATE games SET title = 'My Quest'")
            .execute(&pool)
            .await
            .unwrap();

        std::fs::create_dir_all(new.parent().unwrap()).unwrap();
        std::fs::rename(&old, &new).unwrap();
        mark_removed_folders(&pool, std::slice::from_ref(&new))
            .await
            .unwrap();
        scan_root(&pool, &new).await;
        let after: Vec<(String, String, String, bool, String)> =
            sqlx::query_as("SELECT id, status, title, is_missing, storage_path FROM games")
                .fetch_all(&pool)
                .await
                .unwrap();
        let path = new.display().to_string();
        assert_eq!(
            after,
            [(before.0, before.1, "My Quest".to_owned(), false, path)]
        );
    }

    #[tokio::test]
    async fn a_scan_waits_for_another_writer() {
        let data = tempfile::tempdir().unwrap();
        let pool = crate::db::open(data.path()).await.unwrap();
        let root = tempfile::tempdir().unwrap();
        write(&root.path().join("gba/gba/Patina.gba"), b"rom");

        let mut writer = pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
        let scan = {
            let (pool, root) = (pool.clone(), root.path().to_owned());
            tokio::spawn(async move { scan_root(&pool, &root).await })
        };
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        sqlx::query("INSERT INTO settings (key, value) VALUES ('test', 'x')")
            .execute(&mut *writer)
            .await
            .unwrap();
        writer.commit().await.unwrap();
        scan.await.unwrap();
        let games: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM games")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(games, 1);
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

    /// `(id, family_id, title, version)` of every game row, by folder.
    async fn builds(pool: &SqlitePool) -> Vec<(String, String, String, Option<String>, String)> {
        sqlx::query_as("SELECT id, family_id, title, version, folder FROM games WHERE kind = 'game' ORDER BY folder")
            .fetch_all(pool)
            .await
            .unwrap()
    }

    fn manifest_json(id: &str, version: &str) -> String {
        patina_core::manifest::GameManifest {
            schema_version: 1,
            build: None,
            id: id.to_owned(),
            title: "Patina Quest".to_owned(),
            platform: Platform::Pc,
            format: "native".to_owned(),
            store: None,
            version: Some(version.to_owned()),
            launch: patina_core::manifest::LaunchManifest {
                executable: Some("quest.exe".to_owned()),
                ..Default::default()
            },
            checksums: Default::default(),
            metadata: Default::default(),
            setup: None,
        }
        .to_json()
    }

    #[tokio::test]
    async fn a_new_version_folder_is_a_build_of_the_same_game() {
        let pool = test_pool().await;
        let root = tempfile::tempdir().unwrap();
        write(
            &root.path().join("pc/native/Patina Quest v1.2/quest.exe"),
            b"MZ old",
        );
        write(&root.path().join("pc/native/Portal/portal.exe"), b"MZ");
        scan_root(&pool, root.path()).await;
        // The owner names the game and picks its executable once.
        let first = builds(&pool)
            .await
            .into_iter()
            .find(|row| row.4.ends_with("v1.2"))
            .unwrap()
            .0;
        sqlx::query("UPDATE games SET title = 'Patina Quest: Remastered', executable = 'quest.exe' WHERE id = ?")
            .bind(&first)
            .execute(&pool)
            .await
            .unwrap();

        write(
            &root.path().join("pc/native/Patina Quest v1.3/quest.exe"),
            b"MZ new",
        );
        write(
            &root.path().join("pc/native/Patina Quest (v1.2)/quest.exe"),
            b"MZ copy",
        );
        write(&root.path().join("pc/native/Portal 2/portal2.exe"), b"MZ");
        scan_root(&pool, root.path()).await;

        let rows = builds(&pool).await;
        let titles: Vec<&str> = rows.iter().map(|row| row.4.as_str()).collect();
        assert_eq!(
            titles,
            [
                "pc/native/Patina Quest v1.2",
                "pc/native/Patina Quest v1.3",
                "pc/native/Portal",
                "pc/native/Portal 2"
            ],
            "the copy of 1.2 is skipped"
        );
        let (old, new) = (&rows[0], &rows[1]);
        assert_eq!(new.1, old.0, "1.3 joins the game of 1.2");
        assert_ne!(new.0, old.0);
        assert_eq!(
            new.2, "Patina Quest: Remastered",
            "the owner's title carries over"
        );
        assert_eq!(new.3.as_deref(), Some("1.3"));
        let executable: Option<String> =
            sqlx::query_scalar("SELECT executable FROM games WHERE id = ?")
                .bind(&new.0)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(executable.as_deref(), Some("quest.exe"));
        // No version: Portal 2 is its own game.
        assert_eq!(rows[3].1, rows[3].0);
    }

    #[tokio::test]
    async fn the_same_manifest_id_with_a_new_version_is_a_build() {
        let pool = test_pool().await;
        let root = tempfile::tempdir().unwrap();
        let id = "6f0b6f8e-3f0c-4f53-9d0e-2a7c3b1d9e10";
        for (folder, version) in [
            ("Patina Quest", "1.0"),
            ("Patina Quest 1.1", "1.1"),
            ("Copy", "1.0"),
        ] {
            let game_dir = root.path().join("pc/native").join(folder);
            write(&game_dir.join("quest.exe"), b"MZ");
            write(
                &game_dir.join(".patina/game.json"),
                manifest_json(id, version).as_bytes(),
            );
        }
        scan_root(&pool, root.path()).await;

        let rows = builds(&pool).await;
        assert_eq!(rows.len(), 2, "the second 1.0 is a copy: {rows:?}");
        assert!(rows.iter().all(|row| row.1 == id));
        assert!(rows.iter().any(|row| row.0 == id));

        // An import writes a fresh id: the title and a new version still match.
        let imported = root.path().join("pc/native/Patina Quest v1.2");
        write(&imported.join("quest.exe"), b"MZ");
        write(
            &imported.join(".patina/game.json"),
            manifest_json("0c3d5f2a-8b1e-4c7d-9a6f-3e2b1d0c9f8a", "1.2").as_bytes(),
        );
        scan_root(&pool, root.path()).await;
        let rows = builds(&pool).await;
        assert_eq!(rows.len(), 3);
        assert!(rows.iter().all(|row| row.1 == id), "{rows:?}");
    }

    #[tokio::test]
    async fn a_rom_revision_is_a_build_but_another_region_is_not() {
        let pool = test_pool().await;
        let root = tempfile::tempdir().unwrap();
        write(
            &root.path().join("gba/gba/Patina Racer (USA).gba"),
            b"rev 0",
        );
        scan_root(&pool, root.path()).await;
        write(
            &root.path().join("gba/gba/Patina Racer (USA) (Rev 1).gba"),
            b"rev 1",
        );
        write(
            &root.path().join("gba/gba/Patina Racer (Europe).gba"),
            b"europe",
        );
        scan_root(&pool, root.path()).await;

        let rows: Vec<(String, String, Option<String>, String)> = sqlx::query_as(
            "SELECT id, family_id, version, source_key FROM games ORDER BY source_key",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        let by_key = |key: &str| rows.iter().find(|row| row.3.ends_with(key)).unwrap();
        let (usa, revision, europe) = (
            by_key("(USA).gba"),
            by_key("(Rev 1).gba"),
            by_key("(Europe).gba"),
        );
        assert_eq!(revision.1, usa.0);
        assert_eq!(revision.2.as_deref(), Some("Rev 1"));
        assert_eq!(europe.1, europe.0);
    }

    #[test]
    fn deleting_a_game_folder_takes_everything_and_nothing_else() {
        let storage = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        write(&outside.path().join("keep.txt"), b"outside");
        let quest = storage.path().join("pc/native/Quest");
        write(&quest.join("quest.exe"), b"MZ");
        write(&quest.join("added/since the scan.pak"), b"new");
        write(&quest.join(".patina/game.json"), b"{}");
        write(&storage.path().join("pc/native/Quest 2/quest2.exe"), b"MZ");
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(outside.path(), quest.join("linked")).unwrap();
            std::os::unix::fs::symlink(outside.path(), storage.path().join("pc/native/Away"))
                .unwrap();
            std::os::unix::fs::symlink(
                storage.path().join("pc/native"),
                storage.path().join("pc/alias"),
            )
            .unwrap();
        }
        let root = storage.path().to_str().unwrap();

        for refused in [
            "",
            "pc",
            "pc/native",
            "../a/b",
            "pc/native/..",
            #[cfg(unix)]
            "pc/native/Away",
            #[cfg(unix)]
            "pc/alias/Quest",
        ] {
            let error = delete_game_folder(root, refused).unwrap_err();
            assert_ne!(error.kind(), std::io::ErrorKind::NotFound, "{refused}");
        }
        assert!(quest.join("quest.exe").exists());

        delete_game_folder(root, "pc/native/Quest").unwrap();
        assert!(!quest.exists());
        assert!(storage.path().join("pc/native/Quest 2/quest2.exe").exists());
        assert!(
            outside.path().join("keep.txt").exists(),
            "a link is never followed"
        );
        assert_eq!(
            delete_game_folder(root, "pc/native/Quest")
                .unwrap_err()
                .kind(),
            std::io::ErrorKind::NotFound
        );
    }

    #[test]
    fn deleting_a_build_spares_other_games_and_links() {
        let storage = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        write(&outside.path().join("keep.txt"), b"outside");
        write(&storage.path().join("gba/gba/Old (Rev 0).gba"), b"old");
        write(&storage.path().join("gba/gba/Other.gba"), b"other game");
        write(&storage.path().join("gba/gba/.patina/game.json"), b"{}");
        write(
            &storage.path().join("pc/native/Quest v1/.patina/game.json"),
            b"{}",
        );
        write(
            &storage.path().join("pc/native/Quest v1/.patina/cover.jpg"),
            b"cover",
        );
        write(
            &storage.path().join("pc/native/Quest v1/data/level.pak"),
            b"level",
        );
        write(&storage.path().join("pc/native/Quest v1/quest.exe"), b"MZ");
        #[cfg(unix)]
        std::os::unix::fs::symlink(
            outside.path().join("keep.txt"),
            storage.path().join("pc/native/Quest v1/link.txt"),
        )
        .unwrap();
        let root = storage.path().to_str().unwrap();

        delete_build_files(root, "gba/gba", &["Old (Rev 0).gba".to_owned()]).unwrap();
        assert!(!storage.path().join("gba/gba/Old (Rev 0).gba").exists());
        assert!(storage.path().join("gba/gba/Other.gba").exists());
        assert!(
            storage.path().join("gba/gba/.patina/game.json").exists(),
            "a shared folder keeps its metadata"
        );

        let recorded = [
            "quest.exe".to_owned(),
            "data/level.pak".to_owned(),
            "link.txt".to_owned(),
            "../../../escape".to_owned(),
        ];
        delete_build_files(root, "pc/native/Quest v1", &recorded).unwrap();
        assert!(
            outside.path().join("keep.txt").exists(),
            "a link is never followed"
        );
        assert!(
            !storage.path().join("pc/native/Quest v1/data").exists(),
            "empty folders go"
        );
        assert!(
            !storage.path().join("pc/native/Quest v1/.patina").exists(),
            "the manifest goes, so no scan brings the build back"
        );
        assert!(storage.path().join("pc/native").exists());
        assert!(
            delete_build_files(root, "", &[]).is_err(),
            "never the storage path itself"
        );
    }
}
