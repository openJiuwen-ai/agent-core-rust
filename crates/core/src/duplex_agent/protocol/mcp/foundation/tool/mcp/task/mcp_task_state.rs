//! McpTaskState - snapshot of an MCP task returned by `tasks/get` or task creation.
//!
//! Mirrors Java `record McpTaskState`. Field names follow the MCP Tasks
//! extension specification (`io.modelcontextprotocol/tasks`); legacy server
//! payloads without the `Ms` suffix are tolerated by
//! [`super::mcp_task_json_rpc::McpTaskJsonRpc`].
//! File name mirrors Java `McpTaskState.java` (snake_case).

use serde::{Deserialize, Serialize};

use super::{mcp_task_status::McpTaskStatus, mcp_task_status_messages::McpTaskStatusMessages};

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
    pub const DEFAULT_POLL_INTERVAL_MS: u64 = 1000;

    /// Synthesize progress only when the caller already knows the outstanding task.
    pub fn still_working(task_id: &str) -> Result<Self, String> {
        if task_id.trim().is_empty() {
            return Err("taskId is required".into());
        }
        Ok(still_working(task_id))
    }

    /// 将全局排队提示设置为 QUEUED，保留其他进度提示。
    pub fn configure_queued_status_messages() {
        McpTaskStatusMessages::configure(Some(McpTaskStatusMessages::DEFAULT_QUEUED), None, None);
    }

    /// 创建任务状态。轮询间隔为 0 时默认使用 1000 毫秒，空的输入请求转换为空对象。
    ///
    /// # Panics
    ///
    /// 当 `task_id` 为空或仅含空白时触发。RPC 解码会在调用前检查该字段。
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
            Self::DEFAULT_POLL_INTERVAL_MS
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

// 保留公开入口的 Result 语义，校验后按任务状态约定构造快照。
fn still_working(task_id: &str) -> McpTaskState {
    McpTaskState::new(
        task_id.into(),
        McpTaskStatus::Working,
        Some(McpTaskStatusMessages::active_running_message()),
        McpTaskState::DEFAULT_POLL_INTERVAL_MS,
        None,
        serde_json::json!({}),
        None,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn still_working_inherits_the_active_message_without_terminal_data() {
        let task = McpTaskState::still_working(" t1 ").unwrap();
        assert_eq!(task.task_id, " t1 ");
        assert_eq!(task.status, McpTaskStatus::Working);
        assert_eq!(
            task.status_message,
            Some(McpTaskStatusMessages::active_running_message())
        );
        assert_eq!(task.poll_interval_ms, 1000);
        assert!(
            task.pending_user_choice.is_none()
                && task.final_result.is_none()
                && task.ttl_ms.is_none()
        );
        assert!(McpTaskState::still_working("  ").is_err());
    }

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
