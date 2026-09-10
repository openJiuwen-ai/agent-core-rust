//! A2A event merger — mirrors Java `A2aEventResultMerger`.
//!
//! Pipeline: [`a2a_merge_route_hints::build`] → [`a2a_merge_event_walk::scan`]
//! → `build*` (with [`a2a_merge_tool_gate::apply`] on the IR branch) →
//! [`MergedA2aResult::to_map`]. Empty event batches merge into an empty map;
//! `remote_base_url` etc. are back-filled by callers.

use serde_json::{Map, Value};

use crate::duplexagent::schema::remote_delegation_progress_payload::RemoteDelegationProgressPayload;
use crate::duplexagent::schema::result_type_keys::ResultTypeKeys;
use crate::extension::a2a::client::a2a_client_spec_mapper::extract_task_id_from_map;
use crate::extension::a2a::client::merge::a2a_merge_event_walk::{
    extract_envelope_text, is_status_display_metadata, scan as walk_scan, EventWalk,
};
use crate::extension::a2a::client::merge::a2a_merge_route_hints as hints;
use crate::extension::a2a::client::merge::a2a_merge_tool_gate;
use crate::extension::a2a::client::merge::merged_a2a_result::MergedA2aResult;
use crate::extension::a2a::common::a2a_map_utils::first_non_blank;
use crate::extension::a2a::A2aEvent;

// Keep `event_merger::from_a2a_response` visible to transformer tests.
pub use crate::extension::a2a::common::a2a_transformer::from_a2a_response;
// Test-only surface: transformer raw-merge tests glob `event_merger::*` for
// this helper (the merger itself uses the walk module's copy directly).
#[cfg(test)]
pub(crate) use super::a2a_merge_event_walk::is_working_delegation_artifact_update;

/// Java `A2aEventResultMerger.merge(events)` — the unique entry: build route
/// hints, scan the events into a walk, assemble the result on the
/// IR → COMPLETE → FAILED → CANCELED → in-progress routing order, then
/// normalize through [`MergedA2aResult::to_map`].
///
/// `events` is a JSON array of wire-maps: `{"task":..}` / `{"message":..}` /
/// `{"status_update":..}` / `{"artifact_update":..}` (the shape
/// [`client_event_to_map`] / the JNI client's poll events produce).
pub fn merge_raw_events(events: &[Value]) -> Value {
    if events.is_empty() {
        return Value::Object(Map::new());
    }
    let route_hints = hints::build(events);
    let walk = walk_scan(events);
    let result = if route_hints.has_input_required() {
        build_input_required(events, &walk)
    } else if route_hints.has_completed() {
        build_completed(events, &walk)
    } else if route_hints.has_failed() {
        build_unsuccessful(events, &walk, RemoteDelegationProgressPayload::STAGE_FAILED, true)
    } else if route_hints.has_canceled() {
        build_unsuccessful(events, &walk, RemoteDelegationProgressPayload::STAGE_CANCELLED, false)
    } else {
        build_in_progress(events, &walk)
    };
    Value::Object(result.to_map())
}

// --- build (route order: IR → COMPLETE → in-progress) ---

/// Java `buildInputRequired`: fixed status/result_type; output prefers the
/// IR `status.message`, falling back to the mid-flight artifact text. Fills
/// `task_id` from the raw events and lifts tool-call gate info onto `_meta`.
fn build_input_required(events: &[Value], walk: &EventWalk) -> MergedA2aResult {
    let mut merged = merged_from_envelope(walk.latest_envelope.as_ref());
    merged.status = Some("input-required".to_string());
    merged.result_type = Some(ResultTypeKeys::INPUT_REQUIRED.to_string());
    let output = first_non_blank(&[
        walk.input_required_status
            .as_ref()
            .and_then(|s| hints::extract_status_message_text(Some(s))),
        walk.artifact_text(),
    ]);
    if let Some(o) = output {
        merged.output = Some(o);
    }
    fill_task_id_if_absent(&mut merged, events);
    a2a_merge_tool_gate::apply(&mut merged, events, walk.input_required_status.as_ref());
    merged
}

