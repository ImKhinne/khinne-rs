#![forbid(unsafe_code)]
//! Configuration loading for Khinne.
//!
//! The loader is deliberately strict: a typo in `config.toml` is an error, not
//! a silently ignored key. Environment variables may override scalar values,
//! which keeps container deployments (Pterodactyl, Docker, systemd) simple.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use khinne_types::Locale;
use serde::{Deserialize, Serialize};

pub mod redact;

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("cannot read {path}: {source}")]
    Read {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("invalid TOML in {path}: {source}")]
    Parse {
        path: PathBuf,
        #[source]
        source: toml::de::Error,
    },
    #[error("invalid configuration: {0}")]
    Invalid(String),
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub bot: BotConfig,
    pub limits: LimitsConfig,
    pub store: StoreConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BotConfig {
    pub prefix: String,
    pub owner: Vec<String>,
    pub locale: String,
    pub maintenance: bool,
}

impl Default for BotConfig {
    fn default() -> Self {
        Self {
            prefix: "!".to_owned(),
            owner: Vec::new(),
            locale: "id".to_owned(),
            maintenance: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LimitsConfig {
    pub memory_guard_mb: u64,
    pub rate_limit_per_min: u32,
    pub plugin_timeout_ms: u64,
    pub dedup_capacity: usize,
}

impl Default for LimitsConfig {
    fn default() -> Self {
        Self {
            memory_guard_mb: 256,
            rate_limit_per_min: 30,
            plugin_timeout_ms: 5_000,
            dedup_capacity: 2_048,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct StoreConfig {
    pub data_path: String,
    pub session_path: String,
    pub db_path: String,
}

impl Default for StoreConfig {
    fn default() -> Self {
        Self {
            data_path: "data/khinne.json".to_owned(),
            session_path: "data/session.json".to_owned(),
            db_path: "data/khinne.db".to_owned(),
        }
    }
}

impl Config {
    /// Load a config file, apply environment overrides, then validate.
    pub fn load(path: impl AsRef<Path>) -> Result<Self, ConfigError> {
        let path = path.as_ref();
        let raw = std::fs::read_to_string(path).map_err(|source| ConfigError::Read {
            path: path.to_path_buf(),
            source,
        })?;
        Self::from_toml_str(&raw, path)
    }

    pub fn from_toml_str(raw: &str, path: &Path) -> Result<Self, ConfigError> {
        let mut config: Config = toml::from_str(raw).map_err(|source| ConfigError::Parse {
            path: path.to_path_buf(),
            source,
        })?;
        config.apply_env();
        config.validate()?;
        Ok(config)
    }

    pub fn locale(&self) -> Locale {
        Locale::parse(&self.bot.locale).unwrap_or_default()
    }

    /// Apply environment overrides. Empty values are ignored so that an unset
    /// variable in a shell profile cannot blank out a valid config.
    pub fn apply_env(&mut self) {
        if let Some(value) = env_non_empty("KHINNE_PREFIX") {
            self.bot.prefix = value;
        }
        if let Some(value) = env_non_empty("KHINNE_OWNER") {
            let owners: Vec<String> = value
                .split(',')
                .map(normalize_owner)
                .filter(|entry| !entry.is_empty())
                .collect();
            if !owners.is_empty() {
                self.bot.owner = owners;
            }
        }
        if let Some(value) = env_non_empty("KHINNE_LOCALE") {
            self.bot.locale = value;
        }
        if let Some(value) = env_non_empty("KHINNE_MAINTENANCE") {
            if let Some(parsed) = parse_bool(&value) {
                self.bot.maintenance = parsed;
            }
        }
        if let Some(value) = env_non_empty("KHINNE_MEMORY_GUARD_MB") {
            if let Ok(parsed) = value.parse() {
                self.limits.memory_guard_mb = parsed;
            }
        }
        if let Some(value) = env_non_empty("KHINNE_RATE_LIMIT_PER_MIN") {
            if let Ok(parsed) = value.parse() {
                self.limits.rate_limit_per_min = parsed;
            }
        }
        if let Some(value) = env_non_empty("KHINNE_PLUGIN_TIMEOUT_MS") {
            if let Ok(parsed) = value.parse() {
                self.limits.plugin_timeout_ms = parsed;
            }
        }
    }

    /// Reject configurations that would misbehave at runtime.
    pub fn validate(&self) -> Result<(), ConfigError> {
        let prefix = &self.bot.prefix;
        if prefix.is_empty() || prefix.chars().count() > 8 {
            return Err(ConfigError::Invalid(
                "bot.prefix must contain 1 to 8 characters".to_owned(),
            ));
        }
        if prefix.chars().any(char::is_whitespace) {
            return Err(ConfigError::Invalid(
                "bot.prefix must not contain whitespace".to_owned(),
            ));
        }
        if Locale::parse(&self.bot.locale).is_none() {
            return Err(ConfigError::Invalid(format!(
                "bot.locale must be one of: id, en (got {:?})",
                self.bot.locale
            )));
        }
        for owner in &self.bot.owner {
            if !is_valid_owner(owner) {
                return Err(ConfigError::Invalid(format!(
                    "bot.owner entry {:?} must be 8 to 20 digits",
                    redact::mask_phone(owner)
                )));
            }
        }
        let limits = &self.limits;
        if !(64..=4_096).contains(&limits.memory_guard_mb) {
            return Err(ConfigError::Invalid(
                "limits.memory_guard_mb must be between 64 and 4096".to_owned(),
            ));
        }
        if !(1..=100_000).contains(&limits.rate_limit_per_min) {
            return Err(ConfigError::Invalid(
                "limits.rate_limit_per_min must be between 1 and 100000".to_owned(),
            ));
        }
        if !(100..=120_000).contains(&limits.plugin_timeout_ms) {
            return Err(ConfigError::Invalid(
                "limits.plugin_timeout_ms must be between 100 and 120000".to_owned(),
            ));
        }
        if !(16..=1_000_000).contains(&limits.dedup_capacity) {
            return Err(ConfigError::Invalid(
                "limits.dedup_capacity must be between 16 and 1000000".to_owned(),
            ));
        }
        if self.store.data_path.trim().is_empty()
            || self.store.session_path.trim().is_empty()
            || self.store.db_path.trim().is_empty()
        {
            return Err(ConfigError::Invalid(
                "store paths must not be empty".to_owned(),
            ));
        }
        Ok(())
    }

    /// Owner comparison helper that tolerates formatting differences.
    #[must_use]
    pub fn is_owner(&self, candidate: &str) -> bool {
        let normalized = normalize_owner(candidate);
        !normalized.is_empty() && self.bot.owner.iter().any(|owner| owner == &normalized)
    }
}

fn env_non_empty(key: &str) -> Option<String> {
    match std::env::var(key) {
        Ok(value) if !value.trim().is_empty() => Some(value.trim().to_owned()),
        _ => None,
    }
}

fn parse_bool(value: &str) -> Option<bool> {
    match value.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Some(true),
        "0" | "false" | "no" | "off" => Some(false),
        _ => None,
    }
}

/// Strip every non-digit so `+62 811-222` and `62811222` compare equal.
#[must_use]
pub fn normalize_owner(value: &str) -> String {
    value.chars().filter(char::is_ascii_digit).collect()
}

fn is_valid_owner(value: &str) -> bool {
    let digits = normalize_owner(value);
    (8..=20).contains(&digits.len())
        && value
            .chars()
            .all(|c| c.is_ascii_digit() || "+- ".contains(c))
}

/// Polling config watcher used for hot reload.
///
/// A polling watcher is intentionally used instead of a filesystem-notify
/// dependency: it is portable, dependency-free and predictable on Termux,
/// where inotify support is inconsistent.
#[derive(Debug)]
pub struct ConfigWatcher {
    path: PathBuf,
    last_modified: Option<SystemTime>,
    current: Config,
}

impl ConfigWatcher {
    pub fn new(path: impl Into<PathBuf>) -> Result<Self, ConfigError> {
        let path = path.into();
        let current = Config::load(&path)?;
        let last_modified = modified_at(&path);
        Ok(Self {
            path,
            last_modified,
            current,
        })
    }

    #[must_use]
    pub fn current(&self) -> &Config {
        &self.current
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Reload when the file changed. Returns the new config when it was applied.
    pub fn poll(&mut self) -> Result<Option<Config>, ConfigError> {
        let modified = modified_at(&self.path);
        if modified.is_none() || modified == self.last_modified {
            return Ok(None);
        }
        let config = Config::load(&self.path)?;
        self.last_modified = modified;
        self.current = config.clone();
        Ok(Some(config))
    }
}

fn modified_at(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path)
        .and_then(|meta| meta.modified())
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(raw: &str) -> Result<Config, ConfigError> {
        Config::from_toml_str(raw, Path::new("test.toml"))
    }

    #[test]
    fn defaults_are_valid() {
        parse("").expect("empty config uses defaults");
    }

    #[test]
    fn rejects_unknown_keys() {
        let err = parse("[bot]\nprefx = \"!\"\n").unwrap_err();
        assert!(matches!(err, ConfigError::Parse { .. }));
    }

    #[test]
    fn rejects_bad_locale() {
        let err = parse("[bot]\nlocale = \"fr\"\n").unwrap_err();
        assert!(err.to_string().contains("locale"));
    }

    #[test]
    fn rejects_tiny_memory_guard() {
        let err = parse("[limits]\nmemory_guard_mb = 8\n").unwrap_err();
        assert!(err.to_string().contains("memory_guard_mb"));
    }

    #[test]
    fn owner_normalization_and_match() {
        let mut config = Config::default();
        config.bot.owner = vec!["628111222333".to_owned()];
        assert!(config.is_owner("+62 811-1222-333"));
        assert!(!config.is_owner("628000000000"));
    }

    #[test]
    fn rejects_empty_store_paths() {
        let err = parse("[store]\ndb_path = \"\"\n").unwrap_err();
        assert!(err.to_string().contains("store paths"));
    }

    #[test]
    fn owner_validation_redacts_in_error() {
        let err = parse("[bot]\nowner = [\"abc\"]\n").unwrap_err();
        let message = err.to_string();
        assert!(message.contains("must be 8 to 20 digits"));
    }
}
