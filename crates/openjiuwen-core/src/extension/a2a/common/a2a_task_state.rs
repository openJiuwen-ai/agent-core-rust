//! A2A task state helpers — mirrors Java task-state checks in client support + merger.

use serde_json::Value;

use crate::extension::a2a::common::a2a_map_utils::string_or_none;

pub const TASK_STATE_INPUT_REQUIRED: &str = "TASK_STATE_INPUT_REQUIRED";

/// Is this A2A TaskState a terminal state? Aligned with LF SDK `TaskState::is_terminal()`.
pub(crate) fn is_terminal_state(state: &str) -> bool {
    matches!(
        state,
        "TASK_STATE_COMPLETED"
            | "TASK_STATE_FAILED"
            | "TASK_STATE_CANCELED"
            | "TASK_STATE_REJECTED"
    )
}

/// Is this task state waiting for host input?
pub(crate) fn is_input_required_state(state: &str) -> bool {
    state == TASK_STATE_INPUT_REQUIRED
}

/// Extract the state string from a status value. Mirrors Java `extractState`.
pub(crate) fn extract_state(status: &Value) -> Option<String> {
    match status {
        Value::Object(map) => map.get("state").map(string_or_none).flatten(),
        Value::Null => None,
        _ => string_or_none(status),
    }
}

/// Map an A2A task state to the openjiuwen status string. Mirrors Java `toOjwStatus`.
pub(crate) fn to_ojw_status(state: &str) -> &'static str {
    // Java switches on the RAW state (blank check only, no trim): a padded
    // state falls to the default "unknown".
    if state.trim().is_empty() {
        return "unknown";
    }
    match state {
        "TASK_STATE_SUBMITTED" | "submitted" => "submitted",
        "TASK_STATE_WORKING" | "working" => "working",
        "TASK_STATE_COMPLETED" | "completed" => "completed",
        "TASK_STATE_FAILED" | "TASK_STATE_REJECTED" | "failed" => "failed",
        "TASK_STATE_CANCELED" | "canceled" => "canceled",
        "TASK_STATE_INPUT_REQUIRED" | "TASK_STATE_AUTH_REQUIRED" | "input-required" => {
            "input-required"
        }
        _ => "unknown",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_terminal_state_matches_lf_sdk_screaming_snake() {
        assert!(is_terminal_state("TASK_STATE_COMPLETED"));
        assert!(is_terminal_state("TASK_STATE_FAILED"));
        assert!(is_terminal_state("TASK_STATE_CANCELED"));
        assert!(is_terminal_state("TASK_STATE_REJECTED"));
        assert!(!is_terminal_state("TASK_STATE_WORKING"));
        assert!(!is_terminal_state("TASK_STATE_INPUT_REQUIRED"));
        assert!(!is_terminal_state("completed"));
    }
}
