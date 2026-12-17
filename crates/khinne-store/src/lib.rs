#![forbid(unsafe_code)]
//! Storage abstractions for Khinne.
//!
//! Two concerns are kept separate:
//!
//! * [`SessionStore`] holds opaque transport credentials (byte blobs).
//! * [`DataStore`] holds JSON documents such as settings, counters and caches.
//!
//! In-memory implementations are the reference behavior for tests. The JSON
//! file adapter is enough for a single-process bot; the SQLite and Turso
//! adapters are deliberately skeletons until their crates are pinned.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;

use serde_json::Value;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("storage I/O failed: {0}")]
    Io(#[from] std::io::Error),
    #[error("stored JSON is invalid: {0}")]
    Json(#[from] serde_json::Error),
    #[error("storage backend is not implemented yet: {0}")]
    Unsupported(&'static str),
    #[error("store lock poisoned")]
    Poisoned,
}

/// Opaque transport session storage.
pub trait SessionStore: Send + Sync {
    fn get(&self, key: &str) -> Result<Option<Vec<u8>>, StoreError>;
    fn set(&self, key: &str, value: Vec<u8>) -> Result<(), StoreError>;
    fn remove(&self, key: &str) -> Result<(), StoreError>;
}

/// JSON document storage.
pub trait DataStore: Send + Sync {
    fn get_json(&self, key: &str) -> Result<Option<Value>, StoreError>;
    fn set_json(&self, key: &str, value: Value) -> Result<(), StoreError>;
    fn remove(&self, key: &str) -> Result<(), StoreError>;
}

#[derive(Debug, Default)]
pub struct InMemorySessionStore {
    inner: Mutex<HashMap<String, Vec<u8>>>,
}

impl InMemorySessionStore {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

impl SessionStore for InMemorySessionStore {
    fn get(&self, key: &str) -> Result<Option<Vec<u8>>, StoreError> {
        let guard = self.inner.lock().map_err(|_| StoreError::Poisoned)?;
        Ok(guard.get(key).cloned())
    }

    fn set(&self, key: &str, value: Vec<u8>) -> Result<(), StoreError> {
        let mut guard = self.inner.lock().map_err(|_| StoreError::Poisoned)?;
        guard.insert(key.to_owned(), value);
        Ok(())
    }

    fn remove(&self, key: &str) -> Result<(), StoreError> {
        let mut guard = self.inner.lock().map_err(|_| StoreError::Poisoned)?;
        guard.remove(key);
        Ok(())
    }
}

#[derive(Debug, Default)]
pub struct InMemoryDataStore {
    inner: Mutex<HashMap<String, Value>>,
}

impl InMemoryDataStore {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

impl DataStore for InMemoryDataStore {
    fn get_json(&self, key: &str) -> Result<Option<Value>, StoreError> {
        let guard = self.inner.lock().map_err(|_| StoreError::Poisoned)?;
        Ok(guard.get(key).cloned())
    }

    fn set_json(&self, key: &str, value: Value) -> Result<(), StoreError> {
        let mut guard = self.inner.lock().map_err(|_| StoreError::Poisoned)?;
        guard.insert(key.to_owned(), value);
        Ok(())
    }

    fn remove(&self, key: &str) -> Result<(), StoreError> {
        let mut guard = self.inner.lock().map_err(|_| StoreError::Poisoned)?;
        guard.remove(key);
        Ok(())
    }
}

/// JSON file adapter. The whole document is cached in memory and flushed on
/// every mutation; this is fine for the small settings/counter payloads Khinne
/// stores. Large-scale state should move to the SQLite/Turso adapters.
#[derive(Debug)]
pub struct JsonFileDataStore {
    path: PathBuf,
    inner: Mutex<HashMap<String, Value>>,
}

impl JsonFileDataStore {
    pub fn open(path: impl Into<PathBuf>) -> Result<Self, StoreError> {
        let path = path.into();
        let map = if path.exists() {
            let raw = std::fs::read_to_string(&path)?;
            if raw.trim().is_empty() {
                HashMap::new()
            } else {
                serde_json::from_str::<HashMap<String, Value>>(&raw)?
            }
        } else {
            HashMap::new()
        };
        Ok(Self {
            path,
            inner: Mutex::new(map),
        })
    }

    fn flush(&self, map: &HashMap<String, Value>) -> Result<(), StoreError> {
        if let Some(parent) = self.path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let raw = serde_json::to_string_pretty(map)?;
        let tmp = self.path.with_extension("json.tmp");
        std::fs::write(&tmp, raw)?;
        std::fs::rename(&tmp, &self.path)?;
        Ok(())
    }
}

impl DataStore for JsonFileDataStore {
    fn get_json(&self, key: &str) -> Result<Option<Value>, StoreError> {
        let guard = self.inner.lock().map_err(|_| StoreError::Poisoned)?;
        Ok(guard.get(key).cloned())
    }

    fn set_json(&self, key: &str, value: Value) -> Result<(), StoreError> {
        let mut guard = self.inner.lock().map_err(|_| StoreError::Poisoned)?;
        guard.insert(key.to_owned(), value);
        self.flush(&guard)
    }

    fn remove(&self, key: &str) -> Result<(), StoreError> {
        let mut guard = self.inner.lock().map_err(|_| StoreError::Poisoned)?;
        guard.remove(key);
        self.flush(&guard)
    }
}

/// SQLite adapter skeleton.
///
/// The storage contract is final, but the driver is not linked yet. Pinning
/// `rusqlite` (or an async equivalent) is a deliberate follow-up so that the
/// default build stays dependency-light on Termux. Callers get a clear error
/// instead of a silent data loss.
#[derive(Debug)]
pub struct SqliteDataStore {
    _path: PathBuf,
}

impl SqliteDataStore {
    #[must_use]
    pub fn skeleton(path: impl Into<PathBuf>) -> Self {
        Self { _path: path.into() }
    }
}

impl DataStore for SqliteDataStore {
    fn get_json(&self, _key: &str) -> Result<Option<Value>, StoreError> {
        Err(StoreError::Unsupported("sqlite adapter skeleton"))
    }

    fn set_json(&self, _key: &str, _value: Value) -> Result<(), StoreError> {
        Err(StoreError::Unsupported("sqlite adapter skeleton"))
    }

    fn remove(&self, _key: &str) -> Result<(), StoreError> {
        Err(StoreError::Unsupported("sqlite adapter skeleton"))
    }
}

/// Turso snapshot mirror skeleton, compiled only with the `turso` feature.
#[cfg(feature = "turso")]
#[derive(Debug)]
pub struct TursoMirror {
    _url: String,
}

#[cfg(feature = "turso")]
impl TursoMirror {
    #[must_use]
    pub fn skeleton(url: impl Into<String>) -> Self {
        Self { _url: url.into() }
    }

    pub fn snapshot(&self, _store: &dyn DataStore) -> Result<(), StoreError> {
        Err(StoreError::Unsupported("turso mirror skeleton"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn memory_session_roundtrip() {
        let store = InMemorySessionStore::new();
        assert!(store.get("k").unwrap().is_none());
        store.set("k", vec![1, 2, 3]).unwrap();
        assert_eq!(store.get("k").unwrap(), Some(vec![1, 2, 3]));
        store.remove("k").unwrap();
        assert!(store.get("k").unwrap().is_none());
    }

    #[test]
    fn memory_data_roundtrip() {
        let store = InMemoryDataStore::new();
        store.set_json("k", json!({"n": 1})).unwrap();
        assert_eq!(store.get_json("k").unwrap(), Some(json!({"n": 1})));
    }

    #[test]
    fn json_file_persists() {
        let dir = std::env::temp_dir().join(format!("khinne-store-test-{}", std::process::id()));
        let path = dir.join("data.json");
        let _ = std::fs::remove_file(&path);
        {
            let store = JsonFileDataStore::open(&path).unwrap();
            store.set_json("k", json!(42)).unwrap();
        }
        let reopened = JsonFileDataStore::open(&path).unwrap();
        assert_eq!(reopened.get_json("k").unwrap(), Some(json!(42)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sqlite_skeleton_is_explicit() {
        let store = SqliteDataStore::skeleton("ignored.db");
        assert!(matches!(
            store.get_json("k"),
            Err(StoreError::Unsupported(_))
        ));
    }
}
