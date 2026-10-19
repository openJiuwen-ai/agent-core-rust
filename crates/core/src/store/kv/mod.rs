//! Key-value storage — the `BaseKVStore` SPI + concrete backends.
//!
//! Rust port of the Java `com.openjiuwen.spi.store` (SPI contract) and
//! `com.openjiuwen.extensions.store.kv` (concrete `RedisStore`) + the
//! in-process `InMemoryKVStore` reference impl.
//!
//! ## Module map
//! - [`base`] — `BaseKVStore` trait (the SPI callers program against),
//!   `KVStoreProvider`, `StoreError`.
//! - [`value`] — `RedisValue` (the multi-morphic value type that replaces
//!   Java's erased `Object` payloads + `instanceof` normalization).
//! - [`client`] — `RedisClient` trait (the primitive surface `RedisStore`
//!   dispatches against; replaces Java's reflective `tryInvoke`), `RedisPipeline`.
//! - [`pipeline`] — `KvStorePipeline` + `KvOp` + `KvPipelineExecutor`.
//! - [`in_process`] — `InProcessRedisClient`: the map-backed client that
//!   backs a `RedisStore` when no external client is configured (Java's
//!   `UrlBackedRedisClient`) AND stands alone as an in-memory store
//!   (Java's `InMemoryKVStore`).
//! - [`redis_store`] — `RedisStore`: the 871-line dispatch/coercion/scan/
//!   binary/batch/pipeline/TTL store, expressed purely against `RedisClient`.
//! - [`sqlite`] — `SqliteKVStore`: file-backed `BaseKVStore` over a single
//!   sqlite database; the rust-native persistence backend for the persistence
//!   checkpointer (no host adapter needed — the core owns the connection).
//!
//! ## Design: where the behavior lives
//! ALL of the Java 871-line reflection dispatch — alias fallback, type
//! coercion, multi-shape scan-result extraction, binary-vs-string preference
//! (0xAC 0xED magic), batch chunking, the pipeline executor, TTL refresh-via-
//! pipeline — is Rust, in [`redis_store`] + [`value`] + [`client`]. Java (the
//! JNI wrapper in `openjiuwen-jni`) implements `RedisClient` by forwarding
//! to the host Jedis/Lettuce binding; it carries no behavior logic. This
//! satisfies the project rule: core sinks to Rust, Java is a thin delegation
//! layer.

pub mod base;
pub mod client;
pub mod in_process;
// —— 分层 feature 刀（§3.2 store 组，P6 落）：redis 一簇随 `store-redis` 出图。
//    `client.rs`（`RedisClient`/`RedisPipeline`/`RedisStoreError` 三个 trait/错误型）
//    **不门控**——`in_process.rs` 的 `InProcessRedisClient` 与
//    `base.rs` 的 `StoreError` 转换都靠它，属 `store-core` 的面。 ——
#[cfg(feature = "store-redis")]
pub mod jedis_standalone_redis_client;
pub mod pipeline;
#[cfg(feature = "store-redis")]
pub mod real_redis_backend;
#[cfg(feature = "store-redis")]
pub mod redis_client_factory;
#[cfg(feature = "store-redis")]
pub mod redis_kv_text_util;
#[cfg(feature = "store-redis")]
pub mod redis_store;
#[cfg(feature = "store-sqlite")]
pub mod sqlite;
pub mod value;

pub use base::{BaseKVStore, KVStoreProvider, StoreError};
pub use client::{RedisClient, RedisPipeline, RedisStoreError};
pub use in_process::{Clock, InProcessRedisClient, ManualClock, SystemClock};
pub use pipeline::{KvOp, KvPipelineExecutor, KvStorePipeline};
#[cfg(feature = "store-redis")]
pub use real_redis_backend::{BackendError, RealRedisBackend, RedisBackend};
#[cfg(feature = "store-redis")]
pub use redis_store::RedisStore;
#[cfg(feature = "store-sqlite")]
pub use sqlite::{SqliteKVStore, SqliteKVStoreProvider};
pub use value::RedisValue;
