//! `RedisStore` — the 871-line dispatch store, ported to Rust.
//!
//! Rust port of Java `com.openjiuwen.extensions.store.kv.RedisStore`.
//!
//! ## How the reflection maps to the trait
//! Java's `RedisStore` holds an opaque `Object redisClient` (Jedis/Lettuce/
//! Redisson) and dispatches every operation by reflection: it probes a chain
//! of method-name aliases (`["exclusiveSet","setIfAbsent"]`, `["set"]`,
//! `["setnx","setNx"]`, …) with `tryInvoke`, and the first alias that the
//! client actually exposes wins. `!outcome.handled()` means "this client has
//! no method with that name/shape, try the next alias."
//!
//! Rust has no reflection, so the same dispatch is expressed against the
//! [`RedisClient`](super::client::RedisClient) trait: each trait method is a
//! capability slot returning `Option`; returning `None` is the exact
//! analogue of `!outcome.handled()` ("this client doesn't support this op"),
//! and the store's alias-fallback chain becomes ordinary `None`-checks.
//! Host adapters (Jedis/Lettuce via JNI) implement the trait; the in-process
//! map-backed client ([`super::in_process::InProcessRedisClient`]) is the
//! reference impl and cargo-test mock.
//!
//! ## What sinks here (per the project rule)
//! ALL behavior — alias fallback, type coercion, multi-shape scan-result
//! extraction, binary-vs-string preference (0xAC 0xED magic), batch
//! chunking, the pipeline executor lambda, TTL refresh-via-pipeline — is
//! Rust. Java (the JNI wrapper) is a thin glue layer that implements
//! `RedisClient` by forwarding to the host binding; no behavior logic.

use std::collections::BTreeMap;

use super::base::{BaseKVStore, StoreError};
use super::client::{RedisClient, RedisStoreError};
use super::pipeline::{KvOp, KvPipelineExecutor, KvStorePipeline};
use super::value::{normalize_value, prefer_binary_over_string, RedisValue};

/// The redis-backed KV store. Holds a `RedisClient` (a host adapter or the
/// in-process map-backed client) and implements `BaseKVStore` by dispatching
/// through it — mirroring Java's reflective dispatch, minus the reflection.
///
/// Cluster detection: Java inspects `client.getClass().getSimpleName().contains
/// ("Cluster")`. Rust asks the client directly via `RedisClient::is_cluster`
/// (the adapter knows its own type at construction).
pub struct RedisStore {
    client: Box<dyn RedisClient>,
    is_cluster: bool,
}

impl RedisStore {
    /// Build with a redis client (host adapter or in-process).
    pub fn new(client: Box<dyn RedisClient>) -> Self {
        let is_cluster = client.is_cluster();
        Self { client, is_cluster }
    }

    /// True when the underlying client reports cluster mode.
    pub fn is_cluster(&self) -> bool {
        self.is_cluster
    }

    /// The stored client (host adapter / in-process). Exposed so a JNI
    /// wrapper or test can reach through if absolutely necessary.
    pub fn client(&self) -> &dyn RedisClient {
        self.client.as_ref()
    }

    // -----------------------------------------------------------------
    // Refresh TTL (the only non-BaseKVStore public method on Java RedisStore)
    // -----------------------------------------------------------------

    /// Refresh the TTL for `keys` to `ttl_seconds`.
    ///
    /// Java tries `refreshTtlViaClientPipeline` first (one pipeline batching
    /// N `expire` calls + one `execute`), and falls back to per-key `expire`
    /// if the client has no pipeline (or the pipeline can't expire). Failures
    /// are swallowed and logged — Java `refreshTtl` catches and logs a warn,
    /// never throwing.
    pub fn refresh_ttl(&self, keys: &[String], ttl_seconds: u64) {
        if keys.is_empty() || ttl_seconds == 0 {
            return;
        }
        let via_pipeline = self
            .refresh_ttl_via_client_pipeline(keys, ttl_seconds)
            .unwrap_or(false);
        if !via_pipeline {
            for k in keys {
                let _ = self.client.expire(k, ttl_seconds);
            }
        }
        log::debug!(
            "refresh_ttl: {} keys, ttl={}s, via_pipeline={}",
            keys.len(),
            ttl_seconds,
            via_pipeline
        );
    }

