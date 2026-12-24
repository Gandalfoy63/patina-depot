//! What describes the games: the owner's view and tools, and the same data
//! for the launchers of people who may see the game.

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use patina_core::api::MetadataStatus;
use patina_core::metadata::{
    AdminGameMetadata, DepotGameMetadata, LocalNames, LocalText, MetadataChoice, MetadataScan,
    OwnGameDetails, UpdateGameMetadata,
};
use serde::Deserialize;

use crate::auth::{Client, Owner};
use crate::error::{ApiError, ApiResult};
use crate::metadata;
use crate::state::AppState;

const MAX_TITLE_CHARS: usize = 200;
const MAX_DESCRIPTION_CHARS: usize = 5000;
const MAX_NAMES: usize = 20;
const MAX_NAME_CHARS: usize = 100;

pub fn admin_router() -> Router<AppState> {
    Router::new()
        .route("/metadata", get(status))
        .route("/metadata/scan", post(scan))
        .route(
            "/games/{game_id}/metadata",
            get(admin_game).put(update_game),
        )
}

pub fn client_router() -> Router<AppState> {
    Router::new().route("/games/{game_id}/metadata", get(client_game))
}

async fn client_game(
    State(state): State<AppState>,
    client: Client,
    Path(game_id): Path<String>,
) -> ApiResult<Json<DepotGameMetadata>> {
    let builds = super::client::visible_builds(&state.pool, client.user_id, Some(&game_id)).await?;
    if builds.is_empty() {
        return Err(ApiError::NotFound);
    }
    Ok(Json(metadata::for_launcher(&state.pool, &game_id).await?))
}

async fn status(State(state): State<AppState>, _owner: Owner) -> ApiResult<Json<MetadataStatus>> {
    Ok(Json(metadata::status(&state).await?))
}

async fn scan(
    State(state): State<AppState>,
    _owner: Owner,
    Json(request): Json<MetadataScan>,
) -> ApiResult<StatusCode> {
    metadata::ask_scan(&state, request.is_whole).await?;
    Ok(StatusCode::ACCEPTED)
}

/// The game a build belongs to, with its title and platform.
async fn family_of(state: &AppState, game_id: &str) -> ApiResult<(String, String, String)> {
    let row = sqlx::query!(
        "SELECT family_id, title, platform FROM games WHERE id = ? AND kind = 'game'",
        game_id
    )
    .fetch_optional(&state.pool)
    .await?
    .ok_or(ApiError::NotFound)?;
    Ok((row.family_id, row.title, row.platform))
}

#[derive(Debug, Deserialize)]
struct MatchQuery {
    /// Another name to look for matches with.
    search: Option<String>,
}

async fn admin_game(
    State(state): State<AppState>,
    _owner: Owner,
    Path(game_id): Path<String>,
    Query(query): Query<MatchQuery>,
) -> ApiResult<Json<AdminGameMetadata>> {
    let (family_id, _, platform) = family_of(&state, &game_id).await?;
    let mut found = metadata::for_owner(&state.pool, &family_id).await?;
    if let Some(text) = query.search {
        let text = line(&text, MAX_TITLE_CHARS, "name")?;
        if let Some(text) = text {
            let platform = crate::library::parse_platform(&platform);
            found.matches = metadata::search(&state, &text, platform).await?;
        }
    }
    Ok(Json(found))
}

async fn update_game(
    State(state): State<AppState>,
    _owner: Owner,
    Path(game_id): Path<String>,
    Json(request): Json<UpdateGameMetadata>,
) -> ApiResult<Json<AdminGameMetadata>> {
    let (family_id, _, _) = family_of(&state, &game_id).await?;
    let own = request.own.map(checked).transpose()?;
    let choice = request.choice.map(checked_choice).transpose()?;
    if let Some(own) = &own {
        metadata::set_own(&state.pool, &family_id, own).await?;
    }
    if let Some(choice) = &choice {
        metadata::choose(&state, &family_id, choice).await?;
    }
    if own.is_some() || choice.is_some() {
        crate::live::library_changed(&state);
    }
    Ok(Json(metadata::for_owner(&state.pool, &family_id).await?))
}

fn checked_choice(choice: MetadataChoice) -> ApiResult<MetadataChoice> {
    Ok(match choice {
        MetadataChoice::Match { service, id, title } => MetadataChoice::Match {
            service,
            id,
            title: line(&title, MAX_TITLE_CHARS, "title")?
                .ok_or_else(|| ApiError::InvalidInput("The title is empty.".to_owned()))?,
        },
        other => other,
    })
}

