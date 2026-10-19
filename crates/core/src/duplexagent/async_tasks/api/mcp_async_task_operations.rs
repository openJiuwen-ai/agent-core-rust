//! Layer B lifecycle operations for async MCP tasks.
//!
//! Mirrors Java `McpAsyncTaskOperations` (1:1 file mirror, in the `async.api`
//! package). Like Java, this is a thin static facade that forwards to the
//! runner's live context store
//! (`McpAsyncTaskContext` ↔
//! [`crate::duplexagent::async_tasks::runner::mcp_async_task_context`]) so
//! callers outside the runner package do not reach into the live registry.

use crate::duplexagent::async_tasks::runner::mcp_async_task_context::McpAsyncTaskContext;

/// Cancels a live async MCP task by its server task id.
///
/// Mirrors Java `McpAsyncTaskOperations.cancelTask` →
/// `McpAsyncTaskContext.cancelByTaskId`.
///
/// @return `true` when a live context was found and cancelled
pub async fn cancel_task(mcp_task_id: &str) -> bool {
    McpAsyncTaskContext::cancel_by_task_id(Some(mcp_task_id)).await
}

/// Refreshes the delegation A2A task id on a live async MCP runner context.
///
/// Mirrors Java `McpAsyncTaskOperations.refreshDelegationA2aTaskId`:
/// `findLiveContext(mcpTaskId)` then
/// `liveContext.refreshDelegationA2aTaskId(a2aTaskId)`. No-op when no live
/// context is registered under `mcp_task_id`.
pub async fn refresh_delegation_a2a_task_id(mcp_task_id: &str, a2a_task_id: &str) {
    if let Some(live_context) = McpAsyncTaskContext::find_live_context(Some(mcp_task_id)) {
        live_context
            .refresh_delegation_a2a_task_id(Some(a2a_task_id.to_string()))
            .await;
    }
}
