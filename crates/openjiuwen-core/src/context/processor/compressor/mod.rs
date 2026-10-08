//! Compressor processors - clear stale tool results per tool.
//!
//! Rust port of agent-core-java's `com.openjiuwen.core.context.processor.compressor`.
//! Ports `MicroCompactProcessor`, `CurrentRoundCompressor`, `DialogueCompressor`,
//! `FullCompactProcessor` (with `FullCompactProcessorUtil`) and `RoundLevelCompressor`.
//! All share the `ContextProcessor` trait from [`base`].

pub mod current_round;
pub mod dialogue;
pub mod full_compact;
pub mod micro_compact;
pub mod round_level;

pub use current_round::{CurrentRoundCompressor, CurrentRoundCompressorConfig};
pub use dialogue::{DialogueCompressor, DialogueCompressorConfig};
pub use full_compact::{FullCompactProcessor, FullCompactProcessorConfig};
pub use micro_compact::{MicroCompactProcessor, MicroCompactProcessorConfig};
pub use round_level::{RoundLevelCompressor, RoundLevelCompressorConfig};
