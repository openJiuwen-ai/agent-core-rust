//! Store - abstract key-value store + in-memory and file-backed implementations.
//!
//! Ported from `com.openjiuwen.core.session.store.{Store, MemoryStore, FileStore}`.
//! `read` resolves a schema against the stored data (via `SessionUtils::get_by_schema`);
//! `write` deep-merges a map into the store (via `SessionUtils::update_dict`,
//! delete-on-null semantics active).

use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::{Mutex, RwLock};

use serde_json::{Map, Value};

use crate::common::exception::{BaseError, StatusCode, execution_error, system_error};
use crate::session::utils::{get_by_schema, update_dict};

/// Abstract key-value store. Mirrors Java `com.openjiuwen.core.session.store.Store`.
///
/// `read` takes a schema (`String`/`Map`/`List` as `Value`) and returns the
/// resolved value (`Value::Null` on miss) - matches Java `Store.read(Object key)`.
/// `write` deep-merges `value` into the store, surfacing IO/lock errors.
pub trait Store: Send + Sync {
    /// Read a value by schema key. Returns `Value::Null` if not found.
    /// Mirrors Java `Store.read(Object key)`.
    fn read(&self, key: &Value) -> Value;

    /// Deep-merge `value` into the store (nested-path merge via `update_dict`,
    /// delete-on-null active). Mirrors Java `Store.write(Map<String,Object> value)`.
    fn write(&self, value: &Map<String, Value>) -> Result<(), BaseError>;
}

// ---------------------------------------------------------------------------
// MemoryStore
// ---------------------------------------------------------------------------

/// In-memory store backed by a `RwLock`-guarded `Map`. Mirrors Java
/// `MemoryStore` (Java uses a plain `HashMap`; we use `serde_json::Map`).
pub struct MemoryStore {
    data: RwLock<Map<String, Value>>,
}

impl MemoryStore {
    pub fn new() -> Self {
        Self {
            data: RwLock::new(Map::new()),
        }
    }

    /// Snapshot of the underlying data (defensive copy).
    /// Mirrors Java `MemoryStore.getData()`.
    pub fn get_data(&self) -> Map<String, Value> {
        self.data.read().map(|m| m.clone()).unwrap_or_default()
    }
}

impl Default for MemoryStore {
    fn default() -> Self {
        Self::new()
    }
}

impl Store for MemoryStore {
    fn read(&self, key: &Value) -> Value {
        let guard = match self.data.read() {
            Ok(g) => g,
            Err(_) => return Value::Null, // lock poisoned -> treat as miss
        };
        // `get_by_schema` takes `&Value`; build a Value::Object view over a
        // clone of the map. (Cloning on read is correct; perf optimization is
        // deferred - the Java original also returns a fresh view.)
        let data_val = Value::Object(guard.clone());
        get_by_schema(key, &data_val).unwrap_or(Value::Null)
    }

    fn write(&self, value: &Map<String, Value>) -> Result<(), BaseError> {
        let mut guard = self
            .data
            .write()
            .map_err(|_| system_error(StatusCode::SessionError, "MemoryStore lock poisoned"))?;
        // take/merge/put: move the map out (no clone), merge, write back.
        let old_map = std::mem::take(&mut *guard);
        let mut data_val = Value::Object(old_map);
        update_dict(value, &mut data_val, false);
        if let Value::Object(m) = data_val {
            *guard = m;
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// FileStore
// ---------------------------------------------------------------------------

/// File-backed store. Mirrors Java `FileStore` - all methods `synchronized`
/// (serialized per-instance via an internal `Mutex`); load-modify-persist on
/// each `write`. Defaults to `session_store.json` in the current dir.
pub struct FileStore {
    store_path: PathBuf,
    /// Serializes read/write/get_data_snapshot per-instance (Java `synchronized`).
    lock: Mutex<()>,
}

impl FileStore {
    pub fn new() -> Self {
        Self::with_path(Path::new("session_store.json"))
    }

    /// Construct from a path, applying Java's `toAbsolutePath().normalize()`.
    pub fn with_path(store_path: &Path) -> Self {
        let store_path = normalize_path(store_path);
        Self {
            store_path,
            lock: Mutex::new(()),
        }
    }

    pub fn get_store_path(&self) -> &Path {
        &self.store_path
    }

    /// Load the store data from disk. Missing/blank file -> empty map.
    /// Mirrors Java `FileStore.loadData()` (IOException -> UncheckedIOException).
    fn load_data(&self) -> Result<Map<String, Value>, BaseError> {
        if !self.store_path.exists() {
            return Ok(Map::new());
        }
        let raw = fs::read_to_string(&self.store_path).map_err(|e| {
            execution_error(
                StatusCode::SessionError,
                &format!(
                    "Failed to read store file {}: {}",
                    self.store_path.display(),
                    e
                ),
            )
        })?;
        if raw.trim().is_empty() {
            return Ok(Map::new()); // Java isBlank
        }
        serde_json::from_str::<Map<String, Value>>(&raw).map_err(|e| {
            execution_error(
                StatusCode::SessionError,
                &format!(
                    "Failed to parse store file {}: {}",
                    self.store_path.display(),
                    e
                ),
            )
        })
    }

    /// Persist the store data as pretty JSON. Mirrors Java `FileStore.persist`
    /// (createDirectories + writeString with default pretty printer).
    fn persist(&self, data: &Map<String, Value>) -> Result<(), BaseError> {
        if let Some(parent) = self.store_path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent).map_err(|e| {
                    execution_error(
                        StatusCode::SessionError,
                        &format!(
                            "Failed to create dirs {}: {}",
                            parent.display(),
                            e
                        ),
                    )
                })?;
            }
        }
        let json = serde_json::to_string_pretty(data).map_err(|e| {
            execution_error(
                StatusCode::SessionError,
                &format!("Failed to serialize store data: {}", e),
            )
        })?;
        fs::write(&self.store_path, json).map_err(|e| {
            execution_error(
                StatusCode::SessionError,
                &format!(
                    "Failed to write store file {}: {}",
                    self.store_path.display(),
                    e
                ),
            )
        })
    }

