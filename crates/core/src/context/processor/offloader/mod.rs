//! Offloader processors - relocate completed/large messages to a buffer.
//!
//! Rust port of agent-core-java's `com.openjiuwen.core.context.processor.offloader`.
//! Ports `MessageOffloader` (base), `ToolResultBudgetProcessor`, and
//! `MessageSummaryOffloader` (which invokes an LLM to summarize the offloaded
//! range, composing the base `MessageOffloader`).

pub mod message_offloader;
pub mod message_summary;
pub mod tool_result_budget;

pub use message_offloader::{MessageOffloader, MessageOffloaderConfig};
pub use message_summary::{MessageSummaryOffloader, MessageSummaryOffloaderConfig};
pub use tool_result_budget::{ToolResultBudgetProcessor, ToolResultBudgetProcessorConfig};
