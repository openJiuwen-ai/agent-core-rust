//! Narrow SPI so progress publishers can resolve U* formatters without
//! depending on `react::ReactRuntimeConfig`. Mirrors Java
//! `ProgressQueryFormatterSource` / `ProgressQueryFormatterResolver`.

use crate::duplexagent::async_tasks::api::mcp_async_task_progress_payload::McpAsyncTaskProgressQueryFormatter;
use crate::duplexagent::schema::remote_delegation_progress::RemoteDelegationProgressQueryFormatter;

/// Source of progress U* formatters — implemented by `ReactRuntimeConfig`
/// (mirrors Java `ProgressQueryFormatterSource`).
pub trait ProgressQueryFormatterSource {
    fn remote_delegation_progress_query_formatter(
        &self,
    ) -> &dyn RemoteDelegationProgressQueryFormatter;
    fn mcp_async_task_progress_query_formatter(&self) -> &dyn McpAsyncTaskProgressQueryFormatter;
}

/// Resolve a progress formatter from a source, falling back to the default —
/// mirrors Java `ProgressQueryFormatterResolver.resolveRemote/resolveMcp`.
pub fn resolve_remote_formatter(
    source: Option<&dyn ProgressQueryFormatterSource>,
) -> &dyn RemoteDelegationProgressQueryFormatter {
    source
        .map(|s| s.remote_delegation_progress_query_formatter())
        .unwrap_or(&DefaultRemoteDelegationProgressQueryFormatter)
}

/// Resolve the MCP progress formatter from a source, falling back to default —
/// mirrors Java `ProgressQueryFormatterResolver.resolveMcp`.
pub fn resolve_mcp_formatter(
    source: Option<&dyn ProgressQueryFormatterSource>,
) -> &dyn McpAsyncTaskProgressQueryFormatter {
    source
        .map(|s| s.mcp_async_task_progress_query_formatter())
        .unwrap_or(&DefaultMcpAsyncTaskProgressQueryFormatter)
}

use crate::duplexagent::async_tasks::api::mcp_async_task_progress_payload::DefaultMcpAsyncTaskProgressQueryFormatter;
use crate::duplexagent::schema::remote_delegation_progress::DefaultRemoteDelegationProgressQueryFormatter;
