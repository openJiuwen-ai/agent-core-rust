//! Pure A2A stream-mapping helpers: controller / react / duplex chunks →
//! [`StreamResponse`]s for the LF A2A server executor.
//!
//! Host bindings (JNI `RustA2aExecutor`, future PyO3) own drive loops, registries,
//! and deferred-settle awaiting; this module only maps payloads and builds settle
//! responses.

use std::collections::HashMap;

use serde_json::Value;

use crate::controller::schema::controller_output::{
    ControllerOutputChunk, ControllerOutputPayload,
};
use crate::controller::schema::data_frame::DataFrame;
use crate::duplexagent::schema::gated::GatedToolCallKeys;
use crate::duplexagent::schema::keys::InFlightDelegationKeys;
use crate::duplexagent::stream::agent_stream_event::AgentStreamEvent;
use crate::duplexagent::stream::agent_stream_event_type::AgentStreamEventType;
use crate::extension::a2a::server::{
    Artifact, Message, Part, Role, StreamResponse, Task, TaskArtifactUpdateEvent, TaskState,
    TaskStatus, TaskStatusUpdateEvent,
};
use crate::session::stream::OutputSchema;

/// Fallback body when stream ends without settling text (Java
/// `SUPERSEDED_HANDOFF_FALLBACK_OUTPUT`).
pub const SUPERSEDED_HANDOFF_FALLBACK_OUTPUT: &str = "委派已取消（被新请求取代）";

/// Java `OpenJiuwenA2aAgentExecutor.processStreaming` prompt fallback when the
/// force-finish chunk carries no `output`/`response` text.
pub const INPUT_REQUIRED_FALLBACK_PROMPT: &str = "请补充所需信息后继续";

/// Artifact/stream `metadata` key holding the DA→SA lifecycle code — Java
/// `A2aArtifactStatus.META_KEY`.
pub const A2A_ARTIFACT_STATUS_KEY: &str = "status";

/// Java `A2aArtifactStatus.TOOL_CALL_GATED` — cross-DA gated park.
pub const A2A_ARTIFACT_STATUS_TOOL_CALL_GATED: i64 = 5;

/// Java `A2aArtifactStatus.INPUT_REQUIRED` — real human input needed (POI pick,
/// confirm, …).
pub const A2A_ARTIFACT_STATUS_INPUT_REQUIRED: i64 = 6;

/// Java `A2aArtifactStatus.DELEGATION_PROGRESS` — mid-flight progress.
pub const A2A_ARTIFACT_STATUS_DELEGATION_PROGRESS: i64 = 7;

/// Java `A2aArtifactStatus.ANSWER_COMPLETE` — terminal answer / complete.
pub const A2A_ARTIFACT_STATUS_ANSWER_COMPLETE: i64 = 8;

/// Java `A2aArtifactStatus.ERROR_OR_CANCELLED` — error / cancelled.
pub const A2A_ARTIFACT_STATUS_ERROR_OR_CANCELLED: i64 = 9;

/// Java `withDeferredA2aTaskId` — stamp A2A task id onto duplex inputs.
pub fn with_deferred_a2a_task_id(mut inputs: Value, a2a_task_id: &str) -> Value {
    if a2a_task_id.trim().is_empty() {
        return inputs;
    }
    if let Value::Object(ref mut map) = inputs {
        map.insert(
            InFlightDelegationKeys::METADATA_EVENT_DEFERRED_A2A_TASK_ID.to_string(),
            Value::String(a2a_task_id.to_string()),
        );
    }
    inputs
}

pub fn chunk_is_agent_end(chunk: &ControllerOutputChunk) -> bool {
    if chunk.controller_payload.type_ != "agent_stream_event" {
        return false;
    }
    parse_agent_stream_event(&chunk.controller_payload)
        .map(|e| e.event_type() == AgentStreamEventType::AgentEnd)
        .unwrap_or(false)
}

pub fn is_terminal_task_response(resp: &StreamResponse) -> bool {
    matches!(
        resp,
        StreamResponse::Task(t)
            if matches!(
                t.status.state,
                TaskState::Completed | TaskState::InputRequired | TaskState::Failed | TaskState::Canceled
            )
    )
}

/// Build settle responses used by duplex stream-end: artifact(last) + Completed
/// + [`attach_terminal_message`].
/// Emit the terminal `Completed` responses for a settle body.
///
/// Mirrors Java `OpenJiuwenA2aAgentExecutor.settleCompleteMetadata`: the
/// artifact carries `display_style=result` plus a DA→SA lifecycle code in
/// `metadata.status` — [`A2A_ARTIFACT_STATUS_ANSWER_COMPLETE`] (8) on a normal
/// completion, [`A2A_ARTIFACT_STATUS_ERROR_OR_CANCELLED`] (9) when `is_error`.
/// (Java splits these at `settled.get("error")`; callers pass that here.)
pub fn complete_responses(
    text: &str,
    task_id: &str,
    context_id: &str,
    is_error: bool,
) -> Vec<StreamResponse> {
    let status = if is_error {
        A2A_ARTIFACT_STATUS_ERROR_OR_CANCELLED
    } else {
        A2A_ARTIFACT_STATUS_ANSWER_COMPLETE
    };
    let mut mapped = vec![
        artifact_update_with_meta(
            text,
            task_id,
            context_id,
            true,
            Some(HashMap::from([
                (
                    "display_style".to_string(),
                    Value::String("result".to_string()),
                ),
                (
                    A2A_ARTIFACT_STATUS_KEY.to_string(),
                    Value::from(status),
                ),
            ])),
        ),
        task_state(TaskState::Completed, task_id, context_id),
    ];
    attach_terminal_message(&mut mapped, Some(text), task_id, context_id);
    mapped
}

