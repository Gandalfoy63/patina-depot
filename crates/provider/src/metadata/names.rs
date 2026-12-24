//! Tells whether a service's game is the one a library title is about.
//! Strict on purpose: nobody checks before the data is shown, so a title two
//! games share (a remake, a reboot, another studio's game) is never settled
//! without a year or an id that says which one it is.

use patina_core::platform::Platform;

use crate::acquire::release;

const YEARS: std::ops::RangeInclusive<i32> = 1970..=2099;
/// Below this many reviews, a Steam game may well be an unknown game that
/// shares its name with a console's.
pub const KNOWN_GAME_REVIEWS: u32 = 200;
/// How stores mark the older of two games with one name, besides its year.
const OLDER_WORDS: &[&str] = &["classic", "legacy", "original"];

/// Names two different games were released under while Steam's search shows
/// one, as [`release::words`] writes them.
const REUSED_NAMES: &[&str] = &[
    "alone in the dark",
    "another world",
    "arms",
    "battlezone",
    "bionic commando",
    "carmageddon",
    "dead rising",
    "doom",
    "fable",
    "final fight",
    "flashback",
    "god of war",
    "hitman",
    "killer instinct",
    "live a live",
    "mafia",
    "medal of honor",
    "mortal kombat",
    "mortal kombat 2",
    "need for speed",
    "need for speed most wanted",
    "need for speed hot pursuit",
    "ninja gaiden",
    "ninja gaiden 2",
    "outcast",
    "persona 3",
    "prey",
    "prince of persia",
    "ratchet and clank",
    "resident evil",
    "resident evil 2",
    "resident evil 3",
    "resident evil 4",
    "rise of the triad",
    "saints row",
    "shadow warrior",
    "silent hill",
    "silent hill 2",
    "simcity",
    "sonic the hedgehog",
    "star wars battlefront",
    "star wars battlefront 2",
    "syndicate",
    "system shock",
    "thief",
    "tomb raider",
    "unreal tournament",
    "wolfenstein",
];

/// A name with the year or word that sets it apart from an older or newer
/// game taken off: `Resident Evil 4 (2005)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Name {
    pub base: String,
    words: Vec<String>,
    pub year: Option<i32>,
    is_marked: bool,
}

/// A year in brackets anywhere in a name, such as a folder's.
pub fn year_in_brackets(name: &str) -> Option<i32> {
    name.split(['(', '['])
        .skip(1)
        .filter_map(|part| part.split([')', ']']).next())
        .find_map(year_of)
}

fn year_of(mark: &str) -> Option<i32> {
    mark.split(|character: char| !character.is_ascii_digit())
        .filter(|digits| digits.len() == 4)
        .filter_map(|digits| digits.parse().ok())
        .find(|year| YEARS.contains(year))
}

pub fn read(name: &str) -> Name {
    let name = name.trim();
    let mut found = Name {
        base: name.to_owned(),
        words: Vec::new(),
        year: None,
        is_marked: false,
    };
    if let Some((base, mark)) = name
        .strip_suffix(')')
        .and_then(|inside| inside.rsplit_once('('))
        && !base.trim().is_empty()
    {
        let year = year_of(mark);
        let is_older = release::words(mark)
            .iter()
            .any(|word| OLDER_WORDS.contains(&word.as_str()));
        if year.is_some() || is_older {
            found.base = base.trim().to_owned();
            found.year = year;
            found.is_marked = true;
        }
    }
    found.words = release::words(&found.base);
    found
}

/// The same name, whatever its year.
pub fn is_same(left: &str, right: &str) -> bool {
    let left = read(left).words;
    !left.is_empty() && left == read(right).words
}

/// The last year new games came out for a console, a little early: past it,
/// a game of the same name is a remake.
fn last_year(platform: Platform) -> Option<i32> {
    Some(match platform {
        Platform::Pc | Platform::Switch | Platform::Ps4 | Platform::Ps5 | Platform::XboxSeries => {
            return None;
        }
        Platform::Nes => 1995,
        Platform::Genesis => 1997,
        Platform::Snes => 1998,
        Platform::Saturn => 2000,
        Platform::Gb | Platform::Gbc | Platform::N64 | Platform::Dreamcast => 2002,
        Platform::Ps1 => 2003,
        Platform::Gba | Platform::GameCube => 2007,
        Platform::Ps2 => 2010,
        Platform::Nds => 2011,
        Platform::Wii | Platform::Psp => 2012,
        Platform::Ps3 | Platform::Xbox360 => 2016,
        Platform::WiiU => 2017,
        Platform::N3ds => 2019,
    })
}

