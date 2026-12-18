//! In-process, map-backed redis client + KV store.
//!
//! Rust port of two Java pieces that share one shape:
//! - `com.openjiuwen.extensions.checkpointer.redis.RedisCheckpointer$UrlBackedRedisClient`
//!   — the map-backed fallback `RedisStore` uses when no external client is
//!   configured (constructed from a `redis+cluster://` URL).
//! - `com.openjiuwen.core.foundation.store.kv.InMemoryKVStore` — the pure
//!   in-memory `BaseKVStore`.
//!
//! Rust uses an ordered key map for paginated scans and a separate expiry
//! map with lazy cleanup. One type implements
//! *both* [`RedisClient`] (so it can back a `RedisStore`) and [`BaseKVStore`]
//! (so it can stand alone as an in-memory store, as `InMemoryKVStore` does).
//!
//! ## Why both traits on one type
//! `UrlBackedRedisClient` is a redis client (Java: opaque `Object` passed to
//! `new RedisStore(client)`). `InMemoryKVStore` is a store directly. They
//! differ only in that the former is *reflected into* by `RedisStore` while
//! the latter *is* the store. Since Rust's `RedisStore` dispatches through
//! the `RedisClient` trait (no reflection), a map-backed client that also
//! natively answers the SPI methods lets one type serve both roles — the
//! Java split was an artifact of reflection, not a real capability gap.
//!
//! ## Time
//! Expiry compares against a clock. Production uses wall-clock
//! (`SystemTime::now`); tests inject a controllable clock so TTL behavior is
//! deterministic without `tokio::time::pause`. The clock is a `Box<dyn
//! Clock>` so the struct stays `Send + Sync` (the clock is only read, never
//! mutated, hence `Sync`).

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::base::{BaseKVStore, StoreError};
use super::client::{RedisClient, RedisPipeline, RedisStoreError};
use super::value::RedisValue;

/// A clock the in-process store consults for expiry.
pub trait Clock: Send + Sync {
    /// Seconds since the UNIX epoch (matches Java's `System.currentTimeMillis()/1000`).
    fn now_secs(&self) -> u64;
}

/// Wall-clock — production default.
pub struct SystemClock;

impl Clock for SystemClock {
    fn now_secs(&self) -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
    }
}

/// A controllable clock for tests. `now_secs()` returns whatever `advance_to`
/// last set. Not a required feature — tests may also just sleep — but it
/// makes TTL assertions instant and deterministic.
pub struct ManualClock {
    now: Mutex<u64>,
}

impl ManualClock {
    pub fn new(start: u64) -> Self {
        Self {
            now: Mutex::new(start),
        }
    }

    pub fn advance_to(&self, secs: u64) {
        if let Ok(mut n) = self.now.lock() {
            *n = secs;
        }
    }

    pub fn advance(&self, by: u64) {
        if let Ok(mut n) = self.now.lock() {
            *n += by;
        }
    }
}

impl Clock for ManualClock {
    fn now_secs(&self) -> u64 {
        self.now.lock().map(|n| *n).unwrap_or(0)
    }
}

/// A `Clock` backed by a shared `Arc<ManualClock>` — lets a test advance the
/// clock after handing the store an opaque `Box<dyn Clock>`.
struct SharedManualClock {
    inner: Arc<ManualClock>,
}

impl Clock for SharedManualClock {
    fn now_secs(&self) -> u64 {
        self.inner.now_secs()
    }
}

/// The in-process map-backed store/client.
///
/// Owns a `values` map and an `expiry_at` map (epoch-seconds), both under one
/// `Mutex`. Lazy expiry: `cleanup_if_expired` evicts a key whose TTL passed
/// before any read/write/scan touches it. Mirrors Java exactly — Java's
/// `cleanupIfExpired` runs on every `get`/`isExists`/`getByPrefix` path.
pub struct InProcessRedisClient {
    values: Mutex<BTreeMap<String, RedisValue>>,
    expiry_at: Mutex<HashMap<String, u64>>,
    cluster: bool,
    clock: Box<dyn Clock>,
    /// Optional shared manual clock kept alive so tests can advance it after
    /// construction. `None` in production (wall clock).
    manual: Option<Arc<ManualClock>>,
}

