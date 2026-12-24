//! The disks, their plans and the history in the database.

use patina_core::api::{
    DiskFolderCount, DiskItemKind, DiskMode, DiskProblem, ImportRequest, LeftAloneReason,
    RecognisedGame,
};
use serde::Serialize;
use serde::de::DeserializeOwned;
use sqlx::SqlitePool;

use super::mover::MovePlan;
use super::read::Reading;
use super::scan::{Form, Found, ItemFile};
use crate::db::now_seconds;

pub type Result<T> = std::result::Result<T, sqlx::Error>;

/// The plain word serde gives a fieldless enum.
fn word<T: Serialize>(value: &T) -> String {
    match serde_json::to_value(value) {
        Ok(serde_json::Value::String(word)) => word,
        _ => String::new(),
    }
}

fn from_word<T: DeserializeOwned>(word: &str) -> Option<T> {
    serde_json::from_value(serde_json::Value::String(word.to_owned())).ok()
}

fn json<T: Serialize>(value: &T) -> String {
    serde_json::to_string(value).expect("plain data serializes")
}

/// Data an older version wrote in another shape is read again from the disk.
fn from_json<T: DeserializeOwned>(text: &str) -> Option<T> {
    serde_json::from_str(text)
        .map_err(|error| tracing::warn!(%error, "a saved disk plan could not be read"))
        .ok()
}

#[derive(Debug, Clone)]
pub struct Disk {
    pub name: String,
    pub path: String,
    pub mode: DiskMode,
    pub is_automatic: bool,
    pub skipped_folders: Vec<String>,
    pub scanned_at: Option<i64>,
    pub next_scan_at: Option<i64>,
    pub is_scan_requested: bool,
    pub stopped_until: Option<i64>,
    pub failure: Option<DiskProblem>,
}

/// A saved problem. One this version does not know is still a problem.
fn problem(word: Option<String>) -> Option<DiskProblem> {
    word.map(|word| from_word(&word).unwrap_or_default())
}

impl Disk {
    pub fn is_scan_due(&self, now: i64) -> bool {
        let is_stopped = self.stopped_until.is_some_and(|until| until > now);
        self.is_scan_requested
            || (self.is_automatic && !is_stopped && self.next_scan_at.is_none_or(|at| at <= now))
    }
}

pub async fn disks(pool: &SqlitePool) -> Result<Vec<Disk>> {
    let rows = sqlx::query!(
        r#"SELECT name AS "name!", path, mode, is_automatic AS "is_automatic: bool", skipped_folders,
                  scanned_at, next_scan_at, is_scan_requested AS "is_scan_requested: bool",
                  stopped_until, failure
           FROM import_disks ORDER BY name"#
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| Disk {
            mode: from_word(&row.mode).unwrap_or(DiskMode::Copy),
            skipped_folders: from_json(&row.skipped_folders).unwrap_or_default(),
            name: row.name,
            path: row.path,
            is_automatic: row.is_automatic,
            scanned_at: row.scanned_at,
            next_scan_at: row.next_scan_at,
            is_scan_requested: row.is_scan_requested,
            stopped_until: row.stopped_until,
            failure: problem(row.failure),
        })
        .collect())
}

pub async fn disk(pool: &SqlitePool, name: &str) -> Result<Option<Disk>> {
    Ok(disks(pool)
        .await?
        .into_iter()
        .find(|disk| disk.name == name))
}

pub async fn add_disk(pool: &SqlitePool, name: &str, path: &str) -> Result<bool> {
    let now = now_seconds();
    let added = sqlx::query!(
        "INSERT OR IGNORE INTO import_disks (name, path, added_at) VALUES (?, ?, ?)",
        name,
        path,
        now
    )
    .execute(pool)
    .await?;
    Ok(added.rows_affected() > 0)
}

/// False while one of its games is being moved.
pub async fn remove_disk(pool: &SqlitePool, name: &str) -> Result<bool> {
    let removed = sqlx::query!(
        "DELETE FROM import_disks WHERE name = ? AND NOT EXISTS (
             SELECT 1 FROM disk_moves
             WHERE disk = import_disks.name AND state IN ('staging', 'placing', 'clearing', 'undoing'))",
        name
    )
    .execute(pool)
    .await?;
    Ok(removed.rows_affected() > 0)
}

pub async fn set_options(pool: &SqlitePool, disk: &Disk) -> Result<()> {
    let (mode, skipped) = (word(&disk.mode), json(&disk.skipped_folders));
    sqlx::query!(
        "UPDATE import_disks SET mode = ?, is_automatic = ?, skipped_folders = ? WHERE name = ?",
        mode,
        disk.is_automatic,
        skipped,
        disk.name
    )
    .execute(pool)
    .await?;
    Ok(())
}

