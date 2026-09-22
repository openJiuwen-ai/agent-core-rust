//! Rust Path C rail: route `submit_mcp_input_resp` (the only MCP input_resp
//! path Java keeps) back to a waiting MCP task. Mirrors Java
//! `com.openjiuwen.core.duplexagent.async.rails.McpInputRespRail`.
//!
//! Rust `AgentRail` hooks are immutable; effects are staged via
//! `rail_writeback` (`stash_inputs` / `stash_extra`), which the
//! `AgentCallbackManager` applies after each rail fires. `run_single_tool_call`
//! honors the staged `_skip_tool` to short-circuit the (virtual) tool dispatch.
//!
//! `after_tool_call` fires after a *successful* resume and mirrors Java's
//! post-resume handoff: register a deferred A2A settle slot, re-point the
//! MCP↔A2A bridge + live task context at the current A2A task id, and
//! force-finish the host turn with the handoff payload — so barge /
//! multi-window routing keeps following the resumed stream.

use async_trait::async_trait;
use serde_json::{Map, Value};
use std::sync::Arc;

use crate::duplexagent::async_tasks::api::mcp_async_task_contracts::McpAsyncTaskContracts;
use crate::duplexagent::async_tasks::input::mcp_input_resp_completion::McpInputRespCompletion;
use crate::duplexagent::async_tasks::input::{
    mcp_input_resp_json_util, mcp_pending_input_registry::McpPendingInputRegistry,
    mcp_pending_input_snapshot::McpPendingInputSnapshot,
};
use crate::duplexagent::async_tasks::runner::mcp_async_task_context::McpAsyncTaskContext;
use crate::duplexagent::async_tasks::runner::mcp_async_task_prompt_builder as prompt_builder;
use crate::duplexagent::duplex_ability_manager::DuplexAbilityManager;
use crate::duplexagent::duplex_async_delegation_handoff::DuplexAsyncDelegationHandoff;
use crate::duplexagent::duplex_delegation_session::DuplexDelegationSession;
use crate::duplexagent::schema::pending_remote_delegation_keys::PendingRemoteDelegationKeys;
use crate::foundation::tool::mcp::task::mcp_elicit_support::requested_schema;
use crate::foundation::tool::mcp::task::McpTaskClientCapabilities;
use crate::foundation::tool::tool_card::ToolCard;
use crate::session::agent_session::AgentSessionApi;
use crate::single_agent::rail::{AgentCallbackContext, AgentRail, ModelCallInputs, ToolCallInputs};
use crate::single_agent::rail_writeback as writeback;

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

    /// Mirrors Java `McpInputRespRail.resolveTaskClient` — resolves the MCP
    /// Tasks client from the duplex ability manager by the pending tool name.
    async fn resolve_task_client(
        ctx: &AgentCallbackContext<'_>,
        tool_name: &str,
    ) -> Option<Arc<dyn McpTaskClientCapabilities>> {
        let host = ctx.agent?.as_duplex_host_agent()?;
        let manager = host
            .get_ability_manager()
            .as_any()
            .downcast_ref::<DuplexAbilityManager>()?;
        let agent_tag = host.get_card().name();
        // Java: toolName null/blank → "uiagent_action".
        let resolved_tool = if tool_name.trim().is_empty() {
            "uiagent_action"
        } else {
            tool_name
        };
        manager
            .resolve_task_client_capabilities(resolved_tool, Some(agent_tag))
            .await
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

        // Inject the resume hint once per resume chain. Mirrors the Java
        // double guard in `McpInputRespRail`: the `MCP_RESUME_HINT_INJECTED`
        // extra flag AND `llm_iteration == 1` (the flag survives the first
        // model call of iteration 1, so a re-entry on the same iteration does
        // not inject twice). Rails hold `&ctx`, so the flag is written back
        // through the rail-extra writeback (`stash_extra`), which the react
        // loop merges onto the next dispatch's `ctx.extra`.
        let extra = &ctx.extra;
        if extra
            .get(McpAsyncTaskContracts::MCP_RESUME_HINT_INJECTED)
            .and_then(serde_json::Value::as_bool)
            == Some(true)
        {
            return;
        }
        let iteration = extra
            .get("llm_iteration")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(1);
        if iteration != 1 {
            return;
        }
        let opens = registry.list_open_by_session_id(session_id);
        if opens.len() == 1 {
            let pending = &opens[0];
            let schema = requested_schema(pending.elicit());
            // Java snapshot carries the raw elicit message (untrimmed).
            let message = pending.elicit().message.as_str();
            let snapshot = McpPendingInputSnapshot::new(
                pending.mcp_task_id(),
                pending.correlation_id(),
                mcp_input_resp_json_util::build_example_content_json(&schema),
                message,
                serde_json::to_string(&schema).unwrap_or_else(|_| "{}".to_string()),
            );
            // Host config when available (demo `setDelegateResumeHintTemplate`
            // flows through the JNI native into the ability-manager config);
            // default otherwise.
            let prompt_config = ctx
                .agent
                .and_then(|a| a.as_duplex_host_agent())
                .map(|host| host.get_mcp_async_task_prompt_config())
                .unwrap_or_default();
            let hint = prompt_builder::build_delegate_resume_hint(&prompt_config, &snapshot);
            inputs.messages.push(serde_json::json!({
                "role": "system",
                "content": hint,
            }));
            crate::single_agent::rail_writeback::stash_extra(std::collections::HashMap::from([(
                McpAsyncTaskContracts::MCP_RESUME_HINT_INJECTED.to_string(),
                serde_json::Value::Bool(true),
            )]));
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
        // Java `beforeToolCall` routes the virtual tool for ANY session (only
        // the pending lookup is session-scoped) — no delegate guard here.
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
                // Java `parseToolArgsMap`: the tool args may be a JSON string.
                let tool_args = match &inputs.tool_args {
                    Value::Object(m) => m.clone(),
                    Value::String(raw) if !raw.trim().is_empty() => {
                        serde_json::from_str::<Value>(raw)
                            .ok()
                            .and_then(|v| v.as_object().cloned())
                            .unwrap_or_default()
                    }
                    _ => Map::new(),
                };
                match mcp_input_resp_json_util::parse_content_object(
                    tool_args.get("content").unwrap_or(&Value::Null),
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
                        let client =
                            Self::resolve_task_client(ctx, pending.originating_tool_name()).await;
                        match mcp_input_resp_json_util::try_complete_pending(
                            &Value::Object(input_resp),
                            session_id,
                            client.as_deref(),
                        )
                        .await
                        {
                            McpInputRespCompletion::Rejected(reason) => {
                                log::warn!(
                                    "[MCP-INPUT-RESP] rejected taskId={}, reason={}",
                                    pending.mcp_task_id(),
                                    reason
                                );
                                Self::apply_skip_tool(
                                    ctx,
                                    inputs,
                                    &resume_rejected_tool_result(&reason),
                                );
                            }
                            McpInputRespCompletion::NoMatch => {
                                // Java returns silently on no-match (pending
                                // vanished / mismatched — a rare race); the
                                // virtual tool call proceeds normally.
                            }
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
        if session_id.is_empty() || !Self::is_delegate_session(&session_id) {
            return;
        }
        // Only act on a *successful* route: `before_tool_call` builds the
        // `output == "已将用户回复送回 MCP 任务 ..."` tool result for a
        // completed resume. Rejections / missing fields never reach here.
        let Some(tool_result) = inputs.tool_result.as_ref() else {
            return;
        };
        let output = tool_result
            .get("output")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        if !output.contains("已将用户回复送回 MCP 任务") {
            return;
        }
        // Java `stringField`: null-only check — a blank id still proceeds.
        let Some(mcp_task_id) = tool_result.get("mcp_task_id") else {
            return;
        };
        let mcp_task_id = match mcp_task_id {
            Value::String(v) => v.clone(),
            other => other.to_string(),
        };
        // Mirrors Java afterToolCall: resolve the current A2A task id (task-
        // local + host-task fallback); without one there is nothing to settle.
        let Some(a2a_task_id) = DuplexAsyncDelegationHandoff::current_a2a_task_id() else {
            return;
        };
        if a2a_task_id.trim().is_empty() {
            return;
        }

        // 1) DeferredA2aHandoffSettle.register(a2aTaskId) — a deferred settle
        //    slot keeps the stream open until the MCP task completes.
        DuplexAsyncDelegationHandoff::register_deferred_settle(&a2a_task_id);

        // 2) refreshDelegationBridgeA2aTaskId(mcpTaskId, delegateSessionId,
        //    a2aTaskId) — re-point the MCP↔A2A bridge at the current task so
        //    barge / multi-window routing follows this stream.
        DuplexAsyncDelegationHandoff::refresh_bridge_a2a_task_id(
            &mcp_task_id,
            &session_id,
            &a2a_task_id,
        );

        // 3) McpAsyncTaskOperations.refreshDelegationA2aTaskId — rebound the
        //    live task context's delegation bridge to the current A2A id.
        if let Some(live) = McpAsyncTaskContext::find_live_context(Some(&mcp_task_id)) {
            live.refresh_delegation_a2a_task_id(Some(a2a_task_id.clone()))
                .await;
        }

        // 4) ctx.requestForceFinish(handoff) — the host turn must exit now
        //    with a handoff payload (deferred settle waits for U*).
        //
        // Rust rail hooks receive `&ctx` (not `&mut`), so the force-finish is
        // staged on the rail-writeback channel for `apply_to_tool_ctx` /
        // `take_parent_force_finish` to consume. A non-blank call id keeps the
        // writeback in the per-call slot (`by_call`) — it then also lands in
        // `parent_force_finish`, never in the model-call slot (an empty id
        // would mirror there and risk a stale re-fire on the next model call).
        let mut handoff = DuplexDelegationSession::handoff_force_finish_result();
        handoff.insert(
            "output".to_string(),
            Value::String("已提交用户选择，任务继续执行中。".to_string()),
        );
        handoff.insert("_force_finish".to_string(), Value::Bool(true));
        let mut call_id = writeback::call_id_from_inputs(&ctx.inputs);
        if call_id.is_empty() {
            // `apply_skip_tool` nulls `tool_call` on the staged inputs; the
            // original id survives only on `tool_msg.tool_call_id`.
            call_id = ctx
                .inputs
                .get("tool_msg")
                .and_then(|tm| tm.get("tool_call_id"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
        }
        writeback::stash_for_call(
            call_id,
            writeback::RailWriteback {
                force_finish: Some(Value::Object(handoff)),
                suppress_tool_result: false,
                extra: std::collections::HashMap::new(),
                tool_result: None,
                tool_msg: None,
                inputs: None,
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
        inputs: ToolCallInputs,
        tool_result: &Value,
    ) {
        let output = tool_result
            .as_object()
            .and_then(|m| m.get("output"))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let mut updated = ToolCallInputs {
            tool_call: None,
            tool_name: McpAsyncTaskContracts::SUBMIT_MCP_INPUT_RESP_TOOL.to_string(),
            tool_args: Value::Object(Map::new()),
            tool_result: Some(tool_result.clone()),
            tool_msg: None,
        };
        // Java `applySkipToolWithToolMsg`: the ToolMessage is staged only when
        // the tool call carries a non-blank id (blank id -> no tool_msg).
        if let Some(cid) = inputs
            .tool_call
            .as_ref()
            .and_then(|v| v.get("id"))
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
        {
            updated.tool_msg = Some(serde_json::json!({
                "tool_call_id": cid,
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::duplexagent::schema::async_delegation_bridge::AsyncDelegationBridge;
    use crate::duplexagent::schema::async_delegation_bridge_registry;
    use crate::duplexagent::schema::deferred_a2a_handoff_settle as settle;

    const DELEGATE_SID: &str = "sa-1:delegate:agent-9";

    /// Build a context whose session reference is `Some` for the duration of
    /// the caller's scope. The rail reads session via `ctx.session`; the
    /// returned session guard must outlive the ctx.
    fn delegate_session() -> AgentSessionApi {
        AgentSessionApi::with_id(Some(DELEGATE_SID))
    }

    fn success_inputs() -> Value {
        serde_json::json!({
            "tool_name": McpAsyncTaskContracts::SUBMIT_MCP_INPUT_RESP_TOOL,
            "tool_args": {"content": {"text": "hi"}},
            "tool_call": {"id": "call-1", "name": McpAsyncTaskContracts::SUBMIT_MCP_INPUT_RESP_TOOL, "arguments": "{}"},
            "tool_result": {
                "output": "已将用户回复送回 MCP 任务 t1",
                "result_type": "answer",
                "mcp_task_id": "t1"
            },
            "tool_msg": {"tool_call_id": "call-1", "content": "已将用户回复送回 MCP 任务 t1"}
        })
    }

    fn register_test_bridge(mcp_task_id: &str, a2a_task_id: &str) {
        let registry = async_delegation_bridge_registry::default_registry();
        let bridge = AsyncDelegationBridge {
            sa_session_id: Some("sa-1".to_string()),
            delegate_session_id: Some(DELEGATE_SID.to_string()),
            remote_agent_id: Some("agent-9".to_string()),
            a2a_task_id: Some(a2a_task_id.to_string()),
            mcp_task_id: Some(mcp_task_id.to_string()),
            delegate_call_id: Some("call-1".to_string()),
        };
        registry.register(&bridge);
    }

    #[tokio::test]
    #[serial_test::serial(duplex_handoff_globals)]
    async fn after_tool_call_empty_tools_is_noop() {
        // A rail firing for an unrelated tool / no tool result must not touch
        // the settle registry, bridge, or force-finish channel.
        let mut ctx = AgentCallbackContext::new();
        ctx.inputs = serde_json::json!({
            "tool_name": "unrelated_tool",
            "tool_args": {},
        });
        settle::clear_all();
        McpInputRespRail.after_tool_call(&ctx).await;
        assert!(
            writeback::take_parent_force_finish().is_none(),
            "no force-finish for a non-resume tool"
        );
    }

    #[tokio::test]
    #[serial_test::serial(duplex_handoff_globals)]
    async fn after_tool_call_rejected_result_is_noop() {
        // A *rejected* resume (missing fields / rejected) carries a plain
        // `output` without the "已将用户回复送回" marker — no handoff.
        let session = delegate_session();
        let mut ctx = AgentCallbackContext::new();
        ctx.inputs = serde_json::json!({
            "tool_name": McpAsyncTaskContracts::SUBMIT_MCP_INPUT_RESP_TOOL,
            "tool_args": {},
            "tool_call": {"id": "call-1"},
            "tool_result": {
                "output": "content 缺少 requestedSchema 必填字段: name",
                "result_type": "answer"
            }
        });
        ctx.session = Some(&session);
        settle::clear_all();
        McpInputRespRail.after_tool_call(&ctx).await;
        assert!(
            writeback::take_parent_force_finish().is_none(),
            "a rejected resume must not force-finish into handoff"
        );
    }

    #[tokio::test]
    #[serial_test::serial(duplex_handoff_globals)]
    async fn after_tool_call_success_registers_settle_bridge_and_force_finish() {
        settle::clear_all();
        async_delegation_bridge_registry::default_registry().clear_for_tests();
        register_test_bridge("t1", "a2a-old");

        // Bind the "current A2A stream" the way the A2A handler scope would.
        // (`set_current_a2a_task_id` only mutates the task_local *inside* a
        // bind scope — outside one, `try_with` returns Err and the set
        // silently no-ops, so the rail must run inside the scope.)
        settle::bind_a2a_task_id(Some("a2a-current".to_string()), async {
            let session = delegate_session();
            let mut ctx = AgentCallbackContext::new();
            ctx.inputs = success_inputs();
            ctx.session = Some(&session);
            McpInputRespRail.after_tool_call(&ctx).await;

            // 1) deferred settle slot registered for the current A2A task id.
            assert!(
                DuplexAsyncDelegationHandoff::has_pending_settle("a2a-current"),
                "resume must register a deferred settle slot for the current A2A task"
            );

            // 2) MCP↔A2A bridge re-pointed at the current A2A task id.
            assert_eq!(
                DuplexAsyncDelegationHandoff::a2a_task_id_for_mcp("t1").as_deref(),
                Some("a2a-current"),
                "resume must re-point the bridge to the live A2A task"
            );

            // 3) find_live_context("t1") is None in the unit-test env (no live
            //    McpAsyncTaskContext), so the refresh is a safe no-op — verify
            //    no panic.
            assert!(McpAsyncTaskContext::find_live_context(Some("t1")).is_none());

            // 4) force-finish staged with the handoff payload + `_force_finish`.
            let ff = writeback::take_parent_force_finish()
                .expect("resume must force-finish the host turn");
            assert_eq!(
                ff.get("result_type").and_then(|v| v.as_str()),
                Some("background_delegation_handoff")
            );
            assert_eq!(
                ff.get("_force_finish").and_then(|v| v.as_bool()),
                Some(true)
            );
            assert_eq!(
                ff.get("output").and_then(|v| v.as_str()),
                Some("已提交用户选择，任务继续执行中。")
            );
        })
        .await;

        // Cleanup process-wide slots (the task_local clears on scope exit).
        settle::clear_all();
        async_delegation_bridge_registry::default_registry().clear_for_tests();
    }

    #[tokio::test]
    #[serial_test::serial(duplex_handoff_globals)]
    async fn after_tool_call_blank_a2a_id_is_noop() {
        let session = delegate_session();
        let mut ctx = AgentCallbackContext::new();
        ctx.inputs = success_inputs();
        ctx.session = Some(&session);
        settle::clear_all();
        settle::clear_current_a2a_task_id();
        McpInputRespRail.after_tool_call(&ctx).await;
        assert!(
            writeback::take_parent_force_finish().is_none(),
            "no current A2A task id → no handoff"
        );
    }

    #[tokio::test]
    #[serial_test::serial(duplex_handoff_globals)]
    async fn after_tool_call_non_delegate_session_is_noop() {
        // Host (SA) sessions must skip the delegate-only handoff entirely.
        let session = AgentSessionApi::with_id(Some("sa-1"));
        let mut ctx = AgentCallbackContext::new();
        ctx.inputs = success_inputs();
        ctx.session = Some(&session);
        settle::clear_all();
        McpInputRespRail.after_tool_call(&ctx).await;
        assert!(writeback::take_parent_force_finish().is_none());
    }
}
