//! Reads release names the way Sonarr reads episode releases: the game's
//! title first, then markers (version, edition, platform, language, group).
//! A release is rejected for any sign that it is not the full game asked
//! for, on the platform asked for; the rest are scored.

use std::collections::HashSet;
use std::sync::LazyLock;

use patina_core::acquisition::ReleaseRejection;
use patina_core::platform::Platform;

/// What the owner approved.
#[derive(Debug, Clone)]
pub struct Wanted {
    pub title: String,
    pub platform: Platform,
}

/// A release as a search source lists it.
#[derive(Debug, Clone, Default)]
pub struct Listing {
    pub title: String,
    pub size_bytes: Option<u64>,
    pub seeders: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verdict {
    pub score: i32,
    pub rejections: Vec<ReleaseRejection>,
    /// The version the name carries, for ranking newer builds first.
    pub version: Option<Vec<u32>>,
}

impl Verdict {
    pub fn is_accepted(&self) -> bool {
        self.rejections.is_empty()
    }
}

/// Languages accepted without a multi-language marker.
const ACCEPTED_LANGUAGES: &[Language] = &[Language::English, Language::French];

const SCORE_PER_SEEDER_LOG: f64 = 8.0;
const SEEDER_SCORE_CAP: u32 = 500;
const SCORE_GOG: i32 = 25;
const SCORE_SCENE: i32 = 15;
const SCORE_REPACK_GROUP: i32 = 10;
const SCORE_INCLUDES_EXTRAS: i32 = 5;
const SCORE_PROPER: i32 = 3;
const SCORE_GOOD_REGION: i32 = 5;
const PENALTY_SUBTITLE_OMITTED: i32 = -10;
const PENALTY_NO_PLATFORM_MARKER: i32 = -15;
const PENALTY_JAPAN_ONLY: i32 = -20;
const MIB: u64 = 1024 * 1024;
const GIB: u64 = 1024 * MIB;

#[derive(Debug, Clone, PartialEq, Eq)]
struct Token {
    text: String,
    is_in_brackets: bool,
}

/// Lowercase, accents folded, so "Pokémon" matches "Pokemon".
fn fold(character: char) -> Option<&'static str> {
    Some(match character {
        'à' | 'á' | 'â' | 'ä' | 'ã' | 'å' => "a",
        'ç' => "c",
        'è' | 'é' | 'ê' | 'ë' => "e",
        'ì' | 'í' | 'î' | 'ï' => "i",
        'ñ' => "n",
        'ò' | 'ó' | 'ô' | 'ö' | 'õ' | 'ø' => "o",
        'ù' | 'ú' | 'û' | 'ü' => "u",
        'ý' | 'ÿ' => "y",
        'œ' => "oe",
        'æ' => "ae",
        'ß' => "ss",
        _ => return None,
    })
}

/// Roman numerals as digits, on both sides, so "VII" matches "7". `I`, `V`
/// and `X` stay letters: they are too often words or titles ("Mega Man X").
fn roman(token: &str) -> Option<&'static str> {
    Some(match token {
        "ii" => "2",
        "iii" => "3",
        "iv" => "4",
        "vi" => "6",
        "vii" => "7",
        "viii" => "8",
        _ => return None,
    })
}

/// Splits a name into words. Dotted versions (`v1.4.0`, `1.4.0` in a name
/// with spaces) stay one token, so they never look like a sequel number.
fn tokenize(name: &str) -> Vec<Token> {
    let uses_dots_as_spaces = !name.contains(' ');
    let characters: Vec<char> = name.chars().collect();
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut depth = 0_u32;
    let mut index = 0;
    let push = |current: &mut String, tokens: &mut Vec<Token>, depth: u32| {
        if current.is_empty() {
            return;
        }
        let text = roman(current).map_or_else(|| current.clone(), str::to_owned);
        tokens.push(Token {
            text,
            is_in_brackets: depth > 0,
        });
        current.clear();
    };
    while index < characters.len() {
        let character = characters[index];
        let next = characters.get(index + 1).copied();
        let is_version_dot = character == '.'
            && next.is_some_and(|next| next.is_ascii_digit())
            && current
                .chars()
                .last()
                .is_some_and(|last| last.is_ascii_digit())
            && (!uses_dots_as_spaces || current.starts_with('v'));
        if is_version_dot {
            current.push('.');
        } else if character == '\'' || character == '\u{2019}' {
            // "Assassin's" reads as "assassins".
        } else if character == '&' {
            push(&mut current, &mut tokens, depth);
            tokens.push(Token {
                text: "and".to_owned(),
                is_in_brackets: depth > 0,
            });
        } else if character == '+' {
            // "Celeste + 3 DLC": what follows comes with the game.
            push(&mut current, &mut tokens, depth);
            tokens.push(Token {
                text: "plus".to_owned(),
                is_in_brackets: depth > 0,
            });
        } else if character.is_alphanumeric() {
            let lower: String = character.to_lowercase().collect();
            for lowered in lower.chars() {
                match fold(lowered) {
                    Some(folded) => current.push_str(folded),
                    None if lowered.is_ascii_alphanumeric() => current.push(lowered),
                    // Other scripts are kept as they are.
                    None => current.push(lowered),
                }
            }
        } else {
            push(&mut current, &mut tokens, depth);
            match character {
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => depth = depth.saturating_sub(1),
                _ => {}
            }
        }
        index += 1;
    }
    push(&mut current, &mut tokens, depth);
    tokens
}

pub fn words(name: &str) -> Vec<String> {
    let mut words: Vec<String> = tokenize(name).into_iter().map(|token| token.text).collect();
    if words.first().is_some_and(|word| word == "the") {
        words.remove(0);
    }
    words
}

/// A version token: `v1.4`, `v1`, `1.4.0` or `build` numbers.
fn version_of(token: &str) -> Option<Vec<u32>> {
    let digits = token.strip_prefix('v').unwrap_or(token);
    if !digits.contains('.') && !token.starts_with('v') {
        return None;
    }
    let parts: Option<Vec<u32>> = digits.split('.').map(|part| part.parse().ok()).collect();
    parts.filter(|parts| !parts.is_empty())
}

