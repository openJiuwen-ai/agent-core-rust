//! Workflow resource components — Rust port of
//! `openjiuwen/core/workflow/components/resource/` (v0.1.19).
//!
//! Upstream's `resource/__init__.py` is empty (no re-exports), and so is this
//! module's own surface: the layout is
//!
//! - [`knowledge_retrieval_comp`] — `knowledge_retrieval_comp.py`:
//!   [`KnowledgeRetrievalComponent`](knowledge_retrieval_comp::KnowledgeRetrievalComponent)
//!   and its executable, configs and I/O models.
//! - [`retrieval_backend`] — **not an upstream module**: the `retrieval`
//!   subsystem's five module-level symbols as one injected trait, plus the
//!   data models the component reads off them.
//!
//! # Dependency direction (the injected-backend divergence)
//!
//! The three components under this package reach into two subsystems that sit
//! far outside the graph/workflow port — `openjiuwen.core.retrieval`
//! (84 files / ~13,180 lines, used by `knowledge_retrieval_comp.py`) and
//! `openjiuwen.core.memory` (104 files / ~18,233 lines, used by
//! `memory_retrieval_comp.py` / `memory_write_comp.py`). Neither is ported and
//! neither will be: `crate::workflow::components::resource` refers to them
//! **only** through injected traits (`retrieval_backend` here, and the memory
//! side's own module), so no `use` ever names a `retrieval` / `memory` module.
//! The rule lives in `jiuwen-core-openjiuwen-core-structure-rules.md` §3 (the
//! "外部子系统" note) and §8; the 2026-10-03 decision chose this over porting
//! the subsystems or stubbing them behind a feature flag.
//!
//! The seam is upstream's own: `test_knowledge_retrieval_comp.py` patches
//! `create_vector_store` / `OpenAIEmbedding` / `SimpleKnowledgeBase` /
//! `retrieve_multi_kb_with_source` out, and `test_workflow_with_memory.py`
//! passes a `MockMemory(LongTermMemory)`. The injection is the same shape as
//! `tool_comp`'s explicit `Tool` injection and the
//! [`crate::global_model_registry`] / [`crate::global_tool_registry`] ports.

pub mod knowledge_retrieval_comp;
pub mod long_term_memory;
pub mod memory_retrieval_comp;
pub mod memory_write_comp;
pub mod retrieval_backend;

#[cfg(test)]
pub(crate) mod testing;
