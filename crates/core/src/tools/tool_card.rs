use std::time::Duration;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::common::schema::BaseCard;
use crate::tools::tool_info::ToolInfo;

/// Default tool execution timeout when `ToolCard::timeout_ms` is absent.
pub const DEFAULT_TOOL_TIMEOUT: Duration = Duration::from_secs(600);

/// Tool card — metadata for a tool (extends BaseCard).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ToolCard {
    #[serde(flatten)]
    pub base: BaseCard,
    #[serde(default)]
    pub input_params: serde_json::Value,
    #[serde(default)]
    pub properties: serde_json::Value,
    /// Per-tool execution timeout in milliseconds. `None` falls back to
    /// [`DEFAULT_TOOL_TIMEOUT`]; `Some(0)` explicitly disables the timeout.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<u64>,
    /// 是否允许与其他并行安全工具在同一批内并发执行。
    /// `None` 时回退检查 `properties["parallel_safe"]`，缺省视为 `true`。
    /// 设为 `Some(false)` 的工具在并行模式下作为独占屏障串行执行。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parallel_safe: Option<bool>,
}

impl ToolCard {
    pub fn new(id: &str, name: &str, description: &str) -> Self {
        Self {
            base: BaseCard::with_id(id, name, description),
            input_params: serde_json::Value::Object(serde_json::Map::new()),
            properties: serde_json::Value::Object(serde_json::Map::new()),
            timeout_ms: None,
            parallel_safe: None,
        }
    }

    pub fn with_params(mut self, params: serde_json::Value) -> Self {
        self.input_params = params;
        self
    }

    /// Set the per-tool timeout. `0` disables the timeout.
    pub fn with_timeout_ms(mut self, timeout_ms: u64) -> Self {
        self.timeout_ms = Some(timeout_ms);
        self
    }

    /// Set whether this tool is safe to execute in parallel with other tools.
    pub fn with_parallel_safe(mut self, parallel_safe: bool) -> Self {
        self.parallel_safe = Some(parallel_safe);
        self
    }

    /// Return whether this tool can run concurrently with other parallel-safe tools.
    pub fn is_parallel_safe(&self) -> bool {
        if let Some(flag) = self.parallel_safe {
            return flag;
        }
        self.properties
            .get("parallel_safe")
            .and_then(|v| v.as_bool())
            .unwrap_or(true)
    }

    /// Optional shared-resource identifier for serializing calls to the same resource.
    pub fn resource_key(&self) -> Option<&str> {
        self.properties
            .get("resource_key")
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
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
    fn channel_agent_id(&self) -> Option<&str> {
        None
    }

    /// Emit one chunk into the owning session's output stream (mirrors
    /// `Session::write_stream`).
    async fn emit_stream_chunk(
        &self,
        chunk_type: &str,
        index: u32,
        payload: serde_json::Value,
    ) -> Result<(), String>;
}

fn tool_timeout_error(tool_name: &str, limit: Duration) -> BaseError {
    build_error(
        StatusCode::ToolExecutionTimeout,
        format!(
            "tool '{}' timed out after {} ms",
            tool_name,
            limit.as_millis()
        ),
    )
}

/// Run a tool future under the per-tool timeout.
///
/// `None` (or a non-Tokio context) awaits directly; `Some(limit)` races the
/// future against the timer and maps elapsed to
/// [`StatusCode::ToolExecutionTimeout`]. Used by the provided [`Tool`] methods
/// and by host overrides of `invoke_with_channel` / `invoke_with_context`.
pub async fn with_tool_timeout<T>(
    timeout: Option<Duration>,
    tool_name: &str,
    fut: impl std::future::Future<Output = Result<T, BaseError>> + Send,
) -> Result<T, BaseError> {
    match timeout {
        Some(limit) if tokio::runtime::Handle::try_current().is_ok() => {
            match tokio::time::timeout(limit, fut).await {
                Ok(result) => result,
                Err(_) => Err(tool_timeout_error(tool_name, limit)),
            }
        }
        _ => fut.await,
    }
}

/// Tool trait — the core interface for tool execution.
///
/// Each tool has a card (identity) and two execution modes:
/// - `invoke`: batch execution, returns final result
/// - `invoke_as_stream`: streaming execution, yields incremental results
///
/// # Timeout contract
///
/// [`Tool::invoke`] and [`Tool::invoke_as_stream`] are provided wrappers that
/// enforce [`Tool::invoke_timeout`]. Implementors provide
/// [`Tool::invoke_inner`] (and optionally [`Tool::invoke_as_stream_inner`]);
/// they should **not** override `invoke` / `invoke_as_stream`, otherwise the
/// timeout is bypassed. The default timeout is [`DEFAULT_TOOL_TIMEOUT`];
/// `ToolCard::timeout_ms == 0` (or overriding `invoke_timeout` to return
/// `None`) disables it.
#[async_trait]
pub trait Tool: Send + Sync {
    fn card(&self) -> &ToolCard;

