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
use std::time::Duration;

use futures::stream::{self, BoxStream, StreamExt};
use serde_json::{json, Map, Value};
use tokio::sync::mpsc;
use tokio::time::{sleep_until, Instant};
use tokio_stream::wrappers::ReceiverStream;

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::controller::schema::event::InputEvent;
use crate::duplexagent::schema::deferred_a2a_handoff_settle as deferred_a2a_settle;
use crate::extension::a2a::server::{
    A2AError, AgentExecutor, ExecutorContext, Message, Part, Role, StreamResponse, Task, TaskState,
    TaskStatus,
};
use crate::extension::a2a::stream_mapper::{
    artifact_update, artifact_update_with_meta, attach_terminal_message, chunk_is_agent_end,
    complete_responses, extract_payload_text, is_terminal_task_response, llm_delta_text,
    map_controller_chunk, map_react_schema, settle_text_from_accumulated, status_update,
    task_state, with_deferred_a2a_task_id, A2A_ARTIFACT_STATUS_DELEGATION_PROGRESS,
    A2A_ARTIFACT_STATUS_KEY, SUPERSEDED_HANDOFF_FALLBACK_OUTPUT,
};
use crate::extension::a2a::transformer::from_a2a_message;
use crate::session::session::create_agent_session;
use crate::session::stream::StreamMode;

use crate::extension::a2a::agent_registry::{
    get_controller_agent, get_duplex_react_agent, get_react_agent,
};

/// After DA emits AGENT_END (e.g. barge handoff_close) without a following
/// `task_completion`, wait this long for a terminal controller chunk before
/// synthesizing A2A COMPLETE — otherwise SA invoke waiters hang forever.
const AGENT_END_SETTLE_GRACE: Duration = Duration::from_secs(2);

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
        let task_id: String = ctx.task_id.clone();
        let context_id: String = ctx.context_id.clone();
        // Mirror Java OpenJiuwenA2aAgentExecutor → ServerMessageConvertUtil.messageToInputs:
        // full metadata (incl. deviceId) must reach the DA session / CmsFactScope.
        let inputs = ctx
            .message
            .as_ref()
            .map(|m| message_to_agent_inputs(m, &task_id, &context_id))
            .unwrap_or_else(|| Value::Object(Map::new()));
        let agent_id = self.agent_id.clone();

        let (tx, rx) = mpsc::channel::<Result<StreamResponse, A2AError>>(64);
        // Emit Working as StatusUpdate so SA first_event matches the Java
        // emitter.startWork() shape (eventKind=status_update), not bare Task.
        let _ = tx.try_send(Ok(status_update(TaskState::Working, &task_id, &context_id)));
        tokio::spawn(async move {
            if let Err(e) = drive_agent(&agent_id, inputs, &task_id, &context_id, tx).await {
                log::error!(
                    "RustA2aExecutor: agent {} drive failed: {}",
                    agent_id,
                    e.message()
                );
            }
        });
        Box::pin(ReceiverStream::new(rx))
    }

    fn cancel(&self, ctx: ExecutorContext) -> BoxStream<'static, Result<StreamResponse, A2AError>> {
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

/// Wire-map an inbound LF [`Message`] and convert via [`from_a2a_message`],
/// mirroring Java `ServerMessageConvertUtil.messageToInputs`.
fn message_to_agent_inputs(message: &Message, task_id: &str, context_id: &str) -> Value {
    let mut wire = Map::new();
    if !message.message_id.is_empty() {
        wire.insert(
            "message_id".to_string(),
            Value::String(message.message_id.clone()),
        );
    }
    let cid = message
        .context_id
        .as_deref()
        .filter(|s| !s.is_empty())
        .unwrap_or(context_id);
    if !cid.is_empty() {
        wire.insert("context_id".to_string(), Value::String(cid.to_string()));
    }
    let tid = message
        .task_id
        .as_deref()
        .filter(|s| !s.is_empty())
        .unwrap_or(task_id);
    if !tid.is_empty() {
        wire.insert("task_id".to_string(), Value::String(tid.to_string()));
    }
    if let Some(meta) = &message.metadata {
        let meta_obj: Map<String, Value> =
            meta.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        wire.insert("metadata".to_string(), Value::Object(meta_obj));
    }
    let parts: Vec<Value> = message
        .parts
        .iter()
        .filter_map(|p| p.as_text().map(|t| json!({ "text": t })))
        .collect();
    wire.insert("parts".to_string(), Value::Array(parts));

    match from_a2a_message(&Value::Object(wire)) {
        Ok(inputs) => inputs,
        Err(e) => {
            log::warn!(
                "RustA2aExecutor: from_a2a_message failed ({}); falling back to parts text",
                e.message()
            );
            let query = message
                .parts
                .iter()
                .find_map(|p| p.as_text().map(|s| s.to_string()))
                .unwrap_or_default();
            json!({ "query": query })
        }
    }
}

