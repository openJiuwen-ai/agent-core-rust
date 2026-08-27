//! Rust Path C rail: route `submit_mcp_input_resp` (the only MCP input_resp
//! path Java keeps) back to a waiting MCP task. Mirrors Java
//! `com.openjiuwen.core.duplexagent.async.rails.McpInputRespRail`.
//!
//! Rust `AgentRail` hooks are immutable; effects are staged via
//! `rail_writeback` (`stash_inputs` / `stash_extra`), which the
//! `AgentCallbackManager` applies after each rail fires. `run_single_tool_call`
//! honors the staged `_skip_tool` to short-circuit the (virtual) tool dispatch.

use std::collections::HashMap;
use std::sync::Arc;

use async_trait::async_trait;
use serde_json::{Map, Value};

use crate::duplexagent::async_tasks::api::mcp_async_task_contracts::McpAsyncTaskContracts;
use crate::duplexagent::async_tasks::api::mcp_async_task_prompt_config::McpAsyncTaskPromptConfig;
use crate::duplexagent::async_tasks::input::{
    mcp_input_resp_completion::McpInputRespCompletion,
    mcp_input_resp_json_util, mcp_pending_input_registry::{McpPendingInputRegistry, PendingMcpInput},
    mcp_pending_input_snapshot::McpPendingInputSnapshot,
};
use crate::duplexagent::async_tasks::runner::mcp_async_task_context::McpAsyncTaskContext;
use crate::duplexagent::async_tasks::runner::mcp_async_task_prompt_builder as prompt_builder;
use crate::duplexagent::delegation::background_delegation_event_publisher::BackgroundDelegationEventPublisher;
use crate::duplexagent::duplex_ability_manager::DuplexAbilityManager;
use crate::duplexagent::schema::async_delegation_bridge::{
    default_registry as delegation_default_registry, AsyncDelegationBridge,
};
use crate::duplexagent::schema::deferred_a2a_handoff_settle;
use crate::duplexagent::schema::keys::PendingRemoteDelegationKeys;
use crate::foundation::tool::mcp::task::elicit::requested_schema;
use crate::foundation::tool::mcp::task::McpTaskClientCapabilities;
use crate::foundation::tool::tool_card::ToolCard;
use crate::session::agent_session::AgentSessionApi;
use crate::single_agent::rail::{
    AgentCallbackContext, AgentRail, ModelCallInputs, ToolCallInputs,
};
use crate::single_agent::rail_writeback::{self, RailWriteback};

/// Priority 12 (matches Java `setPriority(12)`).
pub struct McpInputRespRail;

impl Default for McpInputRespRail {
    fn default() -> Self {
        Self
    }
}

impl McpInputRespRail {
    fn is_delegate_session(session_id: &str) -> bool {
        session_id.contains(PendingRemoteDelegationKeys::DELEGATE_SESSION_INFIX)
    }

    fn as_agent_session<'a>(ctx: &'a AgentCallbackContext<'a>) -> Option<&'a AgentSessionApi> {
        ctx.session.and_then(|s| s.as_agent_session_api())
    }

    fn submit_mcp_input_resp_tool_card() -> ToolCard {
        let mut content = Map::new();
        content.insert("type".into(), Value::String("object".into()));
        content.insert("additionalProperties".into(), Value::Bool(true));
        content.insert(
            "description".into(),
            Value::String("Fields matching requestedSchema in the resume hint".into()),
        );
        let mut properties = Map::new();
        properties.insert("content".into(), Value::Object(content));
        let mut parameters = Map::new();
        parameters.insert("type".into(), Value::String("object".into()));
        parameters.insert("properties".into(), Value::Object(properties));
        parameters.insert("required".into(), serde_json::json!(["content"]));
        ToolCard::new(
            "",
            McpAsyncTaskContracts::SUBMIT_MCP_INPUT_RESP_TOOL,
            "Submit structured input to a waiting MCP async task (input_required resume). \
             content must match requestedSchema from the resume hint.",
        )
        .with_params(Value::Object(parameters))
    }
}

#[async_trait]
impl AgentRail for McpInputRespRail {
    fn priority(&self) -> i32 {
        12
    }

