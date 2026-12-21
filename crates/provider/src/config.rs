//! Depot configuration, read from the environment once at startup.
//!
//! Every variable is listed in `.env.example`. Errors name the variables that
//! are missing or invalid, never their values, because some of them will be
//! secrets.

use std::env::VarError;
use std::fmt;
use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;

use tracing_subscriber::EnvFilter;

const BIND_ADDR: &str = "PATINA_DEPOT_BIND_ADDR";
const LOG_FILTER: &str = "PATINA_DEPOT_LOG";
const DATA_DIR: &str = "PATINA_DEPOT_DATA_DIR";
const STORAGE_PATHS: &str = "PATINA_DEPOT_STORAGE_PATHS";
const PUBLIC_URL: &str = "PATINA_DEPOT_PUBLIC_URL";
const TLS_CERT_FILE: &str = "PATINA_DEPOT_TLS_CERT_FILE";
const TLS_KEY_FILE: &str = "PATINA_DEPOT_TLS_KEY_FILE";
const TRUSTED_PROXY: &str = "PATINA_DEPOT_TRUSTED_PROXY";
const ADMIN_DIR: &str = "PATINA_DEPOT_ADMIN_DIR";
const IMPORT_DIR: &str = "PATINA_DEPOT_IMPORT_DIR";
const MAX_IMPORT_GB: &str = "PATINA_DEPOT_MAX_IMPORT_GB";
const DEFAULT_MAX_IMPORT_GB: u64 = 256;
const MAX_MAX_IMPORT_GB: u64 = 16 * 1024;
const BYTES_PER_GB: u64 = 1_000_000_000;
const BACKUP_DIR: &str = "PATINA_DEPOT_BACKUP_DIR";
const BACKUP_INTERVAL_HOURS: &str = "PATINA_DEPOT_BACKUP_INTERVAL_HOURS";
const BACKUP_KEEP: &str = "PATINA_DEPOT_BACKUP_KEEP";

const DEFAULT_BACKUP_INTERVAL_HOURS: u32 = 24;
const MAX_BACKUP_INTERVAL_HOURS: u32 = 24 * 30;
const DEFAULT_BACKUP_KEEP: u32 = 7;
const MAX_BACKUP_KEEP: u32 = 365;

const DEFAULT_LOG_FILTER: &str = "info";

#[derive(Debug, Clone)]
pub struct Config {
    pub bind_addr: SocketAddr,
    pub log_filter: String,
    /// Database, certificate and work files.
    pub data_dir: PathBuf,
    /// Folders the games are stored in, in the library layout.
    pub storage_paths: Vec<PathBuf>,
    /// The address launchers use, written into link URLs. Defaults to the
    /// bind address.
    pub public_url: Option<String>,
    pub tls: TlsSource,
    /// Built admin UI. The admin UI is not served when unset.
    pub admin_dir: Option<PathBuf>,
    /// Scheduled backups; off when no folder is set.
    pub backup: Option<BackupConfig>,
    /// Uploads and imports; off when no folder is set. Its `library`
    /// folder is also in `storage_paths`.
    pub import: Option<ImportConfig>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportConfig {
    /// The only folder the Depot writes games to.
    pub dir: PathBuf,
    /// Largest upload, and largest unpacked archive.
    pub max_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupConfig {
    /// A folder, such as a mounted NAS share.
    pub dir: PathBuf,
    pub interval_hours: u32,
    /// How many backups to keep; older ones are deleted.
    pub keep: u32,
}

/// Where HTTPS comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TlsSource {
    /// A certificate the Depot generates once and keeps in the data folder.
    SelfSigned,
    /// The owner's certificate and key files.
    Files { cert: PathBuf, key: PathBuf },
    /// A reverse proxy at this address terminates TLS. The Depot serves
    /// plain HTTP to it alone.
    Proxy(IpAddr),
}

#[derive(Debug, PartialEq, Eq)]
pub struct ConfigError {
    pub missing: Vec<&'static str>,
    pub invalid: Vec<&'static str>,
}

impl fmt::Display for ConfigError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "the Depot configuration is not valid.")?;
        if !self.missing.is_empty() {
            write!(formatter, " Set: {}.", self.missing.join(", "))?;
        }
        if !self.invalid.is_empty() {
            write!(formatter, " Fix: {}.", self.invalid.join(", "))?;
        }
        write!(formatter, " See .env.example for every variable.")
    }
}

