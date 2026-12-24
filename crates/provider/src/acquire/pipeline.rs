//! The acquisition worker. An approved game request is searched on every
//! source; the best release that passes the filters goes to qBittorrent;
//! a finished download is hard-linked into the import inbox and imported;
//! the request is fulfilled once that game is ready.
//!
//! requested -> approved -> searching -> found -> downloading -> importing -> ready

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use patina_core::acquisition::{
    AcquisitionNote, AcquisitionStatus, ReleaseCandidate, ReleaseRejection, SearchSourceStatus,
};
use patina_core::api::{AlertKind, ImportRequest};
use patina_core::platform::Platform;
use patina_core::requests::RequestStatus;
use sqlx::SqlitePool;
use tokio::sync::Notify;

use crate::acquire::qbittorrent::{Qbittorrent, QbittorrentError};
use crate::acquire::release::{self, Listing, Verdict, Wanted};
use crate::acquire::search::{Download, Found, Searcher, Torrent};
use crate::config::{AcquisitionConfig, ImportConfig};
use crate::db::now_seconds;
use crate::error::{ApiError, ApiResult};
use crate::requests;
use crate::state::AppState;

/// How often downloads are checked.
const POLL_INTERVAL: Duration = Duration::from_secs(20);
/// A request with no acceptable release is searched again after this.
const SEARCH_AGAIN_AFTER_SECONDS: i64 = 6 * 60 * 60;
/// For the folders of all torrents, some on shares that sleep.
const LOOK_TIMEOUT: Duration = Duration::from_secs(30);
/// A grabbed torrent qBittorrent never listed has failed to add.
const MISSING_TORRENT_SECONDS: i64 = 10 * 60;
/// Candidates kept per request, best first.
const MAX_KEPT_CANDIDATES: usize = 50;

/// The acquisition settings and clients, when configured.
pub struct Acquisition {
    searcher: Searcher,
    qbittorrent: Qbittorrent,
    config: AcquisitionConfig,
    import: ImportConfig,
    /// Download links by release id. Kept in memory only: links can carry
    /// keys. After a restart, a manual pick searches again first.
    links: Mutex<HashMap<i64, Download>>,
    wake: Notify,
    reachability: Mutex<Reachability>,
}

#[derive(Default)]
struct Reachability {
    sources: HashMap<String, bool>,
    download_client: Option<bool>,
    download_client_version: Option<String>,
}

impl Acquisition {
    pub fn new(config: AcquisitionConfig, import: ImportConfig) -> Self {
        Self {
            searcher: Searcher::new(config.search()),
            qbittorrent: Qbittorrent::new(config.qbittorrent.clone()),
            config,
            import,
            links: Mutex::new(HashMap::new()),
            wake: Notify::new(),
            reachability: Mutex::new(Reachability::default()),
        }
    }

    /// Runs the worker now rather than at its next tick.
    pub fn wake(&self) {
        self.wake.notify_one();
    }

    /// The torrents whose files are at `path` on this machine.
    pub async fn torrents_at(
        &self,
        path: &Path,
    ) -> Result<Vec<crate::acquire::qbittorrent::TorrentInfo>, QbittorrentError> {
        let mut torrents = self.qbittorrent.all().await?;
        torrents.retain(|torrent| {
            // A torrent with one file in a folder names the file.
            local_path(&torrent.content_path, self).is_some_and(|content| content.starts_with(path))
        });
        Ok(torrents)
    }

    /// The torrents that have something to do with files on a disk. One whose
    /// folder is not known here is told by its name.
    pub async fn torrents_holding(&self, files: HeldFiles) -> Result<Vec<Held>, QbittorrentError> {
        let torrents = self.qbittorrent.all().await?;
        let torrents = torrents
            .into_iter()
            .map(|torrent| (local_path(&torrent.content_path, self), torrent))
            .collect();
        let looking = tokio::task::spawn_blocking(move || held_by(torrents, &files));
        // Its folder can be on a share that sleeps.
        match tokio::time::timeout(LOOK_TIMEOUT, looking).await {
            Ok(Ok(held)) => Ok(held),
            _ => Err(QbittorrentError::Unreachable(
                "its folders could not be looked at".to_owned(),
            )),
        }
    }

    pub async fn forget_torrent(&self, hash: &str) -> Result<(), QbittorrentError> {
        self.qbittorrent.forget(hash).await
    }

    /// Stops the torrents at `path`, so moving the files does not make
    /// qBittorrent download them again.
    pub async fn forget_torrents_at(&self, path: &Path) -> Result<(), QbittorrentError> {
        for torrent in self.torrents_at(path).await? {
            self.qbittorrent.forget(&torrent.hash).await?;
        }
        Ok(())
    }

    pub fn status(&self) -> AcquisitionStatus {
        let reachability = self.reachability.lock().expect("never poisoned");
        AcquisitionStatus {
            is_enabled: true,
            sources: self
                .searcher
                .sources()
                .into_iter()
                .map(|source| SearchSourceStatus {
                    is_reachable: reachability.sources.get(&source.host).copied(),
                    kind: source.kind,
                    name: source.host,
                    uses_flaresolverr: source.uses_flaresolverr,
                })
                .collect(),
            has_download_client: true,
            is_download_client_reachable: reachability.download_client,
            download_client_version: reachability.download_client_version.clone(),
            has_import_folder: true,
        }
    }
}

/// The status when acquisition is off: what is missing.
pub fn disabled_status(state: &AppState) -> AcquisitionStatus {
    AcquisitionStatus {
        is_enabled: false,
        sources: Vec::new(),
        has_download_client: false,
        is_download_client_reachable: None,
        download_client_version: None,
        has_import_folder: state.config.import.is_some(),
    }
}

