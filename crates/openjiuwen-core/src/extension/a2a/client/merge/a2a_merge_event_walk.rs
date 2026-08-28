//! Event-walk / text-preference helpers — mirrors Java `A2aMergeEventWalk`.

use serde_json::Value;

use crate::extension::a2a::client::merge::a2a_merge_route_hints::{
    extract_status_from_update, extract_status_message_text, extract_task_status,
    is_completed_state,
};
use crate::extension::a2a::common::a2a_map_utils::{extract_text_from_parts, has_text_parts};
use crate::extension::a2a::common::a2a_task_state::is_input_required_state;
use crate::extension::a2a::common::a2a_transformer::from_a2a_response;

/// Drop `▶ 调用 ...` progress markers that carry no real body.
///
/// Behavior matches demo rail / merger golden filtering (not a separate gold
/// `.java` type — kept with event-walk text preference).
pub(crate) fn is_display_status_noise(text: &str) -> bool {
    if text.trim().is_empty() {
        return true;
    }
    let without_status: String = text
        .lines()
        .filter(|line| {
            let l = line.trim();
            !(l.starts_with("▶ 调用") || l.starts_with("▶调用"))
        })
        .collect::<Vec<_>>()
        .join("\n");
    without_status.trim().is_empty()
}

/// Is `event` (an artifact_update map) a working delegation_progress artifact?
/// Mirrors Java `isWorkingDelegationArtifactUpdate`.
pub(crate) fn is_working_delegation_artifact_update(event: &Value) -> bool {
    use crate::duplexagent::schema::deferred_a2a_handoff_settle::is_delegation_progress_type;
    let update = match event.get("artifact_update").and_then(|v| v.as_object()) {
        Some(o) => o,
        None => return false,
    };
    let artifact = match update.get("artifact").and_then(|v| v.as_object()) {
        Some(a) => a,
        None => return false,
    };
    let metadata = match artifact.get("metadata").and_then(|v| v.as_object()) {
        Some(m) => m,
        None => return false,
    };
    let stage = metadata.get("stage").and_then(|v| v.as_str()).unwrap_or("");
    let result_type = metadata.get("result_type");
    is_delegation_progress_type(result_type)
        && !stage.is_empty()
        && stage.eq_ignore_ascii_case("working")
}

/// `preferLongerText`: keep the longer of two strings (current/candidate).
pub(crate) fn prefer_longer_text(
    current: Option<String>,
    candidate: Option<String>,
) -> Option<String> {
    match (current, candidate) {
        (None, c) => c,
        (c, None) => c,
        (Some(cur), Some(cand)) => {
            if cand.len() > cur.len() {
                Some(cand)
            } else {
                Some(cur)
            }
        }
    }
}

/// `preferCompletedSettleBody`: prefer a real settle body over mid-flight
/// display-status artifacts. Mirrors Java.
pub(crate) fn prefer_completed_settle_body(
    mid_flight: &str,
    settle: Option<String>,
) -> Option<String> {
    if let Some(s) = &settle {
        if !s.trim().is_empty() && !is_display_status_noise(s) {
            return Some(s.trim().to_string());
        }
    }
    prefer_longer_text(
        if mid_flight.trim().is_empty() {
            None
        } else {
            Some(mid_flight.to_string())
        },
        settle,
    )
}

/// `preferInputRequiredOutput`: prefer the suspend prompt over artifact text.
pub(crate) fn prefer_input_required_output(
    prompt: Option<String>,
    artifact: Option<String>,
) -> Option<String> {
    if let Some(p) = &prompt {
        if !p.trim().is_empty() {
            return prefer_longer_text(prompt, artifact);
        }
    }
    artifact
}

/// Extract text from an artifact_update event's artifact parts. Mirrors Java
/// `appendArtifactText`.
pub(crate) fn artifact_text_from_event(event: &Value) -> Option<String> {
    let update = event.get("artifact_update").and_then(|v| v.as_object())?;
    let artifact = update.get("artifact").and_then(|v| v.as_object())?;
    let parts = artifact.get("parts").unwrap_or(&Value::Null);
    extract_text_from_parts(parts)
}

