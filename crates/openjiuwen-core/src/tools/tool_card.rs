use async_trait::async_trait;
use serde::{Deserialize, Serialize};

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::common::schema::BaseCard;
use crate::tools::tool_info::ToolInfo;

/// Tool card — metadata for a tool (extends BaseCard).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ToolCard {
    #[serde(flatten)]
    pub base: BaseCard,
    #[serde(default)]
    pub input_params: serde_json::Value,
    #[serde(default)]
    pub properties: serde_json::Value,
}

impl ToolCard {
    pub fn new(id: &str, name: &str, description: &str) -> Self {
        Self {
            base: BaseCard::with_id(id, name, description),
            input_params: serde_json::Value::Object(serde_json::Map::new()),
            properties: serde_json::Value::Object(serde_json::Map::new()),
        }
    }

    pub fn with_params(mut self, params: serde_json::Value) -> Self {
        self.input_params = params;
        self
    }

    pub fn id(&self) -> &str {
        &self.base.id
    }
    pub fn name(&self) -> &str {
        &self.base.name
    }
    pub fn description(&self) -> &str {
        &self.base.description
    }

    pub fn tool_info(&self) -> ToolInfo {
        // Mirror java ToolCard.toolInfo(): blank-fallback name -> id, blank desc -> "".
        let name = if self.base.name.trim().is_empty() {
            self.base.id.clone()
        } else {
            self.base.name.clone()
        };
        let description = if self.base.description.trim().is_empty() {
            String::new()
        } else {
            self.base.description.clone()
        };
        ToolInfo {
            type_: "function".to_string(),
            name,
            description,
            parameters: self.input_params.clone(),
        }
    }
}

/// Session channel — the narrow, session-scoped capability view handed to a
/// tool on dispatch. Defined in the tools layer (which must not depend on
/// `session`); implemented by `session::Session`. Same "data view sinks to
/// the lower layer" convention as `as_mcp_tool` / `as_mcp_task_tool` below.
///
/// Only the two capabilities a session-aware tool may legitimately need are
/// exposed: the owning session's identity and its output stream.
#[async_trait]
pub trait ToolSessionChannel: Send + Sync {
    /// The owning session's identifier (mirrors `Session::get_session_id`).
    fn channel_session_id(&self) -> &str;
    fn channel_agent_id(&self) -> Option<&str> { None }

    /// Emit one chunk into the owning session's output stream (mirrors
    /// `Session::write_stream`).
    async fn emit_stream_chunk(
        &self,
        chunk_type: &str,
        index: u32,
        payload: serde_json::Value,
    ) -> Result<(), String>;
}

/// Tool trait — the core interface for tool execution.
///
/// Each tool has a card (identity) and two execution modes:
/// - `invoke`: batch execution, returns final result
/// - `stream`: streaming execution, yields incremental results
#[async_trait]
pub trait Tool: Send + Sync {
    fn card(&self) -> &ToolCard;

    async fn invoke(&self, inputs: serde_json::Value) -> Result<serde_json::Value, BaseError>;

    /// Invoke a tool with the active ReAct session channel when the
    /// dispatcher has one. Existing tools remain source-compatible and
    /// session agnostic. This lets host integrations implement
    /// session-scoped interactions without changing the arguments exposed
    /// to the model — and keeps the tools layer free of any `session`
    /// dependency (the channel is the narrow port defined above).
    async fn invoke_with_channel(
        &self,
        _channel: &dyn ToolSessionChannel,
        inputs: serde_json::Value,
    ) -> Result<serde_json::Value, BaseError> {
        self.invoke(inputs).await
    }

    /// Context-aware execution for coding sessions. Existing stateless tools
    /// remain compatible; workspace/process tools override this to consume the
    /// binding, cancellation, deadline and internal event sink.
    async fn invoke_with_context(
        &self,
        _context: &crate::tools::tool_exec_context::ToolExecutionContext,
        inputs: serde_json::Value,
    ) -> Result<serde_json::Value, BaseError> {
        self.invoke(inputs).await
    }

    /// Idempotent process/task termination acknowledgement for coding runtimes.
    /// Workspace/process adapters override this and await their owned work.
    async fn cancel_with_context(
        &self,
        _context: &crate::tools::tool_exec_context::ToolExecutionContext,
        _call_id: &str,
    ) -> Result<(), BaseError> {
        Err(build_error(
            StatusCode::AgentTaskNotSupport,
            "tool termination adapter is not installed",
        ))
    }

