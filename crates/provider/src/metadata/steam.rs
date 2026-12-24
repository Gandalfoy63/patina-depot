//! Steam's public pages, which need no key: the store's search, its list of
//! facts and pictures per game, and the store page's text in each language.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use patina_core::metadata::{AgeRating, GameDetails, LocalNames, LocalText};
use serde::Deserialize;
use tokio::sync::Mutex;

use super::names::Candidate;
use super::pictures::PictureUrls;
use super::{Down, clean_text, date_text, year_text};
use crate::state::AppState;

const STORE_URL: &str = "https://store.steampowered.com";
const API_URL: &str = "https://api.steampowered.com";
const PICTURES_URL: &str = "https://shared.akamai.steamstatic.com/store_item_assets";
/// The store answers about 200 pages in five minutes to one address.
const PAGE_SPACING: Duration = Duration::from_millis(1600);
const SEARCH_SPACING: Duration = Duration::from_millis(500);
const LIST_SPACING: Duration = Duration::from_millis(300);
const MAX_BODY_BYTES: usize = 4 * 1024 * 1024;
const MAX_HITS: usize = 10;
/// `type` of a game, rather than a demo, a soundtrack or an add-on.
const GAME_TYPE: u32 = 0;
const FOUND: u32 = 1;

/// When each part of Steam was last asked.
#[derive(Default)]
pub struct Turns {
    pages: Mutex<Option<Instant>>,
    searches: Mutex<Option<Instant>>,
    lists: Mutex<Option<Instant>>,
}

async fn wait_turn(state: &AppState, last: &Mutex<Option<Instant>>, spacing: Duration) {
    // Tests ask a service of their own.
    if state.config.sources.test_url.is_some() {
        return;
    }
    let mut last = last.lock().await;
    if let Some(previous) = *last {
        tokio::time::sleep_until((previous + spacing).into()).await;
    }
    *last = Some(Instant::now());
}

fn address(state: &AppState, real: &str, path: &str) -> String {
    let base = state.config.sources.test_url.as_deref().unwrap_or(real);
    format!("{base}{path}")
}

async fn get(state: &AppState, url: String, query: &[(&str, &str)]) -> Result<Vec<u8>, Down> {
    let sent = state.recogniser.http().get(url).query(query).send().await;
    let response = sent.map_err(|error| {
        tracing::warn!(error = %error.without_url(), "Steam did not answer");
        Down
    })?;
    let status = response.status();
    if !status.is_success() {
        tracing::warn!(%status, "Steam refused a lookup");
        return Err(Down);
    }
    super::pictures::read_capped(response, MAX_BODY_BYTES)
        .await
        .ok_or(Down)
}

/// A search result: the id and the name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    pub id: u32,
    pub name: String,
}

fn parse_search(body: &[u8]) -> Option<Vec<Hit>> {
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
            .take(MAX_HITS)
            .map(|item| Hit {
                id: item.id,
                name: plain_name(&item.name),
            })
            .collect(),
    )
}

fn plain_name(name: &str) -> String {
    clean_text(&name.replace(['™', '®', '©'], ""))
}

pub async fn search(state: &AppState, title: &str) -> Result<Vec<Hit>, Down> {
    wait_turn(state, &state.recogniser.steam.searches, SEARCH_SPACING).await;
    let url = address(state, STORE_URL, "/api/storesearch/");
    let query = [("term", title), ("l", "english"), ("cc", "US")];
    let body = get(state, url, &query).await?;
    parse_search(&body).ok_or(Down)
}

/// What Steam lists about a game, without its store page.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Item {
    pub candidate: Candidate,
    pub release_date: Option<String>,
    pub pictures: PictureUrls,
    description: Option<String>,
    developers: Vec<String>,
    publishers: Vec<String>,
}

#[derive(Deserialize)]
struct ListedItem {
    appid: Option<u32>,
    success: u32,
    #[serde(default)]
    visible: bool,
    #[serde(default)]
    name: String,
    #[serde(rename = "type")]
    kind: Option<u32>,
    #[serde(default)]
    release: Release,
    reviews: Option<Reviews>,
    basic_info: Option<BasicInfo>,
    assets: Option<Assets>,
}

