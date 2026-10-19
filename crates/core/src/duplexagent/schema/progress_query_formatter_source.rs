//! Narrow SPI so progress publishers can resolve U* formatters without
//! depending on `react::ReactRuntimeConfig`.
//!
//! Mirrors Java `ProgressQueryFormatterSource` (1:1 file mirror). The
//! resolution helpers that consumed this SPI live in the sibling
//! [`super::progress_query_formatter_resolver`] (Java
//! `ProgressQueryFormatterResolver`).

use crate::duplexagent::async_tasks::api::mcp_async_task_progress_query_formatter::McpAsyncTaskProgressQueryFormatter;
use crate::duplexagent::schema::remote_delegation_progress_query_formatter::RemoteDelegationProgressQueryFormatter;

/// Source of progress U* formatters — implemented by `ReactRuntimeConfig`
/// (mirrors Java `ProgressQueryFormatterSource`).
pub trait ProgressQueryFormatterSource {
    fn remote_delegation_progress_query_formatter(
        &self,
    ) -> &dyn RemoteDelegationProgressQueryFormatter;
    fn mcp_async_task_progress_query_formatter(&self) -> &dyn McpAsyncTaskProgressQueryFormatter;
}
