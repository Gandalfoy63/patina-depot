//! Reads the name of a finished download or an upload: the game's title as
//! people write it, and the version. `Grounded.2.v0.4.1.Early.Access` gives
//! `Grounded 2` and `0.4.1`.

use std::path::Path;

use patina_importers::rom_folder::clean_title;

use crate::library::versions;

/// Words that never belong to a title and end it.
const END_WORDS: &[&str] = &[
    "repack",
    "proper",
    "multi",
    "cracked",
    "portable",
    "preinstalled",
    "steamrip",
    "drm-free",
    "gog",
    "nsp",
    "xci",
    "nsz",
    "xcz",
    "incl",
    "x64",
    "win64",
    "windows",
];
/// Who made a release, after a dash at its end: `Celeste-GOG`.
const GROUPS: &[&str] = &[
    "gog",
    "flt",
    "codex",
    "rune",
    "tenoke",
    "plaza",
    "skidrow",
    "reloaded",
    "razor1911",
    "empress",
    "hoodlum",
    "tinyiso",
    "simplex",
    "darksiders",
    "doge",
    "elamigos",
    "fitgirl",
    "dodi",
    "venom",
    "suxxors",
];
const VIDEO_EXTENSIONS: &[&str] = &["mkv", "mp4", "avi", "m4v", "ts", "wmv", "mov", "m2ts"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseName {
    pub title: String,
    pub version: Option<String>,
}

pub fn is_video(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            VIDEO_EXTENSIONS.contains(&extension.to_ascii_lowercase().as_str())
        })
}

/// `Wilds-GOG` is `Wilds`. Only known groups: `Spider-Man` stays.
fn without_group(word: &str) -> &str {
    match word.rsplit_once('-') {
        Some((name, group))
            if !name.is_empty() && GROUPS.contains(&group.to_ascii_lowercase().as_str()) =>
        {
            name
        }
        _ => word,
    }
}

/// `v1.2`, `v17d4`, `1.19.1.0`. A lone number is part of the title.
fn version_of(word: &str) -> Option<String> {
    let (number, has_prefix) = match word.strip_prefix(['v', 'V']) {
        Some(number) => (number, true),
        None => (word, false),
    };
    let is_text = number.starts_with(|c: char| c.is_ascii_digit())
        && number
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.')
        && !number.ends_with('.');
    let is_version = is_text && (has_prefix || number.contains('.'));
    (is_version && number.len() <= versions::MAX_VERSION_CHARACTERS).then(|| number.to_owned())
}

/// Dots stand for spaces in names without any, but not inside a version.
fn spaced(name: &str) -> String {
    let name = name.replace('_', " ");
    if name.trim().contains(' ') {
        return name;
    }
    let mut words: Vec<String> = Vec::new();
    for part in name.split('.') {
        let continues_version = part.starts_with(|c: char| c.is_ascii_digit())
            && words.last().is_some_and(|last| {
                last.starts_with(['v', 'V']) && last[1..].starts_with(|c: char| c.is_ascii_digit())
            });
        match words.last_mut() {
            Some(last) if continues_version => {
                last.push('.');
                last.push_str(part);
            }
            _ => words.push(part.to_owned()),
        }
    }
    words.join(" ")
}

fn is_end(words: &[&str], index: usize) -> bool {
    let word = words[index].to_ascii_lowercase();
    // "MULTi9", "MULTi"
    let is_multi = word.strip_prefix("multi").is_some_and(|rest| {
        let count = rest.split('-').next().unwrap_or(rest);
        count.chars().all(|c| c.is_ascii_digit())
    });
    let next = words.get(index + 1).map(|next| next.to_ascii_lowercase());
    let is_early_access = word == "early" && next.as_deref() == Some("access");
    END_WORDS.contains(&word.as_str()) || is_multi || is_early_access
}

/// The version in the first bracket holding one: `(1.19.1.0)`, `[v2.1]`.
fn bracketed_version(name: &str) -> Option<String> {
    name.split(['(', '['])
        .skip(1)
        .filter_map(|part| part.split([')', ']']).next())
        .find_map(|tag| version_of(tag.trim()))
}