impl InProcessRedisClient {
    /// A new standalone (non-cluster) in-process client with the wall clock.
    pub fn new() -> Self {
        Self::with_clock(Box::new(SystemClock))
    }

    /// Mark this client as cluster-mode (Java's `UrlBackedRedisClusterClient`
    /// is just a subclass whose name contains "Cluster").
    pub fn as_cluster(mut self) -> Self {
        self.cluster = true;
        self
    }

    /// Build with the wall clock (production).
    pub fn with_clock(clock: Box<dyn Clock>) -> Self {
        Self {
            values: Mutex::new(BTreeMap::new()),
            expiry_at: Mutex::new(HashMap::new()),
            cluster: false,
            clock,
            manual: None,
        }
    }

    /// Build with a controllable manual clock; returns the client plus the
    /// `Arc<ManualClock>` so the test can advance time.
    pub fn with_manual_clock(start: u64) -> (Self, Arc<ManualClock>) {
        let mc = Arc::new(ManualClock::new(start));
        let store = Self {
            values: Mutex::new(BTreeMap::new()),
            expiry_at: Mutex::new(HashMap::new()),
            cluster: false,
            clock: Box::new(SharedManualClock { inner: mc.clone() }),
            manual: Some(mc.clone()),
        };
        (store, mc)
    }

    /// Drop a key if its TTL has elapsed. Returns true if the key was evicted
    /// (or was already absent) — callers treat that as "not present".
    fn cleanup_if_expired(&self, key: &str) -> bool {
        let now = self.clock.now_secs();
        let mut expiry = match self.expiry_at.lock() {
            Ok(e) => e,
            Err(_) => return false,
        };
        if let Some(&t) = expiry.get(key) {
            if t <= now {
                expiry.remove(key);
                drop(expiry);
                if let Ok(mut v) = self.values.lock() {
                    v.remove(key);
                }
                return true;
            }
        }
        false
    }

    fn set_internal(
        &self,
        key: &str,
        value: RedisValue,
        nx: bool,
        expiry_secs: Option<u64>,
    ) -> bool {
        self.cleanup_if_expired(key);
        let mut v = match self.values.lock() {
            Ok(v) => v,
            Err(_) => return false,
        };
        if nx && v.contains_key(key) {
            return false;
        }
        v.insert(key.to_string(), value);
        drop(v);
        if let Ok(mut e) = self.expiry_at.lock() {
            match expiry_secs {
                Some(s) if s > 0 => {
                    e.insert(key.to_string(), self.clock.now_secs() + s);
                }
                _ => {
                    e.remove(key);
                }
            }
        }
        true
    }

    /// Advance the manual clock (no-op if the wall clock is in use).
    #[allow(dead_code)]
    pub fn advance_clock(&self, by: u64) {
        if let Some(mc) = &self.manual {
            mc.advance(by);
        }
    }
}

impl Default for InProcessRedisClient {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// RedisClient impl — backs a `RedisStore` (mirrors Java UrlBackedRedisClient)
// ---------------------------------------------------------------------------

impl RedisClient for InProcessRedisClient {
    fn set(&self, key: &str, value: &RedisValue) -> Result<Option<RedisValue>, RedisStoreError> {
        self.set_internal(key, value.clone(), false, None);
        Ok(Some(RedisValue::String("OK".to_string())))
    }

    fn set_conditional(
        &self,
        key: &str,
        value: &RedisValue,
        nx: bool,
        expiry_secs: Option<u64>,
    ) -> Result<Option<RedisValue>, RedisStoreError> {
        let ok = self.set_internal(key, value.clone(), nx, expiry_secs);
        Ok(Some(RedisValue::Bool(ok)))
    }

