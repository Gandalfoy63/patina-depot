//! Which version a game folder holds, and how two versions compare. Sources,
//! most trusted first: the folder's manifest (read elsewhere), a version tag
//! in the name, a version file, then the version stamped in a Windows
//! executable.

use std::cmp::Ordering;
use std::io::Read;
use std::path::Path;

use object::endian::LittleEndian as LE;
use object::pe::{self, ImageNtHeaders32, ImageNtHeaders64};
use object::read::pe::{ImageNtHeaders, PeFile, ResourceNameOrId};
use object::{FileKind, ReadCache, ReadRef};

/// Longest version kept; matches what the owner may type.
pub const MAX_VERSION_CHARACTERS: usize = 64;
/// Files at a game's root that hold its version on the first line.
const VERSION_FILES: &[&str] = &["version.txt", "version", "build.txt"];
/// A version file is a line or two: anything longer is not one.
const MAX_VERSION_FILE_BYTES: u64 = 256;
/// `VS_FIXEDFILEINFO.dwSignature`, little-endian.
const FIXED_FILE_INFO_SIGNATURE: [u8; 4] = [0xBD, 0x04, 0xEF, 0xFE];
/// From the signature: file version at 8, product version at 16.
const FILE_VERSION_OFFSET: usize = 8;
const PRODUCT_VERSION_OFFSET: usize = 16;

/// Splits a trailing version off a title: `Patina Quest v1.2` gives
/// `Patina Quest` and `1.2`. A bare number is part of the title (`Portal 2`).
pub fn split_title(title: &str) -> (String, Option<String>) {
    let words: Vec<&str> = title.split_whitespace().collect();
    let Some((last, rest)) = words.split_last() else {
        return (title.to_owned(), None);
    };
    let mut base_words: Vec<&str> = rest.to_vec();
    let version = if let Some(version) = version_word(last) {
        version
    } else if let Some((head, tail)) = last.rsplit_once('-')
        && let Some(version) = version_word(tail)
    {
        // "Patina Quest-v1.2", from file names joined with dashes
        base_words.push(head);
        version
    } else if rest
        .last()
        .is_some_and(|word| word.eq_ignore_ascii_case("build"))
        && last.chars().all(|character| character.is_ascii_digit())
    {
        // "Patina Quest Build 1234"
        base_words.pop();
        (*last).to_owned()
    } else {
        return (title.to_owned(), None);
    };
    let base = base_words
        .join(" ")
        .trim_end_matches(['-', ',', ':', ' '])
        .to_owned();
    if base.is_empty() {
        return (title.to_owned(), None);
    }
    (base, Some(version))
}

/// `v1.2`, `V2`, `1.0.3` (a dot is needed without the `v`), `v1.0b`.
fn version_word(word: &str) -> Option<String> {
    let (number, has_prefix) = match word.strip_prefix(['v', 'V']) {
        Some(number) => (number, true),
        None => (word, false),
    };
    let starts_with_digit = number.chars().next().is_some_and(|c| c.is_ascii_digit());
    let is_version_text = number
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '.');
    let has_dot = number.contains('.');
    let is_version =
        starts_with_digit && is_version_text && !number.ends_with('.') && (has_prefix || has_dot);
    is_version.then(|| number.to_owned())
}

/// A version in a bracketed tag of a file or folder name: `(v1.1)`,
/// `[v65536]` (a Switch update), `(Rev 1)`. The last one wins.
pub fn version_from_tags(name: &str) -> Option<String> {
    version_tags(name).pop().map(|(_, version)| version)
}

/// The name without its version tags: what stays the same between builds.
/// `Patina Racer (USA) (Rev 1).gba` gives `Patina Racer (USA).gba`.
pub fn without_version_tags(name: &str) -> String {
    let mut kept = String::new();
    let mut from = 0;
    for (range, _) in version_tags(name) {
        kept.push_str(&name[from..range.start]);
        from = range.end;
    }
    kept.push_str(&name[from..]);
    kept.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .replace(" .", ".")
}