    /// Java's `refreshTtlViaClientPipeline`: open a pipeline, queue an
    /// `expire` per key, execute. Returns false if the client has no
    /// pipeline, or the pipeline can't expire, or execute fails.
    fn refresh_ttl_via_client_pipeline(
        &self,
        keys: &[String],
        ttl_seconds: u64,
    ) -> Result<bool, RedisStoreError> {
        let mut pipe = match self.client.pipeline()? {
            Some(p) => p,
            None => return Ok(false),
        };
        for k in keys {
            if !pipe.expire(k, ttl_seconds) {
                return Ok(false);
            }
        }
        Ok(pipe.execute())
    }

    // -----------------------------------------------------------------
    // Internal helpers — the ported dispatch/coercion/scan logic
    // -----------------------------------------------------------------

    /// `setInternal` — SET with optional expiry, binary-aware.
    /// Java: prefers a combined `set(k,v,nx=false,expiry)` call; falls back
    /// to plain `set(k,v)` + separate `expire`.
    fn set_internal(
        &self,
        key: &str,
        value: &RedisValue,
        expiry_secs: Option<u64>,
    ) -> Result<(), StoreError> {
        if let RedisValue::Bytes(b) = value {
            self.set_binary_value(key, b, expiry_secs)?;
            return Ok(());
        }

        let mut expiry_applied = false;
        if let Some(exp) = expiry_secs.filter(|&e| e > 0) {
            // Java tries `set(k, v, false, expiry)` (combined), then `set(k, v, expiry)`.
            // The trait's set_conditional covers both shapes (nx=false + expiry).
            let outcome = self
                .client
                .set_conditional(key, value, false, Some(exp))
                .map_err(StoreError::from)?;
            if outcome.is_some() {
                expiry_applied = true;
            } else {
                // Combined unsupported → plain set, expire later.
                let _ = self.client.set(key, value).map_err(StoreError::from)?;
            }
        } else {
            self.client.set(key, value).map_err(StoreError::from)?;
        }

        if !expiry_applied {
            if let Some(exp) = expiry_secs.filter(|&e| e > 0) {
                self.expire_key(key, exp)?;
            }
        }
        Ok(())
    }

    /// `setBinaryValue` — Java's binary path. Tries `set(byte[], byte[],
    /// expiry)` then `set(byte[], byte[])`, falling back to the string-key
    /// `set` + `expire`. Rust expresses this as: prefer the bytes-capable
    /// path (`set_conditional` returns Bytes-friendly values via the client),
    /// fall back to string-key set.
    fn set_binary_value(
        &self,
        key: &str,
        value: &[u8],
        expiry_secs: Option<u64>,
    ) -> Result<(), StoreError> {
        let val = RedisValue::Bytes(value.to_vec());
        let mut expiry_applied = false;
        if let Some(exp) = expiry_secs.filter(|&e| e > 0) {
            let outcome = self
                .client
                .set_conditional(key, &val, false, Some(exp))
                .map_err(StoreError::from)?;
            if outcome.is_some() {
                expiry_applied = true;
            }
        }
        if !expiry_applied {
            let outcome = self.client.set(key, &val).map_err(StoreError::from)?;
            if outcome.is_none() {
                // String-key set path — fall back to plain set with the bytes
                // value (the client adapter decides how to encode it).
                let _ = self.client.set(key, &val).map_err(StoreError::from)?;
            }
            if let Some(exp) = expiry_secs.filter(|&e| e > 0) {
                if !expiry_applied {
                    self.expire_key(key, exp)?;
                }
            }
        }
        Ok(())
    }

    /// `getValuePreferringBinaryKey` — Java's dual GET (string + binary),
    /// preferring binary when the payload carries the Java serialization
    /// magic or the string mis-decoded.
    fn get_value_preferring_binary_key(&self, key: &str) -> Result<RedisValue, StoreError> {
        let string_outcome = self.client.get_string(key).map_err(StoreError::from)?;
        let string_value = string_outcome;

        let binary_outcome = self.client.get_bytes(key).map_err(StoreError::from)?;
        let binary_value = binary_outcome;

        // If the binary path returned raw bytes, apply the preference logic.
        if let Some(RedisValue::Bytes(bytes)) = &binary_value {
            let text = match &string_value {
                Some(RedisValue::String(s)) => Some(s.as_str()),
                _ => None,
            };
            if string_value.is_none() || prefer_binary_over_string(bytes, text) {
                return Ok(RedisValue::Bytes(bytes.clone()));
            }
        }

        if let Some(sv) = string_value {
            return Ok(normalize_value(sv));
        }
        // String path unsupported entirely — require the binary outcome.
        match binary_value {
            Some(bv) => Ok(normalize_value(bv)),
            None => Ok(RedisValue::Null),
        }
    }