/// Java `buildCompleted`: status=completed / result_type=answer; a business
/// failure marker on the terminal artifact metadata rewrites the status to
/// `failed` ([`apply_failure`]). Output priority: `status.message` →
/// envelope artifact text → mid-flight artifact text.
fn build_completed(events: &[Value], walk: &EventWalk) -> MergedA2aResult {
    let mut merged = merged_from_envelope(walk.latest_envelope.as_ref());
    merged.status = Some("completed".to_string());
    merged.result_type = Some(ResultTypeKeys::ANSWER.to_string());
    let output = first_non_blank(&[
        walk.completed_message_text.clone(),
        walk.latest_envelope.as_ref().and_then(extract_envelope_text),
        walk.artifact_text(),
    ]);
    if let Some(o) = output {
        merged.output = Some(o);
    }
    fill_task_id_if_absent(&mut merged, events);
    apply_failure(&mut merged, events);
    merged
}

/// Java `buildInProgress`: neither IR nor COMPLETE — the assembled
/// artifact / envelope text becomes the output, still typed as a plain
/// `answer` so the host shows it as an ordinary reply.
fn build_in_progress(events: &[Value], walk: &EventWalk) -> MergedA2aResult {
    let mut merged = merged_from_envelope(walk.latest_envelope.as_ref());
    merged.result_type = Some(ResultTypeKeys::ANSWER.to_string());
    let output = first_non_blank(&[
        walk.artifact_text(),
        walk.latest_envelope.as_ref().and_then(extract_envelope_text),
    ]);
    if let Some(o) = output {
        merged.output = Some(o);
    }
    fill_task_id_if_absent(&mut merged, events);
    merged
}

/// Java `buildUnsuccessful(events, walk, stage, failed)`: FAILED / CANCELED
/// route — `result_type=error`, `error=true` on the failed route, and the
/// terminal stage guaranteed on `_meta` (after the artifact-metadata scan).
fn build_unsuccessful(
    events: &[Value],
    walk: &EventWalk,
    stage: &str,
    failed: bool,
) -> MergedA2aResult {
    let mut merged = merged_from_envelope(walk.latest_envelope.as_ref());
    merged.result_type = Some(ResultTypeKeys::ERROR.to_string());
    if failed {
        merged.error = Some(true);
    }
    let output = first_non_blank(&[
        walk.completed_message_text.clone(),
        walk.latest_envelope.as_ref().and_then(extract_envelope_text),
        walk.artifact_text(),
    ]);
    if let Some(o) = output {
        merged.output = Some(o);
    }
    fill_task_id_if_absent(&mut merged, events);
    apply_failure(&mut merged, events);
    if stage_or_none(&merged.meta).is_none() {
        merged.meta = merge_terminal_meta(merged.meta.clone(), &Map::new(), stage);
    }
    merged
}

/// `MergedA2aResult.fromMap(latestEnvelope)` — null/absent envelope yields
/// the field defaults (Java `fromMap(null)` is safe).
fn merged_from_envelope(envelope: Option<&Value>) -> MergedA2aResult {
    match envelope {
        Some(Value::Object(map)) => MergedA2aResult::from_map(map),
        _ => MergedA2aResult::from_map(&Map::new()),
    }
}

/// Java `fillTaskIdIfAbsent`: when the envelope carried no `task_id`, scan the
/// raw events for the first parseable task id (`A2aClientTaskSupport.extractTaskId`).
fn fill_task_id_if_absent(merged: &mut MergedA2aResult, events: &[Value]) {
    if merged.task_id.is_some() {
        return;
    }
    for event in events {
        if let Some(id) = extract_task_id_from_map(event) {
            merged.task_id = Some(id);
            return;
        }
    }
}

// --- complete: failure / cancel ---

