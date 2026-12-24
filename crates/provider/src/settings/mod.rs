//! Settings the owner edits in the admin page. A saved value wins over the
//! environment; clearing it goes back to the environment's. Both go through
//! the rules in `config`. Changes apply when the Depot restarts
//! (`server::run`), which it can do by itself.

pub mod catalogue;
pub mod store;
pub mod vault;
pub mod view;

use std::collections::{BTreeMap, BTreeSet};
use std::env::VarError;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use patina_core::depot_settings::{
    SettingChange, SettingKind, SettingProblemReason, SettingService,
};

use crate::config::{self, Config, ConfigError, Secret};
use catalogue::{CATALOGUE, Definition, Feature};

/// How the Depot reads its environment; tests pass their own.
pub type Environment = Arc<dyn Fn(&str) -> Result<String, VarError> + Send + Sync>;

/// Longer than any feed list or token a person would paste.
const MAX_VALUE_BYTES: usize = 16 * 1024;

pub fn process_environment() -> Environment {
    Arc::new(|name| std::env::var(name))
}

/// Setting values by name. Printing them shows no value.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Values(BTreeMap<&'static str, Secret>);

impl Values {
    pub fn set(&mut self, definition: &'static Definition, value: String) {
        self.0.insert(definition.name, Secret::new(value));
    }

    pub fn clear(&mut self, definition: &'static Definition) {
        self.0.remove(definition.name);
    }

    pub fn get(&self, name: &str) -> Option<&str> {
        self.0.get(name).map(Secret::expose)
    }

    pub fn has(&self, name: &str) -> bool {
        self.0.contains_key(name)
    }

    /// Removes every value of these features and returns their names.
    fn leave_out(&mut self, features: &BTreeSet<Feature>) -> Vec<&'static str> {
        let names: Vec<&'static str> = CATALOGUE
            .iter()
            .filter(|definition| features.contains(&definition.feature))
            .map(|definition| definition.name)
            .filter(|name| self.has(name))
            .collect();
        for name in &names {
            self.0.remove(name);
        }
        names
    }
}

/// qBittorrent takes an API key or a username and password. Saving one kind
/// puts the environment's other kind aside, or the owner could not switch.
fn is_put_aside(values: &Values, name: &str) -> bool {
    match name {
        catalogue::QBITTORRENT_API_KEY => {
            values.has(catalogue::QBITTORRENT_USERNAME)
                || values.has(catalogue::QBITTORRENT_PASSWORD)
        }
        catalogue::QBITTORRENT_USERNAME | catalogue::QBITTORRENT_PASSWORD => {
            values.has(catalogue::QBITTORRENT_API_KEY)
        }
        _ => false,
    }
}

/// The lookup `config` reads: a saved value first, then the environment.
pub fn merged<'values>(
    values: &'values Values,
    environment: &'values Environment,
) -> impl Fn(&str) -> Result<String, VarError> + 'values {
    move |variable| {
        let Some(definition) = catalogue::by_variable(variable) else {
            return environment(variable);
        };
        if let Some(value) = values.get(definition.name) {
            return if definition.variable == variable {
                Ok(value.to_owned())
            } else {
                // The environment's file for a value that is saved.
                Err(VarError::NotPresent)
            };
        }
        if is_put_aside(values, definition.name) {
            return Err(VarError::NotPresent);
        }
        environment(variable)
    }
}

