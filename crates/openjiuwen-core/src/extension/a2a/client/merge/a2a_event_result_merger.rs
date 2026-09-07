//! A2A event merger — mirrors Java `A2aEventResultMerger`.
//!
//! Entry / orchestration + typed [`A2aEvent`] path. Route hints, event walk,
//! tool-gate, and `from_a2a_response` live in sibling gold-aligned modules.

use serde_json::Value;

use crate::duplexagent::schema::remote_delegation_progress_payload::RemoteDelegationProgressPayload;
use crate::extension::a2a::client::merge::a2a_merge_event_walk::{
    artifact_text_from_event, extract_envelope_text, is_display_status_noise,
    prefer_completed_settle_body, prefer_input_required_output, prefer_longer_text,
    prefer_richer_status, resolve_completed_status_prompt, resolve_input_required_prompt,
    resolve_task_id, select_response_event,
};
use crate::extension::a2a::client::merge::a2a_merge_route_hints::{
    extract_status_from_update, extract_task_status, is_completed_state,
};
use crate::extension::a2a::client::merge::a2a_merge_tool_gate::apply_gated_tool_call_metadata;
use crate::extension::a2a::client::merge::merged_a2a_result::MergedA2aResult;
use crate::extension::a2a::common::a2a_map_utils::extract_text_from_parts;
use crate::extension::a2a::common::a2a_task_state::{
    is_input_required_state, is_terminal_state, state_to_status,
};
use crate::extension::a2a::A2aEvent;

// Keep `event_merger::from_a2a_response` visible to transformer tests.
pub use crate::extension::a2a::common::a2a_transformer::from_a2a_response;
pub(crate) use super::a2a_merge_event_walk::is_working_delegation_artifact_update;

/// `mergeInputRequiredOnly`: pure input-required merge (no artifact updates).
/// Mirrors Java.
fn merge_input_required_only(events: &[Value]) -> Option<Value> {
    let mut latest_envelope: Option<Value> = None;
    let mut input_required_status: Option<Value> = None;
    for event in events {
        if let Some(su) = event.get("status_update") {
            if let Some(status) = extract_status_from_update(su) {
                if let Some(state) = status
                    .as_object()
                    .and_then(|o| o.get("state"))
                    .and_then(|v| v.as_str())
                {
                    if is_input_required_state(state) {
                        input_required_status =
                            prefer_richer_status(input_required_status, status.clone());
                    }
                }
            }
        }
        if let Some(task) = event.get("task") {
            latest_envelope = Some(from_a2a_response(event));
            if let Some(status) = extract_task_status(task) {
                if let Some(state) = status
                    .as_object()
                    .and_then(|o| o.get("state"))
                    .and_then(|v| v.as_str())
                {
                    if is_input_required_state(state) {
                        input_required_status =
                            prefer_richer_status(input_required_status, status.clone());
                    }
                }
            }
        }
    }
    let _ = input_required_status?;
    let mut merged = match &latest_envelope {
        Some(env) => env.clone(),
        None => serde_json::Map::new().into(),
    };
    if let Some(m) = merged.as_object_mut() {
        m.insert(
            "status".to_string(),
            Value::String("input-required".to_string()),
        );
        m.insert(
            "result_type".to_string(),
            Value::String("input_required".to_string()),
        );
        let prompt = resolve_input_required_prompt(events);
        let output = prefer_input_required_output(prompt, None);
        if let Some(o) = output {
            if !o.trim().is_empty() {
                m.insert("output".to_string(), Value::String(o));
            }
        }
        let task_id = resolve_task_id(events, latest_envelope.as_ref());
        if let Some(id) = task_id {
            if !id.is_empty() {
                m.insert("task_id".to_string(), Value::String(id));
            }
        }
    }
    Some(merged)
}