#[derive(Default, Deserialize)]
struct Release {
    #[serde(default)]
    steam_release_date: i64,
    /// Before Steam, or before it left early access.
    #[serde(default)]
    original_release_date: i64,
    #[serde(default)]
    original_steam_release_date: i64,
}

#[derive(Deserialize)]
struct Reviews {
    summary_filtered: Option<ReviewCount>,
}

#[derive(Deserialize)]
struct ReviewCount {
    #[serde(default)]
    review_count: u32,
}

#[derive(Deserialize)]
struct BasicInfo {
    #[serde(default)]
    short_description: String,
    #[serde(default)]
    developers: Vec<Named>,
    #[serde(default)]
    publishers: Vec<Named>,
}

#[derive(Deserialize)]
struct Named {
    name: String,
}

#[derive(Deserialize)]
struct Assets {
    asset_url_format: Option<String>,
    library_capsule_2x: Option<String>,
    library_capsule: Option<String>,
    library_hero: Option<String>,
    logo: Option<String>,
}

impl Assets {
    fn pictures(self) -> PictureUrls {
        let format = self.asset_url_format.unwrap_or_default();
        let url = |file: Option<String>| {
            let path = format.replace("${FILENAME}", &file?);
            Some(format!("{PICTURES_URL}/{path}"))
        };
        PictureUrls {
            cover: [url(self.library_capsule_2x), url(self.library_capsule)]
                .into_iter()
                .flatten()
                .collect(),
            hero: url(self.library_hero).into_iter().collect(),
            logo: url(self.logo).into_iter().collect(),
        }
    }
}

impl ListedItem {
    fn read(self) -> Option<Item> {
        let id = self.appid.filter(|_| self.success == FOUND)?;
        let release = self.release;
        let mut dates: Vec<i64> = [
            release.original_release_date,
            release.original_steam_release_date,
            release.steam_release_date,
        ]
        .into_iter()
        .filter(|date| *date > 0)
        .collect();
        dates.sort_unstable();
        let mut years: Vec<i32> = dates.iter().filter_map(|date| year_text(*date)).collect();
        years.dedup();
        let title = plain_name(&self.name);
        // "Resident Evil 4 (2005)" came to Steam in 2014: neither date is
        // both the game's and exact.
        let named_year = super::names::read(&title).year;
        let release_date = [release.original_release_date, release.steam_release_date]
            .into_iter()
            .find(|date| *date > 0)
            .filter(|date| named_year.is_none() || year_text(*date) == named_year)
            .and_then(date_text);
        let names = |list: Vec<Named>| list.into_iter().map(|one| one.name).collect();
        let info = self.basic_info;
        let (description, developers, publishers) = match info {
            Some(info) => (
                Some(clean_text(&info.short_description)).filter(|text| !text.is_empty()),
                names(info.developers),
                names(info.publishers),
            ),
            None => Default::default(),
        };
        // Older games have theirs under fixed names Steam may not list.
        let fixed = |file: &str| format!("{PICTURES_URL}/steam/apps/{id}/{file}");
        let mut pictures = self.assets.map(Assets::pictures).unwrap_or_default();
        pictures.cover.push(fixed("library_600x900_2x.jpg"));
        pictures.cover.push(fixed("library_600x900.jpg"));
        pictures.hero.push(fixed("library_hero.jpg"));
        pictures.logo.push(fixed("logo.png"));
        Some(Item {
            candidate: Candidate {
                id: u64::from(id),
                title,
                years,
                is_game: self.kind == Some(GAME_TYPE) && self.visible,
                is_on_platform: false,
                reviews: self
                    .reviews
                    .and_then(|reviews| reviews.summary_filtered)
                    .map(|summary| summary.review_count),
            },
            release_date,
            pictures,
            description,
            developers,
            publishers,
        })
    }
}

