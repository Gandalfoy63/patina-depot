//! Requests: people ask the owner for a game or a system file. Everyone who
//! asks for the same thing follows one request; the owner approves,
//! declines or fulfils it, and each change lands in its timeline.

use std::collections::HashMap;

use patina_core::platform::Platform;
use patina_core::requests::{
    AdminRequest, CreateRequest, DepotRequest, MAX_DECLINE_REASON_CHARACTERS,
    MAX_OPEN_REQUESTS_PER_PERSON, MAX_REQUEST_NOTE_CHARACTERS, MAX_REQUEST_TITLE_CHARACTERS,
    OpenRequest, RequestEvent, RequestFollower, RequestKind, RequestStatus,
};
use patina_core::system::SystemFileKind;
use sqlx::{Sqlite, SqlitePool, Transaction};

use crate::db::now_seconds;
use crate::error::{ApiError, ApiResult};
use crate::library;

/// The longest catalog key part, on each side of the colon.
const MAX_CATALOG_KEY_PART: usize = 64;

/// A request as it is stored, before its timeline is attached.
struct RequestRow {
    id: i64,
    kind: String,
    title: String,
    platform: String,
    catalog_key: Option<String>,
    system_kind: Option<String>,
    status: String,
    progress: Option<f64>,
    game_id: Option<String>,
    decline_reason: Option<String>,
    created_at: i64,
    updated_at: i64,
}

/// A checked `CreateRequest`.
#[derive(Debug, PartialEq, Eq)]
struct NewRequest {
    kind: RequestKind,
    title: String,
    platform: Platform,
    catalog_key: Option<String>,
    system_kind: Option<SystemFileKind>,
    match_key: String,
    note: Option<String>,
}

/// Trimmed text of 1 to `max` characters without control characters, or
/// None when empty. `allow_newlines` keeps line breaks in notes.
fn optional_text(
    value: Option<&str>,
    max: usize,
    field: &str,
    allow_newlines: bool,
) -> ApiResult<Option<String>> {
    let Some(trimmed) = value.map(str::trim).filter(|text| !text.is_empty()) else {
        return Ok(None);
    };
    if trimmed.chars().count() > max {
        return Err(ApiError::InvalidInput(format!(
            "The {field} must be {max} characters or fewer."
        )));
    }
    let is_refused = |character: char| {
        character.is_control() && !(allow_newlines && matches!(character, '\n' | '\r'))
    };
    if trimmed.chars().any(is_refused) {
        return Err(ApiError::InvalidInput(format!(
            "The {field} cannot contain control characters."
        )));
    }
    Ok(Some(trimmed.to_owned()))
}

/// `store:id`, such as `steam:620`: letters, digits and `_.-` only.
fn catalog_key(value: Option<&str>) -> ApiResult<Option<String>> {
    let Some(key) = value.map(str::trim).filter(|key| !key.is_empty()) else {
        return Ok(None);
    };
    let is_part = |part: &str| {
        (1..=MAX_CATALOG_KEY_PART).contains(&part.len())
            && part.chars().all(|character| {
                character.is_ascii_alphanumeric() || matches!(character, '_' | '.' | '-')
            })
    };
    match key.split_once(':') {
        Some((store, id)) if is_part(store) && is_part(id) => Ok(Some(key.to_owned())),
        _ => Err(ApiError::InvalidInput(
            "The catalog key must look like store:id.".to_owned(),
        )),
    }
}