/// `resolveInputRequiredPrompt`: scan events for the richest input-required
/// prompt (status.message text preferred). Mirrors Java.
pub(crate) fn resolve_input_required_prompt(events: &[Value]) -> Option<String> {
    let mut best: Option<String> = None;
    for event in events {
        if let Some(su) = event.get("status_update") {
            if let Some(status) = extract_status_from_update(su) {
                if let Some(state) = status
                    .as_object()
                    .and_then(|o| o.get("state"))
                    .and_then(|v| v.as_str())
                {
                    if is_input_required_state(state) {
                        best =
                            prefer_longer_text(best.clone(), extract_status_message_text(status));
                    }
                }
            }
            if best.as_ref().map(|s| s.trim().is_empty()).unwrap_or(true) {
                let transformed = from_a2a_response(event);
                best = prefer_longer_text(best.clone(), extract_envelope_text(&transformed));
            }
        }
        if let Some(task) = event.get("task") {
            if let Some(status) = extract_task_status(task) {
                if let Some(state) = status
                    .as_object()
                    .and_then(|o| o.get("state"))
                    .and_then(|v| v.as_str())
                {
                    if is_input_required_state(state) {
                        best =
                            prefer_longer_text(best.clone(), extract_status_message_text(status));
                    }
                }
            }
        }
    }
    best
}

/// `resolveCompletedStatusPrompt`: scan for terminal status message text.
pub(crate) fn resolve_completed_status_prompt(events: &[Value]) -> Option<String> {
    let mut best: Option<String> = None;
    for event in events {
        if let Some(su) = event.get("status_update").and_then(|v| v.as_object()) {
            if let Some(status) = extract_status_from_update(&Value::Object(su.clone())) {
                let terminal = su.get("final").and_then(|v| v.as_bool()).unwrap_or(false)
                    || status
                        .as_object()
                        .and_then(|o| o.get("state"))
                        .and_then(|v| v.as_str())
                        .map(is_completed_state)
                        .unwrap_or(false);
                if terminal {
                    best = prefer_longer_text(best.clone(), extract_status_message_text(status));
                }
            }
        }
        if let Some(task) = event.get("task") {
            if let Some(status) = extract_task_status(task) {
                if let Some(state) = status
                    .as_object()
                    .and_then(|o| o.get("state"))
                    .and_then(|v| v.as_str())
                {
                    if is_completed_state(state) {
                        best =
                            prefer_longer_text(best.clone(), extract_status_message_text(status));
                    }
                }
            }
        }
    }
    best
}

/// Extract the envelope-level text (output / response / artifacts text).
/// Mirrors Java `extractEnvelopeText`.
pub(crate) fn extract_envelope_text(envelope: &Value) -> Option<String> {
    let obj = match envelope.as_object() {
        Some(o) if !o.is_empty() => o,
        _ => return None,
    };
    if let Some(output) = obj.get("output") {
        if let Some(s) = output.as_str() {
            if !s.trim().is_empty() {
                return Some(s.trim().to_string());
            }
        }
    }
    if let Some(response) = obj.get("response") {
        if let Some(s) = response.as_str() {
            if !s.trim().is_empty() {
                return Some(s.trim().to_string());
            }
        }
    }
    // fall back to artifact text
    let parts = obj.get("artifacts").unwrap_or(&Value::Null);
    let arr = match parts.as_array() {
        Some(a) => a,
        None => return None,
    };
    let mut buf = String::new();
    for art in arr {
        if let Some(t) = extract_text_from_parts(art.get("parts").unwrap_or(&Value::Null)) {
            buf.push_str(&t);
        }
    }
    if buf.trim().is_empty() {
        None
    } else {
        Some(buf)
    }
}