impl std::error::Error for ConfigError {}

/// Collects every problem before failing, so the owner fixes them in one go.
struct Reader<F> {
    lookup: F,
    missing: Vec<&'static str>,
    invalid: Vec<&'static str>,
}

impl<F: Fn(&str) -> Result<String, VarError>> Reader<F> {
    fn optional(&mut self, name: &'static str) -> Option<String> {
        match (self.lookup)(name) {
            Ok(value) if value.trim().is_empty() => None,
            Ok(value) => Some(value),
            Err(VarError::NotPresent) => None,
            Err(VarError::NotUnicode(_)) => {
                self.invalid.push(name);
                None
            }
        }
    }

    fn required(&mut self, name: &'static str) -> Option<String> {
        let value = self.optional(name);
        if value.is_none() && !self.invalid.contains(&name) {
            self.missing.push(name);
        }
        value
    }

    fn parsed<T>(
        &mut self,
        name: &'static str,
        value: Option<String>,
        parse: impl Fn(&str) -> Option<T>,
    ) -> Option<T> {
        let value = value?;
        let parsed = parse(value.trim());
        if parsed.is_none() {
            self.invalid.push(name);
        }
        parsed
    }
}

fn absolute_path(value: &str) -> Option<PathBuf> {
    let path = PathBuf::from(value);
    path.is_absolute().then_some(path)
}

fn https_url(value: &str) -> Option<String> {
    let rest = value.strip_prefix("https://")?;
    let is_plain_host = !rest.is_empty()
        && !rest.contains(['?', '#', '@', ' '])
        && rest.trim_end_matches('/').split('/').count() == 1;
    is_plain_host.then(|| value.trim_end_matches('/').to_owned())
}

