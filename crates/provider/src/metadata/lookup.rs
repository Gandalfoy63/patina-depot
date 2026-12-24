//! Asks the services about one game and puts their answers together.

use patina_core::metadata::{GameDetails, MetadataMatch, MetadataService, ServiceId};
use patina_core::platform::Platform;
use patina_core::sources::{ArtGame, MAX_TEXT_CHARS};

use super::names::{self, Candidate, Pick, Wanted, pick};
use super::pictures::PictureUrls;
use super::{Down, grid, igdb, steam};
use crate::state::AppState;

/// Close matches kept for the owner to choose from.
const MAX_MATCHES: usize = 12;

#[derive(Debug, Clone, Default)]
pub struct Described {
    pub details: GameDetails,
    pub pictures: PictureUrls,
    /// A service did not answer: there may be more to know.
    pub is_incomplete: bool,
    /// How many people reviewed it on Steam, when it is there.
    reviews: Option<u32>,
}

pub struct LookedUp {
    /// `None` when no service knows the game for certain.
    pub found: Option<Described>,
    pub matches: Vec<MetadataMatch>,
    /// More than a name says that it is this game: its files name its Steam
    /// page, or it is known well enough for the name to be its own.
    pub is_well_known: bool,
}

impl LookedUp {
    fn new(found: Option<Described>, matches: Vec<MetadataMatch>, is_shipped: bool) -> Self {
        let reviews = found.as_ref().and_then(|found| found.reviews);
        Self {
            is_well_known: is_shipped
                || reviews.is_some_and(|reviews| reviews >= names::KNOWN_GAME_REVIEWS),
            found,
            matches,
        }
    }
}

/// What to type in a service's search box.
fn search_text(title: &str) -> String {
    let base = names::read(title).base;
    let plain = base.chars().filter(|character| !character.is_control());
    plain
        .take(MAX_TEXT_CHARS)
        .collect::<String>()
        .trim()
        .to_owned()
}

fn as_matches(title: &str, lists: &[(MetadataService, Vec<Candidate>)]) -> Vec<MetadataMatch> {
    let mut matches: Vec<MetadataMatch> = lists
        .iter()
        .flat_map(|(service, candidates)| {
            candidates
                .iter()
                .filter(|candidate| candidate.is_game)
                .map(|candidate| MetadataMatch {
                    service: *service,
                    id: candidate.id,
                    title: candidate.title.clone(),
                    release_year: candidate.year(),
                    is_same_name: names::is_same(&candidate.title, title),
                })
        })
        .collect();
    matches.sort_by_key(|found| !found.is_same_name);
    matches.truncate(MAX_MATCHES);
    matches
}

async fn steam_games(
    state: &AppState,
    text: &str,
    hint: Option<u32>,
) -> Result<Vec<steam::Item>, Down> {
    let mut ids: Vec<u32> = steam::search(state, text)
        .await?
        .into_iter()
        .map(|hit| hit.id)
        .collect();
    if let Some(hint) = hint.filter(|hint| !ids.contains(hint)) {
        ids.push(hint);
    }
    steam::items(state, &ids).await
}

fn candidates_of(items: &[steam::Item]) -> Vec<Candidate> {
    items.iter().map(|item| item.candidate.clone()).collect()
}

/// The games the owner can choose from for a text typed in the page.
pub async fn search(
    state: &AppState,
    text: &str,
    platform: Platform,
) -> Result<Vec<MetadataMatch>, Down> {
    let query = search_text(text);
    if query.is_empty() {
        return Ok(Vec::new());
    }
    let igdb = igdb::search(state, &query, platform).await;
    let steam = steam_games(state, &query, None).await;
    let grid = grid::search(state, &query).await;
    let has_failed = igdb.is_err() || steam.is_err() || grid.is_err();
    let igdb = igdb.unwrap_or_default().into_iter();
    let matches = as_matches(
        text,
        &[
            (
                MetadataService::Igdb,
                igdb.map(|game| game.candidate).collect(),
            ),
            (
                MetadataService::Steam,
                candidates_of(&steam.unwrap_or_default()),
            ),
            (MetadataService::Steamgriddb, grid.unwrap_or_default()),
        ],
    );
    // What one service does not answer, the others may.
    if matches.is_empty() && has_failed {
        return Err(Down);
    }
    Ok(matches)
}

