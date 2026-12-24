//! What a game's folder holds: the game, its updates and its DLC, told by
//! names, and how that compares with what was released.

use std::collections::{BTreeMap, HashMap, HashSet};

use patina_core::api::{
    ContentItem, ContentPart, ContentSummary, GameContents, MissingContent, OnlinePlay,
    ReleasedContent,
};
use patina_core::platform::Platform;
use patina_importers::console_title::{TitlePart, switch_title};
use patina_importers::rom_folder::switch_title_id;
use sqlx::SqlitePool;

use crate::error::ApiResult;

/// Left beside a game by an online fix, in lowercase.
const ONLINE_FIX_FILES: &[&str] = &[
    "onlinefix.dll",
    "onlinefix64.dll",
    "onlinefix.ini",
    "unsteam.dll",
    "unsteam64.dll",
    "unsteam.ini",
];
/// The settings folder of the Steam emulators that play over a local network.
const LOCAL_NETWORK_FOLDER: &str = "steam_settings";
const SWITCH_PACKAGES: &[&str] = &["nsp", "nsz", "xci", "xcz"];

#[derive(Debug, Clone, PartialEq, Eq)]
struct GameFile {
    path: String,
    size_bytes: i64,
    is_checked: bool,
}

/// A row of the list of releases.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Release {
    title_id: String,
    part: TitlePart,
    version: i64,
    released: Option<String>,
    name: Option<String>,
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn extension(path: &str) -> String {
    file_name(path)
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase())
        .unwrap_or_default()
}

/// `Game [0100...800][v65536].nsp` is version 65536.
fn package_version(path: &str) -> Option<i64> {
    file_name(path).split(['[', ']']).find_map(|part| {
        let digits = part.strip_prefix(['v', 'V'])?;
        digits.parse::<u32>().ok().map(i64::from)
    })
}

fn version_text(version: i64) -> String {
    format!("v{version}")
}

fn part_of(part: TitlePart) -> ContentPart {
    match part {
        TitlePart::Game => ContentPart::Base,
        TitlePart::Update => ContentPart::Update,
        TitlePart::Dlc => ContentPart::Dlc,
    }
}

fn is_marked(path: &str) -> Option<OnlinePlay> {
    let lower = path.to_ascii_lowercase();
    if ONLINE_FIX_FILES.contains(&file_name(&lower)) {
        return Some(OnlinePlay::OnlineFix);
    }
    let is_inside = lower
        .rsplit_once('/')
        .is_some_and(|(folders, _)| folders.split('/').any(|name| name == LOCAL_NETWORK_FOLDER));
    is_inside.then_some(OnlinePlay::LocalNetwork)
}

/// An online fix wins: it often brings a Steam emulator along.
fn online_play<'a>(paths: impl Iterator<Item = &'a str>) -> Option<OnlinePlay> {
    let mut found = None;
    for mark in paths.filter_map(is_marked) {
        if mark == OnlinePlay::OnlineFix {
            return Some(mark);
        }
        found = Some(mark);
    }
    found
}

/// The part a file belongs to, as path, kind, title id and version.
fn place(path: &str, platform: Platform) -> (String, ContentPart, Option<String>, Option<String>) {
    let whole = || (String::new(), ContentPart::Base, None, None);
    match platform {
        Platform::Switch if SWITCH_PACKAGES.contains(&extension(path).as_str()) => {
            let title_id = switch_title_id(std::path::Path::new(path));
            let part = title_id
                .as_deref()
                .and_then(switch_title)
                .map_or(ContentPart::Other, |(part, _)| part_of(part));
            let version = package_version(path).map(version_text);
            (path.to_owned(), part, title_id, version)
        }
        Platform::Switch => (path.to_owned(), ContentPart::Other, None, None),
        // The folders the import makes beside the game's own.
        Platform::WiiU => match path.split_once('/') {
            Some((folder, _)) if folder.starts_with("Update ") => (
                folder.to_owned(),
                ContentPart::Update,
                None,
                Some(folder["Update ".len()..].to_owned()),
            ),
            Some((folder, _)) if folder.starts_with("DLC ") => (
                folder.to_owned(),
                ContentPart::Dlc,
                Some(folder["DLC ".len()..].to_owned()),
                None,
            ),
            _ => whole(),
        },
        Platform::Ps3 => match extension(path).as_str() {
            "rap" if !path.contains('/') => (path.to_owned(), ContentPart::Licence, None, None),
            // A game, an update and DLC are all packages: only their headers
            // tell them apart.
            "pkg" if !path.contains('/') => (path.to_owned(), ContentPart::Other, None, None),
            _ => whole(),
        },
        _ => whole(),
    }
}

