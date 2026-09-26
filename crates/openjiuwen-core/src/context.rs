//! Public context facade — the curated entry point for `context_engine`.
//!
//! `context_engine` itself is crate-private (`mod context_engine;` in lib.rs);
//! everything below is the entire external surface. Tests that only exercised
//! engine-internal helpers moved into the crate (`#[cfg(test)] mod
//! migrate_tests` on each source file); what remains here is what external
//! consumers actually use.

pub use crate::context_engine::context_engine_config::ContextEngineConfig;
pub use crate::context_engine::context::ModelContext;
pub use crate::context_engine::engine::{
    ContextEngine, ProcessorFactory, has_processor, register_processor,
};
pub use crate::context_engine::processor::base::{
    ContextProcessor, ProcessResult, ProcessorContext,
};
pub use crate::context_engine::schema::{ContextStats, ContextWindow, ProcessorSpec};
// ProcessorContext::as_offload_capable / ModelContext(StatefulContext impl) 的
// 签名闭合所需。
pub use crate::context_engine::schema::{OffloadCapableContext, StatefulContext};
pub use crate::context_engine::session_history_loader::SessionHistoryLoader;