/// `mergeStreamingArtifactEvents`: the artifact-aware merge path.
/// Mirrors Java.
fn merge_streaming_artifact_events(events: &[Value]) -> Value {
    let mut text_builder = String::new();
    let mut latest_envelope: Option<Value> = None;
    let mut input_required_status: Option<Value> = None;
    for event in events {
        if event.get("artifact_update").is_some() {
            let partial = from_a2a_response(event);
            latest_envelope = Some(partial.clone());
            if !is_working_delegation_artifact_update(event) {
                if let Some(t) = artifact_text_from_event(event) {
                    text_builder.push_str(&t);
                }
            }
            continue;
        }
        if let Some(su) = event.get("status_update") {
            if let Some(status) = extract_status_from_update(su) {
                if let Some(state) = status
                    .as_object()
                    .and_then(|o| o.get("state"))
                    .and_then(|v| v.as_str())
                {
                    if is_input_required_state(state) {
                        input_required_status =
                            prefer_richer_status(input_required_status, status.clone());
                    }
                    // COMPLETE settle body lives on status.message; keep it as the
                    // envelope so mid-flight "▶ 调用 …" artifacts cannot win when the
                    // SDK task map is empty.
                    if is_completed_state(state) {
                        latest_envelope = Some(from_a2a_response(event));
                    }
                }
            }
        }
        if event.get("task").is_some() {
            let from_task = from_a2a_response(event);
            // Prefer the status_update COMPLETE envelope when the task map has no
            // settle text of its own.
            if latest_envelope.is_none() || extract_envelope_text(&from_task).is_some() {
                latest_envelope = Some(from_task);
            }
            if let Some(task) = event.get("task") {
                if let Some(status) = extract_task_status(task) {
                    if let Some(state) = status
                        .as_object()
                        .and_then(|o| o.get("state"))
                        .and_then(|v| v.as_str())
                    {
                        if is_input_required_state(state) {
                            input_required_status =
                                prefer_richer_status(input_required_status, status.clone());
                        }
                    }
                }
            }
        }
    }
    let merged_text = text_builder.trim().to_string();
    let mut merged = match &latest_envelope {
        Some(env) => env.clone(),
        None => serde_json::Map::new().into(),
    };
    if let Some(m) = merged.as_object_mut() {
        if let Some(ref _status) = input_required_status {
            m.insert(
                "status".to_string(),
                Value::String("input-required".to_string()),
            );
            m.insert(
                "result_type".to_string(),
                Value::String("input_required".to_string()),
            );
            let prompt = resolve_input_required_prompt(events);
            let output = prefer_input_required_output(prompt, Some(merged_text.clone()));
            if let Some(o) = output {
                if !o.trim().is_empty() {
                    m.insert("output".to_string(), Value::String(o));
                }
            }
            let task_id = resolve_task_id(events, latest_envelope.as_ref());
            if let Some(id) = task_id {
                if !id.is_empty() {
                    m.insert("task_id".to_string(), Value::String(id));
                }
            }
            return merged;
        }
        m.insert("status".to_string(), Value::String("completed".to_string()));
        m.insert(
            "result_type".to_string(),
            Value::String("answer".to_string()),
        );
        let completed_prompt = resolve_completed_status_prompt(events);
        let from_envelope = extract_envelope_text(latest_envelope.as_ref().unwrap_or(&Value::Null));
        let settle_body = prefer_longer_text(completed_prompt, from_envelope);
        let output = prefer_completed_settle_body(&merged_text, settle_body);
        if let Some(o) = output {
            if !o.trim().is_empty() {
                m.insert("output".to_string(), Value::String(o));
            }
        }
    }
    apply_terminal_failure_semantics(&mut merged, events);
    merged
}

/// Propagate terminal artifact metadata (`stage=failed/cancelled`, `error=true`)
/// onto the merged tool result so SA rails can route failed vs superseded MCP
/// cancel vs success. Mirrors Java
/// `A2aEventResultMerger.applyTerminalFailureSemantics`.
///
/// Scans events newest-first and stops at the first non-`display_style=status`
/// artifact metadata that is terminal — mid-flight "▶ 调用 …" status artifacts
/// are skipped so they cannot mask a later success or an earlier real failure.
fn apply_terminal_failure_semantics(merged: &mut Value, events: &[Value]) {
    for event in events.iter().rev() {
        let Some(metadata) = read_result_artifact_metadata(event) else {
            continue;
        };
        if metadata
            .get("display_style")
            .and_then(|v| v.as_str())
            .is_some_and(|s| s.trim().eq_ignore_ascii_case("status"))
        {
            continue;
        }
        let stage = metadata
            .get("stage")
            .and_then(|v| v.as_str())
            .map(str::trim);
        let failed = metadata.get("error").and_then(|v| v.as_bool()) == Some(true)
            || stage.is_some_and(|s| {
                s.eq_ignore_ascii_case(RemoteDelegationProgressPayload::STAGE_FAILED)
            });
        let cancelled = stage.is_some_and(|s| {
            s.eq_ignore_ascii_case(RemoteDelegationProgressPayload::STAGE_CANCELLED)
        });
        if !failed && !cancelled {
            continue;
        }
        let default_stage = if failed {
            RemoteDelegationProgressPayload::STAGE_FAILED
        } else {
            stage.unwrap_or(RemoteDelegationProgressPayload::STAGE_CANCELLED)
        };
        let meta = merge_terminal_meta(merged.get("_meta"), &metadata, default_stage);
        if let Some(m) = merged.as_object_mut() {
            if failed {
                m.insert("error".to_string(), Value::Bool(true));
            }
            m.insert("_meta".to_string(), meta);
        }
        return;
    }
}

