//! `/api/v1/admin/imports`: the import inbox, uploads and imports.

use std::collections::HashMap;
use std::path::Path as FsPath;
use std::sync::{Arc, Mutex};

use axum::Json;
use axum::Router;
use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::routing::{get, post, put};
use futures_util::StreamExt;
use patina_core::api::{
    AlertKind, ImportGuess, ImportInbox, ImportItem, ImportOrigin, ImportRequest, ImportState,
    ImportSystemKind,
};
use patina_core::system::SystemFileKind;
use tokio::io::AsyncWriteExt;
use tower_http::limit::RequestBodyLimitLayer;

use crate::auth::Owner;
use crate::config::ImportConfig;
use crate::error::{ApiError, ApiResult};
use crate::imports::{self, INBOX_DIR, ImportError, UPLOAD_PREFIX};
use crate::library::discover::DatIndex;
use crate::library::load_dats;
use crate::state::AppState;

const SCAN_RETRY: std::time::Duration = std::time::Duration::from_secs(1);
/// Ten minutes of retries: longer than a scan of a large library.
const SCAN_ATTEMPTS: u32 = 600;

/// Imports running or failed, by inbox name. Waiting items are not listed:
/// the inbox folder is the truth for them.
#[derive(Default)]
pub struct ImportActivity(Mutex<HashMap<String, ImportState>>);

impl ImportActivity {
    fn get(&self, name: &str) -> Option<ImportState> {
        self.0.lock().expect("never poisoned").get(name).cloned()
    }

    fn set(&self, name: &str, state: Option<ImportState>) {
        let mut states = self.0.lock().expect("never poisoned");
        match state {
            Some(state) => states.insert(name.to_owned(), state),
            None => states.remove(name),
        };
    }

    /// Marks `name` as importing unless it already is.
    pub fn start(&self, name: &str) -> bool {
        let mut states = self.0.lock().expect("never poisoned");
        if matches!(states.get(name), Some(ImportState::Importing)) {
            return false;
        }
        states.insert(name.to_owned(), ImportState::Importing);
        true
    }

    fn importing(&self) -> Vec<String> {
        self.0
            .lock()
            .expect("never poisoned")
            .iter()
            .filter(|(_, state)| matches!(state, ImportState::Importing))
            .map(|(name, _)| name.clone())
            .collect()
    }
}

/// Upload bodies stream to disk under their own cap; the JSON route keeps
/// the small limit every other route has.
pub fn router(max_json_bytes: usize) -> Router<AppState> {
    Router::new()
        .route("/imports", get(list))
        .route("/imports/files/{name}", put(upload).delete(remove))
        .route(
            "/imports/files/{name}/import",
            post(import_from_inbox).layer(RequestBodyLimitLayer::new(max_json_bytes)),
        )
        .route(
            "/imports/finished/{name}/import",
            post(import_finished).layer(RequestBodyLimitLayer::new(max_json_bytes)),
        )
}

fn import_config(state: &AppState) -> ApiResult<ImportConfig> {
    state.config.import.clone().ok_or_else(|| {
        ApiError::Conflict(
            "Imports are off. Choose an import folder in Settings to turn them on.".to_owned(),
        )
    })
}

impl From<ImportError> for ApiError {
    fn from(error: ImportError) -> Self {
        match error {
            ImportError::NotFound => Self::NotFound,
            ImportError::InvalidName => Self::InvalidInput(
                "A name is 1 to 200 characters, without slashes or a leading dot.".to_owned(),
            ),
            ImportError::InvalidRequest(message) => Self::InvalidInput(message.to_owned()),
            ImportError::AlreadyImported => Self::Conflict(error.to_string()),
            ImportError::Unreadable | ImportError::UnsafeArchive | ImportError::TooLarge => {
                Self::InvalidInput(format!("{}.", capitalize(&error.to_string())))
            }
            ImportError::Io(source) => {
                tracing::error!(error = %source, "import folder error");
                Self::Internal
            }
        }
    }
}

fn capitalize(text: &str) -> String {
    let mut characters = text.chars();
    characters
        .next()
        .map(|first| first.to_uppercase().chain(characters).collect())
        .unwrap_or_default()
}

/// Blocking: total size of a file or a folder, links not followed.
fn size_of(path: &FsPath, metadata: &std::fs::Metadata) -> u64 {
    if metadata.is_file() {
        return metadata.len();
    }
    walkdir::WalkDir::new(path)
        .into_iter()
        .filter_map(Result::ok)
        .filter_map(|entry| entry.metadata().ok())
        .filter(|metadata| metadata.is_file())
        .map(|metadata| metadata.len())
        .sum()
}

