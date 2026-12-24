//! SteamGridDB, with the owner's key: names and pictures, nothing else.

use patina_core::sources::{ArtGame, ArtKind, SourceRequest};
use serde::Deserialize;

use super::names::Candidate;
use super::pictures::PictureUrls;
use super::{Down, year_text};
use crate::state::AppState;

const IMAGES_PER_KIND: usize = 3;
const MAX_GAMES: usize = 10;

fn parse_search(body: &str) -> Result<Vec<Candidate>, Down> {
    #[derive(Deserialize)]
    struct Answer {
        data: Vec<Item>,
    }
    #[derive(Deserialize)]
    struct Item {
        id: u64,
        name: String,
        release_date: Option<i64>,
    }
    let answer: Answer = serde_json::from_str(body).map_err(|error| {
        tracing::warn!(%error, "SteamGridDB sent something unexpected");
        Down
    })?;
    Ok(answer
        .data
        .into_iter()
        .take(MAX_GAMES)
        .map(|item| Candidate {
            id: item.id,
            title: super::clean_text(&item.name),
            years: item.release_date.and_then(year_text).into_iter().collect(),
            is_game: true,
            is_on_platform: false,
            reviews: None,
        })
        .collect())
}

pub async fn search(state: &AppState, title: &str) -> Result<Vec<Candidate>, Down> {
    let request = SourceRequest::SteamGridSearch {
        title: title.to_owned(),
    };
    match super::ask(state, request).await? {
        Some(body) => parse_search(&body),
        None => Ok(Vec::new()),
    }
}

fn parse_images(body: &str) -> Result<Vec<String>, Down> {
    #[derive(Deserialize)]
    struct Answer {
        #[serde(default)]
        data: Vec<Item>,
    }
    #[derive(Deserialize)]
    struct Item {
        url: String,
    }
    let answer: Answer = serde_json::from_str(body).map_err(|error| {
        tracing::warn!(%error, "SteamGridDB sent something unexpected");
        Down
    })?;
    let urls = answer.data.into_iter().map(|item| item.url);
    Ok(urls.take(IMAGES_PER_KIND).collect())
}

pub async fn pictures(state: &AppState, game: ArtGame) -> Result<PictureUrls, Down> {
    let mut found = PictureUrls::default();
    for (art, urls) in [
        (ArtKind::Cover, &mut found.cover),
        (ArtKind::Hero, &mut found.hero),
        (ArtKind::Logo, &mut found.logo),
    ] {
        let request = SourceRequest::SteamGridImages { art, game };
        if let Some(body) = super::ask(state, request).await? {
            *urls = parse_images(&body)?;
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_names_years_and_pictures() {
        let body = r#"{"success":true,"data":[{"id":5247,"name":"Super Mario Odyssey",
            "release_date":1509062400,"types":[],"verified":true},{"id":7,"name":"Odd"}]}"#;
        let games = parse_search(body).unwrap();
        assert_eq!(games[0].years, [2017]);
        assert!(games[1].years.is_empty());
        let body =
            r#"{"success":true,"data":[{"id":1,"url":"https://cdn2.steamgriddb.com/grid/a.png"}]}"#;
        assert_eq!(parse_images(body).unwrap().len(), 1);
        assert!(parse_search("<html>").is_err());
    }
}