    /// Actual tool execution. Callers use [`Tool::invoke`] instead.
    async fn invoke_inner(&self, inputs: serde_json::Value)
        -> Result<serde_json::Value, BaseError>;

    /// Unified entry point with the per-tool timeout. Implementors should not
    /// override this; override [`Tool::invoke_inner`] / [`Tool::invoke_timeout`].
    async fn invoke(&self, inputs: serde_json::Value) -> Result<serde_json::Value, BaseError> {
        with_tool_timeout(
            self.invoke_timeout(),
            self.card().name(),
            self.invoke_inner(inputs),
        )
        .await
    }

    /// Per-tool timeout. `ToolCard::timeout_ms == 0` means unlimited; absent
    /// falls back to [`DEFAULT_TOOL_TIMEOUT`]. Override for tools that manage
    /// their own timeout or need no outer cap.
    fn invoke_timeout(&self) -> Option<Duration> {
        match self.card().timeout_ms {
            Some(0) => None,
            Some(ms) => Some(Duration::from_millis(ms)),
            None => Some(DEFAULT_TOOL_TIMEOUT),
        }
    }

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

    /// Streaming execution implementation. The default invokes once via
    /// [`Tool::invoke_inner`] and yields the result. Override for tools that
    /// support incremental output; the public [`Tool::invoke_as_stream`]
    /// wrapper enforces the timeout.
    async fn invoke_as_stream_inner(
        &self,
        inputs: serde_json::Value,
    ) -> Vec<Result<serde_json::Value, BaseError>> {
        vec![self.invoke_inner(inputs).await]
    }