/// Resolve `agent_id` against the registries and feed mapped `StreamResponse`s
/// into `tx`. Mirrors `runner_native_run_agent_streaming`'s lookup + collection
/// logic, but streams mapped responses instead of collecting a JSON array.
async fn drive_agent(
    agent_id: &str,
    inputs: Value,
    task_id: &str,
    context_id: &str,
    tx: mpsc::Sender<Result<StreamResponse, A2AError>>,
) -> Result<(), BaseError> {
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
        return drive_duplex_react_agent(arc, inputs, agent_id, task_id, context_id, tx).await;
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
        while let Some(schema) = s.next().await {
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
/// - after AGENT_END without task_completion, grace-settle so SA does not hang
async fn drive_duplex_react_agent(
    arc: std::sync::Arc<crate::duplexagent::duplex_react_agent::DuplexReActAgent>,
    inputs: Value,
    agent_id: &str,
    task_id: &str,
    context_id: &str,
    tx: mpsc::Sender<Result<StreamResponse, A2AError>>,
) -> Result<(), BaseError> {
    if arc.runtime_config().is_llm_streaming() {
        log::info!(
            "RustA2aExecutor: duplex agent {} llm_streaming=true (mid-flight llm_output → artifacts)",
            agent_id
        );
    } else {
        log::warn!(
            "RustA2aExecutor: duplex agent {} llm_streaming=false — answer/POI artifacts will bunch at end",
            agent_id
        );
    }
    let inputs = with_deferred_a2a_task_id(inputs, task_id);
    if inputs
        .get("deviceId")
        .and_then(|v| v.as_str())
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false)
    {
        log::info!(
            "RustA2aExecutor: duplex agent {} inputs carry deviceId (Context Hub scope)",
            agent_id
        );
    } else {
        log::warn!(
            "RustA2aExecutor: duplex agent {} inputs missing deviceId — Context Hub may fail-closed",
            agent_id
        );
    }
    log::info!(
        "RustA2aExecutor: duplex agent {} bind deferred a2aTaskId={}",
        agent_id,
        task_id
    );
    // Deliberately NO `register` here. Gold `RunnerA2aAgentHandler.handleStream`
    // only does `bindA2aTaskId` + `withDeferredA2aTaskId`; it never opens a settle
    // slot. A pending slot is a *promise* that something will later `complete()`
    // it, and java only makes that promise from the three paths that keep it:
    // `ReactLoop.publishStagingAsBackgroundCompletion` (a U*d really went out),
    // `InFlightLocalToolInterruptRail` (hadPlaceholder == true), and the MCP
    // async-task rails.
    //
    // Registering unconditionally broke `settle_duplex_stream_end`'s
    // `has_pending` guard: when a local tool finished *before* the barge scan
    // (hadPlaceholder == false → `[BARGE-REAL-T]` branch, which by design
    // publishes nothing), java takes `da skip await (no pending slot)` and
    // settles the A2A task immediately, so the POI list reaches SA at once.
    // Rust instead found the phantom slot, entered `da await begin`, and hung
    // the whole 600s timeout before falling back — the interrupted result never
    // made it back to the navi column, never arrived as a background delegation,
    // and its stale SA placeholder kept re-appearing in later
    // `needingPlaceholder` scans as a duplicate navi-agent box.
    let session = create_agent_session(Some(context_id), Some(agent_id));
    let mut stream = arc
        .stream_via_controller(inputs, &session, Some(vec![StreamMode::Output]))
        .await?;

    deferred_a2a_settle::bind_a2a_task_id(Some(task_id.to_string()), async {
        let mut answer = String::new();
        let mut sent_terminal = false;
        let mut agent_end_deadline: Option<Instant> = None;

        loop {
            let next = if let Some(deadline) = agent_end_deadline {
                tokio::select! {
                    biased;
                    chunk = stream.next() => chunk,
                    _ = sleep_until(deadline) => {
                        log::warn!(
                            "RustA2aExecutor: agent {} AGENT_END grace expired without task_completion; settling A2A taskId={}",
                            agent_id,
                            task_id
                        );
                        break;
                    }
                }
            } else {
                stream.next().await
            };

            let chunk = match next {
                Ok(Some(c)) => c,
                Ok(None) => break,
                Err(e) => return Err(e),
            };

            if chunk.controller_payload.type_ == "llm_output" {
                if let Some(d) = llm_delta_text(&chunk.controller_payload) {
                    answer.push_str(&d);
                }
            }
            if chunk_is_agent_end(&chunk) {
                agent_end_deadline = Some(Instant::now() + AGENT_END_SETTLE_GRACE);
            }

            let mut mapped = map_controller_chunk(&chunk, task_id, context_id);
            // Gold `OpenJiuwenA2aAgentExecutor.processStreaming`: the settling
            // chunk's own `output`/`response` wins, and `accumulatedText` is the
            // fallback. Preferring the accumulator instead let a superseded
            // round's token stream overwrite the real settle body — the SA then
            // merged 「为您找到多个地点，选择第几个呢？…」 spliced with
            // 【da_planned_tools】/【da_tool_done】 noise into one artifact.
            let terminal_text = extract_payload_text(&chunk.controller_payload).or_else(|| {
                if answer.is_empty() {
                    None
                } else {
                    Some(answer.clone())
                }
            });
            attach_terminal_message(&mut mapped, terminal_text.as_deref(), task_id, context_id);
            if mapped.iter().any(is_terminal_task_response) {
                sent_terminal = true;
            }
            for resp in mapped {
                if tx.send(Ok(resp)).await.is_err() {
                    return Ok(()); // receiver dropped
                }
            }
            if sent_terminal {
                break;
            }
        }

        if !sent_terminal {
            settle_duplex_stream_end(&tx, task_id, context_id, &answer).await;
        }
        Ok(())
    })
    .await
}

/// Java `withDeferredA2aTaskId` — stamp A2A task id onto duplex inputs.
/// After duplex stream ends without a terminal Task: await deferred U*d settle
/// (Java `tryCompleteFromDeferredHandoffSettle`), else synthesize COMPLETE
/// (`completeFromNonSettlingStreamEnd`).
///
/// Progress results rearm the pending slot and continue awaiting; only
/// answer/error/interrupted Complete, and input_required opens InputRequired.
async fn settle_duplex_stream_end(
    tx: &mpsc::Sender<Result<StreamResponse, A2AError>>,
    task_id: &str,
    context_id: &str,
    accumulated: &str,
) {
    if !deferred_a2a_settle::has_pending(task_id) {
        log::info!(
            "[DEFERRED-SETTLE] da skip await (no pending slot) taskId={} contextId={}",
            task_id,
            context_id
        );
    } else {
        let timeout =
            Duration::from_secs(deferred_a2a_settle::resolve_deferred_handoff_timeout_seconds());
        log::info!(
            "[DEFERRED-SETTLE] da await begin taskId={} contextId={} timeoutSec={}",
            task_id,
            context_id,
            timeout.as_secs()
        );
        while deferred_a2a_settle::has_pending(task_id) {
            log::info!(
                "[{}] Waiting up to {}s for deferred handoff settle",
                task_id,
                timeout.as_secs()
            );
            let Some(settled) = deferred_a2a_settle::await_result(task_id, timeout).await else {
                log::warn!(
                    "[DEFERRED-SETTLE] da await empty/timeout taskId={} contextId={}",
                    task_id,
                    context_id
                );
                break;
            };
            let result_type = settled.get("result_type").cloned().unwrap_or(Value::Null);
            let text = settled
                .get("output")
                .and_then(|v| v.as_str())
                .or_else(|| settled.get("response").and_then(|v| v.as_str()))
                .unwrap_or("");
            log::info!(
                "[DEFERRED-SETTLE] da await got taskId={} resultType={} outputLen={}",
                task_id,
                result_type,
                text.len()
            );
            if deferred_a2a_settle::is_delegation_progress_type(Some(&result_type)) {
                if !text.trim().is_empty() {
                    // Java `delegationProgressMetadata`: mark mid-flight progress
                    // with `status=7` (+ optional `stage` from `_meta.stage`),
                    // mirroring the DA→SA code the SA relies on.
                    let mut meta = HashMap::from([(
                        A2A_ARTIFACT_STATUS_KEY.to_string(),
                        Value::from(A2A_ARTIFACT_STATUS_DELEGATION_PROGRESS),
                    )]);
                    if let Some(stage) = settled
                        .get("_meta")
                        .and_then(|v| v.get("stage"))
                        .and_then(|v| v.as_str())
                    {
                        meta.insert("stage".to_string(), Value::String(stage.to_string()));
                    }
                    if tx
                        .send(Ok(artifact_update_with_meta(
                            text,
                            task_id,
                            context_id,
                            false,
                            Some(meta),
                        )))
                        .await
                        .is_err()
                    {
                        return;
                    }
                }
                // Java `rearmDeferredHandoff` → register again and keep awaiting.
                deferred_a2a_settle::register(task_id);
                continue;
            }
            if is_deferred_input_required_type(&result_type) {
                let prompt = if text.trim().is_empty() {
                    "请补充所需信息后继续"
                } else {
                    text
                };
                log::info!(
                    "[DEFERRED-SETTLE] da emit requiresInput taskId={} resultType={} promptLen={}",
                    task_id,
                    result_type,
                    prompt.len()
                );
                if !prompt.is_empty() {
                    if tx
                        .send(Ok(artifact_update(prompt, task_id, context_id, false)))
                        .await
                        .is_err()
                    {
                        return;
                    }
                }
                let _ = tx
                    .send(Ok(task_state(
                        TaskState::InputRequired,
                        task_id,
                        context_id,
                    )))
                    .await;
                return;
            }
            if !is_settling_complete_type(&result_type) {
                log::info!(
                    "[{}] Deferred handoff settle ignored non-terminal resultType={}",
                    task_id,
                    result_type
                );
                break;
            }
            let settle_body = if text.trim().is_empty() {
                SUPERSEDED_HANDOFF_FALLBACK_OUTPUT
            } else {
                text
            };
            log::info!(
                "[DEFERRED-SETTLE] da emit complete OK taskId={} contextId={} resultType={} outputLen={}",
                task_id,
                context_id,
                result_type,
                settle_body.len()
            );
            // Java `settleCompleteMetadata`: `settled.get("error")` selects the
            // DA→SA code — 8 (answer) vs 9 (error/cancelled). Without this the
            // error payload (deferred_a2a_handoff_settle::fail writes
            // {"error": true, ...}) would surface as a normal completion.
            let is_error = settled
                .get("error")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            for resp in complete_responses(settle_body, task_id, context_id, is_error) {
                if tx.send(Ok(resp)).await.is_err() {
                    return;
                }
            }
            return;
        }
    }

    let settle_text = settle_text_from_accumulated(accumulated);
    log::warn!(
        "[DEFERRED-SETTLE] da handoff-complete-fallback taskId={} contextId={} bodyLen={}",
        task_id,
        context_id,
        settle_text.len()
    );
    for resp in complete_responses(settle_text, task_id, context_id, false) {
        if tx.send(Ok(resp)).await.is_err() {
            return;
        }
    }
}

/// Mirrors Java `OpenJiuwenA2aAgentExecutor.isSettlingCompleteType`.
fn is_settling_complete_type(result_type: &Value) -> bool {
    result_type
        .as_str()
        .map(|s| {
            let n = s.trim();
            n.eq_ignore_ascii_case("answer")
                || n.eq_ignore_ascii_case("error")
                || n.eq_ignore_ascii_case("interrupted")
        })
        .unwrap_or(false)
}

/// Mirrors Java `OpenJiuwenA2aAgentExecutor.isInputRequiredType` (gated tools
/// included).
fn is_deferred_input_required_type(result_type: &Value) -> bool {
    result_type
        .as_str()
        .map(|s| {
            let n = s.trim();
            n.eq_ignore_ascii_case("input_required") || n.eq_ignore_ascii_case("tool_call_gated")
        })
        .unwrap_or(false)
}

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
        use crate::duplexagent::duplex_react_agent::DuplexReActAgent;
        use crate::duplexagent::react::react_runtime_config::ReactRuntimeConfig;
        use crate::extension::a2a::agent_registry::{
            register_duplex_react_agent, remove_duplex_react_agent,
        };
        use crate::single_agent::agent_card::AgentCard;
        use crate::single_agent::react_agent_config::ReActAgentConfig;
        use std::sync::Arc;

        let mut rc = ReActAgentConfig::new();
        rc.configure_model_client("OpenAI", "key", "https://x/v1", "m", false);
        let card = AgentCard::new("a2a-duplex-test", "A2aDuplexTest", "test host");
        let agent = DuplexReActAgent::new(card, ReactRuntimeConfig::new(rc, "sys"), None)
            .await
            .expect("offline agent builds");
        register_duplex_react_agent("a2a-duplex-test", Arc::clone(&agent));

        let (tx, mut rx) = mpsc::channel(8);
        let result = drive_agent(
            "a2a-duplex-test",
            serde_json::json!({"query": "hi"}),
            "t1",
            "c1",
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

        let inputs = message_to_agent_inputs(&message, "task-fallback", "ctx-fallback");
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
