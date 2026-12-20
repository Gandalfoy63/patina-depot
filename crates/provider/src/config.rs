//! Depot configuration, read from the environment once at startup.
//!
//! Every variable is listed in `.env.example`. Errors name the variables that
//! are missing or invalid, never their values, because some of them will be
//! secrets.

use std::env::VarError;
use std::fmt;
use std::net::SocketAddr;

use tracing_subscriber::EnvFilter;

const BIND_ADDR: &str = "PATINA_DEPOT_BIND_ADDR";
const LOG_FILTER: &str = "PATINA_DEPOT_LOG";

const DEFAULT_LOG_FILTER: &str = "info";

#[derive(Debug, Clone)]
pub struct Config {
    pub bind_addr: SocketAddr,
    pub log_filter: String,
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

impl Config {
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_lookup(|name| std::env::var(name))
    }

    /// Reads the configuration through `lookup`, so tests never touch the
    /// process environment.
    fn from_lookup(lookup: impl Fn(&str) -> Result<String, VarError>) -> Result<Self, ConfigError> {
        let mut missing = Vec::new();
        let mut invalid = Vec::new();

        let bind_addr = match lookup(BIND_ADDR) {
            Ok(value) => value.parse::<SocketAddr>().ok(),
            Err(VarError::NotPresent) => {
                missing.push(BIND_ADDR);
                None
            }
            Err(VarError::NotUnicode(_)) => None,
        };
        if bind_addr.is_none() && !missing.contains(&BIND_ADDR) {
            invalid.push(BIND_ADDR);
        }

        let log_filter = match lookup(LOG_FILTER) {
            Ok(value) => Some(value),
            Err(VarError::NotPresent) => Some(DEFAULT_LOG_FILTER.to_owned()),
            Err(VarError::NotUnicode(_)) => None,
        }
        .filter(|filter| EnvFilter::try_new(filter).is_ok());
        if log_filter.is_none() {
            invalid.push(LOG_FILTER);
        }

        match (bind_addr, log_filter) {
            (Some(bind_addr), Some(log_filter)) => Ok(Self {
                bind_addr,
                log_filter,
            }),
            _ => Err(ConfigError { missing, invalid }),
        }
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

    #[test]
    fn reads_a_complete_configuration() {
        let config = Config::from_lookup(lookup_from(&[
            (BIND_ADDR, "127.0.0.1:8787"),
            (LOG_FILTER, "debug"),
        ]))
        .expect("configuration is valid");

        assert_eq!(config.bind_addr, "127.0.0.1:8787".parse().unwrap());
        assert_eq!(config.log_filter, "debug");
    }

    #[test]
    fn defaults_the_log_filter() {
        let config = Config::from_lookup(lookup_from(&[(BIND_ADDR, "127.0.0.1:8787")]))
            .expect("configuration is valid");

        assert_eq!(config.log_filter, DEFAULT_LOG_FILTER);
    }

    #[test]
    fn lists_missing_variables_by_name() {
        let error = Config::from_lookup(lookup_from(&[])).unwrap_err();

        assert_eq!(error.missing, vec![BIND_ADDR]);
        assert!(error.invalid.is_empty());
    }

    #[test]
    fn reports_invalid_variables_without_their_values() {
        let secret_looking_value = "not-an-address-3f9c";
        let error =
            Config::from_lookup(lookup_from(&[(BIND_ADDR, secret_looking_value)])).unwrap_err();

        assert_eq!(error.invalid, vec![BIND_ADDR]);
        assert!(!error.to_string().contains(secret_looking_value));
    }
}
