//! Mirrors Java `com.openjiuwen.extensions.store.kv.JedisStandaloneRedisClient`.
//!
//! Java's adapter wraps a real Jedis pool (`JedisStandaloneRedisClient`) so
//! the store can talk to a shared Redis instance across JVMs. It is
//! package-private and only constructed by `RedisClientFactory`.
//!
//! Rust core has no Jedis binding and no store/kv `impl RedisClient` for a
//! real connection (report: deferred gap 3e). Real-Redis persistence on the
//! rust path is owned by [`RealRedisBackend`]
//! (`crate::extension::a2a::server::tasks::redis_a2a_task_store`, wrapping the `redis`
//! crate) — the per-agent store wired by `JniA2aServer::setTaskStore`. This
//! file is the faithful name-mirror of the Java adapter, documenting that
//! contract and pointing at the rust-native backend that supersedes it.
//!
//! The Java `set(String, byte[], ...)` / `get` binary-vs-text duality is
//! expressed on the rust side by [`RedisValue`] (`value.rs`) with the
//! binary-preference heuristic (Java serialization `0xAC 0xED` magic).

use crate::extension::a2a::server::tasks::redis_a2a_task_store::RealRedisBackend;

/// Re-export the rust-native real-redis backend that supersedes the Java
/// Jedis adapter. No store/kv-local client type exists (3e); callers that
/// need real Redis build a [`RealRedisBackend`] from a `redis::Client`.
pub use crate::extension::a2a::server::tasks::redis_a2a_task_store::RealRedisBackend as RealRedisClient;

#[doc(hidden)]
pub fn _assert_reachability() {
    // Keep the re-export used so the mirror file stays honest: real-redis
    // client construction lives in redis_a2a_task_store, reachable from here.
    let _ = std::marker::PhantomData::<fn() -> RealRedisBackend>;
}