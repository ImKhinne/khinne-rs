#![forbid(unsafe_code)]
//! Public plugin contract for Khinne.
//!
//! Plugins are plain async functions annotated with `#[khinne_plugin(...)]`.
//! The attribute macro generates the [`Plugin`] implementation and registers a
//! factory in [`PLUGIN_REGISTRY`] at compile time, so there is no runtime
//! directory scanning and no dynamic loading.

use std::collections::HashMap;
use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use khinne_types::{ChatKind, ChatScope, IncomingEvent, Locale, Permission, Reply};

pub use linkme;

/// Boxed future returned by [`Plugin::run`]. The explicit box keeps the trait
/// dyn-compatible, which the registry needs.
pub type PluginFuture<'a> = Pin<Box<dyn Future<Output = Reply> + Send + 'a>>;

/// Factory stored in the compile-time registry.
pub type PluginFactory = fn() -> Box<dyn Plugin>;

/// Populated by `#[khinne_plugin]`. Every linked crate contributes entries.
#[linkme::distributed_slice]
pub static PLUGIN_REGISTRY: [PluginFactory];

/// Static metadata declared on the plugin function.
#[derive(Debug, Clone)]
pub struct PluginMeta {
    pub name: &'static str,
    pub aliases: &'static [&'static str],
    pub category: &'static str,
    pub description: &'static str,
    pub usage: &'static str,
    pub permission: Permission,
    pub scope: ChatScope,
    pub cooldown_ms: u64,
    pub energy_cost: u32,
    pub timeout_ms: u64,
}

impl PluginMeta {
    #[must_use]
    pub fn matches_command(&self, command: &str) -> bool {
        self.name.eq_ignore_ascii_case(command)
            || self
                .aliases
                .iter()
                .any(|alias| alias.eq_ignore_ascii_case(command))
    }

    pub fn commands(&self) -> impl Iterator<Item = &'static str> + '_ {
        std::iter::once(self.name).chain(self.aliases.iter().copied())
    }
}

/// Implemented by generated plugin wrappers.
pub trait Plugin: Send + Sync {
    fn meta(&self) -> &'static PluginMeta;
    fn run<'a>(&'a self, ctx: &'a Ctx) -> PluginFuture<'a>;
}

/// Per-plugin metrics snapshot exposed to owner/stats plugins.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginMetricSnapshot {
    pub name: String,
    pub calls: u64,
    pub errors: u64,
    pub total_latency_ms: u64,
}

impl PluginMetricSnapshot {
    #[must_use]
    pub fn average_latency_ms(&self) -> f64 {
        if self.calls == 0 {
            0.0
        } else {
            self.total_latency_ms as f64 / self.calls as f64
        }
    }
}

/// Runtime controls plugins may need. Implemented by the router's control
/// handle so plugins never hold a reference to the router itself.
pub trait ControlPlane: Send + Sync {
    fn is_maintenance(&self) -> bool;
    fn set_maintenance(&self, enabled: bool);
    fn prefix(&self) -> String;
    fn set_prefix(&self, prefix: String);
    fn reload(&self) -> Result<(), String>;
    fn metrics(&self) -> Vec<PluginMetricSnapshot>;
    fn memory_guard_mb(&self) -> u64;
}

/// Everything a plugin is allowed to see.
pub struct Ctx {
    pub event: IncomingEvent,
    pub locale: Locale,
    pub prefix: String,
    pub is_owner: bool,
    pub uptime: Duration,
    pub memory_rss_mb: f64,
    pub i18n: Arc<I18n>,
    pub control: Arc<dyn ControlPlane>,
    pub metas: Vec<&'static PluginMeta>,
}

impl Ctx {
    #[must_use]
    pub fn tr(&self, key: &str) -> String {
        self.i18n.t(self.locale, key)
    }

    #[must_use]
    pub fn tr_args(&self, key: &str, args: &[(&str, &str)]) -> String {
        self.i18n.t_args(self.locale, key, args)
    }

    #[must_use]
    pub fn chat_kind(&self) -> ChatKind {
        self.event.chat_kind()
    }

    /// Command name without the prefix, if the message starts with the prefix.
    #[must_use]
    pub fn command(&self) -> Option<&str> {
        let text = self.event.text.trim_start();
        let rest = text.strip_prefix(self.prefix.as_str())?;
        rest.split_whitespace().next()
    }

    /// Arguments after the command token.
    #[must_use]
    pub fn args(&self) -> Vec<&str> {
        let text = self.event.text.trim_start();
        let rest = match text.strip_prefix(self.prefix.as_str()) {
            Some(rest) => rest,
            None => text,
        };
        rest.split_whitespace().skip(1).collect()
    }
}

/// Localization bundle. Locale files are flat `key = "value"` TOML tables.
#[derive(Debug, Clone)]
pub struct I18n {
    locales: HashMap<String, HashMap<String, String>>,
    fallback: String,
}

impl I18n {
    #[must_use]
    pub fn new(fallback: impl Into<String>) -> Self {
        Self {
            locales: HashMap::new(),
            fallback: fallback.into(),
        }
    }

    pub fn insert(&mut self, locale: &str, table: HashMap<String, String>) {
        self.locales.insert(locale.to_owned(), table);
    }

    pub fn from_toml_str(&mut self, locale: &str, raw: &str) -> Result<(), I18nError> {
        let value: toml::Value = toml::from_str(raw)?;
        let mut table = HashMap::new();
        flatten_value("", &value, &mut table);
        self.insert(locale, table);
        Ok(())
    }

