//! Validate an MCP client's step-wise task capabilities.
//!
//! Mirrors Java `com.openjiuwen.core.duplexagent.async.client.AsyncMcpClients`.
//! Java reflects on `McpTool`'s private `mcpClient` field and casts the result
//! to `McpTaskClientCapabilities` (`instanceof` + throw); Rust holds the
//! client behind an `Arc<dyn McpClient>` and there is **no cross-trait
//! downcast** between `McpClient` and `McpTaskClientCapabilities` (independent
//! trait objects, neither `Any`-downcastable to the other).
//!
//! The faithful mapping is therefore: the duplex extension's task client
//! wrapper implements *both* traits on one underlying type, and the
//! `AsyncMcpTool` constructor receives both trait views of that same client
//! (the `&Arc<dyn McpClient>` view plus the `&Arc<dyn McpTaskClientCapabilities>`
//! view). Java's `AsyncMcpClients.requireCapabilities(mcpClient)` collapses to
//! "the caller already proved the client is task-capable by handing us the
//! second trait view"; the guard helper itself lives with the data view in
//! [`crate::tools::mcp::mcp_task_tool_handle`] (2026-09-30 §5.3) — this module
//! re-exports it at the original path.

pub use crate::tools::mcp::mcp_task_tool_handle::require_capabilities;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::exception::BaseError;
    use crate::tools::mcp::task::{McpTaskClientCapabilities, McpTaskState, McpTaskStatus};
    use async_trait::async_trait;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    /// A trivial task-capable client used only to exercise the presence guard.
    struct StubTaskClient {
        name: String,
    }

    #[async_trait]
    impl McpTaskClientCapabilities for StubTaskClient {
        async fn call_tool_with_meta(
            &self,
            _tool_name: &str,
            _arguments: &serde_json::Value,
            _meta: Option<&serde_json::Value>,
            _timeout: f32,
        ) -> Result<serde_json::Value, BaseError> {
            Ok(serde_json::json!({}))
        }
        async fn create_task(
            &self,
            _tool_name: &str,
            _arguments: &serde_json::Value,
            _meta: Option<&serde_json::Value>,
            _timeout: f32,
        ) -> Result<McpTaskState, BaseError> {
            Ok(McpTaskState::new(
                "t1".into(),
                McpTaskStatus::Completed,
                None,
                0,
                None,
                serde_json::Value::Null,
                Some(serde_json::json!({})),
            ))
        }
        async fn get_task(&self, _task_id: &str) -> Result<McpTaskState, BaseError> {
            Ok(McpTaskState::new(
                "t1".into(),
                McpTaskStatus::Completed,
                None,
                0,
                None,
                serde_json::Value::Null,
                None,
            ))
        }
        async fn submit_task_result(
            &self,
            _task_id: &str,
            _response_payload: &serde_json::Value,
        ) -> Result<McpTaskState, BaseError> {
            Ok(McpTaskState::new(
                "t1".into(),
                McpTaskStatus::Completed,
                None,
                0,
                None,
                serde_json::Value::Null,
                None,
            ))
        }
        async fn fetch_final_result(&self, _task_id: &str) -> Result<serde_json::Value, BaseError> {
            Ok(serde_json::json!({}))
        }
    }

    static CALLS: AtomicUsize = AtomicUsize::new(0);
    fn next_call() -> usize {
        CALLS.fetch_add(1, Ordering::Relaxed)
    }

    #[test]
    fn require_capabilities_present_returns_client() {
        let _ = next_call();
        let client: Arc<dyn McpTaskClientCapabilities> = Arc::new(StubTaskClient {
            name: "stub".into(),
        });
        let resolved = require_capabilities(Some(&client), "stub").unwrap();
        assert_eq!(
            Arc::strong_count(&resolved),
            2,
            "resolved shares the same allocation"
        );
    }

    #[test]
    fn require_capabilities_absent_builds_error() {
        let _ = next_call();
        // `Arc<dyn McpTaskClientCapabilities>` is not `Debug`, so match on
        // the `Err` arm directly rather than `unwrap_err()` (which requires
        // the `Ok` arm to be `Debug`).
        let result = require_capabilities(None, "non-task-client");
        let msg = match result {
            Err(e) => e.to_string(),
            Ok(_) => panic!("expected an error for a non-task client"),
        };
        assert!(msg.contains("McpTaskClientCapabilities"), "msg={}", msg);
    }
}
