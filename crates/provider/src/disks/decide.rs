//! Decides what happens to each item of a plan: goes in, waits for an answer,
//! or stays. Nobody checks after this, so certain is strict: a title id, a
//! DAT checksum, or the one game of that name on that platform.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use patina_core::api::{DiskItemKind, ImportRequest, LeftAloneReason};
use patina_core::platform::{Platform, merge_key};
use patina_importers::rom_folder::switch_title_id;

use super::scan::Form;
use super::store::{Decided, Item, LibraryGame, MovedTitle, Status, TitleFile};
use crate::config::ImportConfig;
use crate::imports::{self, ImportTarget};
use crate::release_name;

#[derive(Debug, Clone)]
struct TitleAt {
    title: String,
    folder: PathBuf,
    version: Option<String>,
}

/// What the library has, by title id and by name.
#[derive(Debug, Default)]
pub struct Library {
    titles: HashMap<String, Vec<TitleAt>>,
    names: HashMap<String, Vec<Option<String>>>,
}

impl Library {
    /// Blocking: looks whether games moved a moment ago are still there.
    pub fn new(games: &[LibraryGame], files: Vec<TitleFile>, moved: Vec<MovedTitle>) -> Self {
        let mut library = Self::default();
        let mut folders: HashSet<&Path> = HashSet::new();
        for game in games {
            folders.insert(&game.folder);
            let platform = crate::library::parse_platform(&game.platform);
            library
                .names
                .entry(merge_key(&game.title, platform))
                .or_default()
                .push(game.version.clone());
        }
        for file in files {
            let Some(id) = switch_title_id(Path::new(&file.path)) else {
                continue;
            };
            let version = version_of_file(&file.path);
            library.add(id, file.title, file.folder, version);
        }
        for title in moved {
            if folders.contains(title.destination.as_path()) || title.destination.is_dir() {
                library.add(
                    title.title_id,
                    title.title,
                    title.destination,
                    title.version,
                );
            }
        }
        library
    }

    fn add(&mut self, id: String, title: String, folder: PathBuf, version: Option<String>) {
        self.titles
            .entry(id.to_uppercase())
            .or_default()
            .push(TitleAt {
                title,
                folder,
                version,
            });
    }

    fn game(&self, id: &str) -> Option<&TitleAt> {
        self.titles.get(&id.to_uppercase())?.first()
    }

    fn has(&self, candidate: &Candidate) -> bool {
        let has_title = candidate.title_id.as_ref().is_some_and(|id| {
            self.titles.get(id).is_some_and(|titles| {
                titles
                    .iter()
                    .any(|title| is_same_version(&title.version, &candidate.version))
            })
        });
        let has_name = candidate.name_key.as_ref().is_some_and(|key| {
            self.names.get(key).is_some_and(|versions| {
                versions
                    .iter()
                    .any(|version| is_same_version(version, &candidate.version))
            })
        });
        has_title || has_name
    }
}

fn version_of_file(path: &str) -> Option<String> {
    let name = path.rsplit('/').next().unwrap_or(path);
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    release_name::read(stem)
        .version
        .filter(|version| version != "0")
}

/// An unknown version may be the same one.
fn is_same_version(left: &Option<String>, right: &Option<String>) -> bool {
    match (left, right) {
        (Some(left), Some(right)) => left == right,
        _ => true,
    }
}

/// Where an item goes, worked out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub title: String,
    /// In full.
    pub folder: PathBuf,
    /// Joins a game that is there already.
    pub is_addition: bool,
    /// A folder in the game's folder, for updates that are folders.
    pub inside: Option<String>,
    /// Platform, format and version of a new game. `None`: no manifest.
    pub game: Option<(Platform, String, Option<String>)>,
}

/// The request an item goes in with: the owner's, or the certain one.
fn request_of(item: &Item) -> Option<ImportRequest> {
    if let Some(answer) = &item.answer {
        return Some(answer.clone());
    }
    let reading = item.reading.as_ref()?;
    if reading.needs_look || reading.left_alone.is_some() || item.kind != DiskItemKind::Game {
        return None;
    }
    let title = if reading.is_known || reading.guess.is_verified {
        reading.guess.title.clone()
    } else {
        let mut certain = item.matches.iter().flatten().filter(|game| game.is_certain);
        let title = certain.next()?.title.clone();
        if certain.next().is_some() {
            return None;
        }
        title
    };
    Some(ImportRequest {
        title,
        platform: reading.guess.platform?,
        format: reading.guess.format.clone()?,
        system_kind: None,
        is_tool: false,
        version: reading.guess.version.clone(),
    })
}

fn is_add_on(item: &Item) -> bool {
    item.answer.is_none() && matches!(item.kind, DiskItemKind::Update | DiskItemKind::Dlc)
}