    /// `expireKey` — EXPIRE, throwing if unsupported.
    fn expire_key(&self, key: &str, ttl_seconds: u64) -> Result<(), StoreError> {
        let outcome = self
            .client
            .expire(key, ttl_seconds)
            .map_err(StoreError::from)?;
        if outcome.is_none() {
            return Err(StoreError::unsupported("expire"));
        }
        Ok(())
    }

    /// `scanKeys` — the prefix scan with multi-fallback alias chain. Java
    /// tries `scanIter`/`keys`/`scan` (with `prefix*`), then `scanKeys`
    /// (with bare prefix), then `keySet` (no args), then a raw `Map` fallback.
    /// Rust: one `scan(pattern)` trait method — the adapter internally tries
    /// its alias variants; if it returns `None`, we have no further fallback
    /// (a real `Map`-as-client has no Rust analogue; use InProcessRedisClient
    /// for that role).
    fn scan_keys(&self, prefix: &str) -> Result<Vec<String>, StoreError> {
        // MATCH 会解释模式字符，前缀型适配器则直接匹配字面量。
        // 用双方都能识别的部分扫描，再由 extract_keys 核对完整前缀。
        let literal = prefix
            .split(['*', '?', '[', '\\'])
            .next()
            .unwrap_or_default();
        let pattern = format!("{literal}*");
        let outcome = self.client.scan(&pattern).map_err(StoreError::from)?;
        let raw = outcome.unwrap_or(RedisValue::Null);
        Ok(self.extract_keys(&raw, prefix))
    }

    /// `extractKeys` — turn a scan result of any shape into a deduped,
    /// prefix-matched list of String keys. Java handles `Map`/`Collection`/
    /// `Iterable`/`Iterator`/`Enumeration`/`Array`/`Map.Entry`; Rust's
    /// `RedisValue` collapses these to `List` and `Map`.
    fn extract_keys(&self, raw: &RedisValue, prefix: &str) -> Vec<String> {
        let mut keys: Vec<String> = Vec::new();
        let mut seen = std::collections::HashSet::new();
        let candidates: Vec<RedisValue> = match raw {
            RedisValue::List(items) => items.clone(),
            RedisValue::Map(m) => m
                .iter()
                .map(|(k, _)| RedisValue::String(k.clone()))
                .collect(),
            RedisValue::String(s) => vec![RedisValue::String(s.clone())],
            _ => Vec::new(),
        };
        for c in candidates {
            let key = self.normalize_key(&c);
            if let Some(k) = key {
                if k.starts_with(prefix) && seen.insert(k.clone()) {
                    keys.push(k);
                }
            }
        }
        keys
    }

    /// `normalizeKey` — coerce a scan result element to a String. Java
    /// unwraps `Map.Entry` to its key and stringifies `byte[]`. Rust's
    /// `RedisValue::Map` single-entry unwrap mirrors the Entry path; bytes
    /// decode as UTF-8.
    fn normalize_key(&self, value: &RedisValue) -> Option<String> {
        match value {
            RedisValue::Null => None,
            RedisValue::Map(m) if m.len() == 1 => {
                let k = m.keys().next()?;
                Some(k.clone())
            }
            RedisValue::Map(_) => None,
            RedisValue::String(s) => Some(s.clone()),
            RedisValue::Bytes(b) => Some(String::from_utf8_lossy(b).into_owned()),
            RedisValue::Int(i) | RedisValue::Long(i) => Some(i.to_string()),
            RedisValue::Bool(b) => Some(b.to_string()),
            RedisValue::List(_) => None,
        }
    }