fn is_year(token: &str) -> bool {
    token.len() == 4
        && token
            .parse::<u32>()
            .is_ok_and(|year| (1970..=2099).contains(&year))
}

macro_rules! word_set {
    ($($word:literal),* $(,)?) => {
        LazyLock::new(|| [$($word),*].into_iter().collect())
    };
}

static EDITION_WORDS: LazyLock<HashSet<&'static str>> = word_set![
    "edition",
    "deluxe",
    "ultimate",
    "goty",
    "complete",
    "definitive",
    "gold",
    "premium",
    "standard",
    "special",
    "collectors",
    "anniversary",
    "enhanced",
    "directors",
    "cut",
    "extended",
    "legendary",
    "digital",
    "bundle",
    "royal",
    "redux",
    "final",
    "game",
    "of",
    "year",
    "hd",
    "uncut",
    "limited",
    "classic",
    "launch",
    "day",
    "one",
    "season",
    "pass",
];
/// Words that change which game it is when the request did not name them.
static DIFFERENT_PRODUCT_WORDS: LazyLock<HashSet<&'static str>> = word_set![
    "remastered",
    "remaster",
    "remake",
    "reloaded",
    "demake",
    "prologue",
    "demo"
];
static MARKER_WORDS: LazyLock<HashSet<&'static str>> = word_set![
    "incl",
    "including",
    "with",
    "plus",
    "all",
    "full",
    "repack",
    "proper",
    "internal",
    "readnfo",
    "nfofix",
    "dirfix",
    "multi",
    "build",
    "cracked",
    "crack",
    "portable",
    "preinstalled",
    "pre",
    "installed",
    "pc",
    "win",
    "win64",
    "win32",
    "x64",
    "x86",
    "windows",
    "gog",
    "steam",
    "steamrip",
    "drm",
    "free",
    "drmfree",
    "iso",
    "rip",
    "update",
    "upd",
    "dlc",
    "dlcs",
    "base",
    "nsp",
    "xci",
    "nsz",
    "xcz",
    "cia",
    "rvz",
    "wbfs",
    "chd",
    "pkg",
    "cso",
    "rom",
    "fix",
    "hotfix",
    "patch",
    "vr",
    "early",
    "access",
    "beta",
    "netplay",
    "online",
    "eng",
    "english",
    "native",
    "scene",
    "p2p",
    "selective",
    "download",
    "rld",
    "mr",
    "rus",
];
static SCENE_GROUPS: LazyLock<HashSet<&'static str>> = word_set![
    "codex",
    "plaza",
    "cpy",
    "skidrow",
    "reloaded",
    "flt",
    "fairlight",
    "tenoke",
    "rune",
    "doge",
    "empress",
    "razor1911",
    "hoodlum",
    "tinyiso",
    "darksiders",
    "prophet",
    "ali213",
    "simplex",
    "goldberg",
    "venom",
    "suxxors",
    "i_know",
    "chronos",
    "bat",
    "vrex",
    "ddumbs",
    "rzr",
    "skidrowrel",
    "hi2u",
    "unleashed",
    "delight",
    "tsc",
    "ven0m",
    "anomaly",
    "bigfoot",
    "venlo",
    "postmortem",
    "superpsx",
    "bitbusters",
    "lightforce",
    "suxxor",
];
static REPACK_GROUPS: LazyLock<HashSet<&'static str>> = word_set![
    "fitgirl",
    "dodi",
    "elamigos",
    "kaos",
    "xatab",
    "masquerade",
    "darckrepacks",
    "gogrepack",
    "steamrip",
    "corepack",
    "chovka",
    "decepticon",
];
static VIDEO_WORDS: LazyLock<HashSet<&'static str>> = word_set![
    "1080p",
    "720p",
    "2160p",
    "480p",
    "x264",
    "x265",
    "h264",
    "h265",
    "hevc",
    "bluray",
    "bdrip",
    "webrip",
    "hdtv",
    "dvdrip",
    "gameplay",
    "trailer",
    "speedrun",
    "walkthrough",
    "longplay",
    "cinematic",
    "movie",
    "documentary",
];
static NOT_A_GAME_WORDS: LazyLock<HashSet<&'static str>> = word_set![
    "ost",
    "soundtrack",
    "flac",
    "mp3",
    "artbook",
    "wallpaper",
    "wallpapers",
    "guide",
    "manual",
    "comic",
    "comics",
    "novel",
    "ebook",
    "epub",
    "pdf",
    "audiobook",
    "poster",
];
static TRAINER_WORDS: LazyLock<HashSet<&'static str>> = word_set![
    "trainer",
    "trainers",
    "cheat",
    "cheats",
    "cheattable",
    "savegame",
    "savefile"
];
static CRACK_ONLY_WORDS: LazyLock<HashSet<&'static str>> = word_set![
    "crackfix",
    "keygen",
    "unlocker",
    "nocd",
    "crackonly",
    "loader",
    "activator",
    "emulator",
    "steamless",
    "bypass",
];
static PACK_WORDS: LazyLock<HashSet<&'static str>> = word_set![
    "romset",
    "romsets",
    "1g1r",
    "fullset",
    "megapack",
    "collection",
    "compilation",
    "anthology",
    "trilogy",
];
static OTHER_SYSTEM_WORDS: LazyLock<HashSet<&'static str>> = word_set![
    "macos", "mac", "osx", "linux", "android", "apk", "ios", "ipa", "ubuntu", "steamos",
];
static SUSPICIOUS_WORDS: LazyLock<HashSet<&'static str>> = word_set![
    "password",
    "passworded",
    "survey",
    "exe",
    "scr",
    "bat",
    "lnk",
    "msi",
    "vbs"
];
static UPDATE_WORDS: LazyLock<HashSet<&'static str>> =
    word_set!["update", "upd", "patch", "hotfix"];