    /// Streaming execution — default implementation invokes once and yields the result.
    /// Override for tools that support incremental output.
    async fn invoke_as_stream(
        &self,
        inputs: serde_json::Value,
    ) -> Vec<Result<serde_json::Value, BaseError>> {
        vec![self.invoke(inputs).await]
    }

    /// Checked downcast to the backing `McpTool`, mirroring Java
    /// `tool instanceof McpTool`. Default `None`; `McpTool` overrides to
    /// `Some(self)`. Used by the duplex ability manager's mcp.task
    /// direct-connection chain to resolve the MCP client and build an
    /// `AsyncMcpTool` wrapper. Non-`Any` (avoids the `'static`/TypeId downcast
    /// traps) - same pattern as `SessionRef::as_agent_session_api` /
    /// `AgentRef::as_duplex_host_agent`.
    ///
    /// **随 `tools-mcp` 刀门控**（§4.3 走方案②：`Tool` 的公开形状随 feature 变，
    /// 与 §4.1 的 `Runner` 同款代价）。关刀时本方法不存在——刀外覆写点只有
    /// `mcp::McpTool`（同刀）与 `duplexagent::AsyncMcpTool`（随 `duplex_agent`，
    /// 其声明式闭包含 `tools-mcp`），调用点同在 `duplexagent`，故关刀即整条链出图。
    #[cfg(feature = "tools-mcp")]
    fn as_mcp_tool(&self) -> Option<&crate::tools::mcp::McpTool> {
        None
    }

    /// Checked downcast to the backing [`McpTaskToolHandle`] (the tools-layer
    /// data view of a task-capable MCP tool: extension card + LLM card +
    /// the two client trait views). Default `None`; `AsyncMcpTool` overrides
    /// to `Some(&self.handle)`. Used by the duplex ability manager to invoke
    /// an already task-capable tool directly with MCP kwargs — the task
    /// orchestration itself lives in
    /// `duplexagent::async_tasks::tool::async_mcp_tool::invoke_mcp_task_tool`,
    /// so the hook stays a data view (no upward edge into duplexagent;
    /// 2026-09-30 §5.3).
    #[cfg(feature = "tools-mcp")]
    fn as_mcp_task_tool(&self) -> Option<&crate::tools::mcp::McpTaskToolHandle> {
        None
    }

    /// Promoted `isinstance(tool, RestfulApi)` — the switch
    /// `ToolExecutable._post_process_tool_result` reads its result dialect
    /// through (`tool_comp.py:92`). Default `false`; `RestfulApi` overrides to
    /// `true`.
    ///
    /// **Answers a `bool`, not the type**: `RestfulApi` lives in the
    /// crate-private `tools::service_api` subtree (the `tools` facade does not
    /// export it), and lending a crate-private type out of a public trait
    /// method would leak it. The `as_mcp_tool` shape above is available because
    /// `McpTool` is public. The caller only needs the branch choice, which is
    /// exactly what `isinstance` gave upstream. (C36.1)
    fn is_restful_api(&self) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_card_new() {
        let card = ToolCard::new("t1", "search", "search the web");
        assert_eq!(card.id(), "t1");
        assert_eq!(card.name(), "search");
        assert_eq!(card.description(), "search the web");
        assert!(card.input_params.is_object());
    }

    #[test]
    fn tool_card_with_params() {
        let params = serde_json::json!({"type": "object", "properties": {"q": {"type": "string"}}});
        let card = ToolCard::new("t1", "search", "desc").with_params(params.clone());
        assert_eq!(card.input_params, params);
    }

    #[test]
    fn tool_card_tool_info() {
        let card = ToolCard::new("t1", "calculator", "do math")
            .with_params(serde_json::json!({"type": "object"}));
        let info = card.tool_info();
        assert_eq!(info.name, "calculator");
        assert_eq!(info.description, "do math");
    }

    #[test]
    fn tool_card_tool_info_blank_fallback() {
        // name blank -> fallback id; desc blank -> "" (mirrors java ToolCard.toolInfo)
        let card = ToolCard::new("t1", "", "   ");
        let info = card.tool_info();
        assert_eq!(info.name, "t1");
        assert_eq!(info.description, "");
        // name/desc non-blank -> used as-is
        let card2 = ToolCard::new("t1", "calc", "do math");
        let info2 = card2.tool_info();
        assert_eq!(info2.name, "calc");
        assert_eq!(info2.description, "do math");
    }

    #[test]
    fn tool_card_serde_roundtrip() {
        let card =
            ToolCard::new("t1", "test", "desc").with_params(serde_json::json!({"type": "object"}));
        let json = serde_json::to_string(&card).unwrap();
        let back: ToolCard = serde_json::from_str(&json).unwrap();
        assert_eq!(card, back);
    }
}
