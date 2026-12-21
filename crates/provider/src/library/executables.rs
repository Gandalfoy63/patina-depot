//! Ranks the files of a PC game by how likely each is the one to launch.

use patina_core::api::ExecutableCandidate;

use super::discover::FoundFile;

/// Installers, redistributables and tools that ship next to games.
const NOT_THE_GAME: &[&str] = &[
    "unins",
    "setup",
    "install",
    "redist",
    "vcredist",
    "vc_redist",
    "directx",
    "dxsetup",
    "dotnet",
    "ndp",
    "physx",
    "oalinst",
    "crash",
    "report",
    "ue4prereq",
    "ueprereq",
    "easyanticheat",
    "battleye",
    "updater",
    "uninstall",
    "config",
    "settings",
    "benchmark",
    "touchup",
    "cleanup",
    "dxwebsetup",
];
/// Folders that only hold the above.
const NOT_THE_GAME_FOLDERS: &[&str] = &[
    "_commonredist",
    "redist",
    "redistributables",
    "directx",
    "support",
    "easyanticheat",
    "battleye",
    "__installer",
    "installers",
    "tools",
];
const LINUX_EXTENSIONS: &[&str] = &["sh", "x86_64", "x86"];
const MAX_CANDIDATES: usize = 10;

fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|character: char| !character.is_alphanumeric())
        .filter(|word| word.len() > 1)
        .map(str::to_owned)
        .collect()
}

fn score(file: &FoundFile, title: &str, largest: u64) -> Option<i32> {
    let lower = file.path.to_lowercase();
    let (folders, name) = match lower.rsplit_once('/') {
        Some((folders, name)) => (folders, name),
        None => ("", lower.as_str()),
    };
    let extension = name.rsplit_once('.').map(|(_, extension)| extension);
    let is_windows = extension == Some("exe");
    let is_linux = extension.is_some_and(|extension| LINUX_EXTENSIONS.contains(&extension));
    if !is_windows && !is_linux {
        return None;
    }

    let mut score: i32 = 100;
    if NOT_THE_GAME.iter().any(|word| name.contains(word)) {
        score -= 80;
    }
    if folders
        .split('/')
        .any(|folder| NOT_THE_GAME_FOLDERS.contains(&folder))
    {
        score -= 80;
    }
    let depth = i32::try_from(folders.split('/').filter(|part| !part.is_empty()).count())
        .unwrap_or(i32::MAX);
    score -= depth.saturating_mul(6);
    // Unreal Engine games launch their shipping build.
    if name.contains("shipping") || folders.ends_with("binaries/win64") {
        score += 30;
    }
    let title_words = words(title);
    let name_words = words(name.trim_end_matches(".exe"));
    let shared = name_words
        .iter()
        .filter(|word| title_words.contains(word))
        .count();
    score += i32::try_from(shared).unwrap_or(0).saturating_mul(25);
    // Bigger executables are usually the game rather than a helper.
    if let Some(share) = file.size_bytes.saturating_mul(20).checked_div(largest) {
        score += i32::try_from(share).unwrap_or(20);
    }
    // Patina runs Windows builds through Proton; a native build is preferred
    // only when it is otherwise as likely.
    if is_linux {
        score += 5;
    }
    Some(score)
}

pub fn rank(files: &[FoundFile], title: &str) -> Vec<ExecutableCandidate> {
    let largest = files
        .iter()
        .filter(|file| {
            let lower = file.path.to_lowercase();
            lower.ends_with(".exe")
                || LINUX_EXTENSIONS
                    .iter()
                    .any(|extension| lower.ends_with(&format!(".{extension}")))
        })
        .map(|file| file.size_bytes)
        .max()
        .unwrap_or(0);
    let mut candidates: Vec<ExecutableCandidate> = files
        .iter()
        .filter_map(|file| {
            Some(ExecutableCandidate {
                score: score(file, title, largest)?,
                path: file.path.clone(),
                size_bytes: i64::try_from(file.size_bytes).unwrap_or(i64::MAX),
            })
        })
        .collect();
    candidates.sort_by(|left, right| {
        right
            .score
            .cmp(&left.score)
            .then_with(|| left.path.cmp(&right.path))
    });
    candidates.truncate(MAX_CANDIDATES);
    candidates
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str, size_bytes: u64) -> FoundFile {
        FoundFile {
            path: path.to_owned(),
            size_bytes,
            modified_at: 0,
        }
    }

    #[test]
    fn prefers_the_game_over_installers() {
        let files = [
            file("unins000.exe", 3_000_000),
            file("_CommonRedist/vcredist/2022/VC_redist.x64.exe", 25_000_000),
            file("Hollow Patina.exe", 20_000_000),
            file("UnityCrashHandler64.exe", 1_000_000),
            file("data/level.pak", 900_000_000),
        ];
        let ranked = rank(&files, "Hollow Patina");
        assert_eq!(ranked[0].path, "Hollow Patina.exe");
        assert_eq!(ranked.len(), 4, "data files are not candidates");
    }

    #[test]
    fn finds_an_unreal_shipping_build() {
        let files = [
            file("Patina.exe", 300_000),
            file(
                "Patina/Binaries/Win64/Patina-Win64-Shipping.exe",
                90_000_000,
            ),
            file(
                "Engine/Extras/Redist/en-us/UE4PrereqSetup_x64.exe",
                50_000_000,
            ),
        ];
        let ranked = rank(&files, "Patina");
        assert_eq!(
            ranked[0].path,
            "Patina/Binaries/Win64/Patina-Win64-Shipping.exe"
        );
        assert_eq!(
            ranked.last().unwrap().path,
            "Engine/Extras/Redist/en-us/UE4PrereqSetup_x64.exe"
        );
    }

    #[test]
    fn knows_native_linux_launchers() {
        let files = [file("start.sh", 2_000), file("game.x86_64", 40_000_000)];
        let ranked = rank(&files, "Some Game");
        assert_eq!(ranked[0].path, "game.x86_64");
    }
}
