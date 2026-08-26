//! Duplex extension of [`McpTool`] with MCP `_meta`, task polling, and async
//! task support.
//!
//! Mirrors Java `com.openjiuwen.core.duplexagent.async.tool.AsyncMcpTool`
//! (which `extends McpTool` and overrides `invoke` to branch between a
//! step-wise **task** mode and a direct `tools/call`). Rust has no subclass:
//! [`AsyncMcpTool`] is a standalone struct holding the MCP card + the two
//! client trait views (base [`McpClient`] + [`McpTaskClientCapabilities`]),
//! implementing [`Tool`] for the direct path and exposing a typed
//! [`AsyncMcpTool::invoke_with_kwargs`] for the task path.
//!
//! ## Java kwargs → Rust typed kwargs
//!
//! Java `invoke(Map inputs, Map kwargs)` threads the live controller / sink /
//! session / prompts as **object** kwargs (raw Java references), plus the
//! `Value`-shaped `mcp_request_meta` / `mcp_response_meta_sink` /
//! `mcp_timeout` / `force_mcp_tasks`. Rust cannot store `Arc<dyn …>` trait
//! objects inside a `serde_json::Value`, so the faithful mapping is a typed
//! [`AsyncTaskKwargs`] struct: object kwargs become typed `Arc<…>` fields
//! and the `Value`-shaped kwargs become their native Rust types. This is a
//! foundation-batch port — the live Rust consumer (DuplexReActAgent) is
//! not yet sunk; the kwargs struct is the internal contract this tool and its
//! future caller agree on.
//!
//! ## Concurrency mapping
//!
//! - Java `static ExecutorService ASYNC_TASK_EXECUTOR =
//!   Executors.newCachedThreadPool(daemon thread factory)` → a per-call
//!   `tokio::spawn`. The cached thread pool's "grow on demand + idle reaping"
//!   semantics collapse to tokio's runtime task scheduler; the daemon-thread
//!   guard collapses (tokio runtime tasks do not block process exit). The
//!   `JoinHandle` is stored via [`McpAsyncTaskContext::bind_executor_thread`]
//!   right after spawn (matching the sunk scheduler 2b pattern; the runner
//!   cannot obtain its own handle, so the spawner binds it).
//! - Java `UUID.randomUUID()` placeholder task id → a monotonic counter
//!   (sandbox-safe; the placeholder only needs to be unique within the live
//!   context map until `rebindTaskId` rewrites it).

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use serde_json::{Map, Value};

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::common::utils::{format_with_schema_full, remove_none_values};
use crate::duplexagent::async_tasks::api::mcp_async_task_contracts::McpAsyncTaskContracts as C;
use crate::duplexagent::async_tasks::api::mcp_async_task_prompt_config::McpAsyncTaskPromptConfig;
use crate::duplexagent::async_tasks::api::mcp_async_task_result_sink::McpAsyncTaskResultSink;
use crate::duplexagent::async_tasks::client::async_mcp_clients::require_capabilities;
use crate::duplexagent::async_tasks::input::mcp_input_resp_json_util as input_resp_util;
use crate::duplexagent::async_tasks::runner::mcp_async_task_context::McpAsyncTaskContext;
use crate::duplexagent::async_tasks::runner::mcp_async_task_runner;
use crate::duplexagent::duplex_controller::DuplexController;
use crate::duplexagent::schema::async_delegation_bridge::AsyncDelegationBridge;
use crate::duplexagent::schema::deferred_a2a_handoff_settle;
use crate::duplexagent::schema::keys::{PendingRemoteDelegationKeys, ResultTypeKeys};
use crate::foundation::tool::mcp::normalizer;
use crate::foundation::tool::mcp::task::{
    McpTaskClientCapabilities, McpTaskSupportMode, McpTaskToolCard,
};
use crate::foundation::tool::mcp::McpClient;
use crate::foundation::tool::tool_card::Tool;
use crate::session::agent_session::TaskScopedAgentSessionApi;

