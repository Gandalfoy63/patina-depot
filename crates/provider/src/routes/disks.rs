//! `/api/v1/admin/disks`, `/folders` and `/disk-history`: folders of the
//! shares tree the Depot imports games from by itself.

use std::collections::HashSet;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{delete, get, patch, post};
use axum::{Json, Router};
use patina_core::api::{
    AddDisk, DiskAnswer, DiskAnswers, DiskAnswersResult, DiskChanges, DiskImport, DiskItem,
    DiskItemStatus, DiskItems, DiskMove, DiskMoveState, DiskMoves, FolderListing, ImportDisk,
    ImportDisks, ImportGuess, LeftAloneReason,
};
use serde::Deserialize;

use crate::auth::Owner;
use crate::db::now_seconds;
use crate::disks::shares::{self, ShareError};
use crate::disks::store::{self, Disk, Item, Move, MoveState, Status};
use crate::disks::{self, SCAN_INTERVAL_SECONDS};
use crate::error::{ApiError, ApiResult};
use crate::imports;
use crate::state::AppState;

const PAGE: i64 = 100;
const MAX_NAME_CHARACTERS: usize = 80;
const MAX_SKIPPED: usize = 200;
const MAX_SEARCH_CHARACTERS: usize = 200;
const MAX_PATH_CHARACTERS: usize = 4096;
const MAX_IMPORT_IDS: usize = 5000;
const MAX_ANSWERS: usize = 500;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/folders", get(folders))
        .route("/disks", get(list).post(add))
        .route("/disks/{name}", delete(remove).patch(change))
        .route("/disks/{name}/scan", post(scan))
        .route("/disks/{name}/stop", post(stop))
        .route("/disks/{name}/items", get(items))
        .route("/disks/{name}/items/{id}", patch(answer))
        .route("/disks/{name}/answers", post(answer_several))
        .route("/disks/{name}/import", post(import))
        .route("/disk-history", get(history))
        .route("/disk-history/{id}/undo", post(undo))
}

impl From<ShareError> for ApiError {
    fn from(error: ShareError) -> Self {
        match error {
            ShareError::Outside => Self::InvalidInput(error.to_string()),
            _ => Self::Conflict(error.to_string()),
        }
    }
}

/// Imports and the shares tree are both needed.
fn check_enabled(state: &AppState) -> ApiResult<()> {
    if state.config.shares_dir.is_none() {
        return Err(ShareError::NoTree.into());
    }
    if state.config.import.is_none() {
        return Err(ApiError::Conflict(
            "Imports are off. Choose an import folder in Settings to turn them on.".to_owned(),
        ));
    }
    Ok(())
}

async fn find(state: &AppState, name: &str) -> ApiResult<Disk> {
    store::disk(&state.pool, name)
        .await?
        .ok_or(ApiError::NotFound)
}

#[derive(Deserialize)]
struct FolderQuery {
    #[serde(default)]
    path: String,
}

async fn folders(
    State(state): State<AppState>,
    _owner: Owner,
    Query(query): Query<FolderQuery>,
) -> ApiResult<Json<FolderListing>> {
    if query.path.len() > MAX_PATH_CHARACTERS {
        return Err(ShareError::Outside.into());
    }
    Ok(Json(disks::list_folder(&state, query.path).await??))
}