/// Lowercase with single spaces, so "Hollow  Knight" and "hollow knight"
/// join one request.
fn match_key(title: &str) -> String {
    title
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn check(request: &CreateRequest) -> ApiResult<NewRequest> {
    let note = optional_text(
        request.note.as_deref(),
        MAX_REQUEST_NOTE_CHARACTERS,
        "note",
        true,
    )?;
    match request.kind {
        RequestKind::Game => {
            let title = optional_text(
                Some(&request.title),
                MAX_REQUEST_TITLE_CHARACTERS,
                "title",
                false,
            )?
            .ok_or_else(|| ApiError::InvalidInput("Name the game.".to_owned()))?;
            Ok(NewRequest {
                kind: RequestKind::Game,
                match_key: match_key(&title),
                title,
                platform: request.platform,
                catalog_key: catalog_key(request.catalog_key.as_deref())?,
                system_kind: None,
                note,
            })
        }
        RequestKind::SystemFile => {
            let system_kind = request.system_kind.ok_or_else(|| {
                ApiError::InvalidInput("Say which system file you need.".to_owned())
            })?;
            if system_kind.platform() != request.platform {
                return Err(ApiError::InvalidInput(
                    "This system file belongs to another platform.".to_owned(),
                ));
            }
            Ok(NewRequest {
                kind: RequestKind::SystemFile,
                title: system_kind.as_text().to_owned(),
                platform: request.platform,
                catalog_key: None,
                system_kind: Some(system_kind),
                match_key: system_kind.as_text().to_owned(),
                note,
            })
        }
    }
}

/// Records a new status and its timeline step.
async fn set_status(
    transaction: &mut Transaction<'_, Sqlite>,
    request_id: i64,
    status: RequestStatus,
    now: i64,
) -> ApiResult<()> {
    let text = status.as_text();
    sqlx::query!(
        "UPDATE requests SET status = ?, updated_at = ? WHERE id = ?",
        text,
        now,
        request_id
    )
    .execute(&mut **transaction)
    .await?;
    sqlx::query!(
        "INSERT INTO request_events (request_id, status, at) VALUES (?, ?, ?)",
        request_id,
        text,
        now
    )
    .execute(&mut **transaction)
    .await?;
    Ok(())
}

/// Whether the person can already download a ready game of this name.
async fn is_on_depot(pool: &SqlitePool, user_id: i64, new: &NewRequest) -> ApiResult<bool> {
    let platform = new.platform.info().folder;
    let found = sqlx::query_scalar!(
        r#"SELECT g.title FROM games g JOIN users u ON u.id = ?
           WHERE g.kind = 'game' AND g.status = 'ready' AND g.is_missing = 0 AND g.platform = ?
             AND (u.can_see_all_games = 1
                  OR EXISTS (SELECT 1 FROM user_games ug WHERE ug.user_id = u.id AND ug.game_id = g.family_id))"#,
        user_id,
        platform
    )
    .fetch_all(pool)
    .await?;
    Ok(found.iter().any(|title| match_key(title) == new.match_key))
}

/// Asks for a game or a system file, or joins the open request for the
/// same thing. Asking again for something already followed changes nothing.
pub async fn create(pool: &SqlitePool, user_id: i64, request: &CreateRequest) -> ApiResult<i64> {
    let new = check(request)?;
    if new.kind == RequestKind::Game && is_on_depot(pool, user_id, &new).await? {
        return Err(ApiError::Conflict(
            "This game is on the Depot already: find it in your library.".to_owned(),
        ));
    }
    let kind = new.kind.as_text();
    let platform = new.platform.info().folder;
    let now = now_seconds();
    let mut transaction = pool.begin().await?;

    let open = sqlx::query_scalar!(
        r#"SELECT id AS "id!" FROM requests
           WHERE kind = ? AND platform = ?
             AND status NOT IN ('ready', 'declined', 'cancelled')
             AND (match_key = ? OR (catalog_key IS NOT NULL AND catalog_key = ?))
           ORDER BY created_at LIMIT 1"#,
        kind,
        platform,
        new.match_key,
        new.catalog_key
    )
    .fetch_optional(&mut *transaction)
    .await?;
    if let Some(id) = open {
        let is_following = sqlx::query_scalar!(
            r#"SELECT 1 AS "found!: i64" FROM request_followers WHERE request_id = ? AND user_id = ?"#,
            id,
            user_id
        )
        .fetch_optional(&mut *transaction)
        .await?
        .is_some();
        if is_following {
            return Ok(id);
        }
    }

    let following = sqlx::query_scalar!(
        r#"SELECT COUNT(*) AS "count!: i64" FROM request_followers f JOIN requests r ON r.id = f.request_id
           WHERE f.user_id = ? AND r.status NOT IN ('ready', 'declined', 'cancelled')"#,
        user_id
    )
    .fetch_one(&mut *transaction)
    .await?;
    if following >= i64::from(MAX_OPEN_REQUESTS_PER_PERSON) {
        return Err(ApiError::Conflict(format!(
            "You follow {MAX_OPEN_REQUESTS_PER_PERSON} open requests. Withdraw one, or wait until some are ready."
        )));
    }

    let (id, is_requester) = match open {
        Some(id) => (id, false),
        None => {
            let id = sqlx::query_scalar!(
                r#"INSERT INTO requests (kind, title, platform, catalog_key, system_kind, match_key, created_at, updated_at)
                   VALUES (?, ?, ?, ?, ?, ?, ?, ?) RETURNING id AS "id!""#,
                kind,
                new.title,
                platform,
                new.catalog_key,
                new.system_kind.map(SystemFileKind::as_text),
                new.match_key,
                now,
                now
            )
            .fetch_one(&mut *transaction)
            .await?;
            set_status(&mut transaction, id, RequestStatus::Requested, now).await?;
            (id, true)
        }
    };
    sqlx::query!(
        "INSERT INTO request_followers (request_id, user_id, is_requester, note, followed_at) VALUES (?, ?, ?, ?, ?)",
        id,
        user_id,
        is_requester,
        new.note,
        now
    )
    .execute(&mut *transaction)
    .await?;
    transaction.commit().await?;
    tracing::info!(
        request_id = id,
        joined = !is_requester,
        "a request was made"
    );
    Ok(id)
}

/// A download the owner starts without anyone asking: a request that is
/// searching already, followed by nobody.
pub async fn create_for_owner(
    pool: &SqlitePool,
    title: &str,
    platform: patina_core::platform::Platform,
) -> ApiResult<i64> {
    let title = crate::validate::name(title, "title")?;
    let platform = platform.info().folder;
    let match_key = title.to_lowercase();
    let now = now_seconds();
    let mut transaction = pool.begin().await?;
    // `searched_at` keeps the worker from searching while the download starts.
    let id = sqlx::query_scalar!(
        r#"INSERT INTO requests (kind, title, platform, match_key, status, searched_at, created_at, updated_at)
           VALUES ('game', ?, ?, ?, 'approved', ?, ?, ?) RETURNING id AS "id!""#,
        title,
        platform,
        match_key,
        now,
        now,
        now
    )
    .fetch_one(&mut *transaction)
    .await?;
    set_status(&mut transaction, id, RequestStatus::Searching, now).await?;
    transaction.commit().await?;
    Ok(id)
}

/// Stops following a request. A request nobody follows any more, and that
/// the owner has not fulfilled, is cancelled.
pub async fn withdraw(pool: &SqlitePool, user_id: i64, request_id: i64) -> ApiResult<()> {
    let mut transaction = pool.begin().await?;
    let removed = sqlx::query!(
        "DELETE FROM request_followers WHERE request_id = ? AND user_id = ?",
        request_id,
        user_id
    )
    .execute(&mut *transaction)
    .await?
    .rows_affected();
    if removed == 0 {
        return Err(ApiError::NotFound);
    }
    let row = sqlx::query!(
        r#"SELECT status, (SELECT COUNT(*) FROM request_followers WHERE request_id = ?1) AS "followers!: i64"
           FROM requests WHERE id = ?1"#,
        request_id
    )
    .fetch_one(&mut *transaction)
    .await?;
    let is_open = RequestStatus::from_text(&row.status).is_some_and(RequestStatus::is_open);
    if row.followers == 0 && is_open {
        set_status(
            &mut transaction,
            request_id,
            RequestStatus::Cancelled,
            now_seconds(),
        )
        .await?;
    }
    transaction.commit().await?;
    Ok(())
}

/// The open request for a catalog game, whoever made it.
pub async fn open_for(pool: &SqlitePool, catalog_key: &str) -> ApiResult<Option<OpenRequest>> {
    let Some(key) = self::catalog_key(Some(catalog_key))? else {
        return Ok(None);
    };
    let row = sqlx::query!(
        r#"SELECT id AS "id!", status FROM requests
           WHERE catalog_key = ? AND status NOT IN ('ready', 'declined', 'cancelled')
           ORDER BY created_at LIMIT 1"#,
        key
    )
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|row| OpenRequest {
        id: row.id,
        status: parse_status(&row.status),
    }))
}

