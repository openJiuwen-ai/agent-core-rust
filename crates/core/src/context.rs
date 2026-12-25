//! Public context facade — the curated entry point for the context engine.
//!
//! Layout (Rust 2018 style, no `mod.rs`, matching `store` / `models` /
//! `memory` / `tools`): this file *is* the module file for `crate::context`,
//! and `context/` holds the tree it declares. Submodules are `pub(crate)` —
//! crate-wide, so the deep `crate::context::…` paths used across the crate
//! keep working — and the `pub use` block below is the entire external
//! surface.
//!
//! Renamed 2026-10-08: `context_engine/` → `context/`, `engine.rs` →
//! `context_engine.rs`, `context.rs` → `model_context.rs`; the old
//! `context_engine/mod.rs` merged into this file. Tests that only exercised
//! engine-internal helpers already live in the crate (`#[cfg(test)] mod
//! migrate_tests` on each source file); what remains here is what external
//! consumers actually use.

// 子模块一律 crate 内可见：外部只走下面的摊平门面，crate 内部
// `crate::context::xxx::` 深路径不受影响。
#[path = "foundation/context/concurrent_context_engine.rs"]
pub(crate) mod concurrent_context_engine;
pub(crate) mod context_engine;
pub(crate) mod context_engine_config;
pub(crate) mod context_message_buffer;
pub(crate) mod context_utils;
pub(crate) mod model_context;
pub(crate) mod processor;
pub(crate) mod schema;
pub(crate) mod session_history_loader;
pub(crate) mod session_locked_model_context;
pub(crate) mod session_memory;
pub(crate) mod session_shared_buffer_lock;
pub(crate) mod token;

// —— 公开门面：context 对外只暴露下列条目 ——

pub use context_engine::{
    create_processor, has_processor, register_processor, ContextEngine, ProcessorFactory,
};
pub use context_engine_config::ContextEngineConfig;
pub use model_context::ModelContext;
pub use processor::base::{
    offload_messages, ContextProcessor, OffloadType, ProcessResult, ProcessorContext,
};
pub use schema::{ContextStats, ContextWindow, ProcessorSpec};
// ProcessorContext::as_offload_capable / ModelContext(StatefulContext impl) 的
// 签名闭合所需。
pub use schema::{OffloadCapableContext, StatefulContext};
pub use session_history_loader::SessionHistoryLoader;
/// Contract for caller-supplied model token counters.
pub use token::TokenCounter;
