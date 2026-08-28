//! Route / status hint helpers — mirrors Java `A2aMergeRouteHints`.

use serde_json::Value;

use crate::extension::a2a::common::a2a_map_utils::{
    extract_text_from_parts, first_non_blank, string_or_none,
};

/// Is `state` a completed state? Mirrors Java `isCompletedStatus`.
pub(crate) fn is_completed_state(state: &str) -> bool {
    let normalized = state.to_lowercase().replace('_', "-");
    normalized.contains("completed") || normalized == "complete"
}

/// Extract the status map from a `status_update` event value. Mirrors Java
/// `extractStatusFromUpdate` (returns the inner `status` object).
pub(crate) fn extract_status_from_update(status_update: &Value) -> Option<&Value> {
    status_update
        .as_object()?
        .get("status")
        .filter(|v| v.is_object())
}

/// Extract the status map from a `task` event value. Mirrors Java
/// `extractTaskStatus`.
pub(crate) fn extract_task_status(task: &Value) -> Option<&Value> {
    task.as_object()?.get("status").filter(|v| v.is_object())
}

/// Extract the message text from a status map's `message` field. Mirrors Java
/// `extractStatusMessageText`.
pub(crate) fn extract_status_message_text(status: &Value) -> Option<String> {
    let status_obj = status.as_object()?;
    match status_obj.get("message") {
        Some(Value::String(s)) => {
            if s.trim().is_empty() {
                None
            } else {
                Some(s.trim().to_string())
            }
        }
        Some(Value::Object(msg_map)) => {
            let parts = msg_map.get("parts").unwrap_or(&Value::Null);
            if let Some(t) = extract_text_from_parts(parts) {
                if !t.trim().is_empty() {
                    return Some(t);
                }
            }
            first_non_blank(&[
                string_or_none(msg_map.get("text").unwrap_or(&Value::Null)),
                string_or_none(msg_map.get("content").unwrap_or(&Value::Null)),
            ])
        }
        _ => None,
    }
}
