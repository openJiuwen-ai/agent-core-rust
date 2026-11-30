//! Rust A2A server executor (Stage B-1): bridges a2a-server-lf's `AgentExecutor`
//! trait to the Rust agent registry (controller + react agents), replacing the
//! Java `OpenJiuwenA2aAgentExecutor` + SDK server transport when the server is
//! started via `nativeServe`.
//!
//! `execute` spawns a background task on the tokio runtime that drives the
//! resolved Rust agent (controller first, then react - same lookup order as
//! `runner_native_run_agent`) and feeds mapped `StreamResponse`s through an mpsc
//! channel. This avoids `block_on`-from-within-runtime panics (execute is
//! invoked from inside the axum handler, i.e. already on the runtime) and lets
//! the LF server pull events as a `BoxStream`.
//!
//! Settling rules mirror the Java `OpenJiuwenA2aAgentExecutor`:
//! - controller `task_interaction`  -> `ArtifactUpdate` + `Task(InputRequired)`
//! - controller `task_completion`   -> `ArtifactUpdate` + `Task(Completed)`
//! - controller `task_failed`       -> `Task(Failed)`
//! - controller `processing` / `all_tasks_processed` -> non-terminal `ArtifactUpdate`
//! - react terminal `answer` (`type_="answer"`) -> `ArtifactUpdate` + `Task(Completed)`
//! - react `result_type=input_required` -> `ArtifactUpdate` + `Task(InputRequired)`
//! - react `result_type=delegation_progress` -> non-terminal `ArtifactUpdate` only
//! - react `llm_output`/`llm_reasoning` -> non-terminal `ArtifactUpdate` (token deltas)
//! - react `error`                  -> `Task(Failed)`
//!
//! Deferred handoff settle: after a non-settling `background_delegation_handoff`
//! stream end, [`settle_duplex_stream_end`] mirrors Java
//! `tryCompleteFromDeferredHandoffSettle` — await the U*d slot (with
//! `delegation_progress` → rearm loop), then Complete only on
//! answer/error/interrupted (or InputRequired).

use std::collections::HashMap;

use futures::stream::{self, BoxStream, StreamExt};
use serde_json::{Map, Value};
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::controller::schema::event::InputEvent;
use crate::duplexagent::schema::deferred_a2a_handoff_settle as deferred_a2a_settle;
use crate::a2a::common::{a2a_json_trace_log, a2a_timing_log};
use crate::a2a::server::{
    a2a_task_execution_registry, server_message_convert_util, A2AError, A2aRequestContext,
    AgentExecutor, ExecutorContext, Message, Part, Role, StreamResponse, Task, TaskState,
    TaskStatus,
};
use crate::a2a::stream_mapper::{
    artifact_update, artifact_update_with_meta, llm_delta_text, map_controller_chunk,
    map_react_schema, status_update, task_state,
};
use crate::a2a::stream_settle::{
    attach_terminal_message, complete_responses,
    extract_payload_text, is_terminal_task_response, settle_text_from_accumulated,
    with_deferred_a2a_task_id, SUPERSEDED_HANDOFF_FALLBACK_OUTPUT,
    A2A_ARTIFACT_STATUS_DELEGATION_PROGRESS, A2A_ARTIFACT_STATUS_KEY,
};
use crate::session::session::create_agent_session;
use crate::session::stream::StreamMode;

use crate::controller_agent::agent_registry::get_controller_agent;
use crate::duplexagent::agent_registry::get_duplex_react_agent;
use crate::react_agent::agent_registry::get_react_agent;
use crate::a2a::duplex_agent_handler::{
    drive_duplex_react_agent, is_deferred_input_required_type, is_settling_complete_type,
    settle_duplex_stream_end,
};

/// A2A server executor backed by a Rust agent in the registry.
///
/// `agent_id` resolves against the controller-agent registry first, then the
/// duplex ReAct registry (demo thin-shell agents, e.g. navi-agent), then the
/// react-agent registry. The duplex arm replaces the pre-sink java path's
/// `Runner.runAgent` -> `resolveJavaAgent` resolution.
pub struct RustA2aExecutor {
    pub agent_id: String,
}

impl RustA2aExecutor {
    pub fn new(agent_id: impl Into<String>) -> Self {
        Self {
            agent_id: agent_id.into(),
        }
    }
}