fn note_text(note: AcquisitionNote) -> String {
    serde_json::to_value(note)
        .ok()
        .and_then(|value| value.as_str().map(str::to_owned))
        .unwrap_or_default()
}

async fn set_note(pool: &SqlitePool, request_id: i64, note: Option<AcquisitionNote>) {
    let text = note.map(note_text);
    if let Err(error) = sqlx::query!(
        "UPDATE requests SET acquisition_note = ? WHERE id = ?",
        text,
        request_id
    )
    .execute(pool)
    .await
    {
        tracing::warn!(%error, request_id, "could not record a request note");
    }
}

async fn advance(
    state: &AppState,
    request_id: i64,
    from: &[RequestStatus],
    to: RequestStatus,
) -> bool {
    match requests::advance(&state.pool, request_id, from, to).await {
        Ok(true) => {
            crate::live::request_changed(state, request_id).await;
            true
        }
        Ok(false) => false,
        Err(error) => {
            tracing::warn!(?error, request_id, "could not move a request on");
            false
        }
    }
}

/// After the owner approves a game request: start searching.
pub async fn start(state: &AppState, request_id: i64) {
    let Some(acquisition) = &state.acquisition else {
        return;
    };
    let kind = sqlx::query_scalar!("SELECT kind FROM requests WHERE id = ?", request_id)
        .fetch_optional(&state.pool)
        .await;
    // System files are never fetched from third parties.
    if !matches!(kind, Ok(Some(ref kind)) if kind == "game") {
        return;
    }
    if advance(
        state,
        request_id,
        &[RequestStatus::Approved],
        RequestStatus::Searching,
    )
    .await
    {
        let _ = sqlx::query!(
            "UPDATE requests SET searched_at = NULL, acquisition_note = NULL WHERE id = ?",
            request_id
        )
        .execute(&state.pool)
        .await;
        acquisition.wake();
    }
}

/// Runs for the life of the Depot when acquisition is configured.
pub async fn run(state: AppState) {
    let Some(acquisition) = state.acquisition.clone() else {
        return;
    };
    check_download_client(&state, &acquisition).await;
    loop {
        if let Err(error) = tick(&state, &acquisition).await {
            tracing::warn!(?error, "the acquisition pass failed");
        }
        tokio::select! {
            () = tokio::time::sleep(POLL_INTERVAL) => {}
            () = acquisition.wake.notified() => {}
        }
    }
}

async fn check_download_client(state: &AppState, acquisition: &Acquisition) {
    let result = async {
        let version = acquisition.qbittorrent.version().await?;
        acquisition.qbittorrent.ensure_category().await?;
        Ok::<_, QbittorrentError>(version)
    }
    .await;
    record_download_client(
        state,
        acquisition,
        result.as_ref().ok().cloned(),
        result.err(),
    )
    .await;
}

async fn record_download_client(
    state: &AppState,
    acquisition: &Acquisition,
    version: Option<String>,
    error: Option<QbittorrentError>,
) {
    {
        let mut reachability = acquisition.reachability.lock().expect("never poisoned");
        reachability.download_client = Some(error.is_none());
        if version.is_some() {
            reachability.download_client_version = version;
        }
    }
    let subject = crate::acquire::search::host_of(&acquisition.config.qbittorrent.url);
    let result = match &error {
        Some(error) => {
            tracing::warn!(%error, "qBittorrent is not usable");
            crate::health::raise(&state.pool, AlertKind::DownloaderUnavailable, &subject).await
        }
        None => {
            crate::health::resolve(&state.pool, AlertKind::DownloaderUnavailable, &subject).await
        }
    };
    if let Err(error) = result {
        tracing::error!(%error, "could not record the download client alert");
    }
}

struct Pending {
    id: i64,
    title: String,
    platform: String,
    status: String,
    searched_at: Option<i64>,
    grabbed_at: Option<i64>,
    imported_folder: Option<String>,
    acquisition_note: Option<String>,
}

async fn tick(state: &AppState, acquisition: &Acquisition) -> ApiResult<()> {
    let pending = sqlx::query_as!(
        Pending,
        r#"SELECT id AS "id!", title, platform, status, searched_at, grabbed_at, imported_folder,
                  acquisition_note
           FROM requests
           WHERE kind = 'game' AND status IN ('searching', 'found', 'downloading', 'importing')
           ORDER BY updated_at"#
    )
    .fetch_all(&state.pool)
    .await?;
    let now = now_seconds();
    for request in pending {
        match request.status.as_str() {
            "searching" => {
                let is_due = request
                    .searched_at
                    .is_none_or(|searched| now - searched >= SEARCH_AGAIN_AFTER_SECONDS);
                if is_due {
                    search_and_grab(state, acquisition, &request).await?;
                }
            }
            "found" | "downloading" => follow_download(state, acquisition, &request, now).await?,
            "importing" => match &request.imported_folder {
                Some(folder) => finish_when_ready(state, acquisition, request.id, folder).await?,
                // A failed import waits for the owner in Imports.
                None if request.acquisition_note.is_none() => {
                    import_download(state, acquisition, &request).await?;
                }
                None => {}
            },
            _ => {}
        }
    }
    Ok(())
}

fn platform_of(text: &str) -> Platform {
    crate::library::parse_platform(text)
}