/// Overlay `artifact_metadata` onto any existing `_meta` without clobbering
/// keys already present, then guarantee a `stage`. Mirrors Java
/// `mergeTerminalMeta` (`putIfAbsent` semantics, blank values skipped).
fn merge_terminal_meta(
    existing_meta: Option<&Value>,
    artifact_metadata: &serde_json::Map<String, Value>,
    default_stage: &str,
) -> Value {
    let mut meta = existing_meta
        .and_then(|v| v.as_object())
        .cloned()
        .unwrap_or_default();
    for (key, value) in artifact_metadata {
        if value.is_null() {
            continue;
        }
        let blank = value.as_str().is_some_and(|s| s.trim().is_empty());
        if blank || meta.contains_key(key) {
            continue;
        }
        meta.insert(key.clone(), value.clone());
    }
    let stage_missing = meta
        .get("stage")
        .and_then(|v| v.as_str())
        .is_none_or(|s| s.trim().is_empty());
    if stage_missing {
        meta.insert(
            "stage".to_string(),
            Value::String(default_stage.to_string()),
        );
    }
    Value::Object(meta)
}

/// Read `artifact_update.artifact.metadata` as an object, or `None` when the
/// event is not an artifact update or carries no metadata. Mirrors Java
/// `readResultArtifactMetadata`.
fn read_result_artifact_metadata(event: &Value) -> Option<serde_json::Map<String, Value>> {
    let metadata = event
        .get("artifact_update")?
        .get("artifact")?
        .get("metadata")?
        .as_object()?;
    if metadata.is_empty() {
        None
    } else {
        Some(metadata.clone())
    }
}

/// Merge a batch of raw A2A wire-map events into a single openjiuwen agent
/// result map. Rust port of Java `A2aEventResultMerger.merge`.
///
/// `events` is a JSON array of wire-maps: `{"task":..}` / `{"message":..}` /
/// `{"status_update":..}` / `{"artifact_update":..}` (the shape
/// `JniA2aClient.pollEvent` / Rust `client_event_to_map` produces).
///
/// Dispatch mirrors Java:
/// 1. artifact-aware: if any event has `artifact_update`, use
///    [`merge_streaming_artifact_events`];
/// 2. input-required-only: if no artifacts and an input-required status exists,
///    use [`merge_input_required_only`];
/// 3. generic: concat each event's transformed text; if non-blank, emit
///    `{output, result_type:"answer", ...latest}`;
/// 4. fallback: [`select_response_event`] → [`from_a2a_response`].
pub fn merge_raw_events(events: &[Value]) -> Value {
    let mut merged = merge_raw_events_inner(events);
    apply_gated_tool_call_metadata(&mut merged, events);
    // Mirror Java A2aEventResultMerger.merge's final `result.toMap()`: the
    // typed MergedA2aResult pass normalizes the merged map to the Java field
    // set (blank → omitted, strict bool error, map-only artifacts,
    // non-empty-only _meta, unknown keys dropped).
    let Value::Object(map) = merged else {
        return merged;
    };
    Value::Object(MergedA2aResult::from_map(&map).to_map())
}