fn order(part: ContentPart) -> u8 {
    match part {
        ContentPart::Base => 0,
        ContentPart::Update => 1,
        ContentPart::Dlc => 2,
        ContentPart::Licence => 3,
        ContentPart::Other => 4,
    }
}

fn number_of(item: &ContentItem) -> i64 {
    item.version
        .as_deref()
        .and_then(|version| version.strip_prefix('v')?.parse().ok())
        .unwrap_or(0)
}

fn items_of(files: &[GameFile], platform: Platform) -> Vec<ContentItem> {
    let mut items: BTreeMap<String, ContentItem> = BTreeMap::new();
    for file in files {
        let (path, part, title_id, version) = place(&file.path, platform);
        let item = items.entry(path.clone()).or_insert_with(|| ContentItem {
            path,
            part,
            title_id,
            version,
            name: None,
            released: None,
            is_outdated: false,
            is_superseded: false,
            size_bytes: 0,
            file_count: 0,
            checked_count: 0,
        });
        item.size_bytes += file.size_bytes;
        item.file_count += 1;
        item.checked_count += u32::from(file.is_checked);
    }
    let mut items: Vec<ContentItem> = items.into_values().collect();
    // One package whose name says nothing is the game.
    if items
        .iter()
        .all(|item| item.part != ContentPart::Base && item.part != ContentPart::Update)
    {
        let mut packages = items
            .iter_mut()
            .filter(|item| item.part == ContentPart::Other);
        if let (Some(only), None) = (packages.next(), packages.next()) {
            only.part = ContentPart::Base;
        }
    }
    let mut newest: HashMap<String, i64> = HashMap::new();
    for item in &items {
        if let Some(id) = &item.title_id {
            let known = newest.entry(id.clone()).or_default();
            *known = number_of(item).max(*known);
        }
    }
    for item in &mut items {
        item.is_superseded = item
            .title_id
            .as_ref()
            .is_some_and(|id| newest[id] > number_of(item));
    }
    items.sort_by(|left, right| {
        order(left.part)
            .cmp(&order(right.part))
            .then_with(|| number_of(right).cmp(&number_of(left)))
            .then_with(|| left.path.cmp(&right.path))
    });
    items
}

/// Marks what is behind its newest release and returns what is not here.
/// `None` when the list knows nothing of this game.
fn compare(
    items: &mut [ContentItem],
    releases: &[Release],
    checked_at: i64,
) -> Option<ReleasedContent> {
    if releases.is_empty() {
        return None;
    }
    let by_id: HashMap<&str, &Release> = releases
        .iter()
        .map(|release| (release.title_id.as_str(), release))
        .collect();
    for item in items.iter_mut() {
        let Some(release) = item
            .title_id
            .as_deref()
            .and_then(|id| by_id.get(id).copied())
        else {
            continue;
        };
        item.name.clone_from(&release.name);
        let number = number_of(item);
        item.is_outdated = item.version.is_some() && number < release.version;
        if number == release.version {
            item.released.clone_from(&release.released);
        }
    }
    let here: HashSet<&str> = items
        .iter()
        .filter_map(|item| item.title_id.as_deref())
        .collect();
    let newest_here = items
        .iter()
        .filter(|item| matches!(item.part, ContentPart::Update | ContentPart::Base))
        .map(number_of)
        .max()
        .unwrap_or(0);
    let missing = |release: &Release| MissingContent {
        title_id: release.title_id.clone(),
        name: release.name.clone(),
        version: (release.version > 0).then(|| version_text(release.version)),
        released: release.released.clone(),
    };
    // A cartridge image can hold an update its name does not tell.
    let missing_update = releases
        .iter()
        .find(|release| release.part == TitlePart::Update && release.version > newest_here)
        .map(missing);
    let absent: Vec<&Release> = releases
        .iter()
        .filter(|release| {
            release.part == TitlePart::Dlc && !here.contains(release.title_id.as_str())
        })
        .collect();
    let mut missing_dlc: Vec<MissingContent> = absent
        .iter()
        .filter(|release| release.name.is_some())
        .map(|release| missing(release))
        .collect();
    missing_dlc.sort_by(|left, right| {
        right
            .released
            .cmp(&left.released)
            .then_with(|| left.name.cmp(&right.name))
    });
    let unnamed_dlc = u32::try_from(absent.len() - missing_dlc.len()).unwrap_or(u32::MAX);
    Some(ReleasedContent {
        missing_update,
        missing_dlc,
        unnamed_dlc,
        checked_at,
    })
}

/// The game a folder is about: that of its base, else of any part.
fn base_id(items: &[ContentItem]) -> Option<String> {
    items
        .iter()
        .filter_map(|item| item.title_id.as_deref())
        .find_map(|id| switch_title(id).map(|(_, base)| base.to_ascii_uppercase()))
}

