//! Streaming / agent-event emitter helpers extracted from
//! [`crate::duplexagent::react::react_loop::ReactLoop`].
//!
//! Mirrors Java `com.openjiuwen.core.duplexagent.react.reactloop.ReactLoopStreamSupport`.

use std::collections::HashMap;
use std::sync::Arc;

use serde_json::{Map, Value};

use crate::duplexagent::delegation::in_flight_completed_tool_store as completed_tool_store;
use crate::duplexagent::duplex_ability_manager::DuplexAbilityManager;
use crate::duplexagent::react::background_completion_async_event_emitter::BackgroundCompletionAsyncEventEmitter;
use crate::duplexagent::react::background_completion_policy::{
    BackgroundCompletionPolicy, ResultDelivery,
};
use crate::duplexagent::schema::react_round_context as rrc;
use crate::duplexagent::stream::agent_stream_event_emitter::AgentStreamEventEmitter;
use crate::duplexagent::stream::agent_stream_session_support as stream_support;
use crate::foundation::llm::chunk::AssistantMessageChunk;
use crate::session::agent_session::AgentSessionApi;
use crate::session::stream::StreamMode;
use crate::single_agent::ability::AbilityManager;
use crate::single_agent::rail::AgentCallbackContext;

use super::react_loop_utils as utils;

/// Mirror Java `ReactLoop.REACT_LLM_OUTPUT_STREAMED`.
pub(crate) const REACT_LLM_OUTPUT_STREAMED: &str = "_react_llm_output_streamed";

/// Mirror Java `ReactLoop.prepareLlmStreamingSession(session)`.
pub(crate) fn prepare_llm_streaming_session(
    runtime_llm_streaming: bool,
    session: Option<&AgentSessionApi>,
) {
    let session = match session {
        Some(s) => s,
        None => return,
    };
    if !runtime_llm_streaming {
        return;
    }
    stream_support::ensure_stream_modes(session, &[StreamMode::Output]);
}

/// Mirror Java `ReactLoop.shouldStreamModel(session)` (delegates to the
/// `AgentStreamSessionSupport` definition).
pub(crate) fn should_stream_model(session: &AgentSessionApi) -> bool {
    stream_support::should_stream_model(session)
}

/// Mirror Java `ReactLoop.registerStreamEventEmitter(ctx, session, abilityManager,
/// backgroundCompletionPolicy)`.
pub(crate) fn register_stream_event_emitter(
    session: &AgentSessionApi,
    ability_manager: &dyn AbilityManager,
    background_completion_policy: &BackgroundCompletionPolicy,
) {
    let emitter = AgentStreamEventEmitter::maybe_create(session);
    if let Some(emitter) = emitter {
        let emitter = Arc::new(emitter);
        rrc::set_stream_event_emitter(Arc::clone(&emitter));
        emitter.agent_start();
        log::info!(
            "[BARGE-ATTR] register_emitter fg replyId={} sessionId={} bg={}",
            emitter.reply_id(),
            session.session_id(),
            rrc::is_background_completion_round()
        );
    }
    // Background completion round with ASYNC_AGENT_EVENTS delivery registers a
    // `BackgroundCompletionAsyncEventEmitter` as well (mirror Java
    // `registerStreamEventEmitter`'s `asyncEmitter` branch). Java stashes it in
    // `ctx.extra`; rust keeps it in the round-scoped task-local.
    //
    // The emitter needs an owned `Arc<AgentSessionApi>` (java holds the live
    // reference); `AgentSessionApi` is not `Clone`, so the Arc comes from the
    // executor-bound `TaskScopedAgentSessionApi` (its `inner_arc`). Absent a
    // task scope the emitter is not created (mirrors java's null session
    // guard).
    if rrc::is_background_completion_round()
        && background_completion_policy.result_delivery() == ResultDelivery::AsyncAgentEvents
    {
        if let Some(sink) = resolve_async_task_sink(ability_manager) {
            if let Some(async_emitter) = rrc::current_task_scoped_session()
                .map(|t| t.inner_arc())
                .and_then(|session_arc| {
                    BackgroundCompletionAsyncEventEmitter::create(session_arc, sink)
                })
            {
                let async_emitter = Arc::new(async_emitter);
                rrc::set_background_async_event_emitter(Arc::clone(&async_emitter));
                async_emitter.agent_start();
                log::info!(
                    "[BARGE-ATTR] register_emitter async replyId={} sessionId={}",
                    async_emitter.reply_id(),
                    session.session_id()
                );
            }
        }
    }
}

/// Mirror Java `ReactLoop.resolveStreamEventEmitter(ctx)`.
pub(crate) fn resolve_stream_event_emitter(
    _ctx: &AgentCallbackContext<'_>,
) -> Option<Arc<AgentStreamEventEmitter>> {
    rrc::current_stream_event_emitter()
}

