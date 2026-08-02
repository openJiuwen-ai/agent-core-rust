//! Pending-input request snapshots for MCP async tasks. Mirrors Java
//! `com.openjiuwen.core.duplexagent.async.input`.

pub mod mcp_input_resp_json_util;
pub mod mcp_pending_input_registry;
pub mod mcp_pending_input_snapshot;

pub use mcp_pending_input_registry::{McpPendingInputRegistry, PendingMcpInput};
pub use mcp_pending_input_snapshot::McpPendingInputSnapshot;
