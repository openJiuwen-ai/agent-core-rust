//! The `memory` subsystem — the Rust port of `openjiuwen.core.memory`.
//!
//! # Layering
//!
//! Layer 2, alongside `session` and `context_engine`:
//!
//! ```text
//! {session, context_engine, memory} -> {tools, models, store} -> common
//! ```
//!
//! `memory` may name `{common, tools, models, store, graph}` and nothing above
//! it — `jiuwen-core-openjiuwen-core-structure-rules.md` §1/§4, assertions
//! 10/11. The port's plan is `jiuwen-core-memory-rust化-方案与计划.md`; the
//! `§`/`Y`/`D` references below point into it.
//!
//! # Three parallel engines
//!
//! Upstream holds three mutually independent memory implementations (§4.2 —
//! the whole package has one real cross-engine import, `lite -> long_term`'s
//! conflict checker):
//!
//! | engine | module | consumer |
//! |---|---|---|
//! | long-term memory | `long_term` | the workflow write / retrieval components |
//! | knowledge-graph memory | `graph` | nothing in this crate |
//! | file-based coding memory | `lite` | the harness, through the injected view |
//!
//! Each engine body is a submodule of the engine it belongs to; the three land
//! with their own commits (see *Status* below) and share only [`storage`] and
//! [`long_term_memory_contract`].
//!
//! They are independent at runtime too: nothing wires the three together. The
//! layer-2 rules therefore apply to `crate::memory` as a whole, while a
//! dependency between the three is an ordinary submodule edge (§4.2 ④).
//!
//! # Injected faces
//!
//! Upstream reaches seven ABCs under `foundation.store` / `retrieval.embedding`,
//! plus the runner's memory-event callback and the harness workspace. None of
//! those is ported (§1.4), so each becomes a mirrored data model plus an
//! injected `trait` under [`storage`] (§3.2) — the same treatment
//! `workflow/components/resource/retrieval_backend.rs` gives `retrieval`.
//!
//! # Shared contract
//!
//! [`long_term_memory_contract`] is the surface the two workflow resource
//! components consume — the mirrors of the upstream `LongTermMemory`,
//! `MemInfo` / `MemResult`, `MemoryType` and `AgentMemoryConfig`, plus the
//! injected trait the engine implements. It was defined under `workflow` while
//! the engine was unported and moved down here in Y02 (plan §6.1, decision D5);
//! `workflow/components/resource/long_term_memory.rs` is a re-export of it.
//!
//! # Status
//!
//! Y01 landed the facade skeleton and the injected faces; Y02 moved the
//! `LongTermMemory` contract down from `workflow`; Y03 added the layering gate;
//! Y04 started the long-term engine with its config types; Y05 added its codec
//! and `common/` helpers; Y06 its `manage/mem_model` vocabulary; Y07 its
//! embedded prompt templates. The three engines then landed across Y04–Y21, and
//! Y22–Y24 added the "X 适配层": the [`dreaming`] scheduler and [`external`]'s
//! two providers.

pub mod dreaming;
pub mod errors;
pub mod external;
pub mod graph;
pub mod lite;
pub mod long_term;
pub mod long_term_memory_contract;
pub mod memory_events;
pub mod storage;
