//! Finds which game a name is about, and its pictures. Steam's store needs no
//! key and knows many console games by name too; IGDB and SteamGridDB are
//! asked when the owner set their keys.

use std::path::{Path, PathBuf};
use std::time::Duration;

use patina_core::api::RecognisedGame;
use patina_core::platform::Platform;
use patina_core::sources::{ArtGame, ArtKind, MAX_TEXT_CHARS, SourceAnswer, SourceRequest};
use serde::Deserialize;

use crate::acquire::release;
use crate::state::AppState;

const STEAM_SEARCH_URL: &str = "https://store.steampowered.com/api/storesearch/";
const STEAM_ITEMS_URL: &str = "https://api.steampowered.com/IStoreBrowseService/GetItems/v1";
const STEAM_ASSETS: &str = "https://shared.akamai.steamstatic.com/store_item_assets/steam/apps";
const IGDB_IMAGES: &str = "https://images.igdb.com/igdb/image/upload";
/// Pictures are only fetched from the services' own image hosts.
const IMAGE_HOSTS: &[&str] = &[
    "shared.akamai.steamstatic.com",
    "images.igdb.com",
    "cdn2.steamgriddb.com",
    "cdn.steamgriddb.com",
];
const TIMEOUT: Duration = Duration::from_secs(20);
const MAX_SEARCH_BYTES: usize = 1024 * 1024;
const MAX_IMAGE_BYTES: usize = 12 * 1024 * 1024;
const MAX_MATCHES: usize = 5;
pub const ART_DIR: &str = "art";

/// Addresses to try for each picture, best first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ArtUrls {
    pub cover: Vec<String>,
    pub hero: Vec<String>,
    pub logo: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Match {
    pub title: String,
    pub art: ArtUrls,
    grid_game: Option<ArtGame>,
}

/// What a search gave. `None` means a service failed: ask again later.
pub type Matches = Option<Vec<Match>>;

