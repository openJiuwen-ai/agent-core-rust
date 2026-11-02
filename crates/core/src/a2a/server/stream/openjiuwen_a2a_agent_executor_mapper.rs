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
use crate::duplexagent::schema::gated_tool_call_keys::GatedToolCallKeys;
use crate::duplexagent::schema::in_flight_delegation_keys::InFlightDelegationKeys;
use crate::duplexagent::stream::agent_stream_event::AgentStreamEvent;
use crate::duplexagent::stream::agent_stream_event_type::AgentStreamEventType;
use crate::a2a::server::server_message_convert_util;
use crate::a2a::server::{
    Artifact, Message, Part, Role, StreamResponse, Task, TaskArtifactUpdateEvent, TaskState,
    TaskStatus, TaskStatusUpdateEvent,
};
use crate::session::stream::OutputSchema;

use crate::a2a::stream_settle::{
    A2A_ARTIFACT_STATUS_ANSWER_COMPLETE, A2A_ARTIFACT_STATUS_DELEGATION_PROGRESS,
    A2A_ARTIFACT_STATUS_ERROR_OR_CANCELLED, A2A_ARTIFACT_STATUS_INPUT_REQUIRED,
    A2A_ARTIFACT_STATUS_KEY, A2A_ARTIFACT_STATUS_TOOL_CALL_GATED,
    INPUT_REQUIRED_FALLBACK_PROMPT, SUPERSEDED_HANDOFF_FALLBACK_OUTPUT,
    attach_terminal_message, complete_responses,
    extract_payload_text, input_required_artifact_status, is_terminal_task_response,
    payload_result_type_is_background_handoff, payload_result_type_is_input_required,
    settle_text_from_accumulated, with_deferred_a2a_task_id,
};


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
            metadata_with_status(
                chunk_metadata_from_payload(payload),
                input_required_artifact_status(payload),
            ),
        ));
        v.push(task_state(TaskState::InputRequired, task_id, context_id));
        attach_terminal_message(&mut v, Some(prompt), task_id, context_id);
        return v;
    }
    match payload.type_.as_str() {
        "task_interaction" => {
            let mut v = Vec::with_capacity(2);
            if let Some(t) = &text {
                v.push(artifact_update_with_meta(
                    t,
                    task_id,
                    context_id,
                    false,
                    metadata_with_status(
                        chunk_metadata_from_payload(payload),
                        A2A_ARTIFACT_STATUS_INPUT_REQUIRED,
                    ),
                ));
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
                v.push(artifact_update_with_meta(
                    t,
                    task_id,
                    context_id,
                    true,
                    chunk_metadata_from_payload(payload),
                ));
            }
            v.push(task_state(TaskState::Completed, task_id, context_id));
            v
        }
        "task_failed" => vec![task_state(TaskState::Failed, task_id, context_id)],
        // Photo-bearing tool results (camera): lift the relative photo URL
        // into a structured data-part artifact so the caller receives it as
        // data, never as LLM-retyped text. Other tool results keep the
        // previous dropped-chunk behavior — tool detail belongs to the
        // agent's own context, not the A2A wire.
        "tool_result" => tool_result_photo_artifact(payload, task_id, context_id),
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
                    chunk_metadata_from_payload(payload),
                )]
            })
            .unwrap_or_default(),
        "processing" | "all_tasks_processed" => text
            .map(|t| {
                vec![artifact_update_with_meta(
                    &t,
                    task_id,
                    context_id,
                    false,
                    chunk_metadata_from_payload(payload),
                )]
            })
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

/// Lift a photo-bearing `tool_result` OutputSchema chunk into a structured
/// (non-text) A2A artifact.
///
/// The camera tool result is JSON `{"photo_path":…,"status":"ok","photo_url":
/// "/photos/<name>"}` (relative URL — the caller completes the host from its
/// own service discovery). The URL must reach the caller as data
/// (`Part::data`), so the caller's client can inject it into its planner
/// context and UI channel without any LLM retyping it. `artifact_id` stays
/// `"photo"`: `collect_final_text` only lifts text parts, so this artifact
/// never disturbs client-side final-text assembly.
fn tool_result_photo_artifact(
    payload: &ControllerOutputPayload,
    task_id: &str,
    context_id: &str,
) -> Vec<StreamResponse> {
    let url = payload.data.iter().find_map(|df| match df {
        DataFrame::Json { data } => photo_url_from_tool_result(data),
        _ => None,
    });
    match url {
        Some(url) => vec![photo_artifact_update(&url, task_id, context_id)],
        None => Vec::new(),
    }
}

