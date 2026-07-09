//! Offloader processors — relocate completed/large messages to a buffer.
//!
//! Rust port of agent-core-java's `com.openjiuwen.core.context.processor.offloader`.
//! Currently ports `MessageOffloader` (base) + `ToolResultBudgetProcessor`.
//! `MessageSummaryOffloader` (which invokes an LLM for summarization) needs the
//! BaseModelClient (step 2) and is stubbed behind a summarizer trait.

pub mod message_offloader;
pub mod tool_result_budget;

pub use message_offloader::{MessageOffloader, MessageOffloaderConfig};
pub use tool_result_budget::{ToolResultBudgetProcessor, ToolResultBudgetProcessorConfig};
