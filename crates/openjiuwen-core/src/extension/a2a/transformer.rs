//! Dict ↔ A2A message conversion — aligned with Python `A2ATransformer`.
//!
//! The host layer (jiuwen_sa / jiuwen_sa_java) speaks in flat dicts:
//! `{ "query": "<text>", "conversation_id": "<id>" }`. The A2A wire protocol
//! speaks in `Message { role: User, parts: [Part::text(...)], context_id }`
//! wrapped in a `SendMessageRequest`. This module bridges the two, mirroring
//! `openjiuwen.extensions.a2a.a2a_transformer.A2ATransformer`.
//!
//! ## The `_chunk` convention
//! nav/pc A2A servers stream intermediate token chunks as artifacts whose
//! `artifact_id` ends in `_chunk` (e.g. `"nav_chunk"`), and emit a terminal
//! artifact with id `"nav_result"` / `"pc_result"` / `"error"`.
//! [`collect_final_text`] filters out the `_chunk` artifacts and returns the
//! terminal text — exactly matching `A2ASSECallTool.invoke`'s `last_text`.

use std::collections::HashMap;

use a2a::{Message, Part, Role, SendMessageRequest};
use serde_json::Value;

use crate::common::exception::{BaseError, StatusCode, build_error};
use crate::extension::a2a::A2aEvent;

/// Build an A2A [`SendMessageRequest`] from host-side inputs.
///
/// Reads `query` (required) and `conversation_id` (falls back to `sessionId`),
/// produces a `Message(role=User, parts=[Part::text(query)], context_id=...)`
/// wrapped in a `SendMessageRequest`. Extra keys are carried as message
/// metadata (mirrors Python `A2ATransformer.to_a2a_request`).
pub fn build_send_message_request(inputs: &Value) -> Result<SendMessageRequest, BaseError> {
    let obj = inputs.as_object().ok_or_else(|| {
        build_error(
            StatusCode::ParamError,
            "a2a request inputs must be a JSON object",
        )
    })?;

    let query = obj
        .get("query")
        .and_then(|v| v.as_str())
        .ok_or_else(|| build_error(StatusCode::ParamError, "a2a request missing 'query'"))?;

    let conversation_id = obj
        .get("conversation_id")
        .or_else(|| obj.get("sessionId"))
        .and_then(|v| v.as_str());

    // Message::new generates a fresh message_id (uuid) — matches Python's
    // uuid4().hex.
    let mut message = Message::new(Role::User, vec![Part::text(query)]);
    if let Some(cid) = conversation_id {
        message.context_id = Some(cid.to_string());
    }

    // Carry through any extra metadata keys (mirrors Python A2ATransformer).
    let mut metadata: HashMap<String, Value> = HashMap::new();
    for (k, v) in obj.iter() {
        if k == "query" || k == "sessionId" || k == "conversation_id" {
            continue;
        }
        if !v.is_null() {
            metadata.insert(k.clone(), v.clone());
        }
    }
    if !metadata.is_empty() {
        message.metadata = Some(metadata);
    }

    Ok(SendMessageRequest {
        message,
        configuration: None,
        metadata: None,
        tenant: None,
    })
}

