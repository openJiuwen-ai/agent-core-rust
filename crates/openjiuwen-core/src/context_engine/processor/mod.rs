//! Context processor subsystem — the plug-ins that transform the message list
//! and context window during the context-engine lifecycle.
//!
//! Rust port of agent-core-java's `com.openjiuwen.core.context.processor`.
//!
//! Architecture: `ContextProcessor` is a trait (Java's abstract class). The
//! concrete compressors/offloaders live in `compressor.rs` / `offloader.rs`.
//! Processors operate against the [`ProcessorContext`] trait — a minimal view
//! of a `ModelContext` (its messages + optional offload buffer) — so the whole
//! subsystem is unit-testable without a concrete `SessionModelContext`.

pub mod base;
pub mod compressor;
pub mod offloader;

pub use crate::context_engine::schema::ContextEvent;
pub use base::{ContextProcessor, ProcessResult, ProcessorContext};