/// A variable that is set to something.
fn present(
    lookup: &(impl Fn(&str) -> Result<String, VarError> + ?Sized),
    variable: &str,
) -> Option<String> {
    lookup(variable)
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

/// What a setting resolves to, to compare two states of the Depot. A value
/// that comes from a file is compared by the file's path.
fn effective(
    definition: &'static Definition,
    lookup: &impl Fn(&str) -> Result<String, VarError>,
) -> Option<String> {
    present(lookup, definition.variable).or_else(|| {
        definition
            .file_variable
            .and_then(|variable| present(lookup, variable))
            .map(|path| format!("file:{path}"))
    })
}

/// Every setting as it resolves now.
pub fn effective_values(values: &Values, environment: &Environment) -> Values {
    let lookup = merged(values, environment);
    let mut all = Values::default();
    for definition in &CATALOGUE {
        if let Some(value) = effective(definition, &lookup) {
            all.set(definition, value);
        }
    }
    all
}

/// The secrets among `values` and in the environment or its files, to keep
/// out of the log. Blocking: reads the files.
pub fn known_secrets(values: &Values, environment: &Environment) -> Vec<String> {
    let mut secrets = Vec::new();
    for definition in CATALOGUE.iter().filter(|definition| definition.is_secret()) {
        let from_file = definition
            .file_variable
            .and_then(|variable| present(environment.as_ref(), variable))
            // A file that cannot be read is reported where it is used.
            .and_then(|path| std::fs::read_to_string(path).ok());
        let found = [
            values.get(definition.name).map(str::to_owned),
            present(environment.as_ref(), definition.variable),
            from_file,
        ];
        for value in found.into_iter().flatten() {
            // Each feed address, and the keys inside it.
            for line in value.split(['\n', ',']).map(str::trim) {
                secrets.push(line.to_owned());
                if definition.kind == SettingKind::SecretList {
                    let parts = line.split(['?', '&']).skip(1);
                    secrets.extend(
                        parts
                            .filter_map(|part| part.split_once('='))
                            .filter(|(name, _)| name.to_ascii_lowercase().contains("key"))
                            .map(|(_, key)| key.to_owned()),
                    );
                }
            }
        }
    }
    secrets.retain(|secret| !secret.is_empty());
    secrets
}

/// The features a configuration error is about. A missing import folder or
/// public address is asked for by the feature that needs it.
fn features_of(error: &ConfigError) -> BTreeSet<Feature> {
    let missing = error.missing.iter().filter_map(|variable| match *variable {
        config::IMPORT_DIR => Some(Feature::Acquisition),
        config::PUBLIC_URL => Some(Feature::DiscordSignIn),
        variable => catalogue::by_variable(variable).map(|definition| definition.feature),
    });
    let invalid = error
        .invalid
        .iter()
        .filter_map(|variable| catalogue::by_variable(variable))
        .map(|definition| definition.feature);
    missing.chain(invalid).collect()
}

/// A configuration that can start.
#[derive(Debug)]
pub struct Resolved {
    pub config: Config,
    pub used: Values,
    /// Saved settings of the features that would not have started.
    pub left_out: Vec<&'static str>,
}

/// Reads the configuration. When saved values are wrong, for instance since
/// the environment changed, their feature is left out and the rest starts.
pub fn resolve(values: &Values, environment: &Environment) -> Result<Resolved, ConfigError> {
    let mut used = values.clone();
    let mut left_out = Vec::new();
    loop {
        let error = match Config::from_lookup(merged(&used, environment)) {
            Ok(config) => {
                return Ok(Resolved {
                    config,
                    used,
                    left_out,
                });
            }
            Err(error) => error,
        };
        let removed = used.leave_out(&features_of(&error));
        if removed.is_empty() {
            return Err(error);
        }
        left_out.extend(removed);
    }
}

/// Every setting that belongs with one of `names`.
pub fn with_their_features(names: impl IntoIterator<Item = &'static str>) -> Vec<&'static str> {
    let features: BTreeSet<Feature> = names
        .into_iter()
        .filter_map(catalogue::find)
        .map(|definition| definition.feature)
        .collect();
    CATALOGUE
        .iter()
        .filter(|definition| features.contains(&definition.feature))
        .map(|definition| definition.name)
        .collect()
}

/// What is wrong with a setting, before it is put into words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub definition: &'static Definition,
    pub reason: SettingProblemReason,
    /// The environment variable naming a file that cannot be used.
    pub file_variable: Option<&'static str>,
}

impl PartialEq for Definition {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name
    }
}

impl Eq for Definition {}

/// Puts a configuration error in terms of settings. Variables the page does
/// not edit are left out: a Depot that runs has them right.
pub fn problems_in(
    error: &ConfigError,
    lookup: &impl Fn(&str) -> Result<String, VarError>,
) -> Vec<Problem> {
    let missing = error.missing.iter().filter_map(|variable| {
        Some(Problem {
            definition: catalogue::by_variable(variable)?,
            reason: SettingProblemReason::Missing,
            file_variable: None,
        })
    });
    let invalid = error.invalid.iter().filter_map(|variable| {
        let definition = catalogue::by_variable(variable)?;
        let is_replaced = match definition.name {
            catalogue::TRUSTED_PROXY => present(lookup, config::TLS_CERT_FILE).is_some(),
            catalogue::QBITTORRENT_API_KEY => [
                config::QBITTORRENT_USERNAME,
                config::QBITTORRENT_PASSWORD,
                config::QBITTORRENT_PASSWORD_FILE,
            ]
            .iter()
            .any(|other| present(lookup, other).is_some()),
            _ => false,
        };
        Some(Problem {
            definition,
            reason: if is_replaced {
                SettingProblemReason::Conflict
            } else {
                SettingProblemReason::Invalid
            },
            file_variable: definition
                .file_variable
                .filter(|file_variable| file_variable == variable),
        })
    });
    missing.chain(invalid).collect()
}