/// A scan the owner asks for looks at every open question again.
pub async fn request_scan(pool: &SqlitePool, name: &str) -> Result<()> {
    let mut transaction = pool.begin().await?;
    sqlx::query!(
        "UPDATE import_disks SET is_scan_requested = 1, stopped_until = NULL, failure = NULL WHERE name = ?",
        name
    )
    .execute(&mut *transaction)
    .await?;
    sqlx::query!(
        "UPDATE disk_items SET read_shape = NULL, matched_by = NULL
         WHERE disk = ? AND answer IS NULL AND is_left_by_owner = 0
           AND status IN ('needs_answer', 'left_alone', 'duplicate')",
        name
    )
    .execute(&mut *transaction)
    .await?;
    transaction.commit().await
}

pub async fn stop_until(pool: &SqlitePool, name: &str, until: Option<i64>) -> Result<()> {
    sqlx::query!(
        "UPDATE import_disks SET stopped_until = ? WHERE name = ?",
        until,
        name
    )
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn clear_requests(pool: &SqlitePool, name: &str) -> Result<()> {
    sqlx::query!(
        "UPDATE import_disks SET is_scan_requested = 0 WHERE name = ?",
        name
    )
    .execute(pool)
    .await?;
    // Answers are kept: what they name goes in when the disk goes on.
    sqlx::query!(
        "UPDATE disk_items SET is_requested = 0 WHERE disk = ?",
        name
    )
    .execute(pool)
    .await?;
    Ok(())
}

/// The scan ended, whole or not.
pub async fn finish_scan(
    pool: &SqlitePool,
    name: &str,
    next_scan_at: i64,
    failure: Option<DiskProblem>,
) -> Result<()> {
    let scanned_at = failure.is_none().then(now_seconds);
    let failure = failure.map(|problem| word(&problem));
    sqlx::query!(
        "UPDATE import_disks SET is_scan_requested = 0, next_scan_at = ?, failure = ?,
             scanned_at = COALESCE(?, scanned_at) WHERE name = ?",
        next_scan_at,
        failure,
        scanned_at,
        name
    )
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn set_failure(
    pool: &SqlitePool,
    name: &str,
    failure: Option<DiskProblem>,
) -> Result<()> {
    if let Some(problem) = failure {
        // The owner reads it in their language on the page, and here.
        tracing::warn!(
            disk = name,
            reason = super::problem::sentence(problem),
            "a disk waits"
        );
    }
    let failure = failure.map(|problem| word(&problem));
    sqlx::query!(
        "UPDATE import_disks SET failure = ? WHERE name = ?",
        failure,
        name
    )
    .execute(pool)
    .await?;
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// Seen, and not understood yet.
    Found,
    Ready,
    NeedsAnswer,
    Duplicate,
    LeftAlone,
    Importing,
    Imported,
    Failed,
}

impl Status {
    pub fn parse(text: &str) -> Option<Self> {
        from_word(text).filter(|status| *status != Self::Found)
    }

    pub fn as_word(self) -> String {
        word(&self)
    }
}

#[derive(Debug, Clone)]
pub struct Item {
    pub id: i64,
    pub path: String,
    pub form: Form,
    pub kind: DiskItemKind,
    pub size: i64,
    pub files: Vec<ItemFile>,
    pub shape: String,
    pub shape_since: i64,
    /// `None` until the item as it is now has been read.
    pub reading: Option<Reading>,
    /// What the page shows until it is read again.
    pub last_reading: Option<Reading>,
    /// `None` until the services answered. Kept while they are asked again.
    pub matches: Option<Vec<RecognisedGame>>,
    /// Which services that was. `None`: they are asked again.
    pub matched_by: Option<String>,
    pub answer: Option<ImportRequest>,
    pub is_left_by_owner: bool,
    pub plan: Decided,
}

/// What the plan says of an item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decided {
    pub status: Status,
    /// The word of a [`LeftAloneReason`], or of `Failed` a [`DiskProblem`].
    pub reason: Option<String>,
    pub goes_with: Option<String>,
    pub destination: Option<String>,
    pub same_as: Vec<String>,
}

impl Decided {
    pub fn new(status: Status) -> Self {
        Self {
            status,
            reason: None,
            goes_with: None,
            destination: None,
            same_as: Vec::new(),
        }
    }

    pub fn left_alone(reason: LeftAloneReason) -> Self {
        Self {
            reason: Some(word(&reason)),
            ..Self::new(Status::LeftAlone)
        }
    }

    pub fn problem(&self) -> DiskProblem {
        problem(self.reason.clone()).unwrap_or_default()
    }

    pub fn left_alone_reason(&self) -> Option<LeftAloneReason> {
        (self.status == Status::LeftAlone)
            .then(|| self.reason.as_deref().and_then(from_word))
            .flatten()
    }
}

/// Every item of a disk, or one.
pub async fn items(pool: &SqlitePool, disk: &str, id: Option<i64>) -> Result<Vec<Item>> {
    let rows = sqlx::query!(
        r#"SELECT id AS "id!", path, form, kind, size_bytes, files, shape, shape_since, read_shape,
                  reading, matches, matched_by, answer, is_left_by_owner AS "is_left_by_owner: bool",
                  goes_with, destination, same_as, status, reason
           FROM disk_items WHERE disk = ? AND (? IS NULL OR id = ?) ORDER BY id"#,
        disk,
        id,
        id
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .filter_map(|row| {
            let is_read = row.read_shape.as_deref() == Some(row.shape.as_str());
            let reading: Option<Reading> = row.reading.and_then(|text| from_json(&text));
            Some(Item {
                id: row.id,
                form: from_json(&row.form)?,
                kind: from_word(&row.kind)?,
                size: row.size_bytes,
                files: from_json(&row.files)?,
                shape_since: row.shape_since,
                last_reading: reading.clone().filter(|_| !is_read),
                reading: reading.filter(|_| is_read),
                matches: row.matches.and_then(|text| from_json(&text)),
                matched_by: row.matched_by,
                answer: row.answer.and_then(|text| from_json(&text)),
                is_left_by_owner: row.is_left_by_owner,
                plan: Decided {
                    status: from_word(&row.status)?,
                    reason: row.reason,
                    goes_with: row.goes_with,
                    destination: row.destination,
                    same_as: from_json(&row.same_as).unwrap_or_default(),
                },
                path: row.path,
                shape: row.shape,
            })
        })
        .collect())
}

/// A page of items with one status, by id.
pub async fn page(
    pool: &SqlitePool,
    disk: &str,
    status: Status,
    search: &str,
    after: i64,
    limit: i64,
) -> Result<Vec<Item>> {
    let status = status.as_word();
    let ids = sqlx::query_scalar!(
        r#"SELECT id AS "id!" FROM disk_items
           WHERE disk = ? AND status = ? AND id > ?
             AND (? = '' OR instr(lower(title), lower(?)) > 0 OR instr(lower(path), lower(?)) > 0)
           ORDER BY id LIMIT ?"#,
        disk,
        status,
        after,
        search,
        search,
        search,
        limit
    )
    .fetch_all(pool)
    .await?;
    let mut found = Vec::new();
    for id in ids {
        found.extend(items(pool, disk, Some(id)).await?);
    }
    Ok(found)
}

/// How many of them lie in each folder at the top of the disk.
pub async fn folders(
    pool: &SqlitePool,
    disk: &str,
    status: Status,
    search: &str,
) -> Result<Vec<DiskFolderCount>> {
    let status = status.as_word();
    let rows = sqlx::query!(
        r#"SELECT CASE instr(path, '/') WHEN 0 THEN '' ELSE substr(path, 1, instr(path, '/') - 1) END
                      AS "folder!: String",
                  COUNT(*) AS "count!: i64"
           FROM disk_items
           WHERE disk = ? AND status = ?
             AND (? = '' OR instr(lower(title), lower(?)) > 0 OR instr(lower(path), lower(?)) > 0)
           GROUP BY 1 ORDER BY 1"#,
        disk,
        status,
        search,
        search,
        search
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| DiskFolderCount {
            folder: row.folder,
            count: u32::try_from(row.count).unwrap_or(u32::MAX),
        })
        .collect())
}