/// Every bracketed version tag, with its byte range including the brackets.
fn version_tags(name: &str) -> Vec<(std::ops::Range<usize>, String)> {
    let mut tags = Vec::new();
    let mut offset = 0;
    while let Some(found) = name[offset..].find(['(', '[']) {
        let start = offset + found;
        let close = if name[start..].starts_with('(') {
            ')'
        } else {
            ']'
        };
        let Some(length) = name[start + 1..].find(close) else {
            break;
        };
        let end = start + 1 + length + 1;
        let tag = name[start + 1..end - 1].trim();
        if let Some(version) = version_word(tag).filter(|_| tag.starts_with(['v', 'V'])) {
            tags.push((start..end, version));
        } else if let Some(revision) = tag.strip_prefix("Rev ") {
            tags.push((start..end, format!("Rev {}", revision.trim())));
        }
        offset = end;
    }
    tags
}

/// Blocking: the first line of a version file at the game's root.
pub fn version_from_file(game_dir: &Path) -> Option<String> {
    let entries = std::fs::read_dir(game_dir).ok()?;
    for entry in entries.filter_map(Result::ok) {
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        // A link could point anywhere: only a plain file counts.
        let is_file = entry.file_type().is_ok_and(|kind| kind.is_file());
        if !is_file || !VERSION_FILES.contains(&name.as_str()) {
            continue;
        }
        let mut text = String::new();
        let file = std::fs::File::open(entry.path()).ok()?;
        file.take(MAX_VERSION_FILE_BYTES)
            .read_to_string(&mut text)
            .ok()?;
        let line = text.lines().map(str::trim).find(|line| !line.is_empty())?;
        let line = line.strip_prefix(['v', 'V']).unwrap_or(line);
        let is_version = line.chars().count() <= MAX_VERSION_CHARACTERS
            && line.chars().any(|c| c.is_ascii_digit())
            && !line.chars().any(char::is_control);
        return is_version.then(|| line.to_owned());
    }
    None
}

/// Blocking: the product version stamped in a Windows executable, else its
/// file version. Reads only the headers and the version resource.
pub fn version_from_executable(path: &Path) -> Option<String> {
    let file = std::fs::File::open(path).ok()?;
    let cache = ReadCache::new(file);
    match FileKind::parse(&cache).ok()? {
        FileKind::Pe32 => pe_version::<ImageNtHeaders32, _>(&cache),
        FileKind::Pe64 => pe_version::<ImageNtHeaders64, _>(&cache),
        _ => None,
    }
}

fn pe_version<'data, Pe: ImageNtHeaders, R: ReadRef<'data>>(data: R) -> Option<String> {
    let file = PeFile::<Pe, R>::parse(data).ok()?;
    let sections = file.section_table();
    let resources = file
        .data_directories()
        .resource_directory(data, &sections)
        .ok()??;
    let root = resources.root().ok()?;
    let version_type = root.entries.iter().find(
        |entry| matches!(entry.name_or_id(), ResourceNameOrId::Id(id) if id == pe::RT_VERSION),
    )?;
    // Type, then name, then language: the first of each holds the version.
    let names = version_type.data(resources).ok()?.table()?;
    let languages = names.entries.first()?.data(resources).ok()?.table()?;
    let entry = languages.entries.first()?.data(resources).ok()?.data()?;
    let bytes = sections.pe_data_at(data, entry.offset_to_data.get(LE))?;
    let size = usize::try_from(entry.size.get(LE)).ok()?;
    fixed_file_version(&bytes[..size.min(bytes.len())])
}