fn parse_status(text: &str) -> RequestStatus {
    RequestStatus::from_text(text).unwrap_or(RequestStatus::Requested)
}

fn parse_kind(text: &str) -> RequestKind {
    RequestKind::from_text(text).unwrap_or(RequestKind::Game)
}

/// Timelines of the given requests, oldest step first.
async fn events_of(pool: &SqlitePool, ids: &[i64]) -> ApiResult<HashMap<i64, Vec<RequestEvent>>> {
    let mut events: HashMap<i64, Vec<RequestEvent>> = HashMap::new();
    if ids.is_empty() {
        return Ok(events);
    }
    let ids_json = serde_json::to_string(ids).map_err(|_| ApiError::Internal)?;
    let rows = sqlx::query!(
        r#"SELECT request_id, status, at FROM request_events
           WHERE request_id IN (SELECT value FROM json_each(?)) ORDER BY at, id"#,
        ids_json
    )
    .fetch_all(pool)
    .await?;
    for row in rows {
        events
            .entry(row.request_id)
            .or_default()
            .push(RequestEvent {
                status: parse_status(&row.status),
                at: row.at,
            });
    }
    Ok(events)
}

/// The requests a person follows, the latest change first.
pub async fn for_user(pool: &SqlitePool, user_id: i64) -> ApiResult<Vec<DepotRequest>> {
    let rows = sqlx::query!(
        r#"SELECT r.id AS "id!", r.kind, r.title, r.platform, r.catalog_key, r.system_kind, r.status,
                  r.progress, r.game_id, r.decline_reason, r.created_at, r.updated_at,
                  f.is_requester AS "is_requester: bool",
                  (SELECT COUNT(*) FROM request_followers c WHERE c.request_id = r.id) AS "follower_count!: i64"
           FROM requests r JOIN request_followers f ON f.request_id = r.id AND f.user_id = ?
           ORDER BY r.updated_at DESC, r.id DESC"#,
        user_id
    )
    .fetch_all(pool)
    .await?;
    let ids: Vec<i64> = rows.iter().map(|row| row.id).collect();
    let mut events = events_of(pool, &ids).await?;
    Ok(rows
        .into_iter()
        .map(|row| {
            let stored = RequestRow {
                id: row.id,
                kind: row.kind,
                title: row.title,
                platform: row.platform,
                catalog_key: row.catalog_key,
                system_kind: row.system_kind,
                status: row.status,
                progress: row.progress,
                game_id: row.game_id,
                decline_reason: row.decline_reason,
                created_at: row.created_at,
                updated_at: row.updated_at,
            };
            to_client(
                stored,
                row.is_requester,
                row.follower_count,
                events.remove(&row.id).unwrap_or_default(),
            )
        })
        .collect())
}

