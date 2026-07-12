//! `BaseKVStore` — the store SPI contract.
//!
//! Rust port of Java `com.openjiuwen.spi.store.BaseKVStore` (abstract class)
//! and its companion `KVStoreProvider`. Java's abstract class is the surface
//! callers program against; concrete impls (`InMemoryKVStore`, `RedisStore`)
//! extend it. Rust models it as a trait with the same method set, returning
//! `Result` (Java throws `RuntimeException` on failure) and `Option` where
//! Java returns nullable `Object`.

use std::collections::BTreeMap;

use super::pipeline::KvStorePipeline;
use super::value::RedisValue;

/// The unified key-value store interface.
///
/// Mirrors Java `BaseKVStore`. Every method that Java declares `throws`
/// implicitly (via `RuntimeException`) is `Result<_, StoreError>` here; the
/// `Object` value type becomes [`RedisValue`]; the nullable returns become
/// `Option<RedisValue>` / `bool` / `i32` as appropriate.
pub trait BaseKVStore: Send + Sync {
    /// Store/overwrite a key-value pair. Java: `set(String, Object)`.
    fn set(&self, key: &str, value: &RedisValue) -> Result<(), StoreError>;

    /// Atomically set only if the key is absent. Java:
    /// `exclusiveSet(String, Object, Integer) -> boolean`. `expiry_secs` is
    /// `Some(s)` for TTL, `None` for no expiry.
    fn exclusive_set(
        &self,
        key: &str,
        value: &RedisValue,
        expiry_secs: Option<u64>,
    ) -> Result<bool, StoreError>;

    /// Retrieve a value, or `Null` if absent. Java: `get(String) -> Object`.
    fn get(&self, key: &str) -> Result<RedisValue, StoreError>;

    /// Whether the key exists. Java: `isExists(String) -> boolean`.
    fn is_exists(&self, key: &str) -> Result<bool, StoreError>;

    /// Remove a single key. Java: `delete(String)`.
    fn delete(&self, key: &str) -> Result<(), StoreError>;

    /// All key→value pairs whose key starts with `prefix`. Java:
    /// `getByPrefix(String) -> Map<String,Object>`.
    fn get_by_prefix(&self, prefix: &str) -> Result<BTreeMap<String, RedisValue>, StoreError>;

    /// Remove all keys starting with `prefix`. Java:
    /// `deleteByPrefix(String, Integer)` — `batch_size` is `Some(n)` to chunk.
    fn delete_by_prefix(&self, prefix: &str, batch_size: Option<u32>) -> Result<(), StoreError>;

    /// Bulk-get values for multiple keys (same order; `Null` for missing).
    /// Java: `mget(List<String>) -> List<Object>`.
    fn mget(&self, keys: &[&str]) -> Result<Vec<RedisValue>, StoreError>;

    /// Delete a batch of keys; returns the count removed. Java:
    /// `batchDelete(List<String>, Integer) -> int`.
    fn batch_delete(&self, keys: &[&str], batch_size: Option<u32>) -> Result<i32, StoreError>;

    /// Create a pipeline handle for batched ops. Java: `pipeline()`.
    fn pipeline(&self) -> Result<KvStorePipeline, StoreError>;
}

/// A KV store provider — discovers/creates stores by type name.
///
/// Mirrors Java `KVStoreProvider` (ServiceLoader SPI). `type_name` selects
/// the provider (e.g. `"in_memory"`, `"redis"`); `create` builds an instance
/// from a config map.
pub trait KVStoreProvider: Send + Sync {
    fn type_name(&self) -> &'static str;
    fn create(&self, conf: &BTreeMap<String, RedisValue>) -> Result<Box<dyn BaseKVStore>, StoreError>;
}

/// Error surface for KV stores — the Rust analogue of Java's
/// `RuntimeException("Failed to ...", cause)`.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("kv store error ({op}): {message}")]
    Operation { op: &'static str, message: String },

    #[error("kv store unsupported operation: {op}")]
    Unsupported { op: &'static str },

    #[error("kv store config error: {0}")]
    Config(String),
}

impl StoreError {
    pub fn operation(op: &'static str, message: impl Into<String>) -> Self {
        Self::Operation {
            op,
            message: message.into(),
        }
    }

    pub fn unsupported(op: &'static str) -> Self {
        Self::Unsupported { op }
    }

    pub fn config(message: impl Into<String>) -> Self {
        Self::Config(message.into())
    }
}

/// Convert a `RedisStoreError` (client-level) into a `StoreError` (SPI-level),
/// preserving the operation tag. Used by `RedisStore` to bubble client
/// failures up through the `BaseKVStore` trait.
impl From<super::client::RedisStoreError> for StoreError {
    fn from(e: super::client::RedisStoreError) -> Self {
        match e {
            super::client::RedisStoreError::Operation { op, message } => {
                StoreError::Operation { op, message }
            }
            super::client::RedisStoreError::Unsupported { op } => StoreError::Unsupported { op },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn store_error_conversion_preserves_op() {
        let e: StoreError = super::super::client::RedisStoreError::operation("set", "boom").into();
        assert!(matches!(e, StoreError::Operation { op: "set", .. }));
        let u: StoreError = super::super::client::RedisStoreError::unsupported("scan").into();
        assert!(matches!(u, StoreError::Unsupported { op: "scan" }));
    }

    #[test]
    fn store_error_constructors() {
        assert!(matches!(
            StoreError::operation("get", "x"),
            StoreError::Operation { op: "get", .. }
        ));
        assert!(matches!(
            StoreError::unsupported("del"),
            StoreError::Unsupported { op: "del" }
        ));
        assert!(matches!(
            StoreError::config("bad"),
            StoreError::Config(_)
        ));
    }
}