/// Searches every source, records the verdicts and grabs the best release.
async fn search_and_grab(
    state: &AppState,
    acquisition: &Acquisition,
    request: &Pending,
) -> ApiResult<()> {
    // Only magnet links are used: there is nowhere to search.
    if acquisition.searcher.sources().is_empty() {
        return Ok(());
    }
    let platform = platform_of(&request.platform);
    let (found, failures) = acquisition.searcher.search(&request.title, platform).await;
    record_sources(state, acquisition, &failures).await;
    let all_failed = !failures.is_empty() && failures.len() == acquisition.searcher.sources().len();
    if all_failed {
        // Try again at the next tick rather than in six hours.
        return Ok(());
    }
    let release_ids =
        save_candidates(&state.pool, request.id, &request.title, platform, &found).await?;
    {
        let mut links = acquisition.links.lock().expect("never poisoned");
        for (release_id, item) in &release_ids {
            links.insert(*release_id, found[*item].download.clone());
        }
    }
    // From here to the end of the grab, a restart waits. Refused only while
    // one waits already: the next run searches again.
    let Ok(_grabbing) = state.run.begin_grab() else {
        return Ok(());
    };
    let now = now_seconds();
    sqlx::query!(
        "UPDATE requests SET searched_at = ? WHERE id = ?",
        now,
        request.id
    )
    .execute(&state.pool)
    .await?;
    let best = sqlx::query_scalar!(
        r#"SELECT id AS "id!" FROM request_releases
           WHERE request_id = ? AND rejections = '[]' ORDER BY score DESC, seeders DESC LIMIT 1"#,
        request.id
    )
    .fetch_optional(&state.pool)
    .await?;
    match best {
        Some(release_id) => {
            if let Err(error) = grab(state, acquisition, request.id, release_id).await {
                tracing::warn!(
                    ?error,
                    request_id = request.id,
                    "could not grab the best release"
                );
            }
        }
        None => {
            tracing::info!(
                request_id = request.id,
                found = found.len(),
                "no release passed the filters"
            );
            set_note(&state.pool, request.id, Some(AcquisitionNote::NoMatch)).await;
        }
    }
    Ok(())
}

async fn record_sources(
    state: &AppState,
    acquisition: &Acquisition,
    failures: &[(
        crate::acquire::search::SourceName,
        crate::acquire::search::SearchError,
    )],
) {
    let failed: HashMap<&str, &crate::acquire::search::SearchError> = failures
        .iter()
        .map(|(source, error)| (source.host.as_str(), error))
        .collect();
    for source in acquisition.searcher.sources() {
        let failure = failed.get(source.host.as_str());
        acquisition
            .reachability
            .lock()
            .expect("never poisoned")
            .sources
            .insert(source.host.clone(), failure.is_none());
        let result = match failure {
            Some(error) => {
                tracing::warn!(host = %source.host, %error, "a search source failed");
                crate::health::raise(&state.pool, AlertKind::SearchUnavailable, &source.host).await
            }
            None => {
                crate::health::resolve(&state.pool, AlertKind::SearchUnavailable, &source.host)
                    .await
            }
        };
        if let Err(error) = result {
            tracing::error!(%error, "could not record the search source alert");
        }
    }
}

/// Replaces a request's candidates with this search's, verdicts included.
/// Returns release ids with their index in `found`.
async fn save_candidates(
    pool: &SqlitePool,
    request_id: i64,
    title: &str,
    platform: Platform,
    found: &[Found],
) -> ApiResult<Vec<(i64, usize)>> {
    let blocked: Vec<String> = sqlx::query_scalar!(
        "SELECT guid FROM release_blocklist WHERE request_id = ?",
        request_id
    )
    .fetch_all(pool)
    .await?;
    let wanted = Wanted {
        title: title.to_owned(),
        platform,
    };
    // The same release from two sources counts once.
    let mut seen = std::collections::HashSet::new();
    let unique: Vec<(usize, &Found)> = found
        .iter()
        .enumerate()
        .filter(|(_, item)| seen.insert(item.guid.clone()))
        .collect();
    let listings: Vec<Listing> = unique
        .iter()
        .map(|(_, item)| Listing {
            title: item.title.clone(),
            size_bytes: item.size_bytes,
            seeders: item.seeders,
        })
        .collect();
    let mut verdicts: Vec<Verdict> = listings
        .iter()
        .zip(&unique)
        .map(|(listing, (_, item))| {
            let mut verdict = release::evaluate(&wanted, listing);
            if blocked.contains(&item.guid) {
                verdict.rejections.push(ReleaseRejection::Blocked);
            }
            verdict
        })
        .collect();
    release::pick_best(&listings, &mut verdicts);
    let mut order: Vec<usize> = (0..unique.len()).collect();
    order.sort_by_key(|index| {
        (
            !verdicts[*index].is_accepted(),
            std::cmp::Reverse(verdicts[*index].score),
        )
    });
    order.truncate(MAX_KEPT_CANDIDATES);

    let mut transaction = pool.begin().await?;
    sqlx::query!(
        "DELETE FROM request_releases WHERE request_id = ? AND is_grabbed = 0",
        request_id
    )
    .execute(&mut *transaction)
    .await?;
    let now = now_seconds();
    let mut ids = Vec::with_capacity(order.len());
    for index in order {
        let (found_index, item) = unique[index];
        let verdict = &verdicts[index];
        let rejections =
            serde_json::to_string(&verdict.rejections).unwrap_or_else(|_| "[]".to_owned());
        let size = item.size_bytes.and_then(|size| i64::try_from(size).ok());
        let seeders = item.seeders.map(i64::from);
        let id = sqlx::query_scalar!(
            r#"INSERT INTO request_releases
                 (request_id, guid, title, source, size_bytes, seeders, published_at, score, rejections, found_at)
               VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
               ON CONFLICT (request_id, guid) DO UPDATE SET seeders = excluded.seeders
               RETURNING id AS "id!""#,
            request_id,
            item.guid,
            item.title,
            item.source,
            size,
            seeders,
            item.published_at,
            verdict.score,
            rejections,
            now
        )
        .fetch_one(&mut *transaction)
        .await?;
        ids.push((id, found_index));
    }
    transaction.commit().await?;
    Ok(ids)
}