async fn list(State(state): State<AppState>, _owner: Owner) -> ApiResult<Json<ImportDisks>> {
    let has_shares = state.config.shares_dir.is_some();
    let has_import_folder = state.config.import.is_some();
    let saved = if has_shares {
        store::disks(&state.pool).await?
    } else {
        Vec::new()
    };
    let looks = saved.iter().map(|disk| disks::look_at(&state, disk));
    let looks = futures_util::future::join_all(looks).await;
    let mut listed = Vec::new();
    for (disk, look) in saved.into_iter().zip(looks) {
        let counts = store::counts(&state.pool, &disk.name).await?;
        let is_due = disk.is_automatic && look.is_ok();
        listed.push(ImportDisk {
            activity: state.disks.activity(&disk),
            is_available: look.is_ok(),
            is_writable: look.is_ok_and(|(_, is_writable)| is_writable),
            mode: disk.mode,
            is_automatic: disk.is_automatic,
            scanned_at: disk.scanned_at,
            next_scan_at: disk.next_scan_at.max(disk.stopped_until).filter(|_| is_due),
            skipped_folders: disk.skipped_folders,
            is_scan_requested: disk.is_scan_requested,
            asked_for: store::asked_for(&state.pool, &disk.name).await?,
            counts,
            path: disk.path,
            name: disk.name,
        });
    }
    Ok(Json(ImportDisks {
        is_enabled: has_shares && has_import_folder,
        has_shares,
        has_import_folder,
        disks: listed,
        platforms: imports::platform_choices(),
        leftovers: state.disks.leftovers(),
    }))
}

async fn add(
    State(state): State<AppState>,
    _owner: Owner,
    Json(request): Json<AddDisk>,
) -> ApiResult<StatusCode> {
    check_enabled(&state)?;
    if request.path.len() > MAX_PATH_CHARACTERS {
        return Err(ShareError::Outside.into());
    }
    let path = disks::check_new_disk(&state, request.path).await??;
    let given = request.name.as_deref().map(str::trim);
    let name = given
        .filter(|name| !name.is_empty())
        .or_else(|| path.rsplit('/').next())
        .unwrap_or(&path)
        .to_owned();
    let is_valid = name.chars().count() <= MAX_NAME_CHARACTERS
        && !name.contains('/')
        && !name.starts_with('.')
        && !name.chars().any(char::is_control);
    if !is_valid {
        return Err(ApiError::InvalidInput(
            "A name is 1 to 80 characters, without slashes or a leading dot.".to_owned(),
        ));
    }
    if !store::add_disk(&state.pool, &name, &path).await? {
        return Err(ApiError::Conflict(
            "There is a disk with this name already. Give this one another name.".to_owned(),
        ));
    }
    tracing::info!(name, "a disk was added");
    state.disks.wake_scan();
    Ok(StatusCode::CREATED)
}

/// Forgets the disk and its plan. Touches no file; the history stays.
async fn remove(
    State(state): State<AppState>,
    _owner: Owner,
    Path(name): Path<String>,
) -> ApiResult<StatusCode> {
    find(&state, &name).await?;
    if !store::remove_disk(&state.pool, &name).await? {
        // Its importing starts nothing new after this.
        let until = now_seconds() + SCAN_INTERVAL_SECONDS;
        store::stop_until(&state.pool, &name, Some(until)).await?;
        return Err(ApiError::Conflict(
            "A game of this disk is being moved. Try again when it is done.".to_owned(),
        ));
    }
    state.disks.stop_scan(&name);
    crate::health::resolve(
        &state.pool,
        patina_core::api::AlertKind::ImportFailed,
        &name,
    )
    .await?;
    tracing::info!(name, "a disk was forgotten");
    Ok(StatusCode::NO_CONTENT)
}

