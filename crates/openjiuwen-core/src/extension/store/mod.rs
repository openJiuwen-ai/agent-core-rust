//! Storage extensions — KV stores, and (future) object/vector stores.
//!
//! Rust port of the Java `com.openjiuwen.extensions.store` namespace.
//!
//! Currently exposes [`kv`]: the `BaseKVStore` SPI + `RedisStore` backend
//! + in-process reference client. Vector stores (`vector`) and object
//! storage (`object`) live under `com.openjiuwen.spi.store` in Java and
//! will be ported as their host integrations demand.

pub mod kv;