/// Items the owner answered or asked for that are on their way.
pub async fn asked_for(pool: &SqlitePool, disk: &str) -> Result<u32> {
    let count = sqlx::query_scalar!(
        r#"SELECT COUNT(*) AS "count!: i64" FROM disk_items
           WHERE disk = ? AND is_requested = 1 AND status IN ('found', 'ready')"#,
        disk
    )
    .fetch_one(pool)
    .await?;
    Ok(u32::try_from(count).unwrap_or(u32::MAX))
}

pub async fn counts(pool: &SqlitePool, disk: &str) -> Result<patina_core::api::DiskCounts> {
    let rows = sqlx::query!(
        r#"SELECT status, COUNT(*) AS "count!: i64", COALESCE(SUM(size_bytes), 0) AS "bytes!: i64"
           FROM disk_items WHERE disk = ? GROUP BY status"#,
        disk
    )
    .fetch_all(pool)
    .await?;
    let mut counts = patina_core::api::DiskCounts::default();
    for row in rows {
        let count = u32::try_from(row.count).unwrap_or(u32::MAX);
        match from_word(&row.status) {
            Some(Status::Ready) => {
                counts.ready = count;
                counts.ready_bytes = row.bytes;
            }
            Some(Status::NeedsAnswer) => counts.to_answer = count,
            Some(Status::Duplicate) => counts.duplicates = count,
            Some(Status::LeftAlone) => counts.left_alone = count,
            Some(Status::Imported) => counts.imported = count,
            Some(Status::Failed) => counts.failed = count,
            Some(Status::Found | Status::Importing) | None => {}
        }
    }
    Ok(counts)
}