fn guess_with_dats(
    state: &AppState,
    path: &FsPath,
    name: &str,
    metadata: &std::fs::Metadata,
    dats: &mut Option<Arc<DatIndex>>,
) -> ImportGuess {
    let mut guess = imports::guess(path, name, metadata.is_dir());
    if imports::is_dat_candidate(&guess, metadata) {
        let verified = state.dat_matches.verified_name(name, path, metadata, || {
            dats.get_or_insert_with(|| Arc::new(load_dats(&state.config.data_dir).0))
                .clone()
        });
        imports::apply_dat_match(&mut guess, verified);
    }
    guess
}

/// Blocking: what one waiting item looks like, its checksum compared too.
pub fn read_item(state: &AppState, path: &FsPath, name: &str) -> ImportGuess {
    match std::fs::symlink_metadata(path) {
        Ok(metadata) => guess_with_dats(state, path, name, &metadata, &mut None),
        Err(_) => imports::guess(path, name, false),
    }
}

/// Finished downloads that look like games, as the intake last read them:
/// the folder can be on a slow share, so the page never waits for it.
fn finished_items(state: &AppState, config: &ImportConfig) -> Vec<ImportItem> {
    let mut items: Vec<ImportItem> = state
        .intake
        .finished()
        .into_iter()
        .filter_map(|(name, seen)| {
            let guess = seen.guess.clone()?;
            let key = imports::activity_key(ImportOrigin::Finished, &name);
            // An imported one is gone before the next look at the folder.
            let path = config.finished.as_ref()?.join(&name);
            let is_folder = std::fs::symlink_metadata(path).ok()?.is_dir();
            Some(ImportItem {
                size_bytes: i64::try_from(seen.size_bytes()).unwrap_or(i64::MAX),
                is_folder,
                is_archive: !is_folder
                    && patina_importers::archive::ArchiveKind::of(FsPath::new(&name)).is_some(),
                guess,
                state: state
                    .import_activity
                    .get(&key)
                    .unwrap_or(ImportState::Waiting),
                origin: ImportOrigin::Finished,
                matches: seen.matches.unwrap_or_default(),
                name,
            })
        })
        .collect();
    items.sort_by_key(|item| item.name.to_lowercase());
    items
}

/// Blocking: what waits in the inbox.
fn read_inbox(state: &AppState, config: &ImportConfig) -> std::io::Result<Vec<ImportItem>> {
    let inbox = config.dir.join(INBOX_DIR);
    let mut items = Vec::new();
    // Loaded at most once per listing, and only when a new file needs it.
    let mut dats: Option<Arc<DatIndex>> = None;
    for entry in std::fs::read_dir(&inbox)? {
        let entry = entry?;
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        // Hidden names include uploads still being written.
        if !imports::is_valid_name(&name) {
            continue;
        }
        let Ok((path, metadata)) = imports::waiting_entry(config, ImportOrigin::Inbox, &name)
        else {
            continue;
        };
        if metadata.is_file() && imports::is_later_volume(&path) {
            continue;
        }
        let is_folder = metadata.is_dir();
        let guess = guess_with_dats(state, &path, &name, &metadata, &mut dats);
        let seen = state.intake.seen(ImportOrigin::Inbox, &name);
        items.push(ImportItem {
            size_bytes: i64::try_from(size_of(&path, &metadata)).unwrap_or(i64::MAX),
            is_folder,
            is_archive: !is_folder && patina_importers::archive::ArchiveKind::of(&path).is_some(),
            guess,
            state: ImportState::Waiting,
            origin: ImportOrigin::Inbox,
            matches: seen.and_then(|seen| seen.matches).unwrap_or_default(),
            name,
        });
    }
    items.sort_by_key(|item| item.name.to_lowercase());
    Ok(items)
}

async fn list(State(state): State<AppState>, _owner: Owner) -> ApiResult<Json<ImportInbox>> {
    let Some(config) = state.config.import.clone() else {
        return Ok(Json(ImportInbox {
            is_enabled: false,
            max_bytes: 0,
            items: Vec::new(),
            has_tools_folder: false,
            has_finished_folder: false,
            platforms: Vec::new(),
            system_kinds: Vec::new(),
        }));
    };
    let max_bytes = i64::try_from(config.max_bytes).unwrap_or(i64::MAX);
    let (has_tools_folder, has_finished_folder) =
        (config.tools.is_some(), config.finished.is_some());
    let reader = state.clone();
    let (inbox, finished) = tokio::task::spawn_blocking(move || {
        let finished = finished_items(&reader, &config);
        (read_inbox(&reader, &config), finished)
    })
    .await?;
    let mut items = inbox.map_err(|error| {
        tracing::error!(%error, "could not read the import inbox");
        ApiError::Internal
    })?;
    for item in &mut items {
        if let Some(activity) = state.import_activity.get(&item.name) {
            item.state = activity;
        }
    }
    // A folder being imported has left the inbox; still show it.
    for name in state.import_activity.importing() {
        // Finished downloads are listed below, with their own state.
        let is_finished = name.contains('/');
        if !is_finished && !items.iter().any(|item| item.name == name) {
            items.push(ImportItem {
                guess: patina_core::api::ImportGuess {
                    title: name.clone(),
                    platform: None,
                    format: None,
                    version: None,
                    is_verified: false,
                    system_kind: None,
                },
                name,
                size_bytes: 0,
                is_folder: true,
                is_archive: false,
                state: ImportState::Importing,
                origin: ImportOrigin::Inbox,
                matches: Vec::new(),
            });
        }
    }
    items.extend(finished);
    Ok(Json(ImportInbox {
        is_enabled: true,
        max_bytes,
        items,
        has_tools_folder,
        has_finished_folder,
        platforms: imports::platform_choices(),
        system_kinds: SystemFileKind::ALL
            .into_iter()
            .map(|kind| ImportSystemKind {
                kind,
                platform: kind.platform(),
            })
            .collect(),
    }))
}