fn to_client(
    row: RequestRow,
    is_requester: bool,
    follower_count: i64,
    events: Vec<RequestEvent>,
) -> DepotRequest {
    let status = parse_status(&row.status);
    DepotRequest {
        id: row.id,
        kind: parse_kind(&row.kind),
        title: row.title,
        platform: library::parse_platform(&row.platform),
        catalog_key: row.catalog_key,
        system_kind: row
            .system_kind
            .as_deref()
            .and_then(SystemFileKind::from_text),
        status,
        #[allow(clippy::cast_possible_truncation)]
        progress: row.progress.map(|progress| progress as f32),
        // Only a ready request points at a game the person can open.
        game_id: row.game_id.filter(|_| status == RequestStatus::Ready),
        decline_reason: row.decline_reason,
        is_requester,
        follower_count: u32::try_from(follower_count).unwrap_or(u32::MAX),
        events,
        created_at: row.created_at,
        updated_at: row.updated_at,
    }
}

/// Every request, the latest change first, with who follows it.
pub async fn for_owner(pool: &SqlitePool) -> ApiResult<Vec<AdminRequest>> {
    let rows = sqlx::query_as!(
        RequestRow,
        r#"SELECT id AS "id!", kind, title, platform, catalog_key, system_kind, status, progress,
                  game_id, decline_reason, created_at, updated_at
           FROM requests ORDER BY updated_at DESC, id DESC"#
    )
    .fetch_all(pool)
    .await?;
    let notes: HashMap<i64, String> = sqlx::query!(
        r#"SELECT id AS "id!", acquisition_note AS "note!" FROM requests
           WHERE acquisition_note IS NOT NULL"#
    )
    .fetch_all(pool)
    .await?
    .into_iter()
    .map(|row| (row.id, row.note))
    .collect();
    let followers = sqlx::query!(
        r#"SELECT f.request_id, f.user_id, u.display_name, f.is_requester AS "is_requester: bool",
                  f.note, f.followed_at
           FROM request_followers f JOIN users u ON u.id = f.user_id
           ORDER BY f.followed_at"#
    )
    .fetch_all(pool)
    .await?;
    let mut followers_by_request: HashMap<i64, Vec<RequestFollower>> = HashMap::new();
    for row in followers {
        followers_by_request
            .entry(row.request_id)
            .or_default()
            .push(RequestFollower {
                user_id: row.user_id,
                display_name: row.display_name,
                is_requester: row.is_requester,
                note: row.note,
                followed_at: row.followed_at,
            });
    }
    let ids: Vec<i64> = rows.iter().map(|row| row.id).collect();
    let mut events = events_of(pool, &ids).await?;
    Ok(rows
        .into_iter()
        .map(|row| AdminRequest {
            id: row.id,
            kind: parse_kind(&row.kind),
            title: row.title,
            platform: library::parse_platform(&row.platform),
            catalog_key: row.catalog_key,
            system_kind: row
                .system_kind
                .as_deref()
                .and_then(SystemFileKind::from_text),
            status: parse_status(&row.status),
            #[allow(clippy::cast_possible_truncation)]
            progress: row.progress.map(|progress| progress as f32),
            game_id: row.game_id,
            decline_reason: row.decline_reason,
            acquisition_note: notes.get(&row.id).and_then(|note| {
                serde_json::from_value(serde_json::Value::String(note.clone())).ok()
            }),
            followers: followers_by_request.remove(&row.id).unwrap_or_default(),
            events: events.remove(&row.id).unwrap_or_default(),
            created_at: row.created_at,
            updated_at: row.updated_at,
        })
        .collect())
}

