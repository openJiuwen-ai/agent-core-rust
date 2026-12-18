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

// 同时适配 SQLite 批量删除的占位符上限。
pub(super) const KEY_BATCH_SIZE: usize = 512;

pub(super) fn visit_batches(
    keys: &[String],
    visit: &mut dyn FnMut(&[String]) -> Result<bool, StoreError>,
) -> Result<(), StoreError> {
    for batch in keys.chunks(KEY_BATCH_SIZE) {
        if !visit(batch)? {
            break;
        }
    }
    Ok(())
}

// 每次取 >= start 的一页有序键。回调可以删除当前页，因此不能用 OFFSET 翻页。
pub(super) fn visit_ordered_keys(
    prefix: &str,
    visit: &mut dyn FnMut(&[String]) -> Result<bool, StoreError>,
    mut fetch: impl FnMut(&str, usize) -> Result<Vec<String>, StoreError>,
) -> Result<(), StoreError> {
    let mut start = prefix.to_owned();
    loop {
        let mut keys = fetch(&start, KEY_BATCH_SIZE)?;
        let count = keys.iter().take_while(|k| k.starts_with(prefix)).count();
        keys.truncate(count);
        if keys.is_empty() || !visit(&keys)? || count < KEY_BATCH_SIZE {
            return Ok(());
        }
        // NUL 是最小的 UTF-8 字节，拼接后恰好跳过上一页最后一个键。
        start = keys.pop().unwrap();
        start.push('\0');
    }
}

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

    /// 分批访问以 `prefix` 字面量开头的键名，用于检查点查询和释放。
    /// 回调返回 `true` 继续，返回 `false` 停止。实现应在调用回调前释放存储锁，
    /// 允许回调删除当前批次的键。并发写入的可见性取决于后端。
    /// 默认实现兼容只有 `get_by_prefix` 的旧适配器，会同时加载值。
    ///
    /// # Errors
    /// 存储或回调失败时停止遍历并返回错误，已执行的回调不会回滚。
    fn visit_key_batches(
        &self,
        prefix: &str,
        visit: &mut dyn FnMut(&[String]) -> Result<bool, StoreError>,
    ) -> Result<(), StoreError> {
        let keys: Vec<_> = self.get_by_prefix(prefix)?.into_keys().collect();
        visit_batches(&keys, visit)
    }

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
    fn create(
        &self,
        conf: &BTreeMap<String, RedisValue>,
    ) -> Result<Box<dyn BaseKVStore>, StoreError>;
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
        assert!(matches!(StoreError::config("bad"), StoreError::Config(_)));
    }
}
