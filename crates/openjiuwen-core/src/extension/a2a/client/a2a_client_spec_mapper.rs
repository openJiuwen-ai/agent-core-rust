//! Client event / message mapping — mirrors Java `A2aClientSpecMapper` +
//! `A2aClientTaskSupport` terminal / task-id helpers.

use std::collections::HashMap;

use a2a::{Message, Part, Role};
use serde_json::Value;

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::extension::a2a::common::a2a_task_state::{is_input_required_state, is_terminal_state};
use crate::extension::a2a::A2aEvent;

/// Is this Task map (LF SDK `Task` serialized) in a terminal state?
pub fn is_terminal_task(task: &Value) -> bool {
    task.get("status")
        .and_then(|s| s.get("state"))
        .and_then(|v| v.as_str())
        .map(is_terminal_state)
        .unwrap_or(false)
}

/// Is this task in a state that releases the client wait?
pub fn is_releasable_task(task: &Value) -> bool {
    task_state(task).is_some_and(|state| is_terminal_state(state) || is_input_required_state(state))
}

/// Is this event an explicit `TASK_STATE_INPUT_REQUIRED` client event?
pub fn is_input_required_client_event(event: &A2aEvent) -> bool {
    match event {
        A2aEvent::Task { task } => is_input_required_task(task),
        A2aEvent::StatusUpdate { event } => is_input_required_status(event),
        A2aEvent::ArtifactUpdate { .. } | A2aEvent::Message { .. } => false,
    }
}

/// Is this event terminal or input-required from the caller's perspective?
pub fn is_releasable_client_event(event: &A2aEvent) -> bool {
    is_terminal_client_event(event) || is_input_required_client_event(event)
}

fn task_state(task: &Value) -> Option<&str> {
    task.get("status")?.get("state")?.as_str()
}

fn is_input_required_task(task: &Value) -> bool {
    task_state(task).is_some_and(is_input_required_state)
}

fn is_input_required_status(status_update: &Value) -> bool {
    status_update
        .get("status")
        .and_then(|status| status.get("state"))
        .and_then(Value::as_str)
        .is_some_and(is_input_required_state)
}

/// Is this A2A client event terminal?
pub fn is_terminal_client_event(event: &A2aEvent) -> bool {
    match event {
        A2aEvent::Task { task } => is_terminal_task(task),
        A2aEvent::StatusUpdate { event: ev } => ev
            .get("status")
            .and_then(|s| s.get("state"))
            .and_then(|v| v.as_str())
            .map(is_terminal_state)
            .unwrap_or(false),
        A2aEvent::ArtifactUpdate { .. } | A2aEvent::Message { .. } => false,
    }
}

/// Extract the task id from an A2A client event.
pub fn extract_task_id(event: &A2aEvent) -> Option<String> {
    match event {
        A2aEvent::Task { task } => task
            .get("id")
            .or_else(|| task.get("task_id"))
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
            .map(String::from),
        A2aEvent::StatusUpdate { event: ev } => ev
            .get("taskId")
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
            .map(String::from),
        A2aEvent::ArtifactUpdate { event: ev } => ev
            .get("taskId")
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
            .map(String::from),
        A2aEvent::Message { .. } => None,
    }
}

/// Extract the task id from a normalized event map (output of [`crate::extension::a2a::event_merger::client_event_to_map`]).
pub fn extract_task_id_from_map(mapped: &Value) -> Option<String> {
    // Java `stringField`: any non-null value stringifies (`String.valueOf`),
    // a blank result is skipped, the RAW text is returned.
    let pick = |v: &Value, key: &str| -> Option<String> {
        let value = v.get(key)?;
        if value.is_null() {
            return None;
        }
        let text = match value {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        if text.trim().is_empty() {
            None
        } else {
            Some(text)
        }
    };
    if let Some(task) = mapped.get("task") {
        if let Some(id) = pick(task, "id").or_else(|| pick(task, "task_id")) {
            return Some(id);
        }
    }
    if let Some(su) = mapped.get("status_update") {
        if let Some(id) = pick(su, "task_id") {
            return Some(id);
        }
    }
    if let Some(au) = mapped.get("artifact_update") {
        if let Some(id) = pick(au, "task_id") {
            return Some(id);
        }
    }
    None
}

/// Describe the kind of an A2A client event (for timing logs).
pub fn describe_event_kind(event: &A2aEvent) -> &'static str {
    match event {
        A2aEvent::Task { .. } => "task",
        A2aEvent::StatusUpdate { .. } => "status_update",
        A2aEvent::ArtifactUpdate { .. } => "artifact_update",
        A2aEvent::Message { .. } => "message",
    }
}