    fn get_string(&self, key: &str) -> Result<Option<RedisValue>, RedisStoreError> {
        self.cleanup_if_expired(key);
        let v = self.values.lock().ok();
        let val = v.and_then(|v| v.get(key).cloned());
        Ok(val)
    }

    fn get_bytes(&self, key: &str) -> Result<Option<RedisValue>, RedisStoreError> {
        // The in-process client stores values untyped; a Bytes payload is
        // returned as Bytes, anything else as its stored form (the binary-vs-
        // string preference is resolved by RedisStore using both paths).
        self.get_string(key)
    }

    fn exists(&self, key: &str) -> Result<Option<RedisValue>, RedisStoreError> {
        let present = !self.cleanup_if_expired(key)
            && self
                .values
                .lock()
                .map(|v| v.contains_key(key))
                .unwrap_or(false);
        Ok(Some(RedisValue::Long(if present { 1 } else { 0 })))
    }

    fn delete_many(&self, keys: &[&str]) -> Result<Option<RedisValue>, RedisStoreError> {
        let mut deleted: i64 = 0;
        for k in keys {
            self.cleanup_if_expired(k);
            let removed = self
                .values
                .lock()
                .ok()
                .map(|mut v| v.remove(*k).is_some())
                .unwrap_or(false);
            if removed {
                if let Ok(mut e) = self.expiry_at.lock() {
                    e.remove(*k);
                }
                deleted += 1;
            }
        }
        Ok(Some(RedisValue::Long(deleted)))
    }

    fn mget(&self, keys: &[&str]) -> Result<Option<RedisValue>, RedisStoreError> {
        let mut out = Vec::with_capacity(keys.len());
        for k in keys {
            self.cleanup_if_expired(k);
            let v = self
                .values
                .lock()
                .ok()
                .and_then(|v| v.get(*k).cloned())
                .unwrap_or(RedisValue::Null);
            out.push(v);
        }
        Ok(Some(RedisValue::List(out)))
    }

