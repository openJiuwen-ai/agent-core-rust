//! MCP duplex resolve / cache / kwargs + local tool invoke path.
//! Mirrors Java `com.openjiuwen.core.duplexagent.ability.DuplexMcpToolAdapter`.
//!
//! This is the real MCP-adapter struct: it owns the MCP-specific state (duplex
//! tool cache, async result sink, prompt config) and the whole MCP branch of
//! tool dispatch. The manager holds one instance and delegates — matching the
//! Java composition where `DuplexAbilityManager` builds a
//! `DuplexMcpToolAdapter` and calls `executeSingleToolCall` /
//! `resolveTaskClientCapabilities` on it.
//!
//! The ability registry (`BaseAbilityManager`) is passed as a `&base` argument
//! per call — it is not stored here, which avoids a self-referential struct and
//! keeps the adapter independent of the manager's lifetime.

#[cfg(feature = "tools-mcp")]
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use serde_json::{Map, Value};

use crate::agent_base::ability::{
    is_cancelled_error, parse_tool_args, remote_dispatch_error, tool_error_dispatched,
    tool_error_stage, Ability, AbilityManager, BaseAbilityManager, ToolExecutionEntry,
    ToolExecutionOutcome,
};
use crate::agent_base::ability_execution_error::AbilityExecutionError;
use crate::agent_base::interrupt::ToolInterruptError;
use crate::agent_base::rail::AgentCallbackContext;
use crate::common::exception::BaseError;
use crate::common::TagMatchStrategy;
#[cfg(feature = "tools-mcp")]
use crate::duplexagent::async_tasks::api::mcp_async_task_prompt_config::McpAsyncTaskPromptConfig;
#[cfg(feature = "tools-mcp")]
use crate::duplexagent::async_tasks::api::mcp_async_task_result_sink::McpAsyncTaskResultSink;
use crate::duplexagent::async_tasks::tool::async_mcp_tool::AsyncTaskKwargs;
#[cfg(feature = "tools-mcp")]
use crate::duplexagent::async_tasks::tool::async_mcp_tool::{invoke_mcp_task_tool, AsyncMcpTool};
use crate::duplexagent::base::duplex_host_agent::DuplexHostAgent;
use crate::models::message::ToolMessage;
use crate::models::tool_call::ToolCall;
use crate::session::agent_session::TaskScopedAgentSessionApi;
use crate::session::session::Session;
#[cfg(feature = "tools-mcp")]
use crate::tools::mcp::task::{upgrade, McpTaskClient, McpTaskClientCapabilities};
use crate::tools::tool_card::{with_tool_timeout, Tool, ToolCard};
#[cfg(feature = "tools-mcp")]
use crate::tools::tool_info::ToolInfo;

use super::tool_call_json_support::build_tool_message_content;

/// The MCP duplex adapter. Owns MCP-specific mutable state; takes the ability
/// registry per call.
pub struct DuplexMcpToolAdapter {
    /// Cache of duplex `AsyncMcpTool` wrappers keyed by tool card id (java
    /// `ConcurrentHashMap<String, AsyncMcpTool> duplexMcpToolCache`).
    #[cfg(feature = "tools-mcp")]
    pub(crate) duplex_mcp_tool_cache: Mutex<HashMap<String, Arc<AsyncMcpTool>>>,
    #[cfg(feature = "tools-mcp")]
    mcp_async_task_result_sink: Mutex<Option<Arc<dyn McpAsyncTaskResultSink>>>,
    #[cfg(feature = "tools-mcp")]
    mcp_async_task_prompt_config: Mutex<McpAsyncTaskPromptConfig>,
}

impl DuplexMcpToolAdapter {
    pub fn new() -> Self {
        #[cfg(feature = "tools-mcp")]
        {
            Self {
                duplex_mcp_tool_cache: Mutex::new(HashMap::new()),
                mcp_async_task_result_sink: Mutex::new(None),
                mcp_async_task_prompt_config: Mutex::new(McpAsyncTaskPromptConfig::default()),
            }
        }
        #[cfg(not(feature = "tools-mcp"))]
        {
            Self {}
        }
    }