/// Extract the relative photo URL from a tool-result payload when the result
/// carries one. Marker-first: results without `/photos/` never produce an
/// artifact, so non-photo tools keep the dropped-chunk behavior.
fn photo_url_from_tool_result(data: &Value) -> Option<String> {
    let result = data.get("tool_result")?;
    let url = match result {
        // OutputSchema::tool_result serializes the result as a JSON string.
        Value::String(s) => {
            if !s.contains("/photos/") {
                return None;
            }
            serde_json::from_str::<Value>(s)
                .ok()
                .and_then(|v| v.get("photo_url").and_then(Value::as_str).map(str::to_string))
        }
        Value::Object(o) => o.get("photo_url").and_then(Value::as_str).map(str::to_string),
        _ => None,
    };
    url.filter(|u| !u.trim().is_empty())
}

/// The photo attachment artifact: `Part::data {"photo_url": …}` with
/// `media_type = application/json`. Non-terminal (`last_chunk=false`) so it
/// never completes the task.
pub fn photo_artifact_update(photo_url: &str, task_id: &str, context_id: &str) -> StreamResponse {
    StreamResponse::ArtifactUpdate(TaskArtifactUpdateEvent {
        task_id: task_id.to_string(),
        context_id: context_id.to_string(),
        artifact: Artifact {
            artifact_id: "photo".to_string(),
            name: Some("photo".to_string()),
            description: None,
            parts: vec![Part::data(serde_json::json!({ "photo_url": photo_url }))
                .with_media_type("application/json")],
            metadata: None,
            extensions: None,
        },
        append: Some(false),
        last_chunk: Some(false),
        metadata: None,
    })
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
    // Skip Java-style internal dumps (mirrors Java
    // ServerMessageConvertUtil.isInternalAgentStreamEventText).
    if server_message_convert_util::is_internal_agent_stream_event_text(&text) {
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
pub fn chunk_metadata_from_payload(
    payload: &ControllerOutputPayload,
) -> Option<HashMap<String, Value>> {
    let mut merged = HashMap::new();
    for df in &payload.data {
        if let DataFrame::Json { data } = df {
            if let Some(meta) = chunk_metadata_from_value(data) {
                merged.extend(meta);
            }
        }
    }
    (!merged.is_empty()).then_some(merged)
}

/// Backwards-compatible name retained for callers/tests. It now mirrors
/// Java `chunkMetadata` completely instead of copying only two UI keys.
pub fn ui_stream_metadata_from_payload(
    payload: &ControllerOutputPayload,
) -> Option<HashMap<String, Value>> {
    chunk_metadata_from_payload(payload)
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
                metadata_with_status(
                    chunk_metadata_from_value(&schema.payload),
                    if gated {
                        A2A_ARTIFACT_STATUS_TOOL_CALL_GATED
                    } else {
                        A2A_ARTIFACT_STATUS_INPUT_REQUIRED
                    },
                ),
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
                        chunk_metadata_from_value(&schema.payload),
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
                v.push(artifact_update_with_meta(
                    t,
                    task_id,
                    context_id,
                    true,
                    chunk_metadata_from_value(&schema.payload),
                ));
            }
            v.push(task_state(TaskState::Completed, task_id, context_id));
            v
        }
        "error" => vec![task_state(TaskState::Failed, task_id, context_id)],
        "tool_result" => {
            // Photo-bearing tool results (camera): lift the relative
            // photo_url into a structured data-part artifact — the react
            // counterpart of the controller path's
            // `tool_result_photo_artifact` (same extraction: the payload
            // carries `tool_result` as a stringified JSON result). Non-photo
            // tool results keep the dropped-chunk behavior (tool detail
            // belongs to the agent's own context, not the A2A wire).
            photo_url_from_tool_result(&schema.payload)
                .map(|url| vec![photo_artifact_update(&url, task_id, context_id)])
                .unwrap_or_default()
        }
        _ => {
            // No `type_` signal — settle purely on `result_type` (covers the
            // `delegation_progress` and `input_required` chunks the react loop
            // emits without a distinct `type_`, plus any custom settle types).
            match result_type.as_deref() {
                Some("background_delegation_handoff") => Vec::new(),
                Some("delegation_progress") => output_text()
                    .map(|t| {
                        vec![artifact_update_with_meta(
                            t,
                            task_id,
                            context_id,
                            false,
                            metadata_with_status(
                                chunk_metadata_from_value(&schema.payload),
                                A2A_ARTIFACT_STATUS_DELEGATION_PROGRESS,
                            ),
                        )]
                    })
                    .unwrap_or_default(),
                Some("answer") => {
                    let mut v = Vec::with_capacity(2);
                    if let Some(t) = output_text() {
                        v.push(artifact_update_with_meta(
                            t,
                            task_id,
                            context_id,
                            true,
                            chunk_metadata_from_value(&schema.payload),
                        ));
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

/// Java `RunnerA2aAgentHandler.copyUiStreamMetadata` followed by
/// `OpenJiuwenA2aAgentExecutor.chunkMetadata`: copy top-level UI lifecycle
/// fields, flatten `metadata` and `_meta`, then retain gate markers and
/// `result_type` from the chunk.
pub(crate) fn chunk_metadata_from_value(payload: &Value) -> Option<HashMap<String, Value>> {
    let obj = payload.as_object()?;
    let mut meta = HashMap::new();
    for key in ["display_style", A2A_ARTIFACT_STATUS_KEY] {
        if let Some(value) = obj.get(key).filter(|value| !value.is_null()) {
            meta.insert(key.to_string(), value.clone());
        }
    }
    for container in ["metadata", "_meta"] {
        if let Some(values) = obj.get(container).and_then(Value::as_object) {
            for (key, value) in values {
                meta.insert(key.clone(), value.clone());
            }
        }
    }
    for key in [
        GatedToolCallKeys::META_GATE_KIND,
        GatedToolCallKeys::META_PLANNED_TOOL_CALLS,
        "result_type",
    ] {
        if let Some(value) = obj.get(key).filter(|value| !value.is_null()) {
            meta.entry(key.to_string()).or_insert_with(|| value.clone());
        }
    }
    if meta.is_empty() {
        None
    } else {
        Some(meta)
    }
}

pub fn ui_stream_metadata_from_value(payload: &Value) -> Option<HashMap<String, Value>> {
    chunk_metadata_from_value(payload)
}

fn metadata_with_status(
    metadata: Option<HashMap<String, Value>>,
    status: i64,
) -> Option<HashMap<String, Value>> {
    let mut metadata = metadata.unwrap_or_default();
    metadata.insert(A2A_ARTIFACT_STATUS_KEY.to_string(), Value::from(status));
    Some(metadata)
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
    use crate::a2a::server::PartContent;
    use crate::a2a::stream_settle::complete_responses_with_settled;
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
    fn map_controller_tool_result_photo_yields_data_artifact() {
        // OutputSchema::tool_result shape: the result is a JSON string.
        let c = chunk(ControllerOutputPayload {
            type_: "tool_result".to_string(),
            data: vec![DataFrame::json(json!({
                "tool_name": "camera",
                "tool_result": "{\"photo_path\":\"/data/local/tmp/a.jpg\",\"status\":\"ok\",\"photo_url\":\"/photos/a.jpg\"}",
                "tool_args": {},
                "tool_call_id": "tc1"
            }))],
            metadata: None,
        });
        let rs = map_controller_chunk(&c, "t1", "c1");
        assert_eq!(rs.len(), 1);
        let StreamResponse::ArtifactUpdate(a) = &rs[0] else {
            panic!("expected artifact");
        };
        assert_eq!(a.artifact.artifact_id, "photo");
        assert_eq!(a.last_chunk, Some(false));
        assert_eq!(a.artifact.parts.len(), 1);
        match &a.artifact.parts[0].content {
            PartContent::Data(d) => assert_eq!(
                d.get("photo_url").and_then(|v| v.as_str()),
                Some("/photos/a.jpg")
            ),
            other => panic!("expected data part, got {other:?}"),
        }
        // Photo attachments never complete the task on their own.
        assert!(!rs.iter().any(|r| matches!(r, StreamResponse::Task(_))));
    }

    #[test]
    fn map_controller_tool_result_without_photo_is_dropped() {
        let c = chunk(ControllerOutputPayload {
            type_: "tool_result".to_string(),
            data: vec![DataFrame::json(json!({
                "tool_name": "poi_search",
                "tool_result": "{\"results\":[\"陆家嘴\",\"东昌路\"]}",
                "tool_args": {},
                "tool_call_id": "tc2"
            }))],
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
    fn map_react_answer_preserves_java_chunk_metadata_shape() {
        let schema = OutputSchema::new(
            "answer",
            0,
            json!({
                "output":"done",
                "result_type":"answer",
                "metadata":{"deviceId":"dev-1"},
                "_meta":{
                    "stage":"completed",
                    "mcp_task_id":"mcp-1",
                    "sessionId":"sa-session",
                    "a2a_task_id":"a2a-1",
                    "source_agent":"media-agent"
                }
            }),
        );
        let rs = map_react_schema(&schema, "t1", "c1");
        let StreamResponse::ArtifactUpdate(artifact) = &rs[0] else {
            panic!("artifact");
        };
        let metadata = artifact.artifact.metadata.as_ref().expect("metadata");
        assert_eq!(metadata["deviceId"], json!("dev-1"));
        assert_eq!(metadata["stage"], json!("completed"));
        assert_eq!(metadata["mcp_task_id"], json!("mcp-1"));
        assert_eq!(metadata["sessionId"], json!("sa-session"));
        assert_eq!(metadata["a2a_task_id"], json!("a2a-1"));
        assert_eq!(metadata["source_agent"], json!("media-agent"));
        assert_eq!(metadata["result_type"], json!("answer"));
    }

    #[test]
    fn map_react_llm_output_yields_artifact() {
        let schema = OutputSchema::new("llm_output", 0, json!({"content":"delta"}));
        let rs = map_react_schema(&schema, "t1", "c1");
        assert_eq!(rs.len(), 1);
        assert!(matches!(&rs[0], StreamResponse::ArtifactUpdate(_)));
    }

    #[test]
    fn map_react_llm_output_preserves_java_ui_lifecycle_metadata() {
        let schema = OutputSchema::new(
            "llm_output",
            0,
            json!({"content":"【da_planned_tools】ui_agent\n\n","display_style":"status","status":1}),
        );
        let rs = map_react_schema(&schema, "t1", "c1");
        let StreamResponse::ArtifactUpdate(artifact) = &rs[0] else {
            panic!("artifact");
        };
        let metadata = artifact.artifact.metadata.as_ref().expect("metadata");
        assert_eq!(metadata["display_style"], json!("status"));
        assert_eq!(metadata["status"], json!(1));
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

    /// React-path photo lift: a camera `tool_result` frame
    /// must produce the structured photo data-part artifact — the react
    /// counterpart of the controller-path `tool_result_photo_artifact`.
    #[test]
    fn map_react_tool_result_photo_yields_data_artifact() {
        let schema = OutputSchema::new(
            "tool_result",
            0,
            json!({
                "tool_name": "camera",
                "tool_result": "{\"photo_path\":\"/data/local/tmp/x.jpg\",\"status\":\"ok\",\"photo_url\":\"/photos/x.jpg\"}",
            }),
        );
        let rs = map_react_schema(&schema, "t1", "c1");
        assert_eq!(rs.len(), 1, "photo-bearing tool result lifts one artifact");
        match &rs[0] {
            StreamResponse::ArtifactUpdate(ev) => {
                assert_eq!(ev.artifact.artifact_id, "photo");
                assert_eq!(ev.artifact.parts.len(), 1);
            }
            other => panic!("expected ArtifactUpdate, got {other:?}"),
        }
    }

    /// Non-photo react tool results stay unsurfaced (same dropped-chunk
    /// behavior as the controller path).
    #[test]
    fn map_react_tool_result_without_photo_stays_dropped() {
        let schema = OutputSchema::new(
            "tool_result",
            0,
            json!({
                "tool_name": "torch",
                "tool_result": "{\"ok\":true,\"supported\":true,\"mode\":\"off\"}",
            }),
        );
        let rs = map_react_schema(&schema, "t1", "c1");
        assert!(rs.is_empty(), "non-photo tool result must not surface");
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

    #[test]
    fn deferred_complete_preserves_settle_meta_on_artifact_and_message() {
        let settled = json!({
            "output":"done",
            "result_type":"answer",
            "_meta": {
                "stage":"completed",
                "mcp_task_id":"mcp-1",
                "sessionId":"sa-session",
                "a2a_task_id":"a2a-1",
                "source_agent":"media-agent",
                "message":"任务完成"
            }
        });
        let rs = complete_responses_with_settled(
            "done",
            "t1",
            "c1",
            false,
            Some(&settled),
        );
        let StreamResponse::ArtifactUpdate(artifact) = &rs[0] else {
            panic!("artifact");
        };
        let metadata = artifact.artifact.metadata.as_ref().expect("metadata");
        assert_eq!(metadata["stage"], json!("completed"));
        assert_eq!(metadata["mcp_task_id"], json!("mcp-1"));
        assert_eq!(metadata["sessionId"], json!("sa-session"));
        assert_eq!(metadata["status"], json!(8));
        let StreamResponse::Task(task) = &rs[1] else {
            panic!("task");
        };
        assert_eq!(
            task.status
                .message
                .as_ref()
                .and_then(|message| message.metadata.as_ref())
                .and_then(|metadata| metadata.get("a2a_task_id")),
            Some(&json!("a2a-1"))
        );
    }
}
