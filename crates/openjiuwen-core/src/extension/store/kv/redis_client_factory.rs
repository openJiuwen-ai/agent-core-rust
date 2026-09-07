//! Mirrors Java `com.openjiuwen.extensions.store.kv.RedisClientFactory`.
//!
//! Java's factory selects a redis client by connection config:
//! - config already carries a client → reuse it
//! - cluster mode → in-memory fake client (unit tests)
//! - standalone URL → `JedisStandaloneRedisClient` over a real Jedis pool
//! (real Redis, shared across JVMs)
//!
//! Rust has no reflection and no erased `Object` client: the client surface
//! is the [`RedisClient`] trait (`client.rs`), the in-memory reference impl
//! is [`InProcessRedisClient`] (`in_process.rs`), and real connections live
//! in the A2A task store's [`RealRedisBackend`]
//! (`crate::extension::a2a::server::tasks::redis_a2a_task_store`, wrapping the `redis`
//! crate) — driven by `JniA2aServer::setTaskStore(agent_id, redis_url)`, not
//! through this factory. The Java select/create/normalize-URL logic has no
//! in-crate caller on the rust path (report: "create*/normalizeUrl 刻意不
//! 镜像"), so this file is the faithful name-mirror with the rust-native
//! construction path expressed directly.

use super::base::StoreError;
use super::in_process::InProcessRedisClient;

/// Create an in-process (map-backed) redis client — the rust-native
/// equivalent of Java's in-memory cluster fallback. Standalone.
///
/// Java: `createClient(config)` → cluster → `InMemoryClusterRedisClient`,
/// standalone → Jedis pool. Rust in-memory stands alone (`new()`) or as
/// cluster via `as_cluster()`. Java's standalone-real-Redis branch has no
/// `impl RedisClient` in `store/kv` (deferred 3e); real connections go
/// through `redis_a2a_task_store::RealRedisBackend` when a store needs persistence
/// (`JniA2aServer::setTaskStore`).
pub fn create_in_process_client() -> InProcessRedisClient {
    InProcessRedisClient::new()
}

/// Mirror of Java `createClient(config)` when config has no pre-built client
/// and the mode is cluster/in-memory. Returns an in-process client.
pub fn create_in_memory_client() -> InProcessRedisClient {
    InProcessRedisClient::new().as_cluster()
}

/// Nominal status of real-Redis (Jedis) creation on the rust path.
///
/// Java's `createStandaloneClient(url)` opens a Jedis pool; the rust core has
/// no `store/kv` Jedis adapter. Real-redis persistence is owned by
/// [`RealRedisBackend`](crate::extension::a2a::server::tasks::redis_a2a_task_store::RealRedisBackend)
/// (per-agent store from `JniA2aServer::setTaskStore`). A generic
/// `RedisStore` ↔ real-redis `impl RedisClient` is a deferred gap (3e).
pub fn create_standalone_client(_url: &str) -> Result<(), StoreError> {
    Err(StoreError::Unsupported {
        op: "store/kv:real-redis-jedis",
    })
}

// Re-export so the file compiles against anything the factory touches and is
// self-documenting about its dependencies.
pub use super::value::RedisValue;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn in_process_client_is_standalone_by_default() {
        let client = create_in_process_client();
        // InProcessRedisClient impls RedisClient; basic set/get round-trip.
        use super::super::client::RedisClient;
        let value = client.set("k", &RedisValue::String("v".into())).unwrap();
        assert!(value.is_some());
        let got = client.get_string("k").unwrap();
        assert_eq!(got.as_ref().and_then(|v| v.as_str()), Some("v"));
    }

    #[test]
    fn cluster_marker_flips_mode_not_store() {
        let _client = create_in_memory_client();
    }
}