/// Pick settle body from accumulated token text, or the superseded-handoff fallback.
pub fn settle_text_from_accumulated(accumulated: &str) -> &str {
    let t = accumulated.trim();
    if t.is_empty() {
        SUPERSEDED_HANDOFF_FALLBACK_OUTPUT
    } else {
        t
    }
}

/// Map a controller output chunk to zero or more `StreamResponse`s.
pub fn map_controller_chunk(
    chunk: &ControllerOutputChunk,
    task_id: &str,
    context_id: &str,
) -> Vec<StreamResponse> {
    let payload = &chunk.controller_payload;
    let text = extract_payload_text(payload);
    // Java `OpenJiuwenA2aAgentExecutor.processStreaming` tests
    // `isInputRequiredType(chunk.get("result_type"))` on EVERY streaming chunk,
    // before any type-based dispatch, and returns early with
    // `emitter.requiresInput(prompt)`. A duplex force-finish (POI pick) arrives
    // as a `task_completion` chunk whose payload carries
    // `result_type=input_required` — matching only on `task_interaction` sent it
    // down the Completed arm, so SA's client merger saw `result_type=answer` and
    // `StopOnRemoteInputRequiredRail` never parked the ReAct loop, letting SA
    // re-delegate navi-agent an extra round.
    if payload_result_type_is_input_required(payload) {
        let prompt = text
            .as_deref()
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .unwrap_or(INPUT_REQUIRED_FALLBACK_PROMPT);
        let mut v = Vec::with_capacity(2);
        v.push(artifact_update_with_meta(
            prompt,
            task_id,
            context_id,
            false,
            Some(HashMap::from([(
                A2A_ARTIFACT_STATUS_KEY.to_string(),
                Value::from(input_required_artifact_status(payload)),
            )])),
        ));
        v.push(task_state(TaskState::InputRequired, task_id, context_id));
        attach_terminal_message(&mut v, Some(prompt), task_id, context_id);
        return v;
    }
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
            // Java OpenJiuwenA2aAgentExecutor: mid-stream
            // `background_delegation_handoff` must NOT complete the A2A task —
            // keep the channel open until deferred U*d settle (or stream-end
            // fallback). Mapping handoff → Completed was closing SA with only
            // mid-flight planned_tools and letting late POI land on the barge
            // sibling stream.
            if payload_result_type_is_background_handoff(payload) {
                log::info!(
                    "[DEFERRED-SETTLE] ignore non-settling task_completion handoff taskId={} contextId={}",
                    task_id,
                    context_id
                );
                return Vec::new();
            }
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
            .map(|t| {
                vec![artifact_update_with_meta(
                    &t,
                    task_id,
                    context_id,
                    false,
                    ui_stream_metadata_from_payload(payload),
                )]
            })
            .unwrap_or_default(),
        "processing" | "all_tasks_processed" => text
            .map(|t| vec![artifact_update(&t, task_id, context_id, false)])
            .unwrap_or_default(),
        // Session-mpsc fallback for AgentStreamEvents (A2A path has no streamCb /
        // live_drain). Without this arm DA→SA progress never reaches SA-A2A.
        "agent_stream_event" => map_agent_stream_event_payload(payload, task_id, context_id),
        _ => Vec::new(),
    }
}

pub fn parse_agent_stream_event(payload: &ControllerOutputPayload) -> Option<AgentStreamEvent> {
    for df in &payload.data {
        if let DataFrame::Json { data } = df {
            let obj = data.as_object()?;
            // Wrapper may be the event map itself, or {type, reply_id, payload}.
            return AgentStreamEvent::from_map(obj).ok();
        }
    }
    None
}