fn merge_raw_events_inner(events: &[Value]) -> Value {
    if events.is_empty() {
        return from_a2a_response(&Value::Null);
    }
    let has_artifact_updates = events.iter().any(|e| e.get("artifact_update").is_some());
    if has_artifact_updates {
        return merge_streaming_artifact_events(events);
    }
    if let Some(input_required) = merge_input_required_only(events) {
        return input_required;
    }
    // generic text accumulation
    let mut text_builder = String::new();
    let mut latest: Option<Value> = None;
    for event in events {
        let partial = from_a2a_response(event);
        latest = Some(partial.clone());
        // appendExtractedText
        let env_obj = partial.as_object();
        let added = if let Some(o) = env_obj {
            if let Some(output) = o.get("output").and_then(|v| v.as_str()) {
                if !output.trim().is_empty() {
                    Some(output.to_string())
                } else {
                    None
                }
            } else if let Some(response) = o.get("response").and_then(|v| v.as_str()) {
                if !response.trim().is_empty() {
                    Some(response.to_string())
                } else {
                    None
                }
            } else {
                None
            }
        } else {
            None
        };
        if let Some(t) = added {
            if !text_builder.is_empty() {
                text_builder.push('\n');
            }
            text_builder.push_str(&t);
        } else if let Some(o) = env_obj {
            // appendArtifactText
            if let Some(arr) = o.get("artifacts").and_then(|v| v.as_array()) {
                for art in arr {
                    if let Some(t) =
                        extract_text_from_parts(art.get("parts").unwrap_or(&Value::Null))
                    {
                        text_builder.push_str(&t);
                    }
                }
            }
        }
    }
    let merged_text = text_builder.trim().to_string();
    if !merged_text.is_empty() {
        let mut merged = match &latest {
            Some(env) => env.clone(),
            None => serde_json::Map::new().into(),
        };
        if let Some(m) = merged.as_object_mut() {
            m.insert("output".to_string(), Value::String(merged_text));
            m.insert(
                "result_type".to_string(),
                Value::String("answer".to_string()),
            );
        }
        return merged;
    }
    match select_response_event(events) {
        Some(ev) => from_a2a_response(&ev),
        None => from_a2a_response(&Value::Null),
    }
}

// ===========================================================================
// Typed [`A2aEvent`] merge — mirrors Java `A2aEventResultMerger.merge` on the
// Rust client event enum (vs raw wire-map [`merge_raw_events`] below).
// ===========================================================================

/// Normalize an [`A2aEvent`] into the wire map Java consumes. Mirrors Java
/// `A2aClientSpecMapper.clientEventToMap`.
pub fn client_event_to_map(event: &A2aEvent) -> Value {
    match event {
        A2aEvent::Task { task } => serde_json::json!({ "task": task }),
        A2aEvent::Message { message } => serde_json::json!({ "message": message }),
        A2aEvent::StatusUpdate { event: ev } => {
            let mut su = serde_json::Map::new();
            insert_non_blank(&mut su, "task_id", ev.get("taskId"));
            insert_non_blank(&mut su, "context_id", ev.get("contextId"));
            if let Some(status) = ev.get("status") {
                su.insert("status".to_string(), status.clone());
            }
            let final_state = ev
                .get("status")
                .and_then(|s| s.get("state"))
                .and_then(|v| v.as_str())
                .map(is_terminal_state)
                .unwrap_or(false);
            su.insert("final".to_string(), Value::Bool(final_state));
            insert_non_empty_meta(&mut su, ev.get("metadata"));
            serde_json::json!({ "status_update": Value::Object(su) })
        }
        A2aEvent::ArtifactUpdate { event: ev } => {
            let mut au = serde_json::Map::new();
            insert_non_blank(&mut au, "task_id", ev.get("taskId"));
            insert_non_blank(&mut au, "context_id", ev.get("contextId"));
            if let Some(artifact) = ev.get("artifact") {
                if !artifact.is_null() {
                    au.insert("artifact".to_string(), artifact.clone());
                }
            }
            let last_chunk = ev
                .get("lastChunk")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            au.insert("final".to_string(), Value::Bool(last_chunk));
            insert_non_empty_meta(&mut au, ev.get("metadata"));
            serde_json::json!({ "artifact_update": Value::Object(au) })
        }
    }
}

fn insert_non_blank(map: &mut serde_json::Map<String, Value>, key: &str, value: Option<&Value>) {
    if let Some(v) = value {
        if let Some(s) = v.as_str() {
            if !s.trim().is_empty() {
                map.insert(key.to_string(), Value::String(s.to_string()));
            }
        }
    }
}

