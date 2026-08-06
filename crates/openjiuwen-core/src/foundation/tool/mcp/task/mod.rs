//! MCP Tasks extension - step-wise task RPC (`tasks/get`, `tasks/update`,
//! `tasks/result`, task-augmented `tools/call`) built on top of
//! [`super::McpClient::send_custom_request`].
//!
//! Mirrors Java `com.openjiuwen.core.foundation.tool.mcp.task`. The core does
//! NOT interpret task semantics; the caller builds the JSON-RPC params payload
//! per the MCP spec and parses the returned JSON itself.

pub mod status;
pub mod support_mode;
pub mod state;
pub mod mcp_task_status_messages;
pub mod metadata;
pub mod mcp_task_tool_card;
pub mod elicit;
pub mod json_rpc;
pub mod rpc_steps;
pub mod mcp_task_client;

pub use status::McpTaskStatus;
pub use state::McpTaskState;
pub use support_mode::McpTaskSupportMode;
pub use mcp_task_status_messages::McpTaskStatusMessages;
pub use mcp_task_tool_card::McpTaskToolCard;
pub use elicit::{ElicitAction, ElicitFormRequest, ElicitResult};
pub use json_rpc::InputRequestEntry;
pub use mcp_task_client::McpTaskClient;

use async_trait::async_trait;

use crate::common::exception::BaseError;

/// Default task TTL (10 min) - mirrors Java `McpTaskRpcSteps.DEFAULT_TASK_TTL_MS`.
pub const DEFAULT_TASK_TTL_MS: u64 = 600_000;

/// Optional MCP client extension for step-wise task RPC - mirrors Java
/// `McpTaskClientCapabilities`.
///
/// Implemented by task-capable clients (e.g. a rust wrapper over
/// [`super::McpClient`] that drives task RPC via `send_custom_request`).
/// Upstream [`super::McpClient`] does not declare these methods; the duplex
/// extension layer consumes this trait instead of modifying the core client.
#[async_trait]
pub trait McpTaskClientCapabilities: Send + Sync {
    /// Call a tool with optional request `_meta`.
    async fn call_tool_with_meta(
        &self,
        tool_name: &str,
        arguments: &serde_json::Value,
        meta: Option<&serde_json::Value>,
        timeout: f32,
    ) -> Result<serde_json::Value, BaseError>;

    /// Create a task (task-augmented `tools/call`) and return the initial
    /// state.
    async fn create_task(
        &self,
        tool_name: &str,
        arguments: &serde_json::Value,
        meta: Option<&serde_json::Value>,
        timeout: f32,
    ) -> Result<McpTaskState, BaseError>;

    /// Fetch the current state of a task (`tasks/get`).
    async fn get_task(&self, task_id: &str) -> Result<McpTaskState, BaseError>;

    /// Submit a task result / elicitation response (`tasks/update`) and return
    /// the updated state.
    async fn submit_task_result(
        &self,
        task_id: &str,
        response_payload: &serde_json::Value,
    ) -> Result<McpTaskState, BaseError>;

    /// Fetch the final `CallToolResult` for a completed task (`tasks/result`).
    ///
    /// Returns the raw `tasks/result` response JSON; the caller extracts text
    /// content (mirrors Java `fetchFinalResult` returning `CallToolResult`).
    async fn fetch_final_result(&self, task_id: &str) -> Result<serde_json::Value, BaseError>;
}