/// `PUT` the raw file. Written under a hidden name and renamed when
/// complete, so a broken upload never looks like a finished one.
async fn upload(
    State(state): State<AppState>,
    _owner: Owner,
    Path(name): Path<String>,
    headers: HeaderMap,
    body: Body,
) -> ApiResult<StatusCode> {
    let config = import_config(&state)?;
    let _uploading = state.run.begin_upload();
    if !imports::is_valid_name(&name) {
        return Err(ImportError::InvalidName.into());
    }
    let too_large = || {
        ApiError::InvalidInput(format!(
            "The file is larger than the import limit of {} GB.",
            config.max_bytes / 1_000_000_000
        ))
    };
    let declared = headers
        .get(header::CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok());
    if declared.is_some_and(|length| length > config.max_bytes) {
        return Err(too_large());
    }
    let inbox = config.dir.join(INBOX_DIR);
    tokio::fs::create_dir_all(&inbox).await.map_err(internal)?;
    let target = inbox.join(&name);
    if tokio::fs::symlink_metadata(&target).await.is_ok() {
        return Err(ApiError::Conflict(
            "The inbox already has an item by that name.".to_owned(),
        ));
    }
    let partial = inbox.join(format!("{UPLOAD_PREFIX}{}", uuid::Uuid::new_v4()));
    let written = write_body(body, &partial, config.max_bytes).await;
    match written {
        Ok(()) => {}
        Err(error) => {
            let _ = tokio::fs::remove_file(&partial).await;
            return Err(match error {
                UploadError::TooLarge => too_large(),
                UploadError::Body => {
                    ApiError::InvalidInput("The upload stopped before the end.".to_owned())
                }
                UploadError::Io(error) => internal(error),
            });
        }
    }
    if tokio::fs::symlink_metadata(&target).await.is_ok() {
        let _ = tokio::fs::remove_file(&partial).await;
        return Err(ApiError::Conflict(
            "The inbox already has an item by that name.".to_owned(),
        ));
    }
    tokio::fs::rename(&partial, &target)
        .await
        .map_err(internal)?;
    state.intake.wake();
    tracing::info!(name, "upload received");
    Ok(StatusCode::CREATED)
}

enum UploadError {
    TooLarge,
    Body,
    Io(std::io::Error),
}

async fn write_body(body: Body, path: &FsPath, max_bytes: u64) -> Result<(), UploadError> {
    let mut file = tokio::fs::File::create_new(path)
        .await
        .map_err(UploadError::Io)?;
    let mut stream = body.into_data_stream();
    let mut written: u64 = 0;
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|_| UploadError::Body)?;
        written += chunk.len() as u64;
        if written > max_bytes {
            return Err(UploadError::TooLarge);
        }
        file.write_all(&chunk).await.map_err(UploadError::Io)?;
    }
    file.flush().await.map_err(UploadError::Io)?;
    file.sync_all().await.map_err(UploadError::Io)
}

fn internal(error: std::io::Error) -> ApiError {
    tracing::error!(%error, "import folder error");
    ApiError::Internal
}

async fn remove(
    State(state): State<AppState>,
    _owner: Owner,
    Path(name): Path<String>,
) -> ApiResult<StatusCode> {
    let config = import_config(&state)?;
    if matches!(
        state.import_activity.get(&name),
        Some(ImportState::Importing)
    ) {
        return Err(ApiError::Conflict(
            "This item is being imported.".to_owned(),
        ));
    }
    let name_for_state = name.clone();
    tokio::task::spawn_blocking(move || -> Result<(), ImportError> {
        let (path, metadata) = imports::waiting_entry(&config, ImportOrigin::Inbox, &name)?;
        if metadata.is_dir() {
            std::fs::remove_dir_all(&path)?;
        } else {
            for volume in patina_importers::archive::volumes(&path) {
                std::fs::remove_file(volume)?;
            }
        }
        Ok(())
    })
    .await??;
    state.import_activity.set(&name_for_state, None);
    resolve_alert(&state, &name_for_state).await;
    Ok(StatusCode::NO_CONTENT)
}

