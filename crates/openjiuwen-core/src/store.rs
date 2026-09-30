//! Storage infrastructure — KV stores and workflow checkpointing.
//!
//! Elevated 2026-09-30 from `extension/store` (+ `session/checkpointer`)
//! when the extension layer was dismantled: the two subtrees are
//! infrastructure the agent framework consumes directly (session persists
//! through the checkpoint seam; single_agent/duplexagent call
//! `store::checkpoint` without going through session), not optional protocol
//! extensions.
//!
//! - [`kv`] — the `BaseKVStore` SPI + `RedisStore` backend + in-process
//!   reference client + the real-redis backend (`real_redis_backend`).
//! - [`checkpoint`] — the workflow/session checkpointer (`Checkpointer`
//!   trait, in-memory + persistence impls, the `CheckpointSession` Value-only
//!   data-view seam session types implement).
//!
//! Dependency direction: `store` depends on `common`/`models`/`graph` and is
//! consumed by `session`/`a2a` — no edge back into `session` (the
//! `CheckpointSession` seam is Value-only; see `store/checkpoint/mod.rs`).

pub mod checkpoint;
pub mod kv;
