//! Pending-input request snapshots for MCP async tasks. Mirrors Java
//! `com.openjiuwen.core.duplexagent.async.input`.

pub mod mcp_input_resp_completion;
#[cfg(feature = "tools-mcp")]
pub mod mcp_input_resp_json_util;
#[cfg(feature = "tools-mcp")]
pub mod mcp_pending_input_registry;
#[cfg(feature = "tools-mcp")]
pub mod mcp_pending_input_resume_guard;
pub mod mcp_pending_input_snapshot;

pub use mcp_input_resp_completion::McpInputRespCompletion;
#[cfg(feature = "tools-mcp")]
pub use mcp_pending_input_registry::{McpPendingInputRegistry, PendingMcpInput};
pub use mcp_pending_input_snapshot::McpPendingInputSnapshot;