/// Java `applyFailure(merged, events)`: newest-first scan of the terminal
/// artifact metadata (both streamed `artifact_update` frames and the final
/// `task` snapshot artifacts — deferred settle often writes a cancel into
/// TaskStore only), writing the failure/cancel stage onto `error` + `_meta`.
/// Failed metadata rewrites `status=failed`; progress frames
/// (`display_style=status`) are skipped so mid-flight progress cannot be
/// mistaken for a terminal failure.
fn apply_failure(merged: &mut MergedA2aResult, events: &[Value]) {
    for event in events.iter().rev() {
        for metadata in terminal_artifact_metadata_newest_first(event) {
            if metadata.is_empty() || is_status_display_metadata(&metadata) {
                continue;
            }
            let stage = stage_or_none(&metadata);
            let failed = metadata
                .get("error")
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
                || stage.as_deref().is_some_and(|s| {
                    s.eq_ignore_ascii_case(RemoteDelegationProgressPayload::STAGE_FAILED)
                });
            let cancelled = stage.as_deref().is_some_and(|s| {
                s.eq_ignore_ascii_case(RemoteDelegationProgressPayload::STAGE_CANCELLED)
            });
            if !failed && !cancelled {
                continue;
            }
            if failed {
                merged.error = Some(true);
                merged.status = Some("failed".to_string());
            }
            let default_stage = if failed {
                RemoteDelegationProgressPayload::STAGE_FAILED
            } else {
                stage.as_deref().unwrap_or(RemoteDelegationProgressPayload::STAGE_CANCELLED)
            };
            merged.meta = merge_terminal_meta(merged.meta.clone(), &metadata, default_stage);
            return;
        }
    }
}

/// Newest-first metadata list of one event: the streamed `artifact_update`
/// metadata first, then each `task` snapshot artifact's metadata (reverse
/// artifact order). Mirrors Java `terminalArtifactMetadataNewestFirst`.
fn terminal_artifact_metadata_newest_first(
    event: &Value,
) -> Vec<Map<String, Value>> {
    let mut out = Vec::new();
    if let Some(metadata) = artifact_update_metadata(event) {
        out.push(metadata);
    }
    let Some(task) = event.get("task").and_then(|v| v.as_object()) else {
        return out;
    };
    let Some(artifacts) = task.get("artifacts").and_then(|v| v.as_array()) else {
        return out;
    };
    if artifacts.is_empty() {
        return out;
    }
    for artifact in artifacts.iter().rev() {
        let Some(artifact_map) = artifact.as_object() else {
            continue;
        };
        let metadata = artifact_map
            .get("metadata")
            .and_then(|v| v.as_object())
            .cloned()
            .unwrap_or_default();
        if !metadata.is_empty() {
            out.push(metadata);
        }
    }
    out
}

/// Java `artifactUpdateMetadata(event)`: a copy of the
/// `artifact_update → artifact.metadata` map; non-artifact frames or frames
/// without metadata yield `None`.
fn artifact_update_metadata(event: &Value) -> Option<Map<String, Value>> {
    let update = event
        .get("artifact_update")
        .and_then(|v| v.as_object())?;
    if update.is_empty() {
        return None;
    }
    let metadata = update
        .get("artifact")
        .and_then(|v| v.as_object())
        .and_then(|a| a.get("metadata"))
        .and_then(|v| v.as_object())?;
    if metadata.is_empty() {
        None
    } else {
        Some(metadata.clone())
    }
}

/// Java `mergeTerminalMeta(existingMeta, artifactMetadata, defaultStage)`:
/// overlay the artifact metadata onto `_meta` without clobbering existing
/// keys (`putIfAbsent`, blank/null values skipped), then guarantee a
/// non-blank `stage`.
fn merge_terminal_meta(
    existing_meta: Map<String, Value>,
    artifact_metadata: &Map<String, Value>,
    default_stage: &str,
) -> Map<String, Value> {
    let mut meta = existing_meta;
    for (key, value) in artifact_metadata {
        if value.is_null() {
            continue;
        }
        let blank = stringified(value).trim().is_empty();
        if blank || meta.contains_key(key) {
            continue;
        }
        meta.insert(key.clone(), value.clone());
    }
    if stage_or_none(&meta).is_none() {
        meta.insert(
            "stage".to_string(),
            Value::String(default_stage.to_string()),
        );
    }
    meta
}

/// Java `stringOrDefault(meta.get("stage"), null)`: the stringified stage, or
/// `None` when absent / null / blank. The value is NOT trimmed (Java's
/// `stringOrDefault` returns the raw string — `applyFailure` then compares it
/// with `equalsIgnoreCase`, so a padded stage does not match).
fn stage_or_none(meta: &Map<String, Value>) -> Option<String> {
    let value = meta.get("stage")?;
    if value.is_null() {
        return None;
    }
    let text = stringified(value);
    if text.trim().is_empty() {
        None
    } else {
        Some(text)
    }
}