fn insert_non_empty_meta(map: &mut serde_json::Map<String, Value>, metadata: Option<&Value>) {
    if let Some(meta) = metadata {
        if !meta.is_null() && meta.as_object().map(|o| !o.is_empty()).unwrap_or(false) {
            map.insert("metadata".to_string(), meta.clone());
        }
    }
}

/// Merge a batch of streamed [`A2aEvent`]s into a structured result map.
pub fn merge_events(events: &[A2aEvent]) -> Value {
    let raw_events: Vec<Value> = events.iter().map(client_event_to_map).collect();
    let mut merged = merge_events_inner(events);
    apply_gated_tool_call_metadata(&mut merged, &raw_events);
    merged
}

fn merge_events_inner(events: &[A2aEvent]) -> Value {
    let mut task_id: Option<String> = None;
    let mut final_state: Option<String> = None;
    let mut output = String::new();
    let mut result_type: Option<String> = None;
    let mut event_kind: Option<String> = None;
    let mut metadata: Option<Value> = None;

    for ev in events {
        match ev {
            A2aEvent::Task { task } => {
                if let Some(id) = non_blank_str(task.get("id")) {
                    task_id = Some(id);
                }
                if let Some(state) = task
                    .get("status")
                    .and_then(|s| s.get("state"))
                    .and_then(|v| v.as_str())
                {
                    final_state = Some(state.to_string());
                    if is_terminal_state(state) {
                        if let Some(arts) = task.get("artifacts").and_then(|v| v.as_array()) {
                            for a in arts {
                                if let Some((aid, text)) = extract_artifact_text(a) {
                                    if !aid.ends_with("_chunk") && !is_display_status_noise(&text) {
                                        output = text;
                                        result_type = Some(aid);
                                    }
                                }
                            }
                        }
                    }
                }
                event_kind = Some("task".to_string());
            }
            A2aEvent::StatusUpdate { event: ev } => {
                if let Some(id) = non_blank_str(ev.get("taskId")) {
                    task_id = Some(id);
                }
                if let Some(state) = ev
                    .get("status")
                    .and_then(|s| s.get("state"))
                    .and_then(|v| v.as_str())
                {
                    final_state = Some(state.to_string());
                    if state == "TASK_STATE_INPUT_REQUIRED" {
                        if let Some(msg) = ev.get("status").and_then(|s| s.get("message")) {
                            if let Some(text) = extract_all_text(msg) {
                                if !text.trim().is_empty() {
                                    output = text;
                                }
                            }
                        }
                    }
                }
                if let Some(meta) = ev.get("metadata") {
                    if !meta.is_null() && meta.as_object().map(|o| !o.is_empty()).unwrap_or(false) {
                        metadata = Some(meta.clone());
                    }
                }
                event_kind = Some("status_update".to_string());
            }
            A2aEvent::ArtifactUpdate { event: ev } => {
                if let Some(id) = non_blank_str(ev.get("taskId")) {
                    task_id = Some(id);
                }
                if let Some(artifact) = ev.get("artifact") {
                    if let Some((aid, text)) = extract_artifact_text(artifact) {
                        if !aid.ends_with("_chunk") && !is_display_status_noise(&text) {
                            output.push_str(&text);
                            result_type = Some(aid);
                        }
                    }
                }
                if let Some(meta) = ev.get("metadata") {
                    if !meta.is_null() && meta.as_object().map(|o| !o.is_empty()).unwrap_or(false) {
                        metadata = Some(meta.clone());
                    }
                }
                event_kind = Some("artifact_update".to_string());
            }
            A2aEvent::Message { message } => {
                if let Some(text) = extract_all_text(message) {
                    if !text.trim().is_empty() {
                        output = text;
                    }
                }
                event_kind = Some("message".to_string());
            }
        }
    }

    let status = final_state
        .as_deref()
        .map(state_to_status)
        .unwrap_or_else(|| {
            if output.is_empty() {
                "unknown"
            } else {
                "completed"
            }
        });

    let mut result = serde_json::Map::new();
    if let Some(id) = task_id {
        result.insert("task_id".to_string(), Value::String(id));
    }
    result.insert("status".to_string(), Value::String(status.to_string()));
    if let Some(rt) = result_type {
        result.insert("result_type".to_string(), Value::String(rt));
    }
    if !output.is_empty() {
        result.insert("output".to_string(), Value::String(output));
    }
    if let Some(meta) = metadata {
        result.insert("metadata".to_string(), meta);
    }
    if let Some(kind) = event_kind {
        result.insert("event_kind".to_string(), Value::String(kind));
    }
    Value::Object(result)
}

