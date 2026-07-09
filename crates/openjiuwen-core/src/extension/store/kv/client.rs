//! The opaque redis-client abstraction.
//!
//! Rust port of the *target* side of Java `RedisStore`'s reflective dispatch.
//!
//! Java's `RedisStore` holds an `Object redisClient` (Jedis / Lettuce /
//! Redisson, unknown at compile time) and probes it at runtime with
//! `tryInvoke(redisClient, ["set", "setnx", "setIfAbsent", ...], args)`.
//! Each probe returns an `InvocationOutcome(handled, value)` — `handled=false`
//! means "this client doesn't have a method with that name/shape; try the next
//! alias." There is no Rust reflection, so the same polymorphism is expressed
//! as a trait whose methods are all `Option<...>`: returning `None` is the
//! exact analogue of `!outcome.handled()` ("not supported by this client"),
//! and the store's alias-fallback chain becomes ordinary `None`-checks.
//!
//! ## What lives where
//! - **This trait** — the canonical primitive surface. A host adapter
//!   implements it; each method maps to the host redis binding's real API.
//!   Methods that the host binding lacks return `None`.
//! - [`crate::extension::store::kv::redis_store::RedisStore`] — the 871-line
//!   dispatch / coercion / scan-extraction / binary-detection / batch-chunking
//!   / pipeline / TTL logic, expressed purely in terms of this trait.
//! - [`crate::extension::store::kv::in_process`] — a map-backed
//!   reference impl (Java's `UrlBackedRedisClient` analogue) usable when no
//!   external client is wired, and the cargo-test mock.
//!
//! ## Synchronous, not async
//! The Java port is synchronous (virtual-thread blocking). The Rust trait is
//! synchronous too — these ops are sub-millisecond local calls against an
//! already-connected client, and the ReAct loop drives them on a tokio worker
//! thread. A truly async client can be wrapped by blocking-on its futures
//! inside the trait methods (the host adapter owns that decision).

use super::value::RedisValue;

/// The primitive redis-client surface `RedisStore` dispatches against.
///
/// Every method returns `Option<T>`: `Some` = "supported + succeeded" (mirrors
/// Java `InvocationOutcome.handled=true`), `None` = "this client does not
/// expose this operation/shape" (mirrors `!handled`). The store probes
/// aliases by chaining `None`-checks, exactly as Java chains
/// `if (!outcome.handled()) outcome = tryInvoke(...)`.
///
/// Errors (a real redis failure) are reported via `Result` — `Err` is the
/// analogue of Java's thrown exception (the reflective `invoke` rethrows the
/// underlying cause). `Ok(None)` = unsupported, `Ok(Some(x))` = success.
pub trait RedisClient: Send + Sync {
    // -----------------------------------------------------------------
    // SET family — aliases: set / setnx / setNx / setIfAbsent / exclusiveSet
    // -----------------------------------------------------------------

    /// Plain `SET key value` (no expiry, overwrite).
    /// Java alias order: `["set"]`.
    fn set(&self, key: &str, value: &RedisValue) -> Result<Option<RedisValue>, RedisStoreError>;

    /// `SET key value [NX] [EX expiry]` — set-if-absent, optionally with TTL.
    /// Returns `Some(Bool(true))` on success, `Some(Bool(false))` if NX failed.
    ///
    /// `nx=true` requests set-NX semantics; `expiry_secs` is `Some(s)` for
    /// `EX s`, `None` for no expiry. The client MAY combine NX+EX in one call
    /// (Lettuce `setIfAbsent(k,v,Duration)`, Jedis `set(k,v,SetParams.nx().ex(s))`)
    /// or fall back to separate `setnx`+`expire`. Returning `None` means
    /// "I can't do this shape at all" — the store then tries alias variants.
    ///
    /// Java alias order: `["exclusiveSet","setIfAbsent"]` (with expiry) →
    /// `["set"]` (nx+expiry) → `["exclusiveSet","setIfAbsent"]` (no expiry) →
    /// `["set"]` (nx) → `["setnx","setNx"]`.
    fn set_conditional(
        &self,
        key: &str,
        value: &RedisValue,
        nx: bool,
        expiry_secs: Option<u64>,
    ) -> Result<Option<RedisValue>, RedisStoreError>;

