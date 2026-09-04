//! McpTaskState - snapshot of an MCP task returned by `tasks/get` or task creation.
//!
//! Mirrors Java `record McpTaskState`. Field names follow the MCP Tasks
//! extension specification (`io.modelcontextprotocol/tasks`); legacy server
//! payloads without the `Ms` suffix are tolerated by
//! [`super::mcp_task_json_rpc::McpTaskJsonRpc`].
//! File name mirrors Java `McpTaskState.java` (snake_case).

use serde::{Deserialize, Serialize};

use super::mcp_task_status::McpTaskStatus;

/// MCP task snapshot - mirrors Java `record McpTaskState`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpTaskState {
    pub task_id: String,
    pub status: McpTaskStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_message: Option<String>,
    #[serde(default)]
    pub poll_interval_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ttl_ms: Option<u64>,
    #[serde(default)]
    pub input_requests: serde_json::Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub final_result: Option<serde_json::Value>,
    /// When true, completed progress should settle as `input_required`.
    /// Mirrors Java `McpTaskState.pendingUserChoice`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_user_choice: Option<bool>,
}

impl McpTaskState {
    /// Construct a task state, applying the Java compacting-constructor defaults:
    /// `poll_interval_ms == 0` -> 1000, `input_requests` null -> empty object.
    ///
    /// Callers must ensure `task_id` is non-empty (mirrors the Java record's
    /// `IllegalArgumentException` guard); [`super::mcp_task_json_rpc::McpTaskJsonRpc`]
    /// enforces this when parsing.
    pub fn new(
        task_id: String,
        status: McpTaskStatus,
        status_message: Option<String>,
        poll_interval_ms: u64,
        ttl_ms: Option<u64>,
        input_requests: serde_json::Value,
        final_result: Option<serde_json::Value>,
    ) -> Self {
        if task_id.trim().is_empty() {
            panic!("taskId is required");
        }
        let poll_interval_ms = if poll_interval_ms == 0 {
            1_000
        } else {
            poll_interval_ms
        };
        let input_requests = if input_requests.is_null() {
            serde_json::json!({})
        } else {
            input_requests
        };
        Self {
            task_id,
            status,
            status_message,
            poll_interval_ms,
            ttl_ms,
            input_requests,
            final_result,
            pending_user_choice: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_applied() {
        let s = McpTaskState::new(
            "t1".to_string(),
            McpTaskStatus::Working,
            None,
            0,
            None,
            serde_json::Value::Null,
            None,
        );
        assert_eq!(s.poll_interval_ms, 1_000);
        assert_eq!(s.input_requests, serde_json::json!({}));
    }
}