/// Java `String.valueOf(value)` for the blank/equality checks.
fn stringified(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

// ===========================================================================
// Typed [`A2aEvent`] merge — mirrors Java `A2aClientSpecMapper.clientEventToMap`
// feeding `A2aEventResultMerger.merge`.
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
                .map(hints::is_terminal_state_value)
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

/// Merge a batch of streamed [`A2aEvent`]s into a structured result map:
/// convert each event to its wire map (as Java's client-side mapper does) and
/// run the canonical raw-merge pipeline.
pub fn merge_events(events: &[A2aEvent]) -> Value {
    let raw_events: Vec<Value> = events.iter().map(client_event_to_map).collect();
    merge_raw_events(&raw_events)
}

#[cfg(test)]
mod typed_merge_tests {
    use super::*;
    use crate::extension::a2a::A2aEvent;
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
        // Kebab / unrecognized wire states also count as terminal for the
        // final flag (full classify).
        let failed = A2aEvent::StatusUpdate {
            event: json!({"taskId": "t1", "status": {"state": "failed"}}),
        };
        assert_eq!(
            client_event_to_map(&failed)["status_update"]["final"].as_bool(),
            Some(true)
        );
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

    // ---- typed merge_events now runs the canonical raw pipeline ----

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
        assert_eq!(m["result_type"].as_str(), Some("answer"));
        assert_eq!(m["output"].as_str(), Some("final answer"));
        // Pipeline fields (typed result map) round-trip artifacts/metadata.
        assert_eq!(m["artifacts"].as_array().map(|a| a.len()), Some(1));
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
        assert_eq!(m["status"].as_str(), Some("input-required"));
        assert_eq!(m["result_type"].as_str(), Some("input_required"));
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
        assert_eq!(m["result_type"].as_str(), Some("answer"));
        assert_eq!(m["status"].as_str(), Some("working"));
    }

    #[test]
    fn merge_empty_events_returns_empty_map() {
        let m = merge_events(&[]);
        assert!(m.as_object().is_some_and(|o| o.is_empty()));
        let m = merge_raw_events(&[]);
        assert!(m.as_object().is_some_and(|o| o.is_empty()));
    }

    #[test]
    fn merge_message_fallback_stays_in_progress_answer() {
        // Message-only frames are non-routing: no terminal status, so the
        // merge falls back to the in-progress route; envelope-less results
        // carry no status key, but the message text is NOT picked up (java
        // reads status.message / artifact parts only).
        let events = vec![A2aEvent::Message {
            message: json!({"role": "agent", "parts": [{"type": "text", "text": "standalone reply"}]}),
        }];
        let m = merge_events(&events);
        assert_eq!(m["result_type"].as_str(), Some("answer"));
        assert!(m.get("output").is_none());
        assert!(m.get("status").is_none());
    }

    #[test]
    fn merge_artifact_status_noise_never_routes_terminal() {
        // A status_display artifact is not terminal; the result stays on the
        // in-progress route with the artifact text as output.
        let events = vec![A2aEvent::ArtifactUpdate {
            event: json!({
                "taskId": "t4",
                "artifact": {
                    "artifactId": "progress",
                    "metadata": {"display_style": "status"},
                    "parts": [{"type": "text", "text": "▶ 调用 nav tool"}]
                },
                "lastChunk": true
            }),
        }];
        let m = merge_events(&events);
        assert!(m.get("output").is_none());
        let m2 = merge_events(&[
            A2aEvent::ArtifactUpdate {
                event: json!({
                    "taskId": "t4",
                    "artifact": {
                        "artifactId": "progress",
                        "parts": [{"type": "text", "text": "real answer"}]
                    },
                    "lastChunk": true
                }),
            },
        ]);
        assert_eq!(m2["output"].as_str(), Some("real answer"));
    }
}

/// Raw wire-map pipeline tests — the four confirmed parity gaps (see the
/// parity task doc T1) each get a pinned case here.
#[cfg(test)]
mod raw_pipeline_tests {
    use super::*;
    use serde_json::json;