fn parse_items(body: &[u8]) -> Option<Vec<Item>> {
    #[derive(Deserialize)]
    struct Answer {
        response: Items,
    }
    #[derive(Deserialize)]
    struct Items {
        #[serde(default)]
        store_items: Vec<serde_json::Value>,
    }
    let answer: Answer = serde_json::from_slice(body).ok()?;
    Some(
        answer
            .response
            .store_items
            .into_iter()
            .filter_map(|item| {
                // One odd game must not hide the others.
                serde_json::from_value::<ListedItem>(item)
                    .map_err(|error| tracing::warn!(%error, "Steam listed a game oddly"))
                    .ok()?
                    .read()
            })
            .collect(),
    )
}

/// The facts Steam lists about these games, in the order asked. Games it no
/// longer lists are left out.
pub async fn items(state: &AppState, ids: &[u32]) -> Result<Vec<Item>, Down> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    wait_turn(state, &state.recogniser.steam.lists, LIST_SPACING).await;
    let ids: Vec<_> = ids
        .iter()
        .map(|id| serde_json::json!({ "appid": id }))
        .collect();
    let input = serde_json::json!({
        "ids": ids,
        "context": { "language": "english", "country_code": "US" },
        "data_request": {
            "include_assets": true,
            "include_basic_info": true,
            "include_release": true,
            "include_reviews": true,
        },
    })
    .to_string();
    let url = address(state, API_URL, "/IStoreBrowseService/GetItems/v1");
    let body = get(state, url, &[("input_json", input.as_str())]).await?;
    parse_items(&body).ok_or(Down)
}

/// A store page's text in one language.
#[derive(Debug, Default, Deserialize)]
struct Page {
    #[serde(default)]
    short_description: String,
    #[serde(default)]
    developers: Vec<String>,
    #[serde(default)]
    publishers: Vec<String>,
    #[serde(default)]
    genres: Vec<Genre>,
    metacritic: Option<Critics>,
    /// A map, or an empty list when there is none.
    #[serde(default)]
    ratings: serde_json::Value,
}

#[derive(Debug, Deserialize)]
struct Genre {
    description: String,
}

#[derive(Debug, Deserialize)]
struct Critics {
    score: u8,
}

fn parse_page(body: &[u8], id: u32) -> Option<Option<Page>> {
    #[derive(Deserialize)]
    struct Answer {
        success: bool,
        data: Option<Page>,
    }
    let mut answers: HashMap<String, Answer> = serde_json::from_slice(body).ok()?;
    let answer = answers.remove(&id.to_string())?;
    // Refused: not sold in the country asked for.
    Some(answer.data.filter(|_| answer.success))
}

async fn page(state: &AppState, id: u32, language: &str) -> Result<Option<Page>, Down> {
    wait_turn(state, &state.recogniser.steam.pages, PAGE_SPACING).await;
    let url = address(state, STORE_URL, "/api/appdetails");
    let id_text = id.to_string();
    let query = [("appids", id_text.as_str()), ("l", language), ("cc", "US")];
    let body = get(state, url, &query).await?;
    parse_page(&body, id).ok_or(Down)
}

fn age_ratings(ratings: &serde_json::Value) -> Vec<AgeRating> {
    [("esrb", "ESRB"), ("pegi", "PEGI"), ("usk", "USK")]
        .into_iter()
        .filter_map(|(key, board)| {
            let rating = ratings.get(key)?.get("rating")?.as_str()?;
            super::age_rating(board, rating)
        })
        .collect()
}

fn describe(item: &Item, english: Option<Page>, french: Option<Page>) -> GameDetails {
    let text = |page: &Option<Page>| {
        let text = clean_text(&page.as_ref()?.short_description);
        (!text.is_empty()).then_some(text)
    };
    let genres = |page: &Option<Page>| {
        let genres = page.iter().flat_map(|page| &page.genres);
        genres.map(|genre| clean_text(&genre.description)).collect()
    };
    let english_text = text(&english).or_else(|| item.description.clone());
    // Steam repeats the English text when a page has no French one.
    let french_text = text(&french).filter(|text| Some(text) != english_text.as_ref());
    let mut details = GameDetails {
        title: Some(item.candidate.title.clone()),
        description: LocalText {
            en: english_text,
            fr: french_text,
        },
        genres: LocalNames {
            en: genres(&english),
            fr: genres(&french),
        },
        developers: item.developers.clone(),
        publishers: item.publishers.clone(),
        release_date: item.release_date.clone(),
        ..GameDetails::default()
    };
    if let Some(page) = english.or(french) {
        if !page.developers.is_empty() {
            details.developers = page.developers;
        }
        if !page.publishers.is_empty() {
            details.publishers = page.publishers;
        }
        details.rating = page
            .metacritic
            .map(|critics| critics.score)
            .filter(|score| *score <= 100);
        details.age_ratings = age_ratings(&page.ratings);
    }
    details
}