/// Collect the final answer text from a batch of streamed events, filtering
/// out intermediate `*_chunk` artifacts. Mirrors `A2ASSECallTool.invoke`:
/// iterate all events, keep the last non-`_chunk` artifact text as `last_text`,
/// stop at a terminal Task state (COMPLETED/FAILED/CANCELED).
///
/// On terminal, re-scan artifacts for a final text (the Python code does this
/// to catch the terminal artifact that arrives alongside the final status).
pub fn collect_final_text(events: &[A2aEvent]) -> String {
    let mut last_text = String::new();

    for ev in events {
        match ev {
            A2aEvent::ArtifactUpdate { event } => {
                if let Some(artifact) = event.get("artifact") {
                    let aid = artifact
                        .get("artifactId")
                        .or_else(|| artifact.get("artifact_id"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    // Skip intermediate token chunks.
                    if aid.ends_with("_chunk") {
                        continue;
                    }
                    if let Some(text) = first_text_part(artifact) {
                        last_text = text;
                    }
                }
            }
            A2aEvent::Task { task } => {
                // Terminal task: re-scan its artifacts for a final non-chunk text.
                if let Some(state) = task
                    .get("status")
                    .and_then(|s| s.get("state"))
                    .and_then(|v| v.as_str())
                {
                    if is_terminal_state(state) {
                        if let Some(arts) = task.get("artifacts").and_then(|v| v.as_array()) {
                            for a in arts {
                                let aid = a
                                    .get("artifactId")
                                    .or_else(|| a.get("artifact_id"))
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("");
                                if aid.ends_with("_chunk") {
                                    continue;
                                }
                                if let Some(text) = first_text_part(a) {
                                    last_text = text;
                                }
                            }
                        }
                    }
                }
            }
            A2aEvent::Message { message } => {
                // A standalone message (non-task response) — take its text.
                if let Some(text) = first_text_part(message) {
                    last_text = text;
                }
            }
            A2aEvent::StatusUpdate { .. } => {}
        }
    }

    last_text
}

/// Extract the first `text` part's text from a message/artifact object.
fn first_text_part(obj: &Value) -> Option<String> {
    let parts = obj.get("parts").and_then(|v| v.as_array())?;
    for p in parts {
        // v1 spec: {"kind": "text", "text": "..."}; legacy: {"text": "..."}.
        if let Some(t) = p.get("text").and_then(|v| v.as_str()) {
            return Some(t.to_string());
        }
    }
    None
}

/// Is this A2A TaskState a terminal state? (mirrors Python `_TERMINAL_STATES`).
fn is_terminal_state(state: &str) -> bool {
    matches!(
        state,
        "completed" | "failed" | "canceled" | "cancelled"
            | "rejected" | "auth_required" | "input_required"
    )
    // Note: A2A v1 spec uses lowercase enum names (TASK_STATE_COMPLETED → "completed"
    // in JSON). The Python server's v0.3 compat layer emits these. nav/pc terminal
    // states are COMPLETED/FAILED/CANCELED; input_required is also terminal-ish
    // (client should stop streaming and surface the prompt).
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn build_request_user_text_message() {
        let inputs = json!({ "query": "hello", "conversation_id": "ctx-1" });
        let req = build_send_message_request(&inputs).unwrap();
        assert_eq!(req.message.role, Role::User);
        assert_eq!(req.message.context_id.as_deref(), Some("ctx-1"));
        assert_eq!(req.message.parts.len(), 1);
        assert_eq!(req.message.parts[0].as_text(), Some("hello"));
        assert!(!req.message.message_id.is_empty());
    }

    #[test]
    fn build_request_falls_back_to_sessionid() {
        let inputs = json!({ "query": "hi", "sessionId": "s-1" });
        let req = build_send_message_request(&inputs).unwrap();
        assert_eq!(req.message.context_id.as_deref(), Some("s-1"));
    }

    #[test]
    fn build_request_missing_query_errors() {
        let inputs = json!({ "conversation_id": "ctx-1" });
        assert!(build_send_message_request(&inputs).is_err());
    }

    #[test]
    fn collect_final_text_filters_chunks_and_keeps_result() {
        let events = vec![
            artifact_update("nav_chunk", "partial "),
            artifact_update("nav_chunk", "token"),
            artifact_update("nav_result", "final answer"),
        ];
        assert_eq!(collect_final_text(&events), "final answer");
    }

    #[test]
    fn collect_final_text_terminal_task_rescans_artifacts() {
        let events = vec![
            artifact_update("nav_chunk", "partial"),
            A2aEvent::Task {
                task: json!({
                    "status": { "state": "completed" },
                    "artifacts": [
                        { "artifactId": "nav_chunk", "parts": [{"text": "x"}] },
                        { "artifactId": "nav_result", "parts": [{"text": "the answer"}] }
                    ]
                }),
            },
        ];
        assert_eq!(collect_final_text(&events), "the answer");
    }

    #[test]
    fn collect_final_text_message_response() {
        let events = vec![A2aEvent::Message {
            message: json!({ "parts": [ { "kind": "text", "text": "direct reply" } ] }),
        }];
        assert_eq!(collect_final_text(&events), "direct reply");
    }

    /// SPIKE (D4): confirm LF SDK serialization shapes vs Java's expected
    /// normalized map, and confirm the `is_terminal_state` lowercase-match bug.
    /// Prints actual JSON with --nocapture so field alignment is visible.
    #[test]
    fn spike_lf_sdk_field_alignment() {
        use a2a::{
            Artifact, StreamResponse, Task, TaskArtifactUpdateEvent, TaskState, TaskStatus,
            TaskStatusUpdateEvent,
        };

        // 1. TaskState serializes to SCREAMING_SNAKE_CASE (types.rs:108-122).
        let completed = serde_json::to_value(TaskState::Completed).unwrap();
        assert_eq!(completed, json!("TASK_STATE_COMPLETED"));
        // LF SDK is_terminal() = Completed|Failed|Canceled|Rejected (NOT InputRequired).
        assert!(TaskState::Completed.is_terminal());
        assert!(!TaskState::InputRequired.is_terminal());

        // 2. CONFIRMED BUG: is_terminal_state matches lowercase, LF SDK emits
        //    SCREAMING_SNAKE, so the terminal-rescan branch in collect_final_text
        //    (line 112) never fires for a real LF Task. Existing tests use
        //    lowercase "completed" - a false positive (input that won't occur).
        assert!(!is_terminal_state("TASK_STATE_COMPLETED")); // BUG: should be true
        assert!(is_terminal_state("completed")); // false-positive test input

        // 3. StreamResponse::StatusUpdate -> {"statusUpdate": {taskId, contextId, status}}
        let su = StreamResponse::StatusUpdate(TaskStatusUpdateEvent {
            task_id: "t1".into(),
            context_id: "c1".into(),
            status: TaskStatus {
                state: TaskState::Working,
                message: None,
                timestamp: None,
            },
            metadata: None,
        });
        let suv = serde_json::to_value(&su).unwrap();
        eprintln!("[spike] StreamResponse::StatusUpdate = {suv}");
        assert_eq!(suv["statusUpdate"]["taskId"], "t1");
        assert_eq!(suv["statusUpdate"]["contextId"], "c1");
        assert_eq!(suv["statusUpdate"]["status"]["state"], "TASK_STATE_WORKING");
        // Java A2aClientSpecMapper.clientEventToMap expects
        //   {status_update:{task_id,context_id,status,final}}
        // -> MISMATCH: statusUpdate vs status_update, taskId vs task_id, no `final`.

        // 4. A2aEvent::StatusUpdate (openjiuwen wrapper, tag="kind", field="event")
        let ev = A2aEvent::StatusUpdate {
            event: serde_json::to_value(&TaskStatusUpdateEvent {
                task_id: "t1".into(),
                context_id: "c1".into(),
                status: TaskStatus {
                    state: TaskState::Completed,
                    message: None,
                    timestamp: None,
                },
                metadata: None,
            })
            .unwrap(),
        };
        let evj = serde_json::to_value(&ev).unwrap();
        eprintln!("[spike] A2aEvent::StatusUpdate = {evj}");
        assert_eq!(evj["kind"], "StatusUpdate");
        assert_eq!(evj["event"]["taskId"], "t1");
        assert_eq!(evj["event"]["status"]["state"], "TASK_STATE_COMPLETED");

        // 5. Task serialization (print to confirm field names: id? taskId? contextId?)
        let task = Task {
            id: "t1".into(),
            context_id: "c1".into(),
            status: TaskStatus {
                state: TaskState::Completed,
                message: None,
                timestamp: None,
            },
            artifacts: None,
            history: None,
            metadata: None,
        };
        let tv = serde_json::to_value(&task).unwrap();
        eprintln!("[spike] Task = {tv}");
        // Java A2aClientTaskSupport.extractTaskId reads task.id / task.task_id.

        // 6. ArtifactUpdate -> {"artifactUpdate": {taskId, contextId, artifact, lastChunk?}}
        let au = StreamResponse::ArtifactUpdate(TaskArtifactUpdateEvent {
            task_id: "t1".into(),
            context_id: "c1".into(),
            artifact: Artifact {
                artifact_id: "nav_result".into(),
                name: None,
                description: None,
                parts: vec![Part::text("final answer")],
                metadata: None,
                extensions: None,
            },
            append: None,
            last_chunk: Some(true),
            metadata: None,
        });
        let auv = serde_json::to_value(&au).unwrap();
        eprintln!("[spike] StreamResponse::ArtifactUpdate = {auv}");
        assert_eq!(auv["artifactUpdate"]["taskId"], "t1");
        assert_eq!(auv["artifactUpdate"]["lastChunk"], true);
        assert_eq!(auv["artifactUpdate"]["artifact"]["artifactId"], "nav_result");
    }

    fn artifact_update(id: &str, text: &str) -> A2aEvent {
        A2aEvent::ArtifactUpdate {
            event: json!({
                "artifact": {
                    "artifactId": id,
                    "parts": [ { "kind": "text", "text": text } ]
                }
            }),
        }
    }
}