/// Reads `VS_FIXEDFILEINFO` out of a version resource: the product version,
/// else the file version, without trailing zero parts past the second.
fn fixed_file_version(resource: &[u8]) -> Option<String> {
    let start = (0..resource.len().saturating_sub(3))
        .step_by(4)
        .find(|&offset| resource[offset..offset + 4] == FIXED_FILE_INFO_SIGNATURE)?;
    let read_u32 = |offset: usize| -> Option<u32> {
        let bytes = resource.get(start + offset..start + offset + 4)?;
        Some(u32::from_le_bytes(bytes.try_into().ok()?))
    };
    let parts = |offset: usize| -> Option<[u32; 4]> {
        let most = read_u32(offset)?;
        let least = read_u32(offset + 4)?;
        Some([most >> 16, most & 0xFFFF, least >> 16, least & 0xFFFF])
    };
    let product = parts(PRODUCT_VERSION_OFFSET)?;
    let version = if product == [0; 4] {
        parts(FILE_VERSION_OFFSET)?
    } else {
        product
    };
    if version == [0; 4] {
        return None;
    }
    let mut shown: Vec<u32> = version.to_vec();
    while shown.len() > 2 && shown.last() == Some(&0) {
        shown.pop();
    }
    Some(
        shown
            .iter()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join("."),
    )
}

/// Natural order: `1.10` after `1.9`, `Rev 2` after `Rev 1`, case ignored.
pub fn compare(left: &str, right: &str) -> Ordering {
    let left_chunks = chunks(left);
    let right_chunks = chunks(right);
    for (left, right) in left_chunks.iter().zip(&right_chunks) {
        let order = match (left.parse::<u64>(), right.parse::<u64>()) {
            (Ok(left), Ok(right)) => left.cmp(&right),
            _ => left.to_ascii_lowercase().cmp(&right.to_ascii_lowercase()),
        };
        if order != Ordering::Equal {
            return order;
        }
    }
    left_chunks.len().cmp(&right_chunks.len())
}

/// Which of two builds of a game is newer: the higher version, a known
/// version over an unknown one, then the one added last.
pub fn compare_builds(left: (Option<&str>, i64), right: (Option<&str>, i64)) -> Ordering {
    let by_version = match (left.0, right.0) {
        (Some(left), Some(right)) => compare(left, right),
        (Some(_), None) => Ordering::Greater,
        (None, Some(_)) => Ordering::Less,
        (None, None) => Ordering::Equal,
    };
    by_version.then(left.1.cmp(&right.1))
}

