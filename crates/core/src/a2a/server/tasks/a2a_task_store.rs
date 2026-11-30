//! Mirrors Java `com.openjiuwen.extensions.a2a.server.tasks.A2aTaskStore`.
//!
//! Java: the openJiuwen-facing A2A task-persistence SPI — extends the SDK
//! `TaskStore` contract (so demo / starter code depends on this type, not the
//! SDK trait directly) and exposes the `redis(String)` factory returning
//! `RedisA2aTaskStore.fromRedisUrl(url)`.
//!
//! Rust reuses the SDK trait verbatim (no wrapper type): [`A2aTaskStore`] is
//! the re-exported SDK [`a2a_server::TaskStore`], and [`redis`] is the
//! factory mirroring Java `A2aTaskStore.redis(String)`. The redis-backed
//! implementation lives in [`redis_a2a_task_store`](super::redis_a2a_task_store)
//! (Java `RedisA2aTaskStore`) — split 2026-09-04 so each Java class has a
//! 1:1 rust file.

use crate::common::exception::BaseError;

/// The SDK task-persistence contract that Java's `A2aTaskStore` extends.
pub use a2a_server::TaskStore as A2aTaskStore;

/// The redis-backed implementation Java's factory returns (Java
/// `RedisA2aTaskStore`).
///
/// 随 `store-redis` 刀门控（§3.2，P6）：SDK 的 `A2aTaskStore` 面（上）恒在，
/// 只有 redis 后端随之出图。
#[cfg(feature = "store-redis")]
pub use super::redis_a2a_task_store::RedisA2aTaskStore;

/// Redis-backed store for multi-instance A2A task resume — mirrors Java
/// `A2aTaskStore.redis(String)`.
#[cfg(feature = "store-redis")]
pub fn redis(redis_url: &str) -> Result<RedisA2aTaskStore, BaseError> {
    RedisA2aTaskStore::from_redis_url(redis_url)
}