/// Lift text-bearing AgentStreamEvents into non-terminal ArtifactUpdates with
/// UI metadata (`display_style` / `status`) for the SA tool column / SA-A2A tab.
pub fn map_agent_stream_event_payload(
    payload: &ControllerOutputPayload,
    task_id: &str,
    context_id: &str,
) -> Vec<StreamResponse> {
    let Some(event) = parse_agent_stream_event(payload) else {
        return Vec::new();
    };
    let text = match event.event_type() {
        AgentStreamEventType::ToolResultTextDelta | AgentStreamEventType::TextBlockDelta => {
            event.text()
        }
        AgentStreamEventType::ToolCallStart => {
            let name = event
                .payload()
                .get("tool_name")
                .and_then(|v| v.as_str())
                .unwrap_or("tool");
            Some(format!("▶ 调用 {name}"))
        }
        _ => None,
    };
    let Some(text) = text.filter(|t| !t.trim().is_empty()) else {
        return Vec::new();
    };
    // Skip Java-style internal dumps.
    if text.starts_with("AgentStreamEvent{") {
        return Vec::new();
    }
    let meta = {
        let mut m = HashMap::new();
        if let Some(style) = event.payload().get("display_style").cloned() {
            if !style.is_null() {
                m.insert("display_style".to_string(), style);
            }
        }
        if let Some(status) = event.payload().get("status").cloned() {
            if !status.is_null() {
                m.insert("status".to_string(), status);
            }
        }
        // Tool-call start is a status channel marker when style absent.
        if event.event_type() == AgentStreamEventType::ToolCallStart {
            m.entry("display_style".to_string())
                .or_insert(Value::String("status".to_string()));
        }
        if m.is_empty() {
            None
        } else {
            Some(m)
        }
    };
    vec![artifact_update_with_meta(
        &text, task_id, context_id, false, meta,
    )]
}

