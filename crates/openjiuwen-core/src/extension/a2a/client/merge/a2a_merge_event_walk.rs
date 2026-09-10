//! Event walk — mirrors Java `A2aMergeEventWalk`.
//!
//! Scans raw A2A events chronologically and accumulates the material the
//! merger builds from (authoritative envelope, last INPUT_REQUIRED status,
//! terminal completion text, displayable mid-flight artifact text). It never
//! decides which terminal branch to take — that is
//! [`crate::extension::a2a::client::merge::a2a_merge_route_hints`]'s job.

use serde_json::Value;

use crate::duplexagent::schema::deferred_a2a_handoff_settle::is_delegation_progress_type;
use crate::duplexagent::schema::remote_delegation_progress_payload::RemoteDelegationProgressPayload;
use crate::extension::a2a::client::merge::a2a_merge_route_hints as hints;
use crate::extension::a2a::client::merge::a2a_merge_tool_gate::is_gated_artifact;
use crate::extension::a2a::common::a2a_map_utils::extract_text_from_parts;
use crate::extension::a2a::common::a2a_transformer::from_a2a_response;

/// Accumulated scan state — mirrors the Java `A2aMergeEventWalk` fields.
#[derive(Default)]
pub(crate) struct EventWalk {
    /// Authoritative base envelope (a `from_a2a_response` result — Java
    /// `latestEnvelope`).
    pub(crate) latest_envelope: Option<Value>,
    /// The last INPUT_REQUIRED status seen (Java `inputRequiredStatus`).
    pub(crate) input_required_status: Option<Value>,
    /// `status.message` text from terminal frames (Java
    /// `completedMessageText`); last terminal frame wins.
    pub(crate) completed_message_text: Option<String>,
    /// Accumulated displayable mid-flight artifact text (Java
    /// `artifactTextBuffer`).
    artifact_text_buffer: String,
}

impl EventWalk {
    /// Java `artifactText()`: trimmed accumulated artifact text, `None` when
    /// blank so it can sit in a first-non-blank priority chain.
    pub(crate) fn artifact_text(&self) -> Option<String> {
        let text = self.artifact_text_buffer.trim();
        if text.is_empty() {
            None
        } else {
            Some(text.to_string())
        }
    }
}

/// Java `scan(events)`: chronological pass over the frames. Same-frame frames
/// are processed in order — artifact first, then status, then task — so a
/// frame carrying both an `artifact_update` and a `status_update`/`task`
/// contributes both (Java has no `continue` between the branches).
pub(crate) fn scan(events: &[Value]) -> EventWalk {
    let mut walk = EventWalk::default();
    for event in events {
        if event.is_null() || !event.is_object() {
            continue;
        }
        // --- artifact_update branch ---
        if event.get("artifact_update").is_some() {
            let partial = from_a2a_response(event);
            walk.latest_envelope = Some(partial.clone());
            // WORKING delegation-progress artifacts never join the body text
            // (progress noise must not override the final status.message).
            if !is_working_delegation_artifact_update(event) {
                if let Some(partial_obj) = partial.as_object() {
                    append_artifact_text(&mut walk.artifact_text_buffer, partial_obj);
                }
            }
        }
        // --- status_update branch ---
        if let Some(update) = event.get("status_update").filter(|v| v.is_object()) {
            let status = hints::extract_status_from_update(update);
            if hints::is_input_required_status(status) {
                walk.input_required_status = status.cloned();
            }
            let terminal = hints::is_terminal_status(status)
                || update
                    .get("final")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
            if terminal {
                walk.latest_envelope = Some(from_a2a_response(event));
                if let Some(text) = hints::extract_status_message_text(status) {
                    walk.completed_message_text = Some(text);
                }
            }
        }
        // --- task branch ---
        if event.get("task").is_some() {
            let from_task = from_a2a_response(event);
            // A task frame only replaces the envelope when nothing else
            // provided one yet, or when it carries its own artifact text.
            if walk.latest_envelope.is_none() || extract_envelope_text(&from_task).is_some() {
                walk.latest_envelope = Some(from_task);
            }
            let status = hints::extract_task_status(event.get("task").unwrap());
            if hints::is_input_required_status(status) {
                walk.input_required_status = status.cloned();
            }
            if hints::is_terminal_status(status) {
                if let Some(text) = hints::extract_status_message_text(status) {
                    walk.completed_message_text = Some(text);
                }
            }
        }
    }
    walk
}