pub async fn details(state: &AppState, id: u32, item: &Item) -> Result<GameDetails, Down> {
    let english = page(state, id, "english").await?;
    let french = page(state, id, "french").await?;
    Ok(describe(item, english, french))
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Cut from Steam's own answers of 2026-12-24.
    pub const SEARCH: &str = include_str!("samples/steam_search.json");
    pub const ITEMS: &str = include_str!("samples/steam_items.json");
    pub const PAGE_ENGLISH: &str = include_str!("samples/steam_page_en.json");
    pub const PAGE_FRENCH: &str = include_str!("samples/steam_page_fr.json");
    const HADES: u32 = 1145360;

    fn listed(id: u64) -> Item {
        parse_items(ITEMS.as_bytes())
            .unwrap()
            .into_iter()
            .find(|item| item.candidate.id == id)
            .unwrap()
    }

    #[test]
    fn reads_a_search_and_its_games() {
        let hits = parse_search(SEARCH.as_bytes()).unwrap();
        assert!(hits.iter().any(|hit| hit.name == "Hades II"));
        assert!(parse_search(b"<html>").is_none());
        let evil = listed(2050650);
        assert!(evil.candidate.is_game && evil.candidate.reviews > Some(1000));
        assert_eq!(evil.release_date.as_deref(), Some("2023-03-24"));
        let old = listed(254700);
        assert_eq!(old.candidate.year(), Some(2005));
        assert_eq!(old.candidate.years, [2014]);
        assert_eq!(old.release_date, None, "2014 is not when it came out");
        assert!(!listed(1206340).candidate.is_game, "a soundtrack");
        let hades = listed(1145360);
        assert_eq!(hades.candidate.years, [2019, 2020], "early access too");
        assert_eq!(hades.release_date.as_deref(), Some("2020-09-17"));
        assert!(
            hades.pictures.cover[0]
                .starts_with("https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/")
        );
        let unlisted = br#"{"response":{"store_items":[{"id":9,"success":15,"visible":false}]}}"#;
        assert!(parse_items(unlisted).unwrap().is_empty());
    }

    #[test]
    fn describes_a_game_in_both_languages() {
        let read = |body: &str| parse_page(body.as_bytes(), HADES).unwrap();
        let details = describe(
            &listed(u64::from(HADES)),
            read(PAGE_ENGLISH),
            read(PAGE_FRENCH),
        );
        assert_eq!(details.title.as_deref(), Some("Hades"));
        assert!(details.description.en.unwrap().starts_with("Defy the god"));
        assert!(details.description.fr.unwrap().starts_with("Défiez le"));
        assert_eq!(details.genres.en, ["Action", "Indie", "RPG"]);
        assert_eq!(details.genres.fr, ["Action", "Indépendant", "RPG"]);
        assert_eq!(details.developers, ["Supergiant Games"]);
        assert_eq!(details.rating, Some(93));
        assert_eq!(
            details.age_ratings,
            [AgeRating {
                board: "ESRB".to_owned(),
                rating: "T".to_owned()
            }]
        );
        assert_eq!(details.release_date.as_deref(), Some("2020-09-17"));
    }

    #[test]
    fn a_page_steam_does_not_sell_here_leaves_the_listed_facts() {
        let refused = parse_page(br#"{"1145360":{"success":false}}"#, HADES).unwrap();
        assert!(refused.is_none());
        let details = describe(&listed(u64::from(HADES)), None, None);
        assert!(details.description.en.is_some());
        assert_eq!(details.publishers, ["Supergiant Games"]);
        assert!(parse_page(b"null", HADES).is_none(), "asked too often");
    }
}