/// Whether nothing but times changed: a move that was taken back leaves new
/// ones, and is not tried again for that.
fn is_same_content(old: &[ItemFile], new: &[ItemFile]) -> bool {
    old.len() == new.len()
        && old
            .iter()
            .zip(new)
            .all(|(old, new)| old.from == new.from && old.size == new.size)
}

/// Puts what a walk found in the plan. `started_at` is when the walk began:
/// what was moved since is not news, and may have been seen in the middle.
/// Returns whether that leaves something for the next scan.
pub async fn save_walk(
    pool: &SqlitePool,
    disk: &str,
    disk_path: &str,
    found: &[Found],
    is_whole: bool,
    started_at: i64,
) -> Result<bool> {
    let known: std::collections::HashMap<String, Item> = items(pool, disk, None)
        .await?
        .into_iter()
        .map(|item| (item.path.clone(), item))
        .collect();
    let moves = sqlx::query!(
        "SELECT item_path, state, finished_at FROM disk_moves WHERE disk_path = ? ORDER BY id",
        disk_path
    )
    .fetch_all(pool)
    .await?;
    let mut undone = std::collections::HashSet::new();
    let mut recent = std::collections::HashSet::new();
    for one in moves {
        if one.finished_at.is_none_or(|at| at >= started_at) {
            recent.insert(one.item_path.clone());
        }
        if one.state == "undone" {
            undone.insert(one.item_path);
        } else {
            undone.remove(&one.item_path);
        }
    }
    let now = now_seconds();
    let mut transaction = pool.begin().await?;
    let mut seen = std::collections::HashSet::new();
    let mut has_later = false;
    for one in found {
        if !seen.insert(one.path.as_str()) {
            continue;
        }
        if recent.contains(&one.path) {
            has_later |= known
                .get(&one.path)
                .is_none_or(|old| old.plan.status != Status::Imported);
            continue;
        }
        let shape = one.shape();
        let (form, kind, files) = (json(&one.form), word(&one.kind), json(&one.files));
        let size = i64::try_from(one.size).unwrap_or(i64::MAX);
        if let Some(old) = known.get(&one.path) {
            if old.shape == shape || old.plan.status == Status::Importing {
                continue;
            }
            let is_kept = old.plan.status == Status::Failed
                && !old.files.is_empty()
                && is_same_content(&old.files, &one.files);
            let status = if is_kept {
                Status::Failed
            } else {
                Status::Found
            }
            .as_word();
            let read_shape = is_kept.then_some(shape.as_str());
            sqlx::query!(
                "UPDATE disk_items SET form = ?, kind = ?, size_bytes = ?, files = ?, shape = ?,
                     shape_since = ?, read_shape = ?, status = ?,
                     matches = CASE WHEN ? THEN matches END,
                     matched_by = CASE WHEN ? THEN matched_by END, answer = CASE WHEN ? THEN answer END,
                     reason = CASE WHEN ? THEN reason END
                 WHERE id = ?",
                form,
                kind,
                size,
                files,
                shape,
                now,
                read_shape,
                status,
                is_kept,
                is_kept,
                is_kept,
                is_kept,
                old.id
            )
            .execute(&mut *transaction)
            .await?;
            continue;
        }
        let title = one.path.rsplit('/').next().unwrap_or_default();
        // Undone once: it does not come back by itself.
        let is_left = undone.contains(&one.path);
        sqlx::query!(
            "INSERT INTO disk_items (disk, path, form, kind, size_bytes, files, shape, shape_since,
                 status, title, is_left_by_owner) VALUES (?, ?, ?, ?, ?, ?, ?, ?, 'found', ?, ?)",
            disk,
            one.path,
            form,
            kind,
            size,
            files,
            shape,
            now,
            title,
            is_left
        )
        .execute(&mut *transaction)
        .await?;
    }
    if is_whole {
        for old in known.values() {
            let is_gone = !seen.contains(old.path.as_str())
                && !matches!(old.plan.status, Status::Importing | Status::Imported);
            if is_gone {
                sqlx::query!(
                    "DELETE FROM disk_items WHERE id = ? AND status != 'importing'",
                    old.id
                )
                .execute(&mut *transaction)
                .await?;
            }
        }
    }
    transaction.commit().await?;
    Ok(has_later)
}

