//! Data view of a task-capable MCP tool: the extension card, the
//! LLM/registry-facing card, and the two client trait views (base
//! [`McpClient`] + [`McpTaskClientCapabilities`]).
//!
//! Split out of `duplexagent`'s `AsyncMcpTool` (2026-09-30, §5.3): the `Tool`
//! trait's checked-downcast hook names this handle, so the trait carries no
//! upward edge, while the task orchestration that drives the handle stays in
//! `duplexagent::async_tasks::tool::async_mcp_tool` (`invoke_mcp_task_tool`).

use std::sync::Arc;

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::tools::mcp::task::{McpTaskClientCapabilities, McpTaskToolCard};
use crate::tools::mcp::McpClient;
use crate::tools::tool_card::ToolCard;

/// Require that the supplied task client is present, else build the java-style
/// `TOOL_MCP_CLIENT_NOT_SUPPORTED` error. Mirrors Java
/// `AsyncMcpClients.requireCapabilities(McpClient)`: Java `instanceof`-casts
/// the *same* client; Rust has no cross-trait downcast, so the caller supplies
/// both trait views and this is a presence check with the same error
/// classification. Sunk here from `duplexagent::async_tasks::client` (§5.3) —
/// the guard belongs to the handle constructor.
pub fn require_capabilities(
    task_client: Option<&Arc<dyn McpTaskClientCapabilities>>,
    client_name: &str,
) -> Result<Arc<dyn McpTaskClientCapabilities>, BaseError> {
    match task_client {
        Some(c) => Ok(Arc::clone(c)),
        None => Err(build_error(
            StatusCode::ToolMcpClientNotSupported,
            format!(
                "reason=MCP client does not implement McpTaskClientCapabilities: {}",
                client_name
            ),
        )),
    }
}

/// Data view of a task-capable MCP tool (the field set of Java
/// `AsyncMcpTool extends McpTool`). Task-capable tool wrappers own one and
/// expose it through `Tool::as_mcp_task_tool`.
pub struct McpTaskToolHandle {
    /// The extension tool card (carries `task_support`).
    pub card: McpTaskToolCard,
    /// LLM/registry-facing card (mirrors java `McpTool` → `ToolCard` bridge).
    pub tool_card: ToolCard,
    /// Base MCP client view (for the direct `tools/call` path via
    /// `McpTaskClientCapabilities::call_tool_with_meta`, which the task client
    /// also implements — mirrors java `taskClient.callTool`).
    pub client: Arc<dyn McpClient>,
    /// Task-capable client view (step-wise task RPC).
    pub task_client: Arc<dyn McpTaskClientCapabilities>,
}

impl McpTaskToolHandle {
    /// Mirrors Java `AsyncMcpTool(McpClient, McpTaskToolCard)` ctor: guard the
    /// task view via [`require_capabilities`] and build the tool-card bridge.
    pub fn new(
        client: Arc<dyn McpClient>,
        card: McpTaskToolCard,
        task_client: Option<Arc<dyn McpTaskClientCapabilities>>,
    ) -> Result<Self, BaseError> {
        let task_client = require_capabilities(task_client.as_ref(), card.base.name())?;
        let tool_id = if card.base.id().is_empty() {
            card.base.name().to_string()
        } else {
            card.base.id().to_string()
        };
        let mut tool_card = ToolCard::new(&tool_id, card.base.name(), card.base.description());
        tool_card.input_params = card.base.input_params.clone();
        Ok(Self {
            card,
            tool_card,
            client,
            task_client,
        })
    }

    /// The backing MCP client (mirrors java `AsyncMcpClients.resolveClient`).
    pub fn client(&self) -> &Arc<dyn McpClient> {
        &self.client
    }

    /// The task-capable client view.
    pub fn task_client(&self) -> &Arc<dyn McpTaskClientCapabilities> {
        &self.task_client
    }
}