    // --- sink / prompt config accessors (manager delegates to these) ---------

    #[cfg(feature = "tools-mcp")]
    pub fn set_mcp_async_task_result_sink(&self, sink: Option<Arc<dyn McpAsyncTaskResultSink>>) {
        *self
            .mcp_async_task_result_sink
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = sink;
    }

    #[cfg(feature = "tools-mcp")]
    pub fn get_mcp_async_task_result_sink(&self) -> Option<Arc<dyn McpAsyncTaskResultSink>> {
        self.mcp_async_task_result_sink
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Shared (`&self`) install path for the MCP async-task prompt config -
    /// mirrors Java `setMcpAsyncTaskPromptConfig` but reachable after the agent
    /// is `Arc`-shared (the sink setter above has the same `Arc::get_mut`
    /// impedance; this one is `&self` because the config is under a `Mutex`).
    #[cfg(feature = "tools-mcp")]
    pub fn set_mcp_async_task_prompt_config(&self, prompt_config: McpAsyncTaskPromptConfig) {
        *self
            .mcp_async_task_prompt_config
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = prompt_config;
    }

    #[cfg(feature = "tools-mcp")]
    pub fn get_mcp_async_task_prompt_config(&self) -> McpAsyncTaskPromptConfig {
        self.mcp_async_task_prompt_config
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Build the `AsyncTaskKwargs` for the mcp.task direct chain. Mirrors Java
    /// `assembleToolKwargs(session, ctx)`. Kept on the adapter so the mcp-only
    /// sink/prompt state stays here.
    pub async fn assemble_tool_kwargs(
        &self,
        session: Option<&Session>,
        ctx: Option<&AgentCallbackContext<'_>>,
    ) -> AsyncTaskKwargs {
        let mut kwargs = AsyncTaskKwargs::default();
        kwargs.response_meta_sink = Some(Arc::new(Mutex::new(Map::new())));
        // Mirror Java `assembleToolKwargs`: `if (session != null) kwargs.put("session", session)`.
        // The mcp.task direct chain requires a session — without one
        // `maybe_invoke_async_task` fail-fasts. This unconditional inject covers
        // the `ctx == None` direct-chain path the old code dropped (it only
        // resolved the session via `ctx` + controller `lookup_session`).
        if let Some(session) = session {
            let scoped = Arc::new(TaskScopedAgentSessionApi::from_inner(Arc::new(
                crate::session::agent_session::AgentSessionApi::with_id(Some(
                    session.get_session_id(),
                )),
            )));
            kwargs.session = Some(scoped);
        }
        if let Some(ctx) = ctx {
            if let Ok(inputs) = serde_json::from_value::<
                crate::agent_base::rail::ToolCallInputsWithMeta,
            >(ctx.inputs.clone())
            {
                if let Some(req) = inputs.tool_request_meta {
                    if !req.is_empty() {
                        kwargs.request_meta = Some(Value::Object(req));
                    }
                }
            }
            let controller = ctx
                .agent
                .and_then(|a| a.as_duplex_host_agent())
                .and_then(|h| h.duplex_controller_arc());
            if let Some(controller) = controller {
                kwargs.controller = Some(Arc::clone(&controller));
                let session_id = ctx
                    .session
                    .and_then(|s| s.as_agent_session_api())
                    .map(|s| s.session_id().to_string());
                if let Some(session_id) = session_id {
                    kwargs.session = controller.lookup_session(&session_id).await;
                }
            }
        }
        #[cfg(feature = "tools-mcp")]
        {
            kwargs.sink = self.get_mcp_async_task_result_sink();
            kwargs.prompts = Some(self.get_mcp_async_task_prompt_config());
        }
        kwargs
    }

    /// Resolve the duplex MCP tool (cache -> `AsyncMcpTool`), invoke directly
    /// with kwargs, build the `ToolMessage`. Mirrors Java `invokeResolvedTool`.
    pub async fn invoke_resolved_tool(
        &self,
        tool_call: &ToolCall,
        tool_args: &Value,
        session: Option<&Session>,
        invoke_kwargs: &AsyncTaskKwargs,
        tool: Arc<dyn Tool>,
    ) -> ToolExecutionEntry {
        self.invoke_resolved_tool_detailed(tool_call, tool_args, session, invoke_kwargs, tool)
            .await
            .into()
    }

    pub(crate) async fn invoke_resolved_tool_detailed(
        &self,
        tool_call: &ToolCall,
        tool_args: &Value,
        session: Option<&Session>,
        invoke_kwargs: &AsyncTaskKwargs,
        tool: Arc<dyn Tool>,
    ) -> ToolExecutionOutcome {
        let executable = self.resolve_duplex_mcp_tool(&tool);
        let result = match invoke_tool_direct(
            &executable,
            tool_args,
            session,
            invoke_kwargs.clone(),
        )
        .await
        {
            Ok(v) => v,
            Err(e) => {
                let msg = format!("Tool execution error: {}", e.message());
                log::error!("{}", msg);
                // 对端可能已经执行。保留工具明确给出的阶段和取消信号。
                let dispatched = tool_error_dispatched(&e);
                let error = if is_cancelled_error(&e) || tool_error_stage(&e).is_some() {
                    e
                } else {
                    remote_dispatch_error(&msg, dispatched)
                };
                return ToolExecutionOutcome::failed(
                    Value::String(msg.clone()),
                    Some(ToolMessage::new(
                        tool_call.id.as_deref().unwrap_or(""),
                        &msg,
                    )),
                    Arc::new(error),
                    dispatched,
                );
            }
        };
        let content = build_tool_message_content(&result);
        let tool_message = ToolMessage::new(tool_call.id.as_deref().unwrap_or(""), &content);
        ToolExecutionOutcome::ok(result, Some(tool_message), true)
    }

    /// Mirror Java `invokeRegisteredTool`.
    pub async fn invoke_registered_tool(
        &self,
        tool_call: &ToolCall,
        tool_args: &Value,
        session: Option<&Session>,
        tag: Option<&str>,
        invoke_kwargs: &AsyncTaskKwargs,
        card: &ToolCard,
    ) -> ToolExecutionEntry {
        self.invoke_registered_tool_detailed(
            tool_call,
            tool_args,
            session,
            tag,
            invoke_kwargs,
            card,
        )
        .await
        .into()
    }

    pub(crate) async fn invoke_registered_tool_detailed(
        &self,
        tool_call: &ToolCall,
        tool_args: &Value,
        session: Option<&Session>,
        tag: Option<&str>,
        invoke_kwargs: &AsyncTaskKwargs,
        card: &ToolCard,
    ) -> ToolExecutionOutcome {
        let tool_id = if !card.id().is_empty() {
            card.id().to_string()
        } else {
            card.name().to_string()
        };
        match get_tool_from_resource_mgr(&tool_id, tag).await {
            Some(tool) => {
                self.invoke_resolved_tool_detailed(
                    tool_call,
                    tool_args,
                    session,
                    invoke_kwargs,
                    tool,
                )
                .await
            }
            None => error_outcome(
                tool_call,
                &format!("Tool instance not found in resource_mgr: {}", tool_id),
            ),
        }
    }

    /// Mirror Java `resolveDuplexMcpTool(tool)`: cache an `AsyncMcpTool` per
    /// tool card id.
    pub fn resolve_duplex_mcp_tool(&self, tool: &Arc<dyn Tool>) -> Arc<dyn Tool> {
        #[cfg(feature = "tools-mcp")]
        {
            if tool.as_mcp_task_tool().is_some() {
                return Arc::clone(tool);
            }
            let Some(mcp_tool) = tool.as_mcp_tool() else {
                return Arc::clone(tool);
            };
            let base_card = mcp_tool.mcp_card().clone();
            // Java cache key: `card.id != null ? id : (card != null ? name :
            // tool.toString())` — the name fallback is shared across servers
            // (a same-name-different-server collision reuses the first wrapper,
            // matching java's observable cache behavior).
            let cache_key = if !base_card.id().is_empty() {
                base_card.id().to_string()
            } else {
                base_card.name().to_string()
            };
            {
                let cache = self.duplex_mcp_tool_cache.lock().unwrap();
                if let Some(cached) = cache.get(&cache_key) {
                    return Arc::clone(cached) as Arc<dyn Tool>;
                }
            }
            let duplex_card = upgrade(base_card);
            let client = mcp_tool.client().clone();
            // Prefer the task view carried from the creation point (the facade's
            // own McpTaskClientCapabilities impl with lock / timeout / reconnect
            // + read retry — Java passes the same object through `instanceof`);
            // fall back to wrapping the erased client when the provider produced
            // no task view (stdio / openapi / playwright / custom providers).
            let task_client: Arc<dyn McpTaskClientCapabilities> = mcp_tool
                .task_client()
                .cloned()
                .unwrap_or_else(|| Arc::new(McpTaskClient::new(client.clone())));
            match AsyncMcpTool::new(client, duplex_card, Some(task_client)) {
                Ok(t) => {
                    let arc: Arc<AsyncMcpTool> = Arc::new(t);
                    let mut cache = self.duplex_mcp_tool_cache.lock().unwrap();
                    cache.insert(cache_key, Arc::clone(&arc));
                    arc as Arc<dyn Tool>
                }
                Err(_) => Arc::clone(tool),
            }
        }
        #[cfg(not(feature = "tools-mcp"))]
        {
            Arc::clone(tool)
        }
    }

    /// Mirror Java `resolveMcpToolByName(toolName, tag)`.
    #[cfg(feature = "tools-mcp")]
    pub async fn resolve_mcp_tool_by_name(
        &self,
        base: &BaseAbilityManager,
        tool_name: &str,
        tag: Option<&str>,
    ) -> Option<Arc<dyn Tool>> {
        // No runner started yet => no registry to resolve against (the same
        // `None` this function already returns for "not found").
        let mgr = crate::global_tool_registry::global()?;
        let guard = mgr.read().await;
        for ability in base.list_all() {
            if let Ability::Mcp(v) = ability {
                let server_id = v
                    .get("server_id")
                    .or_else(|| v.get("serverId"))
                    .and_then(|s| s.as_str())
                    .unwrap_or("");
                let server_name = v
                    .get("server_name")
                    .or_else(|| v.get("serverName"))
                    .and_then(|s| s.as_str())
                    .unwrap_or("");
                if server_id.is_empty() {
                    continue;
                }
                let tool_id = crate::tools::generate_mcp_tool_id(server_id, server_name, tool_name);
                let tool = match tag {
                    Some(t) if !t.trim().is_empty() => {
                        guard.get_tool_with_tag(&tool_id, &[t.to_string()], TagMatchStrategy::All)
                    }
                    _ => guard.get_tool(&tool_id),
                };
                if let Some(t) = tool {
                    return Some(t);
                }
                if let Some(t) = guard.get_mcp_tool(tool_name, server_id) {
                    return Some(t);
                }
            }
        }
        None
    }

    /// Resolve MCP Tasks client for resume-time `getTask` probes. Mirrors Java
    /// `resolveTaskClientCapabilities`. `base` is passed for the by-name lookup.
    #[cfg(feature = "tools-mcp")]
    pub async fn resolve_task_client_capabilities(
        &self,
        base: &BaseAbilityManager,
        tool_name: &str,
        agent_tag: Option<&str>,
    ) -> Option<Arc<dyn McpTaskClientCapabilities>> {
        if tool_name.trim().is_empty() {
            return None;
        }
        let tool = self
            .resolve_mcp_tool_by_name(base, tool_name, agent_tag)
            .await?;
        let mcp_tool = tool.as_mcp_tool()?;
        let client = mcp_tool.client().clone();
        // Prefer the task view carried from the creation point (facade's own
        // task impl); fall back to wrapping the erased client.
        Some(
            mcp_tool
                .task_client()
                .cloned()
                .unwrap_or_else(|| Arc::new(McpTaskClient::new(client))),
        )
    }

    /// The MCP branch of a single-tool dispatch. Matches Java
    /// `executeSingleToolCall(toolCall, session, tag, ctx)` for the MCP path;
    /// the caller (manager) resolves `ability` before routing here.
    pub async fn execute_single_tool_call(
        &self,
        base: &BaseAbilityManager,
        tool_call: &ToolCall,
        tool_args: &Value,
        session: Option<&Session>,
        tag: Option<&str>,
        invoke_kwargs: &AsyncTaskKwargs,
        ability: Option<&Ability>,
    ) -> ToolExecutionEntry {
        self.execute_single_tool_call_detailed(
            base,
            tool_call,
            tool_args,
            session,
            tag,
            invoke_kwargs,
            ability,
        )
        .await
        .into()
    }

    /// Like [`Self::execute_single_tool_call`], preserving dispatch status and any execution error.
    pub(crate) async fn execute_single_tool_call_detailed(
        &self,
        base: &BaseAbilityManager,
        tool_call: &ToolCall,
        tool_args: &Value,
        session: Option<&Session>,
        tag: Option<&str>,
        invoke_kwargs: &AsyncTaskKwargs,
        ability: Option<&Ability>,
    ) -> ToolExecutionOutcome {
        let tool_name = tool_call.name.clone();
        match ability {
            Some(Ability::Tool(card)) => {
                self.invoke_registered_tool_detailed(
                    tool_call,
                    tool_args,
                    session,
                    tag,
                    invoke_kwargs,
                    card,
                )
                .await
            }
            Some(Ability::Workflow(_)) => {
                // super wrapper handles workflow non-streaming.
                AbilityManager::execute_single_tool_call(base, tool_call, session, tag)
                    .await
                    .map(Into::into)
                    .unwrap_or_else(|e| {
                        // Mirror Java `DuplexAbilityManager` catch: an
                        // interrupt in the exception chain surfaces as the
                        // tool result (entry with null tool message) so the
                        // loop suspends instead of failing the turn; only a
                        // genuine error becomes an error entry.
                        match unwrap_tool_interrupt(&e) {
                            Some(interrupt) => interrupt_entry(tool_call, interrupt),
                            None => error_outcome(tool_call, e.inner().message()),
                        }
                    })
            }
            Some(Ability::Agent(card)) => {
                // Direct-drive streaming A2A (Java `executeSingleToolCallWithA2a`)
                // when the agent is in the Rust remote-agent registry; otherwise
                // fall back to the Java dispatch path (which materializes the
                // lazy ResourceMgr supplier and mirrors the facade into the
                // registry for the next call). The routing key comes from the
                // shared base helper so the rule cannot drift from the react
                // dispatch branch.
                #[cfg(feature = "a2a_remote")]
                {
                    let agent_id =
                        crate::agent_base::ability::remote_agent_id_for_card(card).to_string();
                    match super::remote_a2a_tool_executor::execute_remote_a2a_streaming_detailed(
                        tool_call,
                        session,
                        &agent_id,
                        invoke_kwargs,
                    )
                    .await
                    {
                        Ok(Some(entry)) => return entry.into(),
                        Ok(None) => {}
                        Err(e) => return agent_error_entry(tool_call, e),
                    }
                }
                #[cfg(not(feature = "a2a_remote"))]
                let _ = card;
                base.execute_single_tool_call_detailed(tool_call, session, tag)
                    .await
                    .map(Into::into)
                    .unwrap_or_else(|e| agent_error_entry(tool_call, e))
            }
            Some(Ability::Mcp(_)) => error_outcome(
                tool_call,
                &format!("MCP server name is not directly executable: {}", tool_name),
            ),
            None => {
                #[cfg(feature = "tools-mcp")]
                if let Some(tool) = self.resolve_mcp_tool_by_name(base, &tool_name, tag).await {
                    return self
                        .invoke_resolved_tool_detailed(
                            tool_call,
                            tool_args,
                            session,
                            invoke_kwargs,
                            tool,
                        )
                        .await;
                }
                if let Some(tool) = get_tool_from_resource_mgr(&tool_name, tag).await {
                    self.invoke_resolved_tool_detailed(
                        tool_call,
                        tool_args,
                        session,
                        invoke_kwargs,
                        tool,
                    )
                    .await
                } else {
                    AbilityManager::execute_single_tool_call(base, tool_call, session, tag)
                        .await
                        .map(Into::into)
                        .unwrap_or_else(|e| match unwrap_tool_interrupt(&e) {
                            Some(interrupt) => interrupt_entry(tool_call, interrupt),
                            None => error_outcome(tool_call, e.inner().message()),
                        })
                }
            }
        }
    }
}

impl Default for DuplexMcpToolAdapter {
    fn default() -> Self {
        Self::new()
    }
}

// --- free-function helpers (moved from manager) -----------------------------

/// Mirror Java `invokeToolDirect`. Non-MCP tools ignore kwargs.
pub async fn invoke_tool_direct(
    tool: &Arc<dyn Tool>,
    tool_args: &Value,
    _session: Option<&Session>,
    kwargs: AsyncTaskKwargs,
) -> Result<Value, BaseError> {
    let inputs = tool_args.clone();
    with_tool_timeout(tool.invoke_timeout(), tool.card().name(), async move {
        #[cfg(feature = "tools-mcp")]
        if let Some(handle) = tool.as_mcp_task_tool() {
            return invoke_mcp_task_tool(handle, inputs, kwargs).await;
        }
        tool.invoke_inner(inputs).await
    })
    .await
}

/// Mirror Java `getToolFromResourceMgr`.
pub async fn get_tool_from_resource_mgr(tool_id: &str, tag: Option<&str>) -> Option<Arc<dyn Tool>> {
    // No runner started yet => nothing to resolve (the `None` this function
    // already returns for "not found").
    let mgr = crate::global_tool_registry::global()?;
    let guard = mgr.read().await;
    match tag {
        Some(t) if !t.trim().is_empty() => {
            guard.get_tool_with_tag(tool_id, &[t.to_string()], TagMatchStrategy::All)
        }
        _ => guard.get_tool(tool_id),
    }
}

fn agent_error_entry(tool_call: &ToolCall, error: AbilityExecutionError) -> ToolExecutionOutcome {
    if let Some(interrupt) = unwrap_tool_interrupt(&error) {
        return interrupt_entry(tool_call, interrupt);
    }
    // 未命中远端注册表也可能走到此处，只有已发出的调用才标为已派发。
    let dispatched = is_cancelled_error(&error.inner)
        || (tool_error_stage(&error.inner).is_some() && tool_error_dispatched(&error.inner));
    ToolExecutionOutcome::failed(
        error.tool_message.content.clone(),
        Some(error.tool_message),
        Arc::new(error.inner),
        dispatched,
    )
}

/// Build an error `ToolExecutionOutcome` (kept here so the adapter can produce it;
/// the manager re-exports for its own catch paths).
pub fn error_entry(tool_call: &ToolCall, msg: &str) -> ToolExecutionEntry {
    error_outcome(tool_call, msg).into()
}

pub(crate) fn error_outcome(tool_call: &ToolCall, msg: &str) -> ToolExecutionOutcome {
    let tool_message = ToolMessage::new(tool_call.id.as_deref().unwrap_or(""), msg);
    let err = crate::common::exception::build_error(
        crate::common::exception::StatusCode::AgentToolExecutionError,
        msg,
    );
    ToolExecutionOutcome::failed(
        Value::String(msg.to_string()),
        Some(tool_message),
        Arc::new(err),
        false,
    )
}

/// Mirror Java `DuplexAbilityManager.unwrapToolInterrupt`: walk the exception
/// chain (`BaseError.source` → ...) for a `ToolInterruptError`. An interrupt
/// must surface as the tool result — not as an error entry — so the ReAct
/// loop suspends on it instead of failing the turn.
fn unwrap_tool_interrupt(err: &AbilityExecutionError) -> Option<&ToolInterruptError> {
    let mut cursor: Option<&(dyn std::error::Error + 'static)> = Some(&err.inner);
    while let Some(current) = cursor {
        if let Some(interrupt) = current.downcast_ref::<ToolInterruptError>() {
            return Some(interrupt);
        }
        cursor = current.source();
    }
    None
}

/// Build the interrupt entry — java `new ToolExecutionOutcome(interruptException,
/// null)`: the interrupt payload becomes the tool result with a null tool
/// message. The result carries a `__tool_interrupt` marker + the
/// `InterruptRequest` / `ToolCall` so a future resume path can recognize and
/// replay it (rust has no interrupt rail wired yet; the entry shape mirrors
/// java's `toolResult instanceof ToolInterruptException` consumer).
fn interrupt_entry(tool_call: &ToolCall, interrupt: &ToolInterruptError) -> ToolExecutionOutcome {
    let mut result = Map::new();
    result.insert("__tool_interrupt".to_string(), Value::Bool(true));
    if let Some(req) = interrupt.request() {
        result.insert(
            "request".to_string(),
            serde_json::to_value(req).unwrap_or(Value::Null),
        );
    }
    if let Some(tc) = interrupt.tool_call() {
        result.insert(
            "tool_call".to_string(),
            serde_json::to_value(tc).unwrap_or(Value::Null),
        );
    }
    let _ = tool_call;
    ToolExecutionOutcome::ok(Value::Object(result), None, true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_base::ability::TOOL_STAGE_DISPATCH_UNKNOWN;
    use crate::common::exception::{build_error, StatusCode};
    use crate::tools::function::LocalFunction;

    #[cfg(feature = "a2a_remote")]
    #[tokio::test]
    async fn remote_failures_preserve_dispatch_and_cancellation_in_both_modes() {
        use crate::agent_base::ability::{RAIL_ERROR_KIND_CANCELLED, RAIL_ERROR_KIND_KEY};
        use crate::agent_base::agent_card::AgentCard;
        use crate::common::exception::build_error_full;
        use crate::duplexagent::ability::remote_a2a_tool_executor::execute_remote_a2a_streaming;
        use crate::duplexagent::duplex_ability_manager::DuplexAbilityManager;
        use crate::remote_agent_access::{
            register_remote_agent, unregister_remote_agent, A2aCapableRemoteAgent,
            RemoteStreamFrame,
        };
        use std::collections::HashMap;
        use std::sync::atomic::{AtomicUsize, Ordering};

        struct Remote {
            streaming: bool,
            calls: AtomicUsize,
        }

        #[async_trait::async_trait]
        impl A2aCapableRemoteAgent for Remote {
            fn agent_id(&self) -> &str {
                "duplex-unconfirmed-action"
            }
            fn is_streaming_enabled(&self) -> bool {
                self.streaming
            }
            async fn invoke(
                &self,
                inputs: HashMap<String, Value>,
                _: f64,
            ) -> Result<HashMap<String, Value>, BaseError> {
                self.calls.fetch_add(1, Ordering::SeqCst);
                if inputs.contains_key("cancel") {
                    return Err(build_error_full(
                        StatusCode::ToolExecutionError,
                        "cancelled",
                        HashMap::new(),
                        Some(serde_json::json!({RAIL_ERROR_KIND_KEY: RAIL_ERROR_KIND_CANCELLED})),
                    ));
                }
                if inputs.contains_key("reject") {
                    return Err(build_error_full(
                        StatusCode::ToolExecutionError,
                        "bad input",
                        HashMap::new(),
                        Some(serde_json::json!({"tool_stage": "validation"})),
                    ));
                }
                Err(build_error(
                    StatusCode::AgentToolExecutionError,
                    "response lost",
                ))
            }
            async fn invoke_streaming(
                &self,
                inputs: HashMap<String, Value>,
                _: futures::channel::mpsc::Sender<RemoteStreamFrame>,
            ) -> Result<HashMap<String, Value>, BaseError> {
                self.invoke(inputs, 0.0).await
            }
            async fn cancel_remote_task(&self, _: &str) -> Result<bool, BaseError> {
                Ok(false)
            }
            async fn stop(&self) -> Result<(), BaseError> {
                Ok(())
            }
        }

        for streaming in [false, true] {
            let remote = Arc::new(Remote {
                streaming,
                calls: AtomicUsize::new(0),
            });
            let id = remote.agent_id();
            let mut manager = DuplexAbilityManager::new();
            // 非流式分支回落到基础管理器，卡片必须在共享前注册。
            manager.add_agent(AgentCard::new(id, id, ""));
            register_remote_agent(id, remote.clone());
            for (args, detail) in [
                ("{}", "response lost"),
                (r#"{"cancel":true}"#, "cancelled"),
                (r#"{"reject":true}"#, "bad input"),
            ] {
                let call = ToolCall::new("call", id, args);
                let calls = std::slice::from_ref(&call);
                let ctx = AgentCallbackContext::new();
                let before = remote.calls.load(Ordering::SeqCst);
                let entries = manager.execute_detailed(&ctx, calls, None, None).await;
                assert_eq!(remote.calls.load(Ordering::SeqCst), before + 1);
                assert_eq!(entries.len(), 1);
                assert_eq!(entries[0].dispatched, detail != "bad input");
                let error = entries[0].execution_error.as_deref().unwrap();
                assert_eq!(is_cancelled_error(error), detail == "cancelled");
                if detail == "response lost" {
                    assert_eq!(tool_error_stage(error), Some(TOOL_STAGE_DISPATCH_UNKNOWN));
                } else {
                    assert_eq!(error.status(), StatusCode::ToolExecutionError);
                    assert_eq!(error.message(), detail);
                }

                let (legacy, prefix) = if streaming {
                    let failure =
                        execute_remote_a2a_streaming(&call, None, id, &AsyncTaskKwargs::default())
                            .await
                            .unwrap_err();
                    (failure, "Agent execution error")
                } else {
                    let failure = manager
                        .base()
                        .execute_single_tool_call(&call, None, None)
                        .await
                        .unwrap_err();
                    (failure, "Remote A2A agent invocation failed")
                };
                let expected = format!("{prefix}: {detail}");
                assert_eq!(legacy.inner.status(), StatusCode::AgentToolExecutionError);
                assert_eq!(legacy.inner.message(), expected);
                assert!(legacy.inner.details().is_none());
                assert_eq!(legacy.tool_message.content, expected);
                assert_eq!(legacy.tool_message.tool_call_id, "call");
                let legacy_entries = manager.execute(&ctx, calls, None, None).await;
                assert_eq!(legacy_entries[0].result, expected);
            }
            unregister_remote_agent(id);
        }
    }

    #[tokio::test]
    async fn resolved_failure_cannot_be_treated_as_an_unstarted_tool() {
        let card = ToolCard::new("action", "action", "fails after dispatch");
        let action = LocalFunction::new(card, |_| {
            Err(build_error(StatusCode::ToolExecutionError, "no response"))
        });
        let call = ToolCall::new("id", "action", "{}");
        let entry = DuplexMcpToolAdapter::new()
            .invoke_resolved_tool_detailed(
                &call,
                &serde_json::json!({}),
                None,
                &AsyncTaskKwargs::default(),
                Arc::new(action),
            )
            .await;
        assert!(entry.dispatched);
        assert_eq!(
            entry.execution_error.as_deref().and_then(tool_error_stage),
            Some(TOOL_STAGE_DISPATCH_UNKNOWN)
        );
        assert!(!error_outcome(&call, "missing").dispatched);
    }
}
