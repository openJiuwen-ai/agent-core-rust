//! Storage infrastructure — the storage **base**: faces and their backends.
//!
//! Layer 1. `store` holds both the storage *faces* (a `trait` plus its value
//! types) and the *backends* that implement them, one directory per face:
//!
//! | face | directory | upstream | 默认实现（不注入时） |
//! |---|---|---|---|
//! | KV | [`kv`] | Java `com.openjiuwen.spi.store.kv` + `extensions.store.kv` | [`kv::sqlite::SqliteKVStore`]（单机文件）/ [`kv::in_process::InProcessRedisClient`]（进程内，带 TTL） |
//! | DB | [`db`] | `foundation.store.base_db_store.BaseDbStore` | [`db::sqlite::SqliteDbStore`] |
//! | Message | [`message`] | `foundation.store.base_message_store.BaseMessageStore` | 无（`testing::InMemoryMessageStore` 只是替身） |
//! | Vector | [`vector`] | `foundation.store.base_vector_store.BaseVectorStore` | [`vector::in_memory::InMemoryVectorStore`] |
//! | Memory index | [`index`] | `foundation.store.base_memory_index.BaseMemoryIndex` | [`index::simple::SimpleMemoryIndex`] |
//! | Embedding | [`embedding`] | `retrieval.embedding.base.Embedding` | [`embedding::openai_compatible::OpenAiCompatibleEmbedding`] |
//! | Reranker | [`reranker`] | `foundation.store.base_reranker.Reranker` | [`reranker::http::HttpReranker`] |
//! | Checkpoint | [`checkpoint`] | `core.session.checkpointer` | [`checkpoint::inmemory::InMemoryCheckpointer`] / [`checkpoint::persistence::PersistenceCheckpointer`] |
//!
//! Each `<face>/mod.rs` is the face; any other file in the directory is a
//! backend (e.g. [`kv::sqlite`], [`kv::redis_store`]). [`testing`] holds the
//! test doubles, and backs the integration crates.
//!
//! The "默认实现" column is the Z batch's outcome (2026-10-05,
//! *jiuwen-core-store真后端补齐* Z01–Z06): every face but `message` now has a
//! backend that runs without the host injecting one — the trait stays
//! injectable, it just is no longer the only way to get one. The assembled
//! stack is exercised by `tests/store_default_stack.rs`. Two of those defaults
//! are in-memory only: [`vector::in_memory::InMemoryVectorStore`] and
//! [`checkpoint::inmemory::InMemoryCheckpointer`] do not survive a
//! rebuild, so a restarted stack re-reads payloads but cannot score them.
//!
//! # Provenance
//!
//! Three lineages meet here, which is why one name covers several things:
//!
//! - [`kv`] and [`checkpoint`] were elevated on 2026-09-30 from the dismantled
//!   `extension/store` layer (+ `session/checkpointer`) — a port of the Java
//!   SPI plus its Redis backend, and of Python's session checkpointer;
//! - the other six faces arrived on 2026-10-05 (the W batch,
//!   *jiuwen-core-存储血统与命名对照* D1) from `memory/storage/`, where the
//!   memory port had mirrored them as injected traits.
//!
//! Faces and backends share a layer because a storage face belongs where the
//! storage mechanism is — `structure-rules` §7.2. Upstream splits Java's
//! `spi/store` (faces) from `core/foundation/store` (backends); Rust keeps them
//! together, one face per directory, since a `mod.rs`-holds-the-face,
//! sibling-holds-the-backend split reads the same and keeps a face's backends
//! next to it.
//!
//! # Dependency direction
//!
//! `store` depends on `common` and `models` and is consumed by `session`,
//! `memory`, `a2a` and `graph`; no module edge points back up. Its former
//! `graph` dependency went with the graph-store sink (2026-10-08 — the
//! [`checkpoint::GraphStore`] face now belongs here, see `checkpoint/graph_store.rs`).
//! `reqwest` and `rusqlite` are *external crate* dependencies and are not part
//! of the layering rule — `models` (also layer 1) already speaks HTTP.
//!
//! The `CheckpointSession` seam (see `store/checkpoint/mod.rs`) is Value-only.
//! Its `session` references all sit inside `#[cfg(test)]` blocks (rules §5 #7),
//! so nothing here reaches up to layer 2 in production code.

pub mod checkpoint;
pub mod db;
pub mod embedding;
pub mod index;
pub mod kv;
pub mod message;
pub mod reranker;
pub mod testing;
pub mod vector;
