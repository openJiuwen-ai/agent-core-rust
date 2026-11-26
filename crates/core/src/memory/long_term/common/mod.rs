//! The long-term memory engine's shared helpers (`openjiuwen/core/memory/common/`).
//!
//! Three modules, as upstream:
//!
//! | module | mirrors |
//! |---|---|
//! | [`memory_naming`] | `common/base.py` — index-name generation, memory-type parsing, hit unpacking |
//! | [`distributed_lock`] | `common/distributed_lock.py` — the KV-backed cross-process lock |
//! | [`kv_prefix_registry`] | `common/kv_prefix_registry.py` — the module key-prefix registry |
//!
//! The name `common` here is upstream's directory, inside the `long_term`
//! engine; it is unrelated to [`crate::common`] (layer 0), which every module
//! in the crate uses.

pub mod distributed_lock;
pub mod kv_prefix_registry;
pub mod memory_naming;