/// Java `extractEnvelopeText(envelope)`: readable body of a transformer
/// envelope — the `artifacts.parts` text (after
/// [`append_artifact_text`]'s filtering). Used as the COMPLETE / in-progress
/// fallback when `status.message` is missing, and to decide whether a task
/// frame may override `latestEnvelope`.
pub(crate) fn extract_envelope_text(envelope: &Value) -> Option<String> {
    let obj = match envelope.as_object() {
        Some(o) if !o.is_empty() => o,
        _ => return None,
    };
    let mut artifacts = String::new();
    append_artifact_text(&mut artifacts, obj);
    // Java trims, then nulls out blank (`text.isBlank() ? null : text`).
    let text = artifacts.trim();
    if text.is_empty() {
        None
    } else {
        Some(text.to_string())
    }
}

/// Java `appendArtifactText(builder, partial)`: append each artifact's `parts`
/// text to the builder. Progress frames (`display_style=status`) are skipped
/// unless they carry tool-call gate metadata; gated park bodies are kept.
fn append_artifact_text(builder: &mut String, partial: &serde_json::Map<String, Value>) {
    let Some(artifacts) = partial.get("artifacts").and_then(|v| v.as_array()) else {
        return;
    };
    for artifact in artifacts {
        let Some(artifact_map) = artifact.as_object() else {
            continue;
        };
        let Some(text) = extract_text_from_parts(
            artifact_map
                .get("parts")
                .unwrap_or(&Value::Null),
        ) else {
            continue;
        };
        if text.trim().is_empty() {
            continue;
        }
        let metadata = artifact_map
            .get("metadata")
            .and_then(|v| v.as_object())
            .cloned()
            .unwrap_or_default();
        if is_status_display_metadata(&metadata) && !is_gated_artifact(artifact_map) {
            continue;
        }
        builder.push_str(&text);
    }
}