impl AgentExecutor for RustA2aExecutor {
    fn execute(
        &self,
        ctx: ExecutorContext,
    ) -> BoxStream<'static, Result<StreamResponse, A2AError>> {
        // Per-request context — mirrors Java OpenJiuwenA2aAgentExecutor.buildRequestContext:
        // consolidates task id / session id (message contextId) / metadata / http headers
        // (flattened service_params) for the driver chain.
        let request_ctx = A2aRequestContext::from_executor_context(&ctx);
        let task_id: String = request_ctx.task_id().to_string();
        let context_id: String = request_ctx.session_id().to_string();
        // Guard against library-internal executor callers (sdk server tests) that
        // never touch a real session/context — mirror Java OpenJiuwenA2aAgentExecutor
        // only when a request message is actually present.
        let message = ctx.message.clone();
        let message_id = message
            .as_ref()
            .map(|m| m.message_id.clone())
            .unwrap_or_default();

        // Mirror Java OpenJiuwenA2aAgentExecutor → ServerMessageConvertUtil.messageToInputs:
        // full metadata (incl. deviceId) must reach the DA session / CmsFactScope.
        let inputs = message
            .as_ref()
            .map(|m| server_message_convert_util::message_to_inputs(m, &task_id, &context_id))
            .unwrap_or_else(|| Value::Object(Map::new()));

        // DA view of SA→DA: assembled message + inputs — mirrors Java executor
        // logAssembledSaToDa (A2A-MSG prefix consumed by the HTML A2A tab).
        if let Some(msg) = message.as_ref() {
            if let Some(wire) = server_message_convert_util::message_to_wire_map_with_fallback(
                msg,
                &task_id,
                &context_id,
            ) {
                a2a_json_trace_log::log_assembled_sa_to_da(
                    Some(&task_id),
                    Some(&context_id),
                    Some(&wire),
                    inputs.as_object(),
                );
            }
        }
        // Timing span for the executor surface — mirrors Java `serverSpan(taskId)`
        // + executor_start / executor_complete marks.
        let mut timing = a2a_timing_log::server_span(&task_id);
        let executor_started = inputs.as_object().map(|o| !o.is_empty()).unwrap_or(false);
        if executor_started {
            timing.mark_with(
                "executor_start",
                &a2a_timing_log::message_correlation(
                    Some(&task_id),
                    Some(&context_id),
                    if message_id.trim().is_empty() { None } else { Some(&message_id) },
                ),
            );
        }

        let agent_id = self.agent_id.clone();

        let (tx, rx) = mpsc::channel::<Result<StreamResponse, A2AError>>(64);
        // Emit Working as StatusUpdate so SA first_event matches the Java
        // emitter.startWork() shape (eventKind=status_update), not bare Task.
        let _ = tx.try_send(Ok(status_update(TaskState::Working, &task_id, &context_id)));
        // Mirror Java A2aTaskExecutionRegistry: taskId → worker, so `cancel`
        // can abort the drive (Java interrupts the worker thread).
        let worker_agent_id = agent_id.clone();
        let worker = tokio::spawn(async move {
            drive_agent(&agent_id, inputs, &request_ctx, tx).await
        });
        let execution = a2a_task_execution_registry::register(&task_id, worker.abort_handle());
        let worker_task_id = task_id.clone();
        tokio::spawn(async move {
            let drive_result = worker.await;
            if let Some(reg) = &execution {
                a2a_task_execution_registry::unregister(&worker_task_id, reg);
            }
            match drive_result {
                Err(join_err) if join_err.is_cancelled() => {
                    // Worker aborted by A2aTaskExecutionRegistry.cancel.
                    log::info!("RustA2aExecutor: taskId={} drive aborted", worker_task_id);
                }
                Err(join_err) => {
                    log::error!(
                        "RustA2aExecutor: agent {} drive join failed: {}",
                        worker_agent_id,
                        join_err
                    );
                    if executor_started {
                        timing.mark("executor_failed");
                    }
                }
                Ok(Err(e)) => {
                    log::error!(
                        "RustA2aExecutor: agent {} drive failed: {}",
                        worker_agent_id,
                        e.message()
                    );
                    if executor_started {
                        timing.mark("executor_failed");
                    }
                }
                Ok(Ok(())) => {
                    if executor_started {
                        timing.complete("executor_complete");
                    }
                }
            }
        });
        Box::pin(ReceiverStream::new(rx))
    }

    fn cancel(&self, ctx: ExecutorContext) -> BoxStream<'static, Result<StreamResponse, A2AError>> {
        // Mirror Java A2aAgentHandler.cancel → A2aTaskExecutionRegistry.cancel:
        // abort the in-flight worker (Java interrupts its thread), then report
        // the task as Canceled.
        a2a_task_execution_registry::cancel(&ctx.task_id);
        let task = Task {
            id: ctx.task_id,
            context_id: ctx.context_id,
            status: TaskStatus {
                state: TaskState::Canceled,
                message: None,
                timestamp: None,
            },
            artifacts: None,
            history: None,
            metadata: None,
        };
        Box::pin(stream::once(async move { Ok(StreamResponse::Task(task)) }))
    }
}