/// Resolve a task id from events (envelope → status → event scan).
/// Mirrors Java `resolveTaskId`.
pub(crate) fn resolve_task_id(events: &[Value], latest_envelope: Option<&Value>) -> Option<String> {
    if let Some(env) = latest_envelope {
        if let Some(id) = env.get("task_id").and_then(|v| v.as_str()) {
            if !id.is_empty() {
                return Some(id.to_string());
            }
        }
    }
    // event-level task_id extraction (A2aClientTaskSupport.extractTaskId)
    for event in events {
        if let Some(id) = event
            .get("task_id")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
        {
            return Some(id.to_string());
        }
        if let Some(t) = event.get("task").and_then(|v| v.as_object()) {
            if let Some(id) = t
                .get("id")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
            {
                return Some(id.to_string());
            }
            if let Some(id) = t
                .get("task_id")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
            {
                return Some(id.to_string());
            }
        }
        if let Some(au) = event.get("artifact_update").and_then(|v| v.as_object()) {
            if let Some(id) = au
                .get("task_id")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
            {
                return Some(id.to_string());
            }
        }
        if let Some(su) = event.get("status_update").and_then(|v| v.as_object()) {
            if let Some(id) = su
                .get("task_id")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
            {
                return Some(id.to_string());
            }
        }
    }
    None
}

/// `selectResponseEvent`: pick the richest event when no merge applies.
/// Mirrors Java.
pub(crate) fn select_response_event(events: &[Value]) -> Option<Value> {
    let mut message_with_text: Option<&Value> = None;
    let mut task_with_content: Option<&Value> = None;
    let mut artifact_update: Option<&Value> = None;
    let mut latest_task: Option<&Value> = None;
    for event in events {
        if let Some(msg) = event.get("message") {
            if has_text_parts(msg.get("parts").unwrap_or(&Value::Null)) {
                message_with_text = Some(event);
            }
        }
        if let Some(task) = event.get("task") {
            latest_task = Some(event);
            if task_has_content(task) {
                task_with_content = Some(event);
            }
        }
        if event.get("artifact_update").is_some() {
            artifact_update = Some(event);
        }
    }
    if let Some(m) = message_with_text {
        return Some(m.clone());
    }
    if let Some(t) = task_with_content {
        return Some(t.clone());
    }
    if let Some(a) = artifact_update {
        return Some(a.clone());
    }
    if let Some(t) = latest_task {
        return Some(t.clone());
    }
    events.last().cloned()
}

/// `taskHasContent`: a task has artifacts or a status message with text.
pub(crate) fn task_has_content(task: &Value) -> bool {
    let obj = match task.as_object() {
        Some(o) => o,
        None => return false,
    };
    if let Some(arts) = obj.get("artifacts").and_then(|v| v.as_array()) {
        if !arts.is_empty() {
            return true;
        }
    }
    if let Some(status) = obj.get("status") {
        if let Some(msg) = status.as_object().and_then(|o| o.get("message")) {
            return has_text_parts(msg.get("parts").unwrap_or(&Value::Null));
        }
    }
    false
}

/// `messageHasText`.
#[allow(dead_code)]
pub(crate) fn message_has_text(message: &Value) -> bool {
    has_text_parts(message.get("parts").unwrap_or(&Value::Null))
}

/// Prefer the richer of two status maps (longer message text wins).
pub(crate) fn prefer_richer_status(current: Option<Value>, candidate: Value) -> Option<Value> {
    match current {
        None => Some(candidate),
        Some(cur) => {
            let cur_text = extract_status_message_text(&cur);
            let cand_text = extract_status_message_text(&candidate);
            if let Some(c) = &cand_text {
                if !c.trim().is_empty()
                    && (cur_text.is_none()
                        || c.len() > cur_text.as_ref().map(|s| s.len()).unwrap_or(0))
                {
                    return Some(candidate);
                }
            }
            Some(cur)
        }
    }
}