    async fn before_model_call(&self, ctx: &AgentCallbackContext<'_>) {
        if crate::duplexagent::schema::react_round_context::is_background_completion_round() {
            return;
        }
        let Some(session) = Self::as_agent_session(ctx) else {
            return;
        };
        let session_id = session.session_id();
        if session_id.is_empty() || !Self::is_delegate_session(session_id) {
            return;
        }
        let registry = McpPendingInputRegistry::instance();
        if !registry.has_waiting_for_session(session_id) {
            return;
        }
        let Ok(mut inputs) = serde_json::from_value::<ModelCallInputs>(ctx.inputs.clone()) else {
            return;
        };
        // Inject the ephemeral tool (idempotent).
        let tool_json = serde_json::to_value(Self::submit_mcp_input_resp_tool_card())
            .unwrap_or(Value::Null);
        let mut tools = inputs.tools.take().unwrap_or_default();
        if !tools
            .iter()
            .any(|t| t.get("name").and_then(|n| n.as_str()) == Some(McpAsyncTaskContracts::SUBMIT_MCP_INPUT_RESP_TOOL))
        {
            tools.push(tool_json);
            log::info!(
                "[MCP-RESUME-HINT] exposed ephemeral tool {}",
                McpAsyncTaskContracts::SUBMIT_MCP_INPUT_RESP_TOOL,
            );
        }
        inputs.tools = Some(tools);

        if resume_hint_already_injected(ctx) {
            rail_writeback::stash_inputs(serde_json::to_value(&inputs).unwrap_or(Value::Null));
            return;
        }

        // Inject the resume hint on the first model call only (java `llm_iteration`).
        let iteration = ctx
            .extra
            .get("llm_iteration")
            .and_then(|v| v.as_u64())
            .unwrap_or(1);
        if iteration != 1 {
            rail_writeback::stash_inputs(serde_json::to_value(&inputs).unwrap_or(Value::Null));
            return;
        }
        let opens = registry.list_open_by_session_id(session_id);
        if opens.len() != 1 {
            rail_writeback::stash_inputs(serde_json::to_value(&inputs).unwrap_or(Value::Null));
            return;
        }
        let pending = &opens[0];
        let schema = requested_schema(pending.elicit());
        let snapshot = build_snapshot(pending, &schema);
        let prompt_config = resolve_prompt_config(ctx);
        let hint = prompt_builder::build_delegate_resume_hint(&prompt_config, &snapshot);
        inputs.messages.push(serde_json::json!({
            "role": "system",
            "content": hint,
        }));
        rail_writeback::stash_inputs(serde_json::to_value(&inputs).unwrap_or(Value::Null));
        rail_writeback::stash_extra(HashMap::from([(
            McpAsyncTaskContracts::MCP_RESUME_HINT_INJECTED.to_string(),
            Value::Bool(true),
        )]));
        log::info!(
            "[MCP-RESUME-HINT] injected sessionId={}, mcpTaskId={}, correlationId={}",
            session_id,
            snapshot.mcp_task_id,
            snapshot.correlation_id,
        );
    }