/// One line of text, trimmed; `None` when nothing is left.
fn line(text: &str, limit: usize, field: &str) -> ApiResult<Option<String>> {
    let text = text.trim();
    if text.chars().count() > limit || text.chars().any(char::is_control) {
        return Err(ApiError::InvalidInput(format!(
            "The {field} is too long or has control characters."
        )));
    }
    Ok((!text.is_empty()).then(|| text.to_owned()))
}

fn description(text: Option<String>) -> ApiResult<Option<String>> {
    let Some(text) = text else { return Ok(None) };
    let text = text.replace("\r\n", "\n").trim().to_owned();
    let is_odd = |character: char| character.is_control() && character != '\n';
    if text.chars().count() > MAX_DESCRIPTION_CHARS || text.chars().any(is_odd) {
        return Err(ApiError::InvalidInput(format!(
            "A description holds at most {MAX_DESCRIPTION_CHARS} characters, without control characters."
        )));
    }
    Ok((!text.is_empty()).then_some(text))
}

fn names(names: Vec<String>, field: &str) -> ApiResult<Vec<String>> {
    if names.len() > MAX_NAMES {
        return Err(ApiError::InvalidInput(format!(
            "At most {MAX_NAMES} names fit in the {field}."
        )));
    }
    let mut checked = Vec::new();
    for name in names {
        if let Some(name) = line(&name, MAX_NAME_CHARS, field)?
            && !checked.contains(&name)
        {
            checked.push(name);
        }
    }
    Ok(checked)
}

/// A real day, written `2020-09-17`.
fn date(text: &str) -> ApiResult<Option<String>> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    let is_real = || {
        let shape = text.as_bytes();
        if shape.len() != 10 || shape[4] != b'-' || shape[7] != b'-' {
            return None;
        }
        let (year, month, day) = (
            text.get(..4)?.parse::<i64>().ok()?,
            text.get(5..7)?.parse::<u32>().ok()?,
            text.get(8..)?.parse::<u32>().ok()?,
        );
        if !(1950..=2100).contains(&year) || !(1..=12).contains(&month) || !(1..=31).contains(&day)
        {
            return None;
        }
        let days = patina_core::dates::days_from_civil(year, month, day);
        let seconds = days * patina_core::dates::SECONDS_PER_DAY;
        (patina_core::dates::civil_from_unix(seconds) == (year, month, day)).then_some(())
    };
    if is_real().is_none() {
        return Err(ApiError::InvalidInput(
            "Write the release date as 2020-09-17.".to_owned(),
        ));
    }
    Ok(Some(text.to_owned()))
}

fn checked(own: OwnGameDetails) -> ApiResult<OwnGameDetails> {
    let title = own
        .title
        .map(|title| line(&title, MAX_TITLE_CHARS, "title"));
    let release_date = own.release_date.map(|text| date(&text));
    Ok(OwnGameDetails {
        title: title.transpose()?.flatten(),
        description: LocalText {
            en: description(own.description.en)?,
            fr: description(own.description.fr)?,
        },
        genres: match own.genres {
            Some(genres) => Some(LocalNames {
                en: names(genres.en, "genres")?,
                fr: names(genres.fr, "genres")?,
            }),
            None => None,
        },
        developers: own
            .developers
            .map(|list| names(list, "developers"))
            .transpose()?,
        publishers: own
            .publishers
            .map(|list| names(list, "publishers"))
            .transpose()?,
        release_date: release_date.transpose()?.flatten(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn own_values_are_checked() {
        for wrong in [
            "2023-02-29",
            "2023-1-1",
            "20230101",
            "2023-13-01",
            "éé23-01-1",
        ] {
            assert!(date(wrong).is_err(), "{wrong}");
        }
        assert_eq!(date("2024-02-29").unwrap().as_deref(), Some("2024-02-29"));
        assert_eq!(description(Some("  \r\n ".to_owned())).unwrap(), None);
        assert_eq!(
            description(Some("One\r\nTwo".to_owned())).unwrap().unwrap(),
            "One\nTwo"
        );
        assert!(description(Some("\u{7}".to_owned())).is_err());
        assert!(line("a\nb", 10, "title").is_err());
        assert!(names(vec!["x".to_owned(); 21], "genres").is_err());
        let doubled = vec![" RPG ".to_owned(), "RPG".to_owned(), String::new()];
        assert_eq!(names(doubled, "genres").unwrap(), ["RPG"]);
    }
}