fn parse_part(text: &str) -> TitlePart {
    match text {
        "update" => TitlePart::Update,
        "dlc" => TitlePart::Dlc,
        _ => TitlePart::Game,
    }
}

async fn checked_at(pool: &SqlitePool) -> ApiResult<Option<i64>> {
    Ok(
        sqlx::query_scalar!("SELECT checked_at FROM title_list_state WHERE id = 1")
            .fetch_optional(pool)
            .await?,
    )
}

/// The parts of one build.
pub async fn of_game(
    pool: &SqlitePool,
    game_id: &str,
    platform: Platform,
) -> ApiResult<GameContents> {
    let files: Vec<GameFile> = sqlx::query!(
        r#"SELECT path, size_bytes, blake3 IS NOT NULL AS "is_checked!: bool"
           FROM game_files WHERE game_id = ?"#,
        game_id
    )
    .fetch_all(pool)
    .await?
    .into_iter()
    .map(|row| GameFile {
        path: row.path,
        size_bytes: row.size_bytes,
        is_checked: row.is_checked,
    })
    .collect();
    let mut items = items_of(&files, platform);
    let checked_at = checked_at(pool).await?;
    let mut released = None;
    if let (Platform::Switch, Some(checked_at), Some(base)) =
        (platform, checked_at, base_id(&items))
    {
        let releases: Vec<Release> = sqlx::query!(
            "SELECT title_id, part, version, released, name FROM title_list WHERE base_id = ?",
            base
        )
        .fetch_all(pool)
        .await?
        .into_iter()
        .map(|row| Release {
            title_id: row.title_id,
            part: parse_part(&row.part),
            version: row.version,
            released: row.released,
            name: row.name,
        })
        .collect();
        released = compare(&mut items, &releases, checked_at);
    }
    let online = if platform == Platform::Pc {
        online_play(files.iter().map(|file| file.path.as_str()))
    } else {
        None
    };
    Ok(GameContents {
        items,
        released,
        can_compare: platform == Platform::Switch && checked_at.is_some(),
        online,
    })
}

