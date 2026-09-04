//! Optional MCP client extension for step-wise task RPC.
//!
//! Mirrors Java `McpTaskClientCapabilities`.

use async_trait::async_trait;

use crate::common::exception::BaseError;

use super::mcp_task_state::McpTaskState;

/// Optional MCP client extension for step-wise task RPC - mirrors Java
/// `McpTaskClientCapabilities`.
///
/// Implemented by task-capable clients (e.g. a rust wrapper over
/// [`crate::foundation::tool::mcp::McpClient`] that drives task RPC via
/// `send_custom_request`). Upstream `McpClient` does not declare these
/// methods; the duplex extension layer consumes this trait instead of
/// modifying the core client.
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
