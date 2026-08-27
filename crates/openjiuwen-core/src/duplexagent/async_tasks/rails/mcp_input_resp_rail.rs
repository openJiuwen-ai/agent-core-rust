//! Rust Path C rail: route `submit_mcp_input_resp` (the only MCP input_resp
//! path Java keeps) back to a waiting MCP task. Mirrors Java
//! `com.openjiuwen.core.duplexagent.async.rails.McpInputRespRail`.
//!
//! Rust `AgentRail` hooks are immutable; effects are staged via
//! `rail_writeback` (`stash_inputs` / `stash_extra`), which the
//! `AgentCallbackManager` applies after each rail fires. `run_single_tool_call`
//! honors the staged `_skip_tool` to short-circuit the (virtual) tool dispatch.

use async_trait::async_trait;
use serde_json::{Map, Value};

use crate::duplexagent::async_tasks::api::mcp_async_task_contracts::McpAsyncTaskContracts;
use crate::duplexagent::async_tasks::api::mcp_async_task_prompt_config::McpAsyncTaskPromptConfig;
use crate::duplexagent::async_tasks::input::{
    mcp_input_resp_json_util, mcp_pending_input_registry::McpPendingInputRegistry,
    mcp_pending_input_snapshot::McpPendingInputSnapshot,
};
use crate::duplexagent::async_tasks::runner::mcp_async_task_prompt_builder as prompt_builder;
use crate::duplexagent::base::duplex_host_agent::DuplexHostAgent;
use crate::duplexagent::schema::keys::PendingRemoteDelegationKeys;
use crate::foundation::tool::mcp::task::elicit::requested_schema;
use crate::foundation::tool::tool_card::ToolCard;
use crate::session::agent_session::AgentSessionApi;
use crate::single_agent::rail::{AgentCallbackContext, AgentRail, ModelCallInputs, ToolCallInputs};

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
        let tool_json =
            serde_json::to_value(Self::submit_mcp_input_resp_tool_card()).unwrap_or(Value::Null);
        let mut tools = inputs.tools.take().unwrap_or_default();
        if !tools.iter().any(|t| {
            t.get("name").and_then(|n| n.as_str())
                == Some(McpAsyncTaskContracts::SUBMIT_MCP_INPUT_RESP_TOOL)
        }) {
            tools.push(tool_json);
        }
        inputs.tools = Some(tools);

        // Inject the resume hint on the first non-iteration model call.
        let iteration = ctx
            .extra
            .get("llm_iteration")
            .and_then(|v| v.as_u64())
            .unwrap_or(1);
        if iteration == 1 {
            let opens = registry.list_open_by_session_id(session_id);
            if opens.len() == 1 {
                let pending = &opens[0];
                let schema = requested_schema(pending.elicit());
                let message = pending.elicit().message.trim();
                let snapshot = McpPendingInputSnapshot::new(
                    pending.mcp_task_id(),
                    pending.correlation_id(),
                    mcp_input_resp_json_util::build_example_content_json(&schema),
                    message,
                    serde_json::to_string(&schema).unwrap_or_else(|_| "{}".to_string()),
                );
                let hint = prompt_builder::build_delegate_resume_hint(
                    &McpAsyncTaskPromptConfig::default(),
                    &snapshot,
                );
                inputs.messages.push(serde_json::json!({
                    "role": "system",
                    "content": hint,
                }));
            }
        }
        crate::single_agent::rail_writeback::stash_inputs(
            serde_json::to_value(&inputs).unwrap_or(Value::Null),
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
        if session_id.is_empty() || !Self::is_delegate_session(session_id) {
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
                match mcp_input_resp_json_util::parse_content_object(
                    inputs.tool_args.get("content").unwrap_or(&Value::Null),
                ) {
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
                        match mcp_input_resp_json_util::try_complete_pending(
                            &Value::Object(input_resp),
                            session_id,
                        ) {
                            Some(_) => {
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
                            None => Self::apply_skip_tool(
                                ctx,
                                inputs,
                                &resume_rejected_tool_result("续答任务不存在或已完成"),
                            ),
                        }
                    }
                    None => Self::apply_skip_tool(
                        ctx,
                        inputs,
                        &resume_rejected_tool_result(
                            "content 必须为符合 requestedSchema 的 object",
                        ),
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
                    &resume_rejected_tool_result(
                        "本 session 存在多条等待续答的 MCP 任务，无法路由",
                    ),
                );
            }
        }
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
        if let Some(call) = ctx.inputs.get("tool_call").and_then(|v| v.as_str()) {
            updated.tool_msg = Some(serde_json::json!({
                "tool_call_id": call,
                "content": output,
            }));
        }
        crate::single_agent::rail_writeback::stash_inputs(
            serde_json::to_value(&updated).unwrap_or(Value::Null),
        );
        let mut extra = Map::new();
        extra.insert("_skip_tool".to_string(), Value::Bool(true));
        crate::single_agent::rail_writeback::stash_extra(
            extra.into_iter().map(|(k, v)| (k, v)).collect(),
        );
    }
}

fn resume_rejected_tool_result(reason: &str) -> Value {
    let mut m = Map::new();
    m.insert("output".into(), Value::String(reason.to_string()));
    m.insert("result_type".into(), Value::String("answer".into()));
    Value::Object(m)
}
