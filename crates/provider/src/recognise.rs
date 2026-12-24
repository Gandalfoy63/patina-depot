//! Finds which game a name is about. Steam's store needs no key and knows
//! many console games by name too; IGDB and SteamGridDB are asked when the
//! owner set their keys. `metadata` describes the games and finds pictures.

use std::path::{Path, PathBuf};
use std::time::Duration;

use patina_core::api::RecognisedGame;
use patina_core::platform::Platform;
use patina_core::sources::{MAX_TEXT_CHARS, SourceAnswer, SourceRequest};
use serde::Deserialize;

use crate::acquire::release;
use crate::metadata::steam;
use crate::state::AppState;

const TIMEOUT: Duration = Duration::from_secs(20);
const MAX_MATCHES: usize = 5;
pub const ART_DIR: &str = "art";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Match {
    pub title: String,
}

/// What a search gave. `None` means a service failed: ask again later.
pub type Matches = Option<Vec<Match>>;

/// The connection to services that need no key, shared with `metadata`.
pub struct Recogniser {
    http: reqwest::Client,
    pub steam: steam::Turns,
}

impl Recogniser {
    pub fn http(&self) -> &reqwest::Client {
        &self.http
    }
}

impl Default for Recogniser {
    fn default() -> Self {
        Self {
            http: reqwest::Client::builder()
                .user_agent("Patina")
                .connect_timeout(Duration::from_secs(10))
                .timeout(TIMEOUT)
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .expect("a client with static settings builds"),
            steam: steam::Turns::default(),
        }
    }
}

/// The name as compared: lowercase words, without accents or punctuation.
fn same_name(left: &str, right: &str) -> bool {
    release::words(left) == release::words(right)
}

/// Matches as the owner sees them, the exact name first. Only one exact name
/// is certain: two games can share one.
pub fn as_recognised(title: &str, matches: &[Match]) -> Vec<RecognisedGame> {
    let exact = matches
        .iter()
        .filter(|found| same_name(&found.title, title))
        .count();
    let mut games: Vec<RecognisedGame> = matches
        .iter()
        .map(|found| RecognisedGame {
            title: found.title.clone(),
            is_certain: exact == 1 && same_name(&found.title, title),
        })
        .collect();
    games.sort_by_key(|game| !same_name(&game.title, title));
    games
}

fn parse_igdb(body: &str) -> Option<Vec<Match>> {
    #[derive(Deserialize)]
    struct Game {
        name: String,
    }
    let games: Vec<Game> = serde_json::from_str(body).ok()?;
    let games = games.into_iter().take(MAX_MATCHES);
    Some(games.map(|game| Match { title: game.name }).collect())
}

fn parse_grid_search(body: &str) -> Option<Vec<Match>> {
    #[derive(Deserialize)]
    struct Answer {
        data: Vec<Item>,
    }
    #[derive(Deserialize)]
    struct Item {
        name: String,
    }
    let answer: Answer = serde_json::from_str(body).ok()?;
    let items = answer.data.into_iter().take(MAX_MATCHES);
    Some(items.map(|item| Match { title: item.name }).collect())
}

/// The answer's body; an empty list when the service has no key or knows
/// nothing; `None` when it failed.
fn body_or_none(answer: SourceAnswer) -> Option<Option<String>> {
    match answer {
        SourceAnswer::Found { body } => Some(Some(body)),
        SourceAnswer::NotConfigured | SourceAnswer::NotFound | SourceAnswer::Private => Some(None),
        SourceAnswer::Refused | SourceAnswer::Unavailable => None,
    }
}

async fn ask(state: &AppState, request: SourceRequest) -> Option<Option<String>> {
    if request.problem().is_some() {
        return Some(None);
    }
    body_or_none(state.sources.lookup(&state.config.sources, &request).await)
}

/// Games with a name like `title`, from the first service that knows any.
pub async fn search(state: &AppState, title: &str, platform: Platform) -> Matches {
    let title: String = title.trim().chars().take(MAX_TEXT_CHARS).collect();
    if title.is_empty() {
        return Some(Vec::new());
    }
    let mut has_failed = false;
    let mut best: Vec<Match> = Vec::new();
    // An exact name ends the search; a list of similar ones does not.
    let mut keep = |found: Vec<Match>| {
        let is_exact = found.iter().any(|game| same_name(&game.title, &title));
        if best.is_empty() || is_exact {
            best = found;
        }
        is_exact
    };
    match steam::search(state, &title).await {
        Ok(hits) => {
            let hits = hits.into_iter().take(MAX_MATCHES);
            let found: Vec<Match> = hits.map(|hit| Match { title: hit.name }).collect();
            if keep(found.clone()) {
                return Some(found);
            }
        }
        Err(crate::metadata::Down) => has_failed = true,
    }
    let request = SourceRequest::IgdbGame {
        title: title.clone(),
        platform,
    };
    match ask(state, request).await {
        Some(Some(body)) => {
            let found = parse_igdb(&body).unwrap_or_default();
            if keep(found.clone()) {
                return Some(found);
            }
        }
        Some(None) => {}
        None => has_failed = true,
    }
    let request = SourceRequest::SteamGridSearch {
        title: title.clone(),
    };
    match ask(state, request).await {
        Some(Some(body)) => {
            keep(parse_grid_search(&body).unwrap_or_default());
        }
        Some(None) => {}
        None => has_failed = true,
    }
    if best.is_empty() && has_failed {
        return None;
    }
    Some(best)
}

/// The type of a picture by its first bytes, whatever its address says.
pub fn image_extension(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("jpg")
    } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("png")
    } else if bytes.len() > 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP" {
        Some("webp")
    } else {
        None
    }
}

/// Where a game's pictures are kept.
pub fn art_folder(data_dir: &Path, family_id: &str) -> Option<PathBuf> {
    // Ids can come from a game's own manifest: only a plain one names a folder.
    let is_plain = !family_id.is_empty()
        && family_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-');
    is_plain.then(|| data_dir.join(ART_DIR).join(family_id))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(title: &str) -> Match {
        Match {
            title: title.to_owned(),
        }
    }

    #[test]
    fn only_one_exact_name_is_certain() {
        let found = [named("ULTRAKILL Demo"), named("ULTRAKILL")];
        let games = as_recognised("Ultrakill", &found);
        assert_eq!(games[0].title, "ULTRAKILL");
        assert!(games[0].is_certain && !games[1].is_certain);
        let twins = [named("Prey"), named("PREY")];
        assert!(
            as_recognised("Prey", &twins)
                .iter()
                .all(|game| !game.is_certain)
        );
        let other = [named("Plague Inc: Evolved")];
        assert!(!as_recognised("Plague Inc - Evolved Mega Edition", &other)[0].is_certain);
    }

    #[test]
    fn reads_igdb_and_steamgriddb_names() {
        let body = r#"[{"id":1,"name":"It Takes Two","cover":{"image_id":"co2t8a"}}]"#;
        assert_eq!(parse_igdb(body).unwrap()[0].title, "It Takes Two");
        let body = r#"{"success":true,"data":[{"id":7,"name":"It Takes Two"}]}"#;
        assert_eq!(parse_grid_search(body).unwrap()[0].title, "It Takes Two");
        assert!(parse_igdb("<html>").is_none());
    }

    #[test]
    fn pictures_are_known_by_their_bytes() {
        assert_eq!(image_extension(b"<html>"), None);
        assert_eq!(image_extension(b"\x89PNG\r\n\x1a\nrest"), Some("png"));
        assert!(art_folder(Path::new("/data"), "../x").is_none());
    }
}
