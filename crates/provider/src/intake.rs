//! Watches what waits to be imported: uploads, and another program's
//! finished downloads. Each new item is read once; a game that is recognised
//! for certain goes into the library by itself, and the rest wait for the
//! owner in Imports. Films and series are left alone.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use patina_core::api::{ImportGuess, ImportOrigin, ImportRequest, RecognisedGame};
use patina_core::platform::Platform;
use tokio::sync::Notify;

use crate::config::ImportConfig;
use crate::imports;
use crate::recognise;
use crate::state::AppState;

const INTERVAL: Duration = Duration::from_secs(60);

/// What tells one state of an item from another.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Shape {
    size_bytes: u64,
    files: usize,
    newest: Option<std::time::SystemTime>,
}

#[derive(Debug, Clone)]
pub struct Seen {
    shape: Shape,
    /// Unchanged since the pass before: it is not being written any more.
    is_settled: bool,
    pub is_video: bool,
    /// Set once the item has been read.
    pub guess: Option<ImportGuess>,
    /// Set once the services answered.
    pub matches: Option<Vec<RecognisedGame>>,
    /// Handed to an import already: a failure is not tried again by itself.
    was_started: bool,
}

impl Seen {
    pub fn size_bytes(&self) -> u64 {
        self.shape.size_bytes
    }
}

type Key = (ImportOrigin, String);

#[derive(Default)]
pub struct Intake {
    seen: Mutex<HashMap<Key, Seen>>,
    wake: Notify,
}

impl Intake {
    pub fn wake(&self) {
        self.wake.notify_one();
    }

    pub fn seen(&self, origin: ImportOrigin, name: &str) -> Option<Seen> {
        let seen = self.seen.lock().expect("never poisoned");
        seen.get(&(origin, name.to_owned())).cloned()
    }

    /// Finished downloads that may be games, by name.
    pub fn finished(&self) -> Vec<(String, Seen)> {
        let seen = self.seen.lock().expect("never poisoned");
        seen.iter()
            .filter(|((origin, _), seen)| *origin == ImportOrigin::Finished && !seen.is_video)
            .map(|((_, name), seen)| (name.clone(), seen.clone()))
            .collect()
    }

    fn update(&self, key: &Key, change: impl FnOnce(&mut Seen)) {
        if let Some(seen) = self.seen.lock().expect("never poisoned").get_mut(key) {
            change(seen);
        }
    }
}

/// Blocking.
fn shape_of(path: &Path) -> Shape {
    let mut shape = Shape {
        size_bytes: 0,
        files: 0,
        newest: None,
    };
    for metadata in walkdir::WalkDir::new(path)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_file())
        .filter_map(|entry| entry.metadata().ok())
    {
        shape.size_bytes += metadata.len();
        shape.files += 1;
        shape.newest = shape.newest.max(metadata.modified().ok());
    }
    shape
}

/// Blocking: the items of one origin, with their shapes.
fn list(
    config: &ImportConfig,
    origin: ImportOrigin,
) -> std::io::Result<Vec<(Key, PathBuf, Shape)>> {
    let Some(folder) = imports::origin_folder(config, origin) else {
        return Ok(Vec::new());
    };
    let mut items = Vec::new();
    for entry in std::fs::read_dir(folder)? {
        let entry = entry?;
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        let Ok((path, metadata)) = imports::waiting_entry(config, origin, &name) else {
            continue;
        };
        if metadata.is_file() && imports::is_later_volume(&path) {
            continue;
        }
        let shape = shape_of(&path);
        // An empty folder is a download about to start, or one just emptied.
        if shape.files > 0 {
            items.push(((origin, name), path, shape));
        }
    }
    Ok(items)
}

/// Whether an item goes in without asking: its game, platform and format are
/// all known, and nothing about it is a guess between two answers.
fn request_when_certain(guess: &ImportGuess, matches: &[RecognisedGame]) -> Option<ImportRequest> {
    if guess.system_kind.is_some() {
        return None;
    }
    let title = match matches.iter().find(|game| game.is_certain) {
        Some(game) => game.title.clone(),
        // The file's checksum is in the owner's DATs.
        None if guess.is_verified => guess.title.clone(),
        None => return None,
    };
    Some(ImportRequest {
        title,
        platform: guess.platform?,
        format: guess.format.clone()?,
        system_kind: None,
        is_tool: false,
        version: guess.version.clone(),
    })
}

/// Runs for the life of the Depot when imports are on.
pub async fn run(state: AppState) {
    let Some(config) = state.config.import.clone() else {
        return;
    };
    loop {
        for origin in [ImportOrigin::Inbox, ImportOrigin::Finished] {
            pass(&state, &config, origin).await;
        }
        crate::art::fill_missing(&state).await;
        tokio::select! {
            () = tokio::time::sleep(INTERVAL) => {}
            () = state.intake.wake.notified() => {}
            () = state.run.stopped() => return,
        }
    }
}

