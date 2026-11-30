//! Storage infrastructure — the storage **base**: faces and their backends.
//!
//! Layer 1. `store` holds both the storage *faces* (a `trait` plus its value
//! types) and the *backends* that implement them, one directory per face:
//!
//! | face | directory | upstream | 默认实现（不注入时） |
//! |---|---|---|---|
//! | KV | [`kv`] | Java `com.openjiuwen.spi.store.kv` + `extensions.store.kv` | [`kv::sqlite::SqliteKVStore`]（单机文件）/ [`kv::in_process::InProcessRedisClient`]（进程内，带 TTL） |
//! | DB | [`db`] | `foundation.store.base_db_store.BaseDbStore` | [`db::sqlite::SqliteDbStore`] |
//! | Message | [`message`] | `foundation.store.base_message_store.BaseMessageStore` | [`InMemoryMessageStore`]（进程内，消息全字段保留） |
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

// KV/checkpoint 模块继续直接公开，以兼容现有调用方。
// 仅供记忆模块使用的存储模块仍保持私有；下方通过精选导出项公开稳定的依赖注入接口，
// 包括 trait、DTO 和部分内置后端。
pub mod checkpoint;
pub(crate) mod db;
pub(crate) mod embedding;
pub(crate) mod index;
pub mod kv;
pub(crate) mod message;
pub(crate) mod reranker;
pub(crate) mod testing;
pub(crate) mod vector;

// 记忆后端 SPI：实现模块保持私有，仅公开应用构建 LongTermMemory 所需的 trait、
// 请求/值类型及默认后端，避免调用方依赖内部 manager。
#[cfg(feature = "store-sqlite")]
pub use db::SqliteDbStore;
pub use db::{BaseDbStore, DbRow, DbStatement, DbValue};
pub use index::{
    BaseMemoryIndex, MemoryDoc, MemoryIndexListRequest, MemoryIndexSearchRequest,
    SimpleMemoryIndex, StorageCodec,
};
pub use kv::{BaseKVStore, KvOp, KvPipelineExecutor, KvStorePipeline, RedisValue, StoreError};
pub use message::{BaseMessageStore, MessageAdd, MessageFilter, MessageMetadata};
/// message 面的**进程内默认后端**（原 `store::testing` 替身转正，2026-11-26
/// AAR 瘦身：memory AAR 的 in_memory 模式用它顶替内存 SQLite——进程生命
/// 周期语义一致，且保留消息全字段。与 `InMemoryVectorStore` /
/// `InProcessRedisClient` 同款「面 × 进程内后端」定位）。
pub use testing::InMemoryMessageStore;
pub use vector::{
    BaseVectorStore, CollectionSchema, FieldSchema, InMemoryVectorStore, VectorDataType,
    VectorSearchRequest, VectorSearchResult,
};

// 仅重新导出 Embedding 实现，不公开其内部模块结构。
#[cfg(feature = "store-net")]
pub use embedding::OpenAiCompatibleEmbedding;
pub use embedding::{Embedding, EmbeddingConfig};
// 跨 .so 双 tokio 桥的钉扎代理：memory AAR 在引擎创建期（归属运行时上下文内）
// 用它包装 embedding，jni-memory 经此门面路径访问（`embedding` 模块为 pub(crate)）。
pub use embedding::runtime_pinned::RuntimePinnedEmbedding;

/// Z 批收口冒烟：把七个默认实现装配成完整 stack 端到端跑一遍（原
/// `crates/core/tests/store_default_stack.rs`，Z06）。
///
/// 2026-10-11（C07 门面收窄）：本文件是**集成测试**（只能见 `pub` 项），而它用的
/// 七个面已转 `pub(crate)` ⇒ 按 §7 的同类处置整文件内迁为单元测试模块。
/// 文件内容一行未改，仅 import 前缀 `openjiuwen_core::store::` → `crate::store::`。
#[cfg(all(test, feature = "store-sqlite"))]
mod default_stack_tests;