/// Mirror Java `ReactLoop.resolveBackgroundAsyncEventEmitter(ctx)` reading
/// `ctx.extra`; rust reads the round-scoped task-local instead (JSON-only
/// extra cannot hold the emitter).
pub(crate) fn resolve_background_async_event_emitter(
    _ctx: &AgentCallbackContext<'_>,
) -> Option<Arc<BackgroundCompletionAsyncEventEmitter>> {
    rrc::current_background_async_event_emitter()
}

/// Mirror Java `ReactLoopStreamSupport.emitTerminalOutcome(ctx, eventEmitter,
/// result)`. Java unconditionally emits `agentResult(result)` then `agentEnd()`
/// for both the FG and the background async emitter — no handoff special-case
/// (a handoff result map is emitted as the AGENT_RESULT payload just like any
/// other terminal, including `background_delegation_handoff`).
pub(crate) fn emit_terminal_outcome(
    ctx: &AgentCallbackContext<'_>,
    event_emitter: Option<&AgentStreamEventEmitter>,
    result: Value,
) {
    if let Some(emitter) = event_emitter {
        if let Some(obj) = result.as_object() {
            emitter.agent_result(obj.clone());
        } else {
            let mut map = Map::new();
            map.insert("output".to_string(), result.clone());
            emitter.agent_result(map);
        }
        emitter.agent_end();
    }
    // Background async emitter path — mirror Java `emitTerminalOutcome`
    // forwarding the same result to `resolveBackgroundAsyncEventEmitter(ctx)`.
    if let Some(async_emitter) = resolve_background_async_event_emitter(ctx) {
        if let Some(obj) = result.as_object() {
            async_emitter.agent_result(obj.clone());
        } else {
            let mut map = Map::new();
            map.insert("output".to_string(), result.clone());
            async_emitter.agent_result(map);
        }
        async_emitter.agent_end();
    }
}

/// Mirror Java `ReactLoop.writeStreamChunk(...)`.
pub(crate) fn write_stream_chunk(
    session: Option<&AgentSessionApi>,
    chunk_index_ref: &mut u32,
    chunk: &AssistantMessageChunk,
    event_emitter: Option<&AgentStreamEventEmitter>,
    async_emitter: Option<&BackgroundCompletionAsyncEventEmitter>,
    stream_tracker: &mut crate::duplexagent::base::remote_tool_stream_tracker::RemoteToolStreamTracker,
) {
    let chunk_text = utils::normalize_chunk_text(chunk.content.as_deref());
    if chunk_text.is_empty() {
        return;
    }
    // Java `writeStreamChunk` increments the chunk counter BEFORE any use and
    // applies the delta under that explicit seq — the same seq feeds the
    // emitter frames and the OUTPUT schema (java d6e22fb9).
    let seq = *chunk_index_ref;
    *chunk_index_ref = seq.wrapping_add(1);
    let delta = stream_tracker
        .apply(
            "llm-output",
            seq as i64,
            Some(crate::duplexagent::base::remote_tool_stream_tracker::ApplyMode::Delta),
            &chunk_text,
        )
        .text;
    if delta.trim().is_empty() {
        return;
    }
    if let Some(session) = session {
        // Java `hostTaskId != null && !hostTaskId.isBlank()` — trim-based blank.
        if let Some(host_task_id) = rrc::current_task_id() {
            if !host_task_id.trim().is_empty() {
                completed_tool_store::InFlightCompletedToolStore::append_partial_assistant(
                    session.session_id(),
                    &host_task_id,
                    &delta,
                );
            }
        }
    }
    // Mirrors Java emitter order: FG `AgentStreamEventEmitter` first, then the
    // background async emitter — both receive `(delta, seq, APPLY_DELTA)`.
    if let Some(emitter) = event_emitter {
        emitter.text_delta_with_seq(&delta, Some(seq as i64), Some(crate::duplexagent::stream::agent_stream_event::AgentStreamEvent::APPLY_DELTA));
    }
    if let Some(emitter) = async_emitter {
        emitter.text_delta_with_seq(&delta, Some(seq as i64), Some(crate::duplexagent::stream::agent_stream_event::AgentStreamEvent::APPLY_DELTA));
    }
    if let Some(session) = session {
        if stream_support::has_output_stream(session) {
            let mut state = HashMap::new();
            state.insert(REACT_LLM_OUTPUT_STREAMED.to_string(), Value::Bool(true));
            session.update_state(state);
            let payload = serde_json::json!({
                "content": delta,
                "result_type": "answer",
            });
            let schema = crate::session::stream::OutputSchema::new("llm_output", seq, payload);
            if let Some(task_scoped) = rrc::current_task_scoped_session() {
                let _ = task_scoped.write_stream_sync(schema);
            } else {
                let _ = session.write_stream_sync(schema);
            }
        }
    }
}

/// Mirror Java `ReactLoop.normalizeChunkText(String)`.
pub(crate) fn normalize_chunk_text(text: Option<&str>) -> String {
    utils::normalize_chunk_text(text)
}

