//! What IGDB says about a game, with the owner's key. It knows which
//! platforms each game came out on, so it can tell a remake from the first.

use patina_core::metadata::{AgeRating, GameDetails, LocalNames, LocalText};
use patina_core::platform::Platform;
use patina_core::sources::{SourceRequest, igdb_platform_id};
use serde::Deserialize;

use super::names::Candidate;
use super::pictures::PictureUrls;
use super::{Down, clean_text, date_text, year_text};
use crate::state::AppState;

const IMAGES_URL: &str = "https://images.igdb.com/igdb/image/upload";
/// `external_game_source` of a Steam app id.
const STEAM_SOURCE: u32 = 1;
/// `game_type` of add-ons, mods, episodes, seasons, forks, packs and updates.
const NOT_GAMES: &[u32] = &[1, 5, 6, 7, 12, 13, 14];

#[derive(Debug, Clone, Default)]
pub struct Game {
    pub candidate: Candidate,
    pub steam_app: Option<u32>,
    pub details: GameDetails,
    pub pictures: PictureUrls,
}

#[derive(Deserialize)]
struct Answered {
    id: u64,
    name: String,
    summary: Option<String>,
    first_release_date: Option<i64>,
    game_type: Option<u32>,
    version_parent: Option<u64>,
    #[serde(default)]
    genres: Vec<Named>,
    #[serde(default)]
    involved_companies: Vec<Involved>,
    aggregated_rating: Option<f64>,
    #[serde(default)]
    age_ratings: Vec<Age>,
    #[serde(default)]
    release_dates: Vec<ReleaseDate>,
    #[serde(default)]
    external_games: Vec<External>,
    cover: Option<Image>,
    #[serde(default)]
    artworks: Vec<Image>,
}

#[derive(Deserialize)]
struct Named {
    name: String,
}

#[derive(Deserialize)]
struct Involved {
    company: Option<Named>,
    #[serde(default)]
    developer: bool,
    #[serde(default)]
    publisher: bool,
}

#[derive(Deserialize)]
struct Age {
    organization: Option<u32>,
    rating_category: Option<AgeCategory>,
}

#[derive(Deserialize)]
struct AgeCategory {
    rating: Option<String>,
}

#[derive(Deserialize)]
struct ReleaseDate {
    y: Option<i32>,
    platform: Option<u32>,
}

#[derive(Deserialize)]
struct External {
    uid: Option<String>,
    external_game_source: Option<u32>,
}

#[derive(Deserialize)]
struct Image {
    image_id: String,
}

fn image_url(image: &Image, size: &str) -> Option<String> {
    // Ids become part of an address: only plain ones are used.
    image
        .image_id
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        .then(|| format!("{IMAGES_URL}/{size}/{}.jpg", image.image_id))
}

fn age_rating(age: &Age) -> Option<AgeRating> {
    let board = match age.organization? {
        1 => "ESRB",
        2 => "PEGI",
        4 => "USK",
        _ => return None,
    };
    super::age_rating(board, age.rating_category.as_ref()?.rating.as_deref()?)
}

impl Answered {
    /// `platform` is the one the search was limited to.
    fn read(self, platform: Option<u32>) -> Game {
        let companies = |is_wanted: fn(&Involved) -> bool| {
            let wanted = self.involved_companies.iter().filter(|one| is_wanted(one));
            wanted
                .filter_map(|one| one.company.as_ref())
                .map(|company| company.name.clone())
                .collect()
        };
        let mut years: Vec<i32> = self
            .first_release_date
            .and_then(year_text)
            .into_iter()
            .collect();
        years.extend(
            self.release_dates
                .iter()
                .filter(|date| platform.is_none() || date.platform == platform)
                .filter_map(|date| date.y),
        );
        let steam_app = self
            .external_games
            .iter()
            .filter(|external| external.external_game_source == Some(STEAM_SOURCE))
            .find_map(|external| external.uid.as_ref()?.parse().ok());
        let summary = self.summary.as_deref().map(clean_text);
        Game {
            steam_app,
            details: GameDetails {
                title: Some(self.name.clone()),
                description: LocalText {
                    en: summary.filter(|text| !text.is_empty()),
                    fr: None,
                },
                genres: LocalNames {
                    en: self.genres.iter().map(|genre| genre.name.clone()).collect(),
                    fr: Vec::new(),
                },
                developers: companies(|one| one.developer),
                publishers: companies(|one| one.publisher),
                release_date: self.first_release_date.and_then(date_text),
                rating: self
                    .aggregated_rating
                    .filter(|rating| (0.0..=100.0).contains(rating))
                    .map(|rating| rating.round() as u8),
                age_ratings: self.age_ratings.iter().filter_map(age_rating).collect(),
                ids: Vec::new(),
            },
            pictures: PictureUrls {
                cover: self
                    .cover
                    .iter()
                    .filter_map(|image| image_url(image, "t_cover_big_2x"))
                    .collect(),
                hero: self
                    .artworks
                    .first()
                    .and_then(|image| image_url(image, "t_1080p"))
                    .into_iter()
                    .collect(),
                logo: Vec::new(),
            },
            candidate: Candidate {
                id: self.id,
                title: self.name,
                years,
                is_game: self.version_parent.is_none()
                    && self.game_type.is_none_or(|kind| !NOT_GAMES.contains(&kind)),
                is_on_platform: platform.is_some(),
                reviews: None,
            },
        }
    }
}