fn name_of(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// `None` when it cannot go anywhere now.
pub fn place(item: &Item, library: &Library, config: &ImportConfig) -> Option<Place> {
    if is_add_on(item) {
        let reading = item.reading.as_ref()?;
        if !reading.is_known || reading.needs_look {
            return None;
        }
        let game = library.game(reading.game_id.as_deref()?)?;
        let inside = (item.form == Form::WiiUFolder).then(|| match item.kind {
            DiskItemKind::Update => match &reading.guess.version {
                Some(version) => format!("Update {version}"),
                None => "Update".to_owned(),
            },
            _ => format!("DLC {}", reading.title_id.as_deref().unwrap_or("unknown")),
        });
        return Some(Place {
            title: game.title.clone(),
            folder: game.folder.clone(),
            is_addition: true,
            inside,
            game: None,
        });
    }
    let request = request_of(item)?;
    let target = imports::validate_request(&request).ok()?;
    let name = name_of(&item.path);
    // A lone file gets a folder, named without its extension.
    let is_folder = matches!(
        item.form,
        Form::PcFolder | Form::Ps3Folder | Form::WiiUFolder | Form::Xbox360Folder | Form::Firmware
    );
    let name = match name.rsplit_once('.') {
        Some((stem, _)) if !is_folder && !stem.is_empty() => stem,
        _ => name,
    };
    let folder = target.folder(config, request.platform, name).ok()?;
    let (title, game) = match target {
        ImportTarget::Game {
            title,
            format,
            version,
        } => (title, Some((request.platform, format, version))),
        ImportTarget::SystemFiles(_) | ImportTarget::Tool => (name.to_owned(), None),
    };
    Some(Place {
        title,
        folder,
        is_addition: false,
        inside: None,
        game,
    })
}

/// Relative to the released or the tools folder, or to the storage folder's
/// name for a game that is elsewhere.
fn shown_destination(folder: &Path, config: &ImportConfig) -> String {
    let roots = std::iter::once(&config.released).chain(&config.tools);
    roots
        .into_iter()
        .find_map(|root| folder.strip_prefix(root).ok())
        .or_else(|| Some(Path::new(folder.file_name()?)))
        .unwrap_or(folder)
        .to_string_lossy()
        .into_owned()
}

/// What two copies of one thing are compared by.
struct Candidate {
    index: usize,
    title_id: Option<String>,
    name_key: Option<String>,
    version: Option<String>,
    /// Extension and size: two like this are the same file twice.
    twin: (String, i64),
    is_answered: bool,
    /// Already on its way, or in.
    is_in: bool,
}

impl Candidate {
    fn is_same(&self, other: &Self) -> bool {
        let is_same_title = self.title_id.is_some() && self.title_id == other.title_id;
        let is_same_name = self.name_key.is_some() && self.name_key == other.name_key;
        (is_same_title || is_same_name) && is_same_version(&self.version, &other.version)
    }
}

fn candidate(index: usize, item: &Item) -> Option<Candidate> {
    let reading = item.reading.as_ref();
    let is_in = matches!(item.plan.status, Status::Importing | Status::Imported);
    let (name_key, version) = if is_add_on(item) {
        (
            None,
            reading.and_then(|reading| reading.guess.version.clone()),
        )
    } else {
        let request = request_of(item)?;
        if request.is_tool || request.system_kind.is_some() {
            return None;
        }
        (
            Some(merge_key(&request.title, request.platform)),
            request.version,
        )
    };
    Some(Candidate {
        index,
        title_id: reading
            .and_then(|reading| reading.title_id.as_ref())
            // On a PlayStation package this is the game's id.
            .filter(|_| !(is_add_on(item) && item.form == Form::Package))
            .map(|id| id.to_uppercase()),
        name_key,
        version,
        twin: (
            super::protected::extension_of(&item.path).unwrap_or_default(),
            item.size,
        ),
        is_answered: item.answer.is_some(),
        is_in,
    })
}

/// Names of what has not been read yet. A game whose other copy may be among
/// them waits, so that the owner can choose between the two.
fn unread_names(items: &[Item]) -> HashSet<String> {
    items
        .iter()
        .filter(|item| item.reading.is_none() && item.plan.status == Status::Found)
        .flat_map(|item| {
            let id = switch_title_id(Path::new(&item.path));
            [Some(plain_name(&item.path)), id].into_iter().flatten()
        })
        .collect()
}

fn plain_name(path: &str) -> String {
    let name = name_of(path);
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    let title = release_name::read(stem).title;
    title
        .chars()
        .filter(|character| character.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// The new plan of every item that was read. `is_over` once everything was
/// read and looked up: what is still unknown is then a question.
pub fn decide(
    items: &[Item],
    library: &Library,
    config: &ImportConfig,
    services: &str,
    is_over: bool,
) -> Vec<(i64, Status, Decided)> {
    let candidates: Vec<Candidate> = items
        .iter()
        .enumerate()
        .filter(|(_, item)| !item.is_left_by_owner && item.plan.status != Status::Failed)
        .filter_map(|(index, item)| candidate(index, item))
        .collect();
    let by_index: HashMap<usize, &Candidate> =
        candidates.iter().map(|one| (one.index, one)).collect();
    let unread = if is_over {
        HashSet::new()
    } else {
        unread_names(items)
    };
    let mut decided = Vec::new();
    for (index, item) in items.iter().enumerate() {
        if matches!(
            item.plan.status,
            Status::Importing | Status::Imported | Status::Failed
        ) {
            continue;
        }
        let plan = decide_one(
            item,
            by_index.get(&index).copied(),
            &candidates,
            items,
            library,
            config,
            // A question stays one while the services are asked again.
            is_over || item.plan.status == Status::NeedsAnswer || !needs_lookup(item, services),
        );
        let Some(mut plan) = plan else { continue };
        let may_have_copy = plan.status == Status::Ready
            && item.answer.is_none()
            && !unread.is_empty()
            && (unread.contains(&plain_name(&item.path))
                || item
                    .reading
                    .as_ref()
                    .and_then(|reading| reading.title_id.as_ref())
                    .is_some_and(|id| unread.contains(id)));
        if may_have_copy {
            plan = Decided::new(Status::Found);
        }
        if plan != item.plan {
            decided.push((item.id, item.plan.status, plan));
        }
    }
    decided
}

fn decide_one(
    item: &Item,
    own: Option<&Candidate>,
    candidates: &[Candidate],
    items: &[Item],
    library: &Library,
    config: &ImportConfig,
    is_looked_up: bool,
) -> Option<Decided> {
    if item.is_left_by_owner {
        return Some(Decided::left_alone(LeftAloneReason::ByOwner));
    }
    let reading = item.reading.as_ref()?;
    if let Some(reason) = reading.left_alone
        && item.answer.is_none()
    {
        return Some(Decided::left_alone(reason));
    }
    let question = |same_as| Decided {
        same_as,
        ..Decided::new(Status::NeedsAnswer)
    };
    let Some(own) = own else {
        return Some(if !is_looked_up {
            Decided::new(Status::Found)
        } else if item.answer.is_some() {
            ready(item, library, config).unwrap_or_else(|| question(Vec::new()))
        } else {
            question(Vec::new())
        });
    };

    let add_on = is_add_on(item);
    if add_on && !reading.is_known {
        return Some(Decided::left_alone(LeftAloneReason::GameMissing));
    }
    let same: Vec<&Candidate> = candidates
        .iter()
        .filter(|other| other.index != own.index && other.is_same(own))
        .collect();
    let same_as: Vec<String> = same
        .iter()
        .map(|other| items[other.index].path.clone())
        .collect();
    let is_blocked = library.has(own)
        || same.iter().any(|other| {
            let is_first = other.index < own.index;
            other.is_in
                || (other.is_answered && (!own.is_answered || is_first))
                || (!own.is_answered && (other.twin != own.twin || is_first))
        });
    if is_blocked {
        // Nothing to choose once one of them is in: undoing it comes first.
        let is_in = library.has(own) || same.iter().any(|other| other.is_in);
        return Some(Decided {
            same_as: if is_in { Vec::new() } else { same_as },
            ..Decided::new(Status::Duplicate)
        });
    }
    if let Some(plan) = ready(item, library, config) {
        return Some(Decided { same_as, ..plan });
    }
    if !add_on {
        return Some(question(same_as));
    }
    // Its game may be on this disk, and about to go in.
    let game = candidates.iter().find(|other| {
        let game = &items[other.index];
        game.kind == DiskItemKind::Game
            && game
                .reading
                .as_ref()
                .is_some_and(|other| other.game_id.is_some() && other.game_id == reading.game_id)
    });
    Some(match game.map(|game| &items[game.index]) {
        Some(game) if matches!(game.plan.status, Status::Ready | Status::Importing) => Decided {
            goes_with: request_of(game).map(|request| request.title),
            ..Decided::new(Status::Ready)
        },
        _ => Decided::left_alone(LeftAloneReason::GameMissing),
    })
}

fn ready(item: &Item, library: &Library, config: &ImportConfig) -> Option<Decided> {
    let place = place(item, library, config)?;
    let game = item
        .reading
        .as_ref()
        .filter(|_| place.is_addition)
        .and_then(|reading| library.game(reading.game_id.as_deref()?));
    Some(Decided {
        goes_with: game.map(|game| game.title.clone()),
        destination: Some(shown_destination(&place.folder, config)),
        ..Decided::new(Status::Ready)
    })
}

/// Whether a service could say what this is. Names of doubtful items are
/// looked up too: the answers are what the owner chooses from. An answer of
/// other services than now is asked for again.
pub fn needs_lookup(item: &Item, services: &str) -> bool {
    let Some(reading) = &item.reading else {
        return false;
    };
    (item.matches.is_none() || item.matched_by.as_deref() != Some(services))
        && item.answer.is_none()
        && !item.is_left_by_owner
        && item.kind == DiskItemKind::Game
        && reading.left_alone.is_none()
        && !reading.is_known
        && !reading.guess.is_verified
        && reading.guess.platform.is_some()
        && !reading.guess.title.trim().is_empty()
        && !matches!(
            item.plan.status,
            Status::Importing | Status::Imported | Status::Failed
        )
}