/// Describe the kind of a normalized event map.
pub fn describe_mapped_event_kind(mapped: &Value) -> String {
    if !mapped.is_object() || mapped.as_object().map(|o| o.is_empty()).unwrap_or(true) {
        return "empty".to_string();
    }
    if mapped.get("status_update").is_some() {
        return "status_update".to_string();
    }
    if mapped.get("artifact_update").is_some() {
        return "artifact_update".to_string();
    }
    if mapped.get("artifact").is_some() {
        return "artifact".to_string();
    }
    if mapped.get("task").is_some() {
        return "task".to_string();
    }
    if mapped.get("message").is_some() {
        return "message".to_string();
    }
    mapped
        .as_object()
        .and_then(|o| o.keys().next())
        .cloned()
        .unwrap_or_else(|| "empty".to_string())
}

/// Build an LF SDK [`Message`] from a host-side message map.
pub fn to_message(message_map: &Value) -> Result<Message, BaseError> {
    let obj = message_map
        .as_object()
        .ok_or_else(|| build_error(StatusCode::ParamError, "a2a message must be a JSON object"))?;
    let role = obj
        .get("role")
        .and_then(|v| v.as_str())
        .map(|r| match r.to_uppercase().as_str() {
            "ROLE_AGENT" | "AGENT" => Role::Agent,
            _ => Role::User,
        })
        .unwrap_or(Role::User);
    let parts: Vec<Part> = obj
        .get("parts")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|p| p.get("text").and_then(|v| v.as_str()).map(Part::text))
                .collect()
        })
        .unwrap_or_default();
    let mut message = Message::new(role, parts);
    if let Some(mid) = obj.get("message_id").and_then(|v| v.as_str()) {
        message.message_id = mid.to_string();
    }
    if let Some(cid) = obj.get("context_id").and_then(|v| v.as_str()) {
        message.context_id = Some(cid.to_string());
    }
    if let Some(tid) = obj.get("task_id").and_then(|v| v.as_str()) {
        message.task_id = Some(tid.to_string());
    }
    if let Some(meta) = obj.get("metadata").and_then(|v| v.as_object()) {
        if !meta.is_empty() {
            let metadata: HashMap<String, Value> =
                meta.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
            message.metadata = Some(metadata);
        }
    }
    Ok(message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn task_event(state: &str) -> A2aEvent {
        A2aEvent::Task {
            task: json!({
                "id": "t1",
                "contextId": "c1",
                "status": {"state": state}
            }),
        }
    }

    fn status_update_event(state: &str) -> A2aEvent {
        A2aEvent::StatusUpdate {
            event: json!({
                "taskId": "t1",
                "contextId": "c1",
                "status": {"state": state}
            }),
        }
    }

    fn artifact_update_event(task_id: &str, last_chunk: bool) -> A2aEvent {
        A2aEvent::ArtifactUpdate {
            event: json!({
                "taskId": task_id,
                "contextId": "c1",
                "artifact": {"artifactId": "a1", "parts": [{"type": "text", "text": "x"}]},
                "lastChunk": last_chunk
            }),
        }
    }

    #[test]
    fn is_terminal_task_matches_lf_sdk_screaming_snake() {
        assert!(is_terminal_task(
            &json!({"status": {"state": "TASK_STATE_COMPLETED"}})
        ));
        assert!(is_terminal_task(
            &json!({"status": {"state": "TASK_STATE_FAILED"}})
        ));
        assert!(is_terminal_task(
            &json!({"status": {"state": "TASK_STATE_CANCELED"}})
        ));
        assert!(is_terminal_task(
            &json!({"status": {"state": "TASK_STATE_REJECTED"}})
        ));
        assert!(!is_terminal_task(
            &json!({"status": {"state": "TASK_STATE_WORKING"}})
        ));
        assert!(!is_terminal_task(
            &json!({"status": {"state": "TASK_STATE_INPUT_REQUIRED"}})
        ));
        assert!(!is_terminal_task(
            &json!({"status": {"state": "completed"}})
        ));
        assert!(!is_terminal_task(&json!({})));
    }

    #[test]
    fn is_terminal_client_event_per_variant() {
        assert!(is_terminal_client_event(&task_event(
            "TASK_STATE_COMPLETED"
        )));
        assert!(!is_terminal_client_event(&task_event("TASK_STATE_WORKING")));
        assert!(is_terminal_client_event(&status_update_event(
            "TASK_STATE_FAILED"
        )));
        assert!(!is_terminal_client_event(&status_update_event(
            "TASK_STATE_INPUT_REQUIRED"
        )));
        assert!(!is_terminal_client_event(&artifact_update_event(
            "t1", true
        )));
        assert!(!is_terminal_client_event(&artifact_update_event(
            "t1", false
        )));
        assert!(!is_terminal_client_event(&A2aEvent::Message {
            message: json!({})
        }));
    }

    #[test]
    fn input_required_and_releasable_checks_are_exact() {
        assert!(is_releasable_task(
            &json!({"status": {"state": "TASK_STATE_COMPLETED"}})
        ));
        assert!(is_releasable_task(
            &json!({"status": {"state": "TASK_STATE_INPUT_REQUIRED"}})
        ));
        assert!(!is_releasable_task(
            &json!({"status": {"state": "TASK_STATE_INPUT_PROCESSING"}})
        ));

        assert!(is_input_required_client_event(&status_update_event(
            "TASK_STATE_INPUT_REQUIRED"
        )));
        assert!(!is_input_required_client_event(&status_update_event(
            "TASK_STATE_INPUT_PROCESSING"
        )));
        assert!(!is_releasable_client_event(&artifact_update_event(
            "t1", true
        )));
    }

    #[test]
    fn extract_task_id_per_variant() {
        assert_eq!(
            extract_task_id(&task_event("TASK_STATE_WORKING")).as_deref(),
            Some("t1")
        );
        assert_eq!(
            extract_task_id(&status_update_event("TASK_STATE_WORKING")).as_deref(),
            Some("t1")
        );
        assert_eq!(
            extract_task_id(&artifact_update_event("t9", true)).as_deref(),
            Some("t9")
        );
        assert_eq!(
            extract_task_id(&A2aEvent::Message { message: json!({}) }),
            None
        );
    }

    #[test]
    fn extract_task_id_from_map_multi_path() {
        assert_eq!(
            extract_task_id_from_map(&json!({"task": {"id": "t1"}})).as_deref(),
            Some("t1")
        );
        assert_eq!(
            extract_task_id_from_map(&json!({"task": {"task_id": "t2"}})).as_deref(),
            Some("t2")
        );
        assert_eq!(
            extract_task_id_from_map(&json!({"status_update": {"task_id": "t3"}})).as_deref(),
            Some("t3")
        );
        assert_eq!(
            extract_task_id_from_map(&json!({"artifact_update": {"task_id": "t4"}})).as_deref(),
            Some("t4")
        );
        assert_eq!(
            extract_task_id_from_map(&json!({"task": {"id": "  "}})),
            None
        );
        assert_eq!(extract_task_id_from_map(&json!({})), None);
        // Java `stringField` stringifies non-string values (`String.valueOf`).
        assert_eq!(
            extract_task_id_from_map(&json!({"task": {"id": 123}})).as_deref(),
            Some("123")
        );
        assert_eq!(
            extract_task_id_from_map(&json!({"task": {"id": null}})),
            None
        );
    }

    #[test]
    fn describe_event_and_mapped_kind() {
        assert_eq!(
            describe_event_kind(&task_event("TASK_STATE_WORKING")),
            "task"
        );
        assert_eq!(
            describe_event_kind(&status_update_event("TASK_STATE_WORKING")),
            "status_update"
        );
        assert_eq!(
            describe_event_kind(&artifact_update_event("t1", false)),
            "artifact_update"
        );
        assert_eq!(
            describe_event_kind(&A2aEvent::Message { message: json!({}) }),
            "message"
        );
        assert_eq!(describe_mapped_event_kind(&json!({"task": {}})), "task");
        assert_eq!(
            describe_mapped_event_kind(&json!({"task": {}, "status_update": {}})),
            "status_update"
        );
        assert_eq!(
            describe_mapped_event_kind(&json!({"status_update": {}})),
            "status_update"
        );
        assert_eq!(
            describe_mapped_event_kind(&json!({"artifact_update": {}})),
            "artifact_update"
        );
        assert_eq!(
            describe_mapped_event_kind(&json!({"message": {}})),
            "message"
        );
        assert_eq!(describe_mapped_event_kind(&json!({})), "empty");
        assert_eq!(describe_mapped_event_kind(&json!({"weird": {}})), "weird");
    }

    #[test]
    fn to_message_parses_role_parts_and_ids() {
        let m = to_message(&json!({
            "role": "agent",
            "parts": [{"text": "hello"}, {"kind": "data", "data": "x"}, {"text": "world"}],
            "message_id": "m1",
            "context_id": "c1",
            "task_id": "t1",
            "metadata": {"src": "test"}
        }))
        .unwrap();
        assert!(matches!(m.role, Role::Agent));
        assert_eq!(m.message_id.as_str(), "m1");
        assert_eq!(m.context_id.as_deref(), Some("c1"));
        assert_eq!(m.task_id.as_deref(), Some("t1"));
        assert_eq!(m.parts.len(), 2);
        assert_eq!(
            m.metadata
                .as_ref()
                .and_then(|md| md.get("src"))
                .and_then(|v| v.as_str()),
            Some("test")
        );
    }

    #[test]
    fn to_message_defaults_user_role_and_drops_empty_meta() {
        let m = to_message(&json!({"parts": [{"text": "x"}]})).unwrap();
        assert!(matches!(m.role, Role::User));
        assert!(m.metadata.is_none());
    }
}