async fn change(
    State(state): State<AppState>,
    _owner: Owner,
    Path(name): Path<String>,
    Json(changes): Json<DiskChanges>,
) -> ApiResult<StatusCode> {
    let mut disk = find(&state, &name).await?;
    if let Some(mode) = changes.mode {
        disk.mode = mode;
    }
    if let Some(is_automatic) = changes.is_automatic {
        disk.is_automatic = is_automatic;
    }
    let mut has_new_folders = false;
    if let Some(folders) = changes.skipped_folders {
        if folders.len() > MAX_SKIPPED {
            return Err(ApiError::InvalidInput(
                "Up to 200 folders can be left out.".to_owned(),
            ));
        }
        let mut skipped = Vec::new();
        for folder in folders {
            let clean = shares::clean_relative(&folder)?;
            let clean = clean.to_str().ok_or(ShareError::Outside)?.to_owned();
            if clean.is_empty() || clean.len() > MAX_PATH_CHARACTERS {
                return Err(ShareError::Outside.into());
            }
            if !skipped.contains(&clean) {
                skipped.push(clean);
            }
        }
        has_new_folders = skipped != disk.skipped_folders;
        disk.skipped_folders = skipped;
    }
    store::set_options(&state.pool, &disk).await?;
    if changes.is_automatic == Some(true) {
        // Going on is also the end of a stop.
        store::stop_until(&state.pool, &name, None).await?;
    }
    if has_new_folders {
        // Nothing from a folder left out goes in, not even before the scan.
        store::drop_skipped(&state.pool, &disk).await?;
        state.disks.stop_scan(&name);
        if disk.is_automatic {
            store::request_rescan(&state.pool, &name).await?;
        }
    }
    state.disks.wake_scan();
    state.disks.wake_import();
    Ok(StatusCode::NO_CONTENT)
}

async fn scan(
    State(state): State<AppState>,
    _owner: Owner,
    Path(name): Path<String>,
) -> ApiResult<StatusCode> {
    check_enabled(&state)?;
    let disk = find(&state, &name).await?;
    if state.disks.is_scanning(&name) {
        return Ok(StatusCode::ACCEPTED);
    }
    disks::look_at(&state, &disk).await?;
    store::request_scan(&state.pool, &name).await?;
    state.disks.wake_scan();
    Ok(StatusCode::ACCEPTED)
}

