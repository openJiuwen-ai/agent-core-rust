//! Resolves progress `U*` formatters from a host agent or
//! [`ProgressQueryFormatterSource`].
//!
//! Mirrors Java `ProgressQueryFormatterResolver` (1:1 file mirror). Java walks
//! `agent instanceof ProgressQueryFormatterSource` then reflectively
//! `getRuntimeConfig()`; rust callers downcast to the trait up front and pass
//! the resolved `Option<&dyn …>` — the reflection collapses into the
//! `DuplexHostAgent` accessors (see `base::duplex_host_agent`).

use crate::duplexagent::async_tasks::api::mcp_async_task_progress_query_formatter::DefaultMcpAsyncTaskProgressQueryFormatter;
use crate::duplexagent::async_tasks::api::mcp_async_task_progress_query_formatter::McpAsyncTaskProgressQueryFormatter;
use crate::duplexagent::schema::remote_delegation_progress_query_formatter::{
    DefaultRemoteDelegationProgressQueryFormatter, RemoteDelegationProgressQueryFormatter,
};

use super::progress_query_formatter_source::ProgressQueryFormatterSource;

/// Resolve a remote-delegation progress formatter from a source, falling back
/// to the default — mirrors Java `ProgressQueryFormatterResolver.resolveRemote`.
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