// Wire-map + message→inputs conversion now live in
// `server::server_message_convert_util` (mirrors Java
// `ServerMessageConvertUtil`); executor only calls them.

/// Resolve `agent_id` against the registries and feed mapped `StreamResponse`s
/// into `tx`. Mirrors `runner_native_run_agent_streaming`'s lookup + collection
/// logic, but streams mapped responses instead of collecting a JSON array.
async fn drive_agent(
    agent_id: &str,
    inputs: Value,
    request_ctx: &A2aRequestContext,
    tx: mpsc::Sender<Result<StreamResponse, A2AError>>,
) -> Result<(), BaseError> {
    let task_id = request_ctx.task_id();
    let context_id = request_ctx.session_id();
    let query = inputs
        .get("query")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    // Controller-agent registry first (navi-style; task_interaction -> input-required).
    if let Some(arc) = get_controller_agent(agent_id) {
        let agent = arc.lock().await;
        let session = create_agent_session(None, Some(agent_id));
        let input_event = if query.is_empty() {
            InputEvent::from_json(serde_json::Value::Object(serde_json::Map::new()))
        } else {
            InputEvent::from_text(&query)
        };
        let (chunks, _session) = agent.controller().stream(input_event, session).await?;
        for chunk in chunks {
            for resp in map_controller_chunk(&chunk, task_id, context_id) {
                if tx.send(Ok(resp)).await.is_err() {
                    return Ok(()); // receiver dropped (client cancelled / stream ended)
                }
            }
        }
        return Ok(());
    }

    // Duplex ReAct-agent registry — where the demo thin-shell agents live
    // (navi-agent & friends register here from `duplex_native_create`). The
    // pre-sink java path resolved these via the JAVA Runner registry +
    // thin-shell invoke (`Runner.runAgent` -> `resolveJavaAgent`); the rust
    // executor must check this registry or every demo SendMessage fails with
    // "not found in any registry". Stream yields `ControllerOutputChunk`s,
    // same mapping as the controller branch. Session id = A2A contextId so
    // multi-turn context (engine keyed by session id) survives across turns.
    // Full `inputs` (query + metadata.deviceId + conversation_id) — not query-only.
    if let Some(arc) = get_duplex_react_agent(agent_id) {
        return drive_duplex_react_agent(arc, inputs, agent_id, request_ctx, tx).await;
    }

    // React-agent registry (token streaming; no input-required).
    if let Some(arc) = get_react_agent(agent_id) {
        let mut session = create_agent_session(None, Some(agent_id));
        let rx = session.take_stream_rx().unwrap_or_else(|| {
            let (_, rx) = tokio::sync::mpsc::channel(1);
            rx
        });
        let q = query;
        let arc_clone = arc.clone();
        let agent_task = tokio::spawn(async move {
            let mut agent = arc_clone.lock().await;
            let _ = agent.react_loop_stream(&mut session, &q).await;
        });
        let mut s = ReceiverStream::new(rx);
        // Accumulated llm_output deltas. The react loop's streamed answer
        // omits `output` (core `streaming_completion_payload`: no duplicate
        // replay), so the terminal artifact would carry no text — and the
        // caller's merge resolves the envelope to the LAST token delta,
        // truncating the answer to a fragment. Emit the accumulated text as
        // a full-text terminal artifact before the Completed state goes out
        // (duplex parity: its task_completion artifact carries the full
        // text, which is why the duplex path never truncated).
        let mut delta_text = String::new();
        while let Some(schema) = s.next().await {
            if schema.type_ == "llm_output" {
                if let Some(t) = schema.payload.get("content").and_then(Value::as_str) {
                    delta_text.push_str(t);
                }
            }
            if schema.type_ == "answer"
                && !schema
                    .payload
                    .get("output")
                    .and_then(Value::as_str)
                    .map(|t| !t.trim().is_empty())
                    .unwrap_or(false)
                && !delta_text.trim().is_empty()
            {
                let full = artifact_update_with_meta(
                    &delta_text,
                    task_id,
                    context_id,
                    true,
                    None,
                );
                if tx.send(Ok(full)).await.is_err() {
                    break;
                }
            }
            for resp in map_react_schema(&schema, task_id, context_id) {
                if tx.send(Ok(resp)).await.is_err() {
                    break;
                }
            }
        }
        let _ = agent_task.await;
        return Ok(());
    }

    Err(build_error(
        StatusCode::SysOperationError,
        format!("Agent {} not found in any registry", agent_id),
    ))
}