    fn task_event(id: &str, state: &str) -> serde_json::Value {
        json!({ "task": { "id": id, "status": { "state": state } } })
    }

    fn status_event(id: &str, state: &str, message: Option<&str>) -> serde_json::Value {
        let mut status = serde_json::Map::new();
        status.insert("state".to_string(), json!(state));
        if let Some(msg) = message {
            status.insert("message".to_string(), json!(msg));
        }
        json!({ "status_update": { "task_id": id, "status": status } })
    }

    /// Gap ①: pure status-level FAILED / CANCELED routes to the unsuccessful
    /// builder — `result_type=error` (+`error=true`) and `_meta.stage`.
    #[test]
    fn failed_protocol_state_routes_to_unsuccessful() {
        let m = merge_raw_events(&[status_event("t1", "TASK_STATE_FAILED", Some("boom"))]);
        assert_eq!(m["status"].as_str(), Some("failed"));
        assert_eq!(m["result_type"].as_str(), Some("error"));
        assert_eq!(m["error"].as_bool(), Some(true));
        assert_eq!(m["_meta"]["stage"].as_str(), Some("failed"));
        assert_eq!(m["output"].as_str(), Some("boom"));
        assert_eq!(m["task_id"].as_str(), Some("t1"));

        // rejected collapses into failed; kebab states classify too.
        let m = merge_raw_events(&[task_event("t2", "TASK_STATE_REJECTED")]);
        assert_eq!(m["result_type"].as_str(), Some("error"));
        assert_eq!(m["error"].as_bool(), Some(true));
        assert_eq!(m["_meta"]["stage"].as_str(), Some("failed"));
        let m = merge_raw_events(&[status_event("t3", "UNRECOGNIZED", None)]);
        assert_eq!(m["result_type"].as_str(), Some("error"));
        assert!(m.get("output").is_none());
    }

    #[test]
    fn canceled_protocol_state_routes_without_error_flag() {
        let m = merge_raw_events(&[status_event("t1", "TASK_STATE_CANCELED", Some("gone"))]);
        assert_eq!(m["status"].as_str(), Some("canceled"));
        assert_eq!(m["result_type"].as_str(), Some("error"));
        assert!(m.get("error").is_none(), "cancel must not set error=true");
        assert_eq!(m["_meta"]["stage"].as_str(), Some("cancelled"));
        let m = merge_raw_events(&[task_event("t2", "canceled")]);
        assert_eq!(m["_meta"]["stage"].as_str(), Some("cancelled"));
    }

    /// Gap ②+③: applyFailure scans the final task-snapshot artifacts
    /// (deferred settle writes only to TaskStore) and rewrites status=failed.
    #[test]
    fn task_snapshot_artifact_metadata_drives_failed_rewrite() {
        let events = vec![json!({
            "task": {
                "id": "t1",
                "status": { "state": "TASK_STATE_COMPLETED" },
                "artifacts": [
                    { "artifactId": "a1", "parts": [{ "text": "ok" }] },
                    {
                        "artifactId": "a2",
                        "metadata": { "error": true, "stage": "failed" },
                        "parts": [{ "text": "bad" }]
                    }
                ]
            }
        })];
        let m = merge_raw_events(&events);
        // Java buildCompleted keeps result_type=answer; applyFailure rewrites
        // status=failed + error=true and folds the artifact metadata into _meta.
        assert_eq!(m["status"].as_str(), Some("failed"));
        assert_eq!(m["result_type"].as_str(), Some("answer"));
        assert_eq!(m["error"].as_bool(), Some(true));
        assert_eq!(m["_meta"]["stage"].as_str(), Some("failed"));
        assert_eq!(m["_meta"]["error"], json!(true));
        // Output: envelope artifact text concat (a1 then a2) — java appends
        // each artifact's parts text.
        assert_eq!(m["output"].as_str(), Some("okbad"));
    }

