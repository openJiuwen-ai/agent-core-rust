//! Route / status hint helpers — mirrors Java `A2aMergeRouteHints`.
//!
//! Scans raw events and folds each frame's task state into routing flags only
//! (whether INPUT_REQUIRED / COMPLETED / FAILED / CANCELED ever appeared).
//! Picking the output body text is the merger's job (see
//! [`crate::extension::a2a::client::merge::a2a_event_result_merger`]).

use serde_json::Value;

use crate::extension::a2a::common::a2a_map_utils::extract_text_from_parts;

/// Task-state route classification — mirrors Java
/// `A2aMergeRouteHints.RouteState`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RouteState {
    InputRequired,
    Completed,
    Failed,
    Canceled,
    Other,
}

/// Protocol-state routing summary of a raw event batch — mirrors Java
/// `A2aMergeRouteHints` (the four flags + query accessors). All-false when no
/// routed state was seen.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct RouteHints {
    has_input_required: bool,
    has_completed: bool,
    has_failed: bool,
    has_canceled: bool,
}

impl RouteHints {
    /// Java `hasInputRequired`.
    pub(crate) fn has_input_required(&self) -> bool {
        self.has_input_required
    }

    /// Java `hasCompleted`.
    pub(crate) fn has_completed(&self) -> bool {
        self.has_completed
    }

    /// Java `hasFailed` (package-private in Java; merger-local here).
    pub(crate) fn has_failed(&self) -> bool {
        self.has_failed
    }

    /// Java `hasCanceled` (package-private in Java; merger-local here).
    pub(crate) fn has_canceled(&self) -> bool {
        self.has_canceled
    }
}

/// Java `A2aMergeRouteHints.build(events)`: scan every `status_update` /
/// `task` frame and fold its status into the flags. Null/empty events are
/// skipped (empty batches yield an all-false hints — the empty-batch guard
/// lives at the merger entry).
pub(crate) fn build(events: &[Value]) -> RouteHints {
    let mut flags = RouteHints::default();
    for event in events {
        if event.is_null() || !event.is_object() {
            continue;
        }
        if let Some(status_update) = event.get("status_update") {
            include(&mut flags, extract_status_from_update(status_update));
        }
        if let Some(task) = event.get("task") {
            include(&mut flags, extract_task_status(task));
        }
    }
    flags
}

/// Java `RouteFlags.include(status)`: OR the status's route into the flags.
fn include(flags: &mut RouteHints, status: Option<&Value>) {
    match classify_status(status) {
        RouteState::InputRequired => flags.has_input_required = true,
        RouteState::Completed => flags.has_completed = true,
        RouteState::Failed => flags.has_failed = true,
        RouteState::Canceled => flags.has_canceled = true,
        RouteState::Other => {}
    }
}

// --- status extract ---

/// Java `extractStatusFromStatusUpdate(Object)`: the inner `status` object of
/// a `status_update` envelope; `None` when the shape is wrong.
pub(crate) fn extract_status_from_update(status_update: &Value) -> Option<&Value> {
    status_update
        .as_object()?
        .get("status")
        .filter(|v| v.is_object())
}

/// Java `extractStatusFromTask(Object)`: the `status` object of a top-level
/// `task` snapshot (GetTask / trailing frames align with SSE status updates).
pub(crate) fn extract_task_status(raw_task: &Value) -> Option<&Value> {
    raw_task
        .as_object()?
        .get("status")
        .filter(|v| v.is_object())
}

/// Java `extractStatusMessageText(status)`: readable text from
/// `status.message` — a plain string, or an A2A `Message`'s `parts`. The
/// message top-level `text`/`content` are NOT read (the body lives in
/// `parts[].text`); blank yields `None`.
pub(crate) fn extract_status_message_text(status: Option<&Value>) -> Option<String> {
    let status = status?;
    match status.get("message") {
        Some(Value::String(text)) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        }
        Some(Value::Object(_)) => {
            let parts = status
                .get("message")
                .and_then(|m| m.get("parts"))
                .unwrap_or(&Value::Null);
            let from_parts = extract_text_from_parts(parts);
            from_parts
                .map(|t| t.trim().to_string())
                .filter(|t| !t.is_empty())
        }
        _ => None,
    }
}

