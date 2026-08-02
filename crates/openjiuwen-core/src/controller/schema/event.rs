use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::common::exception::{BaseError, StatusCode, build_error};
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

    /// Build an `InputEvent` from a raw user-input value. Mirrors java
    /// `InputEvent.fromUserInput(Object)`:
    /// - `String` -> a single `TextDataFrame` (same as [`InputEvent::from_text`]);
    /// - `Map` / JSON object -> a single `JsonDataFrame` wrapping the object
    ///   (same as [`InputEvent::from_json`]);
    /// - anything else -> error (java `IllegalArgumentException`).
    ///
    /// Java's `userInput instanceof InputEvent` short-circuit has no rust
    /// equivalent here (the input is already a deserialized `Value`, never a
    /// typed `InputEvent`), so it is omitted - the `Map` branch covers a
    /// serialized input-event object faithfully.
    pub fn from_user_input(user_input: serde_json::Value) -> Result<Self, BaseError> {
        match user_input {
            serde_json::Value::String(text) => Ok(Self::from_text(&text)),
            obj @ serde_json::Value::Object(_) => Ok(Self::from_json(obj)),
            other => Err(build_error(
                StatusCode::Error,
                format!(
                    "Unsupported user input type: {}. Must be String or Map/Object.",
                    other
                ),
            )),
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

    /// Attach the originating task (mirrors java `setTask(Task)`). Builder
    /// counterpart to the java ctor `TaskCompletionEvent(List, Task)`.
    pub fn with_task(mut self, task: crate::controller::task::Task) -> Self {
        self.task = Some(task);
        self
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

    /// Attach the originating task (mirrors java `setTask(Task)`). Builder
    /// counterpart to the java ctor `TaskInteractionEvent(List, Task)`.
    ///
    /// NOTE: java `TaskInteractionEvent` declares its OWN `metadata` field
    /// that shadows the inherited `Event.metadata`. Rust represents both as
    /// the single flattened `base.metadata` (one `metadata` key in JSON,
    /// matching java's effective Jackson output - the subclass getter
    /// overrides the parent's, so only one `metadata` is serialized). A
    /// duplicate subclass-local field would collide with the flattened base
    /// under serde, so it is intentionally omitted.
    pub fn with_task(mut self, task: crate::controller::task::Task) -> Self {
        self.task = Some(task);
        self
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

    /// Attach the originating task (mirrors java `setTask(Task)`). Builder
    /// counterpart to the java ctor `TaskFailedEvent(String, Task)`.
    pub fn with_task(mut self, task: crate::controller::task::Task) -> Self {
        self.task = Some(task);
        self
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

/// Concrete controller event (mirrors java's polymorphic `Event` subtype
/// hierarchy). Java models `InputEvent` / `TaskInteractionEvent` /
/// `TaskCompletionEvent` / `TaskFailedEvent` as subclasses of `Event`; rust
/// flattens each into a separate struct (see [`Event`]) and uses this enum to
/// carry the concrete variant through the event-queue / handler path so
/// handlers can access subclass-specific fields (`input_data`, `interaction`,
/// `task_result`, `error_message`) without reflection.
///
/// `#[serde(untagged)]` round-trips by elimination: each variant's flattened
/// `base.event_type` plus its required subclass field uniquely identifies it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(untagged)]
pub enum ControllerEvent {
    Input(InputEvent),
    TaskInteraction(TaskInteractionEvent),
    TaskCompletion(TaskCompletionEvent),
    TaskFailed(TaskFailedEvent),
    FollowUp(FollowUpEvent),
}

impl ControllerEvent {
    /// The event type of the concrete variant (mirrors `Event.event_type`).
    pub fn event_type(&self) -> EventType {
        match self {
            ControllerEvent::Input(_) => EventType::Input,
            ControllerEvent::TaskInteraction(_) => EventType::TaskInteraction,
            ControllerEvent::TaskCompletion(_) => EventType::TaskCompletion,
            ControllerEvent::TaskFailed(_) => EventType::TaskFailed,
            ControllerEvent::FollowUp(_) => EventType::FollowUp,
        }
    }

    /// Borrow the common base [`Event`] (event_type / event_id / metadata).
    /// Used by the JNI bridge to serialize the base-event wire format Java
    /// expects (the subclass-specific fields stay on the rust side).
    pub fn base(&self) -> &Event {
        match self {
            ControllerEvent::Input(e) => &e.base,
            ControllerEvent::TaskInteraction(e) => &e.base,
            ControllerEvent::TaskCompletion(e) => &e.base,
            ControllerEvent::TaskFailed(e) => &e.base,
            ControllerEvent::FollowUp(e) => &e.base,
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
        assert_eq!(EventType::from_str("task_failed"), Some(EventType::TaskFailed));
        // rust-only extension
        assert_eq!(EventType::from_str("follow_up"), Some(EventType::FollowUp));
        assert_eq!(EventType::from_str("bogus"), None);
    }

    #[test]
    fn task_event_with_task_builders() {
        let task = crate::controller::task::Task::new("s1", "t1", "nav");
        let c = TaskCompletionEvent::new(vec![DataFrame::text("ok")]).with_task(task.clone());
        assert_eq!(c.task.as_ref().unwrap().task_id, "t1");

        let i = TaskInteractionEvent::new(vec![DataFrame::text("ask")]).with_task(task.clone());
        assert_eq!(i.task.as_ref().unwrap().task_id, "t1");

        let f = TaskFailedEvent::new("boom").with_task(task);
        assert_eq!(f.task.as_ref().unwrap().task_id, "t1");
        assert_eq!(f.error_message.as_deref(), Some("boom"));
    }

    #[test]
    fn task_completion_event_serde_with_task() {
        let task = crate::controller::task::Task::new("s1", "t1", "nav");
        let event = TaskCompletionEvent::new(vec![DataFrame::text("ok")]).with_task(task);
        let json = serde_json::to_string(&event).unwrap();
        let back: TaskCompletionEvent = serde_json::from_str(&json).unwrap();
        assert_eq!(event, back);
    }
}