impl Config {
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_lookup(|name| std::env::var(name))
    }

    /// Reads the configuration through `lookup`, so tests never touch the
    /// process environment.
    fn from_lookup(lookup: impl Fn(&str) -> Result<String, VarError>) -> Result<Self, ConfigError> {
        let mut reader = Reader {
            lookup,
            missing: Vec::new(),
            invalid: Vec::new(),
        };

        let bind_value = reader.required(BIND_ADDR);
        let bind_addr = reader.parsed(BIND_ADDR, bind_value, |value| {
            value.parse::<SocketAddr>().ok()
        });

        let log_filter = reader
            .optional(LOG_FILTER)
            .unwrap_or_else(|| DEFAULT_LOG_FILTER.to_owned());
        let log_filter = if EnvFilter::try_new(&log_filter).is_ok() {
            Some(log_filter)
        } else {
            reader.invalid.push(LOG_FILTER);
            None
        };

        let data_value = reader.required(DATA_DIR);
        let data_dir = reader.parsed(DATA_DIR, data_value, absolute_path);

        let storage_paths = match reader.optional(STORAGE_PATHS) {
            None => Some(Vec::new()),
            Some(value) => {
                let paths: Vec<PathBuf> = std::env::split_paths(&value).collect();
                if paths.iter().all(|path| path.is_absolute()) {
                    Some(paths)
                } else {
                    reader.invalid.push(STORAGE_PATHS);
                    None
                }
            }
        };

        let public_value = reader.optional(PUBLIC_URL);
        let public_url = reader.parsed(PUBLIC_URL, public_value.clone(), https_url);
        let is_public_url_ok = public_value.is_none() || public_url.is_some();

        let cert_value = reader.optional(TLS_CERT_FILE);
        let key_value = reader.optional(TLS_KEY_FILE);
        let cert = reader.parsed(TLS_CERT_FILE, cert_value.clone(), absolute_path);
        let key = reader.parsed(TLS_KEY_FILE, key_value.clone(), absolute_path);
        let proxy_value = reader.optional(TRUSTED_PROXY);
        let proxy = reader.parsed(TRUSTED_PROXY, proxy_value.clone(), |value| {
            value.parse::<IpAddr>().ok()
        });
        let tls = match (
            cert_value.is_some(),
            key_value.is_some(),
            proxy_value.is_some(),
        ) {
            (false, false, false) => Some(TlsSource::SelfSigned),
            (true, true, false) => cert
                .zip(key)
                .map(|(cert, key)| TlsSource::Files { cert, key }),
            (false, false, true) => proxy.map(TlsSource::Proxy),
            (true, false, _) => {
                reader.missing.push(TLS_KEY_FILE);
                None
            }
            (false, true, _) => {
                reader.missing.push(TLS_CERT_FILE);
                None
            }
            // Both a certificate and a proxy: one of them would be ignored.
            (true, true, true) => {
                reader.invalid.push(TRUSTED_PROXY);
                None
            }
        };

        let admin_value = reader.optional(ADMIN_DIR);
        let admin_dir = reader.parsed(ADMIN_DIR, admin_value.clone(), absolute_path);
        let is_admin_dir_ok = admin_value.is_none() || admin_dir.is_some();

        let import_value = reader.optional(IMPORT_DIR);
        let import_dir = reader.parsed(IMPORT_DIR, import_value.clone(), absolute_path);
        let max_import_value = reader.optional(MAX_IMPORT_GB);
        let max_import_gb = match max_import_value {
            None => Some(DEFAULT_MAX_IMPORT_GB),
            value => reader.parsed(MAX_IMPORT_GB, value, |text| {
                text.parse::<u64>()
                    .ok()
                    .filter(|gigabytes| (1..=MAX_MAX_IMPORT_GB).contains(gigabytes))
            }),
        };
        let is_import_ok =
            (import_value.is_none() || import_dir.is_some()) && max_import_gb.is_some();
        let import = import_dir.map(|dir| ImportConfig {
            dir,
            max_bytes: max_import_gb.unwrap_or(DEFAULT_MAX_IMPORT_GB) * BYTES_PER_GB,
        });
        // Imported games are scanned like any storage path.
        let storage_paths = storage_paths.map(|mut paths| {
            if let Some(import) = &import {
                paths.push(import.dir.join(crate::imports::LIBRARY_DIR));
            }
            paths
        });

        let backup_value = reader.optional(BACKUP_DIR);
        let backup_dir = reader.parsed(BACKUP_DIR, backup_value.clone(), absolute_path);
        let interval_value = reader.optional(BACKUP_INTERVAL_HOURS);
        let interval_hours = match interval_value {
            None => Some(DEFAULT_BACKUP_INTERVAL_HOURS),
            value => reader.parsed(BACKUP_INTERVAL_HOURS, value, |text| {
                text.parse::<u32>()
                    .ok()
                    .filter(|hours| (1..=MAX_BACKUP_INTERVAL_HOURS).contains(hours))
            }),
        };
        let keep_value = reader.optional(BACKUP_KEEP);
        let keep = match keep_value {
            None => Some(DEFAULT_BACKUP_KEEP),
            value => reader.parsed(BACKUP_KEEP, value, |text| {
                text.parse::<u32>()
                    .ok()
                    .filter(|keep| (1..=MAX_BACKUP_KEEP).contains(keep))
            }),
        };
        let is_backup_ok = (backup_value.is_none() || backup_dir.is_some())
            && interval_hours.is_some()
            && keep.is_some();
        let backup = backup_dir.map(|dir| BackupConfig {
            dir,
            interval_hours: interval_hours.unwrap_or(DEFAULT_BACKUP_INTERVAL_HOURS),
            keep: keep.unwrap_or(DEFAULT_BACKUP_KEEP),
        });

        let Reader {
            missing, invalid, ..
        } = reader;
        match (bind_addr, log_filter, data_dir, storage_paths, tls) {
            (Some(bind_addr), Some(log_filter), Some(data_dir), Some(storage_paths), Some(tls))
                if is_public_url_ok
                    && is_admin_dir_ok
                    && is_backup_ok
                    && is_import_ok
                    && invalid.is_empty()
                    && missing.is_empty() =>
            {
                Ok(Self {
                    bind_addr,
                    log_filter,
                    data_dir,
                    storage_paths,
                    public_url,
                    tls,
                    admin_dir,
                    backup,
                    import,
                })
            }
            _ => Err(ConfigError { missing, invalid }),
        }
    }

    /// The base URL launchers use, as written into link URLs.
    pub fn launcher_url(&self) -> String {
        self.public_url
            .clone()
            .unwrap_or_else(|| format!("https://{}", self.bind_addr))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    fn lookup_from(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Result<String, VarError> + use<> {
        let values: HashMap<String, String> = pairs
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect();
        move |name| values.get(name).cloned().ok_or(VarError::NotPresent)
    }

    const MINIMAL: [(&str, &str); 2] = [(BIND_ADDR, "127.0.0.1:8787"), (DATA_DIR, "/srv/depot")];

    fn with(extra: &[(&'static str, &'static str)]) -> Vec<(&'static str, &'static str)> {
        let mut pairs = MINIMAL.to_vec();
        pairs.extend_from_slice(extra);
        pairs
    }

    #[test]
    fn reads_a_complete_configuration() {
        let config = Config::from_lookup(lookup_from(&with(&[
            (LOG_FILTER, "debug"),
            (STORAGE_PATHS, "/games:/mnt/more"),
            (PUBLIC_URL, "https://depot.example.org/"),
            (ADMIN_DIR, "/app/admin"),
        ])))
        .expect("configuration is valid");

        assert_eq!(config.bind_addr, "127.0.0.1:8787".parse().unwrap());
        assert_eq!(config.log_filter, "debug");
        assert_eq!(config.data_dir, PathBuf::from("/srv/depot"));
        assert_eq!(
            config.storage_paths,
            vec![PathBuf::from("/games"), PathBuf::from("/mnt/more")]
        );
        assert_eq!(config.launcher_url(), "https://depot.example.org");
        assert_eq!(config.tls, TlsSource::SelfSigned);
        assert_eq!(config.admin_dir, Some(PathBuf::from("/app/admin")));
    }

    #[test]
    fn defaults_the_log_filter_and_the_launcher_url() {
        let config = Config::from_lookup(lookup_from(&MINIMAL)).expect("configuration is valid");

        assert_eq!(config.log_filter, DEFAULT_LOG_FILTER);
        assert_eq!(config.launcher_url(), "https://127.0.0.1:8787");
        assert!(config.storage_paths.is_empty());
    }

    #[test]
    fn lists_missing_variables_by_name() {
        let error = Config::from_lookup(lookup_from(&[])).unwrap_err();

        assert_eq!(error.missing, vec![BIND_ADDR, DATA_DIR]);
        assert!(error.invalid.is_empty());
    }

    #[test]
    fn reports_invalid_variables_without_their_values() {
        let secret_looking_value = "not-an-address-3f9c";
        let error = Config::from_lookup(lookup_from(&[
            (BIND_ADDR, secret_looking_value),
            (DATA_DIR, "relative/path"),
            (PUBLIC_URL, "http://plain.example.org"),
        ]))
        .unwrap_err();

        assert_eq!(error.invalid, vec![BIND_ADDR, DATA_DIR, PUBLIC_URL]);
        assert!(!error.to_string().contains(secret_looking_value));
    }

    #[test]
    fn a_certificate_needs_its_key() {
        let error = Config::from_lookup(lookup_from(&with(&[(TLS_CERT_FILE, "/certs/depot.pem")])))
            .unwrap_err();
        assert_eq!(error.missing, vec![TLS_KEY_FILE]);

        let config = Config::from_lookup(lookup_from(&with(&[
            (TLS_CERT_FILE, "/certs/depot.pem"),
            (TLS_KEY_FILE, "/certs/depot-key.pem"),
        ])))
        .expect("configuration is valid");
        assert!(matches!(config.tls, TlsSource::Files { .. }));
    }

    #[test]
    fn a_proxy_replaces_the_certificate() {
        let config = Config::from_lookup(lookup_from(&with(&[(TRUSTED_PROXY, "172.18.0.2")])))
            .expect("configuration is valid");
        assert_eq!(config.tls, TlsSource::Proxy("172.18.0.2".parse().unwrap()));

        let error = Config::from_lookup(lookup_from(&with(&[
            (TRUSTED_PROXY, "172.18.0.2"),
            (TLS_CERT_FILE, "/certs/depot.pem"),
            (TLS_KEY_FILE, "/certs/depot-key.pem"),
        ])))
        .unwrap_err();
        assert_eq!(error.invalid, vec![TRUSTED_PROXY]);
    }

    #[test]
    fn rejects_relative_storage_paths() {
        let error = Config::from_lookup(lookup_from(&with(&[(STORAGE_PATHS, "/games:games")])))
            .unwrap_err();
        assert_eq!(error.invalid, vec![STORAGE_PATHS]);
    }

    #[test]
    fn backups_are_off_without_a_folder() {
        let config = Config::from_lookup(lookup_from(&with(&[]))).unwrap();
        assert_eq!(config.backup, None);
    }

    #[test]
    fn reads_backup_settings_with_defaults() {
        let config = Config::from_lookup(lookup_from(&with(&[(BACKUP_DIR, "/backups")]))).unwrap();
        assert_eq!(
            config.backup,
            Some(BackupConfig {
                dir: PathBuf::from("/backups"),
                interval_hours: DEFAULT_BACKUP_INTERVAL_HOURS,
                keep: DEFAULT_BACKUP_KEEP,
            })
        );
    }

    #[test]
    fn names_invalid_backup_settings() {
        let error = Config::from_lookup(lookup_from(&with(&[
            (BACKUP_DIR, "relative/backups"),
            (BACKUP_INTERVAL_HOURS, "0"),
            (BACKUP_KEEP, "many"),
        ])))
        .unwrap_err();
        assert_eq!(
            error.invalid,
            vec![BACKUP_DIR, BACKUP_INTERVAL_HOURS, BACKUP_KEEP]
        );
    }

    #[test]
    fn the_import_library_is_a_storage_path() {
        let config = Config::from_lookup(lookup_from(&with(&[
            (STORAGE_PATHS, "/games"),
            (IMPORT_DIR, "/import"),
            (MAX_IMPORT_GB, "10"),
        ])))
        .unwrap();
        assert_eq!(
            config.storage_paths,
            vec![PathBuf::from("/games"), PathBuf::from("/import/library")]
        );
        assert_eq!(
            config.import,
            Some(ImportConfig {
                dir: PathBuf::from("/import"),
                max_bytes: 10 * BYTES_PER_GB
            })
        );
    }

    #[test]
    fn names_invalid_import_settings() {
        let error = Config::from_lookup(lookup_from(&with(&[
            (IMPORT_DIR, "import"),
            (MAX_IMPORT_GB, "0"),
        ])))
        .unwrap_err();
        assert_eq!(error.invalid, vec![IMPORT_DIR, MAX_IMPORT_GB]);
    }
}