/// Drive a duplex ReAct DA (navi/…) for one A2A task.
///
/// Mirrors Java `RunnerA2aAgentHandler.stream` + `OpenJiuwenA2aAgentExecutor.processStreaming`:
/// - inject/register `background_delegation_a2a_task_id` so barge handoff can settle
/// - map mid-flight `agent_stream_event` frames to ArtifactUpdates (SA-A2A tab)
/// - the round-end TASK_COMPLETION chunk ends the parallel stream (Java
///   `ReActTaskExecutor` round-end guarantee), so the loop exits on `Ok(None)`
///   and settles via the deferred/U*d chain — no stream-side grace needed
#[cfg(test)]
mod tests {
    use super::*;

    /// Regression for the demo regression found 2026-08-02: after the A2A
    /// transport sink, demo agents (navi-agent) live ONLY in the duplex
    /// registry — `drive_agent` used to check controller/react registries and
    /// fail every SendMessage with "not found in any registry". A registered
    /// duplex agent must be found (the drive then fails later on the offline
    /// model call, but never with the not-found error).
    #[tokio::test]
    async fn drive_agent_finds_duplex_registry_agents() {
        use crate::duplexagent::agent_registry::{register_duplex_react_agent, remove_duplex_react_agent};
        use crate::duplexagent::duplex_react_agent::DuplexReActAgent;
        use crate::duplexagent::react::react_runtime_config::ReactRuntimeConfig;
        use crate::agent_base::agent_card::AgentCard;
        use crate::agent_base::react_config::ReActConfig;
        use std::sync::Arc;

        let mut rc = ReActConfig::new();
        rc.configure_model_client("OpenAI", "key", "https://x/v1", "m", false);
        let card = AgentCard::new("a2a-duplex-test", "A2aDuplexTest", "test host");
        let agent = DuplexReActAgent::new(card, ReactRuntimeConfig::new(rc, "sys"), None)
            .await
            .expect("offline agent builds");
        register_duplex_react_agent("a2a-duplex-test", Arc::clone(&agent));

        let (tx, mut rx) = mpsc::channel(8);
        let request_ctx = A2aRequestContext::builder().task_id("t1").session_id("c1").build();
        let result = drive_agent(
            "a2a-duplex-test",
            serde_json::json!({"query": "hi"}),
            &request_ctx,
            tx,
        )
        .await;
        remove_duplex_react_agent("a2a-duplex-test");
        let mut emitted = Vec::new();
        while let Ok(r) = rx.try_recv() {
            emitted.push(r);
        }

        match result {
            // The duplex controller maps the offline-model loop failure into a
            // terminal `task_failed` chunk rather than propagating — so Ok(())
            // here means the agent WAS resolved and driven end-to-end.
            Ok(()) => assert!(
                !emitted.is_empty(),
                "duplex agent driven: the loop failure must surface as an emitted task, got nothing"
            ),
            Err(e) => assert!(
                !e.message().contains("not found in any registry"),
                "duplex-registered agent must be resolved, got: {}",
                e.message()
            ),
        }
    }

    #[test]
    fn message_to_agent_inputs_copies_metadata_device_id() {
        let mut meta = HashMap::new();
        meta.insert("deviceId".to_string(), serde_json::json!("demo-device-001"));
        meta.insert("query".to_string(), serde_json::json!("导航去陆家嘴"));
        let mut message = Message::new(Role::User, vec![Part::text("导航去陆家嘴")]);
        message.context_id = Some("ctx-1".to_string());
        message.task_id = Some("task-1".to_string());
        message.metadata = Some(meta);

        let inputs = server_message_convert_util::message_to_inputs(
            &message, "task-fallback", "ctx-fallback",
        );
        assert_eq!(
            inputs.get("deviceId").and_then(|v| v.as_str()),
            Some("demo-device-001")
        );
        assert_eq!(
            inputs.get("query").and_then(|v| v.as_str()),
            Some("导航去陆家嘴")
        );
        assert_eq!(
            inputs.get("conversation_id").and_then(|v| v.as_str()),
            Some("ctx-1")
        );
    }
}