/// Ends the scan, and the import after the item that is going in now.
async fn stop(
    State(state): State<AppState>,
    _owner: Owner,
    Path(name): Path<String>,
) -> ApiResult<StatusCode> {
    find(&state, &name).await?;
    let until = now_seconds() + SCAN_INTERVAL_SECONDS;
    store::stop_until(&state.pool, &name, Some(until)).await?;
    store::clear_requests(&state.pool, &name).await?;
    state.disks.stop_scan(&name);
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct ItemQuery {
    status: String,
    #[serde(default)]
    search: String,
    #[serde(default)]
    cursor: i64,
}

fn shown_status(item: &Item) -> DiskItemStatus {
    match item.plan.status {
        Status::Ready => DiskItemStatus::Ready,
        Status::NeedsAnswer | Status::Found => DiskItemStatus::NeedsAnswer,
        Status::Duplicate => DiskItemStatus::Duplicate,
        Status::LeftAlone => DiskItemStatus::LeftAlone {
            reason: item
                .plan
                .left_alone_reason()
                .unwrap_or(LeftAloneReason::ByOwner),
        },
        Status::Importing => DiskItemStatus::Importing,
        Status::Imported => DiskItemStatus::Imported,
        Status::Failed => {
            let code = item.plan.problem();
            DiskItemStatus::Failed {
                reason: disks::sentence(code).to_owned(),
                code,
            }
        }
    }
}

fn shown_item(item: Item) -> DiskItem {
    let status = shown_status(&item);
    let name = item.path.rsplit('/').next().unwrap_or_default();
    DiskItem {
        id: item.id,
        kind: item.kind,
        size_bytes: item.size,
        guess: item.reading.or(item.last_reading).map_or_else(
            || ImportGuess {
                title: name.to_owned(),
                platform: None,
                format: None,
                version: None,
                is_verified: false,
                system_kind: None,
            },
            |reading| reading.guess,
        ),
        matches: item.matches.unwrap_or_default(),
        goes_with: item.plan.goes_with,
        destination: item.plan.destination,
        same_as: item.plan.same_as,
        is_answered: item.answer.is_some(),
        status,
        path: item.path,
    }
}

fn searched(text: &str) -> String {
    text.trim().chars().take(MAX_SEARCH_CHARACTERS).collect()
}

async fn items(
    State(state): State<AppState>,
    _owner: Owner,
    Path(name): Path<String>,
    Query(query): Query<ItemQuery>,
) -> ApiResult<Json<DiskItems>> {
    find(&state, &name).await?;
    let status = Status::parse(&query.status)
        .ok_or_else(|| ApiError::InvalidInput("There is no such status.".to_owned()))?;
    let search = searched(&query.search);
    let mut found =
        store::page(&state.pool, &name, status, &search, query.cursor, PAGE + 1).await?;
    let has_more = found.len() > usize::try_from(PAGE).unwrap_or(usize::MAX);
    if has_more {
        found.pop();
    }
    Ok(Json(DiskItems {
        next_cursor: found.last().filter(|_| has_more).map(|item| item.id),
        items: found.into_iter().map(shown_item).collect(),
        folders: store::folders(&state.pool, &name, status, &search).await?,
    }))
}

/// Keeps one answer. The plan is worked out by the caller.
async fn save_answer(state: &AppState, disk: &str, id: i64, answer: DiskAnswer) -> ApiResult<()> {
    let item = store::items(&state.pool, disk, Some(id))
        .await?
        .pop()
        .ok_or(ApiError::NotFound)?;
    let (request, is_left) = match answer {
        DiskAnswer::Import { request } => {
            if !disks::is_importable(&item) {
                return Err(ApiError::Conflict(
                    "This is always left alone: it is a console's own data, or it is not finished."
                        .to_owned(),
                ));
            }
            let target = imports::validate_request(&request)?;
            if let Some(config) = &state.config.import {
                target.folder(config, request.platform, "item")?;
            }
            (Some(request), false)
        }
        DiskAnswer::LeaveAlone => (None, true),
        DiskAnswer::Reset => (None, false),
    };
    if !store::save_answer(&state.pool, id, request.as_ref(), is_left).await? {
        return Err(ApiError::Conflict(
            "This is in the library already, or on its way.".to_owned(),
        ));
    }
    Ok(())
}

async fn answer(
    State(state): State<AppState>,
    _owner: Owner,
    Path((name, id)): Path<(String, i64)>,
    Json(answer): Json<DiskAnswer>,
) -> ApiResult<StatusCode> {
    check_enabled(&state)?;
    find(&state, &name).await?;
    save_answer(&state, &name, id, answer).await?;
    let is_scanning = state.disks.is_scanning(&name);
    disks::decide_disk(&state, &name, !is_scanning).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Several answers, and the plan once. A refused one does not stop the rest.
async fn answer_several(
    State(state): State<AppState>,
    _owner: Owner,
    Path(name): Path<String>,
    Json(request): Json<DiskAnswers>,
) -> ApiResult<Json<DiskAnswersResult>> {
    check_enabled(&state)?;
    find(&state, &name).await?;
    if request.answers.len() > MAX_ANSWERS {
        return Err(ApiError::InvalidInput(
            "Up to 500 answers can be given at once.".to_owned(),
        ));
    }
    let mut result = DiskAnswersResult::default();
    for one in request.answers {
        match save_answer(&state, &name, one.id, one.answer).await {
            Ok(()) => result.answered += 1,
            Err(ApiError::NotFound | ApiError::Conflict(_) | ApiError::InvalidInput(_)) => {
                result.refused.push(one.id);
            }
            Err(error) => return Err(error),
        }
    }
    let is_scanning = state.disks.is_scanning(&name);
    disks::decide_disk(&state, &name, !is_scanning).await?;
    Ok(Json(result))
}

/// Brings ready items in from a paused or stopped disk, and tries failed ones
/// again.
async fn import(
    State(state): State<AppState>,
    _owner: Owner,
    Path(name): Path<String>,
    Json(request): Json<DiskImport>,
) -> ApiResult<StatusCode> {
    check_enabled(&state)?;
    find(&state, &name).await?;
    if request.ids.len() > MAX_IMPORT_IDS {
        return Err(ApiError::InvalidInput(
            "Too many at once. Leave the list out to import everything that is ready.".to_owned(),
        ));
    }
    let mut asked = 0;
    if request.ids.is_empty() {
        asked = store::request_import(&state.pool, &name, None).await?;
    }
    for id in &request.ids {
        asked += store::request_import(&state.pool, &name, Some(*id)).await?;
    }
    if asked == 0 {
        return Err(ApiError::Conflict(
            "Nothing of this is ready to go in.".to_owned(),
        ));
    }
    let is_scanning = state.disks.is_scanning(&name);
    disks::decide_disk(&state, &name, !is_scanning).await?;
    Ok(StatusCode::ACCEPTED)
}

#[derive(Deserialize)]
struct HistoryQuery {
    disk: Option<String>,
    #[serde(default)]
    search: String,
    cursor: Option<i64>,
}

fn shown_move(one: Move, can_undo: bool) -> DiskMove {
    let state = match one.state {
        MoveState::Staging | MoveState::Placing | MoveState::Clearing => DiskMoveState::Moving,
        MoveState::Done => DiskMoveState::Done,
        MoveState::Undoing => DiskMoveState::Undoing,
        MoveState::Undone => DiskMoveState::Undone,
        MoveState::Failed => {
            let code = one.reason.unwrap_or_default();
            DiskMoveState::Failed {
                reason: disks::sentence(code).to_owned(),
                code,
            }
        }
    };
    DiskMove {
        id: one.id,
        disk: one.disk,
        path: one.item_path,
        title: one.title,
        kind: one.kind,
        destination: one.plan.destination.to_string_lossy().into_owned(),
        was_copied: one.was_copied,
        files: u32::try_from(one.plan.files.len()).unwrap_or(u32::MAX),
        size_bytes: one.size,
        state,
        started_at: one.started_at,
        finished_at: one.finished_at,
        can_undo,
    }
}

async fn history(
    State(state): State<AppState>,
    _owner: Owner,
    Query(query): Query<HistoryQuery>,
) -> ApiResult<Json<DiskMoves>> {
    let search = searched(&query.search);
    let wanted = store::Wanted {
        search: &search,
        disk: query.disk.as_deref().filter(|disk| !disk.is_empty()),
        before: query.cursor,
        ..store::Wanted::default()
    };
    let mut moves = store::moves(&state.pool, wanted, PAGE + 1).await?;
    let has_more = moves.len() > usize::try_from(PAGE).unwrap_or(usize::MAX);
    if has_more {
        moves.pop();
    }
    let folders: HashSet<_> = moves.iter().map(|one| one.plan.disk.clone()).collect();
    let present = disks::present_folders(&state, folders).await;
    Ok(Json(DiskMoves {
        next_cursor: moves.last().filter(|_| has_more).map(|one| one.id),
        moves: moves
            .into_iter()
            .map(|one| {
                let can_undo = disks::is_undo_possible(&present, &one);
                shown_move(one, can_undo)
            })
            .collect(),
    }))
}

async fn undo(
    State(state): State<AppState>,
    _owner: Owner,
    Path(id): Path<i64>,
) -> ApiResult<StatusCode> {
    let wanted = store::Wanted {
        id: Some(id),
        ..store::Wanted::default()
    };
    let one = store::moves(&state.pool, wanted, 1)
        .await?
        .pop()
        .ok_or(ApiError::NotFound)?;
    match one.state {
        MoveState::Done => {}
        // Asked again: it is tried again.
        MoveState::Undoing => {
            state.disks.retry_moves();
            return Ok(StatusCode::ACCEPTED);
        }
        _ => {
            return Err(ApiError::Conflict(
                "Only a move that is done can be undone.".to_owned(),
            ));
        }
    }
    disks::check_undo(&state, &one)
        .await
        .map_err(ApiError::Conflict)?;
    if !store::begin_undo(&state.pool, id).await? {
        return Err(ApiError::Conflict(
            "Only a move that is done can be undone.".to_owned(),
        ));
    }
    state.disks.retry_moves();
    Ok(StatusCode::ACCEPTED)
}