pub async fn save_reading(
    pool: &SqlitePool,
    id: i64,
    shape: &str,
    reading: &Reading,
) -> Result<()> {
    let (kind, text) = (word(&reading.kind), json(reading));
    sqlx::query!(
        "UPDATE disk_items SET reading = ?, read_shape = ?, kind = ?, title = ? WHERE id = ? AND shape = ?",
        text,
        shape,
        kind,
        reading.guess.title,
        id,
        shape
    )
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn save_matches(
    pool: &SqlitePool,
    id: i64,
    matches: &[RecognisedGame],
    services: &str,
) -> Result<()> {
    let matches = json(&matches);
    sqlx::query!(
        "UPDATE disk_items SET matches = ?, matched_by = ? WHERE id = ?",
        matches,
        services,
        id
    )
    .execute(pool)
    .await?;
    Ok(())
}

/// Only while the item is not being moved, or was not moved in between.
pub async fn save_plan(pool: &SqlitePool, id: i64, before: Status, plan: &Decided) -> Result<()> {
    let (before, status, same_as) = (before.as_word(), plan.status.as_word(), json(&plan.same_as));
    sqlx::query!(
        "UPDATE disk_items SET status = ?, reason = ?, goes_with = ?, destination = ?, same_as = ?
         WHERE id = ? AND status = ?",
        status,
        plan.reason,
        plan.goes_with,
        plan.destination,
        same_as,
        id,
        before
    )
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn save_answer(
    pool: &SqlitePool,
    id: i64,
    answer: Option<&ImportRequest>,
    is_left: bool,
) -> Result<bool> {
    let is_requested = answer.is_some();
    let answer = answer.map(json);
    // A failure is over once the owner answers.
    let saved = sqlx::query!(
        "UPDATE disk_items SET answer = ?, is_left_by_owner = ?, is_requested = ?, status = 'found', reason = NULL
         WHERE id = ? AND status NOT IN ('importing', 'imported')",
        answer,
        is_left,
        is_requested,
        id
    )
    .execute(pool)
    .await?;
    Ok(saved.rows_affected() > 0)
}

/// Asks for one ready item, or all of them. One that failed can be asked for
/// again by its id, and keeps the owner's answer. Returns how many.
pub async fn request_import(pool: &SqlitePool, disk: &str, id: Option<i64>) -> Result<u64> {
    let asked = sqlx::query!(
        "UPDATE disk_items SET is_requested = 1, reason = NULL,
             status = CASE status WHEN 'failed' THEN 'found' ELSE status END
         WHERE disk = ? AND (status = 'ready' OR (status = 'failed' AND ? IS NOT NULL))
           AND (? IS NULL OR id = ?)",
        disk,
        id,
        id,
        id
    )
    .execute(pool)
    .await?;
    Ok(asked.rows_affected())
}

/// What may go in now, in order: how much, and the first one's id. Items the
/// owner asked for do not wait for a paused or stopped disk.
pub async fn queue(pool: &SqlitePool, disk: &str) -> Result<(u32, i64, Option<i64>)> {
    let now = now_seconds();
    let row = sqlx::query!(
        r#"SELECT COUNT(*) AS "count!: i64", COALESCE(SUM(i.size_bytes), 0) AS "bytes!: i64",
                  MIN(i.id) AS "first: i64"
           FROM disk_items i JOIN import_disks d ON d.name = i.disk
           WHERE i.disk = ? AND i.status = 'ready' AND i.destination IS NOT NULL
             AND (i.is_requested = 1
                  OR (d.is_automatic = 1 AND COALESCE(d.stopped_until, 0) <= ?))"#,
        disk,
        now
    )
    .fetch_one(pool)
    .await?;
    Ok((
        u32::try_from(row.count).unwrap_or(u32::MAX),
        row.bytes,
        row.first,
    ))
}

pub async fn set_status(
    pool: &SqlitePool,
    id: i64,
    status: Status,
    reason: Option<DiskProblem>,
) -> Result<()> {
    let status = status.as_word();
    let reason = reason.map(|problem| word(&problem));
    sqlx::query!(
        "UPDATE disk_items SET status = ?, reason = ?, is_requested = 0 WHERE id = ?",
        status,
        reason,
        id
    )
    .execute(pool)
    .await?;
    Ok(())
}

/// The files are not as they were: the next scan reads the item again.
pub async fn forget_reading(pool: &SqlitePool, id: i64) -> Result<()> {
    sqlx::query!(
        "UPDATE disk_items SET read_shape = NULL, shape = '', status = 'left_alone',
             reason = 'not_finished', destination = NULL WHERE id = ?",
        id
    )
    .execute(pool)
    .await?;
    Ok(())
}

/// Looks at the disk again soon, also a paused one: a move was cut short.
pub async fn request_rescan(pool: &SqlitePool, name: &str) -> Result<()> {
    sqlx::query!(
        "UPDATE import_disks SET is_scan_requested = 1 WHERE name = ?",
        name
    )
    .execute(pool)
    .await?;
    Ok(())
}

/// Looks at the disk again in a while: something was still changing.
pub async fn scan_by(pool: &SqlitePool, name: &str, at: i64) -> Result<()> {
    sqlx::query!(
        "UPDATE import_disks SET next_scan_at = min(COALESCE(next_scan_at, ?), ?) WHERE name = ?",
        at,
        at,
        name
    )
    .execute(pool)
    .await?;
    Ok(())
}

/// Disks with open questions that other services answered: a key was added,
/// taken away or corrected since. Each is looked through again.
pub async fn ask_new_services(pool: &SqlitePool, services: &str) -> Result<()> {
    sqlx::query!(
        "UPDATE import_disks SET is_scan_requested = 1 WHERE EXISTS (
             SELECT 1 FROM disk_items i
             WHERE i.disk = import_disks.name AND i.status = 'needs_answer' AND i.answer IS NULL
               AND i.is_left_by_owner = 0 AND i.matched_by IS NOT NULL AND i.matched_by != ?)",
        services
    )
    .execute(pool)
    .await?;
    Ok(())
}

const LOOKUP_DAYS: i64 = 7;

pub async fn cached_lookup(
    pool: &SqlitePool,
    platform: &str,
    title: &str,
    services: &str,
) -> Result<Option<Vec<RecognisedGame>>> {
    let oldest = now_seconds() - LOOKUP_DAYS * 24 * 60 * 60;
    let matches = sqlx::query_scalar!(
        "SELECT matches FROM disk_lookups
         WHERE platform = ? AND title = ? AND services = ? AND looked_up_at > ?",
        platform,
        title,
        services,
        oldest
    )
    .fetch_optional(pool)
    .await?;
    Ok(matches.and_then(|text| from_json(&text)))
}

pub async fn cache_lookup(
    pool: &SqlitePool,
    platform: &str,
    title: &str,
    services: &str,
    matches: &[RecognisedGame],
) -> Result<()> {
    let (matches, now) = (json(&matches), now_seconds());
    let oldest = now - LOOKUP_DAYS * 24 * 60 * 60;
    sqlx::query!("DELETE FROM disk_lookups WHERE looked_up_at <= ?", oldest)
        .execute(pool)
        .await?;
    sqlx::query!(
        "INSERT OR REPLACE INTO disk_lookups (platform, title, services, matches, looked_up_at)
         VALUES (?, ?, ?, ?, ?)",
        platform,
        title,
        services,
        matches,
        now
    )
    .execute(pool)
    .await?;
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MoveState {
    Staging,
    Placing,
    Clearing,
    Done,
    Undoing,
    Undone,
    Failed,
}

#[derive(Debug, Clone)]
pub struct Move {
    pub id: i64,
    pub disk: String,
    pub item_path: String,
    pub title: String,
    pub kind: DiskItemKind,
    pub plan: MovePlan,
    pub size: i64,
    pub was_copied: bool,
    pub state: MoveState,
    pub reason: Option<DiskProblem>,
    pub started_at: i64,
    pub finished_at: Option<i64>,
}

pub struct NewMove<'item> {
    pub disk: &'item Disk,
    pub item: &'item Item,
    pub title: &'item str,
    pub title_id: Option<&'item str>,
    pub version: Option<&'item str>,
    pub plan: &'item MovePlan,
    pub was_copied: bool,
}

/// Written before the first file is touched. Everything it was decided on is
/// looked at once more in the same step: the owner can have paused, stopped or
/// forgotten the disk, chosen Copy, or answered something else since. `None`
/// when any of that changed.
pub async fn begin_move(pool: &SqlitePool, new: NewMove<'_>) -> Result<Option<i64>> {
    let (kind, now) = (word(&new.item.kind), now_seconds());
    let disk_path = new.plan.disk.to_string_lossy().into_owned();
    let destination = new.plan.destination.to_string_lossy().into_owned();
    let plan = json(new.plan);
    let (mode, skipped) = (word(&new.disk.mode), json(&new.disk.skipped_folders));
    let answer = new.item.answer.as_ref().map(json);
    let mut transaction = pool.begin().await?;
    // First, so that nothing else writes until the end.
    let taken = sqlx::query!(
        "UPDATE disk_items SET status = 'importing', reason = NULL
         WHERE id = ? AND disk = ? AND shape = ? AND status = 'ready' AND is_left_by_owner = 0
           AND answer IS ?
           AND EXISTS (SELECT 1 FROM import_disks d
                       WHERE d.name = disk_items.disk AND d.path = ? AND d.mode = ? AND d.skipped_folders = ?
                         AND (disk_items.is_requested = 1
                              OR (d.is_automatic = 1 AND COALESCE(d.stopped_until, 0) <= ?)))",
        new.item.id,
        new.disk.name,
        new.item.shape,
        answer,
        new.disk.path,
        mode,
        skipped,
        now
    )
    .execute(&mut *transaction)
    .await?;
    if taken.rows_affected() == 0 {
        return Ok(None);
    }
    let id = sqlx::query_scalar!(
        r#"INSERT INTO disk_moves (disk, disk_path, item_path, title, kind, title_id, version, destination, plan,
               size_bytes, was_copied, state, started_at)
           VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 'staging', ?) RETURNING id AS "id!""#,
        new.disk.name,
        disk_path,
        new.item.path,
        new.title,
        kind,
        new.title_id,
        new.version,
        destination,
        plan,
        new.item.size,
        new.was_copied,
        now
    )
    .fetch_one(&mut *transaction)
    .await?;
    transaction.commit().await?;
    Ok(Some(id))
}