fn problems(values: &Values, environment: &Environment) -> Vec<Problem> {
    let lookup = merged(values, environment);
    match Config::from_lookup(&lookup) {
        Ok(_) => Vec::new(),
        Err(error) => problems_in(&error, &lookup),
    }
}

/// Changes ready to save.
pub type Changes = Vec<(&'static Definition, Option<String>)>;

#[derive(Debug, PartialEq, Eq)]
pub enum ChangeError {
    /// No setting has this name, or it is there twice.
    UnknownName(String),
    /// Typed for a test of a service it does not belong to.
    OtherService,
    Problems(Vec<Problem>),
}

/// A value as it is saved: trimmed, lists one per line. `None` when blank.
fn clean(definition: &'static Definition, raw: &str) -> Result<Option<String>, Problem> {
    let invalid = || Problem {
        definition,
        reason: SettingProblemReason::Invalid,
        file_variable: None,
    };
    let text = if definition.is_list() {
        raw.lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        raw.trim().to_owned()
    };
    let has_control = text
        .chars()
        .any(|character| character.is_control() && character != '\n');
    let has_lines = text.contains('\n') && !definition.is_list();
    if text.len() > MAX_VALUE_BYTES || has_control || has_lines {
        return Err(invalid());
    }
    if text.is_empty() {
        return Ok(None);
    }
    Ok(Some(if definition.kind == SettingKind::FolderList {
        join_folders(&text)
    } else {
        text
    }))
}

/// Folders one per line, however they were separated.
fn join_folders(text: &str) -> String {
    config::split_folders(text)
        .iter()
        .map(|folder| folder.display().to_string())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Where imported games go with these values.
fn released_folder(values: &Values, environment: &Environment) -> Option<PathBuf> {
    let resolved = effective_values(values, environment);
    let import = PathBuf::from(resolved.get(catalogue::IMPORT_DIR)?);
    Some(match resolved.get(catalogue::RELEASED_DIR) {
        Some(released) => PathBuf::from(released),
        None => import.join(crate::imports::LIBRARY_DIR),
    })
}

/// The folder imported games went to, when `changes` choose another one and
/// nothing would look in the old one any more.
pub fn left_library(
    before: &Values,
    changes: &Changes,
    environment: &Environment,
) -> Option<PathBuf> {
    let after = with_changes(before, changes);
    let old = released_folder(before, environment)?;
    let resolved = effective_values(&after, environment);
    let stays = resolved
        .get(catalogue::STORAGE_PATHS)
        .is_some_and(|folders| config::split_folders(folders).contains(&old));
    let is_same = released_folder(&after, environment).as_ref() == Some(&old);
    (!is_same && !stays).then_some(old)
}

fn with_changes(before: &Values, changes: &Changes) -> Values {
    let mut after = before.clone();
    for (definition, value) in changes {
        match value {
            Some(value) => after.set(definition, value.clone()),
            None => after.clear(definition),
        }
    }
    after
}

/// Adds `folder` to the storage folders `changes` lead to.
pub fn keep_folder(
    before: &Values,
    changes: &mut Changes,
    environment: &Environment,
    folder: &str,
) {
    let resolved = effective_values(&with_changes(before, changes), environment);
    let mut folders: Vec<String> = resolved
        .get(catalogue::STORAGE_PATHS)
        .map(config::split_folders)
        .unwrap_or_default()
        .iter()
        .map(|folder| folder.display().to_string())
        .collect();
    folders.push(folder.to_owned());
    changes.retain(|(definition, _)| definition.name != catalogue::STORAGE_PATHS);
    let definition = catalogue::find(catalogue::STORAGE_PATHS).expect("in the catalogue");
    changes.push((definition, Some(folders.join("\n"))));
}

/// Reads typed values and applies them over `values`.
pub fn apply(values: &Values, changes: &[SettingChange]) -> Result<(Values, Changes), ChangeError> {
    let mut after = values.clone();
    let mut cleaned: Changes = Vec::new();
    let mut problems = Vec::new();
    for change in changes {
        let definition = catalogue::find(&change.name)
            .filter(|definition| !cleaned.iter().any(|(seen, _)| seen == definition))
            .ok_or_else(|| ChangeError::UnknownName(change.name.clone()))?;
        match clean(definition, change.value.as_deref().unwrap_or_default()) {
            Ok(Some(value)) => {
                after.set(definition, value.clone());
                cleaned.push((definition, Some(value)));
            }
            Ok(None) => {
                after.clear(definition);
                cleaned.push((definition, None));
            }
            Err(problem) => {
                cleaned.push((definition, None));
                problems.push(problem);
            }
        }
    }
    if problems.is_empty() {
        Ok((after, cleaned))
    } else {
        Err(ChangeError::Problems(problems))
    }
}

/// Two addresses at the same scheme, host and port.
fn is_same_server(one: &str, other: &str) -> bool {
    let origin = |url: &str| reqwest::Url::parse(url).map(|url| url.origin()).ok();
    origin(one).is_some_and(|one| Some(one) == origin(other))
}

/// The secrets that a change would send to a server they were not saved for.
/// Without this, whoever has the owner's session reads a write only secret by
/// pointing its service at a server of their own, and a slip in an address
/// gives it to a stranger.
///
/// Fine are: a secret typed in the same change, one that already went to this
/// server, and the environment's own address, which the page cannot choose.
fn secrets_sent_elsewhere(
    before: &Values,
    after: &Values,
    changes: &Changes,
    environment: &Environment,
) -> Vec<Problem> {
    let was = effective_values(before, environment);
    let will_be = effective_values(after, environment);
    let is_typed = |name: &str| {
        changes
            .iter()
            .any(|(definition, value)| definition.name == name && value.is_some())
    };
    let mut problems = Vec::new();
    for (address, secrets) in catalogue::SENT_TO {
        let Some(url) = after.get(address) else {
            continue;
        };
        let is_moved = !was
            .get(address)
            .is_some_and(|before| is_same_server(before, url));
        for name in secrets {
            let Some(secret) = will_be.get(name) else {
                continue;
            };
            let is_another = was.get(name) != Some(secret);
            if !is_typed(name) && (is_moved || is_another) {
                problems.push(Problem {
                    definition: catalogue::find(name).expect("every secret here is a setting"),
                    reason: SettingProblemReason::TypeAgain,
                    file_variable: None,
                });
            }
        }
    }
    problems
}

/// The values to test a service with: typed ones over the saved ones. Only
/// the service's own may be typed.
pub fn values_for_test(
    service: SettingService,
    saved: &Values,
    typed: &[SettingChange],
    environment: &Environment,
) -> Result<Values, ChangeError> {
    let is_of_another = typed.iter().any(|change| {
        catalogue::find(&change.name).is_some_and(|definition| definition.service != Some(service))
    });
    if is_of_another {
        return Err(ChangeError::OtherService);
    }
    let (values, changes) = apply(saved, typed)?;
    let mut problems = secrets_sent_elsewhere(saved, &values, &changes, environment);
    // This test sends no secret of another service.
    problems.retain(|problem| problem.definition.service == Some(service));
    if problems.is_empty() {
        Ok(values)
    } else {
        Err(ChangeError::Problems(problems))
    }
}

/// The folder as the system sees it, or its plain form when it is not there.
fn real_folder(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| {
        let mut plain = PathBuf::new();
        for component in path.components() {
            match component {
                Component::ParentDir => {
                    plain.pop();
                }
                Component::CurDir => {}
                other => plain.push(other),
            }
        }
        plain
    })
}

/// The import folder is written to and cleaned: it must not be, or be around,
/// a folder that holds something else. Only asked when one of them changes,
/// so an environment that always worked still does. Blocking.
fn is_import_folder_taken(
    values: &Values,
    changes: &Changes,
    environment: &Environment,
) -> Option<Problem> {
    let is_about_folders = changes.iter().any(|(definition, value)| {
        value.is_some()
            && [
                catalogue::IMPORT_DIR,
                catalogue::BACKUP_DIR,
                catalogue::STORAGE_PATHS,
            ]
            .contains(&definition.name)
    });
    if !is_about_folders {
        return None;
    }
    // Anything not valid is reported on its own.
    let config = Config::from_lookup(merged(values, environment)).ok()?;
    let import = &config.import?.dir;
    // The Depot adds this one to the storage folders by itself.
    let library = import.join(crate::imports::LIBRARY_DIR);
    let folder = real_folder(import);
    let is_taken = config
        .storage_paths
        .iter()
        .filter(|path| **path != library)
        .chain([&config.data_dir])
        .chain(config.backup.iter().map(|backup| &backup.dir))
        .any(|other| real_folder(other).starts_with(&folder));
    is_taken.then(|| Problem {
        definition: catalogue::find(catalogue::IMPORT_DIR).expect("a setting"),
        reason: SettingProblemReason::Conflict,
        file_variable: None,
    })
}

/// Checks a change against the whole configuration. A problem that was there
/// before and that this change does not touch does not stop it: after a
/// restore without the key, secrets are typed again one section at a time.
pub fn check_change(
    before: &Values,
    changes: &[SettingChange],
    environment: &Environment,
) -> Result<Changes, ChangeError> {
    let (after, cleaned) = apply(before, changes)?;
    let known = problems(before, environment);
    let mut new: Vec<Problem> = problems(&after, environment)
        .into_iter()
        .filter(|problem| {
            let is_changed = cleaned
                .iter()
                .any(|(definition, _)| *definition == problem.definition);
            is_changed || !known.contains(problem)
        })
        .collect();
    new.extend(secrets_sent_elsewhere(
        before,
        &after,
        &cleaned,
        environment,
    ));
    new.extend(is_import_folder_taken(&after, &cleaned, environment));
    if new.is_empty() {
        Ok(cleaned)
    } else {
        Err(ChangeError::Problems(new))
    }
}

#[cfg(test)]
pub fn test_environment(pairs: &[(&str, &str)]) -> Environment {
    let mut values: BTreeMap<String, String> = [
        (config::BIND_ADDR, "127.0.0.1:8787"),
        (config::DATA_DIR, "/srv/depot"),
    ]
    .iter()
    .chain(pairs)
    .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
    .collect();
    values.retain(|_, value| !value.is_empty());
    Arc::new(move |name| values.get(name).cloned().ok_or(VarError::NotPresent))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(name: &str, value: &str) -> SettingChange {
        SettingChange {
            name: name.to_owned(),
            value: Some(value.to_owned()),
        }
    }

    fn values(pairs: &[(&str, &str)]) -> Values {
        let changes: Vec<_> = pairs
            .iter()
            .map(|(name, value)| change(name, value))
            .collect();
        apply(&Values::default(), &changes).unwrap().0
    }

    fn names(problems: &[Problem]) -> Vec<(&str, SettingProblemReason)> {
        problems
            .iter()
            .map(|problem| (problem.definition.name, problem.reason))
            .collect()
    }

    fn refused(
        before: &Values,
        changes: &[SettingChange],
        environment: &Environment,
    ) -> Vec<Problem> {
        match check_change(before, changes, environment) {
            Err(ChangeError::Problems(problems)) => problems,
            other => panic!("expected problems, got {other:?}"),
        }
    }

    #[test]
    fn a_saved_value_wins_and_clearing_it_goes_back() {
        let environment = test_environment(&[
            (config::PUBLIC_URL, "https://environment.example.org"),
            (config::STEAM_API_KEY_FILE, "/run/secrets/absent"),
        ]);
        let saved = values(&[
            ("public_url", "https://page.example.org/"),
            ("steam_api_key", "fake-steam-key"),
        ]);
        let config = resolve(&saved, &environment).unwrap().config;
        assert_eq!(
            config.public_url.as_deref(),
            Some("https://page.example.org")
        );
        assert_eq!(
            config.sources.steam.unwrap().expose(),
            "fake-steam-key",
            "the environment's file is not read"
        );

        let environment =
            test_environment(&[(config::PUBLIC_URL, "https://environment.example.org")]);
        let (cleared, _) = apply(
            &saved,
            &[
                SettingChange {
                    name: "public_url".to_owned(),
                    value: None,
                },
                change("steam_api_key", "  "),
            ],
        )
        .unwrap();
        let config = resolve(&cleared, &environment).unwrap().config;
        assert_eq!(
            config.public_url.as_deref(),
            Some("https://environment.example.org")
        );
        assert!(config.sources.steam.is_none());
    }

    #[test]
    fn problems_name_the_field_and_never_the_value() {
        let environment = test_environment(&[]);
        let secret = "http://user:hunter2@jackett:9117/api";
        let problems = refused(
            &Values::default(),
            &[
                change("public_url", "http://plain"),
                change("torznab_urls", secret),
            ],
            &environment,
        );
        assert_eq!(
            names(&problems),
            vec![
                ("public_url", SettingProblemReason::Invalid),
                ("torznab_urls", SettingProblemReason::Invalid)
            ]
        );
        assert!(!format!("{problems:?}").contains("hunter2"));

        let problems = refused(
            &Values::default(),
            &[change("igdb_client_id", "fake-id")],
            &environment,
        );
        assert_eq!(
            names(&problems),
            vec![("igdb_client_secret", SettingProblemReason::Missing)]
        );
        assert_eq!(
            check_change(
                &Values::default(),
                &[change("bind_addr", "x")],
                &environment
            ),
            Err(ChangeError::UnknownName("bind_addr".to_owned())),
            "container layout is not a setting"
        );
        let twice = [change("log_level", "info"), change("log_level", "debug")];
        assert!(check_change(&Values::default(), &twice, &environment).is_err());
        assert!(
            check_change(
                &Values::default(),
                &[change("steam_api_key", "one\ntwo")],
                &environment
            )
            .is_err()
        );
    }

    #[test]
    fn a_proxy_beside_a_certificate_is_a_conflict() {
        let environment = test_environment(&[
            (config::TLS_CERT_FILE, "/run/secrets/cert.pem"),
            (config::TLS_KEY_FILE, "/run/secrets/key.pem"),
        ]);
        let problems = refused(
            &Values::default(),
            &[change("trusted_proxy", "172.18.0.2")],
            &environment,
        );
        assert_eq!(
            names(&problems),
            vec![("trusted_proxy", SettingProblemReason::Conflict)]
        );
    }

    #[test]
    fn saving_one_qbittorrent_sign_in_puts_the_other_aside() {
        let environment = test_environment(&[
            (config::IMPORT_DIR, "/import"),
            (config::PROWLARR_URL, "http://prowlarr:9696"),
            (config::PROWLARR_API_KEY, "fake-prowlarr-key"),
            (config::QBITTORRENT_URL, "http://qbittorrent:8080"),
            (config::QBITTORRENT_USERNAME, "admin"),
            (config::QBITTORRENT_PASSWORD, "fake-password"),
        ]);
        let saved = values(&[("qbittorrent_api_key", "fake-key")]);
        let config = resolve(&saved, &environment).unwrap();
        assert!(config.left_out.is_empty());
        assert_eq!(
            config.config.acquisition.unwrap().qbittorrent.auth,
            config::QbittorrentAuth::ApiKey(Secret::new("fake-key"))
        );
        let problems = refused(
            &saved,
            &[
                change("qbittorrent_username", "sam"),
                change("qbittorrent_password", "fake"),
            ],
            &environment,
        );
        assert_eq!(
            names(&problems),
            vec![("qbittorrent_api_key", SettingProblemReason::Conflict)]
        );
    }

    #[test]
    fn a_saved_secret_stays_with_its_server() {
        use SettingProblemReason::TypeAgain;
        let environment = test_environment(&[
            (config::IMPORT_DIR, "/import"),
            (config::PROWLARR_URL, "http://prowlarr:9696"),
            (config::PROWLARR_API_KEY, "fake-prowlarr-key"),
            (config::TORZNAB_URLS, "http://jackett:9117/api?apikey=fake"),
            (config::QBITTORRENT_URL, "http://qbittorrent:8080"),
            (config::QBITTORRENT_USERNAME, "admin"),
            (config::QBITTORRENT_PASSWORD, "fake-password"),
        ]);
        let nothing = Values::default();
        for (moved, secret) in [
            (
                change("prowlarr_url", "http://other:9696"),
                "prowlarr_api_key",
            ),
            (
                change("prowlarr_url", "http://prowlarr:80"),
                "prowlarr_api_key",
            ),
            (
                change("prowlarr_url", "https://prowlarr:9696"),
                "prowlarr_api_key",
            ),
            (
                change("qbittorrent_url", "http://other:8080"),
                "qbittorrent_password",
            ),
            (
                change("flaresolverr_url", "http://other:8191"),
                "torznab_urls",
            ),
        ] {
            let problems = refused(&nothing, &[moved], &environment);
            assert_eq!(names(&problems), vec![(secret, TypeAgain)]);
        }
        // Another path on the same server, or the secret typed with it.
        let path = [change("prowlarr_url", "http://prowlarr:9696/prowlarr")];
        check_change(&nothing, &path, &environment).unwrap();
        let both = [
            change("prowlarr_url", "http://other:9696"),
            change("prowlarr_api_key", "typed"),
        ];
        check_change(&nothing, &both, &environment).unwrap();

        // Removing the typed key would send the environment's in its place.
        let (saved, _) = apply(&nothing, &both).unwrap();
        let remove = |name: &str| SettingChange {
            name: name.to_owned(),
            value: None,
        };
        let problems = refused(&saved, &[remove("prowlarr_api_key")], &environment);
        assert_eq!(names(&problems), vec![("prowlarr_api_key", TypeAgain)]);
        // Back to the environment's own address is not a choice of the page.
        let both = [remove("prowlarr_url"), remove("prowlarr_api_key")];
        check_change(&saved, &both, &environment).unwrap();
        // The same detour through qBittorrent's other sign-in.
        let saved = values(&[
            ("qbittorrent_url", "http://other:8080"),
            ("qbittorrent_api_key", "typed"),
        ]);
        let problems = refused(&saved, &[remove("qbittorrent_api_key")], &environment);
        assert_eq!(names(&problems), vec![("qbittorrent_password", TypeAgain)]);
    }

    #[test]
    fn the_import_folder_is_no_other_folder() {
        let environment = test_environment(&[
            (config::DATA_DIR, "/srv/depot"),
            (config::STORAGE_PATHS, "/games"),
            (config::BACKUP_DIR, "/mnt/nas/backups"),
        ]);
        for taken in [
            "/srv/depot",
            "/srv/",
            "/games",
            "/",
            "/mnt/nas",
            "/x/../games",
        ] {
            let problems = refused(
                &Values::default(),
                &[change("import_dir", taken)],
                &environment,
            );
            assert_eq!(
                names(&problems),
                vec![("import_dir", SettingProblemReason::Conflict)],
                "{taken}"
            );
        }
        for free in ["/import", "/games-to-add", "/games/import"] {
            check_change(
                &Values::default(),
                &[change("import_dir", free)],
                &environment,
            )
            .unwrap();
        }
        let saved = values(&[("import_dir", "/import")]);
        assert!(
            check_change(
                &saved,
                &[change("backup_dir", "/import/copies")],
                &environment
            )
            .is_err()
        );
        // An environment that has it so keeps working.
        let old = test_environment(&[
            (config::STORAGE_PATHS, "/games"),
            (config::IMPORT_DIR, "/games"),
        ]);
        check_change(&Values::default(), &[change("log_level", "debug")], &old).unwrap();
        assert!(
            resolve(&Values::default(), &old)
                .unwrap()
                .config
                .import
                .is_some()
        );
    }

    #[test]
    fn a_broken_feature_is_left_out_and_the_rest_starts() {
        // The qBittorrent password was lost with the key.
        let saved = values(&[
            ("public_url", "https://depot.example.org"),
            ("import_dir", "/import"),
            ("prowlarr_url", "http://prowlarr:9696"),
            ("prowlarr_api_key", "fake-prowlarr-key"),
            ("qbittorrent_url", "http://qbittorrent:8080"),
            ("qbittorrent_username", "admin"),
        ]);
        let environment = test_environment(&[]);
        let resolved = resolve(&saved, &environment).unwrap();
        assert!(resolved.config.acquisition.is_none());
        assert!(resolved.config.import.is_some());
        assert_eq!(
            resolved.config.public_url.as_deref(),
            Some("https://depot.example.org")
        );
        assert!(resolved.left_out.contains(&"qbittorrent_url"));
        assert!(!resolved.used.has("prowlarr_url"));

        // Other sections still save, and typing the password mends it.
        check_change(&saved, &[change("log_level", "debug")], &environment).unwrap();
        let (mended, _) = apply(&saved, &[change("qbittorrent_password", "fake")]).unwrap();
        assert!(resolve(&mended, &environment).unwrap().left_out.is_empty());

        // A broken environment still stops the Depot, by name.
        let broken = test_environment(&[(config::BACKUP_DIR, "relative")]);
        assert_eq!(
            resolve(&Values::default(), &broken).unwrap_err().invalid,
            vec![config::BACKUP_DIR]
        );
    }

    #[test]
    fn folder_lists_are_kept_one_per_line() {
        let saved = values(&[("storage_paths", "/games:/mnt/more")]);
        assert_eq!(saved.get("storage_paths"), Some("/games\n/mnt/more"));
        let saved = values(&[("storage_paths", " /games \r\n\r\n/mnt/more")]);
        assert_eq!(saved.get("storage_paths"), Some("/games\n/mnt/more"));
    }

    #[tokio::test]
    async fn secrets_are_never_in_the_database_in_plain_text() {
        let data = tempfile::tempdir().unwrap();
        let pool = crate::db::open(data.path()).await.unwrap();
        let vault = vault::Vault::open(data.path(), None);
        let (saved, changes) = apply(
            &Values::default(),
            &[
                change("steam_api_key", "fake-steam-key"),
                change("log_level", "debug"),
            ],
        )
        .unwrap();
        store::save(&pool, &vault, &changes).await.unwrap();
        store::mark_working(
            &pool,
            &vault,
            &saved,
            patina_core::api::AccessMode::Lan,
            &[],
        )
        .await
        .unwrap();
        for stage in [store::Stage::Saved, store::Stage::Working] {
            assert_eq!(
                store::load(&pool, &vault, stage).await.unwrap().values,
                saved
            );
        }

        // Backups hold the database without the key.
        let backups = tempfile::tempdir().unwrap();
        let folder = crate::backup::create(&pool, data.path(), backups.path())
            .await
            .unwrap();
        let copy = std::fs::read(folder.join(crate::db::DATABASE_FILE)).unwrap();
        let has = |needle: &[u8]| copy.windows(needle.len()).any(|window| window == needle);
        assert!(has(b"log_level") && !has(b"fake-steam-key"));
        assert!(!folder.join(vault::KEY_FILE).exists());

        // Restored elsewhere, the secret counts as not set and is reported.
        let other = tempfile::tempdir().unwrap();
        crate::backup::restore(&folder, other.path()).unwrap();
        let pool = crate::db::open(other.path()).await.unwrap();
        let vault = vault::Vault::open(other.path(), None);
        let loaded = store::load(&pool, &vault, store::Stage::Saved)
            .await
            .unwrap();
        assert!(!loaded.values.has("steam_api_key"));
        assert_eq!(loaded.values.get("log_level"), Some("debug"));
        assert!(loaded.unreadable.contains("steam_api_key"));
    }

    #[tokio::test]
    async fn reset_forgets_one_value_or_all_and_the_access_mode() {
        let pool = crate::db::test_pool().await;
        let data = tempfile::tempdir().unwrap();
        let vault = vault::Vault::open(data.path(), None);
        let (_, changes) = apply(
            &Values::default(),
            &[
                change("trusted_proxy", "172.18.0.2"),
                change("log_level", "debug"),
            ],
        )
        .unwrap();
        store::save(&pool, &vault, &changes).await.unwrap();
        let settings = crate::db::Settings {
            access_mode: patina_core::api::AccessMode::Tailscale,
            ..crate::db::Settings::default()
        };
        crate::db::save_settings(&pool, &settings).await.unwrap();

        let proxy = catalogue::find("trusted_proxy");
        assert_eq!(store::reset(&pool, proxy).await.unwrap(), 1);
        let left = store::load(&pool, &vault, store::Stage::Saved)
            .await
            .unwrap();
        assert!(!left.values.has("trusted_proxy") && left.values.has("log_level"));
        assert_eq!(store::reset(&pool, None).await.unwrap(), 1);
        assert_eq!(
            crate::db::load_settings(&pool).await.unwrap().access_mode,
            patina_core::api::AccessMode::Lan
        );
    }
}