    #[test]
    fn cancelled_metadata_in_task_snapshot_without_error_flag() {
        let events = vec![json!({
            "task": {
                "id": "t1",
                "status": { "state": "TASK_STATE_COMPLETED" },
                "artifacts": [{
                    "artifactId": "a1",
                    "metadata": { "stage": "cancelled" },
                    "parts": [{ "text": "cancelled by user" }]
                }]
            }
        })];
        let m = merge_raw_events(&events);
        assert_eq!(m["status"].as_str(), Some("completed"));
        assert!(m.get("error").is_none(), "cancel without error flag keeps error absent");
        assert_eq!(m["_meta"]["stage"].as_str(), Some("cancelled"));
        assert_eq!(m["output"].as_str(), Some("cancelled by user"));
    }

    /// Gap ②: the artifact_update metadata source still wins when both
    /// sources carry terminal markers (artifact_update scanned first).
    #[test]
    fn streamed_artifact_update_metadata_is_scanned_first() {
        let events = vec![json!({
            "artifact_update": {
                "task_id": "t1",
                "artifact": {
                    "artifactId": "r",
                    "metadata": { "stage": "cancelled" }
                }
            },
            "task": {
                "id": "t1",
                "status": { "state": "TASK_STATE_COMPLETED" },
                "artifacts": [{
                    "artifactId": "r",
                    "metadata": { "error": true, "stage": "failed" }
                }]
            }
        })];
        let m = merge_raw_events(&events);
        // artifact_update metadata comes first in newest-first order.
        assert_eq!(m["_meta"]["stage"].as_str(), Some("cancelled"));
        assert!(m.get("error").is_none());
    }

    /// Gap ④: empty events merge into an empty map (no completed shell).
    #[test]
    fn empty_events_return_empty_map() {
        let m = merge_raw_events(&[]);
        assert_eq!(m, json!({}));
    }

    #[test]
    fn progress_display_artifacts_do_not_mark_terminal_failure() {
        let events = vec![
            json!({
                "artifact_update": {
                    "task_id": "t1",
                    "artifact": {
                        "artifactId": "progress",
                        "metadata": { "display_style": "status", "stage": "failed" },
                        "parts": [{ "text": "▶ 尝试中" }]
                    }
                }
            }),
            task_event("t1", "TASK_STATE_COMPLETED"),
        ];
        let m = merge_raw_events(&events);
        assert_eq!(m["status"].as_str(), Some("completed"));
        assert!(m.get("error").is_none(), "progress frame must not fail the result");
    }

    #[test]
    fn completed_status_with_artifact_metadata_failed_beats_status() {
        // Task completed + artifact_update carries a terminal failed marker:
        // buildCompleted applies failure semantics (this mirrors the real
        // streaming settle the host sees).
        let events = vec![
            json!({
                "artifact_update": {
                    "task_id": "t1",
                    "artifact": {
                        "artifactId": "r",
                        "metadata": { "error": true, "stage": "failed" }
                    }
                }
            }),
            task_event("t1", "TASK_STATE_COMPLETED"),
        ];
        let m = merge_raw_events(&events);
        assert_eq!(m["status"].as_str(), Some("failed"));
        assert_eq!(m["error"].as_bool(), Some(true));
    }

    #[test]
    fn input_required_route_wins_over_failed_marker() {
        // Route order is IR → COMPLETE → FAILED: an input-required status
        // anywhere keeps the IR branch (mirror java).
        let events = vec![
            status_event("t1", "input-required", Some("need choice")),
            status_event("t1", "TASK_STATE_FAILED", None),
        ];
        let m = merge_raw_events(&events);
        assert_eq!(m["status"].as_str(), Some("input-required"));
        assert_eq!(m["result_type"].as_str(), Some("input_required"));
        assert_eq!(m["output"].as_str(), Some("need choice"));
        assert!(m.get("error").is_none());
    }

    #[test]
    fn in_progress_keeps_envelope_status_when_no_terminal_state() {
        let events = vec![json!({
            "task": {
                "id": "t1",
                "status": { "state": "working" },
                "artifacts": [{ "artifactId": "a", "parts": [{ "text": "mid" }] }]
            }
        })];
        let m = merge_raw_events(&events);
        assert_eq!(m["result_type"].as_str(), Some("answer"));
        assert_eq!(m["output"].as_str(), Some("mid"));
        assert_eq!(m["status"].as_str(), Some("working"));
        assert_eq!(m["task_id"].as_str(), Some("t1"));
    }
}
