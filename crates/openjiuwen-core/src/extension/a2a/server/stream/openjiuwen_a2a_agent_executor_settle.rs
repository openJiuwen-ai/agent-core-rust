//! A2A stream settle / complete helpers — mirrors Java
//! `OpenJiuwenA2aAgentExecutor.settleCompleteMetadata` +
//! `processStreaming` settle logic.
//!
//! DA→SA lifecycle codes (`metadata.status`) live in
//! [`crate::extension::a2a::common::a2a_artifact_status`] (Java `A2aArtifactStatus`)
//! and are re-exported below for call-site compatibility.

use std::collections::HashMap;

use serde_json::Value;

use crate::controller::schema::controller_output::{
    ControllerOutputChunk, ControllerOutputPayload,
};
use crate::controller::schema::data_frame::DataFrame;
use crate::duplexagent::schema::gated_tool_call_keys::GatedToolCallKeys;
use crate::duplexagent::schema::in_flight_delegation_keys::InFlightDelegationKeys;
use crate::duplexagent::stream::agent_stream_event::AgentStreamEvent;
use crate::extension::a2a::server::{
    Artifact, Message, Part, Role, StreamResponse, TaskArtifactUpdateEvent, TaskState,
    TaskStatusUpdateEvent,
};
// Re-import functions kept in stream_mapper (cross-dependency: settle calls
// mapper's artifact_update_with_meta / task_state).
use crate::extension::a2a::stream_mapper::{
    artifact_update_with_meta, chunk_metadata_from_value, task_state,
};

// Lifecycle codes live in common (Java `A2aArtifactStatus`); re-export so
// existing `stream_settle::A2A_ARTIFACT_STATUS_*` call sites keep working.
pub(crate) use crate::extension::a2a::common::a2a_artifact_status::{
    A2A_ARTIFACT_STATUS_ANSWER_COMPLETE, A2A_ARTIFACT_STATUS_DELEGATION_PROGRESS,
    A2A_ARTIFACT_STATUS_ERROR_OR_CANCELLED, A2A_ARTIFACT_STATUS_INPUT_REQUIRED,
    A2A_ARTIFACT_STATUS_KEY, A2A_ARTIFACT_STATUS_TOOL_CALL_GATED,
};

/// Fallback body when stream ends without settling text (Java
/// `SUPERSEDED_HANDOFF_FALLBACK_OUTPUT`).
pub(crate) const SUPERSEDED_HANDOFF_FALLBACK_OUTPUT: &str = "委派已取消（被新请求取代）";

/// Java `OpenJiuwenA2aAgentExecutor.processStreaming` prompt fallback when the
/// force-finish chunk carries no `output`/`response` text.
pub(crate) const INPUT_REQUIRED_FALLBACK_PROMPT: &str = "请补充所需信息后继续";

/// Java `withDeferredA2aTaskId` — stamp A2A task id onto duplex inputs.
pub(crate) fn with_deferred_a2a_task_id(mut inputs: Value, a2a_task_id: &str) -> Value {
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

pub(crate) fn is_terminal_task_response(resp: &StreamResponse) -> bool {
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
pub(crate) fn complete_responses(
    text: &str,
    task_id: &str,
    context_id: &str,
    is_error: bool,
) -> Vec<StreamResponse> {
    complete_responses_with_settled(text, task_id, context_id, is_error, None)
}

/// Deferred completion with the original settle payload. This is the Rust
/// counterpart of Java `settleCompleteMetadata(settled)`: metadata and
/// `_meta` must survive as A2A artifact metadata instead of being replaced by
/// only `display_style`/`status`.
pub(crate) fn complete_responses_with_settled(
    text: &str,
    task_id: &str,
    context_id: &str,
    is_error: bool,
    settled: Option<&Value>,
) -> Vec<StreamResponse> {
    let status = if is_error {
        A2A_ARTIFACT_STATUS_ERROR_OR_CANCELLED
    } else {
        A2A_ARTIFACT_STATUS_ANSWER_COMPLETE
    };
    let mut metadata = settled
        .and_then(chunk_metadata_from_value)
        .unwrap_or_default();
    metadata
        .entry("display_style".to_string())
        .or_insert_with(|| Value::String("result".to_string()));
    if is_error {
        metadata.insert("error".to_string(), Value::Bool(true));
    }
    metadata.insert(A2A_ARTIFACT_STATUS_KEY.to_string(), Value::from(status));
    let mut mapped = vec![
        artifact_update_with_meta(text, task_id, context_id, true, Some(metadata)),
        task_state(TaskState::Completed, task_id, context_id),
    ];
    attach_terminal_message(&mut mapped, Some(text), task_id, context_id);
    mapped
}

/// Java `settleInputRequiredMetadata(settled)`.
pub(crate) fn input_required_metadata(settled: &Value) -> HashMap<String, Value> {
    let mut metadata = chunk_metadata_from_value(settled).unwrap_or_default();
    let gated = settled
        .get("result_type")
        .and_then(Value::as_str)
        .is_some_and(|value| {
            value.eq_ignore_ascii_case(GatedToolCallKeys::RESULT_TYPE_TOOL_CALL_GATED)
        })
        || GatedToolCallKeys::looks_like_gated_output(
            settled.get("output").unwrap_or(&Value::Null),
        );
    metadata.insert(
        "result_type".to_string(),
        Value::String("input_required".to_string()),
    );
    metadata.insert(
        A2A_ARTIFACT_STATUS_KEY.to_string(),
        Value::from(if gated {
            A2A_ARTIFACT_STATUS_TOOL_CALL_GATED
        } else {
            A2A_ARTIFACT_STATUS_INPUT_REQUIRED
        }),
    );
    metadata
}

/// Pick settle body from accumulated token text, or the superseded-handoff fallback.
pub(crate) fn settle_text_from_accumulated(accumulated: &str) -> &str {
    let t = accumulated.trim();
    if t.is_empty() {
        SUPERSEDED_HANDOFF_FALLBACK_OUTPUT
    } else {
        t
    }
}

pub(crate) fn attach_terminal_message(
    mapped: &mut [StreamResponse],
    text: Option<&str>,
    task_id: &str,
    context_id: &str,
) {
    let Some(text) = text.filter(|t| !t.is_empty()) else {
        return;
    };
    // Java `buildAccumulatedMessage(..., chunkMetadata, ...)` carries the
    // same metadata on Task.status.message as on the settling artifact.
    let terminal_metadata = mapped.iter().rev().find_map(|response| match response {
        StreamResponse::ArtifactUpdate(event) => event
            .artifact
            .metadata
            .clone()
            .or_else(|| event.metadata.clone()),
        _ => None,
    });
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
        m.metadata = terminal_metadata.clone();
        t.status.message = Some(m);
    }
}

/// Extract displayable text from a controller payload's DataFrames.
/// True when a controller `task_completion` payload is the supersede handoff
/// sentinel (`result_type=background_delegation_handoff`).
pub(crate) fn payload_result_type_is_background_handoff(payload: &ControllerOutputPayload) -> bool {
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
pub(crate) fn payload_result_type_is_input_required(payload: &ControllerOutputPayload) -> bool {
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
pub(crate) fn input_required_artifact_status(payload: &ControllerOutputPayload) -> i64 {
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

pub(crate) fn extract_payload_text(payload: &ControllerOutputPayload) -> Option<String> {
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
