//! Common `result_type` wire values on tool / A2A settle maps
//! (`MergedA2aResult`, host rails). Handoff / gated / progress use their own
//! keys. Mirrors Java `ResultTypeKeys`.

use serde_json::Value;

/// Common `result_type` wire values on tool / A2A settle maps
/// (`MergedA2aResult`, host rails). Handoff / gated / progress use their own
/// keys. Mirrors Java `ResultTypeKeys`.
pub struct ResultTypeKeys;
impl ResultTypeKeys {
    pub const INPUT_REQUIRED: &str = "input_required";
    pub const ANSWER: &str = "answer";
    pub const COMPLETED: &str = "completed";
    pub const ERROR: &str = "error";

    /// True when `result_type` is an explicit terminal settle type.
    /// Missing / blank is not terminal (do not clear sticky pending on unknown).
    /// Mirrors Java `ResultTypeKeys.isTerminal`: Java compares the RAW value
    /// (`equalsIgnoreCase`) — only the blank check applies, no trim.
    pub fn is_terminal(result_type: Option<&str>) -> bool {
        let Some(rt) = result_type.filter(|s| !s.trim().is_empty()) else {
            return false;
        };
        rt.eq_ignore_ascii_case(Self::ANSWER)
            || rt.eq_ignore_ascii_case(Self::COMPLETED)
            || rt.eq_ignore_ascii_case(Self::ERROR)
    }

    /// Mirrors Java `ResultTypeKeys.isInputRequired` — raw comparison, no trim.
    pub fn is_input_required(result_type: Option<&str>) -> bool {
        result_type.is_some_and(|s| s.eq_ignore_ascii_case(Self::INPUT_REQUIRED))
    }
}

/// Wire value for remote-delegation progress `result_type` (java
/// `DeferredA2aHandoffSettle.RESULT_TYPE_DELEGATION_PROGRESS` private const,
/// sunk together with its only consumer).
const RESULT_TYPE_DELEGATION_PROGRESS: &str = "delegation_progress";

/// True when `result_type` marks a mid-flight remote-delegation progress
/// frame. Mirrors Java `DeferredA2aHandoffSettle.isDelegationProgressType`:
/// compares the trimmed raw string case-insensitively.
pub fn is_delegation_progress_type(result_type: Option<&Value>) -> bool {
    result_type
        .and_then(|v| v.as_str())
        .map(|s| {
            s.trim()
                .eq_ignore_ascii_case(RESULT_TYPE_DELEGATION_PROGRESS)
        })
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn result_type_keys_terminal_detection() {
        assert!(ResultTypeKeys::is_terminal(Some("answer")));
        assert!(ResultTypeKeys::is_terminal(Some("COMPLETED")));
        assert!(ResultTypeKeys::is_terminal(Some("error")));
        assert!(!ResultTypeKeys::is_terminal(Some("input_required")));
        assert!(!ResultTypeKeys::is_terminal(Some("unknown")));
        assert!(!ResultTypeKeys::is_terminal(Some("")));
        assert!(!ResultTypeKeys::is_terminal(Some("   ")));
        assert!(!ResultTypeKeys::is_terminal(None));
    }

    #[test]
    fn result_type_keys_input_required_detection() {
        assert!(ResultTypeKeys::is_input_required(Some("input_required")));
        assert!(ResultTypeKeys::is_input_required(Some("INPUT_REQUIRED")));
        assert!(!ResultTypeKeys::is_input_required(Some("answer")));
        assert!(!ResultTypeKeys::is_input_required(None));
    }
}