fn non_blank_str(v: Option<&Value>) -> Option<String> {
    v.and_then(|x| x.as_str())
        .filter(|s| !s.trim().is_empty())
        .map(String::from)
}

fn extract_artifact_text(artifact: &Value) -> Option<(String, String)> {
    let aid = artifact
        .get("artifactId")
        .or_else(|| artifact.get("artifact_id"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let text = extract_all_text(artifact)?;
    Some((aid, text))
}

fn extract_all_text(obj: &Value) -> Option<String> {
    let parts = obj.get("parts").and_then(|v| v.as_array())?;
    let mut buf = String::new();
    for p in parts {
        if let Some(t) = p.get("text").and_then(|v| v.as_str()) {
            buf.push_str(t);
        }
    }
    if buf.is_empty() {
        None
    } else {
        Some(buf)
    }
}

#[cfg(test)]
mod typed_merge_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn client_event_to_map_task_and_message() {
        let task_ev = A2aEvent::Task {
            task: json!({"id": "t1", "status": {"state": "TASK_STATE_COMPLETED"}}),
        };
        assert_eq!(
            client_event_to_map(&task_ev),
            json!({"task": {"id": "t1", "status": {"state": "TASK_STATE_COMPLETED"}}})
        );
        let msg_ev = A2aEvent::Message {
            message: json!({"role": "agent", "parts": [{"type": "text", "text": "hi"}]}),
        };
        assert_eq!(
            client_event_to_map(&msg_ev),
            json!({"message": {"role": "agent", "parts": [{"type": "text", "text": "hi"}]}})
        );
    }

    #[test]
    fn client_event_to_map_status_update_input_required_not_final() {
        let ev = A2aEvent::StatusUpdate {
            event: json!({
                "taskId": "t1",
                "contextId": "c1",
                "status": {"state": "TASK_STATE_INPUT_REQUIRED", "message": {"parts": [{"type": "text", "text": "need input"}]}},
                "metadata": {"k": "v"}
            }),
        };
        let m = client_event_to_map(&ev);
        assert_eq!(m["status_update"]["task_id"].as_str(), Some("t1"));
        assert_eq!(m["status_update"]["context_id"].as_str(), Some("c1"));
        assert_eq!(
            m["status_update"]["status"]["state"].as_str(),
            Some("TASK_STATE_INPUT_REQUIRED")
        );
        assert_eq!(m["status_update"]["final"].as_bool(), Some(false));
        assert_eq!(m["status_update"]["metadata"]["k"].as_str(), Some("v"));
        assert!(m.get("task").is_none());
    }

    #[test]
    fn client_event_to_map_status_update_completed_is_final() {
        let ev = A2aEvent::StatusUpdate {
            event: json!({"taskId": "t1", "status": {"state": "TASK_STATE_COMPLETED"}}),
        };
        let m = client_event_to_map(&ev);
        assert_eq!(m["status_update"]["final"].as_bool(), Some(true));
        assert!(m["status_update"].get("metadata").is_none());
    }

    #[test]
    fn client_event_to_map_artifact_update() {
        let ev = A2aEvent::ArtifactUpdate {
            event: json!({
                "taskId": "t1",
                "contextId": "c1",
                "artifact": {"artifactId": "nav_result", "parts": [{"type": "text", "text": "final"}]},
                "lastChunk": true
            }),
        };
        let m = client_event_to_map(&ev);
        assert_eq!(m["artifact_update"]["task_id"].as_str(), Some("t1"));
        assert_eq!(
            m["artifact_update"]["artifact"]["artifactId"].as_str(),
            Some("nav_result")
        );
        assert_eq!(m["artifact_update"]["final"].as_bool(), Some(true));
        let ev2 = A2aEvent::ArtifactUpdate {
            event: json!({"taskId": "t2", "artifact": {"artifactId": "x"}}),
        };
        assert_eq!(
            client_event_to_map(&ev2)["artifact_update"]["final"].as_bool(),
            Some(false)
        );
    }

    fn artifact_update_with(task_id: &str, aid: &str, text: &str, last_chunk: bool) -> A2aEvent {
        A2aEvent::ArtifactUpdate {
            event: json!({
                "taskId": task_id,
                "artifact": {"artifactId": aid, "parts": [{"type": "text", "text": text}]},
                "lastChunk": last_chunk
            }),
        }
    }

    #[test]
    fn merge_completed_task_with_artifact() {
        let events = vec![
            artifact_update_with("t1", "nav_chunk", "partial", false),
            artifact_update_with("t1", "nav_result", "final answer", true),
            A2aEvent::Task {
                task: json!({
                    "id": "t1",
                    "status": {"state": "TASK_STATE_COMPLETED"},
                    "artifacts": [{"artifactId": "nav_result", "parts": [{"type": "text", "text": "final answer"}]}]
                }),
            },
        ];
        let m = merge_events(&events);
        assert_eq!(m["task_id"].as_str(), Some("t1"));
        assert_eq!(m["status"].as_str(), Some("completed"));
        assert_eq!(m["result_type"].as_str(), Some("nav_result"));
        assert_eq!(m["output"].as_str(), Some("final answer"));
        assert_eq!(m["event_kind"].as_str(), Some("task"));
    }

    #[test]
    fn merge_input_required_keeps_prompt_text() {
        let events = vec![A2aEvent::StatusUpdate {
            event: json!({
                "taskId": "t2",
                "status": {
                    "state": "TASK_STATE_INPUT_REQUIRED",
                    "message": {"parts": [{"type": "text", "text": "please provide credentials"}]}
                }
            }),
        }];
        let m = merge_events(&events);
        assert_eq!(m["status"].as_str(), Some("input_required"));
        assert_eq!(m["output"].as_str(), Some("please provide credentials"));
        assert_eq!(m["task_id"].as_str(), Some("t2"));
    }

    #[test]
    fn merge_artifact_accumulation_no_separator() {
        let events = vec![
            artifact_update_with("t3", "nav_result", "hello ", false),
            artifact_update_with("t3", "nav_result", "world", true),
        ];
        let m = merge_events(&events);
        assert_eq!(m["output"].as_str(), Some("hello world"));
        assert_eq!(m["result_type"].as_str(), Some("nav_result"));
    }

    #[test]
    fn merge_display_status_noise_filtered() {
        let events = vec![artifact_update_with("t4", "nav_result", "▶ 调用", true)];
        let m = merge_events(&events);
        assert!(m.get("output").is_none());
        let events2 = vec![artifact_update_with(
            "t4",
            "nav_result",
            "▶ 调用 nav tool",
            true,
        )];
        let m2 = merge_events(&events2);
        assert!(m2.get("output").is_none());
        let events3 = vec![artifact_update_with(
            "t4",
            "nav_result",
            "▶ 调用 nav tool\nreal answer",
            true,
        )];
        let m3 = merge_events(&events3);
        assert!(m3["output"].as_str().unwrap_or("").contains("real answer"));
    }

    #[test]
    fn merge_chunk_artifacts_filtered() {
        let events = vec![
            artifact_update_with("t5", "nav_chunk", "token", false),
            artifact_update_with("t5", "nav_chunk", "more", false),
        ];
        let m = merge_events(&events);
        assert!(m.get("output").is_none());
        assert!(m.get("result_type").is_none());
    }

    #[test]
    fn merge_message_fallback() {
        let events = vec![A2aEvent::Message {
            message: json!({"role": "agent", "parts": [{"type": "text", "text": "standalone reply"}]}),
        }];
        let m = merge_events(&events);
        assert_eq!(m["output"].as_str(), Some("standalone reply"));
        assert_eq!(m["status"].as_str(), Some("completed"));
        assert_eq!(m["event_kind"].as_str(), Some("message"));
    }

    #[test]
    fn display_status_noise_filters_call_markers() {
        assert!(is_display_status_noise("▶ 调用 search_poi\n"));
        assert!(is_display_status_noise("▶ 调用 search_poi"));
        assert!(!is_display_status_noise(
            "▶ 调用 search_poi\n已为您找到结果。"
        ));
        assert!(is_display_status_noise(""));
    }
}
