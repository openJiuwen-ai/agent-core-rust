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
//! Deferred handoff / background delegation settle: the Rust react loop
//! (`react_task_executor::settle_deferred_a2a_handoff`) already normalizes
//! `background_delegation_handoff` to `answer` and resolves the deferred slot
//! inline — so this executor never sees that chunk type, and the Java
//! `tryCompleteFromDeferredHandoffSettle` has no Rust counterpart at this
//! layer (the logic lives one level down, inside the react loop).

use futures::stream::{self, BoxStream, StreamExt};
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;

use openjiuwen_core::common::exception::{build_error, BaseError, StatusCode};
use openjiuwen_core::controller::schema::controller_output::{
    ControllerOutputChunk, ControllerOutputPayload,
};
use openjiuwen_core::controller::schema::data_frame::DataFrame;
use openjiuwen_core::controller::schema::event::InputEvent;
use openjiuwen_core::extension::a2a::server::{
    A2AError, AgentExecutor, Artifact, ExecutorContext, Message, Part, Role, StreamResponse,
    Task, TaskArtifactUpdateEvent, TaskState, TaskStatus,
};
use openjiuwen_core::session::session::create_agent_session;
use openjiuwen_core::session::stream::OutputSchema;

use crate::registry::{get_controller_agent, get_duplex_react_agent, get_react_agent};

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
    fn execute(&self, ctx: ExecutorContext) -> BoxStream<'static, Result<StreamResponse, A2AError>> {
        let task_id: String = ctx.task_id.clone();
        let context_id: String = ctx.context_id.clone();
        let query: String = ctx
            .message
            .as_ref()
            .and_then(|m| m.parts.iter().find_map(|p| p.as_text().map(|s| s.to_string())))
            .unwrap_or_default();
        let agent_id = self.agent_id.clone();

        let (tx, rx) = mpsc::channel::<Result<StreamResponse, A2AError>>(64);
        // Emit Working immediately so the SSE response commits headers before
        // the DA LLM runs. Without this, clients block in sendStreamingStart
        // until the first real artifact (~full DA latency).
        let _ = tx.try_send(Ok(task_state(
            TaskState::Working,
            &task_id,
            &context_id,
        )));
        crate::TOKIO_RUNTIME.spawn(async move {
            if let Err(e) = drive_agent(&agent_id, &query, &task_id, &context_id, tx).await {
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

/// Resolve `agent_id` against the registries and feed mapped `StreamResponse`s
/// into `tx`. Mirrors `runner_native_run_agent_streaming`'s lookup + collection
/// logic, but streams mapped responses instead of collecting a JSON array.
async fn drive_agent(
    agent_id: &str,
    query: &str,
    task_id: &str,
    context_id: &str,
    tx: mpsc::Sender<Result<StreamResponse, A2AError>>,
) -> Result<(), BaseError> {
    // Controller-agent registry first (navi-style; task_interaction -> input-required).
    if let Some(arc) = get_controller_agent(agent_id) {
        let agent = arc.lock().await;
        let session = create_agent_session(None, Some(agent_id));
        let input_event = if query.is_empty() {
            InputEvent::from_json(serde_json::Value::Object(serde_json::Map::new()))
        } else {
            InputEvent::from_text(query)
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
    if let Some(arc) = get_duplex_react_agent(agent_id) {
        let session = create_agent_session(Some(context_id), Some(agent_id));
        let inputs = serde_json::json!({"query": query});
        let mut stream = arc.stream_via_controller(inputs, &session, None).await?;
        let mut answer = String::new();
        while let Some(chunk) = stream.next().await? {
            if chunk.controller_payload.type_ == "llm_output" {
                if let Some(d) = llm_delta_text(&chunk.controller_payload) {
                    answer.push_str(&d);
                }
            }
            let mut mapped = map_controller_chunk(&chunk, task_id, context_id);
            let terminal_text = if !answer.is_empty() {
                Some(answer.clone())
            } else {
                extract_payload_text(&chunk.controller_payload)
            };
            attach_terminal_message(&mut mapped, terminal_text.as_deref(), task_id, context_id);
            for resp in mapped {
                if tx.send(Ok(resp)).await.is_err() {
                    return Ok(()); // receiver dropped
                }
            }
        }
        return Ok(());
    }

    // React-agent registry (token streaming; no input-required).
    if let Some(arc) = get_react_agent(agent_id) {
        let mut session = create_agent_session(None, Some(agent_id));
        let rx = session.take_stream_rx().unwrap_or_else(|| {
            let (_, rx) = tokio::sync::mpsc::channel(1);
            rx
        });
        let q = query.to_string();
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

/// Map a controller output chunk to zero or more `StreamResponse`s.
fn map_controller_chunk(
    chunk: &ControllerOutputChunk,
    task_id: &str,
    context_id: &str,
) -> Vec<StreamResponse> {
    let payload = &chunk.controller_payload;
    let text = extract_payload_text(payload);
    match payload.type_.as_str() {
        "task_interaction" => {
            let mut v = Vec::with_capacity(2);
            if let Some(t) = &text {
                v.push(artifact_update(t, task_id, context_id, false));
            }
            v.push(task_state(TaskState::InputRequired, task_id, context_id));
            v
        }
        "task_completion" => {
            let mut v = Vec::with_capacity(2);
            if let Some(t) = &text {
                v.push(artifact_update(t, task_id, context_id, true));
            }
            v.push(task_state(TaskState::Completed, task_id, context_id));
            v
        }
        "task_failed" => vec![task_state(TaskState::Failed, task_id, context_id)],
        // Mid-flight token deltas — non-terminal artifact only (must NOT
        // complete). 2c-β-9 made the duplex stream preserve the `llm_output`
        // frame type, and the streamed-answer completion intentionally omits
        // the text — without this arm the demo's whole answer was dropped and
        // SendMessage returned `Completed` with empty artifacts.
        "llm_output" | "llm_reasoning" => llm_delta_text(payload)
            .map(|t| vec![artifact_update(&t, task_id, context_id, false)])
            .unwrap_or_default(),
        "processing" | "all_tasks_processed" => text
            .map(|t| vec![artifact_update(&t, task_id, context_id, false)])
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// Extract the delta text from an `llm_output`/`llm_reasoning` wrapper
/// payload — `DataFrame::Json` wrapping the raw `OutputSchema` payload, which
/// carries the token(s) under `content`.
fn llm_delta_text(payload: &ControllerOutputPayload) -> Option<String> {
    for df in &payload.data {
        if let DataFrame::Json { data } = df {
            if let Some(c) = data.get("content").and_then(|v| v.as_str()) {
                if !c.is_empty() {
                    return Some(c.to_string());
                }
            }
        }
    }
    None
}

/// Map a react-agent `OutputSchema` to zero or more `StreamResponse`s.
///
/// Settle rules mirror the Java `OpenJiuwenA2aAgentExecutor` (per A2A task):
/// - terminal `answer` chunk (`type_="answer"`)            → `ArtifactUpdate` + `Task(Completed)`
/// - `result_type=input_required`                          → `ArtifactUpdate` + `Task(InputRequired)`
/// - `type_="error"`                                       → `Task(Failed)`
/// - `result_type=delegation_progress`                     → non-terminal `ArtifactUpdate` only
/// - `llm_output`/`llm_reasoning` (carry `result_type=answer` but are mid-flight tokens) →
///   non-terminal `ArtifactUpdate` only (must NOT Complete on the first token)
/// - `result_type=background_delegation_handoff` → **never seen here**: the Rust
///   react loop (`react_task_executor::settle_deferred_a2a_handoff`) already
///   normalizes it to `answer` before it reaches the stream, and resolves the
///   deferred handoff inline (unlike the Java path, which deferred this to the
///   A2A executor via `DeferredA2aHandoffSettle`). So the Java
///   `tryCompleteFromDeferredHandoffSettle` has no Rust counterpart at this
///   layer — the logic lives one level down, inside the react loop.
fn map_react_schema(
    schema: &OutputSchema,
    task_id: &str,
    context_id: &str,
) -> Vec<StreamResponse> {
    let result_type = schema
        .payload
        .get("result_type")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_ascii_lowercase());
    let output_text = || {
        schema
            .payload
            .get("output")
            .and_then(|v| v.as_str())
            .or_else(|| schema.payload.get("content").and_then(|v| v.as_str()))
    };

    match schema.type_.as_str() {
        "llm_output" | "llm_reasoning" => {
            // Mid-flight token deltas — non-terminal artifact only, even though
            // they carry `result_type=answer`. Surfacing `content` (the delta).
            schema
                .payload
                .get("content")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .map(|t| vec![artifact_update(t, task_id, context_id, false)])
                .unwrap_or_default()
        }
        "answer" => {
            // Terminal answer chunk. The Java executor only Completes on the
            // settling chunk body (force-finish answer), never on `llm_output`
            // deltas — matched here by gating on `type_="answer"`.
            let mut v = Vec::with_capacity(2);
            if let Some(t) = output_text() {
                v.push(artifact_update(t, task_id, context_id, true));
            }
            v.push(task_state(TaskState::Completed, task_id, context_id));
            v
        }
        "error" => vec![task_state(TaskState::Failed, task_id, context_id)],
        _ => {
            // No `type_` signal — settle purely on `result_type` (covers the
            // `delegation_progress` and `input_required` chunks the react loop
            // emits without a distinct `type_`, plus any custom settle types).
            match result_type.as_deref() {
                Some("input_required") => {
                    let mut v = Vec::with_capacity(2);
                    if let Some(t) = output_text() {
                        v.push(artifact_update(t, task_id, context_id, false));
                    }
                    v.push(task_state(TaskState::InputRequired, task_id, context_id));
                    v
                }
                Some("delegation_progress") => output_text()
                    .map(|t| vec![artifact_update(&t, task_id, context_id, false)])
                    .unwrap_or_default(),
                Some("answer") => {
                    let mut v = Vec::with_capacity(2);
                    if let Some(t) = output_text() {
                        v.push(artifact_update(t, task_id, context_id, true));
                    }
                    v.push(task_state(TaskState::Completed, task_id, context_id));
                    v
                }
                Some("error") | Some("interrupted") => {
                    vec![task_state(TaskState::Failed, task_id, context_id)]
                }
                _ => Vec::new(), // tool_call / tool_result / llm_usage - not surfaced as artifacts
            }
        }
    }
}

/// Attach the reply text to terminal Task responses' `status.message`.
///
/// a2a-server-lf's blocking `send_message` returns the executor's terminal
/// Task VERBATIM (`handler.rs:609`: `Some(StreamResponse::Task(task)) =>
/// SendMessageResponse::Task(task)`) — reply text that only went out as
/// `ArtifactUpdate`s would be dropped from the SendMessage response. The
/// pre-sink java executor put the reply in `status.message`; mirror that
/// shape. Terminal states: Completed (final answer) and InputRequired
/// (clarification prompt). Failed tasks stay message-less.
fn attach_terminal_message(
    mapped: &mut [StreamResponse],
    text: Option<&str>,
    task_id: &str,
    context_id: &str,
) {
    let Some(text) = text.filter(|t| !t.is_empty()) else { return };
    for resp in mapped.iter_mut() {
        let StreamResponse::Task(t) = resp else { continue };
        if !matches!(t.status.state, TaskState::Completed | TaskState::InputRequired) {
            continue;
        }
        if t.status.message.is_some() {
            continue;
        }
        let mut m = Message::new(Role::Agent, vec![Part::text(text.to_string())]);
        m.context_id = Some(context_id.to_string());
        m.task_id = Some(task_id.to_string());
        t.status.message = Some(m);
    }
}

/// Extract displayable text from a controller payload's DataFrames.
fn extract_payload_text(payload: &ControllerOutputPayload) -> Option<String> {
    for df in &payload.data {
        match df {
            DataFrame::Json { data } => {
                if let Some(obj) = data.as_object() {
                    if let Some(out) = obj.get("output").and_then(|v| v.as_str()) {
                        if !out.is_empty() {
                            return Some(out.to_string());
                        }
                    }
                    if let Some(resp) = obj.get("response").and_then(|v| v.as_str()) {
                        if !resp.is_empty() {
                            return Some(resp.to_string());
                        }
                    }
                }
            }
            DataFrame::Text { text } => {
                if !text.trim().is_empty() {
                    return Some(text.clone());
                }
            }
            _ => {}
        }
    }
    None
}

fn artifact_update(text: &str, task_id: &str, context_id: &str, last_chunk: bool) -> StreamResponse {
    StreamResponse::ArtifactUpdate(TaskArtifactUpdateEvent {
        task_id: task_id.to_string(),
        context_id: context_id.to_string(),
        artifact: Artifact {
            artifact_id: "agent-response".to_string(),
            name: None,
            description: None,
            parts: vec![Part::text(text.to_string())],
            metadata: None,
            extensions: None,
        },
        append: Some(true),
        last_chunk: Some(last_chunk),
        metadata: None,
    })
}

fn task_state(state: TaskState, task_id: &str, context_id: &str) -> StreamResponse {
    StreamResponse::Task(Task {
        id: task_id.to_string(),
        context_id: context_id.to_string(),
        status: TaskStatus {
            state,
            message: None,
            timestamp: None,
        },
        artifacts: None,
        history: None,
        metadata: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use openjiuwen_core::controller::schema::controller_output::ControllerOutputPayload;
    use openjiuwen_core::controller::schema::data_frame::DataFrame;

    fn chunk(payload: ControllerOutputPayload) -> ControllerOutputChunk {
        ControllerOutputChunk::new(0, payload)
    }

    /// Regression for the demo regression found 2026-08-02: after the A2A
    /// transport sink, demo agents (navi-agent) live ONLY in the duplex
    /// registry — `drive_agent` used to check controller/react registries and
    /// fail every SendMessage with "not found in any registry". A registered
    /// duplex agent must be found (the drive then fails later on the offline
    /// model call, but never with the not-found error).
    #[tokio::test]
    async fn drive_agent_finds_duplex_registry_agents() {
        use crate::registry::{register_duplex_react_agent, remove_duplex_react_agent};
        use openjiuwen_core::duplexagent::react::react_controller_agent::DuplexReActAgent;
        use openjiuwen_core::duplexagent::react::react_runtime_config::ReactRuntimeConfig;
        use openjiuwen_core::single_agent::agent_card::AgentCard;
        use openjiuwen_core::single_agent::react_agent_config::ReActAgentConfig;
        use std::sync::Arc;

        let mut rc = ReActAgentConfig::new();
        rc.configure_model_client("OpenAI", "key", "https://x/v1", "m", false);
        let card = AgentCard::new("a2a-duplex-test", "A2aDuplexTest", "test host");
        let agent = DuplexReActAgent::new(card, ReactRuntimeConfig::new(rc, "sys"), None)
            .await
            .expect("offline agent builds");
        register_duplex_react_agent("a2a-duplex-test", Arc::clone(&agent));

        let (tx, mut rx) = mpsc::channel(8);
        let result = drive_agent("a2a-duplex-test", "hi", "t1", "c1", tx).await;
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
    fn map_controller_task_interaction_yields_input_required() {
        let c = chunk(ControllerOutputPayload::task_interaction(vec![DataFrame::text(
            "您要去第几个？",
        )]));
        let rs = map_controller_chunk(&c, "t1", "c1");
        assert_eq!(rs.len(), 2);
        assert!(matches!(&rs[0], StreamResponse::ArtifactUpdate(_)));
        assert!(matches!(
            &rs[1],
            StreamResponse::Task(t) if matches!(t.status.state, TaskState::InputRequired)
        ));
    }

    #[test]
    fn map_controller_task_completion_yields_completed() {
        let c = chunk(ControllerOutputPayload::task_completion(vec![DataFrame::text("done")]));
        let rs = map_controller_chunk(&c, "t1", "c1");
        assert_eq!(rs.len(), 2);
        assert!(matches!(
            &rs[1],
            StreamResponse::Task(t) if matches!(t.status.state, TaskState::Completed)
        ));
    }

    #[test]
    fn map_controller_llm_output_yields_non_terminal_artifact() {
        // The β-9 preserved frame: type kept, payload wrapped as Json holding
        // the raw OutputSchema payload with the delta under `content`.
        let c = chunk(ControllerOutputPayload {
            type_: "llm_output".to_string(),
            data: vec![DataFrame::json(serde_json::json!({"content": "为你找到"}))],
            metadata: None,
        });
        let rs = map_controller_chunk(&c, "t1", "c1");
        assert_eq!(rs.len(), 1);
        assert!(matches!(&rs[0], StreamResponse::ArtifactUpdate(_)));
        // Never terminal on a token delta.
        assert!(!rs.iter().any(|r| matches!(r, StreamResponse::Task(_))));
    }

    #[test]
    fn map_controller_llm_output_empty_delta_is_dropped() {
        let c = chunk(ControllerOutputPayload {
            type_: "llm_output".to_string(),
            data: vec![DataFrame::json(serde_json::json!({"content": ""}))],
            metadata: None,
        });
        assert!(map_controller_chunk(&c, "t1", "c1").is_empty());
    }

    #[test]
    fn attach_terminal_message_fills_completed_status_message() {
        let mut rs = vec![
            artifact_update("ignored", "t1", "c1", true),
            task_state(TaskState::Completed, "t1", "c1"),
        ];
        attach_terminal_message(&mut rs, Some("为你找到多家咖啡店"), "t1", "c1");
        let StreamResponse::Task(t) = &rs[1] else { panic!("task") };
        let m = t.status.message.as_ref().expect("message attached");
        assert!(matches!(m.role, Role::Agent));
        assert_eq!(m.context_id.as_deref(), Some("c1"));
        assert_eq!(m.task_id.as_deref(), Some("t1"));
    }

    #[test]
    fn attach_terminal_message_skips_failed_and_existing_message() {
        let mut rs = vec![task_state(TaskState::Failed, "t1", "c1")];
        attach_terminal_message(&mut rs, Some("nope"), "t1", "c1");
        let StreamResponse::Task(t) = &rs[0] else { panic!("task") };
        assert!(t.status.message.is_none(), "failed task stays message-less");

        let mut rs2 = vec![task_state(TaskState::Completed, "t1", "c1")];
        if let StreamResponse::Task(t) = &mut rs2[0] {
            t.status.message = Some(Message::new(Role::Agent, vec![Part::text("original")]));
        }
        attach_terminal_message(&mut rs2, Some("overwrite?"), "t1", "c1");
        let StreamResponse::Task(t2) = &rs2[0] else { panic!("task") };
        let txt = t2.status.message.as_ref().and_then(|m| match m.parts.first() {
            Some(p) => match &p.content {
                openjiuwen_core::extension::a2a::server::PartContent::Text(t) => Some(t.as_str()),
                _ => None,
            },
            None => None,
        });
        assert_eq!(txt, Some("original"), "existing message is never overwritten");
    }

    #[test]
    fn map_controller_task_failed_yields_failed() {
        let c = chunk(ControllerOutputPayload::task_failed("boom"));
        let rs = map_controller_chunk(&c, "t1", "c1");
        assert_eq!(rs.len(), 1);
        assert!(matches!(
            &rs[0],
            StreamResponse::Task(t) if matches!(t.status.state, TaskState::Failed)
        ));
    }

    #[test]
    fn map_controller_processing_is_non_terminal_artifact() {
        let c = chunk(ControllerOutputPayload::processing(vec![DataFrame::text("...")]));
        let rs = map_controller_chunk(&c, "t1", "c1");
        assert_eq!(rs.len(), 1);
        assert!(matches!(&rs[0], StreamResponse::ArtifactUpdate(_)));
    }

    #[test]
    fn map_react_answer_yields_completed() {
        let schema = OutputSchema::new(
            "answer",
            0,
            serde_json::json!({"output":"hi","result_type":"answer"}),
        );
        let rs = map_react_schema(&schema, "t1", "c1");
        assert_eq!(rs.len(), 2);
        assert!(matches!(
            &rs[1],
            StreamResponse::Task(t) if matches!(t.status.state, TaskState::Completed)
        ));
    }

    #[test]
    fn map_react_llm_output_yields_artifact() {
        let schema = OutputSchema::new("llm_output", 0, serde_json::json!({"content":"delta"}));
        let rs = map_react_schema(&schema, "t1", "c1");
        assert_eq!(rs.len(), 1);
        assert!(matches!(&rs[0], StreamResponse::ArtifactUpdate(_)));
    }

    #[test]
    fn map_react_error_yields_failed() {
        let schema = OutputSchema::new(
            "error",
            0,
            serde_json::json!({"output":"boom","result_type":"error"}),
        );
        let rs = map_react_schema(&schema, "t1", "c1");
        assert_eq!(rs.len(), 1);
        assert!(matches!(
            &rs[0],
            StreamResponse::Task(t) if matches!(t.status.state, TaskState::Failed)
        ));
    }

    #[test]
    fn map_react_input_required_yields_input_required() {
        // No `type_` settle signal — settle purely on `result_type`, mirroring
        // the react loop's `input_required` exit (kept open for follow-up).
        let schema = OutputSchema::new(
            "",
            0,
            serde_json::json!({"output":"need more info","result_type":"input_required"}),
        );
        let rs = map_react_schema(&schema, "t1", "c1");
        assert_eq!(rs.len(), 2);
        assert!(matches!(&rs[0], StreamResponse::ArtifactUpdate(_)));
        assert!(matches!(
            &rs[1],
            StreamResponse::Task(t) if matches!(t.status.state, TaskState::InputRequired)
        ));
    }

    #[test]
    fn map_react_delegation_progress_is_non_terminal_artifact() {
        // `delegation_progress` keeps the A2A task open — artifact only, no
        // terminal Task state (mirrors Java `publishDeferredProgressArtifact`).
        let schema = OutputSchema::new(
            "",
            0,
            serde_json::json!({"output":"running","result_type":"delegation_progress"}),
        );
        let rs = map_react_schema(&schema, "t1", "c1");
        assert_eq!(rs.len(), 1);
        assert!(matches!(&rs[0], StreamResponse::ArtifactUpdate(_)));
    }

    #[test]
    fn map_react_llm_output_with_answer_result_type_does_not_complete() {
        // CRITICAL anti-truncation test: `llm_output` chunks carry
        // `result_type=answer` (see `OutputSchema::llm_output`) but are mid-flight
        // token deltas — they must NOT settle/Complete the A2A task. Only the
        // terminal `type_="answer"` chunk Completes.
        let schema = OutputSchema::new(
            "llm_output",
            0,
            serde_json::json!({"content":"partial","result_type":"answer"}),
        );
        let rs = map_react_schema(&schema, "t1", "c1");
        assert_eq!(rs.len(), 1, "llm_output delta must emit one artifact, not settle");
        assert!(matches!(&rs[0], StreamResponse::ArtifactUpdate(_)));
    }
}