/// Finds the game by itself. Strict: see [`names::pick`].
pub async fn look_up(state: &AppState, wanted: &Wanted) -> Result<LookedUp, Down> {
    let text = search_text(&wanted.title);
    if text.is_empty() {
        return Ok(LookedUp::new(None, Vec::new(), false));
    }
    let games = match igdb::search(state, &text, wanted.platform).await {
        Ok(games) => games,
        Err(Down) => return look_up_shipped(state, wanted, &text).await,
    };
    let igdb_candidates: Vec<_> = games.iter().map(|game| game.candidate.clone()).collect();
    let igdb_pick = pick(wanted, &igdb_candidates);
    if let Pick::Certain(place) = igdb_pick
        && (wanted.platform != Platform::Pc || games[place].steam_app.is_some())
    {
        let matches = as_matches(&wanted.title, &[(MetadataService::Igdb, igdb_candidates)]);
        let found = describe(state, wanted, Some(&games[place]), None, None).await?;
        let is_shipped = wanted.steam_app.is_some() && games[place].steam_app == wanted.steam_app;
        return Ok(LookedUp::new(Some(found), matches, is_shipped));
    }

    let items = steam_games(state, &text, wanted.steam_app).await?;
    let steam_candidates = candidates_of(&items);
    let shipped = shipped_item(wanted, &items);
    let on_steam = shipped.or_else(|| {
        match (
            names::is_on_steam_too(wanted.platform),
            pick(wanted, &steam_candidates),
        ) {
            (true, Pick::Certain(place)) => Some(&items[place]),
            _ => None,
        }
    });
    let mut lists = vec![
        (MetadataService::Igdb, igdb_candidates),
        (MetadataService::Steam, steam_candidates.clone()),
    ];
    let found = match (igdb_pick, on_steam) {
        (Pick::Certain(place), item) => {
            Some(describe(state, wanted, Some(&games[place]), item, None).await?)
        }
        (_, Some(item)) if shipped.is_some() => {
            let game = games
                .iter()
                .find(|game| game.steam_app.map(u64::from) == Some(item.candidate.id));
            Some(describe(state, wanted, game, Some(item), None).await?)
        }
        (Pick::Unknown, Some(item)) => Some(describe(state, wanted, None, Some(item), None).await?),
        (Pick::Unclear, _) => None,
        (Pick::Unknown, None) => {
            let is_unclear = names::is_on_steam_too(wanted.platform)
                && pick(wanted, &steam_candidates) == Pick::Unclear;
            let named = grid::search(state, &text).await?;
            let picked = pick(wanted, &named);
            lists.push((MetadataService::Steamgriddb, named.clone()));
            match picked {
                Pick::Certain(place) if !is_unclear => {
                    Some(describe(state, wanted, None, None, Some(&named[place])).await?)
                }
                _ => None,
            }
        }
    };
    let matches = as_matches(&wanted.title, &lists);
    Ok(LookedUp::new(found, matches, shipped.is_some()))
}

/// The game a PC game's own files name, when its title agrees.
fn shipped_item<'items>(
    wanted: &Wanted,
    items: &'items [steam::Item],
) -> Option<&'items steam::Item> {
    let app = u64::from(wanted.steam_app?);
    items.iter().find(|item| {
        let candidate = &item.candidate;
        candidate.id == app && candidate.is_game && names::is_same(&candidate.title, &wanted.title)
    })
}

/// While IGDB does not answer, only what does not depend on it is certain.
/// The rest is added once it is back.
async fn look_up_shipped(state: &AppState, wanted: &Wanted, text: &str) -> Result<LookedUp, Down> {
    if wanted.steam_app.is_none() {
        return Err(Down);
    }
    let items = steam_games(state, text, wanted.steam_app).await?;
    let item = shipped_item(wanted, &items).ok_or(Down)?;
    let mut found = describe(state, wanted, None, Some(item), None).await?;
    found.is_incomplete = true;
    let matches = as_matches(
        &wanted.title,
        &[(MetadataService::Steam, candidates_of(&items))],
    );
    Ok(LookedUp::new(Some(found), matches, true))
}

/// The game the owner chose. `None` when the service no longer has it.
pub async fn by_choice(
    state: &AppState,
    wanted: &Wanted,
    service: MetadataService,
    id: u64,
    title: &str,
) -> Result<Option<Described>, Down> {
    Ok(match service {
        MetadataService::Igdb => match igdb::by_id(state, id).await? {
            Some(game) => Some(describe(state, wanted, Some(&game), None, None).await?),
            None => None,
        },
        MetadataService::Steam => {
            let Ok(app) = u32::try_from(id) else {
                return Ok(None);
            };
            match steam::items(state, &[app]).await?.first() {
                Some(item) => Some(describe(state, wanted, None, Some(item), None).await?),
                None => None,
            }
        }
        MetadataService::Steamgriddb => {
            let named = Candidate {
                id,
                title: title.to_owned(),
                ..Candidate::default()
            };
            Some(describe(state, wanted, None, None, Some(&named)).await?)
        }
    })
}

