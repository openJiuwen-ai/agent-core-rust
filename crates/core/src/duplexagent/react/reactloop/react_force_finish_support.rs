//! Supersede / handoff / force-finish helpers extracted from
//! [`crate::duplexagent::react::react_loop::ReactLoop`].
//!
//! Mirrors Java `com.openjiuwen.core.duplexagent.react.reactloop.ReactForceFinishSupport`.

use serde_json::{Map, Value};

use crate::duplexagent::delegation::superseded_host_task_store::SupersededHostTaskStore;
use crate::duplexagent::react::late_tool_result_merge_rail::{
    LateResultMode, LateToolResult, LateToolResultStore,
};
use crate::duplexagent::schema::gated_tool_call_registry::default_registry as gated_registry;
use crate::duplexagent::schema::react_round_context as rrc;
use crate::models::message::{AssistantMessage, ToolMessage};
use crate::runner::duplex_turns::{
    DuplexLateResultPolicy, DuplexTurnRegistry, LateDelivery,
};
use crate::session::agent_session::AgentSessionApi;
use crate::agent_base::rail::AgentCallbackContext;

/// Mirror Java `ReactLoop.tryConsumeForceFinish(ctx)`.
pub(crate) fn try_consume_force_finish(ctx: &mut AgentCallbackContext<'_>) -> Option<Value> {
    if !ctx.has_force_finish_request() {
        return None;
    }
    ctx.consume_force_finish().map(|req| req.result)
}

/// Mirror Java `ReactLoop.isCurrentHostSuperseded(session)`.
pub(crate) fn is_current_host_superseded(session: &AgentSessionApi) -> bool {
    let host_task_id = match rrc::current_task_id() {
        Some(id) if !id.trim().is_empty() => id,
        _ => return false,
    };
    SupersededHostTaskStore::is_host_superseded(session, &host_task_id)
}

/// Mirror Java `ReactLoop.forceFinishIfHostSuperseded(ctx, session, stagingT, phase)`.
pub(crate) fn force_finish_if_host_superseded(
    ctx: &mut AgentCallbackContext<'_>,
    session: Option<&AgentSessionApi>,
    staging_t: &[ToolMessage],
    phase: &str,
) -> Option<Value> {
    let Some(session) = session else {
        return None;
    };
    let host_task_id = rrc::current_task_id()?;
    if host_task_id.is_empty() {
        return None;
    }
    if !SupersededHostTaskStore::is_host_superseded(session, &host_task_id) {
        return None;
    }
    let reg = gated_registry();
    if reg.has_waiting_for_host(session.session_id(), &host_task_id) {
        return None;
    }
    let mut finish = publish_staging_as_background_completion(ctx, session, staging_t);
    if finish.is_none() {
        finish = try_consume_force_finish(ctx);
    }
    if finish.is_none() {
        finish = Some(background_staging_handoff_finish());
    }
    log::info!(
        "[BARGE-ATTR] host_superseded force_finish phase={} hostTaskId={} sessionId={}",
        phase,
        host_task_id,
        session.session_id()
    );
    finish
}

/// Mirror Java `ReactLoop.backgroundStagingHandoffFinish()`.
pub(crate) fn background_staging_handoff_finish() -> Value {
    let mut finish =
        crate::duplexagent::schema::background_delegation_handoff::BackgroundDelegationHandoff::force_finish_result();
    finish.insert("_force_finish".to_string(), Value::Bool(true));
    Value::Object(finish)
}

/// Synthetic `U*` text for a direct (non-delegated) tool that finished after
/// its turn was superseded and no successor turn was running.
fn background_late_tool_query(tool_name: &str, user_query: Option<&str>, output: &str) -> String {
    let query_part = user_query
        .map(str::trim)
        .filter(|query| !query.is_empty())
        .map(|query| format!("（原请求：{query}）"))
        .unwrap_or_default();
    format!(
        "后台继续完成：{}{}。已完成工具结果：\n{}\n\
         请基于以上结果继续完成原任务；如仍需后续步骤，继续调用工具；\
         全部完成后用一句简洁中文汇报，不要重复已经完成的调用。",
        tool_name,
        query_part,
        output.trim()
    )
}