pub struct Recogniser {
    http: reqwest::Client,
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

async fn read_capped(mut response: reqwest::Response, limit: usize) -> Option<Vec<u8>> {
    if !response.status().is_success() {
        return None;
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if body.len() + chunk.len() > limit {
            return None;
        }
        body.extend_from_slice(&chunk);
    }
    Some(body)
}

fn parse_steam(body: &[u8]) -> Option<Vec<Match>> {
    #[derive(Deserialize)]
    struct Answer {
        items: Vec<Item>,
    }
    #[derive(Deserialize)]
    struct Item {
        id: u32,
        name: String,
        #[serde(rename = "type")]
        kind: String,
    }
    let answer: Answer = serde_json::from_slice(body).ok()?;
    Some(
        answer
            .items
            .into_iter()
            .filter(|item| item.kind == "app")
            .take(MAX_MATCHES)
            .map(|item| {
                let asset = |file: &str| format!("{STEAM_ASSETS}/{}/{file}", item.id);
                Match {
                    title: item.name.replace(['™', '®'], ""),
                    art: ArtUrls {
                        cover: vec![
                            asset("library_600x900_2x.jpg"),
                            asset("library_600x900.jpg"),
                        ],
                        hero: vec![asset("library_hero.jpg")],
                        logo: vec![asset("logo.png")],
                    },
                    grid_game: Some(ArtGame::SteamApp(item.id)),
                }
            })
            .collect(),
    )
}

fn parse_igdb(body: &str) -> Option<Vec<Match>> {
    #[derive(Deserialize)]
    struct Image {
        image_id: String,
    }
    #[derive(Deserialize)]
    struct Game {
        name: String,
        cover: Option<Image>,
        #[serde(default)]
        artworks: Vec<Image>,
    }
    // Ids become part of an address: only plain ones are used.
    let url = |image: &Image, size: &str| {
        image
            .image_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
            .then(|| format!("{IGDB_IMAGES}/{size}/{}.jpg", image.image_id))
    };
    let games: Vec<Game> = serde_json::from_str(body).ok()?;
    Some(
        games
            .into_iter()
            .take(MAX_MATCHES)
            .map(|game| Match {
                art: ArtUrls {
                    cover: game
                        .cover
                        .iter()
                        .filter_map(|image| url(image, "t_cover_big_2x"))
                        .collect(),
                    hero: game
                        .artworks
                        .first()
                        .and_then(|image| url(image, "t_1080p"))
                        .into_iter()
                        .collect(),
                    logo: Vec::new(),
                },
                title: game.name,
                grid_game: None,
            })
            .collect(),
    )
}

fn parse_grid_search(body: &str) -> Option<Vec<Match>> {
    #[derive(Deserialize)]
    struct Answer {
        data: Vec<Item>,
    }
    #[derive(Deserialize)]
    struct Item {
        id: u64,
        name: String,
    }
    let answer: Answer = serde_json::from_str(body).ok()?;
    Some(
        answer
            .data
            .into_iter()
            .take(MAX_MATCHES)
            .map(|item| Match {
                title: item.name,
                art: ArtUrls::default(),
                grid_game: Some(ArtGame::Grid(item.id)),
            })
            .collect(),
    )
}

fn parse_grid_images(body: &str) -> Vec<String> {
    #[derive(Deserialize)]
    struct Answer {
        #[serde(default)]
        data: Vec<Item>,
    }
    #[derive(Deserialize)]
    struct Item {
        url: String,
    }
    serde_json::from_str::<Answer>(body)
        .map(|answer| {
            answer
                .data
                .into_iter()
                .take(3)
                .map(|item| item.url)
                .collect()
        })
        .unwrap_or_default()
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
    {
        let query = [("term", title.as_str()), ("l", "english"), ("cc", "US")];
        let sent = state.recogniser.http.get(STEAM_SEARCH_URL).query(&query);
        let body = match sent.send().await {
            Ok(response) => read_capped(response, MAX_SEARCH_BYTES).await,
            Err(error) => {
                tracing::warn!(error = %error.without_url(), "Steam's store did not answer");
                None
            }
        };
        match body.as_deref().and_then(parse_steam) {
            Some(found) if keep(found.clone()) => return Some(found),
            Some(_) => {}
            None => has_failed = true,
        }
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

/// The addresses of an app's pictures as Steam lists them: newer games have
/// them in folders that cannot be guessed.
fn parse_steam_assets(body: &[u8]) -> Option<ArtUrls> {
    #[derive(Deserialize)]
    struct Answer {
        response: Items,
    }
    #[derive(Deserialize)]
    struct Items {
        store_items: Vec<Item>,
    }
    #[derive(Deserialize)]
    struct Item {
        assets: Option<Assets>,
    }
    #[derive(Deserialize)]
    struct Assets {
        asset_url_format: String,
        library_capsule_2x: Option<String>,
        library_capsule: Option<String>,
        library_hero: Option<String>,
        logo: Option<String>,
    }
    let answer: Answer = serde_json::from_slice(body).ok()?;
    let assets = answer.response.store_items.into_iter().next()?.assets?;
    let url = |file: Option<String>| {
        let path = assets.asset_url_format.replace("${FILENAME}", &file?);
        Some(format!(
            "https://{}/store_item_assets/{path}",
            IMAGE_HOSTS[0]
        ))
    };
    Some(ArtUrls {
        cover: [url(assets.library_capsule_2x), url(assets.library_capsule)]
            .into_iter()
            .flatten()
            .collect(),
        hero: url(assets.library_hero).into_iter().collect(),
        logo: url(assets.logo).into_iter().collect(),
    })
}

/// Puts the pictures Steam lists before the usual addresses.
async fn add_steam_images(state: &AppState, found: &mut Match) {
    let Some(ArtGame::SteamApp(app)) = found.grid_game else {
        return;
    };
    let input = serde_json::json!({
        "ids": [{ "appid": app }],
        "context": { "language": "english", "country_code": "US" },
        "data_request": { "include_assets": true },
    });
    let query = [("input_json", input.to_string())];
    let sent = state.recogniser.http.get(STEAM_ITEMS_URL).query(&query);
    let body = match sent.send().await {
        Ok(response) => read_capped(response, MAX_SEARCH_BYTES).await,
        Err(error) => {
            tracing::warn!(error = %error.without_url(), "Steam did not list a game's pictures");
            None
        }
    };
    let Some(listed) = body.as_deref().and_then(parse_steam_assets) else {
        return;
    };
    found.art.cover.splice(0..0, listed.cover);
    found.art.hero.splice(0..0, listed.hero);
    found.art.logo.splice(0..0, listed.logo);
}

/// Adds SteamGridDB's pictures after the ones already known.
async fn add_grid_images(state: &AppState, found: &mut Match) {
    let Some(game) = found.grid_game else { return };
    for (art, urls) in [
        (ArtKind::Cover, &mut found.art.cover),
        (ArtKind::Hero, &mut found.art.hero),
        (ArtKind::Logo, &mut found.art.logo),
    ] {
        if let Some(Some(body)) = ask(state, SourceRequest::SteamGridImages { art, game }).await {
            urls.extend(parse_grid_images(&body));
        }
    }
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

fn is_image_url(url: &str) -> bool {
    reqwest::Url::parse(url).is_ok_and(|url| {
        url.scheme() == "https"
            && url.port().is_none()
            && url.username().is_empty()
            && url
                .host_str()
                .is_some_and(|host| IMAGE_HOSTS.contains(&host))
    })
}

/// Saves the first picture that can be fetched as `<folder>/<name>.<type>`.
async fn save_first(
    state: &AppState,
    urls: &[String],
    folder: &Path,
    name: &str,
) -> Option<String> {
    for url in urls.iter().filter(|url| is_image_url(url)) {
        let Ok(response) = state.recogniser.http.get(url).send().await else {
            continue;
        };
        let Some(bytes) = read_capped(response, MAX_IMAGE_BYTES).await else {
            continue;
        };
        let Some(extension) = image_extension(&bytes) else {
            continue;
        };
        let file = format!("{name}.{extension}");
        let saved = async {
            tokio::fs::create_dir_all(folder).await?;
            let partial = folder.join(format!(".{file}"));
            tokio::fs::write(&partial, &bytes).await?;
            tokio::fs::rename(&partial, folder.join(&file)).await
        };
        match saved.await {
            Ok(()) => return Some(file),
            Err(error) => {
                tracing::warn!(%error, "could not save a game's picture");
                return None;
            }
        }
    }
    None
}

/// The file names of the pictures saved for a game.
#[derive(Debug, Default)]
pub struct SavedArt {
    pub cover: Option<String>,
    pub hero: Option<String>,
    pub logo: Option<String>,
}

pub fn art_folder(data_dir: &Path, family_id: &str) -> Option<PathBuf> {
    // Ids can come from a game's own manifest: only a plain one names a folder.
    let is_plain = !family_id.is_empty()
        && family_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-');
    is_plain.then(|| data_dir.join(ART_DIR).join(family_id))
}

/// Finds and saves a game's pictures. `None` when a service failed.
pub async fn fetch_art(
    state: &AppState,
    family_id: &str,
    title: &str,
    platform: Platform,
) -> Option<SavedArt> {
    let matches = search(state, title, platform).await?;
    let Some(mut found) = matches
        .into_iter()
        .find(|found| same_name(&found.title, title))
    else {
        return Some(SavedArt::default());
    };
    add_steam_images(state, &mut found).await;
    add_grid_images(state, &mut found).await;
    let Some(folder) = art_folder(&state.config.data_dir, family_id) else {
        return Some(SavedArt::default());
    };
    Some(SavedArt {
        cover: save_first(state, &found.art.cover, &folder, "cover").await,
        hero: save_first(state, &found.art.hero, &folder, "hero").await,
        logo: save_first(state, &found.art.logo, &folder, "logo").await,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(title: &str) -> Match {
        Match {
            title: title.to_owned(),
            art: ArtUrls::default(),
            grid_game: None,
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
    fn reads_the_pictures_steam_lists() {
        let body = br#"{"response":{"store_items":[{"assets":{
            "asset_url_format":"steam/apps/1/${FILENAME}?t=2",
            "library_capsule":"ab/library_capsule.jpg","library_hero":"cd/library_hero.jpg"}}]}}"#;
        let art = parse_steam_assets(body).unwrap();
        assert_eq!(
            art.cover,
            [
                "https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/1/ab/library_capsule.jpg?t=2"
            ]
        );
        assert!(is_image_url(&art.hero[0]) && art.logo.is_empty());
        assert!(parse_steam_assets(b"{\"response\":{}}").is_none());
    }

    #[test]
    fn reads_steam_and_igdb_answers() {
        let body = br#"{"total":2,"items":[{"type":"app","name":"Grounded 2","id":3104110},
            {"type":"bundle","name":"Grounded 2 Pack","id":1}]}"#;
        let found = parse_steam(body).unwrap();
        assert_eq!(found.len(), 1);
        assert!(found[0].art.cover.iter().all(|url| is_image_url(url)));
        let body = r#"[{"name":"It Takes Two","cover":{"image_id":"co2t8a"}},
            {"name":"Odd","cover":{"image_id":"../x"}}]"#;
        let found = parse_igdb(body).unwrap();
        assert!(is_image_url(&found[0].art.cover[0]));
        assert!(found[1].art.cover.is_empty());
    }

    #[test]
    fn pictures_come_only_from_known_hosts() {
        assert!(!is_image_url("http://images.igdb.com/a.jpg"));
        assert!(!is_image_url("https://images.igdb.com.example.org/a.jpg"));
        assert!(!is_image_url("https://192.168.1.1/a.jpg"));
        assert_eq!(image_extension(b"<html>"), None);
        assert!(art_folder(Path::new("/data"), "../x").is_none());
    }
}
