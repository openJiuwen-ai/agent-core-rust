//! Compressor processors — clear stale tool results per tool.
//!
//! Rust port of agent-core-java's `com.openjiuwen.core.context.processor.compressor`.
//! Currently ports `MicroCompactProcessor` (the simplest). The larger compressors
//! (CurrentRound/Dialogue/RoundLevel/MicroCompact already here/FullCompact) are
//! ported incrementally; they share the `ContextProcessor` trait from [`base`].

pub mod micro_compact;

pub use micro_compact::{MicroCompactProcessor, MicroCompactProcessorConfig};