/// Typed kwargs for [`AsyncMcpTool::invoke_with_kwargs`]. Mirrors the Java
/// `kwargs` map: object kwargs (controller / sink / session / prompts) become
/// `Arc<…>` fields; `Value`-shaped kwargs (`mcp_request_meta`,
/// `mcp_response_meta_sink`, `mcp_timeout`, `force_mcp_tasks`) become native
/// Rust types. All fields mirror the java `kwargsValue(kwargs, KEY, type)`
/// lookups in `AsyncMcpTool.invoke`.
#[derive(Clone)]
pub struct AsyncTaskKwargs {
    /// `_mcp_async_task_controller` (java `Controller`).
    pub controller: Option<Arc<DuplexController>>,
    /// `_mcp_async_task_sink` (java `McpAsyncTaskResultSink`).
    pub sink: Option<Arc<dyn McpAsyncTaskResultSink>>,
    /// `_mcp_async_task_prompts` (java `McpAsyncTaskPromptConfig`).
    pub prompts: Option<McpAsyncTaskPromptConfig>,
    /// `session` (java `AgentSessionApi`).
    pub session: Option<Arc<TaskScopedAgentSessionApi>>,
    /// `mcp_request_meta` (java `Map`).
    pub request_meta: Option<Value>,
    /// `mcp_response_meta_sink` (java mutable `Map` sink). Java's
    /// `drainIntoSink` mutates this live map; rust threads it as a shared
    /// `Arc<Mutex<Map>>` so the drain can write back. `None` == absent (java
    /// `drainIntoSink` no-ops on a non-`Map`/empty sink).
    pub response_meta_sink: Option<Arc<Mutex<Map<String, Value>>>>,
    /// `mcp_timeout` seconds (java `Number`; absent -> [`NO_TIMEOUT`]).
    pub timeout: Option<f32>,
    /// `force_mcp_tasks` (java `Boolean.TRUE`).
    pub force_mcp_tasks: bool,
    /// `skip_inputs_validate` (java `Boolean.TRUE`).
    pub skip_inputs_validate: bool,
    /// `skip_none_value` presence+value (java: `!containsKey ||
    /// TRUE`). Defaults to `true` (the java default when absent).
    pub skip_none_value: bool,
}

impl Default for AsyncTaskKwargs {
    fn default() -> Self {
        Self {
            controller: None,
            sink: None,
            prompts: None,
            session: None,
            request_meta: None,
            response_meta_sink: None,
            timeout: None,
            force_mcp_tasks: false,
            skip_inputs_validate: false,
            // Java: `!options.containsKey("skip_none_value") ||
            // Boolean.TRUE.equals(options.get("skip_none_value"))` -> defaults
            // to true when the key is absent.
            skip_none_value: true,
        }
    }
}

/// Duplex extension of `McpTool` with MCP `_meta`, task polling, and async
/// task support. Mirrors Java `AsyncMcpTool extends McpTool`.
pub struct AsyncMcpTool {
    /// The extension tool card (carries `task_support`).
    pub card: McpTaskToolCard,
    /// Base MCP client view (for the direct `tools/call` path via
    /// `McpTaskClientCapabilities::call_tool_with_meta`, which the task client
    /// also implements — mirrors java `taskClient.callTool`).
    client: Arc<dyn McpClient>,
    /// Task-capable client view (step-wise task RPC).
    task_client: Arc<dyn McpTaskClientCapabilities>,
}