/// Runs of digits and runs of letters; separators are dropped.
fn chunks(version: &str) -> Vec<String> {
    let mut chunks: Vec<String> = Vec::new();
    let mut previous_is_digit = None;
    for character in version.chars() {
        if !character.is_ascii_alphanumeric() {
            previous_is_digit = None;
            continue;
        }
        let is_digit = character.is_ascii_digit();
        match chunks.last_mut() {
            Some(chunk) if previous_is_digit == Some(is_digit) => chunk.push(character),
            _ => chunks.push(character.to_string()),
        }
        previous_is_digit = Some(is_digit);
    }
    chunks
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/pe");

    #[test]
    fn splits_trailing_versions_off_titles() {
        let split = |title: &str| split_title(title);
        assert_eq!(
            split("Patina Quest v1.2"),
            ("Patina Quest".to_owned(), Some("1.2".to_owned()))
        );
        assert_eq!(
            split("Patina Quest - 1.0.3"),
            ("Patina Quest".to_owned(), Some("1.0.3".to_owned()))
        );
        assert_eq!(
            split("Patina Quest Build 1234"),
            ("Patina Quest".to_owned(), Some("1234".to_owned()))
        );
        assert_eq!(split("Portal 2"), ("Portal 2".to_owned(), None));
        assert_eq!(
            split("Patina 2.0"),
            ("Patina".to_owned(), Some("2.0".to_owned()))
        );
        assert_eq!(
            split("v1.2"),
            ("v1.2".to_owned(), None),
            "a title is never only a version"
        );
        assert_eq!(split("Doom"), ("Doom".to_owned(), None));
        assert_eq!(
            split("Patina Quest-v1.2"),
            ("Patina Quest".to_owned(), Some("1.2".to_owned()))
        );
        assert_eq!(split("Half-Life"), ("Half-Life".to_owned(), None));
    }

    #[test]
    fn reads_versions_from_name_tags() {
        assert_eq!(
            version_from_tags("Patina Racer (Europe) (v1.1).gba").as_deref(),
            Some("1.1")
        );
        assert_eq!(
            version_from_tags("Patina [0100000000010800][v65536].nsp").as_deref(),
            Some("65536")
        );
        assert_eq!(
            version_from_tags("Patina Racer (USA) (Rev 1).gba").as_deref(),
            Some("Rev 1")
        );
        assert_eq!(version_from_tags("Patina Racer (Europe).gba"), None);
        assert_eq!(version_from_tags("Patina (1999)"), None);
        assert_eq!(
            without_version_tags("Patina Racer (USA) (Rev 1).gba"),
            "Patina Racer (USA).gba"
        );
        assert_eq!(
            without_version_tags("Patina [0100000000010800][v65536].nsp"),
            "Patina [0100000000010800].nsp"
        );
        assert_eq!(
            without_version_tags("Patina (Europe).gba"),
            "Patina (Europe).gba"
        );
    }

    #[test]
    fn reads_a_version_file() {
        let game = tempfile::tempdir().unwrap();
        assert_eq!(version_from_file(game.path()), None);
        std::fs::write(game.path().join("VERSION.txt"), "\n  v2.3.1\nchangelog\n").unwrap();
        assert_eq!(version_from_file(game.path()).as_deref(), Some("2.3.1"));
        std::fs::write(game.path().join("VERSION.txt"), "no digits here").unwrap();
        assert_eq!(version_from_file(game.path()), None);
    }

    #[test]
    fn reads_the_version_stamped_in_windows_executables() {
        for name in ["version32.exe", "version64.exe"] {
            let path = Path::new(FIXTURES).join(name);
            assert_eq!(
                version_from_executable(&path).as_deref(),
                Some("1.4.2"),
                "{name}"
            );
        }
        let readme = Path::new(FIXTURES).join("README.md");
        assert_eq!(version_from_executable(&readme), None);
        assert_eq!(version_from_executable(Path::new("/nonexistent.exe")), None);
    }

    #[test]
    fn survives_damaged_version_resources() {
        assert_eq!(fixed_file_version(&[]), None);
        let mut resource = vec![0_u8; 8];
        resource.extend_from_slice(&FIXED_FILE_INFO_SIGNATURE);
        // Cut short right after the signature.
        assert_eq!(fixed_file_version(&resource), None);
        resource.extend_from_slice(&[0; 20]);
        assert_eq!(
            fixed_file_version(&resource),
            None,
            "all zero is no version"
        );
    }

    #[test]
    fn compares_versions_naturally() {
        assert_eq!(compare("1.10", "1.9"), Ordering::Greater);
        assert_eq!(compare("1.2", "1.2.1"), Ordering::Less);
        assert_eq!(compare("Rev 2", "rev 1"), Ordering::Greater);
        assert_eq!(compare("65536", "131072"), Ordering::Less);
        assert_eq!(compare("1.0b", "1.0a"), Ordering::Greater);
        assert_eq!(compare("1.0", "1.0"), Ordering::Equal);
    }

    #[test]
    fn orders_builds_by_version_then_age() {
        assert_eq!(
            compare_builds((Some("1.3"), 10), (Some("1.10"), 5)),
            Ordering::Less
        );
        assert_eq!(
            compare_builds((Some("1.0"), 1), (None, 99)),
            Ordering::Greater
        );
        assert_eq!(compare_builds((None, 2), (None, 1)), Ordering::Greater);
        assert_eq!(
            compare_builds((Some("2"), 1), (Some("2"), 3)),
            Ordering::Less
        );
    }
}