    /// Unified streaming entry point with the per-tool timeout. On timeout it
    /// yields a single `Err(ToolExecutionTimeout)` chunk. Implementors should
    /// not override this; override [`Tool::invoke_as_stream_inner`].
    async fn invoke_as_stream(
        &self,
        inputs: serde_json::Value,
    ) -> Vec<Result<serde_json::Value, BaseError>> {
        let chunks = with_tool_timeout(self.invoke_timeout(), self.card().name(), async {
            Ok::<_, BaseError>(self.invoke_as_stream_inner(inputs).await)
        })
        .await;
        match chunks {
            Ok(chunks) => chunks,
            Err(err) => vec![Err(err)],
        }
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

    #[test]
    fn tool_card_timeout_serde() {
        // Absent timeout stays absent on the wire (backward-compatible JSON).
        let card = ToolCard::new("t1", "test", "desc");
        let json = serde_json::to_value(&card).unwrap();
        assert!(json.get("timeout_ms").is_none());
        let back: ToolCard = serde_json::from_value(json).unwrap();
        assert_eq!(back.timeout_ms, None);

        // Explicit zero (disable) and a positive value round-trip.
        let card = ToolCard::new("t1", "test", "desc").with_timeout_ms(0);
        let json = serde_json::to_value(&card).unwrap();
        assert_eq!(json.get("timeout_ms"), Some(&serde_json::json!(0)));
        let back: ToolCard = serde_json::from_value(json).unwrap();
        assert_eq!(back.timeout_ms, Some(0));
    }

    struct SlowTool {
        card: ToolCard,
        delay: Duration,
    }

    #[async_trait]
    impl Tool for SlowTool {
        fn card(&self) -> &ToolCard {
            &self.card
        }

        async fn invoke_inner(
            &self,
            _inputs: serde_json::Value,
        ) -> Result<serde_json::Value, BaseError> {
            tokio::time::sleep(self.delay).await;
            Ok(serde_json::json!("ok"))
        }
    }

    struct NoTimeoutTool {
        card: ToolCard,
    }

    #[async_trait]
    impl Tool for NoTimeoutTool {
        fn card(&self) -> &ToolCard {
            &self.card
        }

        fn invoke_timeout(&self) -> Option<Duration> {
            None
        }

        async fn invoke_inner(
            &self,
            _inputs: serde_json::Value,
        ) -> Result<serde_json::Value, BaseError> {
            tokio::time::sleep(Duration::from_secs(10)).await;
            Ok(serde_json::json!("ok"))
        }
    }

    struct SlowStreamTool {
        card: ToolCard,
    }

    #[async_trait]
    impl Tool for SlowStreamTool {
        fn card(&self) -> &ToolCard {
            &self.card
        }

        async fn invoke_inner(
            &self,
            _inputs: serde_json::Value,
        ) -> Result<serde_json::Value, BaseError> {
            Ok(serde_json::Value::Null)
        }

        async fn invoke_as_stream_inner(
            &self,
            _inputs: serde_json::Value,
        ) -> Vec<Result<serde_json::Value, BaseError>> {
            tokio::time::sleep(Duration::from_secs(10)).await;
            vec![Ok(serde_json::json!("chunk"))]
        }
    }

    struct StubChannel;

    #[async_trait]
    impl ToolSessionChannel for StubChannel {
        fn channel_session_id(&self) -> &str {
            "stub-session"
        }

        async fn emit_stream_chunk(
            &self,
            _chunk_type: &str,
            _index: u32,
            _payload: serde_json::Value,
        ) -> Result<(), String> {
            Ok(())
        }
    }

    #[tokio::test(start_paused = true)]
    async fn tool_invoke_times_out() {
        let tool = SlowTool {
            card: ToolCard::new("slow", "slow", "").with_timeout_ms(10),
            delay: Duration::from_secs(10),
        };
        let err = tool.invoke(serde_json::Value::Null).await.unwrap_err();
        assert_eq!(err.status(), StatusCode::ToolExecutionTimeout);
    }

    #[tokio::test(start_paused = true)]
    async fn tool_invoke_timeout_zero_disables() {
        let tool = SlowTool {
            card: ToolCard::new("slow", "slow", "").with_timeout_ms(0),
            delay: Duration::from_secs(10),
        };
        assert_eq!(
            tool.invoke(serde_json::Value::Null).await.unwrap(),
            serde_json::json!("ok")
        );
    }

    #[tokio::test(start_paused = true)]
    async fn tool_invoke_timeout_override_disables() {
        let tool = NoTimeoutTool {
            card: ToolCard::new("slow", "slow", "").with_timeout_ms(1),
        };
        assert_eq!(
            tool.invoke(serde_json::Value::Null).await.unwrap(),
            serde_json::json!("ok")
        );
    }

    #[tokio::test(start_paused = true)]
    async fn tool_invoke_with_channel_inherits_timeout() {
        let tool = SlowTool {
            card: ToolCard::new("slow", "slow", "").with_timeout_ms(10),
            delay: Duration::from_secs(10),
        };
        let err = tool
            .invoke_with_channel(&StubChannel, serde_json::Value::Null)
            .await
            .unwrap_err();
        assert_eq!(err.status(), StatusCode::ToolExecutionTimeout);
    }

    #[tokio::test(start_paused = true)]
    async fn tool_invoke_as_stream_times_out() {
        let tool = SlowStreamTool {
            card: ToolCard::new("slow", "slow", "").with_timeout_ms(10),
        };
        let chunks = tool.invoke_as_stream(serde_json::Value::Null).await;
        assert_eq!(chunks.len(), 1);
        assert_eq!(
            chunks[0].as_ref().unwrap_err().status(),
            StatusCode::ToolExecutionTimeout
        );
    }
}
