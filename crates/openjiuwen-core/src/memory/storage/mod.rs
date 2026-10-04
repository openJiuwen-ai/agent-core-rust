//! The injected storage faces (plan §3.2).
//!
//! Upstream `openjiuwen.core.memory` reaches seven ABCs under
//! `foundation.store` / `retrieval.embedding`, the runner's memory-event
//! callback and the harness workspace. That subsystem is not part of this port
//! (§1.4), so every face is mirrored here as a data model plus an injected
//! `trait`: the caller supplies the implementation and the port's tests supply
//! a double — the treatment `workflow/components/resource/retrieval_backend.rs`
//! gives `retrieval`.
//!
//! | # | upstream | here |
//! |---|---|---|
//! | 1 | `foundation.store.base_kv_store.BaseKVStore` | **reused** — [`crate::store::kv::BaseKVStore`] (synchronous) |
//! | 2 | `foundation.store.base_vector_store.BaseVectorStore` | [`vector_store::MemoryVectorStore`] |
//! | 3 | `foundation.store.base_memory_index.BaseMemoryIndex` + `SimpleMemoryIndex` | [`memory_index::MemoryIndex`] |
//! | 4 | `retrieval.embedding.base.Embedding` | [`embedding::EmbeddingBackend`] |
//! | 5 | `foundation.store.base_db_store.BaseDbStore` | [`db_store::MemoryDbStore`] |
//! | 6 | `foundation.store.base_message_store.BaseMessageStore` | [`message_store::MemoryMessageStore`] |
//! | 7 | `foundation.store.base_reranker.Reranker` | [`reranker::Reranker`] |
//! | 8 | `runner.callback.events.MemoryEvents` | [`crate::memory::memory_events::MemoryEventSink`] |
//! | 9 | `openjiuwen.harness.workspace.Workspace` | [`crate::memory::lite::workspace_view::WorkspaceView`] |
//!
//! Faces 8 and 9 are not "storage", but they are the same kind of edge — an
//! unported subsystem reached from inside `memory` — so they follow the same
//! rule: mirror the surface, inject the implementation, never `use` the other
//! module. §3.3 assertion 10 (`memory` names no upper layer) and assertion 11
//! (`memory` names no harness path) are what enforce it.

pub mod db_store;
pub mod embedding;
pub mod memory_index;
pub mod message_store;
pub mod reranker;
pub mod testing;
pub mod vector_store;