    // -----------------------------------------------------------------
    // GET family
    // -----------------------------------------------------------------

    /// `GET key` returning the value as a string (text path).
    /// Java alias: `["get"]` with `String` first param.
    fn get_string(&self, key: &str) -> Result<Option<RedisValue>, RedisStoreError>;

    /// `GET key` returning the value as raw bytes (binary path).
    /// Java alias: `["get"]` with `byte[]` first param.
    fn get_bytes(&self, key: &str) -> Result<Option<RedisValue>, RedisStoreError>;

    // -----------------------------------------------------------------
    // EXISTS — aliases: isExists / exists
    // -----------------------------------------------------------------

    /// `EXISTS key` → `Some(Int(1))`/`Some(Int(0))` (or `Bool`).
    /// Java alias order: `["isExists","exists"]`.
    fn exists(&self, key: &str) -> Result<Option<RedisValue>, RedisStoreError>;

    // -----------------------------------------------------------------
    // DELETE — aliases: delete / del; args: String[] OR List<String>
    // -----------------------------------------------------------------

    /// `DEL key1 key2 ...` → count removed.
    /// Java alias order: `["delete","del"]` with `String[]` then `List<String>`.
    fn delete_many(&self, keys: &[&str]) -> Result<Option<RedisValue>, RedisStoreError>;

    // -----------------------------------------------------------------
    // MGET — args: List<String> OR String[]
    // -----------------------------------------------------------------

    /// `MGET k1 k2 ...` → `Some(List[v1, v2, ...])`.
    /// Java alias order: `["mget"]` with `List<String>` then `String[]`.
    fn mget(&self, keys: &[&str]) -> Result<Option<RedisValue>, RedisStoreError>;

    // -----------------------------------------------------------------
    // SCAN — aliases: scanIter / keys / scan / scanKeys / keySet; Map fallback
    // -----------------------------------------------------------------

    /// `SCAN MATCH pattern` → matching keys.
    /// Java alias order: `["scanIter","keys","scan"]` (with pattern) →
    /// `["scanKeys"]` (with prefix) → `["keySet"]` (no args).
    ///
    /// The store passes the glob pattern (`prefix + "*"`) here; an adapter
    /// that only supports prefix scanning may ignore the `*` and match by
    /// prefix (the Java `scanKeys` variant does exactly this).
    fn scan(&self, pattern: &str) -> Result<Option<RedisValue>, RedisStoreError>;

    // -----------------------------------------------------------------
    // EXPIRE
    // -----------------------------------------------------------------

    /// `EXPIRE key secs` → `Some(Bool(true))` on success.
    /// Java alias: `["expire"]`.
    fn expire(&self, key: &str, ttl_secs: u64) -> Result<Option<RedisValue>, RedisStoreError>;

    // -----------------------------------------------------------------
    // PIPELINE — aliases: pipeline / pipelined
    // -----------------------------------------------------------------

    /// Begin a pipeline. Returns a handle the store drives `expire`+`execute`
    /// on (Java's `refreshTtlViaClientPipeline`). `None` = no pipeline
    /// support (the store then falls back to per-key `expire`).
    fn pipeline(&self) -> Result<Option<Box<dyn RedisPipeline>>, RedisStoreError>;

    /// Whether the client name contains "Cluster" — Java's
    /// `client.getClass().getSimpleName().contains("Cluster")`. The adapter
    /// knows its own type at construction, so this is a plain method rather
    /// than reflection.
    fn is_cluster(&self) -> bool;
}

