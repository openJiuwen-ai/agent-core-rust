//! MCP Tasks extension - step-wise task RPC (`tasks/get`, `tasks/update`,
//! `tasks/result`, task-augmented `tools/call`) built on top of
//! [`super::McpClient::send_custom_request`].
//!
//! Mirrors Java `com.openjiuwen.core.foundation.tool.mcp.task`. The core does
//! NOT interpret task semantics; the caller builds the JSON-RPC params payload
//! per the MCP spec and parses the returned JSON itself.

pub mod elicit;
pub mod json_rpc;
pub mod mcp_task_client;
pub mod mcp_task_client_capabilities;
pub mod mcp_task_status_messages;
pub mod mcp_task_tool_card;
pub mod mcp_task_tool_cards;
pub mod metadata;
pub mod rpc_steps;
pub mod state;
pub mod status;
pub mod support_mode;

pub use elicit::{ElicitAction, ElicitFormRequest, ElicitResult};
pub use json_rpc::InputRequestEntry;
pub use mcp_task_client::McpTaskClient;
pub use mcp_task_client_capabilities::McpTaskClientCapabilities;
pub use mcp_task_status_messages::McpTaskStatusMessages;
pub use mcp_task_tool_card::McpTaskToolCard;
pub use mcp_task_tool_cards::{register_task_support, upgrade};
pub use state::McpTaskState;
pub use status::McpTaskStatus;
pub use support_mode::McpTaskSupportMode;

/// Default task TTL (10 min) - mirrors Java `McpTaskRpcSteps.DEFAULT_TASK_TTL_MS`.
pub const DEFAULT_TASK_TTL_MS: u64 = 600_000;