    /// Snapshot of the store data (fresh copy loaded from disk).
    /// Mirrors Java `FileStore.getDataSnapshot()`.
    pub fn get_data_snapshot(&self) -> Result<Map<String, Value>, BaseError> {
        let _g = self.lock.lock().map_err(|_| {
            system_error(StatusCode::SessionError, "FileStore lock poisoned")
        })?;
        self.load_data()
    }
}

impl Default for FileStore {
    fn default() -> Self {
        Self::new()
    }
}

impl Store for FileStore {
    fn read(&self, key: &Value) -> Value {
        let _g = match self.lock.lock() {
            Ok(g) => g,
            Err(_) => return Value::Null,
        };
        let data = match self.load_data() {
            Ok(d) => d,
            Err(e) => {
                log::warn!(target: "session", "FileStore read failed: {e}");
                return Value::Null;
            }
        };
        let data_val = Value::Object(data);
        get_by_schema(key, &data_val).unwrap_or(Value::Null)
    }

    fn write(&self, value: &Map<String, Value>) -> Result<(), BaseError> {
        let _g = self.lock.lock().map_err(|_| {
            system_error(StatusCode::SessionError, "FileStore lock poisoned")
        })?;
        let mut data = self.load_data()?;
        let mut data_val = Value::Object(std::mem::take(&mut data));
        update_dict(value, &mut data_val, false);
        if let Value::Object(m) = data_val {
            data = m;
        }
        self.persist(&data)
    }
}

/// Java `Path.toAbsolutePath().normalize()` equivalent (Rust stdlib has no
/// `normalize`). Collapses `.` and `..` components.
fn normalize_path(path: &Path) -> PathBuf {
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir().unwrap_or_default().join(path)
    };
    let mut normalized = PathBuf::new();
    for comp in abs.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            c => normalized.push(c.as_os_str()),
        }
    }
    normalized
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn memory_store_read_after_write() {
        let store = MemoryStore::new();
        let mut data = Map::new();
        data.insert("a".to_string(), json!({"b": 1}));
        store.write(&data).unwrap();
        // Schema: string at root is a path -> data["a"]["b"].
        assert_eq!(store.read(&json!("a.b")), json!(1));
        assert_eq!(store.read(&json!("a")), json!({"b": 1}));
        assert_eq!(store.read(&json!("missing")), Value::Null);
    }

    #[test]
    fn memory_store_write_merges_nested() {
        let store = MemoryStore::new();
        let mut data = Map::new();
        data.insert("a.b".to_string(), json!(1));
        store.write(&data).unwrap();
        // Second write merges into existing `a` map.
        let mut data2 = Map::new();
        data2.insert("a.c".to_string(), json!(2));
        store.write(&data2).unwrap();
        assert_eq!(store.read(&json!("a.b")), json!(1));
        assert_eq!(store.read(&json!("a.c")), json!(2));
    }

    #[test]
    fn memory_store_write_null_deletes() {
        let store = MemoryStore::new();
        let mut data = Map::new();
        data.insert("a".to_string(), json!(1));
        data.insert("b".to_string(), json!(2));
        store.write(&data).unwrap();
        let mut del = Map::new();
        del.insert("a".to_string(), Value::Null);
        store.write(&del).unwrap();
        assert_eq!(store.read(&json!("a")), Value::Null);
        assert_eq!(store.read(&json!("b")), json!(2));
    }

    #[test]
    fn memory_store_get_data_snapshot() {
        let store = MemoryStore::new();
        let mut data = Map::new();
        data.insert("k".to_string(), json!(42));
        store.write(&data).unwrap();
        let snap = store.get_data();
        assert_eq!(snap.get("k").unwrap(), &json!(42));
    }

    #[test]
    fn file_store_round_trip() {
        let dir = std::env::temp_dir().join(format!(
            "file_store_round_trip_{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("store.json");
        let store = FileStore::with_path(&path);
        assert!(!path.exists()); // not created until write
        let mut data = Map::new();
        data.insert("a.b".to_string(), json!(1));
        store.write(&data).unwrap();
        assert!(path.exists());
        // Fresh instance reads the persisted data.
        let store2 = FileStore::with_path(&path);
        assert_eq!(store2.read(&json!("a.b")), json!(1));
        // Merge persists again.
        let mut data2 = Map::new();
        data2.insert("a.c".to_string(), json!(2));
        store2.write(&data2).unwrap();
        let store3 = FileStore::with_path(&path);
        assert_eq!(store3.read(&json!("a.b")), json!(1));
        assert_eq!(store3.read(&json!("a.c")), json!(2));
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_dir(&dir);
    }

    #[test]
    fn file_store_missing_file_reads_null() {
        let path = std::env::temp_dir().join(format!(
            "file_store_missing_{}.json",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        let store = FileStore::with_path(&path);
        assert_eq!(store.read(&json!("anything")), Value::Null);
    }

    #[test]
    fn normalize_path_collapses_dotdot() {
        let p = normalize_path(Path::new("a/./b/../c.json"));
        let cwd = std::env::current_dir().unwrap();
        assert_eq!(p, cwd.join("a").join("c.json"));
    }
}