// --- status classify ---

/// Java `isInputRequiredStatus(status)`.
pub(crate) fn is_input_required_status(status: Option<&Value>) -> bool {
    classify_status(status) == RouteState::InputRequired
}

/// Java `isTerminalStatus(status)`: COMPLETED / FAILED / CANCELED.
pub(crate) fn is_terminal_status(status: Option<&Value>) -> bool {
    matches!(
        classify_status(status),
        RouteState::Completed | RouteState::Failed | RouteState::Canceled
    )
}

/// Terminal check on a raw `state` value node (string, or a `name`/`value`
/// map) — the full classification behind the client-event `final` flag and
/// the spec mapper's terminal detection.
pub(crate) fn is_terminal_state_value(state: &Value) -> bool {
    matches!(
        classify_status(Some(&serde_json::json!({ "state": state }))),
        RouteState::Completed | RouteState::Failed | RouteState::Canceled
    )
}

/// Java `classifyStatus(status)`: full task-state classification — the
/// SCREAMING SDK enum names and the A2A kebab states are both matched
/// case-insensitively, `UNRECOGNIZED` / `REJECTED` collapse into FAILED, and
/// a `state` map expands `name` first then `value`.
fn classify_status(status: Option<&Value>) -> RouteState {
    let Some(state) = state_value(status) else {
        return RouteState::Other;
    };
    if state.eq_ignore_ascii_case("TASK_STATE_INPUT_REQUIRED")
        || state.eq_ignore_ascii_case("input-required")
    {
        return RouteState::InputRequired;
    }
    if state.eq_ignore_ascii_case("TASK_STATE_COMPLETED") || state.eq_ignore_ascii_case("completed") {
        return RouteState::Completed;
    }
    if state.eq_ignore_ascii_case("TASK_STATE_FAILED")
        || state.eq_ignore_ascii_case("TASK_STATE_REJECTED")
        || state.eq_ignore_ascii_case("UNRECOGNIZED")
        || state.eq_ignore_ascii_case("failed")
    {
        return RouteState::Failed;
    }
    if state.eq_ignore_ascii_case("TASK_STATE_CANCELED") || state.eq_ignore_ascii_case("canceled") {
        return RouteState::Canceled;
    }
    RouteState::Other
}