    async fn before_tool_call(&self, ctx: &AgentCallbackContext<'_>) {
        let Ok(inputs) = serde_json::from_value::<ToolCallInputs>(ctx.inputs.clone()) else {
            return;
        };
        if inputs.tool_name != McpAsyncTaskContracts::SUBMIT_MCP_INPUT_RESP_TOOL {
            return;
        }
        let Some(session) = Self::as_agent_session(ctx) else {
            return;
        };
        let session_id = session.session_id();
        if session_id.is_empty() {
            return;
        }
        let registry = McpPendingInputRegistry::instance();
        let opens = registry.list_open_by_session_id(session_id);
        match opens.len() {
            0 => {
                Self::apply_skip_tool(
                    ctx,
                    inputs,
                    &resume_rejected_tool_result("本 session 没有等待续答的 MCP 任务"),
                );
            }
            1 => {
                let pending = &opens[0];
                let content_arg = inputs
                    .tool_args
                    .as_object()
                    .and_then(|m| m.get("content"))
                    .unwrap_or(&Value::Null);
                match mcp_input_resp_json_util::parse_content_object(content_arg) {
                    Some(content) => {
                        let schema = requested_schema(pending.elicit());
                        let missing =
                            mcp_input_resp_json_util::missing_required_keys(&schema, &content);
                        if !missing.is_empty() {
                            log::warn!(
                                "[MCP-INPUT-RESP] missing required fields taskId={}, missing={}",
                                pending.mcp_task_id(),
                                missing.join(",")
                            );
                            Self::apply_skip_tool(
                                ctx,
                                inputs,
                                &resume_rejected_tool_result(&format!(
                                    "content 缺少 requestedSchema 必填字段: {}",
                                    missing.join(", ")
                                )),
                            );
                            return;
                        }
                        let mut input_resp = Map::new();
                        input_resp.insert(
                            "mcp_task_id".to_string(),
                            Value::String(pending.mcp_task_id().to_string()),
                        );
                        input_resp.insert(
                            "correlation_id".to_string(),
                            Value::String(pending.correlation_id().to_string()),
                        );
                        input_resp.insert("content".to_string(), Value::Object(content));
                        let task_client =
                            resolve_task_client(ctx, pending.originating_tool_name()).await;
                        match mcp_input_resp_json_util::try_complete_pending(
                            &Value::Object(input_resp),
                            session_id,
                            task_client.as_deref(),
                        )
                        .await
                        {
                            McpInputRespCompletion::Success(_) => {
                                let mut result = Map::new();
                                result.insert(
                                    "output".to_string(),
                                    Value::String(format!(
                                        "已将用户回复送回 MCP 任务 {}",
                                        pending.mcp_task_id()
                                    )),
                                );
                                result.insert(
                                    "result_type".to_string(),
                                    Value::String("answer".to_string()),
                                );
                                result.insert(
                                    "mcp_task_id".to_string(),
                                    Value::String(pending.mcp_task_id().to_string()),
                                );
                                Self::apply_skip_tool(ctx, inputs, &Value::Object(result));
                                log::info!(
                                    "[MCP-INPUT-RESP] routed taskId={}, correlationId={}",
                                    pending.mcp_task_id(),
                                    pending.correlation_id()
                                );
                            }
                            McpInputRespCompletion::Rejected(reason) => {
                                Self::apply_skip_tool(
                                    ctx,
                                    inputs,
                                    &resume_rejected_tool_result(&reason),
                                );
                                log::warn!(
                                    "[MCP-INPUT-RESP] rejected taskId={}, reason={}",
                                    pending.mcp_task_id(),
                                    reason,
                                );
                            }
                            McpInputRespCompletion::NoMatch => return,
                        }
                    }
                    None => Self::apply_skip_tool(
                        ctx,
                        inputs,
                        &resume_rejected_tool_result("content 必须为符合 requestedSchema 的 object"),
                    ),
                }
            }
            _ => {
                log::warn!(
                    "[MCP-INPUT-RESP] multiple open pending sessionId={}, count={}",
                    session_id,
                    opens.len()
                );
                Self::apply_skip_tool(
                    ctx,
                    inputs,
                    &resume_rejected_tool_result("本 session 存在多条等待续答的 MCP 任务，无法路由"),
                );
            }
        }
    }

    async fn after_tool_call(&self, ctx: &AgentCallbackContext<'_>) {
        let Ok(inputs) = serde_json::from_value::<ToolCallInputs>(ctx.inputs.clone()) else {
            return;
        };
        if inputs.tool_name != McpAsyncTaskContracts::SUBMIT_MCP_INPUT_RESP_TOOL {
            return;
        }
        let Some(session) = Self::as_agent_session(ctx) else {
            return;
        };
        let session_id = session.session_id();
        if session_id.is_empty() || !Self::is_delegate_session(session_id) {
            return;
        }
        let Some(result) = inputs.tool_result.as_ref().and_then(|v| v.as_object()) else {
            return;
        };
        let output = result
            .get("output")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        if !output.contains("已将用户回复送回 MCP 任务") {
            return;
        }
        let mcp_task_id = result
            .get("mcp_task_id")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty());
        let Some(mcp_task_id) = mcp_task_id else {
            return;
        };
        let a2a_task_id = deferred_a2a_handoff_settle::current_a2a_task_id();
        let Some(a2a_task_id) = a2a_task_id.filter(|s| !s.trim().is_empty()) else {
            return;
        };
        deferred_a2a_handoff_settle::register(&a2a_task_id);
        refresh_delegation_bridge_a2a_task_id(mcp_task_id, session_id, &a2a_task_id);
        if let Some(ctx_live) = McpAsyncTaskContext::find_live_context(Some(mcp_task_id)) {
            ctx_live
                .refresh_delegation_a2a_task_id(Some(a2a_task_id.clone()))
                .await;
        }
        let mut handoff = BackgroundDelegationEventPublisher::handoff_force_finish_result();
        handoff.insert(
            "output".into(),
            Value::String("已提交用户选择，任务继续执行中。".to_string()),
        );
        handoff.insert("_force_finish".into(), Value::Bool(true));
        let call_id = rail_writeback::call_id_from_inputs(&ctx.inputs);
        rail_writeback::stash_for_call(
            call_id,
            RailWriteback {
                force_finish: Some(Value::Object(handoff)),
                ..Default::default()
            },
        );
        log::info!(
            "[MCP-RESUME-A2A-HANDOFF] registered deferred settle a2aTaskId={}, mcpTaskId={}",
            a2a_task_id,
            mcp_task_id
        );
    }
}