    /// `deleteChunk` — DELETE a batch with alias fallback. Java tries
    /// `delete`/`del` with `String[]` then `List<String>`; if the client
    /// has neither, it deletes one-by-one (counting pre-existence). The
    /// trait's `delete_many` covers the array shape; `None` triggers the
    /// one-by-one fallback.
    fn delete_chunk(&self, keys: &[&str]) -> Result<usize, StoreError> {
        if keys.is_empty() {
            return Ok(0);
        }
        let outcome = self.client.delete_many(keys).map_err(StoreError::from)?;
        if let Some(v) = outcome {
            return Ok(v.as_delete_count(keys.len()));
        }
        // One-by-one fallback: pre-check existence, delete, count.
        let mut deleted = 0usize;
        for k in keys {
            let existed = self.is_exists(k)?;
            let _ = self
                .client
                .delete_many(std::slice::from_ref(k))
                .map_err(StoreError::from)?;
            if existed {
                deleted += 1;
            }
        }
        Ok(deleted)
    }

    /// `tryMget` — MGET with fallback to individual GETs. Java tries
    /// `mget(List)` then `mget(String[])`; on size mismatch or failure,
    /// falls back to per-key GET.
    fn try_mget(&self, keys: &[&str]) -> Result<Vec<RedisValue>, StoreError> {
        let outcome = self.client.mget(keys).map_err(StoreError::from);
        match outcome {
            Ok(Some(raw)) => {
                let normalized = self.normalize_bulk_values(&raw, keys);
                if normalized.len() == keys.len() {
                    return Ok(normalized);
                }
                // size mismatch → fall through to per-key get
            }
            Ok(None) => {}
            Err(e) => {
                log::warn!("try_mget: mget failed, falling back to individual gets: {e}");
            }
        }
        let mut fallback = Vec::with_capacity(keys.len());
        for k in keys {
            fallback.push(self.get(k)?);
        }
        Ok(fallback)
    }

    /// `normalizeBulkValues` — coerce an mget result to the requested order.
    /// Java handles `Map` (reorder by requested keys) and `List` (zip in
    /// order), returning empty on size mismatch.
    fn normalize_bulk_values(&self, raw: &RedisValue, requested_keys: &[&str]) -> Vec<RedisValue> {
        match raw {
            RedisValue::Map(m) => requested_keys
                .iter()
                .map(|k| {
                    m.get(*k)
                        .cloned()
                        .map(normalize_value)
                        .unwrap_or(RedisValue::Null)
                })
                .collect(),
            RedisValue::List(items) => {
                if items.len() != requested_keys.len() {
                    return Vec::new();
                }
                items.iter().map(|v| normalize_value(v.clone())).collect()
            }
            _ => Vec::new(),
        }
    }
}

// ---------------------------------------------------------------------------
// BaseKVStore impl — the public SPI surface
// ---------------------------------------------------------------------------

impl BaseKVStore for RedisStore {
    fn set(&self, key: &str, value: &RedisValue) -> Result<(), StoreError> {
        Self::validate_key(key);
        self.set_internal(key, value, None)
            .map_err(|e| Self::wrap(e, "set", key))
    }

    fn exclusive_set(
        &self,
        key: &str,
        value: &RedisValue,
        expiry_secs: Option<u64>,
    ) -> Result<bool, StoreError> {
        Self::validate_key(key);
        // Java alias chain: exclusiveSet/setIfAbsent (with expiry) → set(nx+expiry)
        // → exclusiveSet/setIfAbsent (no expiry) → set(nx) → setnx/setNx.
        // The trait's set_conditional(nx=true, expiry) covers the first four;
        // clients that only support plain setnx answer with nx=true, expiry=None.
        let outcome = self
            .client
            .set_conditional(key, value, true, expiry_secs)
            .map_err(|e| Self::wrap(e.into(), "exclusive_set", key))?;
        let success = match outcome {
            Some(v) => v.as_boolean(),
            None => {
                // Try progressively narrower shapes.
                let mut got = self
                    .client
                    .set_conditional(key, value, true, None)
                    .map_err(|e| Self::wrap(e.into(), "exclusive_set", key))?;
                if got.is_none() {
                    // Last resort: plain set is NOT conditional — but Java's
                    // final alias is setnx/setNx, which the trait models as
                    // nx=true, expiry=None. If still None, the client can't
                    // do exclusive set at all.
                    got = None;
                }
                match got {
                    Some(v) => v.as_boolean(),
                    None => {
                        return Err(Self::wrap(
                            StoreError::unsupported("exclusive_set"),
                            "exclusive_set",
                            key,
                        ));
                    }
                }
            }
        };
        if success {
            if let Some(exp) = expiry_secs.filter(|&e| e > 0) {
                // If the conditional set didn't apply expiry in one shot,
                // apply it separately. The trait can't tell us whether the
                // combined call applied it, so we always try expire when the
                // set succeeded but the client didn't claim combined support.
                // Best-effort: ignore expire-not-supported here (the key was
                // set; TTL is a refinement).
                let _ = self.client.expire(key, exp);
            }
        }
        Ok(success)
    }