/// Sends a release to qBittorrent: the best one, or the owner's pick. The
/// caller holds `Run::begin_grab`.
pub async fn grab(
    state: &AppState,
    acquisition: &Acquisition,
    request_id: i64,
    release_id: i64,
) -> ApiResult<()> {
    let download = acquisition
        .links
        .lock()
        .expect("never poisoned")
        .get(&release_id)
        .cloned()
        .ok_or_else(|| {
            ApiError::Conflict(
                "This search is too old. Search again, then pick the release.".to_owned(),
            )
        })?;
    let torrent = match download {
        Download::Magnet(magnet) => Torrent::Magnet(magnet),
        Download::TorrentUrl(url) => {
            acquisition
                .searcher
                .fetch_torrent(&url)
                .await
                .map_err(|error| {
                    tracing::warn!(%error, request_id, "could not fetch the torrent");
                    ApiError::Conflict(
                        "The torrent could not be downloaded from its source.".to_owned(),
                    )
                })?
        }
    };
    if let Err(error) = acquisition.qbittorrent.add(&torrent, request_id).await {
        let is_rejected = matches!(error, QbittorrentError::Rejected);
        record_download_client(state, acquisition, None, (!is_rejected).then_some(error)).await;
        return Err(ApiError::Conflict(if is_rejected {
            "qBittorrent refused this torrent, or already has it.".to_owned()
        } else {
            "qBittorrent is not answering.".to_owned()
        }));
    }
    record_download_client(state, acquisition, None, None).await;
    let now = now_seconds();
    sqlx::query!(
        "UPDATE request_releases SET is_grabbed = (id = ?) WHERE request_id = ?",
        release_id,
        request_id
    )
    .execute(&state.pool)
    .await?;
    sqlx::query!(
        "UPDATE requests SET grabbed_at = ?, acquisition_note = NULL, progress = 0 WHERE id = ?",
        now,
        request_id
    )
    .execute(&state.pool)
    .await?;
    advance(
        state,
        request_id,
        &[RequestStatus::Searching],
        RequestStatus::Found,
    )
    .await;
    advance(
        state,
        request_id,
        &[RequestStatus::Found],
        RequestStatus::Downloading,
    )
    .await;
    tracing::info!(request_id, release_id, "sent a release to qBittorrent");
    Ok(())
}

/// The owner's pick from the candidates, rejected or not.
pub async fn grab_by_owner(state: &AppState, request_id: i64, release_id: i64) -> ApiResult<()> {
    let acquisition = state
        .acquisition
        .as_ref()
        .ok_or_else(|| ApiError::Conflict("Searching and downloading is not set up.".to_owned()))?;
    let status = sqlx::query_scalar!("SELECT status FROM requests WHERE id = ?", request_id)
        .fetch_optional(&state.pool)
        .await?
        .ok_or(ApiError::NotFound)?;
    if status != "searching" {
        return Err(ApiError::Conflict(
            "This request is not searching.".to_owned(),
        ));
    }
    let belongs = sqlx::query_scalar!(
        r#"SELECT count(*) AS "count!: i64" FROM request_releases WHERE id = ? AND request_id = ?"#,
        release_id,
        request_id
    )
    .fetch_one(&state.pool)
    .await?;
    if belongs == 0 {
        return Err(ApiError::NotFound);
    }
    grab(state, acquisition, request_id, release_id).await
}

const MAX_MAGNET_BYTES: usize = 8 * 1024;

/// Checks a magnet link the owner typed. qBittorrent reads one address per
/// line: a line break would let more in.
fn check_magnet(text: &str) -> ApiResult<String> {
    let magnet = text.trim();
    let is_magnet = magnet
        .get(..8)
        .is_some_and(|start| start.eq_ignore_ascii_case("magnet:?"));
    let has_hash = magnet.contains("xt=urn:btih:") || magnet.contains("xt=urn:btmh:");
    let is_plain = magnet.len() <= MAX_MAGNET_BYTES
        && !magnet.chars().any(|c| c.is_whitespace() || c.is_control());
    if is_magnet && has_hash && is_plain {
        Ok(magnet.to_owned())
    } else {
        Err(ApiError::InvalidInput(
            "This is not a magnet link: it starts with magnet:? and holds a torrent's hash."
                .to_owned(),
        ))
    }
}

/// Downloads the owner's magnet link, then imports it like any request.
pub async fn add_magnet(
    state: &AppState,
    body: &patina_core::acquisition::AddMagnet,
) -> ApiResult<()> {
    let acquisition = state
        .acquisition
        .as_ref()
        .ok_or_else(|| ApiError::Conflict("Connect qBittorrent in Settings first.".to_owned()))?;
    let magnet = check_magnet(&body.magnet)?;
    let request_id = requests::create_for_owner(&state.pool, &body.title, body.platform).await?;
    let now = now_seconds();
    let guid = format!("magnet-{request_id}");
    let release_id = sqlx::query_scalar!(
        r#"INSERT INTO request_releases (request_id, guid, title, source, score, found_at)
           VALUES (?, ?, ?, 'magnet', 0, ?) RETURNING id AS "id!""#,
        request_id,
        guid,
        body.title,
        now
    )
    .fetch_one(&state.pool)
    .await?;
    acquisition
        .links
        .lock()
        .expect("never poisoned")
        .insert(release_id, Download::Magnet(magnet));
    if let Err(error) = grab(state, acquisition, request_id, release_id).await {
        // Nothing started: the owner tries again from the same form.
        sqlx::query!("DELETE FROM requests WHERE id = ?", request_id)
            .execute(&state.pool)
            .await?;
        return Err(error);
    }
    crate::live::request_changed(state, request_id).await;
    acquisition.wake();
    Ok(())
}