/// Mirror Java `ReactLoop.resolveDeferredA2aTaskId(session)`.
///
/// Java guards the state-map lookup on a non-blank host task id but ALWAYS
/// falls through to `DeferredA2aHandoffSettle.currentA2aTaskId()` at the end —
/// a missing host id does not short-circuit the fallback.
pub(crate) fn resolve_deferred_a2a_task_id(session: Option<&AgentSessionApi>) -> Option<String> {
    use crate::duplexagent::schema::in_flight_delegation_keys::InFlightDelegationKeys;
    if let (Some(session), Some(host_task_id)) = (session, rrc::current_task_id().as_deref()) {
        if !host_task_id.trim().is_empty() {
            if let Some(Value::Object(map)) = session
                .get_state(InFlightDelegationKeys::STATE_HOST_A2A_TASK_MAP)
                .as_ref()
            {
                if let Some(value) = map.get(host_task_id) {
                    let s = match value {
                        Value::String(s) => s.clone(),
                        other => other.to_string(),
                    };
                    if !s.trim().is_empty() {
                        return Some(s);
                    }
                }
            }
        }
    }
    crate::duplexagent::schema::deferred_a2a_handoff_settle::current_a2a_task_id()
}

/// Mirror Java `ReactForceFinishSupport.resolveToolNameForCall(session, callId, toolMessage)`.
pub(crate) fn resolve_tool_name_for_call(
    session: Option<&AgentSessionApi>,
    call_id: &str,
    tool_message: &ToolMessage,
) -> String {
    use crate::duplexagent::delegation::in_flight_delegation_registry::InFlightDelegationRegistry;
    use crate::duplexagent::schema::in_flight_delegation_keys::InFlightDelegationKeys;
    if let Some(session) = session {
        if let Some(existing) = InFlightDelegationRegistry::get(session, call_id) {
            let name = existing.tool_name();
            if !name.trim().is_empty() {
                return name.to_string();
            }
        }
    }
    if let Some(Value::Object(meta)) = &tool_message.metadata {
        if let Some(name) = meta.get(InFlightDelegationKeys::METADATA_TOOL_NAME) {
            let s = match name {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            if !s.trim().is_empty() {
                return s;
            }
        }
    }
    "tool".to_string()
}

/// Mirror Java `ReactLoop.publishStagingAsBackgroundCompletion(ctx, session, stagingT)`.
pub(crate) fn publish_staging_as_background_completion(
    ctx: &AgentCallbackContext<'_>,
    session: &AgentSessionApi,
    staging_t: &[ToolMessage],
) -> Option<Value> {
    if staging_t.is_empty() {
        return None;
    }
    use crate::duplexagent::delegation::background_delegation_event_publisher::BackgroundDelegationEventPublisher;
    use crate::duplexagent::delegation::in_flight_delegation_registry::InFlightDelegationRegistry;
    use crate::duplexagent::schema::background_delegation_completion_payload::BackgroundDelegationCompletionPayload;
    use crate::duplexagent::schema::deferred_a2a_handoff_settle;
    let host = ctx.agent.and_then(|a| a.as_duplex_host_agent());
    let mut last_finish: Option<Value> = None;
    // A running successor foreground turn may still hold the dangling
    // `A(tool_calls)` (or the synthetic placeholder) for these results. The
    // merge rail inserts the real T before its next model call, so the
    // successor's answer includes it instead of "still in progress".
    let successor = {
        let registry = DuplexTurnRegistry::global();
        registry
            .running_foreground_turn(session.session_id())
            .map(|turn_id| {
                let policy = registry.late_result_policy(Some(&turn_id));
                (turn_id, policy)
            })
    };
    // No successor means the result arrived after the takeover turn already
    // finished. The turn registry still owns the superseded source turn (by
    // host task id); route the real result into a turn-runtime background
    // completion so it is broadcast as `TURN_MERGED` instead of being lost.
    let source_turn = rrc::current_task_id().and_then(|host| {
        DuplexTurnRegistry::global().turn_for_host_task(session.session_id(), &host)
    });
    for tool_message in staging_t {
        let call_id = &tool_message.tool_call_id;
        if call_id.is_empty() {
            continue;
        }
        let tool_name = resolve_tool_name_for_call(Some(session), call_id, tool_message);
        // Java `toolMessage.getContentAsString()`: a null content yields ""
        // (not the literal "null").
        let output = match &tool_message.content {
            Value::String(s) => s.clone(),
            Value::Null => String::new(),
            other => other.to_string(),
        };
        let mut normalized = Map::new();
        normalized.insert(
            "result_type".to_string(),
            Value::String("answer".to_string()),
        );
        normalized.insert("output".to_string(), Value::String(output.clone()));
        let existing = InFlightDelegationRegistry::get(session, call_id);
        let user_query = existing
            .as_ref()
            .and_then(|d| d.user_query().map(|s| s.to_string()));
        let queued_for_successor = match &successor {
            Some((successor_id, policy))
                if matches!(
                    policy,
                    DuplexLateResultPolicy::Auto | DuplexLateResultPolicy::Merge
                ) && !crate::runner::duplex_turns::merge_window_is_late(
                    session.session_id(),
                    call_id,
                ) =>
            {
                LateToolResultStore::put(LateToolResult {
                    session_id: session.session_id().to_string(),
                    call_id: call_id.clone(),
                    tool_name: tool_name.clone(),
                    user_query: user_query.clone(),
                    output: output.clone(),
                    source_turn_id: successor_id.clone(),
                    background_on_miss: matches!(policy, DuplexLateResultPolicy::Auto),
                    mode: LateResultMode::ToolResult,
                });
                // The successor is still running: this result lands inside its
                // merge window, so the final broadcast can include it.
                crate::runner::duplex_turns::merge_window_mark_returned(
                    session.session_id(),
                    call_id,
                    &tool_name,
                    &output,
                );
                log::info!(
                    "[BARGE-STAGING-MERGE] queued real T for running successor \
                     session={} callId={}",
                    session.session_id(),
                    call_id
                );
                true
            }
            _ => false,
        };
        if queued_for_successor {
            InFlightDelegationRegistry::complete(session, call_id);
            last_finish = Some(background_staging_handoff_finish());
            continue;
        }
        if let Some(source_turn_id) = source_turn.as_deref() {
            let registry = DuplexTurnRegistry::global();
            let policy = registry.late_result_policy(Some(source_turn_id));
            if matches!(
                policy,
                DuplexLateResultPolicy::Auto | DuplexLateResultPolicy::Background
            ) && registry.supports_staging_background(source_turn_id)
            {
                let late = LateToolResult {
                    session_id: session.session_id().to_string(),
                    call_id: call_id.clone(),
                    tool_name: tool_name.clone(),
                    user_query: user_query.clone(),
                    output: output.clone(),
                    source_turn_id: source_turn_id.to_string(),
                    background_on_miss: true,
                    mode: LateResultMode::ToolResult,
                };
                let query = background_late_tool_query(&tool_name, user_query.as_deref(), &output);
                let payload = late.background_payload();
                if registry.start_background_completion_for_late_tool(
                    source_turn_id,
                    &payload,
                    query,
                    &late,
                ) == LateDelivery::Background
                {
                    log::info!(
                        "[BARGE-STAGING-BACKGROUND] queued real T as background turn \
                         session={} source={} callId={}",
                        session.session_id(),
                        source_turn_id,
                        call_id
                    );
                    InFlightDelegationRegistry::complete(session, call_id);
                    last_finish = Some(background_staging_handoff_finish());
                    continue;
                }
            }
        }
        if !SupersededHostTaskStore::is_abandoned_call(session, call_id)
            && !InFlightDelegationRegistry::had_placeholder(session, call_id)
        {
            continue;
        }
        let a2a_task_id = resolve_deferred_a2a_task_id(Some(session));
        if let Some(ref a2a) = a2a_task_id {
            if !a2a.trim().is_empty() {
                deferred_a2a_handoff_settle::register(a2a);
            }
        }
        let mut payload = BackgroundDelegationCompletionPayload::new(call_id, &tool_name)
            .with_tool_result(Value::Object(normalized));
        payload = payload
            .with_user_query(user_query.unwrap_or_default())
            .with_host_task_id(rrc::current_task_id().unwrap_or_default())
            .with_result_type("answer")
            .with_had_placeholder(true);
        if let Some(ref a2a) = a2a_task_id {
            payload = payload.with_a2a_task_id(a2a.clone());
        }
        if let Some(ts_session) =
            crate::duplexagent::schema::react_round_context::current_task_scoped_session()
        {
            BackgroundDelegationEventPublisher::publish(host, &ts_session, Some(&payload));
        }
        InFlightDelegationRegistry::complete(session, call_id);
        last_finish = Some(background_staging_handoff_finish());
        log::info!(
            "Published staging U*d with A2A handoff pending settle callId={}, toolName={}, a2aTaskId={}",
            call_id,
            tool_name,
            a2a_task_id.as_deref().unwrap_or("null")
        );
    }
    last_finish
}

/// Mirror Java
/// `ReactForceFinishSupport.maybeCommitForegroundUaBeforeForceFinish`: FG
/// UA-atomicity rounds force-finish before `persistAssistantTurn`; commit U+A
/// here so the user turn is not dropped and the UaCommitListener can release
/// `SessionUaGate`.
pub(crate) async fn maybe_commit_foreground_ua_before_force_finish(
    context: &mut crate::context::model_context::ModelContext,
    ctx: &crate::agent_base::rail::AgentCallbackContext<'_>,
    query: &str,
    ai_message: Option<&crate::models::message::AssistantMessage>,
    forced: Option<&serde_json::Value>,
    ua_pair_committed: bool,
    session_id: &str,
    ua_atomicity: bool,
    listener: &dyn crate::duplexagent::ua::UaCommitListener,
) {
    if !ua_atomicity
        || ua_pair_committed
        || crate::duplexagent::schema::react_round_context::is_background_completion_round()
        || query.trim().is_empty()
    {
        return;
    }
    let ai = resolve_force_finish_assistant(ctx, ai_message, forced);
    let assistant = super::super::react_loop::assistant_persist_base(&ai);
    crate::duplexagent::ua::ua_commit_helper::commit_ua_pair(
        context,
        query,
        &assistant,
        crate::duplexagent::schema::react_round_context::current_task_id()
            .as_deref()
            .unwrap_or(""),
        crate::duplexagent::schema::react_round_context::current_ua_turn_seq(),
        session_id,
        Some(listener),
    )
    .await;
}

/// Mirror Java `ReactLoop.resolveForceFinishAssistant(ctx, aiMessage, forced)`.
pub(crate) fn resolve_force_finish_assistant(
    ctx: &AgentCallbackContext<'_>,
    ai_message: Option<&AssistantMessage>,
    forced: Option<&Value>,
) -> AssistantMessage {
    if let Some(ai) = ai_message {
        let text = ai.content_str();
        if !text.trim().is_empty() {
            return AssistantMessage::new(&text);
        }
    }
    if let Some(override_text) = ctx
        .extra
        .get(super::super::react_loop::FORCE_FINISH_TA_ASSISTANT)
    {
        let s = match override_text {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        let trimmed = s.trim().to_string();
        if !trimmed.is_empty() {
            return AssistantMessage::new(&trimmed);
        }
    }
    if let Some(forced) = forced {
        if let Some(output) = forced.get("output") {
            let s = match output {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            if !s.trim().is_empty() {
                return AssistantMessage::new(&s);
            }
        }
    }
    AssistantMessage::new("")
}

/// Mirror Java `ReactForceFinishSupport.maybeCommitBackgroundProgressBeforeForceFinish`.
///
/// Background remote-progress rounds force-finish before the normal UA commit
/// point; persist a synthetic U+A (`working`/`cancelled`/`input_required`/
/// `completed`) so later resume turns can see the delegation progress. No-op
/// when the force payload is absent, the UA pair is already committed, UA
/// atomicity is off (and this isn't a background round), the query is blank,
/// or the query isn't a remote / MCP async progress query.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn maybe_commit_background_progress_before_force_finish(
    _loop_ua_atomicity_enabled: bool,
    ctx: &AgentCallbackContext<'_>,
    ua_commit_target: &mut crate::context::model_context::ModelContext,
    query: &str,
    ai_message: Option<&AssistantMessage>,
    forced: Option<&Value>,
    ua_pair_committed: bool,
    session: Option<&AgentSessionApi>,
) {
    use crate::duplexagent::async_tasks::api::mcp_async_task_progress_payload::McpAsyncTaskProgressPayload;
    use crate::duplexagent::schema::remote_delegation_progress_payload::RemoteDelegationProgressPayload;
    let Some(forced) = forced else {
        return;
    };
    if ua_pair_committed {
        return;
    }
    if !_loop_ua_atomicity_enabled && !rrc::is_background_completion_round() {
        return;
    }
    if !rrc::is_background_completion_round() {
        return;
    }
    if query.trim().is_empty() {
        return;
    }
    // Java checks `getRemoteDelegationProgressStage() == null` — only a NULL
    // stage falls to the query predicates; a bound empty-string stage does
    // not (and still commits).
    if rrc::get_remote_delegation_progress_stage().is_none()
        && !RemoteDelegationProgressPayload::is_remote_delegation_progress_query(query)
        && !McpAsyncTaskProgressPayload::is_mcp_async_task_progress_query(query)
    {
        return;
    }
    let assistant = resolve_force_finish_assistant(ctx, ai_message, Some(forced));
    let assistant_base =
        super::react_context_write_support::assistant_base(&assistant.content_str());
    // Java commits via `UaCommitHelper.commitBackgroundCompletionUaPair`
    // directly on this path — no MAIN_SHARED mirror here.
    use crate::duplexagent::ua::ua_commit_helper::commit_background_completion_ua_pair;
    let sid = session
        .map(|s| s.session_id().to_string())
        .unwrap_or_else(|| ua_commit_target.session_id().to_string());
    commit_background_completion_ua_pair(
        ua_commit_target,
        query,
        &assistant_base,
        rrc::current_task_id().as_deref().unwrap_or(""),
        &sid,
    )
    .await;
}

#[cfg(test)]
mod tests_moved {
    use super::*;
    use crate::duplexagent::react::react_loop::ReactLoop;
    use crate::duplexagent::react::react_loop::FORCE_FINISH_TA_ASSISTANT;
    use crate::duplexagent::schema::in_flight_delegation_keys::InFlightDelegationKeys;
    use crate::models::message::{AssistantMessage, BaseMessage, ToolMessage};
    use crate::models::tool_call::ToolCall;
    use crate::tools::tool_info::ToolInfo;
    use ::serde_json::Value;

    /// Build a `BaseMessage` literal for tests (all roles are one struct).
    fn msg(role: &str, content: &str) -> crate::models::message::BaseMessage {
        crate::models::message::BaseMessage {
            role: role.to_string(),
            content: Value::String(content.to_string()),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        }
    }

    #[test]
    fn try_consume_force_finish_none_when_not_requested() {
        let mut ctx = AgentCallbackContext::new();
        assert!(
            super::super::super::reactloop::react_force_finish_support::try_consume_force_finish(
                &mut ctx
            )
            .is_none()
        );
    }

    #[test]
    fn try_consume_force_finish_returns_result_when_requested() {
        let mut ctx = AgentCallbackContext::new();
        ctx.request_force_finish(serde_json::json!({"output": "done", "result_type": "answer"}));
        let result =
            super::super::super::reactloop::react_force_finish_support::try_consume_force_finish(
                &mut ctx,
            )
            .unwrap();
        assert_eq!(result.get("output").unwrap(), "done");
        // consumed — second call returns None
        assert!(
            super::super::super::reactloop::react_force_finish_support::try_consume_force_finish(
                &mut ctx
            )
            .is_none()
        );
    }

    #[test]
    fn is_current_host_superseded_false_without_task_scope() {
        // Outside a bound task scope, current_task_id → None → false.
        use crate::session::agent_session::AgentSessionApi;
        let session = AgentSessionApi::with_id(Some("sid"));
        assert!(
            !super::super::super::reactloop::react_force_finish_support::is_current_host_superseded(
                &session
            )
        );
    }

    #[test]
    fn background_staging_handoff_finish_marks_force_finish() {
        let finish = super::super::super::reactloop::react_force_finish_support::background_staging_handoff_finish();
        let obj = finish.as_object().expect("finish is object");
        assert_eq!(obj.get("_force_finish"), Some(&Value::Bool(true)));
        assert_eq!(
            obj.get("result_type"),
            Some(&Value::String("background_delegation_handoff".to_string()))
        );
    }

    #[test]
    fn resolve_force_finish_assistant_prefers_ai_content() {
        let mut ctx = AgentCallbackContext::new();
        let ai = AssistantMessage::new("hello");
        let resolved = super::super::super::reactloop::react_force_finish_support::resolve_force_finish_assistant(&ctx, Some(&ai), None);
        assert_eq!(resolved.content_str(), "hello");
    }

    #[test]
    fn resolve_force_finish_assistant_falls_back_to_override() {
        let mut ctx = AgentCallbackContext::new();
        ctx.extra.insert(
            FORCE_FINISH_TA_ASSISTANT.to_string(),
            Value::String("override text".to_string()),
        );
        let resolved = super::super::super::reactloop::react_force_finish_support::resolve_force_finish_assistant(&ctx, None, None);
        assert_eq!(resolved.content_str(), "override text");
    }

    #[test]
    fn resolve_force_finish_assistant_falls_back_to_forced_output() {
        let ctx = AgentCallbackContext::new();
        let forced = serde_json::json!({"output": "forced body"});
        let resolved = super::super::super::reactloop::react_force_finish_support::resolve_force_finish_assistant(&ctx, None, Some(&forced));
        assert_eq!(resolved.content_str(), "forced body");
    }

    #[test]
    fn resolve_force_finish_assistant_empty_when_no_source() {
        let ctx = AgentCallbackContext::new();
        let resolved = super::super::super::reactloop::react_force_finish_support::resolve_force_finish_assistant(&ctx, None, None);
        assert_eq!(resolved.content_str(), "");
    }

    #[test]
    fn resolve_deferred_a2a_task_id_none_without_task_scope() {
        assert_eq!(super::super::super::reactloop::react_force_finish_support::resolve_deferred_a2a_task_id(None), None);
    }

    #[test]
    fn resolve_tool_name_for_call_falls_back_to_tool() {
        use crate::models::message::ToolMessage;
        let tm = ToolMessage::new("call_1", "some result");
        assert_eq!(
            super::super::super::reactloop::react_force_finish_support::resolve_tool_name_for_call(
                None, "call_1", &tm
            ),
            "tool"
        );
    }

    #[test]
    fn resolve_tool_name_for_call_uses_metadata() {
        use crate::duplexagent::schema::in_flight_delegation_keys::InFlightDelegationKeys;
        use crate::models::message::ToolMessage;
        let mut tm = ToolMessage::new("call_1", "result");
        tm.metadata = Some(serde_json::json!({
            InFlightDelegationKeys::METADATA_TOOL_NAME: "search_poi"
        }));
        assert_eq!(
            super::super::super::reactloop::react_force_finish_support::resolve_tool_name_for_call(
                None, "call_1", &tm
            ),
            "search_poi"
        );
    }

    #[test]
    fn force_finish_if_host_superseded_none_without_session() {
        let mut ctx = AgentCallbackContext::new();
        assert_eq!(
            super::super::super::reactloop::react_force_finish_support::force_finish_if_host_superseded(&mut ctx, None, &[], "test"),
            None
        );
    }

    #[tokio::test]
    async fn resolve_deferred_falls_to_current_without_host_task() {
        // Java: a missing/blank host task id skips only the state-map lookup;
        // the final `DeferredA2aHandoffSettle.currentA2aTaskId()` still runs.
        use crate::duplexagent::schema::deferred_a2a_handoff_settle;
        let session = AgentSessionApi::with_id(Some("ff-sess"));
        deferred_a2a_handoff_settle::bind_a2a_task_id(Some("a2a-cur".to_string()), async {
            assert_eq!(
                super::super::super::reactloop::react_force_finish_support::resolve_deferred_a2a_task_id(Some(&session))
                    .as_deref(),
                Some("a2a-cur")
            );
        })
        .await;
    }
}