/// A redis pipeline handle — the subset `RedisStore.refreshTtl` drives.
///
/// Mirrors the surface Java probes on the object returned by `pipeline()`:
/// `expire(key, secs)` then `execute`/`exec`/`sync`.
pub trait RedisPipeline: Send {
    /// Queue an EXPIRE. Returns `false` if this pipeline can't expire
    /// (Java `!expireOutcome.handled()`).
    fn expire(&mut self, key: &str, ttl_secs: u64) -> bool;

    /// Run all queued ops. Returns `false` if the pipeline can't execute
    /// (Java `!executeOutcome.handled()`).
    fn execute(&mut self) -> bool;
}

/// Error type for redis-client operations.
///
/// Mirrors Java's `RuntimeException("Failed to ...", cause)` wrapping: a
/// status code + message + optional cause chain. Carries the same semantic
/// weight as the reflective `invoke` rethrowing the underlying exception.
#[derive(Debug, thiserror::Error)]
pub enum RedisStoreError {
    /// A redis operation failed on the host client (network, auth, etc.).
    #[error("redis operation '{op}' failed: {message}")]
    Operation {
        op: &'static str,
        message: String,
    },

    /// The client does not support the requested operation/shape at all
    /// (after all alias fallbacks were exhausted).
    #[error("redis client does not support '{op}'")]
    Unsupported {
        op: &'static str,
    },
}

impl RedisStoreError {
    pub fn operation(op: &'static str, message: impl Into<String>) -> Self {
        Self::Operation {
            op,
            message: message.into(),
        }
    }

    pub fn unsupported(op: &'static str) -> Self {
        Self::Unsupported { op }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A minimal mock client used by the value/contract tests in this module.
    /// The full RedisStore tests live in `redis_store.rs::tests` and use the
    /// richer in-process client.
    struct NopClient;

    impl RedisClient for NopClient {
        fn set(&self, _: &str, _: &RedisValue) -> Result<Option<RedisValue>, RedisStoreError> {
            Ok(None)
        }
        fn set_conditional(
            &self,
            _: &str,
            _: &RedisValue,
            _: bool,
            _: Option<u64>,
        ) -> Result<Option<RedisValue>, RedisStoreError> {
            Ok(None)
        }
        fn get_string(&self, _: &str) -> Result<Option<RedisValue>, RedisStoreError> {
            Ok(None)
        }
        fn get_bytes(&self, _: &str) -> Result<Option<RedisValue>, RedisStoreError> {
            Ok(None)
        }
        fn exists(&self, _: &str) -> Result<Option<RedisValue>, RedisStoreError> {
            Ok(None)
        }
        fn delete_many(
            &self,
            _: &[&str],
        ) -> Result<Option<RedisValue>, RedisStoreError> {
            Ok(None)
        }
        fn mget(&self, _: &[&str]) -> Result<Option<RedisValue>, RedisStoreError> {
            Ok(None)
        }
        fn scan(&self, _: &str) -> Result<Option<RedisValue>, RedisStoreError> {
            Ok(None)
        }
        fn expire(&self, _: &str, _: u64) -> Result<Option<RedisValue>, RedisStoreError> {
            Ok(None)
        }
        fn pipeline(&self) -> Result<Option<Box<dyn RedisPipeline>>, RedisStoreError> {
            Ok(None)
        }
        fn is_cluster(&self) -> bool {
            false
        }
    }

    #[test]
    fn nop_client_reports_unsupported_everywhere() {
        let c = NopClient;
        assert!(c.set("k", &RedisValue::String("v".into())).unwrap().is_none());
        assert!(c.exists("k").unwrap().is_none());
        assert!(!c.is_cluster());
    }

    #[test]
    fn error_constructors_format() {
        let e = RedisStoreError::operation("set", "boom");
        assert!(matches!(e, RedisStoreError::Operation { op: "set", .. }));
        assert!(format!("{e}").contains("set"));
        let u = RedisStoreError::unsupported("scan");
        assert!(matches!(u, RedisStoreError::Unsupported { op: "scan" }));
    }
}