/// Whether Steam alone can say what a game of this platform is: handhelds
/// and the oldest consoles often had another game under the same name.
pub fn is_on_steam_too(platform: Platform) -> bool {
    matches!(
        platform,
        Platform::Pc
            | Platform::Switch
            | Platform::WiiU
            | Platform::GameCube
            | Platform::Ps2
            | Platform::Ps3
            | Platform::Ps4
            | Platform::Ps5
            | Platform::Xbox360
            | Platform::XboxSeries
            | Platform::Dreamcast
    )
}

/// The game of the library to recognise.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wanted {
    pub title: String,
    pub platform: Platform,
    /// From the title or the game's folder.
    pub year: Option<i32>,
    /// From the `steam_appid.txt` a PC game ships with.
    pub steam_app: Option<u32>,
}

/// A service's game, as far as recognising it goes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Candidate {
    pub id: u64,
    pub title: String,
    /// Every year it came out in, the first one first.
    pub years: Vec<i32>,
    /// Not a demo, soundtrack, add-on or mod.
    pub is_game: bool,
    /// The service said it is on the wanted platform.
    pub is_on_platform: bool,
    /// How many people reviewed it, when the service says.
    pub reviews: Option<u32>,
}

impl Candidate {
    pub fn year(&self) -> Option<i32> {
        read(&self.title)
            .year
            .or_else(|| self.years.first().copied())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    /// The place in the list.
    Certain(usize),
    /// Games have this name, and nothing says which one it is.
    Unclear,
    Unknown,
}

pub fn pick(wanted: &Wanted, candidates: &[Candidate]) -> Pick {
    let name = read(&wanted.title);
    let year = name.year.or(wanted.year);
    let mut same: Vec<(usize, &Candidate)> = candidates
        .iter()
        .enumerate()
        .filter(|(_, candidate)| candidate.is_game && is_same(&candidate.title, &wanted.title))
        .collect();
    if same.is_empty() {
        return Pick::Unknown;
    }
    let with_name = same.len();
    let last = last_year(wanted.platform);
    same.retain(|(_, candidate)| {
        candidate.is_on_platform
            || last.is_none_or(|last| candidate.year().is_some_and(|year| year <= last))
    });
    let has_ruled_out = same.len() < with_name;
    if let Some(year) = year {
        same.retain(|(_, candidate)| {
            candidate.year() == Some(year) || candidate.years.contains(&year)
        });
    }
    let [(place, only)] = same[..] else {
        return Pick::Unclear;
    };
    if year.is_some() || only.is_on_platform {
        return Pick::Certain(place);
    }
    // Its year is in its name because of a namesake: fine once that one was
    // ruled out, not when it is missing from the list.
    let is_marked = read(&only.title).is_marked;
    let is_reused = REUSED_NAMES.contains(&name.words.join(" ").as_str());
    if (is_marked || is_reused) && !(is_marked && has_ruled_out) {
        return Pick::Unclear;
    }
    let is_little_known = only
        .reviews
        .is_some_and(|reviews| reviews < KNOWN_GAME_REVIEWS);
    if wanted.platform != Platform::Pc && (is_little_known || only.year().is_none()) {
        return Pick::Unclear;
    }
    Pick::Certain(place)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wanted(title: &str, platform: Platform) -> Wanted {
        Wanted {
            title: title.to_owned(),
            platform,
            year: None,
            steam_app: None,
        }
    }

    fn game(id: u64, title: &str, year: i32) -> Candidate {
        Candidate {
            id,
            title: title.to_owned(),
            years: vec![year],
            is_game: true,
            is_on_platform: false,
            reviews: Some(5000),
        }
    }

    #[test]
    fn a_remake_is_never_taken_for_the_first_game() {
        // As Steam lists them.
        let evil = [
            game(2050650, "Resident Evil 4", 2023),
            game(254700, "Resident Evil 4 (2005)", 2014),
        ];
        for platform in [Platform::Pc, Platform::Switch, Platform::Ps4] {
            assert_eq!(
                pick(&wanted("Resident Evil 4", platform), &evil),
                Pick::Unclear
            );
        }
        let old = wanted("Resident Evil 4 (2005)", Platform::Pc);
        assert_eq!(pick(&old, &evil), Pick::Certain(1));
        let folder = Wanted {
            year: Some(2023),
            ..wanted("Resident Evil 4", Platform::Pc)
        };
        assert_eq!(pick(&folder, &evil), Pick::Certain(0));
        // The remake came out long after the GameCube.
        let cube = wanted("Resident Evil 4", Platform::GameCube);
        assert_eq!(pick(&cube, &evil), Pick::Certain(1));
        assert_eq!(pick(&cube, &evil[..1]), Pick::Unclear);

        let space = [
            game(1693980, "Dead Space", 2023),
            game(1238060, "Dead Space™ 3", 2013),
            game(47780, "Dead Space™ 2", 2011),
            game(17470, "Dead Space (2008)", 2008),
        ];
        assert_eq!(
            pick(&wanted("Dead Space", Platform::Ps3), &space),
            Pick::Certain(3)
        );
        assert_eq!(
            pick(&wanted("Dead Space 2", Platform::Ps3), &space),
            Pick::Certain(2)
        );
        assert_eq!(
            pick(&wanted("Dead Space", Platform::Pc), &space),
            Pick::Unclear
        );
        let remake_only = &space[..1];
        assert_eq!(
            pick(&wanted("Dead Space", Platform::Ps3), remake_only),
            Pick::Unclear
        );
    }

    #[test]
    fn a_sequel_is_never_taken_for_the_first_game() {
        let hades = [
            game(1145350, "Hades II", 2025),
            game(1145360, "Hades", 2020),
        ];
        assert_eq!(
            pick(&wanted("Hades", Platform::Switch), &hades),
            Pick::Certain(1)
        );
        assert_eq!(
            pick(&wanted("Hades 2", Platform::Pc), &hades),
            Pick::Certain(0)
        );
        assert_eq!(
            pick(&wanted("Hades", Platform::Pc), &hades[..1]),
            Pick::Unknown
        );
        let mario = [game(1, "Portal 2", 2011), game(2, "Portal Knights", 2017)];
        assert_eq!(pick(&wanted("Portal", Platform::Pc), &mario), Pick::Unknown);
        let fantasy = [game(1462040, "FINAL FANTASY VII REMAKE INTERGRADE", 2022)];
        assert_eq!(
            pick(&wanted("Final Fantasy VII", Platform::Ps1), &fantasy),
            Pick::Unknown
        );
    }

    #[test]
    fn a_name_two_games_share_needs_a_year() {
        let prey = [game(480490, "Prey", 2017)];
        for platform in [Platform::Pc, Platform::Xbox360] {
            assert_eq!(pick(&wanted("Prey", platform), &prey), Pick::Unclear);
        }
        let dated = Wanted {
            year: Some(2017),
            ..wanted("Prey", Platform::Pc)
        };
        assert_eq!(pick(&dated, &prey), Pick::Certain(0));
        let other_year = Wanted {
            year: Some(2006),
            ..wanted("Prey", Platform::Pc)
        };
        assert_eq!(pick(&other_year, &prey), Pick::Unclear);
        let classic = [game(1, "Star Wars: Battlefront 2 (Classic, 2005)", 2009)];
        assert!(is_same(&classic[0].title, "STAR WARS Battlefront II"));
        assert_eq!(classic[0].year(), Some(2005));
        assert!(!is_same("Mega Man X", "Mega Man 10"));
    }

    #[test]
    fn an_unknown_namesake_does_not_speak_for_a_console_game() {
        let mut small = game(1, "Splat Party", 2021);
        small.reviews = Some(12);
        assert_eq!(
            pick(&wanted("Splat Party", Platform::Switch), &[small.clone()]),
            Pick::Unclear
        );
        assert_eq!(
            pick(&wanted("Splat Party", Platform::Pc), &[small.clone()]),
            Pick::Certain(0)
        );
        small.is_on_platform = true;
        assert_eq!(
            pick(&wanted("Splat Party", Platform::Switch), &[small.clone()]),
            Pick::Certain(0)
        );
        small.is_game = false;
        assert_eq!(
            pick(&wanted("Splat Party", Platform::Pc), &[small]),
            Pick::Unknown
        );
    }

    #[test]
    fn reads_years_in_brackets_only() {
        assert_eq!(year_in_brackets("Dead Space (2008) [FitGirl]"), Some(2008));
        assert_eq!(year_in_brackets("Zelda (USA) (Rev 1)"), None);
        assert_eq!(year_in_brackets("Cyberpunk 2077"), None);
        assert_eq!(read("Cyberpunk 2077").year, None);
        assert_eq!(read("Ys (Demo)").base, "Ys (Demo)");
    }
}
