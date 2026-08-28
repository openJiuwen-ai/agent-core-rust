//! Extension MCP tool card carrying `execution.taskSupport`.
//!
//! Mirrors Java `McpTaskToolCard` (extends `McpToolCard`).
//! Upgrade / registry live in [`super::mcp_task_tool_cards`].

use serde::{Deserialize, Serialize};

use crate::foundation::tool::mcp::McpToolCard;

/// Extension MCP tool card - mirrors Java `McpTaskToolCard extends McpToolCard`.
///
/// `#[serde(flatten)]` on `base` mirrors the Java subclass serialization: the
/// `McpToolCard` fields are inlined alongside `task_support`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpTaskToolCard {
    #[serde(flatten)]
    pub base: McpToolCard,
    /// MCP `execution.taskSupport` value: required / optional / forbidden.
    #[serde(
        rename = "task_support",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub task_support: Option<String>,
}