async fn pass(state: &AppState, config: &ImportConfig, origin: ImportOrigin) {
    let listed = {
        let config = config.clone();
        tokio::task::spawn_blocking(move || list(&config, origin)).await
    };
    let items = match listed {
        Ok(Ok(items)) => items,
        Ok(Err(error)) => {
            // The share is away: keep what is known until it is back.
            tracing::warn!(%error, ?origin, "could not read a folder of waiting imports");
            return;
        }
        Err(error) => {
            tracing::error!(%error, "the intake thread failed");
            return;
        }
    };
    {
        let mut seen = state.intake.seen.lock().expect("never poisoned");
        seen.retain(|key, _| key.0 != origin || items.iter().any(|(listed, ..)| listed == key));
        for (key, _, shape) in &items {
            match seen.get_mut(key) {
                Some(known) if known.shape == *shape => known.is_settled = true,
                _ => {
                    seen.insert(
                        key.clone(),
                        Seen {
                            shape: *shape,
                            // An upload gets its name when it is complete.
                            is_settled: origin == ImportOrigin::Inbox && shape.files == 1,
                            is_video: false,
                            guess: None,
                            matches: None,
                            was_started: false,
                        },
                    );
                }
            }
        }
    }
    for (key, path, _) in items {
        look_at(state, config, &key, path).await;
    }
}

async fn look_at(state: &AppState, config: &ImportConfig, key: &Key, path: PathBuf) {
    let Some(seen) = state.intake.seen(key.0, &key.1) else {
        return;
    };
    if !seen.is_settled || seen.is_video || seen.was_started {
        return;
    }
    let guess = match seen.guess {
        Some(guess) => guess,
        None => {
            let reader = state.clone();
            let name = key.1.clone();
            let read = tokio::task::spawn_blocking(move || {
                if imports::is_video_item(&path) {
                    return None;
                }
                Some(crate::routes::imports::read_item(&reader, &path, &name))
            })
            .await;
            match read {
                Ok(Some(guess)) => {
                    state
                        .intake
                        .update(key, |seen| seen.guess = Some(guess.clone()));
                    guess
                }
                Ok(None) => {
                    state.intake.update(key, |seen| seen.is_video = true);
                    return;
                }
                Err(error) => {
                    tracing::error!(%error, "could not read a waiting import");
                    return;
                }
            }
        }
    };
    let matches = match seen.matches {
        Some(matches) => matches,
        None => {
            let platform = guess.platform.unwrap_or(Platform::Pc);
            // Without an answer, the next pass asks again.
            let Some(found) = recognise::search(state, &guess.title, platform).await else {
                return;
            };
            let matches = recognise::as_recognised(&guess.title, &found);
            state
                .intake
                .update(key, |seen| seen.matches = Some(matches.clone()));
            crate::live::library_changed(state);
            matches
        }
    };
    let Some(request) = request_when_certain(&guess, &matches) else {
        return;
    };
    // The worker brings a request's own download in.
    if key.0 == ImportOrigin::Finished && is_busy_torrent(state, config, &key.1).await {
        return;
    }
    let Ok(_importing) = state.run.begin_import() else {
        return;
    };
    if !state
        .import_activity
        .start(&imports::activity_key(key.0, &key.1))
    {
        return;
    }
    state.intake.update(key, |seen| seen.was_started = true);
    tracing::info!(title = %request.title, "a recognised game goes into the library");
    crate::routes::imports::run_import(state, config.clone(), key.0, key.1.clone(), request).await;
}

/// Whether qBittorrent is still writing this download, or it belongs to a
/// request. When qBittorrent cannot be asked, the item waits.
async fn is_busy_torrent(state: &AppState, config: &ImportConfig, name: &str) -> bool {
    let (Some(acquisition), Some(finished)) = (&state.acquisition, &config.finished) else {
        return false;
    };
    match acquisition.torrents_at(&finished.join(name)).await {
        Ok(torrents) => torrents
            .iter()
            .any(|torrent| !torrent.is_complete() || torrent.is_for_request()),
        Err(error) => {
            tracing::warn!(%error, "qBittorrent did not say whether a download is finished");
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn guess(platform: Option<Platform>, is_verified: bool) -> ImportGuess {
        ImportGuess {
            title: "Ultrakill".to_owned(),
            platform,
            format: platform.map(|_| "native".to_owned()),
            version: Some("17d4".to_owned()),
            system_kind: None,
            is_verified,
        }
    }

    #[test]
    fn only_certain_games_go_in_by_themselves() {
        let game = |is_certain| RecognisedGame {
            title: "ULTRAKILL".to_owned(),
            is_certain,
        };
        let pc = guess(Some(Platform::Pc), false);
        let request = request_when_certain(&pc, &[game(true)]).unwrap();
        assert_eq!(request.title, "ULTRAKILL");
        assert_eq!(request.version.as_deref(), Some("17d4"));
        assert!(request_when_certain(&pc, &[game(false)]).is_none());
        assert!(request_when_certain(&pc, &[]).is_none());
        assert!(request_when_certain(&guess(None, false), &[game(true)]).is_none());
        assert!(request_when_certain(&guess(Some(Platform::Gba), true), &[]).is_some());
    }

    #[test]
    fn a_growing_download_changes_shape() {
        let folder = tempfile::tempdir().unwrap();
        std::fs::write(folder.path().join("a.bin"), b"one").unwrap();
        let before = shape_of(folder.path());
        assert_eq!(before, shape_of(folder.path()));
        std::fs::write(folder.path().join("b.bin"), b"two").unwrap();
        assert_ne!(before, shape_of(folder.path()));
    }
}