/// Java `A2aMergeEventWalk.isStatusDisplayMetadata(metadata)`:
/// `display_style=status` (stringified + trimmed, case-insensitive).
pub(crate) fn is_status_display_metadata(metadata: &serde_json::Map<String, Value>) -> bool {
    let Some(style) = metadata.get("display_style") else {
        return false;
    };
    if style.is_null() {
        return false;
    }
    let style = match style {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    style.trim().eq_ignore_ascii_case("status")
}

/// Java `isWorkingDelegationArtifactUpdate(event)`: the artifact_update frame
/// is a delegation WORKING progress artifact (metadata `result_type` is the
/// delegation-progress type + `stage=working`) — such frames never join the
/// host output.
pub(crate) fn is_working_delegation_artifact_update(event: &Value) -> bool {
    let Some(update) = event.get("artifact_update").and_then(|v| v.as_object()) else {
        return false;
    };
    let Some(artifact) = update.get("artifact").and_then(|v| v.as_object()) else {
        return false;
    };
    let Some(metadata) = artifact.get("metadata").and_then(|v| v.as_object()) else {
        return false;
    };
    // Java `STAGE_WORKING.equalsIgnoreCase(String.valueOf(stage))` — raw
    // comparison, no trim (only the null check applies).
    let stage = metadata
        .get("stage")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let result_type = metadata.get("result_type");
    is_delegation_progress_type(result_type)
        && RemoteDelegationProgressPayload::STAGE_WORKING.eq_ignore_ascii_case(stage)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn task_event(id: &str, state: &str, artifacts: serde_json::Value) -> serde_json::Value {
        json!({ "task": { "id": id, "status": { "state": state }, "artifacts": artifacts } })
    }

    fn status_event(task_id: &str, state: &str, message: Option<&str>, final_flag: Option<bool>) -> serde_json::Value {
        let mut su = serde_json::Map::new();
        if !task_id.is_empty() {
            su.insert("task_id".to_string(), json!(task_id));
        }
        let mut status = serde_json::Map::new();
        status.insert("state".to_string(), json!(state));
        if let Some(msg) = message {
            status.insert("message".to_string(), json!(msg));
        }
        su.insert("status".to_string(), json!(status));
        if let Some(f) = final_flag {
            su.insert("final".to_string(), json!(f));
        }
        json!({ "status_update": su })
    }

    fn artifact_event(task_id: &str, artifact: serde_json::Value) -> serde_json::Value {
        json!({ "artifact_update": { "task_id": task_id, "artifact": artifact } })
    }

    fn art(aid: &str, text: &str) -> serde_json::Value {
        json!({ "artifactId": aid, "parts": [{ "type": "text", "text": text }] })
    }

    #[test]
    fn artifact_frames_accumulate_text_and_set_envelope() {
        let events = vec![
            artifact_event("t1", art("chunk", "partial")),
            artifact_event("t1", art("result", "final answer")),
        ];
        let walk = scan(&events);
        assert_eq!(walk.artifact_text().as_deref(), Some("partialfinal answer"));
        let envelope = walk.latest_envelope.unwrap();
        assert_eq!(envelope.get("task_id").and_then(|v| v.as_str()), Some("t1"));
    }

    #[test]
    fn working_delegation_artifact_skipped_from_text() {
        let artifact = json!({
            "artifactId": "progress",
            "metadata": { "result_type": "delegation_progress", "stage": "working" },
            "parts": [{ "type": "text", "text": "▶ 后台处理中" }]
        });
        let events = vec![artifact_event("t1", artifact)];
        let walk = scan(&events);
        assert!(walk.artifact_text().is_none());
        assert!(is_working_delegation_artifact_update(&events[0]));
    }

    #[test]
    fn status_display_artifacts_skipped_unless_gated() {
        let progress = json!({
            "artifactId": "progress",
            "metadata": { "display_style": "status" },
            "parts": [{ "type": "text", "text": "▶ 调用工具" }]
        });
        let gated = json!({
            "artifactId": "park",
            "metadata": { "display_style": "status", "gate_kind": "tool_call_gated" },
            "parts": [{ "type": "text", "text": "请选择" }]
        });
        let events = vec![
            artifact_event("t1", progress.clone()),
            artifact_event("t1", gated.clone()),
        ];
        let walk = scan(&events);
        // Status display noise dropped; the gated park body survives.
        assert_eq!(walk.artifact_text().as_deref(), Some("请选择"));
        // Display-status metadata detection stands alone.
        let meta = progress["metadata"].as_object().unwrap();
        assert!(is_status_display_metadata(meta));
        let plain = serde_json::Map::new();
        assert!(!is_status_display_metadata(&plain));
    }

    #[test]
    fn input_required_status_last_wins_and_kept_without_frames() {
        let events = vec![
            status_event("t1", "TASK_STATE_INPUT_REQUIRED", Some("first prompt"), None),
            status_event("t1", "input-required", Some("second prompt"), None),
        ];
        let walk = scan(&events);
        let ir = walk.input_required_status.unwrap();
        assert_eq!(
            ir.get("message").and_then(|v| v.as_str()),
            Some("second prompt")
        );
        // Non-terminal IR frames never touch the envelope or the completed
        // text (those belong to terminal / final frames only).
        assert!(walk.latest_envelope.is_none());
        assert!(walk.completed_message_text.is_none());
    }

    #[test]
    fn terminal_status_update_sets_envelope_and_text() {
        let events = vec![status_event(
            "t1",
            "TASK_STATE_COMPLETED",
            Some("all done"),
            None,
        )];
        let walk = scan(&events);
        assert_eq!(walk.completed_message_text.as_deref(), Some("all done"));
        let envelope = walk.latest_envelope.unwrap();
        assert_eq!(envelope.get("task_id").and_then(|v| v.as_str()), Some("t1"));
    }

    #[test]
    fn final_flag_frame_counts_as_terminal() {
        // final==true with a non-terminal state text still seeds the
        // completed text (java: isTerminalStatus || final == true).
        let events = vec![status_event(
            "t1",
            "working",
            Some("last words"),
            Some(true),
        )];
        let walk = scan(&events);
        assert_eq!(walk.completed_message_text.as_deref(), Some("last words"));
        assert!(walk.latest_envelope.is_some());
    }

    #[test]
    fn task_frame_envelope_rules() {
        // No envelope yet -> task frame wins even without artifact text.
        let events = vec![task_event("t1", "TASK_STATE_COMPLETED", json!([]))];
        let walk = scan(&events);
        assert_eq!(walk.completed_message_text, None);
        assert!(walk.latest_envelope.is_some());
        // Envelope exists (from an artifact) + task frame has no text -> keep
        // the artifact envelope (java: latestEnvelope == null ||
        // extractEnvelopeText(fromTask) != null).
        let events = vec![
            artifact_event("t1", art("chunk", "mid flight")),
            task_event("t1", "TASK_STATE_COMPLETED", json!([])),
        ];
        let walk = scan(&events);
        let envelope = walk.latest_envelope.unwrap();
        assert_eq!(
            envelope
                .get("artifacts")
                .and_then(|v| v.as_array())
                .map(|a| a.len()),
            Some(1)
        );
        // ... but a task frame WITH its own artifact text wins over the
        // artifact envelope.
        let events = vec![
            artifact_event("t1", art("chunk", "mid flight")),
            task_event("t1", "TASK_STATE_COMPLETED", json!([art("settle", "settle text")])),
        ];
        let walk = scan(&events);
        assert_eq!(walk.completed_message_text, None);
        let envelope = walk.latest_envelope.unwrap();
        let arts = envelope.get("artifacts").and_then(|v| v.as_array()).unwrap();
        assert_eq!(arts[0]["parts"][0]["text"].as_str(), Some("settle text"));
    }

    #[test]
    fn same_frame_artifact_and_status_both_processed() {
        // Java processes the artifact branch first, then the status branch,
        // on the same frame (no continue) — the terminal status re-seeds the
        // envelope and its message beats the accumulated artifact text.
        let event = json!({
            "artifact_update": { "task_id": "t1", "artifact": art("a", "▶ 过程") },
            "status_update": {
                "task_id": "t1",
                "status": { "state": "completed", "message": "final" },
                "final": true
            }
        });
        let walk = scan(&[event]);
        assert_eq!(walk.artifact_text().as_deref(), Some("▶ 过程"));
        assert_eq!(walk.completed_message_text.as_deref(), Some("final"));
        let envelope = walk.latest_envelope.unwrap();
        assert!(envelope.get("task_id").is_some());
    }

    #[test]
    fn multiple_terminal_texts_last_wins() {
        let events = vec![
            status_event("t1", "completed", Some("first"), None),
            status_event("t1", "completed", Some("second"), None),
        ];
        let walk = scan(&events);
        assert_eq!(walk.completed_message_text.as_deref(), Some("second"));
    }

    #[test]
    fn envelope_text_reads_artifacts_only() {
        let envelope = json!({
            "status": "completed",
            "artifacts": [art("a", "body text")]
        });
        assert_eq!(extract_envelope_text(&envelope).as_deref(), Some("body text"));
        let empty = json!({ "status": "working" });
        assert!(extract_envelope_text(&empty).is_none());
        assert!(extract_envelope_text(&Value::Null).is_none());
    }
}
