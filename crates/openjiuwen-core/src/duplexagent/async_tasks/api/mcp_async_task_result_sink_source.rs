//! Ability-manager surface that can expose the async MCP/result sink used by
//! delegation/react. Mirrors Java `McpAsyncTaskResultSinkSource`.

use super::McpAsyncTaskResultSink;
use std::sync::Arc;

/// Implemented by an ability manager (or equivalent owner) to expose the
/// async MCP/result sink. Java returns the raw interface; Rust returns an
/// `Arc<dyn McpAsyncTaskResultSink>` so callers can share/clone it across
/// async tasks.
pub trait McpAsyncTaskResultSinkSource {
    fn get_mcp_async_task_result_sink(&self) -> Option<Arc<dyn McpAsyncTaskResultSink>>;
}