fn service_id(service: MetadataService, id: u64) -> ServiceId {
    ServiceId { service, id }
}

/// IGDB's facts over Steam's: IGDB dates a game by its first release, not by
/// its arrival in one store. Steam's texts come first, in both languages.
fn combine(steam: Option<GameDetails>, igdb: Option<&GameDetails>) -> GameDetails {
    let mut details = steam.unwrap_or_default();
    let Some(igdb) = igdb else { return details };
    details.title = igdb.title.clone().or(details.title);
    details.release_date = igdb.release_date.clone().or(details.release_date);
    details.rating = igdb.rating.or(details.rating);
    if details.description.en.is_none() {
        details.description.en.clone_from(&igdb.description.en);
    }
    if details.genres.is_empty() {
        details.genres = igdb.genres.clone();
    }
    if details.developers.is_empty() {
        details.developers.clone_from(&igdb.developers);
    }
    if details.publishers.is_empty() {
        details.publishers.clone_from(&igdb.publishers);
    }
    for age in &igdb.age_ratings {
        if details
            .age_ratings
            .iter()
            .all(|kept| kept.board != age.board)
        {
            details.age_ratings.push(age.clone());
        }
    }
    details
}

async fn describe(
    state: &AppState,
    wanted: &Wanted,
    game: Option<&igdb::Game>,
    item: Option<&steam::Item>,
    named: Option<&Candidate>,
) -> Result<Described, Down> {
    // IGDB names the game's own Steam page.
    let mut linked = None;
    if item.is_none()
        && let Some(app) = game.and_then(|game| game.steam_app)
    {
        let listed = steam::items(state, &[app]).await?;
        linked = listed.into_iter().find(|item| item.candidate.is_game);
    }
    let item = item.or(linked.as_ref());
    let steam_app = item.and_then(|item| u32::try_from(item.candidate.id).ok());
    let steam_details = match (item, steam_app) {
        (Some(item), Some(app)) => Some(steam::details(state, app, item).await?),
        _ => None,
    };
    let mut described = Described {
        details: combine(steam_details, game.map(|game| &game.details)),
        reviews: item.and_then(|item| item.candidate.reviews),
        ..Described::default()
    };
    if described.details.title.is_none() {
        described.details.title = named.map(|named| named.title.clone());
    }
    if let Some(game) = game {
        let id = service_id(MetadataService::Igdb, game.candidate.id);
        described.details.ids.push(id);
    }
    if let Some(app) = steam_app {
        let id = service_id(MetadataService::Steam, u64::from(app));
        described.details.ids.push(id);
    }
    if let Some(item) = item {
        described.pictures.add(item.pictures.clone());
    }
    match grid_pictures(state, wanted, game, steam_app, named).await {
        Ok(Some((id, pictures))) => {
            described.pictures.add(pictures);
            described
                .details
                .ids
                .extend(id.map(|id| service_id(MetadataService::Steamgriddb, id)));
        }
        Ok(None) => {}
        Err(Down) => described.is_incomplete = true,
    }
    if let Some(game) = game {
        described.pictures.add(game.pictures.clone());
    }
    super::tidy(&mut described.details);
    Ok(described)
}

/// SteamGridDB's pictures for the very same game, with its id there when it
/// had to be found by name.
async fn grid_pictures(
    state: &AppState,
    wanted: &Wanted,
    game: Option<&igdb::Game>,
    steam_app: Option<u32>,
    named: Option<&Candidate>,
) -> Result<Option<(Option<u64>, PictureUrls)>, Down> {
    if state.config.sources.steamgriddb.is_none() {
        return Ok(None);
    }
    if let Some(app) = steam_app {
        let pictures = grid::pictures(state, ArtGame::SteamApp(app)).await?;
        return Ok(Some((None, pictures)));
    }
    let id = match (named, game) {
        (Some(named), _) => named.id,
        (None, Some(game)) => {
            // The same name and the same year.
            let same = Wanted {
                title: game.candidate.title.clone(),
                platform: wanted.platform,
                year: game.candidate.years.first().copied(),
                steam_app: None,
            };
            let found = grid::search(state, &search_text(&same.title)).await?;
            match pick(&same, &found) {
                Pick::Certain(place) => found[place].id,
                _ => return Ok(None),
            }
        }
        (None, None) => return Ok(None),
    };
    let pictures = grid::pictures(state, ArtGame::Grid(id)).await?;
    Ok(Some((Some(id), pictures)))
}