pub async fn set_move_plan(pool: &SqlitePool, id: i64, plan: &MovePlan) -> Result<()> {
    let plan = json(plan);
    sqlx::query!("UPDATE disk_moves SET plan = ? WHERE id = ?", plan, id)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn set_move_state(
    pool: &SqlitePool,
    id: i64,
    state: MoveState,
    reason: Option<DiskProblem>,
) -> Result<()> {
    let reason = reason.map(|problem| word(&problem));
    let is_over = matches!(
        state,
        MoveState::Done | MoveState::Undone | MoveState::Failed
    );
    let finished_at = is_over.then(now_seconds);
    let state = word(&state);
    sqlx::query!(
        "UPDATE disk_moves SET state = ?, reason = ?, finished_at = ? WHERE id = ?",
        state,
        reason,
        finished_at,
        id
    )
    .execute(pool)
    .await?;
    Ok(())
}

/// The originals could not be taken away: this was a copy after all.
pub async fn set_was_copied(pool: &SqlitePool, id: i64) -> Result<()> {
    sqlx::query!("UPDATE disk_moves SET was_copied = 1 WHERE id = ?", id)
        .execute(pool)
        .await?;
    Ok(())
}

/// Which moves to read.
#[derive(Debug, Default, Clone)]
pub struct Wanted<'disk> {
    pub id: Option<i64>,
    pub disk: Option<&'disk str>,
    pub before: Option<i64>,
    pub is_unfinished: bool,
    /// In the title or where it came from.
    pub search: &'disk str,
}