/// `name` without its file extension.
pub fn read(name: &str) -> ReleaseName {
    let mut version = bracketed_version(name).or_else(|| versions::version_from_tags(name));
    let plain = clean_title(&spaced(name));
    // "Patina Quest-v1.2", from names joined with dashes.
    let plain = match versions::split_title(&plain) {
        (title, Some(last)) if plain.ends_with(&format!("-v{last}")) => format!("{title} v{last}"),
        _ => plain,
    };
    let mut words: Vec<&str> = plain.split_whitespace().collect();
    if let Some(last) = words.last_mut() {
        *last = without_group(last);
        // Any group can follow a version: "Quest.v1.2-SOMEONE".
        if let Some((number, _)) = last.split_once('-')
            && number.starts_with(['v', 'V'])
            && version_of(number).is_some()
        {
            *last = number;
        }
    }
    let mut kept: Vec<&str> = Vec::new();
    for (index, word) in words.iter().enumerate() {
        // The first word is always the title's: "7.62 High Calibre".
        if index > 0 {
            if let Some(found) = version_of(word) {
                version = version.or(Some(found));
                break;
            }
            let next = words.get(index + 1);
            let build = next.filter(|next| next.chars().all(|c| c.is_ascii_digit()));
            if let Some(build) = build.filter(|_| word.eq_ignore_ascii_case("build")) {
                version = version.or_else(|| Some((*build).to_owned()));
                break;
            }
            if is_end(&words, index) {
                // A version can still follow: "Game Early Access v1.2".
                version = version.or_else(|| words[index..].iter().find_map(|w| version_of(w)));
                break;
            }
        }
        kept.push(word);
    }
    let title = kept.join(" ");
    let title = title.trim_end_matches(['-', ',', ':', ' ']);
    ReleaseName {
        title: if title.is_empty() {
            plain.clone()
        } else {
            title.to_owned()
        },
        version,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_titles_and_versions() {
        for (name, title, version) in [
            ("ULTRAKILL.v17d4", "ULTRAKILL", Some("17d4")),
            (
                "Grounded.2.v0.4.1.Early.Access",
                "Grounded 2",
                Some("0.4.1"),
            ),
            ("Grounded 2 (Early Access)", "Grounded 2", None),
            (
                "Plague Inc - Evolved Mega Edition (1.19.1.0)",
                "Plague Inc - Evolved Mega Edition",
                Some("1.19.1.0"),
            ),
            ("It Takes Two [NSP]", "It Takes Two", None),
            ("Portal 2", "Portal 2", None),
            (
                "Hollow.Knight.v1.5.78.11833-GOG",
                "Hollow Knight",
                Some("1.5.78.11833"),
            ),
            ("Patina.Quest.v1.2-SOMEONE", "Patina Quest", Some("1.2")),
            ("Outer.Wilds-GOG", "Outer Wilds", None),
            ("Spider-Man", "Spider-Man", None),
            ("Celeste Build 1234", "Celeste", Some("1234")),
            ("Hades.II.MULTi12-GROUP", "Hades II", None),
            ("Hades II MULTi12", "Hades II", None),
            (
                "Zelda Game [0100F2C0115B6000][v65536]",
                "Zelda Game",
                Some("65536"),
            ),
            ("7.62 High Calibre", "7.62 High Calibre", None),
            ("Patina_Quest-v1.2", "Patina Quest", Some("1.2")),
            ("Patina_Quest_v1.2", "Patina Quest", Some("1.2")),
        ] {
            let read = read(name);
            assert_eq!(read.title, title, "{name}");
            assert_eq!(read.version.as_deref(), version, "{name}");
        }
    }

    #[test]
    fn knows_videos() {
        assert!(is_video(Path::new("Film.2026.MKV")));
        assert!(!is_video(Path::new("Game.exe")));
    }
}