static INCLUSION_WORDS: LazyLock<HashSet<&'static str>> =
    word_set!["incl", "including", "with", "plus", "all", "and", "base"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Language {
    English,
    French,
    German,
    Spanish,
    Italian,
    Russian,
    Polish,
    Portuguese,
    Japanese,
    Chinese,
    Korean,
    Multi,
}

/// Full language words count anywhere; short codes only in brackets, where
/// "(En,Fr,De)" lists languages and not words of a title.
fn language_of(token: &Token) -> Option<Language> {
    let text = token.text.as_str();
    if text.starts_with("multi")
        && text[5..]
            .chars()
            .all(|character| character.is_ascii_digit())
    {
        return Some(Language::Multi);
    }
    let language = match text {
        "english" | "eng" => Language::English,
        "french" | "truefrench" | "vf" | "vff" | "vostfr" | "fre" => Language::French,
        "german" | "deutsch" | "ger" | "deu" => Language::German,
        "spanish" | "spa" | "esp" | "espanol" => Language::Spanish,
        "italian" | "ita" => Language::Italian,
        "russian" | "rus" => Language::Russian,
        "polish" | "pol" => Language::Polish,
        "portuguese" | "ptbr" | "por" => Language::Portuguese,
        "japanese" => Language::Japanese,
        "chinese" | "chs" | "cht" => Language::Chinese,
        "korean" => Language::Korean,
        "en" if token.is_in_brackets => Language::English,
        "fr" if token.is_in_brackets => Language::French,
        "de" if token.is_in_brackets => Language::German,
        "es" if token.is_in_brackets => Language::Spanish,
        "it" if token.is_in_brackets => Language::Italian,
        "ru" if token.is_in_brackets => Language::Russian,
        "ja" if token.is_in_brackets => Language::Japanese,
        "zh" if token.is_in_brackets => Language::Chinese,
        "ko" if token.is_in_brackets => Language::Korean,
        _ => return None,
    };
    Some(language)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Region {
    Good,
    Japan,
}

fn region_of(token: &Token) -> Option<Region> {
    match token.text.as_str() {
        "usa" | "eur" | "europe" | "pal" | "world" | "ntsc" | "uk" => Some(Region::Good),
        "us" | "eu" if token.is_in_brackets => Some(Region::Good),
        "japan" | "jpn" => Some(Region::Japan),
        "jp" | "j" if token.is_in_brackets => Some(Region::Japan),
        _ => None,
    }
}

/// A platform a marker names; `None` for platforms Patina does not host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PlatformMarker {
    Is(Platform),
    Unsupported,
}

/// The platform markers at `index`, reading two words where a name has two
/// ("Wii U", "Game Boy Advance"). Returns how many tokens it used.
fn platform_at(tokens: &[Token], index: usize) -> Option<(PlatformMarker, usize)> {
    use PlatformMarker::{Is, Unsupported};
    let token = &tokens[index];
    let next = tokens.get(index + 1).map(|token| token.text.as_str());
    let after = tokens.get(index + 2).map(|token| token.text.as_str());
    let in_brackets = token.is_in_brackets;
    let marker = match (token.text.as_str(), next, after) {
        ("wii", Some("u"), _) => return Some((Is(Platform::WiiU), 2)),
        ("game", Some("boy"), Some("advance")) => return Some((Is(Platform::Gba), 3)),
        ("game", Some("boy"), Some("color")) => return Some((Is(Platform::Gbc), 3)),
        ("game", Some("boy"), _) => return Some((Is(Platform::Gb), 2)),
        ("xbox", Some("360"), _) => return Some((Is(Platform::Xbox360), 2)),
        ("xbox", Some("one"), _) => return Some((Unsupported, 2)),
        ("xbox", Some("series"), _) => return Some((Is(Platform::XboxSeries), 2)),
        ("mega", Some("drive"), _) => return Some((Is(Platform::Genesis), 2)),
        ("ps", Some("vita"), _) => return Some((Unsupported, 2)),
        ("super", Some("nintendo"), _) => return Some((Is(Platform::Snes), 2)),
        ("nsw" | "switch" | "nsp" | "xci" | "nsz" | "xcz", _, _) => Is(Platform::Switch),
        ("3ds" | "cia" | "cci", _, _) => Is(Platform::N3ds),
        ("wiiu" | "wua" | "wud" | "wux" | "loadiine", _, _) => Is(Platform::WiiU),
        ("wii" | "wbfs", _, _) => Is(Platform::Wii),
        ("gamecube" | "ngc", _, _) => Is(Platform::GameCube),
        ("gc", _, _) if in_brackets => Is(Platform::GameCube),
        ("nds", _, _) => Is(Platform::Nds),
        ("n64" | "z64" | "v64", _, _) => Is(Platform::N64),
        ("nes" | "famicom", _, _) => Is(Platform::Nes),
        ("snes" | "sfc" | "smc", _, _) => Is(Platform::Snes),
        ("gameboy", _, _) => Is(Platform::Gb),
        ("gb", _, _) if in_brackets => Is(Platform::Gb),
        ("gbc", _, _) => Is(Platform::Gbc),
        ("gba", _, _) => Is(Platform::Gba),
        ("ps1" | "psx" | "psone", _, _) => Is(Platform::Ps1),
        ("ps2", _, _) => Is(Platform::Ps2),
        ("ps3", _, _) => Is(Platform::Ps3),
        ("ps4", _, _) => Is(Platform::Ps4),
        ("ps5", _, _) => Is(Platform::Ps5),
        ("psp", _, _) => Is(Platform::Psp),
        ("x360" | "xbox360", _, _) => Is(Platform::Xbox360),
        ("xsx" | "xbsx", _, _) => Is(Platform::XboxSeries),
        ("genesis" | "megadrive", _, _) => Is(Platform::Genesis),
        ("md", _, _) if in_brackets => Is(Platform::Genesis),
        ("saturn", _, _) => Is(Platform::Saturn),
        ("dreamcast" | "gdi", _, _) => Is(Platform::Dreamcast),
        ("dc", _, _) if in_brackets => Is(Platform::Dreamcast),
        ("pc" | "win64" | "win32" | "windows" | "gog" | "steamrip", _, _) => Is(Platform::Pc),
        ("psvita" | "vita" | "psv" | "xone" | "xb1" | "xboxone" | "stadia", _, _) => Unsupported,
        _ => return None,
    };
    Some((marker, 1))
}

/// The group after the last dash of a scene-style name (`Celeste-PLAZA`).
fn group_of(name: &str) -> Option<String> {
    let (before, suffix) = name.rsplit_once('-')?;
    let suffix = suffix.trim();
    let is_single_word = (2..=20).contains(&suffix.len())
        && suffix
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '_');
    if !is_single_word {
        return None;
    }
    let lower = suffix.to_ascii_lowercase();
    let is_scene_style = !before.contains(' ');
    (is_scene_style
        || SCENE_GROUPS.contains(lower.as_str())
        || REPACK_GROUPS.contains(lower.as_str()))
    .then_some(lower)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TitleMatch {
    Full,
    SubtitleOmitted,
}

/// The release name with bracketed parts and the group removed: where the
/// title is.
fn title_part(name: &str, group: Option<&str>) -> String {
    let without_group = match group {
        Some(_) => name.rsplit_once('-').map_or(name, |(before, _)| before),
        None => name,
    };
    let mut depth = 0_u32;
    let mut text = String::with_capacity(without_group.len());
    for character in without_group.chars() {
        match character {
            '(' | '[' | '{' => {
                depth += 1;
                text.push(' ');
            }
            ')' | ']' | '}' => {
                depth = depth.saturating_sub(1);
                text.push(' ');
            }
            _ if depth == 0 => text.push(character),
            _ => {}
        }
    }
    text
}

/// True when `word`, right after the title, still belongs to the same game.
fn continues_same_game(word: &str, wanted: &[String]) -> bool {
    if DIFFERENT_PRODUCT_WORDS.contains(word) {
        return wanted.iter().any(|wanted_word| wanted_word == word);
    }
    let flag_sets: [&HashSet<&str>; 9] = [
        &MARKER_WORDS,
        &VIDEO_WORDS,
        &NOT_A_GAME_WORDS,
        &TRAINER_WORDS,
        &CRACK_ONLY_WORDS,
        &PACK_WORDS,
        &OTHER_SYSTEM_WORDS,
        &SUSPICIOUS_WORDS,
        &UPDATE_WORDS,
    ];
    version_of(word).is_some()
        || is_year(word)
        || EDITION_WORDS.contains(word)
        || flag_sets.iter().any(|set| set.contains(word))
        || SCENE_GROUPS.contains(word)
        || REPACK_GROUPS.contains(word)
        || language_of(&Token {
            text: word.to_owned(),
            is_in_brackets: false,
        })
        .is_some()
        || region_of(&Token {
            text: word.to_owned(),
            is_in_brackets: false,
        })
        .is_some()
        || platform_at(
            &[Token {
                text: word.to_owned(),
                is_in_brackets: false,
            }],
            0,
        )
        .is_some()
}

/// Whether the title part starts with the wanted title and nothing that
/// makes it another game follows. Platform words before the title
/// ("NSW Celeste") are skipped.
fn match_title(title_words: &[String], wanted: &Wanted) -> Option<(TitleMatch, usize)> {
    let full = words(&wanted.title);
    let main_title = wanted
        .title
        .split([':', '\u{2013}', '\u{2014}'])
        .next()
        .map(str::to_owned)
        .unwrap_or_default();
    let main_title = main_title
        .split(" - ")
        .next()
        .map(words)
        .unwrap_or_default();
    let mut start = 0;
    while start < title_words.len() {
        let token = Token {
            text: title_words[start].clone(),
            is_in_brackets: false,
        };
        let is_lead_marker = platform_at(std::slice::from_ref(&token), 0).is_some()
            && !full
                .first()
                .is_some_and(|first| first == &title_words[start]);
        if !is_lead_marker {
            break;
        }
        start += 1;
    }
    let mut words_after: &[String] = &title_words[start..];
    if words_after.first().is_some_and(|word| word == "the") {
        words_after = &words_after[1..];
    }
    let attempts = [
        (full.as_slice(), TitleMatch::Full),
        (main_title.as_slice(), TitleMatch::SubtitleOmitted),
    ];
    for (wanted_words, kind) in attempts {
        if wanted_words.is_empty()
            || (kind == TitleMatch::SubtitleOmitted && wanted_words.len() == full.len())
        {
            continue;
        }
        if !words_after.starts_with(wanted_words) {
            continue;
        }
        let consumed = title_words.len() - words_after.len() + wanted_words.len();
        match title_words.get(consumed) {
            None => return Some((kind, consumed)),
            Some(next) if continues_same_game(next, &full) => return Some((kind, consumed)),
            // "52 in 1": a pack, rejected as one.
            Some(_)
                if title_words
                    .get(consumed + 1)
                    .is_some_and(|word| word == "in") =>
            {
                return Some((kind, consumed));
            }
            // A named edition: "Voidheart Edition", "Royal Edition".
            Some(_)
                if title_words[consumed + 1..]
                    .iter()
                    .take(2)
                    .any(|word| word == "edition") =>
            {
                return Some((kind, consumed));
            }
            Some(_) => {}
        }
    }
    None
}

/// Smallest and largest believable size of one game on a platform.
fn size_bounds(platform: Platform) -> (u64, u64) {
    match platform {
        Platform::Pc => (20 * MIB, 400 * GIB),
        Platform::Switch => (16 * MIB, 64 * GIB),
        Platform::N3ds => (8 * MIB, 8 * GIB),
        Platform::WiiU => (100 * MIB, 50 * GIB),
        Platform::GameCube => (10 * MIB, 2 * GIB),
        Platform::Wii => (20 * MIB, 9 * GIB),
        Platform::Nds => (MIB, 512 * MIB),
        Platform::N64 => (MIB, 128 * MIB),
        Platform::Nes => (8 * 1024, 16 * MIB),
        Platform::Snes => (64 * 1024, 16 * MIB),
        Platform::Gb | Platform::Gbc => (16 * 1024, 16 * MIB),
        Platform::Gba => (64 * 1024, 64 * MIB),
        Platform::Ps1 => (5 * MIB, 3 * GIB),
        Platform::Ps2 => (20 * MIB, 9 * GIB),
        Platform::Ps3 => (50 * MIB, 60 * GIB),
        Platform::Ps4 => (100 * MIB, 250 * GIB),
        Platform::Ps5 => (100 * MIB, 300 * GIB),
        Platform::Psp => (5 * MIB, 2 * GIB),
        Platform::Xbox360 => (50 * MIB, 16 * GIB),
        Platform::XboxSeries => (100 * MIB, 300 * GIB),
        Platform::Genesis => (64 * 1024, 16 * MIB),
        Platform::Saturn => (10 * MIB, 3 * GIB),
        Platform::Dreamcast => (10 * MIB, 3 * GIB),
    }
}

/// True when the word at `index` follows "incl", "with", "+", "all" and
/// the like: extras included with the game, not sold alone.
fn is_included(words: &[&str], index: usize) -> bool {
    let start = index.saturating_sub(3);
    words[start..index]
        .iter()
        .any(|word| INCLUSION_WORDS.contains(word))
}

pub fn evaluate(wanted: &Wanted, listing: &Listing) -> Verdict {
    let mut rejections = Vec::new();
    let mut score = 0_i32;
    let name = listing.title.trim();
    let group = group_of(name);
    let title_words: Vec<String> = tokenize(&title_part(name, group.as_deref()))
        .into_iter()
        .map(|token| token.text)
        .collect();
    let mut title_match = match_title(&title_words, wanted);
    if title_match.is_none() && group.is_some() {
        // A dash inside the title ("Spider-Man") is not a group.
        let whole: Vec<String> = tokenize(&title_part(name, None))
            .into_iter()
            .map(|token| token.text)
            .collect();
        title_match = match_title(&whole, wanted);
    }
    let wanted_words: HashSet<String> = words(&wanted.title).into_iter().collect();

    // Markers come from everything except the title itself.
    let tokens = tokenize(name);
    let title_length = title_match.map_or(0, |(_, length)| length);
    let mut title_seen = 0;
    let markers: Vec<&Token> = tokens
        .iter()
        .filter(|token| {
            if !token.is_in_brackets && title_seen < title_length {
                title_seen += 1;
                return false;
            }
            !wanted_words.contains(&token.text)
        })
        .collect();
    let marker_words: Vec<&str> = markers.iter().map(|token| token.text.as_str()).collect();

    match title_match {
        None => rejections.push(ReleaseRejection::DifferentGame),
        Some((TitleMatch::SubtitleOmitted, _)) => score += PENALTY_SUBTITLE_OMITTED,
        Some((TitleMatch::Full, _)) => {}
    }

    let mut platforms = HashSet::new();
    let mut has_unsupported_platform = false;
    let owned: Vec<Token> = markers.iter().map(|token| (*token).clone()).collect();
    let mut index = 0;
    while index < owned.len() {
        match platform_at(&owned, index) {
            Some((PlatformMarker::Is(platform), used)) => {
                platforms.insert(platform);
                index += used;
            }
            Some((PlatformMarker::Unsupported, used)) => {
                has_unsupported_platform = true;
                index += used;
            }
            None => index += 1,
        }
    }
    // Wii discs are GameCube-sized formats too; a Wii U name says "Wii U".
    let is_platform_named = platforms.contains(&wanted.platform);
    if (!platforms.is_empty() || has_unsupported_platform) && !is_platform_named {
        rejections.push(ReleaseRejection::WrongPlatform);
    }
    if platforms.is_empty() && !has_unsupported_platform && wanted.platform != Platform::Pc {
        score += PENALTY_NO_PLATFORM_MARKER;
    }

    let has = |set: &HashSet<&str>| marker_words.iter().any(|word| set.contains(word));
    for (position, word) in marker_words.iter().enumerate() {
        if UPDATE_WORDS.contains(word) && !is_included(&marker_words, position) {
            push_once(&mut rejections, ReleaseRejection::UpdateOnly);
        }
        if (*word == "dlc" || *word == "dlcs" || *word == "expansion")
            && !is_included(&marker_words, position)
        {
            push_once(&mut rejections, ReleaseRejection::DlcOnly);
        }
    }
    if marker_words
        .windows(2)
        .any(|pair| pair == ["season", "pass"])
        && !marker_words
            .iter()
            .any(|word| INCLUSION_WORDS.contains(word))
    {
        push_once(&mut rejections, ReleaseRejection::DlcOnly);
    }
    if has(&TRAINER_WORDS) {
        rejections.push(ReleaseRejection::Trainer);
    }
    let is_crack_only = has(&CRACK_ONLY_WORDS)
        || marker_words
            .windows(2)
            .any(|pair| matches!(pair, ["crack" | "fix", "only"] | ["no", "cd"]));
    if is_crack_only {
        rejections.push(ReleaseRejection::CrackOnly);
    }
    if has(&NOT_A_GAME_WORDS) || marker_words.windows(2).any(|pair| pair == ["art", "book"]) {
        rejections.push(ReleaseRejection::NotAGame);
    }
    if has(&VIDEO_WORDS) || marker_words.windows(2).any(|pair| pair == ["web", "dl"]) {
        rejections.push(ReleaseRejection::Video);
    }
    let is_pack = has(&PACK_WORDS)
        || marker_words.windows(2).any(|pair| {
            matches!(
                pair,
                ["full" | "complete", "set"] | ["mega" | "games" | "game", "pack"]
            )
        })
        || marker_words.windows(3).any(|triple| {
            triple[1] == "in" && triple[0].parse::<u32>().is_ok() && triple[2] == "1"
        });
    if is_pack {
        rejections.push(ReleaseRejection::Pack);
    }
    if wanted.platform == Platform::Pc && has(&OTHER_SYSTEM_WORDS) {
        rejections.push(ReleaseRejection::WrongOperatingSystem);
    }
    let lower_name = name.to_lowercase();
    let has_executable_extension = [".exe", ".scr", ".bat", ".lnk", ".msi", ".vbs", ".zipx"]
        .iter()
        .any(|extension| lower_name.ends_with(extension));
    if has(&SUSPICIOUS_WORDS) || has_executable_extension {
        rejections.push(ReleaseRejection::Suspicious);
    }

    let languages: Vec<Language> = markers
        .iter()
        .filter_map(|token| language_of(token))
        .collect();
    let is_language_ok = languages.is_empty()
        || languages
            .iter()
            .any(|language| *language == Language::Multi || ACCEPTED_LANGUAGES.contains(language));
    if !is_language_ok {
        rejections.push(ReleaseRejection::ForeignLanguage);
    }

    if wanted.platform != Platform::Pc {
        let regions: Vec<Region> = markers
            .iter()
            .filter_map(|token| region_of(token))
            .collect();
        let has_english = languages.contains(&Language::English);
        if regions.contains(&Region::Good) {
            score += SCORE_GOOD_REGION;
        } else if regions.contains(&Region::Japan) && !has_english {
            score += PENALTY_JAPAN_ONLY;
        }
    }

    if let Some(size) = listing.size_bytes {
        let (smallest, largest) = size_bounds(wanted.platform);
        if size < smallest {
            rejections.push(ReleaseRejection::TooSmall);
        } else if size > largest {
            rejections.push(ReleaseRejection::TooLarge);
        }
    }
    match listing.seeders {
        Some(0) => rejections.push(ReleaseRejection::NoSeeders),
        Some(seeders) => {
            let capped = f64::from(seeders.min(SEEDER_SCORE_CAP));
            // Rounded down on purpose: the score only ranks releases.
            #[allow(clippy::cast_possible_truncation)]
            {
                score += ((capped + 1.0).ln() * SCORE_PER_SEEDER_LOG) as i32;
            }
        }
        None => {}
    }

    let group_word = group.as_deref();
    let is_from =
        |set: &HashSet<&str>| group_word.is_some_and(|group| set.contains(group)) || has(set);
    if marker_words.contains(&"gog") || group_word == Some("gog") {
        score += SCORE_GOG;
    } else if is_from(&SCENE_GROUPS) {
        score += SCORE_SCENE;
    } else if is_from(&REPACK_GROUPS) {
        score += SCORE_REPACK_GROUP;
    }
    let includes_extras = marker_words.iter().enumerate().any(|(position, word)| {
        (*word == "dlc" || *word == "dlcs" || UPDATE_WORDS.contains(word))
            && is_included(&marker_words, position)
    }) || marker_words
        .iter()
        .any(|word| matches!(*word, "goty" | "complete" | "definitive" | "ultimate"));
    if includes_extras {
        score += SCORE_INCLUDES_EXTRAS;
    }
    if marker_words.contains(&"proper") {
        score += SCORE_PROPER;
    }

    let version = tokens.iter().find_map(|token| version_of(&token.text));
    Verdict {
        score,
        rejections,
        version,
    }
}

fn push_once(rejections: &mut Vec<ReleaseRejection>, rejection: ReleaseRejection) {
    if !rejections.contains(&rejection) {
        rejections.push(rejection);
    }
}

/// Score bonus for the newest version among accepted releases.
pub const SCORE_NEWEST_VERSION: i32 = 10;

/// Adds the newest-version bonus, then returns the index of the best
/// accepted release: highest score, then most seeders.
pub fn pick_best(listings: &[Listing], verdicts: &mut [Verdict]) -> Option<usize> {
    let newest = verdicts
        .iter()
        .filter(|verdict| verdict.is_accepted())
        .filter_map(|verdict| verdict.version.clone())
        .max();
    if let Some(newest) = newest {
        for verdict in verdicts.iter_mut() {
            if verdict.is_accepted() && verdict.version.as_ref() == Some(&newest) {
                verdict.score += SCORE_NEWEST_VERSION;
            }
        }
    }
    verdicts
        .iter()
        .enumerate()
        .filter(|(_, verdict)| verdict.is_accepted())
        .max_by_key(|(index, verdict)| (verdict.score, listings[*index].seeders.unwrap_or(0)))
        .map(|(index, _)| index)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ReleaseRejection as R;

    fn wanted(title: &str, platform: Platform) -> Wanted {
        Wanted {
            title: title.to_owned(),
            platform,
        }
    }

    fn listing(title: &str) -> Listing {
        Listing {
            title: title.to_owned(),
            size_bytes: None,
            seeders: Some(20),
        }
    }

    fn rejections(wanted: &Wanted, title: &str) -> Vec<ReleaseRejection> {
        evaluate(wanted, &listing(title)).rejections
    }

    #[test]
    fn accepts_the_usual_ways_a_pc_game_is_named() {
        let celeste = wanted("Celeste", Platform::Pc);
        for name in [
            "Celeste-PLAZA",
            "Celeste.v1.4.0.0-GOG",
            "Celeste (v1.4.0.0) [FitGirl Repack]",
            "Celeste v1.4.0.0 [GOG]",
            "Celeste-SiMPLEX",
            "Celeste [DODI Repack]",
            "Celeste.MULTi10-ElAmigos",
            "Celeste Build 12345 (Portable)",
            "Celeste [PC] [MULTI]",
            "The Celeste-CODEX",
        ] {
            assert_eq!(rejections(&celeste, name), Vec::<R>::new(), "{name}");
        }
    }

    #[test]
    fn rejects_other_games_that_share_the_title() {
        let hollow_knight = wanted("Hollow Knight", Platform::Pc);
        assert_eq!(
            rejections(&hollow_knight, "Hollow Knight Silksong-RUNE"),
            [R::DifferentGame]
        );
        assert_eq!(
            rejections(&hollow_knight, "Hollow.Knight.Voidheart.Edition-GOG"),
            Vec::<R>::new()
        );
        let celeste = wanted("Celeste", Platform::Pc);
        assert_eq!(rejections(&celeste, "Celeste 2-TENOKE"), [R::DifferentGame]);
        assert_eq!(
            rejections(&celeste, "Celeste Classic-PLAZA"),
            Vec::<R>::new()
        );
        assert_eq!(
            rejections(&celeste, "Not Celeste-PLAZA"),
            [R::DifferentGame]
        );
        let ori = wanted("Ori and the Blind Forest", Platform::Pc);
        assert_eq!(
            rejections(&ori, "Ori and the Will of the Wisps-CODEX"),
            [R::DifferentGame]
        );
        let dead_space = wanted("Dead Space", Platform::Pc);
        assert_eq!(
            rejections(&dead_space, "Dead Space Remake-EMPRESS"),
            [R::DifferentGame]
        );
        assert_eq!(
            rejections(&dead_space, "Dead.Space.Remastered-FLT"),
            [R::DifferentGame]
        );
        assert_eq!(
            rejections(&dead_space, "Dead Space 2-RELOADED"),
            [R::DifferentGame]
        );
        let remake = wanted("Dead Space Remake", Platform::Pc);
        assert_eq!(
            rejections(&remake, "Dead Space Remake-EMPRESS"),
            Vec::<R>::new()
        );
    }

    #[test]
    fn reads_subtitles_numerals_accents_and_apostrophes() {
        let witcher = wanted("The Witcher 3: Wild Hunt", Platform::Pc);
        assert!(evaluate(&witcher, &listing("The.Witcher.3.Wild.Hunt.GOTY-GOG")).is_accepted());
        let short = evaluate(&witcher, &listing("The Witcher 3 [GOG]"));
        assert!(short.is_accepted());
        let full = evaluate(&witcher, &listing("The Witcher 3 Wild Hunt [GOG]"));
        assert!(full.score > short.score, "the full title ranks first");
        let seven = wanted("Final Fantasy VII", Platform::Pc);
        assert!(evaluate(&seven, &listing("Final.Fantasy.7-RELOADED")).is_accepted());
        let pokemon = wanted("Pokémon Emerald", Platform::Gba);
        assert!(evaluate(&pokemon, &listing("Pokemon Emerald (USA, Europe) [GBA]")).is_accepted());
        let creed = wanted("Assassin's Creed", Platform::Pc);
        assert!(evaluate(&creed, &listing("Assassins.Creed.Directors.Cut-RELOADED")).is_accepted());
        let spider = wanted("Marvel's Spider-Man Remastered", Platform::Pc);
        assert!(evaluate(&spider, &listing("Marvels.Spider-Man.Remastered-FLT")).is_accepted());
        let mega_man = wanted("Mega Man X", Platform::Snes);
        assert!(evaluate(&mega_man, &listing("Mega Man X (USA) [SNES]")).is_accepted());
        assert_eq!(
            rejections(&mega_man, "Mega Man 10 (USA) [SNES]"),
            [R::DifferentGame]
        );
    }

    #[test]
    fn rejects_updates_dlc_and_extras_sold_alone() {
        let celeste = wanted("Celeste", Platform::Pc);
        assert_eq!(
            rejections(&celeste, "Celeste.Update.v1.4.0.4-PLAZA"),
            [R::UpdateOnly]
        );
        assert_eq!(rejections(&celeste, "Celeste Patch v1.2"), [R::UpdateOnly]);
        assert_eq!(
            rejections(&celeste, "Celeste.Farewell.DLC-PLAZA"),
            [R::DifferentGame, R::DlcOnly]
        );
        assert_eq!(
            rejections(&celeste, "Celeste DLC Unlocker"),
            [R::DlcOnly, R::CrackOnly]
        );
        assert_eq!(
            rejections(&celeste, "Celeste Season Pass-CODEX"),
            [R::DlcOnly]
        );
        assert_eq!(
            rejections(&celeste, "Celeste.Incl.Update.5-PLAZA"),
            Vec::<R>::new()
        );
        assert_eq!(
            rejections(&celeste, "Celeste + All DLCs [FitGirl Repack]"),
            Vec::<R>::new()
        );
        assert_eq!(
            rejections(&celeste, "Celeste v1.4 + 3 DLC (GOG)"),
            Vec::<R>::new()
        );
        assert_eq!(rejections(&celeste, "Celeste Trainer +12"), [R::Trainer]);
        assert_eq!(
            rejections(&celeste, "Celeste.Crackfix-PLAZA"),
            [R::CrackOnly]
        );
        assert_eq!(rejections(&celeste, "Celeste Crack Only"), [R::CrackOnly]);
        assert_eq!(
            rejections(&celeste, "Celeste Original Soundtrack (FLAC)"),
            [R::DifferentGame, R::NotAGame]
        );
        assert_eq!(rejections(&celeste, "Celeste OST MP3"), [R::NotAGame]);
        assert_eq!(
            rejections(&celeste, "Celeste Gameplay 1080p x264"),
            [R::Video]
        );
        assert_eq!(
            rejections(&celeste, "Celeste.MacOS-GOG"),
            [R::WrongOperatingSystem]
        );
        assert_eq!(
            rejections(&celeste, "Celeste Linux Native"),
            [R::WrongOperatingSystem]
        );
        assert_eq!(rejections(&celeste, "Celeste.exe"), [R::Suspicious]);
        assert_eq!(
            rejections(&celeste, "Celeste [password in txt]"),
            [R::Suspicious]
        );
    }

    #[test]
    fn a_title_word_is_never_a_marker() {
        let trainer = wanted("Train Sim World", Platform::Pc);
        assert!(evaluate(&trainer, &listing("Train.Sim.World-CODEX")).is_accepted());
        let patch = wanted("Patch Quest", Platform::Pc);
        assert!(evaluate(&patch, &listing("Patch Quest-TENOKE")).is_accepted());
        let collection = wanted("The Master Chief Collection", Platform::Pc);
        assert!(
            evaluate(
                &collection,
                &listing("Halo The Master Chief Collection-EMPRESS")
            )
            .rejections
                == [R::DifferentGame]
        );
        assert!(
            evaluate(&collection, &listing("The Master Chief Collection-EMPRESS")).is_accepted()
        );
        let sports = wanted("Wii Sports", Platform::Wii);
        assert!(evaluate(&sports, &listing("Wii Sports (USA) [WBFS]")).is_accepted());
    }

    #[test]
    fn checks_the_platform() {
        let celeste = wanted("Celeste", Platform::Switch);
        assert!(evaluate(&celeste, &listing("Celeste [NSP]")).is_accepted());
        assert!(evaluate(&celeste, &listing("[NSW] Celeste [XCI]")).is_accepted());
        assert!(evaluate(&celeste, &listing("Celeste NSW-SUXXORS")).is_accepted());
        assert_eq!(
            rejections(&celeste, "Celeste [PS4] [PKG]"),
            [R::WrongPlatform]
        );
        assert_eq!(
            rejections(&celeste, "Celeste-PLAZA [PC]"),
            [R::WrongPlatform]
        );
        assert_eq!(rejections(&celeste, "Celeste [UPD] [NSP]"), [R::UpdateOnly]);
        assert_eq!(rejections(&celeste, "Celeste [DLC] [NSP]"), [R::DlcOnly]);
        assert!(evaluate(&celeste, &listing("Celeste [Base] [NSP]")).is_accepted());
        let unmarked = evaluate(&celeste, &listing("Celeste"));
        let marked = evaluate(&celeste, &listing("Celeste [NSP]"));
        assert!(
            marked.score > unmarked.score,
            "a named platform ranks first"
        );

        let zelda = wanted("Zelda Breath of the Wild", Platform::WiiU);
        assert!(evaluate(&zelda, &listing("Zelda Breath of the Wild (Wii U) [WUA]")).is_accepted());
        assert_eq!(
            rejections(&zelda, "Zelda Breath of the Wild [NSP]"),
            [R::WrongPlatform]
        );
        let mario = wanted("Super Mario Galaxy", Platform::Wii);
        assert_eq!(
            rejections(&mario, "Super Mario Galaxy (Wii U) [WUD]"),
            [R::WrongPlatform]
        );
        let gba = wanted("Golden Sun", Platform::Gba);
        assert!(
            evaluate(
                &gba,
                &listing("Golden Sun (USA, Europe) [Game Boy Advance]")
            )
            .is_accepted()
        );
        assert_eq!(
            rejections(&gba, "Golden Sun [Game Boy Color]"),
            [R::WrongPlatform]
        );
        let vita = wanted("Persona 4 Golden", Platform::Pc);
        assert_eq!(
            rejections(&vita, "Persona 4 Golden [PS Vita] [VPK]"),
            [R::WrongPlatform]
        );
    }

    #[test]
    fn checks_languages_and_regions() {
        let celeste = wanted("Celeste", Platform::Pc);
        assert_eq!(
            rejections(&celeste, "Celeste.RUSSIAN-PLAZA"),
            [R::ForeignLanguage]
        );
        assert!(evaluate(&celeste, &listing("Celeste.FRENCH-PLAZA")).is_accepted());
        assert!(evaluate(&celeste, &listing("Celeste.GERMAN.MULTi5-PLAZA")).is_accepted());
        assert!(evaluate(&celeste, &listing("Celeste (En,Fr,De)")).is_accepted());
        assert_eq!(rejections(&celeste, "Celeste (De)"), [R::ForeignLanguage]);

        let ff = wanted("Final Fantasy X", Platform::Ps2);
        let usa = evaluate(&ff, &listing("Final Fantasy X (USA) [PS2]"));
        let japan = evaluate(&ff, &listing("Final Fantasy X (Japan) [PS2]"));
        let japan_english = evaluate(&ff, &listing("Final Fantasy X (Japan) (En) [PS2]"));
        assert!(usa.is_accepted() && japan.is_accepted());
        assert!(usa.score > japan.score);
        assert!(japan_english.score > japan.score);
    }

    #[test]
    fn rejects_packs_and_impossible_sizes() {
        let mario = wanted("Super Mario Bros", Platform::Nes);
        assert_eq!(
            rejections(&mario, "Super Mario Bros Romset [NES]"),
            [R::Pack]
        );
        assert_eq!(
            rejections(&mario, "Super Mario Bros 52 in 1 [NES]"),
            [R::Pack]
        );
        assert_eq!(
            rejections(&mario, "Super Mario Bros (USA) [NES] Full Set"),
            [R::Pack]
        );
        let sized = |size_bytes| Listing {
            title: "Super Mario Bros (USA) [NES]".to_owned(),
            size_bytes: Some(size_bytes),
            seeders: Some(4),
        };
        assert!(evaluate(&mario, &sized(40 * 1024)).is_accepted());
        assert_eq!(evaluate(&mario, &sized(2 * GIB)).rejections, [R::TooLarge]);
        let celeste = wanted("Celeste", Platform::Pc);
        let tiny = Listing {
            title: "Celeste-PLAZA".to_owned(),
            size_bytes: Some(2 * MIB),
            seeders: Some(4),
        };
        assert_eq!(evaluate(&celeste, &tiny).rejections, [R::TooSmall]);
        let dead = Listing {
            seeders: Some(0),
            ..listing("Celeste-PLAZA")
        };
        assert_eq!(evaluate(&celeste, &dead).rejections, [R::NoSeeders]);
    }

    #[test]
    fn ranks_trusted_sources_seeders_and_newer_versions() {
        let celeste = wanted("Celeste", Platform::Pc);
        let listings = vec![
            Listing {
                seeders: Some(300),
                ..listing("Celeste.v1.3-P2P")
            },
            Listing {
                seeders: Some(40),
                ..listing("Celeste v1.4.0.0 [GOG]")
            },
            Listing {
                seeders: Some(900),
                ..listing("Celeste Trainer")
            },
            Listing {
                seeders: Some(40),
                ..listing("Celeste v1.3 [GOG]")
            },
        ];
        let mut verdicts: Vec<Verdict> = listings
            .iter()
            .map(|item| evaluate(&celeste, item))
            .collect();
        assert_eq!(
            pick_best(&listings, &mut verdicts),
            Some(1),
            "GOG, newest version"
        );
        assert!(verdicts[1].score > verdicts[3].score);
        let none = vec![listing("Celeste Trainer")];
        let mut rejected: Vec<Verdict> = none.iter().map(|item| evaluate(&celeste, item)).collect();
        assert_eq!(pick_best(&none, &mut rejected), None);
    }

    #[test]
    fn reads_versions() {
        assert_eq!(version_of("v1.4.0.0"), Some(vec![1, 4, 0, 0]));
        assert_eq!(version_of("v2"), Some(vec![2]));
        assert_eq!(version_of("1.4"), Some(vec![1, 4]));
        assert_eq!(version_of("2"), None);
        assert_eq!(version_of("vita"), None);
    }
}