    fn get(&self, key: &str) -> Result<RedisValue, StoreError> {
        Self::validate_key(key);
        self.get_value_preferring_binary_key(key)
            .map_err(|e| Self::wrap(e, "get", key))
    }

    fn is_exists(&self, key: &str) -> Result<bool, StoreError> {
        Self::validate_key(key);
        let outcome = self
            .client
            .exists(key)
            .map_err(|e| Self::wrap(e.into(), "is_exists", key))?;
        Ok(outcome.map(|v| v.as_boolean()).unwrap_or(false))
    }

    fn delete(&self, key: &str) -> Result<(), StoreError> {
        Self::validate_key(key);
        self.delete_chunk(std::slice::from_ref(&key))
            .map(|_| ())
            .map_err(|e| Self::wrap(e, "delete", key))
    }

    fn get_by_prefix(&self, prefix: &str) -> Result<BTreeMap<String, RedisValue>, StoreError> {
        let keys = self
            .scan_keys(prefix)
            .map_err(|e| Self::wrap(e, "get_by_prefix", prefix))?;
        let mut result = BTreeMap::new();
        for k in keys {
            let v = self.get(&k)?;
            if !v.is_null() {
                result.insert(k, v);
            }
        }
        Ok(result)
    }

    fn delete_by_prefix(&self, prefix: &str, batch_size: Option<u32>) -> Result<(), StoreError> {
        let keys = self
            .scan_keys(prefix)
            .map_err(|e| Self::wrap(e, "delete_by_prefix", prefix))?;
        if !keys.is_empty() {
            self.batch_delete(
                &keys.iter().map(|s| s.as_str()).collect::<Vec<_>>(),
                batch_size,
            )?;
        }
        Ok(())
    }

    fn mget(&self, keys: &[&str]) -> Result<Vec<RedisValue>, StoreError> {
        if keys.is_empty() {
            return Ok(Vec::new());
        }
        self.try_mget(keys).map_err(|e| Self::wrap(e, "mget", ""))
    }

    fn batch_delete(&self, keys: &[&str], batch_size: Option<u32>) -> Result<i32, StoreError> {
        if keys.is_empty() {
            return Ok(0);
        }
        let mut deleted = 0i32;
        match batch_size {
            None | Some(0) => {
                deleted += self.delete_chunk(keys)? as i32;
            }
            Some(size) if size > 0 => {
                let mut idx = 0;
                while idx < keys.len() {
                    let end = std::cmp::min(idx + size as usize, keys.len());
                    deleted += self.delete_chunk(&keys[idx..end])? as i32;
                    idx = end;
                }
            }
            Some(_) => {}
        }
        Ok(deleted)
    }

    fn pipeline(&self) -> Result<KvStorePipeline, StoreError> {
        // The executor routes each queued op back through this store — mirrors
        // Java's `pipeline()` lambda (set→setInternal, get→get, isExists→isExists).
        let executor = RedisStorePipelineExecutor {
            store_ptr: self as *const _,
        };
        Ok(KvStorePipeline::new(Box::new(executor)))
    }
}

// ---------------------------------------------------------------------------
// Pipeline executor — routes queued ops back through this store
// ---------------------------------------------------------------------------

struct RedisStorePipelineExecutor {
    /// Raw pointer to the owning store. Valid for the pipeline's lifetime —
    /// the store outlives the pipeline it hands out (callers use the pipeline
    /// immediately, then drop it; the store stays in scope).
    store_ptr: *const RedisStore,
}

// SAFETY: the executor is held inside a KvStorePipeline returned to the
// caller, who keeps the owning `RedisStore` alive for at least as long as the
// pipeline. The pointer is only dereferenced inside `execute`, which the
// caller invokes while the store is still in scope. This mirrors the Java
// lambda capturing `this`.
unsafe impl Send for RedisStorePipelineExecutor {}
unsafe impl Sync for RedisStorePipelineExecutor {}