fn parse(body: &str, platform: Option<u32>) -> Result<Vec<Game>, Down> {
    let games: Vec<Answered> = serde_json::from_str(body).map_err(|error| {
        tracing::warn!(%error, "IGDB sent something unexpected");
        Down
    })?;
    Ok(games.into_iter().map(|game| game.read(platform)).collect())
}

/// Games of this platform with a name like `title`; none without a key.
pub async fn search(state: &AppState, title: &str, platform: Platform) -> Result<Vec<Game>, Down> {
    let request = SourceRequest::IgdbDetails {
        title: title.to_owned(),
        platform,
    };
    match super::ask(state, request).await? {
        Some(body) => parse(&body, igdb_platform_id(platform)),
        None => Ok(Vec::new()),
    }
}

pub async fn by_id(state: &AppState, id: u64) -> Result<Option<Game>, Down> {
    let Some(body) = super::ask(state, SourceRequest::IgdbById { id }).await? else {
        return Ok(None);
    };
    Ok(parse(&body, None)?.into_iter().next())
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::metadata::names::{Pick, Wanted, pick};

    /// Written after api-docs.igdb.com: IGDB answers with a key only.
    pub const GAMES: &str = include_str!("samples/igdb_games.json");

    #[test]
    fn tells_a_remake_from_the_first_game_by_platform() {
        let wanted = |platform| Wanted {
            title: "Resident Evil 4".to_owned(),
            platform,
            year: None,
            steam_app: None,
        };
        // Limited to the PC, both are there.
        let both = parse(GAMES, Some(6)).unwrap();
        let candidates: Vec<_> = both.iter().map(|game| game.candidate.clone()).collect();
        assert_eq!(pick(&wanted(Platform::Pc), &candidates), Pick::Unclear);
        // Limited to the GameCube, one is.
        assert_eq!(
            pick(&wanted(Platform::GameCube), &candidates[..1]),
            Pick::Certain(0)
        );
        let dated = Wanted {
            year: Some(2023),
            ..wanted(Platform::Pc)
        };
        assert_eq!(pick(&dated, &candidates), Pick::Certain(1));
    }

    #[test]
    fn reads_every_part() {
        let game = parse(GAMES, Some(21)).unwrap().remove(0);
        assert_eq!(game.steam_app, Some(254700));
        assert_eq!(game.candidate.years, [2005, 2005]);
        let details = game.details;
        assert_eq!(details.release_date.as_deref(), Some("2005-01-11"));
        assert_eq!(details.developers, ["Capcom Production Studio 4"]);
        assert_eq!(details.publishers, ["Capcom"]);
        assert_eq!(details.rating, Some(96));
        let ages: Vec<_> = details
            .age_ratings
            .iter()
            .map(|age| (age.board.as_str(), age.rating.as_str()))
            .collect();
        assert_eq!(ages, [("ESRB", "M"), ("PEGI", "18")]);
        assert_eq!(game.pictures.cover.len(), 1);
        assert!(game.pictures.hero.is_empty(), "an odd image id is left out");
        assert!(parse("{}", None).is_err());
    }
}