/// Extract the delta text from an `llm_output`/`llm_reasoning` wrapper
/// payload — `DataFrame::Json` wrapping the raw `OutputSchema` payload, which
/// carries the token(s) under `content`.
pub fn llm_delta_text(payload: &ControllerOutputPayload) -> Option<String> {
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

/// Copy UI stream keys from an `llm_output` Json payload (`display_style`,
/// `status`) — mirrors Java `RunnerA2aAgentHandler.copyUiStreamMetadata`.
pub fn ui_stream_metadata_from_payload(
    payload: &ControllerOutputPayload,
) -> Option<HashMap<String, Value>> {
    for df in &payload.data {
        if let DataFrame::Json { data } = df {
            let mut meta = HashMap::new();
            if let Some(style) = data.get("display_style").cloned() {
                if !style.is_null() {
                    meta.insert("display_style".to_string(), style);
                }
            }
            if let Some(status) = data.get("status").cloned() {
                if !status.is_null() {
                    meta.insert("status".to_string(), status);
                }
            }
            if !meta.is_empty() {
                return Some(meta);
            }
        }
    }
    None
}

/// Map a react-agent `OutputSchema` to zero or more `StreamResponse`s.
///
/// Settle rules mirror the Java `OpenJiuwenA2aAgentExecutor` (per A2A task):
/// - terminal `answer` chunk (`type_="answer"`)            → `ArtifactUpdate` + `Task(Completed)`
/// - `result_type=input_required` / `tool_call_gated`       → `ArtifactUpdate` + `Task(InputRequired)`,
///   checked ahead of `type_` so a force-finish suspends the task even when the
///   chunk otherwise looks terminal (Java `isInputRequiredType` runs first)
/// - `type_="error"`                                       → `Task(Failed)`
/// - `result_type=delegation_progress`                     → non-terminal `ArtifactUpdate` only
/// - `llm_output`/`llm_reasoning` (carry `result_type=answer` but are mid-flight tokens) →
///   non-terminal `ArtifactUpdate` only (must NOT Complete on the first token)
/// - `result_type=background_delegation_handoff` → empty (non-settling; A2A
///   executor awaits [`DeferredA2aHandoffSettle`] at stream-end — Java parity).
pub fn map_react_schema(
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
            .or_else(|| schema.payload.get("response").and_then(|v| v.as_str()))
    };

    // Java tests `isInputRequiredType(result_type)` on every chunk before any
    // type dispatch — a force-finish suspends the task even when the chunk also
    // looks like a terminal `answer`. `llm_output`/`llm_reasoning` are exempt:
    // those are mid-flight tokens, never a settle.
    if !matches!(schema.type_.as_str(), "llm_output" | "llm_reasoning")
        && matches!(
            result_type.as_deref(),
            Some("input_required") | Some(GatedToolCallKeys::RESULT_TYPE_TOOL_CALL_GATED)
        )
    {
        let prompt = output_text()
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .unwrap_or(INPUT_REQUIRED_FALLBACK_PROMPT);
        let gated = result_type.as_deref() == Some(GatedToolCallKeys::RESULT_TYPE_TOOL_CALL_GATED)
            || GatedToolCallKeys::looks_like_gated_output(&Value::String(prompt.to_string()));
        let mut v = vec![
            artifact_update_with_meta(
                prompt,
                task_id,
                context_id,
                false,
                Some(HashMap::from([(
                    A2A_ARTIFACT_STATUS_KEY.to_string(),
                    Value::from(if gated {
                        A2A_ARTIFACT_STATUS_TOOL_CALL_GATED
                    } else {
                        A2A_ARTIFACT_STATUS_INPUT_REQUIRED
                    }),
                )])),
            ),
            task_state(TaskState::InputRequired, task_id, context_id),
        ];
        attach_terminal_message(&mut v, Some(prompt), task_id, context_id);
        return v;
    }

    match schema.type_.as_str() {
        "llm_output" | "llm_reasoning" => {
            // Mid-flight token deltas — non-terminal artifact only, even though
            // they carry `result_type=answer`. Surfacing `content` (the delta).
            schema
                .payload
                .get("content")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .map(|t| {
                    vec![artifact_update_with_meta(
                        t,
                        task_id,
                        context_id,
                        false,
                        ui_stream_metadata_from_value(&schema.payload),
                    )]
                })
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
                Some("background_delegation_handoff") => Vec::new(),
                Some("delegation_progress") => output_text()
                    .map(|t| vec![artifact_update(t, task_id, context_id, false)])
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
pub fn attach_terminal_message(
    mapped: &mut [StreamResponse],
    text: Option<&str>,
    task_id: &str,
    context_id: &str,
) {
    let Some(text) = text.filter(|t| !t.is_empty()) else {
        return;
    };
    for resp in mapped.iter_mut() {
        let StreamResponse::Task(t) = resp else {
            continue;
        };
        if !matches!(
            t.status.state,
            TaskState::Completed | TaskState::InputRequired
        ) {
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
/// True when a controller `task_completion` payload is the supersede handoff
/// sentinel (`result_type=background_delegation_handoff`).
fn payload_result_type_is_background_handoff(payload: &ControllerOutputPayload) -> bool {
    const HANDOFF: &str = "background_delegation_handoff";
    for df in &payload.data {
        if let DataFrame::Json { data } = df {
            if let Some(rt) = data.get("result_type").and_then(|v| v.as_str()) {
                if rt.trim().eq_ignore_ascii_case(HANDOFF) {
                    return true;
                }
            }
        }
    }
    false
}

/// True when a controller payload force-finished with an input-required result
/// type. Mirrors Java `OpenJiuwenA2aAgentExecutor.isInputRequiredType`:
/// `input_required` or `tool_call_gated`.
pub fn payload_result_type_is_input_required(payload: &ControllerOutputPayload) -> bool {
    payload_result_type(payload)
        .map(|rt| {
            let n = rt.trim();
            n.eq_ignore_ascii_case("input_required")
                || n.eq_ignore_ascii_case(GatedToolCallKeys::RESULT_TYPE_TOOL_CALL_GATED)
        })
        .unwrap_or(false)
}

/// Java `processStreaming` distinguishes a cross-DA gate park from a real human
/// prompt when stamping `A2aArtifactStatus` onto the artifact metadata — the
/// gate is detected either by result type or by the durable text marker, since
/// message metadata can be dropped on the wire.
fn input_required_artifact_status(payload: &ControllerOutputPayload) -> i64 {
    let gated_type = payload_result_type(payload)
        .map(|rt| {
            rt.trim()
                .eq_ignore_ascii_case(GatedToolCallKeys::RESULT_TYPE_TOOL_CALL_GATED)
        })
        .unwrap_or(false);
    let gated_text = extract_payload_text(payload)
        .map(|t| GatedToolCallKeys::looks_like_gated_output(&Value::String(t)))
        .unwrap_or(false);
    if gated_type || gated_text {
        A2A_ARTIFACT_STATUS_TOOL_CALL_GATED
    } else {
        A2A_ARTIFACT_STATUS_INPUT_REQUIRED
    }
}

/// First `result_type` found across a payload's JSON DataFrames.
fn payload_result_type(payload: &ControllerOutputPayload) -> Option<String> {
    for df in &payload.data {
        if let DataFrame::Json { data } = df {
            if let Some(rt) = data.get("result_type").and_then(|v| v.as_str()) {
                if !rt.trim().is_empty() {
                    return Some(rt.to_string());
                }
            }
        }
    }
    None
}

pub fn extract_payload_text(payload: &ControllerOutputPayload) -> Option<String> {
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

pub fn artifact_update(
    text: &str,
    task_id: &str,
    context_id: &str,
    last_chunk: bool,
) -> StreamResponse {
    artifact_update_with_meta(text, task_id, context_id, last_chunk, None)
}

pub fn artifact_update_with_meta(
    text: &str,
    task_id: &str,
    context_id: &str,
    last_chunk: bool,
    metadata: Option<HashMap<String, Value>>,
) -> StreamResponse {
    StreamResponse::ArtifactUpdate(TaskArtifactUpdateEvent {
        task_id: task_id.to_string(),
        context_id: context_id.to_string(),
        artifact: Artifact {
            artifact_id: "agent-response".to_string(),
            name: None,
            description: None,
            parts: vec![Part::text(text.to_string())],
            metadata: metadata.clone(),
            extensions: None,
        },
        append: Some(true),
        last_chunk: Some(last_chunk),
        metadata,
    })
}

pub fn ui_stream_metadata_from_value(payload: &Value) -> Option<HashMap<String, Value>> {
    let obj = payload.as_object()?;
    let mut meta = HashMap::new();
    if let Some(style) = obj.get("display_style").cloned() {
        if !style.is_null() {
            meta.insert("display_style".to_string(), style);
        }
    }
    if let Some(status) = obj.get("status").cloned() {
        if !status.is_null() {
            meta.insert("status".to_string(), status);
        }
    }
    if meta.is_empty() {
        None
    } else {
        Some(meta)
    }
}

pub fn task_state(state: TaskState, task_id: &str, context_id: &str) -> StreamResponse {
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

pub fn status_update(state: TaskState, task_id: &str, context_id: &str) -> StreamResponse {
    StreamResponse::StatusUpdate(TaskStatusUpdateEvent {
        task_id: task_id.to_string(),
        context_id: context_id.to_string(),
        status: TaskStatus {
            state,
            message: None,
            timestamp: None,
        },
        metadata: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controller::schema::controller_output::ControllerOutputPayload;
    use crate::controller::schema::data_frame::DataFrame;
    use crate::extension::a2a::server::PartContent;
    use serde_json::json;

    fn chunk(payload: ControllerOutputPayload) -> ControllerOutputChunk {
        ControllerOutputChunk::new(0, payload)
    }

    #[test]
    fn map_controller_task_interaction_yields_input_required() {
        let c = chunk(ControllerOutputPayload::task_interaction(vec![
            DataFrame::text("您要去第几个？"),
        ]));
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
        let c = chunk(ControllerOutputPayload::task_completion(vec![
            DataFrame::text("done"),
        ]));
        let rs = map_controller_chunk(&c, "t1", "c1");
        assert_eq!(rs.len(), 2);
        assert!(matches!(
            &rs[1],
            StreamResponse::Task(t) if matches!(t.status.state, TaskState::Completed)
        ));
    }

    #[test]
    fn map_controller_background_handoff_does_not_complete() {
        let c = chunk(ControllerOutputPayload::task_completion(vec![
            DataFrame::json(json!({
                "result_type": "background_delegation_handoff",
                "output": "handoff"
            })),
        ]));
        let rs = map_controller_chunk(&c, "t1", "c1");
        assert!(rs.is_empty(), "handoff must not settle A2A mid-stream");
    }

    #[test]
    fn map_controller_llm_output_yields_non_terminal_artifact() {
        // The β-9 preserved frame: type kept, payload wrapped as Json holding
        // the raw OutputSchema payload with the delta under `content`.
        let c = chunk(ControllerOutputPayload {
            type_: "llm_output".to_string(),
            data: vec![DataFrame::json(json!({"content": "为你找到"}))],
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
            data: vec![DataFrame::json(json!({"content": ""}))],
            metadata: None,
        });
        assert!(map_controller_chunk(&c, "t1", "c1").is_empty());
    }

    #[test]
    fn map_controller_agent_stream_tool_result_delta_yields_artifact() {
        let event = AgentStreamEvent::tool_result_text_delta(
            "r1",
            "tc1",
            "poi_search",
            "陆家嘴地铁站",
            Some("result"),
            Some(200),
        );
        let c = chunk(ControllerOutputPayload {
            type_: "agent_stream_event".to_string(),
            data: vec![DataFrame::json(Value::Object(event.to_map()))],
            metadata: None,
        });
        let rs = map_controller_chunk(&c, "t1", "c1");
        assert_eq!(rs.len(), 1);
        let StreamResponse::ArtifactUpdate(a) = &rs[0] else {
            panic!("expected artifact");
        };
        assert_eq!(
            a.metadata
                .as_ref()
                .and_then(|m| m.get("display_style"))
                .and_then(|v| v.as_str()),
            Some("result")
        );
        assert!(!rs.iter().any(|r| matches!(r, StreamResponse::Task(_))));
    }

    #[test]
    fn map_controller_agent_stream_lifecycle_is_dropped() {
        let event = AgentStreamEvent::agent_start("r1");
        let c = chunk(ControllerOutputPayload {
            type_: "agent_stream_event".to_string(),
            data: vec![DataFrame::json(Value::Object(event.to_map()))],
            metadata: None,
        });
        assert!(map_controller_chunk(&c, "t1", "c1").is_empty());
    }

    #[test]
    fn with_deferred_a2a_task_id_stamps_inputs() {
        let out = with_deferred_a2a_task_id(json!({"query": "导航去陆家嘴"}), "a2a-99");
        assert_eq!(
            out.get(InFlightDelegationKeys::METADATA_EVENT_DEFERRED_A2A_TASK_ID)
                .and_then(|v| v.as_str()),
            Some("a2a-99")
        );
    }

    /// The POI-pick force-finish the demo actually produces: a `task_completion`
    /// chunk carrying `result_type=input_required`. Java suspends the A2A task
    /// here; mapping it to Completed made SA see `result_type=answer` and
    /// re-delegate navi-agent for an extra round.
    fn input_required_chunk(result_type: &str, output: &str) -> ControllerOutputChunk {
        chunk(ControllerOutputPayload {
            type_: "task_completion".to_string(),
            data: vec![DataFrame::json(json!({
                "result_type": result_type,
                "output": output,
            }))],
            metadata: None,
        })
    }

    #[test]
    fn task_completion_with_input_required_maps_to_input_required_not_completed() {
        let rs = map_controller_chunk(
            &input_required_chunk("input_required", "找到多个陆家嘴，你要去第几个呢？"),
            "t1",
            "c1",
        );
        let task = rs
            .iter()
            .find_map(|r| match r {
                StreamResponse::Task(t) => Some(t),
                _ => None,
            })
            .expect("terminal task");
        assert_eq!(task.status.state, TaskState::InputRequired);
        // The prompt must ride on status.message — that is what the Java client
        // merger reads to set result_type=input_required for SA's rails.
        assert_eq!(
            task.status
                .message
                .as_ref()
                .and_then(|m| m.parts.first())
                .and_then(|p| p.as_text()),
            Some("找到多个陆家嘴，你要去第几个呢？")
        );
    }

    #[test]
    fn input_required_artifact_carries_human_status_code() {
        let rs = map_controller_chunk(
            &input_required_chunk("input_required", "选第几个？"),
            "t1",
            "c1",
        );
        let artifact = rs
            .iter()
            .find_map(|r| match r {
                StreamResponse::ArtifactUpdate(a) => Some(a),
                _ => None,
            })
            .expect("prompt artifact");
        assert_eq!(
            artifact
                .artifact
                .metadata
                .as_ref()
                .and_then(|m| m.get(A2A_ARTIFACT_STATUS_KEY))
                .and_then(|v| v.as_i64()),
            Some(A2A_ARTIFACT_STATUS_INPUT_REQUIRED)
        );
        // Non-terminal artifact: the InputRequired task is the terminal event.
        assert_eq!(artifact.last_chunk, Some(false));
    }

    #[test]
    fn tool_call_gated_maps_to_input_required_with_gate_status_code() {
        let rs = map_controller_chunk(
            &input_required_chunk("tool_call_gated", "【tool_call_gated】等待中控门控批准"),
            "t1",
            "c1",
        );
        assert!(rs.iter().any(|r| matches!(
            r,
            StreamResponse::Task(t) if t.status.state == TaskState::InputRequired
        )));
        let artifact = rs
            .iter()
            .find_map(|r| match r {
                StreamResponse::ArtifactUpdate(a) => Some(a),
                _ => None,
            })
            .expect("prompt artifact");
        assert_eq!(
            artifact
                .artifact
                .metadata
                .as_ref()
                .and_then(|m| m.get(A2A_ARTIFACT_STATUS_KEY))
                .and_then(|v| v.as_i64()),
            Some(A2A_ARTIFACT_STATUS_TOOL_CALL_GATED)
        );
    }

    /// Gate detected from the durable text marker even when `result_type` is the
    /// plain `input_required` — Java does the same because message metadata can
    /// be dropped on the wire.
    #[test]
    fn gated_output_marker_upgrades_status_code() {
        let rs = map_controller_chunk(
            &input_required_chunk("input_required", "【tool_call_gated】计划执行工具"),
            "t1",
            "c1",
        );
        let artifact = rs
            .iter()
            .find_map(|r| match r {
                StreamResponse::ArtifactUpdate(a) => Some(a),
                _ => None,
            })
            .unwrap();
        assert_eq!(
            artifact
                .artifact
                .metadata
                .as_ref()
                .and_then(|m| m.get(A2A_ARTIFACT_STATUS_KEY))
                .and_then(|v| v.as_i64()),
            Some(A2A_ARTIFACT_STATUS_TOOL_CALL_GATED)
        );
    }

    #[test]
    fn input_required_without_text_uses_fallback_prompt() {
        let rs = map_controller_chunk(&input_required_chunk("input_required", ""), "t1", "c1");
        let task = rs
            .iter()
            .find_map(|r| match r {
                StreamResponse::Task(t) => Some(t),
                _ => None,
            })
            .unwrap();
        assert_eq!(task.status.state, TaskState::InputRequired);
        assert_eq!(
            task.status
                .message
                .as_ref()
                .and_then(|m| m.parts.first())
                .and_then(|p| p.as_text()),
            Some(INPUT_REQUIRED_FALLBACK_PROMPT)
        );
    }

    #[test]
    fn input_required_response_field_is_used_as_prompt() {
        let c = chunk(ControllerOutputPayload {
            type_: "task_completion".to_string(),
            data: vec![DataFrame::json(json!({
                "result_type": "input_required",
                "response": "请选择要执行的操作",
            }))],
            metadata: None,
        });
        let rs = map_controller_chunk(&c, "t1", "c1");
        assert!(rs.iter().any(|r| matches!(
            r,
            StreamResponse::Task(t) if t.status.state == TaskState::InputRequired
        )));
    }

    #[test]
    fn input_required_is_terminal_so_drive_loop_stops() {
        let rs = map_controller_chunk(
            &input_required_chunk("input_required", "选第几个？"),
            "t1",
            "c1",
        );
        // Java returns from processStreaming right after requiresInput; the rust
        // drive loop relies on is_terminal_task_response to break instead of
        // falling through to the stream-end Completed settle.
        assert!(rs.iter().any(is_terminal_task_response));
    }

    /// `type_="answer"` carrying `result_type=input_required` is a force-finish,
    /// not a settle. Java's `isInputRequiredType` check precedes the type
    /// dispatch, so the task must suspend rather than Complete.
    #[test]
    fn map_react_answer_type_with_input_required_result_suspends() {
        let schema = OutputSchema::new(
            "answer",
            0,
            json!({"output":"找到多个陆家嘴，你要去第几个呢？","result_type":"input_required"}),
        );
        let rs = map_react_schema(&schema, "t1", "c1");
        let task = rs
            .iter()
            .find_map(|r| match r {
                StreamResponse::Task(t) => Some(t),
                _ => None,
            })
            .expect("terminal task");
        assert_eq!(task.status.state, TaskState::InputRequired);
        assert_eq!(
            task.status
                .message
                .as_ref()
                .and_then(|m| m.parts.first())
                .and_then(|p| p.as_text()),
            Some("找到多个陆家嘴，你要去第几个呢？")
        );
    }

    #[test]
    fn map_react_tool_call_gated_suspends_with_gate_status_code() {
        let schema = OutputSchema::new(
            "",
            0,
            json!({"output":"【tool_call_gated】等待中控门控批准","result_type":"tool_call_gated"}),
        );
        let rs = map_react_schema(&schema, "t1", "c1");
        assert!(rs.iter().any(|r| matches!(
            r,
            StreamResponse::Task(t) if t.status.state == TaskState::InputRequired
        )));
        let artifact = rs
            .iter()
            .find_map(|r| match r {
                StreamResponse::ArtifactUpdate(a) => Some(a),
                _ => None,
            })
            .expect("prompt artifact");
        assert_eq!(
            artifact
                .artifact
                .metadata
                .as_ref()
                .and_then(|m| m.get(A2A_ARTIFACT_STATUS_KEY))
                .and_then(|v| v.as_i64()),
            Some(A2A_ARTIFACT_STATUS_TOOL_CALL_GATED)
        );
    }

    /// Mid-flight tokens are exempt from the input-required pre-check: an
    /// `llm_output` delta must stay a non-terminal artifact even if the payload
    /// echoes a settle result type.
    #[test]
    fn map_react_llm_output_with_input_required_result_stays_non_terminal() {
        let schema = OutputSchema::new(
            "llm_output",
            0,
            json!({"content":"陆","result_type":"input_required"}),
        );
        let rs = map_react_schema(&schema, "t1", "c1");
        assert!(!rs.iter().any(|r| matches!(r, StreamResponse::Task(_))));
    }

    #[test]
    fn map_react_input_required_falls_back_to_response_field() {
        let schema = OutputSchema::new(
            "",
            0,
            json!({"response":"请选择要执行的操作","result_type":"input_required"}),
        );
        let rs = map_react_schema(&schema, "t1", "c1");
        let task = rs
            .iter()
            .find_map(|r| match r {
                StreamResponse::Task(t) => Some(t),
                _ => None,
            })
            .unwrap();
        assert_eq!(
            task.status
                .message
                .as_ref()
                .and_then(|m| m.parts.first())
                .and_then(|p| p.as_text()),
            Some("请选择要执行的操作")
        );
    }

    #[test]
    fn plain_answer_task_completion_still_completes() {
        let rs = map_controller_chunk(
            &input_required_chunk("answer", "这就为您导航去陆家嘴"),
            "t1",
            "c1",
        );
        assert!(rs.iter().any(|r| matches!(
            r,
            StreamResponse::Task(t) if t.status.state == TaskState::Completed
        )));
    }

    #[test]
    fn task_interaction_without_result_type_still_maps_to_input_required() {
        let c = chunk(ControllerOutputPayload {
            type_: "task_interaction".to_string(),
            data: vec![DataFrame::json(json!({"output": "选第几个？"}))],
            metadata: None,
        });
        let rs = map_controller_chunk(&c, "t1", "c1");
        assert!(rs.iter().any(|r| matches!(
            r,
            StreamResponse::Task(t) if t.status.state == TaskState::InputRequired
        )));
    }

    #[test]
    fn background_handoff_still_wins_over_completion() {
        let c = chunk(ControllerOutputPayload {
            type_: "task_completion".to_string(),
            data: vec![DataFrame::json(json!({
                "result_type": "background_delegation_handoff",
                "output": "已转后台",
            }))],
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
        let StreamResponse::Task(t) = &rs[1] else {
            panic!("task")
        };
        let m = t.status.message.as_ref().expect("message attached");
        assert!(matches!(m.role, Role::Agent));
        assert_eq!(m.context_id.as_deref(), Some("c1"));
        assert_eq!(m.task_id.as_deref(), Some("t1"));
    }

    #[test]
    fn attach_terminal_message_skips_failed_and_existing_message() {
        let mut rs = vec![task_state(TaskState::Failed, "t1", "c1")];
        attach_terminal_message(&mut rs, Some("nope"), "t1", "c1");
        let StreamResponse::Task(t) = &rs[0] else {
            panic!("task")
        };
        assert!(t.status.message.is_none(), "failed task stays message-less");

        let mut rs2 = vec![task_state(TaskState::Completed, "t1", "c1")];
        if let StreamResponse::Task(t) = &mut rs2[0] {
            t.status.message = Some(Message::new(Role::Agent, vec![Part::text("original")]));
        }
        attach_terminal_message(&mut rs2, Some("overwrite?"), "t1", "c1");
        let StreamResponse::Task(t2) = &rs2[0] else {
            panic!("task")
        };
        let txt = t2
            .status
            .message
            .as_ref()
            .and_then(|m| match m.parts.first() {
                Some(p) => match &p.content {
                    PartContent::Text(t) => Some(t.as_str()),
                    _ => None,
                },
                None => None,
            });
        assert_eq!(
            txt,
            Some("original"),
            "existing message is never overwritten"
        );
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
        let c = chunk(ControllerOutputPayload::processing(vec![DataFrame::text(
            "...",
        )]));
        let rs = map_controller_chunk(&c, "t1", "c1");
        assert_eq!(rs.len(), 1);
        assert!(matches!(&rs[0], StreamResponse::ArtifactUpdate(_)));
    }

    #[test]
    fn map_react_answer_yields_completed() {
        let schema = OutputSchema::new("answer", 0, json!({"output":"hi","result_type":"answer"}));
        let rs = map_react_schema(&schema, "t1", "c1");
        assert_eq!(rs.len(), 2);
        assert!(matches!(
            &rs[1],
            StreamResponse::Task(t) if matches!(t.status.state, TaskState::Completed)
        ));
    }

    #[test]
    fn map_react_llm_output_yields_artifact() {
        let schema = OutputSchema::new("llm_output", 0, json!({"content":"delta"}));
        let rs = map_react_schema(&schema, "t1", "c1");
        assert_eq!(rs.len(), 1);
        assert!(matches!(&rs[0], StreamResponse::ArtifactUpdate(_)));
    }

    #[test]
    fn map_react_error_yields_failed() {
        let schema = OutputSchema::new("error", 0, json!({"output":"boom","result_type":"error"}));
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
            json!({"output":"need more info","result_type":"input_required"}),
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
            json!({"output":"running","result_type":"delegation_progress"}),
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
            json!({"content":"partial","result_type":"answer"}),
        );
        let rs = map_react_schema(&schema, "t1", "c1");
        assert_eq!(
            rs.len(),
            1,
            "llm_output delta must emit one artifact, not settle"
        );
        assert!(matches!(&rs[0], StreamResponse::ArtifactUpdate(_)));
    }

    #[test]
    fn settle_text_from_accumulated_uses_fallback_when_empty() {
        assert_eq!(
            settle_text_from_accumulated("   "),
            SUPERSEDED_HANDOFF_FALLBACK_OUTPUT
        );
        assert_eq!(settle_text_from_accumulated("hello"), "hello");
    }

    #[test]
    fn complete_responses_yields_artifact_completed_with_message() {
        let rs = complete_responses("done", "t1", "c1", false);
        assert_eq!(rs.len(), 2);
        assert!(matches!(&rs[0], StreamResponse::ArtifactUpdate(a) if a.last_chunk == Some(true)));
        let StreamResponse::Task(t) = &rs[1] else {
            panic!("task");
        };
        assert!(matches!(t.status.state, TaskState::Completed));
        assert!(t.status.message.is_some());
    }

    #[test]
    fn complete_responses_status_code_mirrors_error_flag() {
        // Java `settleCompleteMetadata`: `error==false` → ANSWER_COMPLETE (8).
        let ok = complete_responses("done", "t1", "c1", false);
        let StreamResponse::ArtifactUpdate(ok_a) = &ok[0] else {
            panic!("ok artifact");
        };
        let ok_meta = ok_a.artifact.metadata.as_ref().expect("ok metadata");
        assert_eq!(
            ok_meta.get(A2A_ARTIFACT_STATUS_KEY),
            Some(&Value::from(A2A_ARTIFACT_STATUS_ANSWER_COMPLETE))
        );

        // `error==true` → ERROR_OR_CANCELLED (9).
        let err = complete_responses("boom", "t1", "c1", true);
        let StreamResponse::ArtifactUpdate(err_a) = &err[0] else {
            panic!("err artifact");
        };
        let err_meta = err_a.artifact.metadata.as_ref().expect("err metadata");
        assert_eq!(
            err_meta.get(A2A_ARTIFACT_STATUS_KEY),
            Some(&Value::from(A2A_ARTIFACT_STATUS_ERROR_OR_CANCELLED))
        );
    }
}