impl KvPipelineExecutor for RedisStorePipelineExecutor {
    fn execute(&self, ops: &[KvOp]) -> Vec<RedisValue> {
        // SAFETY: store outlives the pipeline (see Send/Sync note).
        let store: &RedisStore = unsafe { &*self.store_ptr };
        let mut results = Vec::with_capacity(ops.len());
        for op in ops {
            match op {
                KvOp::Set {
                    key,
                    value,
                    expiry_secs,
                } => {
                    let _ = store.set_internal(key, value, *expiry_secs);
                    results.push(RedisValue::Null); // Java returns null for set
                }
                KvOp::Get { key } => {
                    let v = store.get(key).unwrap_or(RedisValue::Null);
                    results.push(v);
                }
                KvOp::Exists { key } => {
                    let b = store.is_exists(key).unwrap_or(false);
                    results.push(RedisValue::Bool(b));
                }
            }
        }
        results
    }
}

// ---------------------------------------------------------------------------
// Error wrapping helpers
// ---------------------------------------------------------------------------

impl RedisStore {
    /// `requireKey` — Java throws NPE on null key. Rust keys are `&str`
    /// (never null), so this is a sanity no-op kept for parity.
    fn validate_key(_key: &str) {}

    /// Wrap a store error with the operation + key context, mirroring Java's
    /// `RuntimeException("Failed to <op> key: <key>", cause)` wrapping.
    fn wrap(e: StoreError, op: &'static str, key: &str) -> StoreError {
        match e {
            // Already contextualized — pass through (avoid double-wrapping).
            StoreError::Operation { .. } => e,
            _ => StoreError::operation(op, format!("key={key}: {e}")),
        }
    }
}

#[cfg(test)]
mod tests {
    //! These tests mirror the Java `RedisStoreTest` scenarios against the
    //! in-process map-backed client (the role Java's `FakeRedisClient` and
    //! `UrlBackedRedisClient` play in tests). They exercise the dispatch /
    //! scan / binary-preference / batch / pipeline / TTL-refresh logic that
    //! lives in THIS file, regardless of which client backs it.

    use super::*;
    use crate::store::kv::in_process::InProcessRedisClient;
    use crate::store::kv::pipeline::KvStorePipeline;

    fn store() -> RedisStore {
        let (c, _mc) = InProcessRedisClient::with_manual_clock(1_000_000);
        RedisStore::new(Box::new(c))
    }

    fn store_with_clock() -> (
        RedisStore,
        std::sync::Arc<crate::store::kv::in_process::ManualClock>,
    ) {
        let (c, mc) = InProcessRedisClient::with_manual_clock(1_000_000);
        (RedisStore::new(Box::new(c)), mc)
    }

    #[test]
    fn basic_crud_and_prefix_operations() {
        let s = store();
        s.set("user:1", &RedisValue::String("alice".into()))
            .unwrap();
        s.set("user:2", &RedisValue::Bytes(vec![1, 2, 3])).unwrap();
        s.set("other:1", &RedisValue::String("ignored".into()))
            .unwrap();

        assert_eq!(s.get("user:1").unwrap().as_str(), Some("alice"));
        match s.get("user:2").unwrap() {
            RedisValue::Bytes(b) => assert_eq!(b, vec![1, 2, 3]),
            _ => panic!("expected bytes"),
        }
        assert!(s.is_exists("user:1").unwrap());
        let m = s.get_by_prefix("user:").unwrap();
        assert_eq!(m.len(), 2);
        s.delete_by_prefix("user:", Some(1)).unwrap();
        assert!(!s.is_exists("user:1").unwrap());
        assert!(!s.is_exists("user:2").unwrap());
        assert!(s.is_exists("other:1").unwrap());
    }

    // 模拟 Redis MATCH 对 `*`、`?`、`[...]`、`\` 的模式匹配语义。
    fn redis_glob_matches(pattern: &str, text: &str) -> bool {
        fn match_slice(pat: &[char], txt: &[char]) -> bool {
            match pat.first() {
                None => txt.is_empty(),
                Some('*') => {
                    let rest = &pat[1..];
                    (0..=txt.len()).any(|i| match_slice(rest, &txt[i..]))
                }
                Some('?') => !txt.is_empty() && match_slice(&pat[1..], &txt[1..]),
                Some('\\') => match (pat.get(1), txt.first()) {
                    (Some(p), Some(t)) if p == t => match_slice(&pat[2..], &txt[1..]),
                    _ => false,
                },
                Some('[') => {
                    let Some(end) = pat[1..].iter().position(|&c| c == ']') else {
                        return false;
                    };
                    let Some(&ch) = txt.first() else {
                        return false;
                    };
                    let group = &pat[1..1 + end];
                    group.contains(&ch) && match_slice(&pat[2 + end..], &txt[1..])
                }
                Some(p) => txt.first() == Some(p) && match_slice(&pat[1..], &txt[1..]),
            }
        }
        let pat: Vec<char> = pattern.chars().collect();
        let txt: Vec<char> = text.chars().collect();
        match_slice(&pat, &txt)
    }

