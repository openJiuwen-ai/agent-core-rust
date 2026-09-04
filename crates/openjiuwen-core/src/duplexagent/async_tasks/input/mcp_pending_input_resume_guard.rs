//! Clears stale `McpPendingInputRegistry` rows after async MCP task failure and
//! validates that a resume target is still alive before accepting `input_resp`.
//! Mirrors Java `McpPendingInputResumeGuard`.

use crate::duplexagent::async_tasks::api::mcp_async_task_contracts::McpAsyncTaskContracts;
use crate::duplexagent::async_tasks::input::mcp_pending_input_registry::McpPendingInputRegistry;
use crate::duplexagent::async_tasks::progress::mcp_async_task_poll_failures;
use crate::duplexagent::async_tasks::runner::mcp_async_task_context::McpAsyncTaskContext;
use crate::foundation::tool::mcp::task::{McpTaskClientCapabilities, McpTaskStatus};

/// Drop any open `input_resp` waiters for the given async task context.
pub async fn discard_pending_input(ctx: &McpAsyncTaskContext) {
    let registry = McpPendingInputRegistry::instance();
    if let Some(task_id) = ctx.task_id().await {
        if !task_id.trim().is_empty() {
            registry.discard_by_mcp_task_id(&task_id);
        }
    }
    registry.remove(ctx.pending_input_correlation_id().await.as_deref());
}

/// Returns user-facing rejection reason when resume must not proceed.
pub async fn validate_resume_target(
    client: Option<&dyn McpTaskClientCapabilities>,
    mcp_task_id: &str,
) -> Option<String> {
    if mcp_task_id.trim().is_empty() {
        return Some("缺少 MCP 任务 ID".to_string());
    }
    let Some(client) = client else {
        return Some(McpAsyncTaskContracts::CONNECTION_LOST_MESSAGE.to_string());
    };
    match client.get_task(mcp_task_id).await {
        Ok(state) => {
            if state.status.is_terminal() {
                return Some(McpAsyncTaskContracts::TASK_UNAVAILABLE_MESSAGE.to_string());
            }
            if state.status != McpTaskStatus::InputRequired {
                return Some(McpAsyncTaskContracts::TASK_UNAVAILABLE_MESSAGE.to_string());
            }
            None
        }
        Err(error) => {
            McpPendingInputRegistry::instance().discard_by_mcp_task_id(mcp_task_id);
            Some(mcp_async_task_poll_failures::resolve_message(Some(&error)))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::exception::{build_error, StatusCode};
    use crate::foundation::tool::mcp::task::mcp_task_state::McpTaskState;
    use async_trait::async_trait;

    struct StubClient {
        status: McpTaskStatus,
        fail: bool,
    }

    #[async_trait]
    impl McpTaskClientCapabilities for StubClient {
        async fn call_tool_with_meta(
            &self,
            _tool_name: &str,
            _arguments: &serde_json::Value,
            _meta: Option<&serde_json::Value>,
            _timeout: f32,
        ) -> Result<serde_json::Value, crate::common::exception::BaseError> {
            Err(build_error(StatusCode::Error, "unused"))
        }

        async fn create_task(
            &self,
            _tool_name: &str,
            _arguments: &serde_json::Value,
            _meta: Option<&serde_json::Value>,
            _timeout: f32,
        ) -> Result<McpTaskState, crate::common::exception::BaseError> {
            Err(build_error(StatusCode::Error, "unused"))
        }

        async fn get_task(
            &self,
            _task_id: &str,
        ) -> Result<McpTaskState, crate::common::exception::BaseError> {
            if self.fail {
                return Err(build_error(StatusCode::Error, "connection reset"));
            }
            Ok(McpTaskState::new(
                "t1".into(),
                self.status,
                None,
                0,
                None,
                serde_json::json!({}),
                None,
            ))
        }

        async fn submit_task_result(
            &self,
            _task_id: &str,
            _response_payload: &serde_json::Value,
        ) -> Result<McpTaskState, crate::common::exception::BaseError> {
            Err(build_error(StatusCode::Error, "unused"))
        }

        async fn fetch_final_result(
            &self,
            _task_id: &str,
        ) -> Result<serde_json::Value, crate::common::exception::BaseError> {
            Err(build_error(StatusCode::Error, "unused"))
        }
    }

    #[tokio::test]
    async fn validate_resume_target_rejects_missing_client() {
        let reason = validate_resume_target(None, "t1").await;
        assert_eq!(
            reason.as_deref(),
            Some(McpAsyncTaskContracts::CONNECTION_LOST_MESSAGE)
        );
    }

    #[tokio::test]
    async fn validate_resume_target_accepts_input_required() {
        let client = StubClient {
            status: McpTaskStatus::InputRequired,
            fail: false,
        };
        assert!(validate_resume_target(Some(&client), "t1").await.is_none());
    }

    #[tokio::test]
    async fn validate_resume_target_rejects_terminal() {
        let client = StubClient {
            status: McpTaskStatus::Completed,
            fail: false,
        };
        let reason = validate_resume_target(Some(&client), "t1").await;
        assert_eq!(
            reason.as_deref(),
            Some(McpAsyncTaskContracts::TASK_UNAVAILABLE_MESSAGE)
        );
    }
}