/// Runs a scan so the imported game shows up now. A scan already running
/// may have passed the new folder, so wait for it and run another.
pub async fn scan_after_import(state: &AppState) {
    for _ in 0..SCAN_ATTEMPTS {
        if crate::library::scan(state).await {
            return;
        }
        tokio::time::sleep(SCAN_RETRY).await;
    }
    tracing::warn!("the library stayed busy; the import shows up at the next scan");
}

async fn raise_alert(state: &AppState, name: &str) {
    if let Err(error) = crate::health::raise(&state.pool, AlertKind::ImportFailed, name).await {
        tracing::error!(%error, "could not record the import alert");
    }
}

async fn resolve_alert(state: &AppState, name: &str) {
    if let Err(error) = crate::health::resolve(&state.pool, AlertKind::ImportFailed, name).await {
        tracing::error!(%error, "could not resolve the import alert");
    }
}

async fn import_from_inbox(
    State(state): State<AppState>,
    _owner: Owner,
    Path(name): Path<String>,
    headers: HeaderMap,
    Json(request): Json<ImportRequest>,
) -> ApiResult<StatusCode> {
    start_import(state, ImportOrigin::Inbox, name, headers, request).await
}

async fn import_finished(
    State(state): State<AppState>,
    _owner: Owner,
    Path(name): Path<String>,
    headers: HeaderMap,
    Json(request): Json<ImportRequest>,
) -> ApiResult<StatusCode> {
    start_import(state, ImportOrigin::Finished, name, headers, request).await
}

async fn start_import(
    state: AppState,
    origin: ImportOrigin,
    name: String,
    headers: HeaderMap,
    request: ImportRequest,
) -> ApiResult<StatusCode> {
    let config = import_config(&state)?;
    imports::validate_request(&request)?;
    {
        let config = config.clone();
        let name = name.clone();
        tokio::task::spawn_blocking(move || {
            imports::waiting_entry(&config, origin, &name).map(|_| ())
        })
        .await??;
    }
    // A restart waits for this import, and refuses it from then on.
    let importing = state
        .run
        .begin_import()
        .map_err(|refused| refused.worded_in(super::settings::locale(&headers)))?;
    if !state
        .import_activity
        .start(&imports::activity_key(origin, &name))
    {
        return Err(ApiError::Conflict(
            "This item is being imported.".to_owned(),
        ));
    }
    let work = state.clone();
    state.run.spawn_until_done(async move {
        let _importing = importing;
        let _ = run_import(&work, config, origin, name, request).await;
    });
    Ok(StatusCode::ACCEPTED)
}

/// Imports an inbox item the caller marked as importing: records the
/// outcome for the Imports page, raises or clears its alert, and scans so
/// the game shows up. Returns the game's new folder.
pub async fn run_import(
    state: &AppState,
    config: ImportConfig,
    origin: ImportOrigin,
    name: String,
    request: ImportRequest,
) -> Option<std::path::PathBuf> {
    let job_name = name;
    let name = imports::activity_key(origin, &job_name);
    // qBittorrent lets go of a finished download before its files move.
    if origin == ImportOrigin::Finished
        && let (Some(acquisition), Some(finished)) = (&state.acquisition, &config.finished)
        && let Err(error) = acquisition
            .forget_torrents_at(&finished.join(&job_name))
            .await
    {
        tracing::warn!(%error, "an import waits for qBittorrent");
        let reason = "qBittorrent is not answering, so its torrent could not be stopped.";
        state.import_activity.set(
            &name,
            Some(ImportState::Failed {
                reason: reason.to_owned(),
            }),
        );
        raise_alert(state, &name).await;
        return None;
    }
    let outcome =
        tokio::task::spawn_blocking(move || imports::import(&config, origin, &job_name, &request))
            .await;
    match outcome {
        Ok(Ok(folder)) => {
            tracing::info!(name, "imported");
            resolve_alert(state, &name).await;
            scan_after_import(state).await;
            state.import_activity.set(&name, None);
            Some(folder)
        }
        Ok(Err(error)) => {
            tracing::warn!(name, %error, "import failed");
            let reason = format!("{}.", capitalize(&error.to_string()));
            state
                .import_activity
                .set(&name, Some(ImportState::Failed { reason }));
            raise_alert(state, &name).await;
            None
        }
        Err(error) => {
            tracing::error!(name, %error, "the import thread failed");
            let reason = "The import stopped unexpectedly. Check the Depot log.".to_owned();
            state
                .import_activity
                .set(&name, Some(ImportState::Failed { reason }));
            raise_alert(state, &name).await;
            None
        }
    }
}