    struct MatchClient(InProcessRedisClient);

    type Reply = Result<Option<RedisValue>, RedisStoreError>;

    impl RedisClient for MatchClient {
        fn scan(&self, pattern: &str) -> Reply {
            let Some(RedisValue::List(all)) = self.0.scan("*")? else {
                return Ok(Some(RedisValue::List(Vec::new())));
            };
            let matched = all
                .into_iter()
                .filter(|v| v.as_str().is_some_and(|k| redis_glob_matches(pattern, k)))
                .collect();
            Ok(Some(RedisValue::List(matched)))
        }
        fn set(&self, key: &str, value: &RedisValue) -> Reply {
            RedisClient::set(&self.0, key, value)
        }
        fn set_conditional(
            &self,
            key: &str,
            value: &RedisValue,
            nx: bool,
            ttl: Option<u64>,
        ) -> Reply {
            self.0.set_conditional(key, value, nx, ttl)
        }
        fn get_string(&self, key: &str) -> Reply {
            self.0.get_string(key)
        }
        fn get_bytes(&self, key: &str) -> Reply {
            self.0.get_bytes(key)
        }
        fn exists(&self, key: &str) -> Reply {
            self.0.exists(key)
        }
        fn delete_many(&self, keys: &[&str]) -> Reply {
            self.0.delete_many(keys)
        }
        fn mget(&self, keys: &[&str]) -> Reply {
            RedisClient::mget(&self.0, keys)
        }
        fn expire(&self, key: &str, ttl: u64) -> Reply {
            self.0.expire(key, ttl)
        }
        fn pipeline(
            &self,
        ) -> Result<Option<Box<dyn crate::store::kv::RedisPipeline>>, RedisStoreError> {
            RedisClient::pipeline(&self.0)
        }
        fn is_cluster(&self) -> bool {
            false
        }
    }

    #[test]
    fn prefix_operations_match_literal_redis_pattern_characters() {
        let glob = RedisStore::new(Box::new(MatchClient(InProcessRedisClient::new())));
        for store in [glob, store()] {
            for (prefix, other) in [
                ("a[1]:", "a1:x"),
                (r"a\:", "a:x"),
                ("a?:", "ab:x"),
                ("a*:", "abc:x"),
            ] {
                let key = format!("{prefix}x");
                store.set(&key, &RedisValue::Long(1)).unwrap();
                store.set(other, &RedisValue::Long(2)).unwrap();
                let entries = store.get_by_prefix(prefix).unwrap();
                assert_eq!(entries.len(), 1, "prefix {prefix}");
                assert!(entries.contains_key(&key));
                store.delete_by_prefix(prefix, None).unwrap();
                assert!(!store.is_exists(&key).unwrap());
                assert!(store.is_exists(other).unwrap());
            }
        }
    }

    #[test]
    fn exclusive_set_nx_semantics() {
        let (s, clock) = store_with_clock();
        assert!(s
            .exclusive_set("lock", &RedisValue::String("first".into()), Some(1))
            .unwrap());
        assert!(!s
            .exclusive_set("lock", &RedisValue::String("second".into()), Some(1))
            .unwrap());
        // After TTL expires, NX succeeds again.
        clock.advance(2);
        assert!(s
            .exclusive_set("lock", &RedisValue::String("second".into()), Some(1))
            .unwrap());
    }

    #[test]
    fn mget_returns_values_in_order() {
        let s = store();
        s.set("k1", &RedisValue::String("v1".into())).unwrap();
        s.set("k2", &RedisValue::String("v2".into())).unwrap();
        s.exclusive_set("lock", &RedisValue::String("held".into()), None)
            .unwrap();
        let r = s.mget(&["k1", "missing", "lock"]).unwrap();
        assert_eq!(r.len(), 3);
        assert_eq!(r[0].as_str(), Some("v1"));
        assert!(r[1].is_null());
        assert_eq!(r[2].as_str(), Some("held"));
    }