    fn scan(&self, pattern: &str) -> Result<Option<RedisValue>, RedisStoreError> {
        // Java's scanIter strips a trailing "*" and matches by prefix; the
        // pattern here is `prefix + "*"` from RedisStore.
        let prefix = pattern.strip_suffix('*').unwrap_or(pattern);
        let now = self.clock.now_secs();
        // Evict expired keys first so the snapshot is consistent.
        let expired_keys: Vec<String> = {
            let exp = self.expiry_at.lock().ok();
            match exp {
                Some(e) => e
                    .iter()
                    .filter(|(_, &t)| t <= now)
                    .map(|(k, _)| k.clone())
                    .collect(),
                None => Vec::new(),
            }
        };
        for k in &expired_keys {
            self.cleanup_if_expired(k);
        }
        let mut keys: Vec<String> = self
            .values
            .lock()
            .map(|v| {
                v.keys()
                    .filter(|k| k.starts_with(prefix))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        keys.sort();
        Ok(Some(RedisValue::List(
            keys.into_iter().map(RedisValue::String).collect(),
        )))
    }

    fn expire(&self, key: &str, ttl_secs: u64) -> Result<Option<RedisValue>, RedisStoreError> {
        self.cleanup_if_expired(key);
        let present = self
            .values
            .lock()
            .map(|v| v.contains_key(key))
            .unwrap_or(false);
        if !present {
            return Ok(Some(RedisValue::Bool(false)));
        }
        if let Ok(mut e) = self.expiry_at.lock() {
            e.insert(key.to_string(), self.clock.now_secs() + ttl_secs);
        }
        Ok(Some(RedisValue::Bool(true)))
    }

    fn pipeline(&self) -> Result<Option<Box<dyn RedisPipeline>>, RedisStoreError> {
        // Borrow the client for the pipeline's lifetime. The client outlives
        // the pipeline (the store drops it before the client). Box<dyn> with a
        // raw pointer inside is the simplest shape that satisfies the trait.
        Ok(Some(Box::new(InProcessPipeline {
            client_ptr: self as *const Self,
            ops: Mutex::new(Vec::new()),
        })))
    }

    fn is_cluster(&self) -> bool {
        self.cluster
    }
}

/// A redis pipeline backed by the in-process client (Java
/// `UrlBackedRedisPipeline`). Queues `expire` ops, drains on `execute`.
struct InProcessPipeline {
    /// Raw pointer to the owning client. Valid for the pipeline's lifetime —
    /// the store that created the pipeline keeps the client alive that long.
    client_ptr: *const InProcessRedisClient,
    ops: Mutex<Vec<(String, u64)>>,
}

// SAFETY: the pipeline is created by `RedisClient::pipeline` and used
// immediately within the same scope; the owning `InProcessRedisClient` is
// `Send + Sync` and outlives the pipeline. The raw pointer is only
// dereferenced inside `expire`/`execute`, both of which the store calls
// while the client is still in scope.
unsafe impl Send for InProcessPipeline {}
unsafe impl Sync for InProcessPipeline {}

impl RedisPipeline for InProcessPipeline {
    fn expire(&mut self, key: &str, ttl_secs: u64) -> bool {
        if let Ok(mut q) = self.ops.lock() {
            q.push((key.to_string(), ttl_secs));
            true
        } else {
            false
        }
    }

    fn execute(&mut self) -> bool {
        let ops = {
            let mut q = match self.ops.lock() {
                Ok(q) => q,
                Err(_) => return false,
            };
            std::mem::take(&mut *q)
        };
        // SAFETY: client outlives the pipeline (see Send/Sync impl note).
        let client: &InProcessRedisClient = unsafe { &*self.client_ptr };
        for (k, t) in ops {
            let _ = RedisClient::expire(client, &k, t);
        }
        true
    }
}

// ---------------------------------------------------------------------------
// BaseKVStore impl — stand-alone in-memory store (mirrors Java InMemoryKVStore)
// ---------------------------------------------------------------------------

impl BaseKVStore for InProcessRedisClient {
    fn set(&self, key: &str, value: &RedisValue) -> Result<(), StoreError> {
        self.set_internal(key, value.clone(), false, None);
        Ok(())
    }

    fn exclusive_set(
        &self,
        key: &str,
        value: &RedisValue,
        expiry_secs: Option<u64>,
    ) -> Result<bool, StoreError> {
        Ok(self.set_internal(key, value.clone(), true, expiry_secs))
    }

    fn get(&self, key: &str) -> Result<RedisValue, StoreError> {
        self.cleanup_if_expired(key);
        let val = self
            .values
            .lock()
            .ok()
            .and_then(|v| v.get(key).cloned())
            .unwrap_or(RedisValue::Null);
        Ok(val)
    }

    fn is_exists(&self, key: &str) -> Result<bool, StoreError> {
        let evicted = self.cleanup_if_expired(key);
        if evicted {
            return Ok(false);
        }
        Ok(self
            .values
            .lock()
            .map(|v| v.contains_key(key))
            .unwrap_or(false))
    }

    fn delete(&self, key: &str) -> Result<(), StoreError> {
        self.cleanup_if_expired(key);
        if let Ok(mut v) = self.values.lock() {
            v.remove(key);
        }
        if let Ok(mut e) = self.expiry_at.lock() {
            e.remove(key);
        }
        Ok(())
    }

    fn get_by_prefix(
        &self,
        prefix: &str,
    ) -> Result<std::collections::BTreeMap<String, RedisValue>, StoreError> {
        // Evict expired keys first.
        let now = self.clock.now_secs();
        let expired: Vec<String> = self
            .expiry_at
            .lock()
            .map(|e| {
                e.iter()
                    .filter(|(_, &t)| t <= now)
                    .map(|(k, _)| k.clone())
                    .collect()
            })
            .unwrap_or_default();
        for k in expired {
            self.cleanup_if_expired(&k);
        }
        let mut out = std::collections::BTreeMap::new();
        if let Ok(v) = self.values.lock() {
            for (k, val) in v.iter() {
                if k.starts_with(prefix) {
                    out.insert(k.clone(), val.clone());
                }
            }
        }
        Ok(out)
    }

    fn visit_key_batches(
        &self,
        prefix: &str,
        visit: &mut dyn FnMut(&[String]) -> Result<bool, StoreError>,
    ) -> Result<(), StoreError> {
        super::base::visit_ordered_keys(prefix, visit, |start, limit| {
            let now = self.clock.now_secs();
            let values = self
                .values
                .lock()
                .map_err(|e| StoreError::operation("visit_key_batches", e.to_string()))?;
            let expiry = self
                .expiry_at
                .lock()
                .map_err(|e| StoreError::operation("visit_key_batches", e.to_string()))?;
            Ok(values
                .range(start.to_owned()..)
                .take_while(|(key, _)| key.starts_with(prefix))
                .filter(|(key, _)| expiry.get(*key).is_none_or(|&until| until > now))
                .take(limit)
                .map(|(key, _)| key.clone())
                .collect())
        })
    }

    fn delete_by_prefix(&self, prefix: &str, _batch_size: Option<u32>) -> Result<(), StoreError> {
        let keys: Vec<String> = self
            .values
            .lock()
            .map(|v| {
                v.keys()
                    .filter(|k| k.starts_with(prefix))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        for k in keys {
            self.delete(&k)?;
        }
        Ok(())
    }

    fn mget(&self, keys: &[&str]) -> Result<Vec<RedisValue>, StoreError> {
        let mut out = Vec::with_capacity(keys.len());
        for k in keys {
            self.cleanup_if_expired(k);
            let v = self
                .values
                .lock()
                .ok()
                .and_then(|v| v.get(*k).cloned())
                .unwrap_or(RedisValue::Null);
            out.push(v);
        }
        Ok(out)
    }

    fn batch_delete(&self, keys: &[&str], _batch_size: Option<u32>) -> Result<i32, StoreError> {
        let mut removed = 0i32;
        for k in keys {
            if self.is_exists(k)? {
                self.delete(k)?;
                removed += 1;
            }
        }
        Ok(removed)
    }

    fn pipeline(&self) -> Result<super::pipeline::KvStorePipeline, StoreError> {
        // The in-process store's pipeline routes back through its own methods
        // — mirrors Java `InMemoryKVStore.pipeline()`'s executor lambda.
        use super::pipeline::{KvOp, KvPipelineExecutor};

        struct InProcessExecutor {
            client_ptr: *const InProcessRedisClient,
        }

        // SAFETY: the executor is held inside a KvStorePipeline returned to the
        // caller, who by construction keeps the owning store alive for at
        // least as long as the pipeline. The pointer is only dereferenced
        // inside `execute`, which the caller calls while the store is still
        // in scope.
        unsafe impl Send for InProcessExecutor {}
        unsafe impl Sync for InProcessExecutor {}

        impl KvPipelineExecutor for InProcessExecutor {
            fn execute(&self, ops: &[KvOp]) -> Vec<RedisValue> {
                // SAFETY: store outlives the pipeline (see Send/Sync note).
                let client: &InProcessRedisClient = unsafe { &*self.client_ptr };
                let mut out = Vec::with_capacity(ops.len());
                for op in ops {
                    match op {
                        KvOp::Set {
                            key,
                            value,
                            expiry_secs,
                        } => {
                            client.set_internal(key, value.clone(), false, *expiry_secs);
                            out.push(RedisValue::Bool(true));
                        }
                        KvOp::Get { key } => {
                            let v = BaseKVStore::get(client, key).unwrap_or(RedisValue::Null);
                            out.push(v);
                        }
                        KvOp::Exists { key } => {
                            let b = BaseKVStore::is_exists(client, key).unwrap_or(false);
                            out.push(RedisValue::Bool(b));
                        }
                    }
                }
                out
            }
        }

        let executor = InProcessExecutor {
            client_ptr: self as *const _,
        };
        Ok(super::pipeline::KvStorePipeline::new(Box::new(executor)))
    }
}

/// Reduce the friction of constructing one by giving a duration helper.
#[allow(dead_code)]
fn _duration_secs(secs: u64) -> Duration {
    Duration::from_secs(secs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::kv::pipeline::KvStorePipeline;

    fn manual_store() -> InProcessRedisClient {
        let (s, _mc) = InProcessRedisClient::with_manual_clock(1_000_000);
        s
    }

    #[test]
    fn set_get_roundtrip() {
        let s = manual_store();
        BaseKVStore::set(&s, "k", &RedisValue::String("v".into())).unwrap();
        assert_eq!(
            BaseKVStore::get(&s, "k").unwrap(),
            RedisValue::String("v".into())
        );
    }

    #[test]
    fn exclusive_set_blocks_when_present() {
        let s = manual_store();
        assert!(
            BaseKVStore::exclusive_set(&s, "lock", &RedisValue::String("a".into()), None).unwrap()
        );
        assert!(
            !BaseKVStore::exclusive_set(&s, "lock", &RedisValue::String("b".into()), None).unwrap()
        );
        assert_eq!(
            BaseKVStore::get(&s, "lock").unwrap(),
            RedisValue::String("a".into())
        );
    }

    #[test]
    fn exclusive_set_with_expiry_expires_and_releases() {
        let (s, clock) = InProcessRedisClient::with_manual_clock(1_000_000);
        assert!(
            BaseKVStore::exclusive_set(&s, "lock", &RedisValue::String("a".into()), Some(5))
                .unwrap()
        );
        assert!(
            !BaseKVStore::exclusive_set(&s, "lock", &RedisValue::String("b".into()), Some(5))
                .unwrap()
        );
        assert!(BaseKVStore::is_exists(&s, "lock").unwrap());
        clock.advance(6);
        assert!(!BaseKVStore::is_exists(&s, "lock").unwrap());
        // After expiry, a new exclusive set succeeds.
        assert!(
            BaseKVStore::exclusive_set(&s, "lock", &RedisValue::String("c".into()), Some(5))
                .unwrap()
        );
    }

    #[test]
    fn expiry_evicts_on_get_after_ttl() {
        let (s, clock) = InProcessRedisClient::with_manual_clock(1_000_000);
        BaseKVStore::set(&s, "k", &RedisValue::String("v".into())).unwrap();
        RedisClient::expire(&s, "k", 10).unwrap();
        assert!(BaseKVStore::is_exists(&s, "k").unwrap());
        clock.advance(11);
        assert!(!BaseKVStore::is_exists(&s, "k").unwrap());
        assert_eq!(BaseKVStore::get(&s, "k").unwrap(), RedisValue::Null);
    }

    #[test]
    fn get_by_prefix_filters() {
        let s = manual_store();
        BaseKVStore::set(&s, "user:1", &RedisValue::String("a".into())).unwrap();
        BaseKVStore::set(&s, "user:2", &RedisValue::String("b".into())).unwrap();
        BaseKVStore::set(&s, "other:1", &RedisValue::String("c".into())).unwrap();
        let m = BaseKVStore::get_by_prefix(&s, "user:").unwrap();
        assert_eq!(m.len(), 2);
        assert!(m.contains_key("user:1"));
        assert!(m.contains_key("user:2"));
    }

    #[test]
    fn batch_delete_counts() {
        let s = manual_store();
        BaseKVStore::set(&s, "k1", &RedisValue::String("v".into())).unwrap();
        BaseKVStore::set(&s, "k2", &RedisValue::String("v".into())).unwrap();
        let n = BaseKVStore::batch_delete(&s, &["k1", "missing", "k2"], None).unwrap();
        assert_eq!(n, 2);
        assert!(!BaseKVStore::is_exists(&s, "k1").unwrap());
        assert!(!BaseKVStore::is_exists(&s, "k2").unwrap());
    }

    #[test]
    fn mget_preserves_order_and_missing() {
        let s = manual_store();
        BaseKVStore::set(&s, "k1", &RedisValue::String("v1".into())).unwrap();
        BaseKVStore::set(&s, "k3", &RedisValue::String("v3".into())).unwrap();
        let v = BaseKVStore::mget(&s, &["k1", "k2", "k3"]).unwrap();
        assert_eq!(v.len(), 3);
        assert_eq!(v[0].as_str(), Some("v1"));
        assert!(v[1].is_null());
        assert_eq!(v[2].as_str(), Some("v3"));
    }

    #[test]
    fn pipeline_routes_through_store_methods() {
        let s = manual_store();
        let pipe: KvStorePipeline = BaseKVStore::pipeline(&s).unwrap();
        pipe.set("p:1", RedisValue::String("a".into()));
        pipe.set_with_expiry("p:2", RedisValue::String("b".into()), 100);
        pipe.get("p:1");
        pipe.exists("p:2");
        let r = pipe.execute();
        assert_eq!(r.len(), 4);
        assert!(matches!(r[0], RedisValue::Bool(true)));
        assert!(matches!(r[1], RedisValue::Bool(true)));
        assert_eq!(r[2].as_str(), Some("a"));
        assert!(matches!(r[3], RedisValue::Bool(true)));
    }

    #[test]
    fn cluster_detection_via_as_cluster() {
        let s = InProcessRedisClient::new().as_cluster();
        assert!(RedisClient::is_cluster(&s));
        assert!(!RedisClient::is_cluster(&InProcessRedisClient::new()));
    }

    #[test]
    fn scan_returns_prefix_keys_as_list() {
        let s = manual_store();
        BaseKVStore::set(&s, "user:1", &RedisValue::String("a".into())).unwrap();
        BaseKVStore::set(&s, "user:2", &RedisValue::String("b".into())).unwrap();
        BaseKVStore::set(&s, "other:1", &RedisValue::String("c".into())).unwrap();
        let r = RedisClient::scan(&s, "user:*").unwrap().unwrap();
        match r {
            RedisValue::List(items) => {
                assert_eq!(items.len(), 2);
                let names: Vec<&str> = items.iter().filter_map(|v| v.as_str()).collect();
                assert!(names.contains(&"user:1"));
                assert!(names.contains(&"user:2"));
            }
            _ => panic!("expected list"),
        }
    }

    #[test]
    fn redis_client_set_get_via_trait() {
        let s = manual_store();
        RedisClient::set(&s, "k", &RedisValue::String("v".into())).unwrap();
        let got = RedisClient::get_string(&s, "k").unwrap().unwrap();
        assert_eq!(got.as_str(), Some("v"));
    }

    #[test]
    fn redis_client_refresh_ttl_via_pipeline() {
        let s = manual_store();
        BaseKVStore::set(&s, "k", &RedisValue::String("v".into())).unwrap();
        RedisClient::expire(&s, "k", 5).unwrap();
        let mut pipe = RedisClient::pipeline(&s)
            .unwrap()
            .expect("pipeline supported");
        assert!(pipe.expire("k", 10));
        assert!(pipe.execute());
        assert!(BaseKVStore::is_exists(&s, "k").unwrap());
    }

    #[test]
    fn redis_client_delete_many_counts() {
        let s = manual_store();
        BaseKVStore::set(&s, "a", &RedisValue::String("1".into())).unwrap();
        BaseKVStore::set(&s, "b", &RedisValue::String("2".into())).unwrap();
        let r = RedisClient::delete_many(&s, &["a", "b", "missing"])
            .unwrap()
            .unwrap();
        match r {
            RedisValue::Long(n) => assert_eq!(n, 2),
            _ => panic!("expected long"),
        }
    }
}
