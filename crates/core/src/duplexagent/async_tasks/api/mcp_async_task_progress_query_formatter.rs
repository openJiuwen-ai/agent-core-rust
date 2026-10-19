//! SPI for formatting MCP async task progress `U*` synthetic user text.
//!
//! Mirrors Java `McpAsyncTaskProgressQueryFormatter` (1:1 file mirror,
//! `@FunctionalInterface` with a `DEFAULT` lambda). Register on
//! `ReactRuntimeConfig` so the same formatter is used when building the
//! `InputEvent`. The default text matches legacy `buildSyntheticUserQuery`
//! and keeps [`McpAsyncTaskProgressPayload::SYNTHETIC_USER_QUERY_PREFIX`].

use super::mcp_async_task_progress_payload::McpAsyncTaskProgressPayload;

/// Mirrors Java `McpAsyncTaskProgressQueryFormatter` — injectable U* query
/// text for MCP async-task progress rounds. Resolved via
/// `ProgressQueryFormatterSource` (ReactRuntimeConfig implements it); the
/// default matches Java's `DEFAULT` (legacy `buildSyntheticUserQuery`).
pub trait McpAsyncTaskProgressQueryFormatter: Send + Sync {
    fn format(&self, payload: &McpAsyncTaskProgressPayload) -> String;
}

/// Default formatter — mirrors Java `McpAsyncTaskProgressQueryFormatter.DEFAULT`.
pub struct DefaultMcpAsyncTaskProgressQueryFormatter;

impl McpAsyncTaskProgressQueryFormatter for DefaultMcpAsyncTaskProgressQueryFormatter {
    fn format(&self, payload: &McpAsyncTaskProgressPayload) -> String {
        McpAsyncTaskProgressPayload::build_synthetic_user_query(Some(payload))
    }
}