    #[test]
    fn batch_delete_counts_across_chunks() {
        let s = store();
        s.set("k1", &RedisValue::String("v".into())).unwrap();
        s.set("k2", &RedisValue::String("v".into())).unwrap();
        // batchSize=1 forces two chunks.
        let n = s.batch_delete(&["k1", "missing", "k2"], Some(1)).unwrap();
        assert_eq!(n, 2);
        assert!(!s.is_exists("k1").unwrap());
        assert!(!s.is_exists("k2").unwrap());
    }

    #[test]
    fn pipeline_set_get_exists() {
        let s = store();
        let pipe: KvStorePipeline = s.pipeline().unwrap();
        pipe.set_with_expiry("pipe:ttl", RedisValue::String("value".into()), 1);
        pipe.set("pipe:stable", RedisValue::String("stable".into()));
        pipe.get("pipe:ttl");
        pipe.exists("pipe:stable");
        let r = pipe.execute();
        assert_eq!(r.len(), 4);
        // set → null, set → null, get → value, exists → true
        assert!(matches!(r[0], RedisValue::Null));
        assert!(matches!(r[1], RedisValue::Null));
        assert_eq!(r[2].as_str(), Some("value"));
        assert!(matches!(r[3], RedisValue::Bool(true)));
    }

    #[test]
    fn refresh_ttl_extends_key_lifetime() {
        let (s, clock) = store_with_clock();
        s.set("k", &RedisValue::String("v".into())).unwrap();
        s.expire_key("k", 1).unwrap();
        // Without refresh, the key would expire at t+1.
        clock.advance(0);
        s.refresh_ttl(&["k".to_string()], 10);
        clock.advance(5);
        assert!(
            s.is_exists("k").unwrap(),
            "key should still be alive after refresh+5s"
        );
    }

    #[test]
    fn refresh_ttl_noop_on_empty_or_zero() {
        let s = store();
        s.set("k", &RedisValue::String("v".into())).unwrap();
        // Empty keys list → no-op, no panic.
        s.refresh_ttl(&[], 5);
        // ttl=0 → no-op.
        s.refresh_ttl(&["k".to_string()], 0);
        assert!(s.is_exists("k").unwrap());
    }

    #[test]
    fn binary_preferred_when_java_ser_magic_present() {
        // A payload starting with 0xAC 0xED must round-trip as bytes.
        let s = store();
        let payload = vec![0xAC, 0xED, 0x00, 0x05, 0x7B];
        s.set("blob-key", &RedisValue::Bytes(payload.clone()))
            .unwrap();
        match s.get("blob-key").unwrap() {
            RedisValue::Bytes(b) => assert_eq!(b, payload),
            _ => panic!("expected bytes preserved for java ser magic"),
        }
    }

    #[test]
    fn cluster_detection_passes_through() {
        let standalone = store();
        assert!(!standalone.is_cluster());
        let cluster = RedisStore::new(Box::new(InProcessRedisClient::new().as_cluster()));
        assert!(cluster.is_cluster());
    }

    #[test]
    fn delete_single_delegates_to_chunk() {
        let s = store();
        s.set("k", &RedisValue::String("v".into())).unwrap();
        s.delete("k").unwrap();
        assert!(!s.is_exists("k").unwrap());
    }

    #[test]
    fn mget_empty_returns_empty() {
        let s = store();
        let r = s.mget(&[]).unwrap();
        assert!(r.is_empty());
    }

    #[test]
    fn batch_delete_empty_returns_zero() {
        let s = store();
        assert_eq!(s.batch_delete(&[], None).unwrap(), 0);
    }

    #[test]
    fn get_missing_returns_null() {
        let s = store();
        assert_eq!(s.get("nope").unwrap(), RedisValue::Null);
    }

    #[test]
    fn get_by_prefix_excludes_missing_values() {
        let s = store();
        s.set("p:1", &RedisValue::String("a".into())).unwrap();
        s.set("p:2", &RedisValue::Null).unwrap();
        let m = s.get_by_prefix("p:").unwrap();
        // p:2 stored as Null → excluded (Java: `if (value != null)`).
        assert_eq!(m.len(), 1);
        assert!(m.contains_key("p:1"));
    }
}