/// The owner asks for a new search now.
pub async fn search_now(state: &AppState, request_id: i64) -> ApiResult<()> {
    let acquisition = state
        .acquisition
        .as_ref()
        .ok_or_else(|| ApiError::Conflict("Searching and downloading is not set up.".to_owned()))?;
    let status = sqlx::query_scalar!("SELECT status FROM requests WHERE id = ?", request_id)
        .fetch_optional(&state.pool)
        .await?
        .ok_or(ApiError::NotFound)?;
    match status.as_str() {
        "searching" => {}
        "approved" => {
            start(state, request_id).await;
            return Ok(());
        }
        _ => {
            return Err(ApiError::Conflict(
                "Only an approved request can be searched.".to_owned(),
            ));
        }
    }
    sqlx::query!(
        "UPDATE requests SET searched_at = NULL WHERE id = ?",
        request_id
    )
    .execute(&state.pool)
    .await?;
    acquisition.wake();
    Ok(())
}

pub async fn candidates(pool: &SqlitePool, request_id: i64) -> ApiResult<Vec<ReleaseCandidate>> {
    let rows = sqlx::query!(
        r#"SELECT id AS "id!", title, source, size_bytes, seeders, published_at, score, rejections,
                  is_grabbed AS "is_grabbed: bool"
           FROM request_releases WHERE request_id = ? ORDER BY rejections != '[]', score DESC"#,
        request_id
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| ReleaseCandidate {
            id: row.id,
            title: row.title,
            source: row.source,
            size_bytes: row.size_bytes,
            seeders: row.seeders.and_then(|seeders| u32::try_from(seeders).ok()),
            published_at: row.published_at,
            score: i32::try_from(row.score).unwrap_or_default(),
            rejections: serde_json::from_str(&row.rejections).unwrap_or_default(),
            is_grabbed: row.is_grabbed,
        })
        .collect())
}

/// Blocks the grabbed release and searches again.
async fn fail_download(
    state: &AppState,
    acquisition: &Acquisition,
    request_id: i64,
) -> ApiResult<()> {
    let now = now_seconds();
    sqlx::query!(
        "INSERT OR IGNORE INTO release_blocklist (request_id, guid, title, blocked_at)
         SELECT request_id, guid, title, ? FROM request_releases WHERE request_id = ? AND is_grabbed = 1",
        now,
        request_id
    )
    .execute(&state.pool)
    .await?;
    sqlx::query!(
        "UPDATE requests SET searched_at = NULL, grabbed_at = NULL, progress = NULL WHERE id = ?",
        request_id
    )
    .execute(&state.pool)
    .await?;
    sqlx::query!(
        "DELETE FROM request_releases WHERE request_id = ? AND is_grabbed = 1",
        request_id
    )
    .execute(&state.pool)
    .await?;
    advance(
        state,
        request_id,
        &[RequestStatus::Found, RequestStatus::Downloading],
        RequestStatus::Searching,
    )
    .await;
    set_note(
        &state.pool,
        request_id,
        Some(AcquisitionNote::DownloadFailed),
    )
    .await;
    acquisition.wake();
    Ok(())
}

async fn follow_download(
    state: &AppState,
    acquisition: &Acquisition,
    request: &Pending,
    now: i64,
) -> ApiResult<()> {
    let torrents = match acquisition.qbittorrent.for_request(request.id).await {
        Ok(torrents) => {
            record_download_client(state, acquisition, None, None).await;
            torrents
        }
        Err(error) => {
            record_download_client(state, acquisition, None, Some(error)).await;
            return Ok(());
        }
    };
    let Some(torrent) = torrents.into_iter().next() else {
        let is_overdue = request
            .grabbed_at
            .is_none_or(|grabbed| now - grabbed >= MISSING_TORRENT_SECONDS);
        if is_overdue {
            tracing::warn!(
                request_id = request.id,
                "qBittorrent never listed the torrent"
            );
            fail_download(state, acquisition, request.id).await?;
        }
        return Ok(());
    };
    if torrent.has_failed() {
        tracing::warn!(request_id = request.id, state = %torrent.state, "the download failed");
        return fail_download(state, acquisition, request.id).await;
    }
    let progress = torrent.progress.clamp(0.0, 1.0);
    sqlx::query!(
        "UPDATE requests SET progress = ? WHERE id = ?",
        progress,
        request.id
    )
    .execute(&state.pool)
    .await?;
    if torrent.is_complete()
        && advance(
            state,
            request.id,
            &[RequestStatus::Found, RequestStatus::Downloading],
            RequestStatus::Importing,
        )
        .await
    {
        tracing::info!(request_id = request.id, "the download finished");
        acquisition.wake();
    }
    Ok(())
}