/// Java `stateValue(status)`: the normalized `state` value. A `state` map
/// expands `name` first, falling back to `value`; scalars stringify
/// (`String.valueOf`), and the result is trimmed.
fn state_value(status: Option<&Value>) -> Option<String> {
    let state = status?.get("state")?;
    // Java: `state = get("name"); if (state == null) state = get("value");`
    // — an explicit JSON null also falls through to `value`.
    let expanded = match state {
        Value::Object(state_map) => state_map
            .get("name")
            .filter(|v| !v.is_null())
            .or_else(|| state_map.get("value").filter(|v| !v.is_null()))
            .map(|v| v),
        other => Some(other),
    };
    let Some(value) = expanded else {
        return None;
    };
    let text = match value {
        Value::String(s) => s.clone(),
        Value::Null => return None,
        other => other.to_string(),
    };
    let trimmed = text.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn status(state: &str) -> Option<serde_json::Value> {
        Some(json!({ "state": state }))
    }

    fn status_map_state(name: Option<&str>, value: Option<&str>) -> serde_json::Value {
        let mut m = serde_json::Map::new();
        if let Some(n) = name {
            m.insert("name".to_string(), json!(n));
        }
        if let Some(v) = value {
            m.insert("value".to_string(), json!(v));
        }
        json!({ "state": m })
    }

    #[test]
    fn classifies_enum_and_kebab_states() {
        assert!(is_input_required_status(status("TASK_STATE_INPUT_REQUIRED").as_ref()));
        assert!(is_input_required_status(status("input-required").as_ref()));
        assert!(is_terminal_status(status("TASK_STATE_COMPLETED").as_ref()));
        assert!(is_terminal_status(status("completed").as_ref()));
        assert!(is_terminal_status(status("TASK_STATE_FAILED").as_ref()));
        assert!(is_terminal_status(status("TASK_STATE_REJECTED").as_ref()));
        assert!(is_terminal_status(status("failed").as_ref()));
        assert!(is_terminal_status(status("TASK_STATE_CANCELED").as_ref()));
        assert!(is_terminal_status(status("canceled").as_ref()));
        // Unknown SDK wire state collapses into FAILED (java UNRECOGNIZED).
        assert!(is_terminal_status(status("UNRECOGNIZED").as_ref()));
        // Working / auth-required etc. are non-terminal and not IR.
        assert!(!is_terminal_status(status("working").as_ref()));
        assert!(!is_input_required_status(status("working").as_ref()));
        assert!(!is_input_required_status(status("TASK_STATE_WORKING").as_ref()));
    }

    #[test]
    fn classify_is_case_insensitive_and_trims() {
        assert!(is_terminal_status(status("  Completed ").as_ref()));
        assert!(is_input_required_status(status("Input-Required").as_ref()));
        assert!(is_terminal_status(status("FaIlEd").as_ref()));
    }

    #[test]
    fn state_map_expands_name_then_value() {
        assert!(is_input_required_status(Some(&status_map_state(None, Some("input-required")))));
        assert!(is_terminal_status(Some(&status_map_state(Some("TASK_STATE_FAILED"), None))));
        // Empty map / absent state -> other.
        assert!(!is_input_required_status(Some(&status_map_state(None, None))));
        assert!(!is_input_required_status(None));
        let no_state = json!({});
        assert!(!is_input_required_status(Some(&no_state)));
    }

    #[test]
    fn build_folds_status_update_and_task_frames() {
        let events = vec![
            json!({ "status_update": { "status": { "state": "TASK_STATE_INPUT_REQUIRED" } } }),
            json!({ "task": { "status": { "state": "completed" } } }),
            json!({ "artifact_update": { "artifact": { "artifactId": "x" } } }),
            json!({}),
            Value::Null,
        ];
        let hints = build(&events);
        assert!(hints.has_input_required());
        assert!(hints.has_completed());
        assert!(!hints.has_failed());
        assert!(!hints.has_canceled());
    }

    #[test]
    fn build_tracks_failed_and_canceled() {
        let events = vec![
            json!({ "status_update": { "status": { "state": "failed" } } }),
            json!({ "task": { "status": { "state": "TASK_STATE_CANCELED" } } }),
        ];
        let hints = build(&events);
        assert!(hints.has_failed());
        assert!(hints.has_canceled());
        assert!(!hints.has_completed());
    }

    #[test]
    fn build_rejected_and_unrecognized_count_as_failed() {
        let events = vec![json!({ "task": { "status": { "state": "UNRECOGNIZED" } } })];
        let hints = build(&events);
        assert!(hints.has_failed());
        assert!(!hints.has_canceled());
        let events = vec![json!({ "task": { "status": { "state": "TASK_STATE_REJECTED" } } })];
        assert!(build(&events).has_failed());
    }

    #[test]
    fn build_empty_batch_is_all_false() {
        let hints = build(&[]);
        assert!(!hints.has_input_required());
        assert!(!hints.has_completed());
        assert!(!hints.has_failed());
        assert!(!hints.has_canceled());
    }

    #[test]
    fn build_ignores_message_only_frames() {
        let events = vec![json!({ "message": { "parts": [{ "text": "hi" }] } })];
        let hints = build(&events);
        assert!(!hints.has_completed());
    }

    #[test]
    fn extract_status_message_text_string_and_parts() {
        let status_with_string = json!({ "state": "completed", "message": "  done  " });
        assert_eq!(
            extract_status_message_text(Some(&status_with_string)).as_deref(),
            Some("done")
        );
        let status_with_parts = json!({
            "message": { "parts": [{ "type": "text", "text": "结果：\nok" }] }
        });
        assert_eq!(
            extract_status_message_text(Some(&status_with_parts)).as_deref(),
            Some("结果：\nok")
        );
        // Top-level text/content are not read (java comment: body lives in parts).
        let status_with_text_key = json!({ "message": { "text": "ignored" } });
        assert!(extract_status_message_text(Some(&status_with_text_key)).is_none());
        let no_message = json!({ "state": "working" });
        assert!(extract_status_message_text(Some(&no_message)).is_none());
        assert!(extract_status_message_text(None).is_none());
    }
}
