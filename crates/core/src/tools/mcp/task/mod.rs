//! MCP Tasks extension - step-wise task RPC (`tasks/get`, `tasks/update`,
//! `tasks/result`, task-augmented `tools/call`) built on top of
//! [`super::McpClient::send_custom_request`].
//!
//! Mirrors Java `com.openjiuwen.core.foundation.tool.mcp.task`. The core does
//! NOT interpret task semantics; the caller builds the JSON-RPC params payload
//! per the MCP spec and parses the returned JSON itself.

pub mod mcp_elicit_support;
pub mod mcp_task_json_rpc;
pub mod mcp_task_client;
pub mod mcp_task_client_capabilities;
pub mod mcp_task_metadata;
pub mod mcp_task_state;
pub mod mcp_task_status;
pub mod mcp_task_support_mode;
pub mod mcp_task_status_messages;
pub mod mcp_task_tool_card;
pub mod mcp_task_tool_cards;
pub mod mcp_sdk_rpc_support;
pub mod mcp_task_rpc_steps;

pub use mcp_elicit_support::{ElicitAction, ElicitFormRequest, ElicitResult};
pub use mcp_task_json_rpc::InputRequestEntry;
pub use mcp_task_client::McpTaskClient;
pub use mcp_task_client_capabilities::McpTaskClientCapabilities;
pub use mcp_task_state::McpTaskState;
pub use mcp_task_status::McpTaskStatus;
pub use mcp_task_support_mode::McpTaskSupportMode;
pub use mcp_task_status_messages::McpTaskStatusMessages;
pub use mcp_task_tool_card::McpTaskToolCard;
pub use mcp_task_tool_cards::{register_task_support, upgrade};

/// Default task TTL (10 min) - mirrors Java `McpTaskRpcSteps.DEFAULT_TASK_TTL_MS`.
pub const DEFAULT_TASK_TTL_MS: u64 = 600_000;