impl AsyncMcpTool {
    /// Mirrors Java `AsyncMcpTool(McpClient, McpTaskToolCard)` ctor. Java
    /// calls `AsyncMcpClients.requireCapabilities(mcpClient)` (an
    /// `instanceof` cast of the *same* client); Rust has no cross-trait
    /// downcast, so the caller supplies both trait views of the one client and
    /// this ctor guards the task view via [`require_capabilities`].
    pub fn new(
        client: Arc<dyn McpClient>,
        card: McpTaskToolCard,
        task_client: Option<Arc<dyn McpTaskClientCapabilities>>,
    ) -> Result<Self, BaseError> {
        let task_client = require_capabilities(task_client.as_ref(), &card.base.name)?;
        Ok(Self {
            card,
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

    /// Full `invoke(inputs, kwargs)` entry point — mirrors java
    /// `AsyncMcpTool.invoke`. Branches task-mode vs direct-mode, normalizes the
    /// raw result, and drains `response_meta` into the kwargs sink. The direct
    /// [`Tool::invoke`] path delegates here with default kwargs (no task
    /// config ⇒ direct call).
    pub async fn invoke_with_kwargs(
        &self,
        inputs: Value,
        kwargs: AsyncTaskKwargs,
    ) -> Result<Value, BaseError> {
        let inputs_ref = if inputs.is_null() || !inputs.is_object() {
            Value::Object(Map::new())
        } else {
            inputs
        };

        let mut arguments = inputs_ref;
        let input_params = &self.card.base.input_params;
        if !input_params.is_null() && input_params.is_object() {
            if !input_params.as_object().unwrap().is_empty() {
                let skip_validate = kwargs.skip_inputs_validate;
                // Mirrors java `formatWithSchema(arguments, inputParams,
                // /*skipNoneValue=*/ false, skipValidate)`. The separate
                // `removeNoneValues` below applies skip_none_value after.
                let formatted =
                    format_with_schema_full(&arguments, input_params, false, skip_validate)
                        .unwrap_or_else(|_| arguments.clone());
                arguments = if formatted.is_null() || !formatted.is_object() {
                    Value::Object(Map::new())
                } else {
                    formatted
                };
                if kwargs.skip_none_value {
                    let cleaned = remove_none_values(&arguments);
                    arguments = if cleaned.is_null() || !cleaned.is_object() {
                        Value::Object(Map::new())
                    } else {
                        cleaned
                    };
                }
            }
        }

        let request_meta = kwargs.request_meta.clone();
        let timeout = kwargs
            .timeout
            .unwrap_or(crate::foundation::tool::mcp::NO_TIMEOUT);

        let raw_result = if self.requires_task_mode(&kwargs) {
            let controller = kwargs
                .controller
                .as_ref()
                .ok_or_else(|| {
                    build_error(
                        StatusCode::ToolMcpExecutionError,
                        format!(
                            "reason=taskSupport requires async MCP task configuration (controller and sink), method=invoke, card={}",
                            self.card.base.name
                        ),
                    )
                })?;
            let sink = kwargs.sink.as_ref();
            let sink = sink.ok_or_else(|| {
                build_error(
                    StatusCode::ToolMcpExecutionError,
                    format!(
                        "reason=taskSupport requires async MCP task configuration (controller and sink), method=invoke, card={}",
                        self.card.base.name
                    ),
                )
            })?;
            let async_result = self
                .maybe_invoke_async_task(
                    arguments,
                    request_meta.as_ref(),
                    kwargs.clone(),
                    controller.clone(),
                    sink.clone(),
                    timeout,
                )
                .await?;
            if async_result.is_null() {
                return Err(build_error(
                    StatusCode::ToolMcpExecutionError,
                    format!(
                        "reason=async MCP task launch failed, method=invoke, card={}",
                        self.card.base.name
                    ),
                ));
            }
            async_result
        } else {
            self.call_tool_direct(request_meta.as_ref(), &arguments, timeout)
                .await?
        };

        let normalized = normalizer::normalize(&raw_result);
        self.resolve_normalized_invoke_result(normalized, &kwargs)
    }

    /// Launch (or short-circuit) an async MCP task. Mirrors java
    /// `maybeInvokeAsyncTask`.
    #[allow(clippy::too_many_arguments)]
    async fn maybe_invoke_async_task(
        &self,
        arguments: Value,
        request_meta: Option<&Value>,
        kwargs: AsyncTaskKwargs,
        controller: Arc<DuplexController>,
        sink: Arc<dyn McpAsyncTaskResultSink>,
        timeout: f32,
    ) -> Result<Value, BaseError> {
        let prompts = kwargs.prompts.clone();
        let session = kwargs.session.clone();
        let session_id = session.as_ref().map(|s| s.session_id().to_string());

        // input_resp short-circuit: a prior round already produced the
        // input_resp in the tool args; complete the pending entry directly.
        if let Some(input_resp) = input_resp_util::parse_input_resp_from_tool_args(&arguments) {
            if let Some(sid) = &session_id {
                if input_resp_util::try_complete_pending(&input_resp, sid).is_some() {
                    let mcp_task_id = input_resp_util::string_field(&input_resp, "mcp_task_id")
                        .unwrap_or_default();
                    log::info!(
                        "[MCP-ASYNC] input_resp short-circuit task={}, tool={}",
                        mcp_task_id,
                        self.card.base.name
                    );
                    return Ok(async_placeholder(
                        Some(&mcp_task_id),
                        &format!("已将 input_resp 送回 MCP 任务 {}", mcp_task_id),
                        false,
                    ));
                }
                log::warn!(
                    "[MCP-ASYNC] input_resp present but no matching pending sessionId={}, tool={}",
                    sid,
                    self.card.base.name
                );
            }
        }

        let placeholder_task_id = format!("pending-{}", new_placeholder_id());
        let session_for_ctx = match session {
            Some(s) => s,
            None => {
                // Mirrors java `session == null` -> `sessionId == null`, then
                // ctx constructed with a null session. The rust context ctor
                // requires a session; a task without a session cannot publish
                // progress, so fail fast (java proceeds but every sink publish
                // no-ops; the observable outcome is the same — no async delivery).
                return Err(build_error(
                    StatusCode::ToolMcpExecutionError,
                    format!(
                        "reason=async MCP task requires a session, method=invoke, card={}",
                        self.card.base.name
                    ),
                ));
            }
        };
        let ctx = McpAsyncTaskContext::new(
            self.card.base.name.clone(),
            session_for_ctx,
            controller,
            Some(placeholder_task_id.clone()),
            Some(sink),
            prompts,
        );
        Self::bind_delegation_bridge_if_needed(&ctx, &kwargs).await;

        let initial_task = match self
            .task_client
            .create_task(&self.card.base.name, &arguments, request_meta, timeout)
            .await
        {
            Ok(t) => t,
            Err(e) => {
                log::error!(
                    "[MCP-ASYNC] createTask failed tool={}: {}",
                    self.card.base.name,
                    e
                );
                ctx.unregister().await;
                return Ok(Value::Null);
            }
        };

        // Fast path: task already terminal with a final result.
        if initial_task.status.is_terminal() && initial_task.final_result.is_some() {
            ctx.unregister().await;
            let direct_content = self.resolve_normalized_invoke_result(
                normalizer::normalize(initial_task.final_result.as_ref().unwrap()),
                &kwargs,
            )?;
            return Ok(if direct_content.is_null() {
                serde_json::json!({"output": "", "result_type": ResultTypeKeys::ANSWER})
            } else {
                direct_content
            });
        }

        let mcp_task_id = initial_task.task_id.clone();
        ctx.rebind_task_id(Some(mcp_task_id.clone())).await;

        // Spawn the runner on the async executor; bind its handle so
        // `ctx.cancel()` can abort it. Mirrors java
        // `ASYNC_TASK_EXECUTOR.execute(() -> { pollUntilTerminal(...); finally
        // ctx.unregister(); })`.
        let task_client = Arc::clone(&self.task_client);
        let ctx_clone = Arc::clone(&ctx);
        let tool_name = self.card.base.name.clone();
        let join = tokio::spawn(async move {
            mcp_async_task_runner::poll_until_terminal(
                task_client.as_ref(),
                initial_task,
                Arc::clone(&ctx_clone),
                timeout,
            )
            .await;
            ctx_clone.unregister().await;
        });
        ctx.bind_executor_thread(join).await;

        log::info!(
            "[MCP-ASYNC] launched task={} tool={} in background",
            mcp_task_id,
            tool_name
        );

        if ctx.is_delegated_mode().await {
            if let Some(a2a_task_id) = deferred_a2a_handoff_settle::current_a2a_task_id() {
                if !a2a_task_id.trim().is_empty() {
                    deferred_a2a_handoff_settle::register(&a2a_task_id);
                }
            }
            return Ok(async_handoff_placeholder(
                &mcp_task_id,
                &format!(
                    "异步 MCP 任务已启动，进度将通过 A2A 通道送达。任务ID: {}",
                    mcp_task_id
                ),
            ));
        }
        Ok(async_placeholder(
            Some(&mcp_task_id),
            &format!(
                "异步任务已启动，结果将通过独立通道送达。任务ID: {}",
                mcp_task_id
            ),
            false,
        ))
    }

    /// Wire the delegation bridge when the session id carries the delegate
    /// infix. Mirrors java `bindDelegationBridgeIfNeeded`.
    async fn bind_delegation_bridge_if_needed(
        ctx: &Arc<McpAsyncTaskContext>,
        kwargs: &AsyncTaskKwargs,
    ) {
        let Some(session) = &kwargs.session else {
            return;
        };
        let session_id = session.session_id();
        if !session_id.contains(PendingRemoteDelegationKeys::DELEGATE_SESSION_INFIX) {
            return;
        }
        let sa_session_id = AsyncDelegationBridge::resolve_sa_session_id(session_id);
        let remote_agent_id = AsyncDelegationBridge::resolve_remote_agent_id(session_id);
        let (sa_session_id, remote_agent_id) = match (sa_session_id, remote_agent_id) {
            (Some(sa), Some(rid)) => (sa, rid),
            _ => return,
        };
        ctx.bind_delegation_bridge(Some(AsyncDelegationBridge {
            sa_session_id: Some(sa_session_id),
            delegate_session_id: Some(session_id.to_string()),
            remote_agent_id: Some(remote_agent_id),
            a2a_task_id: deferred_a2a_handoff_settle::current_a2a_task_id(),
            mcp_task_id: None,
            delegate_call_id: None,
        }))
        .await;
    }

    /// Direct `tools/call` (with optional `_meta`). Mirrors java
    /// `callToolDirect`. Uses the task client's `call_tool_with_meta` (java
    /// `taskClient.callTool`) so the `_meta` round-trips.
    async fn call_tool_direct(
        &self,
        request_meta: Option<&Value>,
        arguments: &Value,
        timeout: f32,
    ) -> Result<Value, BaseError> {
        let meta_empty = match request_meta {
            None => true,
            Some(v) => v.is_null() || (v.is_object() && v.as_object().unwrap().is_empty()),
        };
        let meta = if meta_empty { None } else { request_meta };
        self.task_client
            .call_tool_with_meta(&self.card.base.name, arguments, meta, timeout)
            .await
    }

    /// Whether this invocation must use the step-wise task RPC. Mirrors java
    /// `requiresTaskMode`.
    fn requires_task_mode(&self, kwargs: &AsyncTaskKwargs) -> bool {
        if kwargs.force_mcp_tasks {
            return true;
        }
        let server_id = &self.card.base.server_id;
        if server_id == "media-agent-mcp" {
            return true;
        }
        let mode = McpTaskSupportMode::from_value(self.card.task_support.as_deref().unwrap_or(""));
        mode == McpTaskSupportMode::Required
    }

    /// Drain the normalized `response_meta` into the kwargs sink map.
    /// Mirrors java `drainIntoSink`. Java mutates the live `response_meta`
    /// sink `Map`; rust writes through the shared `Arc<Mutex<Map>>`. The java
    /// `UnsupportedOperationException` (read-only sink) branch collapses (a
    /// poisoned mutex is logged and skipped, mirroring the java no-op).
    fn drain_into_sink(&self, kwargs: &AsyncTaskKwargs, response_meta: &Value) {
        let Some(sink) = &kwargs.response_meta_sink else {
            return;
        };
        if response_meta.is_null()
            || (response_meta.is_object()
                && response_meta.as_object().map_or(true, |m| m.is_empty()))
        {
            return;
        }
        let Value::Object(meta_map) = response_meta else {
            return;
        };
        match sink.lock() {
            Ok(mut guard) => {
                for (k, v) in meta_map {
                    guard.insert(k.clone(), v.clone());
                }
            }
            Err(e) => {
                log::warn!(
                    "[MCP-ASYNC] response_meta sink poisoned, skipping drain: {}",
                    e
                );
            }
        }
    }

    /// Apply the Java normalizer contract at the invoke boundary: response
    /// metadata is drained first, then an MCP `is_error`/`isError` result is
    /// surfaced as `TOOL_MCP_EXECUTION_ERROR` instead of being returned as
    /// ordinary tool content.
    fn resolve_normalized_invoke_result(
        &self,
        normalized: normalizer::Normalized,
        kwargs: &AsyncTaskKwargs,
    ) -> Result<Value, BaseError> {
        self.drain_into_sink(kwargs, &normalized.response_meta);
        if normalized.error {
            let detail = match &normalized.content {
                Value::String(text) if !text.trim().is_empty() => text.clone(),
                Value::Null => "MCP tool execution failed".to_string(),
                value => {
                    let text = value.to_string();
                    if text.trim().is_empty() {
                        "MCP tool execution failed".to_string()
                    } else {
                        text
                    }
                }
            };
            return Err(build_error(
                StatusCode::ToolMcpExecutionError,
                format!(
                    "reason={}, method=invoke, card={}",
                    detail, self.card.base.name
                ),
            ));
        }
        Ok(normalized.content)
    }
}

/// Build an async-task placeholder result. Mirrors java `asyncPlaceholder`.
///
/// `task_id: None` mirrors java's `null` task id (the input_resp short-circuit
/// returns a placeholder keyed by `mcp_task_id`, which may be blank).
pub(crate) fn async_placeholder(task_id: Option<&str>, message: &str, delegated: bool) -> Value {
    let mut result = Map::new();
    result.insert("output".into(), Value::String(message.into()));
    result.insert("result_type".into(), Value::String("answer".into()));
    let mut meta = Map::new();
    meta.insert(
        C::ASYNC_TASK_ID_KEY.into(),
        Value::String(task_id.unwrap_or("").into()),
    );
    if delegated {
        meta.insert("async_in_flight".into(), Value::Bool(true));
    }
    result.insert("_meta".into(), Value::Object(meta));
    Value::Object(result)
}

/// Build an async-handoff placeholder result. Mirrors java
/// `asyncHandoffPlaceholder`.
pub(crate) fn async_handoff_placeholder(task_id: &str, message: &str) -> Value {
    let mut result = Map::new();
    result.insert("output".into(), Value::String(message.into()));
    result.insert(
        "result_type".into(),
        Value::String(C::RESULT_TYPE_HANDOFF.into()),
    );
    let mut meta = Map::new();
    meta.insert(C::ASYNC_TASK_ID_KEY.into(), Value::String(task_id.into()));
    result.insert("_meta".into(), Value::Object(meta));
    Value::Object(result)
}

/// Fresh placeholder task id (mirrors java `"pending-" + UUID.randomUUID()`).
fn new_placeholder_id() -> u64 {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    COUNTER.fetch_add(1, Ordering::Relaxed)
}

#[async_trait]
impl Tool for AsyncMcpTool {
    fn card(&self) -> &crate::foundation::tool::tool_card::ToolCard {
        // AsyncMcpTool is duplex-internal and not registered via the ToolCard
        // registry; the card accessor surfaces the extension card's base for
        // trait parity. (A dedicated owned ToolCard could be stored; the live
        // consumers route on `McpTaskToolCard.base` directly.)
        unimplemented!("AsyncMcpTool exposes its card via the `card` field (McpTaskToolCard)")
    }

    fn as_async_mcp_tool(&self) -> Option<&AsyncMcpTool> {
        Some(self)
    }

    async fn invoke(&self, inputs: Value) -> Result<Value, BaseError> {
        // No-kwargs path == direct tools/call (mirrors java invoke with an
        // empty kwargs map: no task config -> `requiresTaskMode` checks the
        // card + `force_mcp_tasks` only).
        self.invoke_with_kwargs(inputs, AsyncTaskKwargs::default())
            .await
    }

    async fn invoke_as_stream(&self, _inputs: Value) -> Vec<Result<Value, BaseError>> {
        vec![Err(build_error(
            StatusCode::ToolStreamNotSupported,
            format!("card={}", self.card.base.name),
        ))]
    }
}

// ---------------------------------------------------------------------------
// test helpers
// ---------------------------------------------------------------------------

#[cfg(test)]
impl AsyncMcpTool {
    /// Test-only card accessor mirroring `McpToolCard` field reachability.
    pub(crate) fn tool_name(&self) -> &str {
        &self.card.base.name
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // ---------- pure placeholder builders ----------

    #[test]
    fn async_placeholder_carries_task_id_and_message() {
        let p = async_placeholder(Some("t-1"), "hi", false);
        let m = p.as_object().unwrap();
        assert_eq!(m.get("output").and_then(|v| v.as_str()), Some("hi"));
        assert_eq!(
            m.get("result_type").and_then(|v| v.as_str()),
            Some("answer")
        );
        let meta = m.get("_meta").unwrap().as_object().unwrap();
        assert_eq!(
            meta.get(C::ASYNC_TASK_ID_KEY).and_then(|v| v.as_str()),
            Some("t-1")
        );
        assert!(meta.get("async_in_flight").is_none());
    }

    #[test]
    fn async_placeholder_delegated_sets_async_in_flight() {
        let p = async_placeholder(Some("t-2"), "hi", true);
        let meta = p
            .as_object()
            .unwrap()
            .get("_meta")
            .unwrap()
            .as_object()
            .unwrap();
        assert_eq!(
            meta.get("async_in_flight").and_then(|v| v.as_bool()),
            Some(true)
        );
    }

    #[test]
    fn async_handoff_placeholder_uses_handoff_result_type() {
        let p = async_handoff_placeholder("t-3", "handed off");
        let m = p.as_object().unwrap();
        assert_eq!(
            m.get("result_type").and_then(|v| v.as_str()),
            Some(C::RESULT_TYPE_HANDOFF)
        );
        assert_eq!(
            m.get("_meta")
                .unwrap()
                .as_object()
                .unwrap()
                .get(C::ASYNC_TASK_ID_KEY)
                .and_then(|v| v.as_str()),
            Some("t-3")
        );
    }

    #[test]
    fn new_placeholder_id_is_monotonic() {
        let a = new_placeholder_id();
        let b = new_placeholder_id();
        assert_ne!(a, b);
    }

    #[test]
    fn kwargs_default_skip_none_value_is_true() {
        let kw = AsyncTaskKwargs::default();
        assert!(kw.skip_none_value);
        assert!(!kw.force_mcp_tasks);
        assert!(!kw.skip_inputs_validate);
    }

    // ---------- requires_task_mode ----------

    fn make_tool(card_server_id: &str, task_support: Option<&str>) -> AsyncMcpTool {
        // Minimal stub tool — client/task_client not exercised by requires_task_mode.
        use crate::foundation::tool::mcp::McpToolCard;
        use async_trait::async_trait;
        struct NullClient;
        #[async_trait]
        impl McpClient for NullClient {
            async fn connect(&self, _retry: u32, _timeout: f32) -> Result<bool, BaseError> {
                Ok(true)
            }
            async fn disconnect(&self, _timeout: f32) -> Result<bool, BaseError> {
                Ok(true)
            }
            async fn list_tools(
                &self,
                _timeout: f32,
            ) -> Result<Vec<crate::foundation::tool::mcp::McpToolCard>, BaseError> {
                Ok(Vec::new())
            }
            async fn call_tool(
                &self,
                _t: &str,
                _a: &Value,
                _t2: f32,
            ) -> Result<crate::foundation::tool::mcp::McpToolResult, BaseError> {
                unreachable!()
            }
            fn server_path(&self) -> &str {
                "null-client"
            }
        }
        #[async_trait]
        impl McpTaskClientCapabilities for NullClient {
            async fn call_tool_with_meta(
                &self,
                _: &str,
                _: &Value,
                _: Option<&Value>,
                _: f32,
            ) -> Result<Value, BaseError> {
                unreachable!()
            }
            async fn create_task(
                &self,
                _: &str,
                _: &Value,
                _: Option<&Value>,
                _: f32,
            ) -> Result<crate::foundation::tool::mcp::task::McpTaskState, BaseError> {
                unreachable!()
            }
            async fn get_task(
                &self,
                _: &str,
            ) -> Result<crate::foundation::tool::mcp::task::McpTaskState, BaseError> {
                unreachable!()
            }
            async fn submit_task_result(
                &self,
                _: &str,
                _: &Value,
            ) -> Result<crate::foundation::tool::mcp::task::McpTaskState, BaseError> {
                unreachable!()
            }
            async fn fetch_final_result(&self, _: &str) -> Result<Value, BaseError> {
                unreachable!()
            }
        }
        let card = McpTaskToolCard {
            base: McpToolCard {
                id: "s.s.search".into(),
                name: "search".into(),
                server_name: card_server_id.into(),
                server_id: card_server_id.into(),
                description: "d".into(),
                input_params: serde_json::json!({}),
            },
            task_support: task_support.map(str::to_string),
        };
        let client: Arc<dyn McpClient> = Arc::new(NullClient);
        let task_client: Arc<dyn McpTaskClientCapabilities> = Arc::new(NullClient);
        AsyncMcpTool::new(client, card, Some(task_client)).unwrap()
    }

    #[test]
    fn requires_task_mode_force_flag() {
        let tool = make_tool("any-server", None);
        let mut kw = AsyncTaskKwargs::default();
        assert!(!tool.requires_task_mode(&kw));
        kw.force_mcp_tasks = true;
        assert!(tool.requires_task_mode(&kw));
    }

    #[test]
    fn requires_task_mode_media_agent_server() {
        let tool = make_tool("media-agent-mcp", None);
        assert!(tool.requires_task_mode(&AsyncTaskKwargs::default()));
    }

    #[test]
    fn requires_task_mode_support_required() {
        let tool = make_tool("any-server", Some("required"));
        assert!(tool.requires_task_mode(&AsyncTaskKwargs::default()));
    }

    #[test]
    fn requires_task_mode_support_optional_is_false() {
        let tool = make_tool("any-server", Some("optional"));
        assert!(!tool.requires_task_mode(&AsyncTaskKwargs::default()));
    }
}