    /// Load every `*.toml` file in a directory. The file stem is the locale.
    pub fn load_dir(dir: impl AsRef<Path>) -> Result<Self, I18nError> {
        let dir = dir.as_ref();
        let mut bundle = Self::new("en");
        let entries = std::fs::read_dir(dir).map_err(|source| I18nError::Read {
            path: dir.to_path_buf(),
            source,
        })?;
        for entry in entries {
            let entry = entry.map_err(|source| I18nError::Read {
                path: dir.to_path_buf(),
                source,
            })?;
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("toml") {
                continue;
            }
            let Some(locale) = path.file_stem().and_then(|stem| stem.to_str()) else {
                continue;
            };
            let raw = std::fs::read_to_string(&path).map_err(|source| I18nError::Read {
                path: path.clone(),
                source,
            })?;
            bundle.from_toml_str(locale, &raw)?;
        }
        if !bundle.locales.contains_key(&bundle.fallback) {
            if let Some(first) = bundle.locales.keys().next() {
                bundle.fallback = first.clone();
            }
        }
        Ok(bundle)
    }

    #[must_use]
    pub fn t(&self, locale: Locale, key: &str) -> String {
        self.t_args(locale, key, &[])
    }

    #[must_use]
    pub fn t_args(&self, locale: Locale, key: &str, args: &[(&str, &str)]) -> String {
        let raw = self
            .lookup(locale.as_str(), key)
            .or_else(|| self.lookup(&self.fallback, key))
            .unwrap_or(key);
        interpolate(raw, args)
    }

    fn lookup(&self, locale: &str, key: &str) -> Option<&str> {
        self.locales
            .get(locale)
            .and_then(|table| table.get(key))
            .map(String::as_str)
    }
}

fn flatten_value(prefix: &str, value: &toml::Value, out: &mut HashMap<String, String>) {
    match value {
        toml::Value::Table(map) => {
            for (key, child) in map {
                let path = if prefix.is_empty() {
                    key.clone()
                } else {
                    format!("{prefix}.{key}")
                };
                flatten_value(&path, child, out);
            }
        }
        toml::Value::String(text) => {
            out.insert(prefix.to_owned(), text.clone());
        }
        other => {
            out.insert(prefix.to_owned(), other.to_string());
        }
    }
}

fn interpolate(template: &str, args: &[(&str, &str)]) -> String {
    let mut out = template.to_owned();
    for (name, value) in args {
        out = out.replace(&format!("{{{name}}}"), value);
    }
    out
}

#[derive(Debug, thiserror::Error)]
pub enum I18nError {
    #[error("cannot read locales: {path}: {source}")]
    Read {
        path: std::path::PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("invalid locale TOML: {0}")]
    Toml(#[from] toml::de::Error),
}

/// Resident set size in MiB, read from `/proc/self/statm` on Linux.
/// Returns 0.0 where the kernel does not expose it.
#[must_use]
pub fn read_rss_mb() -> f64 {
    #[cfg(any(target_os = "linux", target_os = "android"))]
    {
        if let Ok(raw) = std::fs::read_to_string("/proc/self/statm") {
            if let Some(pages) = raw
                .split_whitespace()
                .nth(1)
                .and_then(|value| value.parse::<f64>().ok())
            {
                if pages > 0.0 {
                    return pages * 4096.0 / (1024.0 * 1024.0);
                }
            }
        }
        // Fallback for kernels/containers where statm is restricted.
        if let Ok(status) = std::fs::read_to_string("/proc/self/status") {
            for line in status.lines() {
                if let Some(rest) = line.strip_prefix("VmRSS:") {
                    if let Some(kb) = rest
                        .split_whitespace()
                        .next()
                        .and_then(|value| value.parse::<f64>().ok())
                    {
                        return kb / 1024.0;
                    }
                }
            }
        }
    }
    0.0
}

/// Compact human-readable duration, e.g. `2d 03h 11m 05s`.
#[must_use]
pub fn format_duration(duration: Duration) -> String {
    let total = duration.as_secs();
    let days = total / 86_400;
    let hours = (total % 86_400) / 3_600;
    let minutes = (total % 3_600) / 60;
    let seconds = total % 60;
    if days > 0 {
        format!("{days}d {hours:02}h {minutes:02}m {seconds:02}s")
    } else if hours > 0 {
        format!("{hours}h {minutes:02}m {seconds:02}s")
    } else if minutes > 0 {
        format!("{minutes}m {seconds:02}s")
    } else {
        format!("{seconds}s")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meta_matches_name_and_aliases() {
        let meta = PluginMeta {
            name: "ping",
            aliases: &["p"],
            category: "core",
            description: "",
            usage: "",
            permission: Permission::User,
            scope: ChatScope::Both,
            cooldown_ms: 0,
            energy_cost: 0,
            timeout_ms: 1_000,
        };
        assert!(meta.matches_command("PING"));
        assert!(meta.matches_command("p"));
        assert!(!meta.matches_command("menu"));
    }

    #[test]
    fn i18n_falls_back_to_english() {
        let mut i18n = I18n::new("en");
        i18n.from_toml_str("en", "k = \"hello {name}\"").unwrap();
        assert_eq!(i18n.t_args(Locale::Id, "k", &[("name", "x")]), "hello x");
        assert_eq!(i18n.t(Locale::Id, "missing"), "missing");
    }

    #[test]
    fn duration_formatting() {
        assert_eq!(format_duration(Duration::from_secs(5)), "5s");
        assert_eq!(format_duration(Duration::from_secs(65)), "1m 05s");
        assert_eq!(format_duration(Duration::from_secs(3_661)), "1h 01m 01s");
    }
}
