use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::controller::schema::dataframe::DataFrame;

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
}

/// Event base — common fields for all events.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Event {
    pub event_type: EventType,
    pub event_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<serde_json::Value>,
}

impl Event {
    pub fn new(event_type: EventType) -> Self {
        Self {
            event_type,
            event_id: Uuid::new_v4().to_string(),
            metadata: None,
        }
    }
}

/// Input event — user request to the controller.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct InputEvent {
    #[serde(flatten)]
    pub base: Event,
    pub input_data: Vec<DataFrame>,
}

impl InputEvent {
    pub fn from_text(text: &str) -> Self {
        Self {
            base: Event::new(EventType::Input),
            input_data: vec![DataFrame::text(text)],
        }
    }

    pub fn from_json(data: serde_json::Value) -> Self {
        Self {
            base: Event::new(EventType::Input),
            input_data: vec![DataFrame::json(data)],
        }
    }
}

/// Task completion event.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TaskCompletionEvent {
    #[serde(flatten)]
    pub base: Event,
    pub task_result: Vec<DataFrame>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task: Option<crate::controller::task::Task>,
}

impl TaskCompletionEvent {
    pub fn new(task_result: Vec<DataFrame>) -> Self {
        Self {
            base: Event::new(EventType::TaskCompletion),
            task_result,
            task: None,
        }
    }
}

/// Task interaction event — task needs user input.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TaskInteractionEvent {
    #[serde(flatten)]
    pub base: Event,
    pub interaction: Vec<DataFrame>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task: Option<crate::controller::task::Task>,
}

impl TaskInteractionEvent {
    pub fn new(interaction: Vec<DataFrame>) -> Self {
        Self {
            base: Event::new(EventType::TaskInteraction),
            interaction,
            task: None,
        }
    }
}

/// Task failed event.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TaskFailedEvent {
    #[serde(flatten)]
    pub base: Event,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task: Option<crate::controller::task::Task>,
}

impl TaskFailedEvent {
    pub fn new(error_message: &str) -> Self {
        Self {
            base: Event::new(EventType::TaskFailed),
            error_message: Some(error_message.to_string()),
            task: None,
        }
    }
}

/// Follow-up event — continues the task loop with new input.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FollowUpEvent {
    #[serde(flatten)]
    pub base: Event,
    pub input_data: Vec<DataFrame>,
}

impl FollowUpEvent {
    pub fn from_text(text: &str) -> Self {
        Self {
            base: Event::new(EventType::FollowUp),
            input_data: vec![DataFrame::text(text)],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn event_type_as_str() {
        assert_eq!(EventType::Input.as_str(), "input");
        assert_eq!(EventType::TaskCompletion.as_str(), "task_completion");
        assert_eq!(EventType::TaskFailed.as_str(), "task_failed");
    }

    #[test]
    fn input_event_from_text() {
        let event = InputEvent::from_text("hello");
        assert_eq!(event.base.event_type, EventType::Input);
        assert_eq!(event.input_data.len(), 1);
    }

    #[test]
    fn input_event_from_json() {
        let event = InputEvent::from_json(serde_json::json!({"query": "test"}));
        assert_eq!(event.base.event_type, EventType::Input);
        assert_eq!(event.input_data.len(), 1);
    }

    #[test]
    fn event_serde_roundtrip() {
        let event = Event::new(EventType::Input);
        let json = serde_json::to_string(&event).unwrap();
        let back: Event = serde_json::from_str(&json).unwrap();
        assert_eq!(event, back);
    }

    #[test]
    fn input_event_serde_roundtrip() {
        let event = InputEvent::from_text("hello");
        let json = serde_json::to_string(&event).unwrap();
        let back: InputEvent = serde_json::from_str(&json).unwrap();
        assert_eq!(event, back);
    }
}