/// Files on a disk, as the disk import knows them.
#[derive(Debug, Clone)]
pub struct HeldFiles {
    /// The disk's folder, in full.
    pub root: PathBuf,
    /// The item's folder or main file, relative to it, like the files.
    pub path: String,
    pub files: Vec<String>,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Held {
    pub torrent: crate::acquire::qbittorrent::TorrentInfo,
    /// It has these very files. False: only the name says so.
    pub is_sure: bool,
}

/// Blocking. qBittorrent often sees the same folder under another path or
/// mount than the Depot, so paths alone prove nothing: folders are compared by
/// what they are, and where that is not possible, by name.
fn held_by(
    torrents: Vec<(Option<PathBuf>, crate::acquire::qbittorrent::TorrentInfo)>,
    files: &HeldFiles,
) -> Vec<Held> {
    use crate::disks::file_identity as identity;

    let item = files.root.join(&files.path);
    let mut places: std::collections::HashSet<PathBuf> = files
        .files
        .iter()
        .flat_map(|file| {
            let path = files.root.join(file);
            [path.parent().map(Path::to_owned), Some(path)]
        })
        .flatten()
        .collect();
    let above = item.ancestors();
    places.extend(
        above
            .take_while(|folder| folder.starts_with(&files.root))
            .map(Path::to_owned),
    );
    let known: std::collections::HashSet<_> =
        places.iter().filter_map(|path| identity(path)).collect();
    // The item, the folders above it, and what lies directly in it.
    let depth = files.path.split('/').count();
    let names: std::collections::HashSet<&str> = std::iter::once(files.path.as_str())
        .chain(files.files.iter().map(String::as_str))
        .flat_map(|path| path.split('/').take(depth + 1))
        .collect();
    let plain = |name: &str| {
        let name = name.rsplit(['/', '\\']).next().unwrap_or(name);
        name.strip_suffix(".!qB").unwrap_or(name).to_owned()
    };
    torrents
        .into_iter()
        .filter_map(|(content, torrent)| {
            let found = content.as_deref().and_then(identity);
            let is_same_path = content
                .as_deref()
                .is_some_and(|content| content.starts_with(&item) || item.starts_with(content));
            if is_same_path || found.is_some_and(|found| known.contains(&found)) {
                return Some(Held {
                    torrent,
                    is_sure: true,
                });
            }
            let content_name = plain(torrent.content_path.trim_end_matches(['/', '\\']));
            let has_name = names.contains(content_name.as_str())
                || names.contains(plain(&torrent.name).as_str());
            if !has_name {
                return None;
            }
            // Of the same name and size, and nowhere else: these files.
            let is_sure = found.is_none() && torrent.size > 0 && torrent.size == files.size;
            Some(Held { torrent, is_sure })
        })
        .collect()
}

/// The download's path on this machine.
fn local_path(content_path: &str, acquisition: &Acquisition) -> Option<PathBuf> {
    let path = match &acquisition.config.path_map {
        Some(map) => {
            let rest = content_path.strip_prefix(&map.remote)?;
            let rest = rest.trim_start_matches(['/', '\\']);
            map.local.join(rest)
        }
        None => PathBuf::from(content_path),
    };
    path.is_absolute().then_some(path)
}

/// Blocking: mirrors `source` (a file or a folder) at `target` with hard
/// links, copying where a link cannot be made (another disk). Links inside
/// the download are not followed.
fn link_tree(source: &Path, target: &Path) -> std::io::Result<()> {
    let metadata = std::fs::symlink_metadata(source)?;
    if metadata.is_file() {
        return link_or_copy(source, target);
    }
    if !metadata.is_dir() {
        return Err(std::io::Error::other(
            "the download is neither a file nor a folder",
        ));
    }
    std::fs::create_dir(target)?;
    for entry in walkdir::WalkDir::new(source)
        .min_depth(1)
        .follow_links(false)
    {
        let entry = entry.map_err(std::io::Error::other)?;
        let relative = entry
            .path()
            .strip_prefix(source)
            .map_err(std::io::Error::other)?;
        let destination = target.join(relative);
        let file_type = entry.file_type();
        if file_type.is_dir() {
            std::fs::create_dir_all(&destination)?;
        } else if file_type.is_file() {
            link_or_copy(entry.path(), &destination)?;
        }
    }
    Ok(())
}

fn link_or_copy(source: &Path, target: &Path) -> std::io::Result<()> {
    if std::fs::hard_link(source, target).is_ok() {
        return Ok(());
    }
    // Contents only: a network share may refuse a change of permissions.
    let mut reader = std::fs::File::open(source)?;
    let mut writer = std::fs::File::create(target)?;
    std::io::copy(&mut reader, &mut writer)?;
    Ok(())
}

/// A free inbox name from the download's own name.
fn inbox_name(content: &Path, inbox: &Path) -> Option<String> {
    let base: String = content
        .file_name()?
        .to_string_lossy()
        .chars()
        .map(|character| {
            if character.is_control() || "<>:\"/\\|?*".contains(character) {
                '_'
            } else {
                character
            }
        })
        .collect();
    let base = base.trim_start_matches('.').trim().to_owned();
    if base.is_empty() {
        return None;
    }
    let (stem, extension) = match Path::new(&base).extension() {
        Some(extension) if content.is_file() => (
            base.trim_end_matches(&format!(".{}", extension.to_string_lossy()))
                .to_owned(),
            format!(".{}", extension.to_string_lossy()),
        ),
        _ => (base.clone(), String::new()),
    };
    (1..100).find_map(|attempt| {
        let name = if attempt == 1 {
            format!("{stem}{extension}")
        } else {
            format!("{stem} ({attempt}){extension}")
        };
        let is_free = std::fs::symlink_metadata(inbox.join(&name)).is_err();
        (is_free && crate::imports::is_valid_name(&name)).then_some(name)
    })
}

async fn import_download(
    state: &AppState,
    acquisition: &Acquisition,
    request: &Pending,
) -> ApiResult<()> {
    // Refused only while a restart waits: the next run imports it.
    let Ok(_importing) = state.run.begin_import() else {
        return Ok(());
    };
    let torrents = match acquisition.qbittorrent.for_request(request.id).await {
        Ok(torrents) => torrents,
        Err(error) => {
            record_download_client(state, acquisition, None, Some(error)).await;
            return Ok(());
        }
    };
    let Some(torrent) = torrents.into_iter().next() else {
        set_note(&state.pool, request.id, Some(AcquisitionNote::ImportFailed)).await;
        return Ok(());
    };
    let Some(content) = local_path(&torrent.content_path, acquisition) else {
        tracing::warn!(
            request_id = request.id,
            "the download's folder is outside the path map"
        );
        set_note(&state.pool, request.id, Some(AcquisitionNote::ImportFailed)).await;
        return Ok(());
    };
    let inbox = acquisition.import.dir.join(crate::imports::INBOX_DIR);
    let linked =
        tokio::task::spawn_blocking(move || -> std::io::Result<(String, PathBuf, bool)> {
            let name = inbox_name(&content, &inbox)
                .ok_or_else(|| std::io::Error::other("no usable name for the download"))?;
            let target = inbox.join(&name);
            link_tree(&content, &target)?;
            let is_folder = target.is_dir();
            Ok((name, target, is_folder))
        })
        .await?;
    let (name, target, is_folder) = match linked {
        Ok(linked) => linked,
        Err(error) => {
            tracing::warn!(%error, request_id = request.id, "could not bring the download into the inbox");
            set_note(&state.pool, request.id, Some(AcquisitionNote::ImportFailed)).await;
            return Ok(());
        }
    };
    let platform = platform_of(&request.platform);
    let guess_name = name.clone();
    let guess =
        tokio::task::spawn_blocking(move || crate::imports::guess(&target, &guess_name, is_folder))
            .await?;
    let format = if platform == Platform::Pc {
        Some("native".to_owned())
    } else if guess.platform == Some(platform) {
        guess.format.clone()
    } else {
        match platform.info().formats {
            [only] => Some((*only).to_owned()),
            _ => None,
        }
    };
    let Some(format) = format else {
        tracing::warn!(
            request_id = request.id,
            "the download's format is unclear: it waits in Imports"
        );
        set_note(&state.pool, request.id, Some(AcquisitionNote::ImportFailed)).await;
        return Ok(());
    };
    let import_request = ImportRequest {
        title: request.title.clone(),
        platform,
        format,
        system_kind: None,
        is_tool: false,
        version: guess.version.clone(),
    };
    if !state.import_activity.start(&name) {
        return Ok(());
    }
    match crate::routes::imports::run_import(
        state,
        acquisition.import.clone(),
        patina_core::api::ImportOrigin::Inbox,
        name,
        import_request,
    )
    .await
    {
        Some(folder) => {
            let folder_text = folder.display().to_string();
            clear_finished(acquisition, &torrent.content_path).await;
            sqlx::query!(
                "UPDATE requests SET imported_folder = ? WHERE id = ?",
                folder_text,
                request.id
            )
            .execute(&state.pool)
            .await?;
            set_note(
                &state.pool,
                request.id,
                Some(AcquisitionNote::WaitingForReview),
            )
            .await;
            finish_when_ready(state, acquisition, request.id, &folder_text).await?;
        }
        None => set_note(&state.pool, request.id, Some(AcquisitionNote::ImportFailed)).await,
    }
    Ok(())
}

/// A request's download in the finished folder is moved like any other: once
/// its game is in the library, the torrent stops and the original goes.
async fn clear_finished(acquisition: &Acquisition, content_path: &str) {
    let content = local_path(content_path, acquisition);
    let (Some(content), Some(finished)) = (content, acquisition.import.finished.clone()) else {
        return;
    };
    // The item itself, straight inside the folder: nothing else is removed.
    if content.parent() != Some(finished.as_path()) {
        return;
    }
    if let Err(error) = acquisition.forget_torrents_at(&content).await {
        tracing::warn!(%error, "a finished torrent stays: qBittorrent could not be asked to stop it");
        return;
    }
    let removed = tokio::task::spawn_blocking(move || {
        if std::fs::symlink_metadata(&content)?.is_dir() {
            std::fs::remove_dir_all(&content)
        } else {
            std::fs::remove_file(&content)
        }
    })
    .await;
    if !matches!(removed, Ok(Ok(()))) {
        tracing::warn!("a finished download could not be removed after its import");
    }
}

/// Fulfils the request once the imported game is ready (a PC game waits
/// for the owner to pick its executable).
async fn finish_when_ready(
    state: &AppState,
    acquisition: &Acquisition,
    request_id: i64,
    folder: &str,
) -> ApiResult<()> {
    let storage = acquisition.import.released.display().to_string();
    let games = sqlx::query!(
        r#"SELECT id AS "id!", folder FROM games
           WHERE storage_path = ? AND kind = 'game' AND status = 'ready' AND is_missing = 0"#,
        storage
    )
    .fetch_all(&state.pool)
    .await?;
    let wanted = Path::new(folder);
    let Some(game) = games
        .into_iter()
        .find(|game| Path::new(&storage).join(&game.folder) == wanted)
    else {
        return Ok(());
    };
    match requests::fulfil(&state.pool, request_id, Some(&game.id)).await {
        Ok(()) => {
            set_note(&state.pool, request_id, None).await;
            crate::live::request_changed(state, request_id).await;
            crate::live::library_changed(state);
            crate::live::feed_changed(state);
            tracing::info!(request_id, "a downloaded request is ready");
        }
        Err(error) => tracing::warn!(?error, request_id, "could not fulfil a downloaded request"),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_a_download_into_the_inbox_without_touching_it() {
        let downloads = tempfile::tempdir().unwrap();
        let inbox = tempfile::tempdir().unwrap();
        let game = downloads.path().join("Celeste-PLAZA");
        std::fs::create_dir_all(game.join("data")).unwrap();
        std::fs::write(game.join("Celeste.exe"), b"MZ").unwrap();
        std::fs::write(game.join("data/level.bin"), b"level").unwrap();

        let name = inbox_name(&game, inbox.path()).unwrap();
        assert_eq!(name, "Celeste-PLAZA");
        link_tree(&game, &inbox.path().join(&name)).unwrap();
        assert_eq!(
            std::fs::read(inbox.path().join("Celeste-PLAZA/data/level.bin")).unwrap(),
            b"level"
        );
        // Removing the inbox copy leaves the seeding files alone.
        std::fs::remove_dir_all(inbox.path().join(&name)).unwrap();
        assert!(game.join("data/level.bin").is_file());

        std::fs::create_dir(inbox.path().join("Celeste-PLAZA")).unwrap();
        assert_eq!(
            inbox_name(&game, inbox.path()).unwrap(),
            "Celeste-PLAZA (2)"
        );
        let single = downloads.path().join("Golden Sun.gba");
        std::fs::write(&single, b"rom").unwrap();
        assert_eq!(inbox_name(&single, inbox.path()).unwrap(), "Golden Sun.gba");
        std::fs::write(inbox.path().join("Golden Sun.gba"), b"x").unwrap();
        assert_eq!(
            inbox_name(&single, inbox.path()).unwrap(),
            "Golden Sun (2).gba"
        );
    }

    #[test]
    fn takes_only_one_magnet_link() {
        let magnet = "magnet:?xt=urn:btih:c12fe1c06bba254a9dc9f519b335aa7c1367a88a&dn=Quest";
        assert_eq!(check_magnet(&format!(" {magnet}\n")).unwrap(), magnet);
        for wrong in [
            "https://example.org/a.torrent",
            "magnet:?dn=Quest",
            &format!("{magnet}\nhttp://10.0.0.1/x"),
            "magnét:",
        ] {
            assert!(check_magnet(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn a_torrent_is_known_under_another_path() {
        let disk = tempfile::tempdir().unwrap();
        let root = disk.path().join("shares/downloads");
        std::fs::create_dir_all(root.join("Quest/data")).unwrap();
        std::fs::write(root.join("Quest/quest.exe"), b"MZ").unwrap();
        // The same folder by another way, as a second mount gives it.
        let other = disk.path().join("downloads");
        #[cfg(unix)]
        std::os::unix::fs::symlink(&root, &other).unwrap();
        let files = HeldFiles {
            root: root.clone(),
            path: "Quest".to_owned(),
            files: vec!["Quest/quest.exe".to_owned()],
            size: 2,
        };
        let torrent = |content: &str, size| crate::acquire::qbittorrent::TorrentInfo {
            hash: "h".to_owned(),
            name: "Some release".to_owned(),
            progress: 0.5,
            state: "stalledDL".to_owned(),
            content_path: content.to_owned(),
            size,
            tags: String::new(),
        };
        let held = |local: Option<PathBuf>, content: &str, size| {
            held_by(vec![(local, torrent(content, size))], &files)
                .first()
                .map(|held| held.is_sure)
        };
        assert_eq!(held(Some(root.join("Quest")), "/x/Quest", 0), Some(true));
        #[cfg(unix)]
        for inside in ["Quest", "Quest/quest.exe"] {
            assert_eq!(held(Some(other.join(inside)), "/x/other", 0), Some(true));
        }
        // No path leads there: the name does, and the size settles it.
        assert_eq!(held(None, "/downloads/Quest", 0), Some(false));
        assert_eq!(held(None, "/downloads/Quest", 2), Some(true));
        assert_eq!(held(None, "/downloads/Quest/quest.exe.!qB", 9), Some(false));
        assert_eq!(held(None, "/downloads/Another", 2), None);
        // A folder of that name elsewhere is not it for certain.
        let elsewhere = disk.path().join("elsewhere/Quest");
        std::fs::create_dir_all(&elsewhere).unwrap();
        assert_eq!(held(Some(elsewhere), "/elsewhere/Quest", 2), Some(false));
    }

    #[test]
    fn maps_qbittorrent_paths() {
        let config = AcquisitionConfig {
            prowlarr: None,
            torznab_feeds: vec![crate::config::Secret::new("http://jackett/api?apikey=k")],
            flaresolverr_url: None,
            qbittorrent: crate::config::QbittorrentConfig {
                url: "http://qbittorrent:8080".to_owned(),
                auth: crate::config::QbittorrentAuth::ApiKey(crate::config::Secret::new("qbt_k")),
                category: "patina".to_owned(),
            },
            path_map: Some(crate::config::PathMap {
                remote: "/downloads".to_owned(),
                local: PathBuf::from("/mnt/tank/downloads"),
            }),
        };
        let import = ImportConfig {
            dir: PathBuf::from("/srv/imports"),
            released: PathBuf::from("/srv/imports/library"),
            tools: None,
            finished: None,
            max_bytes: 1,
        };
        let acquisition = Acquisition::new(config, import);
        assert_eq!(
            local_path("/downloads/Celeste-PLAZA", &acquisition),
            Some(PathBuf::from("/mnt/tank/downloads/Celeste-PLAZA"))
        );
        assert_eq!(local_path("/elsewhere/Celeste", &acquisition), None);
    }
}
