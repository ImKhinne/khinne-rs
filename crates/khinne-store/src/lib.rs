#![forbid(unsafe_code)]
//! Storage abstractions for Khinne.
//!
//! Two concerns are kept separate:
//!
//! * [`SessionStore`] holds opaque transport credentials (byte blobs).
//! * [`DataStore`] holds JSON documents such as settings, counters and caches.
//!
//! In-memory implementations are the reference behavior for tests. The JSON
//! file adapter is kept for small single-file deployments. [`SqliteDataStore`]
//! is the durable local backend: it implements both [`DataStore`] and
//! [`SessionStore`] with WAL, a busy timeout, versioned migrations and
//! prepared statements. A Turso mirror remains an explicit stub.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use rusqlite::{params, Connection, OptionalExtension};
use serde_json::Value;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("storage I/O failed: {0}")]
    Io(#[from] std::io::Error),
    #[error("stored JSON is invalid: {0}")]
    Json(#[from] serde_json::Error),
    #[error("storage backend is not implemented yet: {0}")]
    Unsupported(&'static str),
    #[error("sqlite storage failed: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("incompatible storage schema: {0}")]
    Schema(String),
    #[error("database integrity check failed: {0}")]
    Integrity(String),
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

/// SQLite adapter backed by a bundled SQLite compiled from source.
///
/// One connection is guarded by a mutex; WAL mode plus `busy_timeout` keeps
/// separate processes from failing immediately on short write contention.
#[derive(Debug)]
pub struct SqliteDataStore {
    inner: Mutex<Connection>,
}

const MIGRATIONS: &[&str] = &["CREATE TABLE IF NOT EXISTS documents (
        key TEXT PRIMARY KEY NOT NULL,
        value TEXT NOT NULL
    );
    CREATE TABLE IF NOT EXISTS sessions (
        key TEXT PRIMARY KEY NOT NULL,
        value BLOB NOT NULL
    );"];

impl SqliteDataStore {
    /// Open (or create) the database, apply pending migrations and return it.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, StoreError> {
        let path = path.as_ref();
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let mut conn = Connection::open(path)?;
        conn.busy_timeout(Duration::from_secs(5))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        Self::migrate(&mut conn)?;
        Ok(Self {
            inner: Mutex::new(conn),
        })
    }

    fn migrate(conn: &mut Connection) -> Result<(), StoreError> {
        let max_version = MIGRATIONS.len() as i64;
        let current: i64 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
        if current > max_version {
            return Err(StoreError::Schema(format!(
                "database version {current} is newer than supported version {max_version}"
            )));
        }
        for (index, sql) in MIGRATIONS.iter().enumerate().skip(current as usize) {
            let tx = conn.transaction()?;
            tx.execute_batch(sql)?;
            tx.pragma_update(None, "user_version", (index + 1) as i64)?;
            tx.commit()?;
        }
        Ok(())
    }

    fn lock(&self) -> Result<std::sync::MutexGuard<'_, Connection>, StoreError> {
        self.inner.lock().map_err(|_| StoreError::Poisoned)
    }

    /// Schema version recorded in `PRAGMA user_version`.
    pub fn schema_version(&self) -> Result<i64, StoreError> {
        let guard = self.lock()?;
        Ok(guard.pragma_query_value(None, "user_version", |row| row.get(0))?)
    }

    /// Run `PRAGMA integrity_check` and fail unless SQLite reports `ok`.
    pub fn integrity_check(&self) -> Result<(), StoreError> {
        let guard = self.lock()?;
        let result: String = guard.query_row("PRAGMA integrity_check", [], |row| row.get(0))?;
        if result.eq_ignore_ascii_case("ok") {
            Ok(())
        } else {
            Err(StoreError::Integrity(result))
        }
    }
}

impl DataStore for SqliteDataStore {
    fn get_json(&self, key: &str) -> Result<Option<Value>, StoreError> {
        let guard = self.lock()?;
        let raw: Option<String> = guard
            .query_row(
                "SELECT value FROM documents WHERE key = ?1",
                params![key],
                |row| row.get(0),
            )
            .optional()?;
        match raw {
            Some(raw) => Ok(Some(serde_json::from_str(&raw)?)),
            None => Ok(None),
        }
    }

    fn set_json(&self, key: &str, value: Value) -> Result<(), StoreError> {
        let raw = serde_json::to_string(&value)?;
        let guard = self.lock()?;
        guard.execute(
            "INSERT INTO documents (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, raw],
        )?;
        Ok(())
    }

    fn remove(&self, key: &str) -> Result<(), StoreError> {
        let guard = self.lock()?;
        guard.execute("DELETE FROM documents WHERE key = ?1", params![key])?;
        Ok(())
    }
}

impl SessionStore for SqliteDataStore {
    fn get(&self, key: &str) -> Result<Option<Vec<u8>>, StoreError> {
        let guard = self.lock()?;
        Ok(guard
            .query_row(
                "SELECT value FROM sessions WHERE key = ?1",
                params![key],
                |row| row.get(0),
            )
            .optional()?)
    }

    fn set(&self, key: &str, value: Vec<u8>) -> Result<(), StoreError> {
        let guard = self.lock()?;
        guard.execute(
            "INSERT INTO sessions (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    fn remove(&self, key: &str) -> Result<(), StoreError> {
        let guard = self.lock()?;
        guard.execute("DELETE FROM sessions WHERE key = ?1", params![key])?;
        Ok(())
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

    fn temp_dir(name: &str) -> std::path::PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir().join(format!(
            "khinne-store-{name}-{}-{nanos}",
            std::process::id()
        ))
    }

    #[test]
    fn sqlite_data_crud_and_reload_persist() {
        let dir = temp_dir("sqlite-data");
        let path = dir.join("khinne.db");
        let _ = std::fs::remove_dir_all(&dir);
        {
            let store = SqliteDataStore::open(&path).unwrap();
            assert_eq!(store.schema_version().unwrap(), 1);
            store.integrity_check().unwrap();
            assert!(store.get_json("missing").unwrap().is_none());
            store.set_json("k", json!({"n": 1, "ok": true})).unwrap();
            store.set_json("k", json!({"n": 2})).unwrap();
            store.set_json("other", json!(null)).unwrap();
            DataStore::remove(&store, "other").unwrap();
        }
        {
            let reopened = SqliteDataStore::open(&path).unwrap();
            assert_eq!(reopened.schema_version().unwrap(), 1);
            assert_eq!(reopened.get_json("k").unwrap(), Some(json!({"n": 2})));
            assert!(reopened.get_json("other").unwrap().is_none());
            DataStore::remove(&reopened, "k").unwrap();
            assert!(reopened.get_json("k").unwrap().is_none());
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sqlite_session_crud_and_reload_persist() {
        let dir = temp_dir("sqlite-session");
        let path = dir.join("nested").join("session.db");
        let _ = std::fs::remove_dir_all(&dir);
        {
            let store = SqliteDataStore::open(&path).unwrap();
            assert!(SessionStore::get(&store, "wa").unwrap().is_none());
            SessionStore::set(&store, "wa", vec![0, 1, 2, 255]).unwrap();
            SessionStore::set(&store, "wa", vec![9, 8]).unwrap();
            SessionStore::set(&store, "tmp", vec![1]).unwrap();
            SessionStore::remove(&store, "tmp").unwrap();
        }
        {
            let reopened = SqliteDataStore::open(&path).unwrap();
            assert_eq!(
                SessionStore::get(&reopened, "wa").unwrap(),
                Some(vec![9, 8])
            );
            assert!(SessionStore::get(&reopened, "tmp").unwrap().is_none());
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sqlite_uses_wal_mode() {
        let dir = temp_dir("sqlite-wal");
        let path = dir.join("wal.db");
        let _ = std::fs::remove_dir_all(&dir);
        let store = SqliteDataStore::open(&path).unwrap();
        let guard = store.lock().unwrap();
        let mode: String = guard
            .query_row("PRAGMA journal_mode", [], |row| row.get(0))
            .unwrap();
        assert_eq!(mode.to_ascii_lowercase(), "wal");
        drop(guard);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