/// The status and kind of a request, inside a transaction.
async fn current(
    transaction: &mut Transaction<'_, Sqlite>,
    request_id: i64,
) -> ApiResult<(RequestStatus, RequestKind)> {
    let row = sqlx::query!("SELECT status, kind FROM requests WHERE id = ?", request_id)
        .fetch_optional(&mut **transaction)
        .await?
        .ok_or(ApiError::NotFound)?;
    Ok((parse_status(&row.status), parse_kind(&row.kind)))
}

/// Moves an open request from one of `from` to `to`, with its timeline
/// step. Returns false when it was not in one of `from` (someone answered
/// it meanwhile).
pub async fn advance(
    pool: &SqlitePool,
    request_id: i64,
    from: &[RequestStatus],
    to: RequestStatus,
) -> ApiResult<bool> {
    let mut transaction = pool.begin().await?;
    let (status, _) = current(&mut transaction, request_id).await?;
    if !from.contains(&status) {
        return Ok(false);
    }
    set_status(&mut transaction, request_id, to, now_seconds()).await?;
    transaction.commit().await?;
    Ok(true)
}

/// The owner agrees to get it. Only a new request can be approved.
pub async fn approve(pool: &SqlitePool, request_id: i64) -> ApiResult<()> {
    let mut transaction = pool.begin().await?;
    let (status, _) = current(&mut transaction, request_id).await?;
    if status != RequestStatus::Requested {
        return Err(ApiError::Conflict(
            "Only a new request can be approved.".to_owned(),
        ));
    }
    set_status(
        &mut transaction,
        request_id,
        RequestStatus::Approved,
        now_seconds(),
    )
    .await?;
    transaction.commit().await?;
    Ok(())
}

/// The owner will not get it. The reason, if any, is shown to followers.
pub async fn decline(pool: &SqlitePool, request_id: i64, reason: Option<&str>) -> ApiResult<()> {
    let reason = optional_text(reason, MAX_DECLINE_REASON_CHARACTERS, "reason", true)?;
    let mut transaction = pool.begin().await?;
    let (status, _) = current(&mut transaction, request_id).await?;
    if !status.is_open() {
        return Err(ApiError::Conflict(
            "This request is closed already.".to_owned(),
        ));
    }
    sqlx::query!(
        "UPDATE requests SET decline_reason = ?, progress = NULL WHERE id = ?",
        reason,
        request_id
    )
    .execute(&mut *transaction)
    .await?;
    set_status(
        &mut transaction,
        request_id,
        RequestStatus::Declined,
        now_seconds(),
    )
    .await?;
    transaction.commit().await?;
    Ok(())
}