impl McpInputRespRail {
    /// Stage the `_skip_tool` short-circuit + tool result/msg so
    /// `run_single_tool_call` returns it instead of dispatching.
    fn apply_skip_tool(
        ctx: &AgentCallbackContext<'_>,
        _inputs: ToolCallInputs,
        tool_result: &Value,
    ) {
        let output = tool_result
            .as_object()
            .and_then(|m| m.get("output"))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let mut tool_msg = Map::new();
        tool_msg.insert("tool_call_id".into(), serde_json::json!(null));
        tool_msg.insert("content".into(), Value::String(output.to_string()));
        let mut updated = ToolCallInputs {
            tool_call: None,
            tool_name: McpAsyncTaskContracts::SUBMIT_MCP_INPUT_RESP_TOOL.to_string(),
            tool_args: Value::Object(Map::new()),
            tool_result: Some(tool_result.clone()),
            tool_msg: Some(Value::Object(tool_msg)),
        };
        if let Some(call) = ctx
            .inputs
            .get("tool_call")
            .and_then(|v| v.as_str())
        {
            updated.tool_msg = Some(serde_json::json!({
                "tool_call_id": call,
                "content": output,
            }));
        }
        crate::single_agent::rail_writeback::stash_inputs(
            serde_json::to_value(&updated).unwrap_or(Value::Null),
        );
        let mut extra = Map::new();
        extra.insert(
            "_skip_tool".to_string(),
            Value::Bool(true),
        );
        crate::single_agent::rail_writeback::stash_extra(
            extra
                .into_iter()
                .map(|(k, v)| (k, v))
                .collect(),
        );
    }
}

fn resume_hint_already_injected(ctx: &AgentCallbackContext<'_>) -> bool {
    ctx.extra
        .get(McpAsyncTaskContracts::MCP_RESUME_HINT_INJECTED)
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
}

fn resolve_prompt_config(ctx: &AgentCallbackContext<'_>) -> McpAsyncTaskPromptConfig {
    let Some(host) = ctx.agent.and_then(|a| a.as_duplex_host_agent()) else {
        return McpAsyncTaskPromptConfig::default();
    };
    let Some(manager) = host
        .get_ability_manager()
        .as_any()
        .downcast_ref::<DuplexAbilityManager>()
    else {
        return McpAsyncTaskPromptConfig::default();
    };
    manager.get_mcp_async_task_prompt_config().clone()
}

fn build_snapshot(pending: &PendingMcpInput, schema: &Value) -> McpPendingInputSnapshot {
    let message = pending.elicit().message.trim();
    McpPendingInputSnapshot::new(
        pending.mcp_task_id(),
        pending.correlation_id(),
        mcp_input_resp_json_util::build_example_content_json(schema),
        message,
        mcp_input_resp_json_util::to_json(schema),
    )
}

fn resume_rejected_tool_result(reason: &str) -> Value {
    let mut m = Map::new();
    m.insert("output".into(), Value::String(reason.to_string()));
    m.insert("result_type".into(), Value::String("answer".into()));
    Value::Object(m)
}

async fn resolve_task_client(
    ctx: &AgentCallbackContext<'_>,
    tool_name: &str,
) -> Option<Arc<dyn McpTaskClientCapabilities>> {
    let host = ctx.agent?.as_duplex_host_agent()?;
    let manager = host
        .get_ability_manager()
        .as_any()
        .downcast_ref::<DuplexAbilityManager>()?;
    let agent_tag = Some(host.get_card().name());
    let resolved = if tool_name.trim().is_empty() {
        "uiagent_action"
    } else {
        tool_name
    };
    manager
        .resolve_task_client_capabilities(resolved, agent_tag)
        .await
}

fn refresh_delegation_bridge_a2a_task_id(
    mcp_task_id: &str,
    delegate_session_id: &str,
    a2a_task_id: &str,
) {
    let registry = delegation_default_registry();
    let existing = registry
        .get_by_mcp_task_id(mcp_task_id)
        .or_else(|| registry.get_by_delegate_session_id(delegate_session_id));
    let Some(existing) = existing else {
        return;
    };
    registry.register(&AsyncDelegationBridge {
        sa_session_id: existing.sa_session_id.clone(),
        delegate_session_id: existing.delegate_session_id.clone(),
        remote_agent_id: existing.remote_agent_id.clone(),
        a2a_task_id: Some(a2a_task_id.to_string()),
        mcp_task_id: Some(mcp_task_id.to_string()),
        delegate_call_id: existing.delegate_call_id.clone(),
    });
}