/// The latest first.
pub async fn moves(pool: &SqlitePool, wanted: Wanted<'_>, limit: i64) -> Result<Vec<Move>> {
    let rows = sqlx::query!(
        r#"SELECT id AS "id!", disk, item_path, title, kind, plan, size_bytes,
                  was_copied AS "was_copied: bool", state, reason, started_at, finished_at
           FROM disk_moves
           WHERE (? IS NULL OR id = ?) AND (? IS NULL OR disk = ?) AND (? IS NULL OR id < ?)
             AND (? = 0 OR state IN ('staging', 'placing', 'clearing', 'undoing'))
             AND (? = '' OR instr(lower(title), lower(?)) > 0 OR instr(lower(item_path), lower(?)) > 0)
           ORDER BY id DESC LIMIT ?"#,
        wanted.id,
        wanted.id,
        wanted.disk,
        wanted.disk,
        wanted.before,
        wanted.before,
        wanted.is_unfinished,
        wanted.search,
        wanted.search,
        wanted.search,
        limit
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .filter_map(|row| {
            Some(Move {
                id: row.id,
                kind: from_word(&row.kind)?,
                plan: from_json(&row.plan)?,
                state: from_word(&row.state)?,
                disk: row.disk,
                item_path: row.item_path,
                title: row.title,
                size: row.size_bytes,
                was_copied: row.was_copied,
                reason: problem(row.reason),
                started_at: row.started_at,
                finished_at: row.finished_at,
            })
        })
        .collect())
}

