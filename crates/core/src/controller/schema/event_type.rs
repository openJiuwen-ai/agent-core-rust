//! Controller event type enumeration.
//!
//! Mirrors Java `EventType`. Rust keeps an extra `FollowUp` variant used by the
//! controller follow-up loop; Java has only the first four values and never
//! produces `follow_up`.

use serde::{Deserialize, Serialize};

/// Event type enumeration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventType {
    Input,
    TaskInteraction,
    TaskCompletion,
    TaskFailed,
    FollowUp,
}

impl EventType {
    pub fn as_str(&self) -> &'static str {
        match self {
            EventType::Input => "input",
            EventType::TaskInteraction => "task_interaction",
            EventType::TaskCompletion => "task_completion",
            EventType::TaskFailed => "task_failed",
            EventType::FollowUp => "follow_up",
        }
    }

    /// Mirrors java `fromValue(String)`; returns `None` for unknown values
    /// (rust idiom - callers decide how to handle, vs java's
    /// `IllegalArgumentException`). Note: java `EventType` has only 4
    /// variants (no `FollowUp`); `follow_up` is a rust-only extension used
    /// by the controller's follow-up loop and is never produced by java.
    pub fn from_str(value: &str) -> Option<Self> {
        match value {
            "input" => Some(EventType::Input),
            "task_interaction" => Some(EventType::TaskInteraction),
            "task_completion" => Some(EventType::TaskCompletion),
            "task_failed" => Some(EventType::TaskFailed),
            "follow_up" => Some(EventType::FollowUp),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn event_type_from_str() {
        assert_eq!(EventType::from_str("input"), Some(EventType::Input));
        assert_eq!(
            EventType::from_str("task_interaction"),
            Some(EventType::TaskInteraction)
        );
        assert_eq!(
            EventType::from_str("task_completion"),
            Some(EventType::TaskCompletion)
        );
        assert_eq!(
            EventType::from_str("task_failed"),
            Some(EventType::TaskFailed)
        );
        // rust-only extension
        assert_eq!(EventType::from_str("follow_up"), Some(EventType::FollowUp));
        assert_eq!(EventType::from_str("bogus"), None);
    }

    #[test]
    fn event_type_as_str_round_trip() {
        for t in [
            EventType::Input,
            EventType::TaskInteraction,
            EventType::TaskCompletion,
            EventType::TaskFailed,
            EventType::FollowUp,
        ] {
            assert_eq!(EventType::from_str(t.as_str()), Some(t));
        }
    }
}