/// Mirror Java `ReactLoop.buildUsagePayload(AssistantMessageChunk)`.
pub(crate) fn build_usage_payload(chunk: Option<&AssistantMessageChunk>) -> Value {
    utils::build_usage_payload(chunk)
}

/// Mirror Java `ReactLoop.resolveAsyncTaskSink(abilityManager)`: Java tests
/// `instanceof McpAsyncTaskResultSinkSource` then calls
/// `getMcpAsyncTaskResultSink()`. Rust has no interface downcast, so the
/// concrete `DuplexAbilityManager` (the only impl carrying the sink) is
/// matched via `as_any`.
pub(crate) fn resolve_async_task_sink(
    ability_manager: &dyn AbilityManager,
) -> Option<Arc<dyn crate::duplexagent::async_tasks::api::mcp_async_task_result_sink::McpAsyncTaskResultSink>>
{
    ability_manager
        .as_any()
        .downcast_ref::<DuplexAbilityManager>()
        .and_then(|m| m.get_mcp_async_task_result_sink())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::exception::BaseError;
    use crate::duplexagent::async_tasks::api::mcp_async_task_result_sink::McpAsyncTaskResultSink;
    use crate::duplexagent::duplex_ability_manager::DuplexAbilityManager;
    use crate::duplexagent::react::background_completion_policy::BackgroundCompletionPolicyBuilder;
    use crate::session::agent_session::{AgentSessionApi, TaskScopedAgentSessionApi};
    use std::sync::Mutex;

    struct RecordingSink {
        published: Mutex<Vec<(String, Value)>>,
    }

    impl McpAsyncTaskResultSink for RecordingSink {
        fn publish(&self, session_id: &str, data: Value) {
            self.published
                .lock()
                .unwrap()
                .push((session_id.to_string(), data));
        }
        fn publish_error(&self, _session_id: &str, _error: &BaseError) {}
        fn close(&self, _session_id: &str) {}
    }

    fn recording_sink() -> Arc<dyn McpAsyncTaskResultSink> {
        Arc::new(RecordingSink {
            published: Mutex::new(Vec::new()),
        })
    }

    #[tokio::test]
    async fn register_bg_async_emitter_for_async_agent_events() {
        rrc::bind_task_scope(Some("t-register-async".into()), async {
            rrc::bind_background_completion_round(true);
            let session = Arc::new(AgentSessionApi::with_id(Some("bg-session")));
            rrc::set_task_scoped_session(Arc::new(TaskScopedAgentSessionApi::from_inner(
                Arc::clone(&session),
            )));
            let am = DuplexAbilityManager::new();
            am.set_mcp_async_task_result_sink(Some(recording_sink()));

            let policy = BackgroundCompletionPolicyBuilder::default()
                .result_delivery(ResultDelivery::AsyncAgentEvents)
                .build();
            register_stream_event_emitter(session.as_ref(), &am, &policy);

            let resolved = rrc::current_background_async_event_emitter();
            assert!(
                resolved.is_some(),
                "ASYNC_AGENT_EVENTS bg round must register the async emitter"
            );
            assert_eq!(resolved.unwrap().reply_id().len(), 32);
        })
        .await;
    }

    #[tokio::test]
    async fn register_skips_bg_async_emitter_for_async_summary() {
        rrc::bind_task_scope(Some("t-register-summary".into()), async {
            rrc::bind_background_completion_round(true);
            let session = Arc::new(AgentSessionApi::with_id(Some("bg-session")));
            rrc::set_task_scoped_session(Arc::new(TaskScopedAgentSessionApi::from_inner(
                Arc::clone(&session),
            )));
            let am = DuplexAbilityManager::new();
            am.set_mcp_async_task_result_sink(Some(recording_sink()));

            // Default policy: AsyncSummary -> no async emitter.
            let policy = BackgroundCompletionPolicyBuilder::default().build();
            register_stream_event_emitter(session.as_ref(), &am, &policy);

            assert!(
                rrc::current_background_async_event_emitter().is_none(),
                "AsyncSummary delivery must not register the async emitter"
            );
        })
        .await;
    }

    #[tokio::test]
    async fn register_skips_bg_async_emitter_without_sink() {
        rrc::bind_task_scope(Some("t-register-nosink".into()), async {
            rrc::bind_background_completion_round(true);
            let session = Arc::new(AgentSessionApi::with_id(Some("bg-session")));
            rrc::set_task_scoped_session(Arc::new(TaskScopedAgentSessionApi::from_inner(
                Arc::clone(&session),
            )));
            let am = DuplexAbilityManager::new(); // no sink installed

            let policy = BackgroundCompletionPolicyBuilder::default()
                .result_delivery(ResultDelivery::AsyncAgentEvents)
                .build();
            register_stream_event_emitter(session.as_ref(), &am, &policy);

            assert!(
                rrc::current_background_async_event_emitter().is_none(),
                "missing MCP async-task sink must not register the async emitter"
            );
        })
        .await;
    }
}