/// The short form for every build, or for those of one build's game.
pub async fn summaries(
    pool: &SqlitePool,
    only: Option<&str>,
) -> ApiResult<HashMap<String, ContentSummary>> {
    let mut builds: HashMap<String, (Platform, Vec<GameFile>)> = HashMap::new();
    let rows = sqlx::query!(
        r#"SELECT g.id AS "id!", g.platform, f.path, f.size_bytes
           FROM games g JOIN game_files f ON f.game_id = g.id
           WHERE g.kind = 'game'
             AND (?1 IS NULL OR g.family_id = (SELECT family_id FROM games WHERE id = ?1))
             AND (g.platform IN ('switch', 'wiiu')
                  OR (g.platform = 'pc'
                      AND (f.path LIKE '%onlinefix%' OR f.path LIKE '%unsteam%'
                           OR f.path LIKE '%steam_settings%')))"#,
        only
    )
    .fetch_all(pool)
    .await?;
    for row in rows {
        builds
            .entry(row.id)
            .or_insert_with(|| (crate::library::parse_platform(&row.platform), Vec::new()))
            .1
            .push(GameFile {
                path: row.path,
                size_bytes: row.size_bytes,
                is_checked: true,
            });
    }
    let checked_at = checked_at(pool).await?;
    let mut releases: HashMap<String, Vec<Release>> = HashMap::new();
    if checked_at.is_some()
        && builds
            .values()
            .any(|(platform, _)| *platform == Platform::Switch)
    {
        let rows = sqlx::query!(
            "SELECT title_id, base_id, part, version, name FROM title_list WHERE part != 'base'"
        )
        .fetch_all(pool)
        .await?;
        for row in rows {
            releases.entry(row.base_id).or_default().push(Release {
                title_id: row.title_id,
                part: parse_part(&row.part),
                version: row.version,
                released: None,
                name: row.name,
            });
        }
    }
    Ok(builds
        .into_iter()
        .map(|(id, (platform, files))| {
            if platform == Platform::Pc {
                let online = online_play(files.iter().map(|file| file.path.as_str()));
                let summary = ContentSummary {
                    online,
                    ..ContentSummary::default()
                };
                return (id, summary);
            }
            let mut items = items_of(&files, platform);
            let released = base_id(&items)
                .and_then(|base| releases.get(&base))
                .and_then(|releases| compare(&mut items, releases, 0));
            let count = |part: ContentPart| {
                let found = items
                    .iter()
                    .filter(|item| item.part == part && !item.is_superseded);
                u32::try_from(found.count()).unwrap_or(u32::MAX)
            };
            let summary = ContentSummary {
                updates: count(ContentPart::Update),
                dlc: count(ContentPart::Dlc),
                needs_update: released
                    .as_ref()
                    .is_some_and(|released| released.missing_update.is_some()),
                missing_dlc: released.as_ref().map_or(0, |released| {
                    u32::try_from(released.missing_dlc.len()).unwrap_or(u32::MAX)
                }),
                online: None,
            };
            (id, summary)
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(paths: &[&str]) -> Vec<GameFile> {
        paths
            .iter()
            .map(|path| GameFile {
                path: (*path).to_owned(),
                size_bytes: 10,
                is_checked: path.contains("[v0]"),
            })
            .collect()
    }

    fn release(id: &str, part: TitlePart, version: i64, name: Option<&str>) -> Release {
        Release {
            title_id: id.to_owned(),
            part,
            version,
            released: Some("2024-08-21".to_owned()),
            name: name.map(str::to_owned),
        }
    }

    #[test]
    fn sorts_switch_packages_and_finds_what_is_missing() {
        let mut items = items_of(
            &files(&[
                "Builders [010042000A987001][v0].nsp",
                "Builders [010042000A986800][v262144].nsp",
                "Builders [010042000A986800][v327680].nsp",
                "Builders [010042000A986000][v0].nsp",
            ]),
            Platform::Switch,
        );
        let parts: Vec<_> = items.iter().map(|item| item.part).collect();
        use ContentPart::{Base, Dlc, Update};
        assert_eq!(parts, [Base, Update, Update, Dlc]);
        assert_eq!(items[1].version.as_deref(), Some("v327680"));
        assert!(!items[1].is_superseded && items[2].is_superseded);
        assert_eq!(base_id(&items).as_deref(), Some("010042000A986000"));

        let releases = [
            release("010042000A986800", TitlePart::Update, 393_216, None),
            release("010042000A987001", TitlePart::Dlc, 65_536, Some("Hotto")),
            release("010042000A987002", TitlePart::Dlc, 0, Some("Slime")),
            release("010042000A987005", TitlePart::Dlc, 0, None),
        ];
        let released = compare(&mut items, &releases, 5).unwrap();
        let update = released.missing_update.unwrap();
        assert_eq!(update.version.as_deref(), Some("v393216"));
        assert_eq!(released.missing_dlc.len(), 1);
        assert_eq!(released.missing_dlc[0].name.as_deref(), Some("Slime"));
        assert_eq!(released.unnamed_dlc, 1);
        assert!(items[3].is_outdated && items[3].name.as_deref() == Some("Hotto"));
        assert!(compare(&mut items, &[], 5).is_none());
    }

    #[test]
    fn an_up_to_date_game_misses_nothing() {
        let mut items = items_of(
            &files(&[
                "A [010042000A986000][v0].xci",
                "A [010042000A986800][v393216].nsp",
            ]),
            Platform::Switch,
        );
        let releases = [release(
            "010042000A986800",
            TitlePart::Update,
            393_216,
            None,
        )];
        let released = compare(&mut items, &releases, 5).unwrap();
        assert!(released.missing_update.is_none() && released.missing_dlc.is_empty());
        assert_eq!(items[1].released.as_deref(), Some("2024-08-21"));
        assert!(!items[1].is_outdated);
    }

    #[test]
    fn one_unnamed_package_is_the_game() {
        let items = items_of(&files(&["Game.nsp"]), Platform::Switch);
        assert_eq!(items[0].part, ContentPart::Base);
        let items = items_of(&files(&["One.pkg", "Two.pkg", "One.rap"]), Platform::Ps3);
        assert_eq!(items[0].part, ContentPart::Licence);
        assert_eq!(items[1].part, ContentPart::Other);
    }

    #[test]
    fn groups_folders_of_other_consoles() {
        let items = items_of(
            &files(&[
                "code/a.rpx",
                "content/b",
                "Update 32/code/a.rpx",
                "DLC 0005000C10101D00/c",
            ]),
            Platform::WiiU,
        );
        assert_eq!(items.len(), 3);
        assert_eq!((items[0].part, items[0].file_count), (ContentPart::Base, 2));
        assert_eq!(items[1].version.as_deref(), Some("32"));
        assert_eq!(items[2].title_id.as_deref(), Some("0005000C10101D00"));
    }

    #[test]
    fn tells_how_a_pc_game_plays_online() {
        let play = |paths: &[&str]| online_play(paths.iter().copied());
        assert_eq!(play(&["game.exe", "steam_api64.dll"]), None);
        assert_eq!(
            play(&["bin/steam_settings/configs.user.ini"]),
            Some(OnlinePlay::LocalNetwork)
        );
        assert_eq!(
            play(&["steam_settings/a.ini", "bin/OnlineFix64.dll"]),
            Some(OnlinePlay::OnlineFix)
        );
        assert_eq!(play(&["docs/steam_settings.txt"]), None);
    }
}