/// The owner has it. A game request names the game, and everyone following
/// the request gets access to it. System files follow game access, so a
/// system file request needs no game.
pub async fn fulfil(pool: &SqlitePool, request_id: i64, game_id: Option<&str>) -> ApiResult<()> {
    let mut transaction = pool.begin().await?;
    let (status, kind) = current(&mut transaction, request_id).await?;
    if !status.is_open() {
        return Err(ApiError::Conflict(
            "This request is closed already.".to_owned(),
        ));
    }
    let family_id = match kind {
        RequestKind::SystemFile => None,
        RequestKind::Game => {
            let game_id = game_id.ok_or_else(|| {
                ApiError::InvalidInput("Choose the game that answers it.".to_owned())
            })?;
            let family = sqlx::query_scalar!(
                "SELECT family_id FROM games WHERE (id = ?1 OR family_id = ?1) AND kind = 'game' LIMIT 1",
                game_id
            )
            .fetch_optional(&mut *transaction)
            .await?
            .ok_or_else(|| ApiError::InvalidInput("That game is not on the Depot.".to_owned()))?;
            Some(family)
        }
    };
    sqlx::query!(
        "UPDATE requests SET game_id = ?, progress = NULL WHERE id = ?",
        family_id,
        request_id
    )
    .execute(&mut *transaction)
    .await?;
    if let Some(family_id) = &family_id {
        // The requester's feed entry; the Depot applies their privacy on read.
        let now = now_seconds();
        sqlx::query!(
            "INSERT INTO activity (kind, user_id, depot_game_id, game_title, game_platform, created_at)
             SELECT 'request_fulfilled', f.user_id, ?1, r.title, r.platform, ?2
             FROM request_followers f JOIN requests r ON r.id = f.request_id
             WHERE f.request_id = ?3 AND f.is_requester = 1",
            family_id,
            now,
            request_id
        )
        .execute(&mut *transaction)
        .await?;
        sqlx::query!(
            "INSERT OR IGNORE INTO user_games (user_id, game_id)
             SELECT f.user_id, ? FROM request_followers f JOIN users u ON u.id = f.user_id
             WHERE f.request_id = ? AND u.can_see_all_games = 0",
            family_id,
            request_id
        )
        .execute(&mut *transaction)
        .await?;
    }
    set_status(
        &mut transaction,
        request_id,
        RequestStatus::Ready,
        now_seconds(),
    )
    .await?;
    transaction.commit().await?;
    tracing::info!(request_id, "a request was fulfilled");
    Ok(())
}

/// Requests waiting for the owner's answer, for the dashboard.
pub async fn count_to_approve(pool: &SqlitePool) -> ApiResult<u32> {
    let count = sqlx::query_scalar!(
        r#"SELECT COUNT(*) AS "count!: i64" FROM requests WHERE status = 'requested'"#
    )
    .fetch_one(pool)
    .await?;
    Ok(u32::try_from(count).unwrap_or(u32::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(title: &str) -> CreateRequest {
        CreateRequest {
            kind: RequestKind::Game,
            title: title.to_owned(),
            platform: Platform::Pc,
            catalog_key: None,
            system_kind: None,
            note: None,
        }
    }

    #[test]
    fn titles_join_regardless_of_case_and_spacing() {
        assert_eq!(match_key("  Hollow   Knight "), "hollow knight");
        assert_eq!(match_key("HOLLOW KNIGHT"), match_key("hollow knight"));
    }

    #[test]
    fn checks_titles_notes_and_catalog_keys() {
        assert!(check(&game("   ")).is_err(), "a title is needed");
        assert!(check(&game(&"x".repeat(MAX_REQUEST_TITLE_CHARACTERS + 1))).is_err());
        assert!(check(&game("Bad\u{7}title")).is_err());

        let mut with_note = game("Celeste");
        with_note.note = Some("For the weekend.\nThanks".to_owned());
        assert_eq!(
            check(&with_note).unwrap().note.as_deref(),
            Some("For the weekend.\nThanks")
        );
        with_note.note = Some("x".repeat(MAX_REQUEST_NOTE_CHARACTERS + 1));
        assert!(check(&with_note).is_err());

        for (key, is_valid) in [
            ("steam:620", true),
            ("epic:a1b2-c3", true),
            ("steam:", false),
            ("620", false),
            ("steam:6 20", false),
            ("steam:../../etc", false),
        ] {
            let mut request = game("Portal 2");
            request.catalog_key = Some(key.to_owned());
            assert_eq!(check(&request).is_ok(), is_valid, "{key}");
        }
    }

    #[test]
    fn a_system_file_must_match_its_platform() {
        let mut request = CreateRequest {
            kind: RequestKind::SystemFile,
            title: String::new(),
            platform: Platform::Ps2,
            catalog_key: Some("steam:620".to_owned()),
            system_kind: Some(SystemFileKind::Ps2Bios),
            note: None,
        };
        let checked = check(&request).unwrap();
        assert_eq!(checked.title, "ps2_bios");
        assert_eq!(
            checked.catalog_key, None,
            "system files carry no catalog key"
        );

        request.platform = Platform::Switch;
        assert!(check(&request).is_err());
        request.system_kind = None;
        assert!(check(&request).is_err());
    }
}