/// After an undo: the item waits on the disk and does not go in by itself.
pub async fn leave_item(pool: &SqlitePool, disk: &str, path: &str) -> Result<()> {
    sqlx::query!(
        "UPDATE disk_items SET status = 'left_alone', reason = 'by_owner', is_left_by_owner = 1,
             is_requested = 0, answer = NULL, destination = NULL WHERE disk = ? AND path = ?",
        disk,
        path
    )
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn find_item(pool: &SqlitePool, disk: &str, path: &str) -> Result<Option<i64>> {
    sqlx::query_scalar!(
        r#"SELECT id AS "id!" FROM disk_items WHERE disk = ? AND path = ?"#,
        disk,
        path
    )
    .fetch_optional(pool)
    .await
}

/// A game of the library, as far as finding a copy or a place needs.
#[derive(Debug, Clone)]
pub struct LibraryGame {
    pub title: String,
    pub platform: String,
    pub version: Option<String>,
    /// In full.
    pub folder: std::path::PathBuf,
}

pub struct TitleFile {
    pub title: String,
    pub folder: std::path::PathBuf,
    pub path: String,
}

pub async fn library_games(pool: &SqlitePool) -> Result<Vec<LibraryGame>> {
    let rows = sqlx::query!(
        "SELECT title, platform, version, storage_path, folder FROM games
         WHERE is_missing = 0 AND kind = 'game'"
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| LibraryGame {
            title: row.title,
            platform: row.platform,
            version: row.version,
            folder: std::path::Path::new(&row.storage_path).join(row.folder),
        })
        .collect())
}

/// How many mounts lay on the way to a library folder or a disk when it was
/// there.
pub async fn known_depth(pool: &SqlitePool, path: &str) -> Result<Option<usize>> {
    let depth = sqlx::query_scalar!("SELECT depth FROM known_mounts WHERE path = ?", path)
        .fetch_optional(pool)
        .await?;
    Ok(depth.and_then(|depth| usize::try_from(depth).ok()))
}

pub async fn save_depth(pool: &SqlitePool, path: &str, depth: usize) -> Result<()> {
    let depth = i64::try_from(depth).unwrap_or(i64::MAX);
    sqlx::query!(
        "INSERT INTO known_mounts (path, depth) VALUES (?, ?)
         ON CONFLICT (path) DO UPDATE SET depth = excluded.depth",
        path,
        depth
    )
    .execute(pool)
    .await?;
    Ok(())
}

/// Folders of some games of this storage folder, missing ones too: none of
/// them being there says that the folder is not the library.
pub async fn some_game_folders(pool: &SqlitePool, storage: &str) -> Result<Vec<String>> {
    sqlx::query_scalar!(
        "SELECT folder FROM games WHERE storage_path = ? ORDER BY is_missing, added_at DESC LIMIT 50",
        storage
    )
    .fetch_all(pool)
    .await
}

/// Switch files carry their title id in their names.
pub async fn switch_files(pool: &SqlitePool) -> Result<Vec<TitleFile>> {
    let rows = sqlx::query!(
        "SELECT g.title, g.storage_path, g.folder, f.path FROM game_files f JOIN games g ON g.id = f.game_id
         WHERE g.is_missing = 0 AND g.kind = 'game' AND g.platform = 'switch' ORDER BY g.id, f.path"
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| TitleFile {
            title: row.title,
            folder: std::path::Path::new(&row.storage_path).join(row.folder),
            path: row.path,
        })
        .collect())
}

pub struct MovedTitle {
    pub title_id: String,
    pub title: String,
    pub destination: std::path::PathBuf,
    pub version: Option<String>,
}

/// Titles the disk import put in the library.
pub async fn moved_titles(pool: &SqlitePool) -> Result<Vec<MovedTitle>> {
    let rows = sqlx::query!(
        r#"SELECT m.title_id AS "title_id!", m.title, m.destination, m.version FROM disk_moves m
           WHERE m.title_id IS NOT NULL AND m.state IN ('clearing', 'done')"#
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| MovedTitle {
            title_id: row.title_id,
            title: row.title,
            destination: row.destination.into(),
            version: row.version,
        })
        .collect())
}

/// Only once: two clicks undo one move.
pub async fn begin_undo(pool: &SqlitePool, id: i64) -> Result<bool> {
    let begun = sqlx::query!(
        "UPDATE disk_moves SET state = 'undoing', reason = NULL, finished_at = NULL
         WHERE id = ? AND state = 'done'",
        id
    )
    .execute(pool)
    .await?;
    Ok(begun.rows_affected() > 0)
}

/// Takes what is in the folders the owner left out off the plan.
pub async fn drop_skipped(pool: &SqlitePool, disk: &Disk) -> Result<()> {
    for folder in &disk.skipped_folders {
        let inside = format!("{folder}/");
        sqlx::query!(
            "DELETE FROM disk_items WHERE disk = ? AND status NOT IN ('importing', 'imported')
               AND (path = ? OR substr(path, 1, length(?)) = ?)",
            disk.name,
            folder,
            inside,
            inside
        )
        .execute(pool)
        .await?;
    }
    Ok(())
}
