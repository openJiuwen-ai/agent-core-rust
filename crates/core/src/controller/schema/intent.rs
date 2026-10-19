//! Intent schema - user intent model + intent-type enumeration.
//!
//! Mirrors `com.openjiuwen.core.controller.schema.{Intent, IntentType}`.
//! The intent recognizer converts user input events into [`Intent`] objects,
//! then routes them to appropriate processing logic based on
//! [`IntentType`]. Mirrors Python's `Intent(BaseModel)` / `IntentType(Enum)`.

use serde::{Deserialize, Serialize};

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::controller::schema::event::Event;

/// Intent type enumeration. Mirrors java `IntentType` (9 variants) with
/// `getValue()` = snake_case string (e.g. `create_task`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IntentType {
    /// Execute new task / interrupt executing tasks and execute new task.
    CreateTask,
    /// Pause executing task.
    PauseTask,
    /// Resume task (resume previously paused task).
    ResumeTask,
    /// Continue task (continue executing task based on completed task).
    ContinueTask,
    /// Supplement necessary information for task.
    SupplementTask,
    /// Cancel currently executing task.
    CancelTask,
    /// Modify executing task.
    ModifyTask,
    /// Switch task (interrupt current task and execute another task).
    SwitchTask,
    /// Unknown intent, requires user clarification.
    UnknownTask,
}

impl IntentType {
    /// Mirrors java `getValue()`.
    pub fn as_str(&self) -> &'static str {
        match self {
            IntentType::CreateTask => "create_task",
            IntentType::PauseTask => "pause_task",
            IntentType::ResumeTask => "resume_task",
            IntentType::ContinueTask => "continue_task",
            IntentType::SupplementTask => "supplement_task",
            IntentType::CancelTask => "cancel_task",
            IntentType::ModifyTask => "modify_task",
            IntentType::SwitchTask => "switch_task",
            IntentType::UnknownTask => "unknown_task",
        }
    }

    /// Mirrors java `fromValue(String)`; returns `None` for unknown values
    /// (rust idiom - callers decide how to handle, vs java's throw).
    pub fn from_str(value: &str) -> Option<Self> {
        match value {
            "create_task" => Some(IntentType::CreateTask),
            "pause_task" => Some(IntentType::PauseTask),
            "resume_task" => Some(IntentType::ResumeTask),
            "continue_task" => Some(IntentType::ContinueTask),
            "supplement_task" => Some(IntentType::SupplementTask),
            "cancel_task" => Some(IntentType::CancelTask),
            "modify_task" => Some(IntentType::ModifyTask),
            "switch_task" => Some(IntentType::SwitchTask),
            "unknown_task" => Some(IntentType::UnknownTask),
            _ => None,
        }
    }
}

impl std::fmt::Display for IntentType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Intent data model. Mirrors java `Intent`: a user's intent, containing
/// intent type, associated event, target task, and other information.
///
/// All fields are public; the [`Intent::new`] / [`Intent::new_full`]
/// constructors run [`Intent::validate`] (mirrors java ctors which call
/// `validate()` and throw). Serde (de)serialization constructs the struct
/// directly without validating (mirrors java POJO setters / `fromMap`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub struct Intent {
    pub intent_type: IntentType,
    pub event: Event,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_task_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_task_description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depend_task_id: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub supplementary_info: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub modification_details: Option<String>,
    /// Confidence in [0.0, 1.0] (default 1.0).
    #[serde(default = "default_confidence")]
    pub confidence: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clarification_prompt: Option<String>,
}

fn default_confidence() -> f64 {
    1.0
}

impl Intent {
    /// Minimal constructor (mirrors java `Intent(IntentType, Event, targetTaskId)`):
    /// confidence=1.0, metadata=empty, then `validate()`.
    pub fn new(
        intent_type: IntentType,
        event: Event,
        target_task_id: Option<String>,
    ) -> Result<Self, BaseError> {
        let intent = Self {
            intent_type,
            event,
            target_task_id,
            target_task_description: None,
            depend_task_id: None,
            supplementary_info: None,
            modification_details: None,
            confidence: 1.0,
            metadata: None,
            clarification_prompt: None,
        };
        intent.validate()?;
        Ok(intent)
    }

    /// Full constructor (mirrors java 9-arg ctor): all fields, then `validate()`.
    pub fn new_full(
        intent_type: IntentType,
        event: Event,
        target_task_id: Option<String>,
        target_task_description: Option<String>,
        depend_task_id: Option<Vec<String>>,
        supplementary_info: Option<String>,
        modification_details: Option<String>,
        confidence: f64,
        clarification_prompt: Option<String>,
    ) -> Result<Self, BaseError> {
        let intent = Self {
            intent_type,
            event,
            target_task_id,
            target_task_description,
            depend_task_id,
            supplementary_info,
            modification_details,
            confidence,
            metadata: None,
            clarification_prompt,
        };
        intent.validate()?;
        Ok(intent)
    }

    /// Validate intent data. Mirrors java `validate()`: confidence in
    /// [0.0, 1.0] + per-IntentType required-field checks. Failures return
    /// `BaseError` via `build_error(StatusCode::AgentControllerRuntimeError, ...)`
    /// (java throws `ErrorHelper.buildError` with the same status).
    pub fn validate(&self) -> Result<(), BaseError> {
        if self.confidence < 0.0 || self.confidence > 1.0 {
            return Err(build_error(
                StatusCode::AgentControllerRuntimeError,
                format!(
                    "Confidence must be between 0.0 and 1.0, got {}",
                    self.confidence
                ),
            ));
        }

        let blank =
            |s: &Option<String>| -> bool { s.as_ref().map_or(true, |v| v.trim().is_empty()) };
        let empty_list =
            |l: &Option<Vec<String>>| -> bool { l.as_ref().map_or(true, |v| v.is_empty()) };

        match self.intent_type {
            IntentType::CreateTask => {
                if blank(&self.target_task_description) {
                    return Err(build_error(
                        StatusCode::AgentControllerRuntimeError,
                        "CREATE_TASK intent requires target_task_description",
                    ));
                }
            }
            IntentType::ContinueTask => {
                if empty_list(&self.depend_task_id) {
                    return Err(build_error(
                        StatusCode::AgentControllerRuntimeError,
                        "CONTINUE_TASK intent requires depend_task_id",
                    ));
                }
            }
            IntentType::SupplementTask => {
                if blank(&self.target_task_id) {
                    return Err(build_error(
                        StatusCode::AgentControllerRuntimeError,
                        "SUPPLEMENT_TASK intent requires target_task_id",
                    ));
                }
                if blank(&self.supplementary_info) {
                    return Err(build_error(
                        StatusCode::AgentControllerRuntimeError,
                        "SUPPLEMENT_TASK intent requires supplementary_info",
                    ));
                }
            }
            IntentType::ModifyTask => {
                if blank(&self.target_task_id) {
                    return Err(build_error(
                        StatusCode::AgentControllerRuntimeError,
                        "MODIFY_TASK intent requires target_task_id",
                    ));
                }
                if blank(&self.modification_details) {
                    return Err(build_error(
                        StatusCode::AgentControllerRuntimeError,
                        "MODIFY_TASK intent requires modification_details",
                    ));
                }
            }
            IntentType::PauseTask | IntentType::ResumeTask | IntentType::CancelTask => {
                if blank(&self.target_task_id) {
                    return Err(build_error(
                        StatusCode::AgentControllerRuntimeError,
                        format!("{} intent requires target_task_id", self.intent_type),
                    ));
                }
            }
            IntentType::SwitchTask => {
                if blank(&self.target_task_description) {
                    return Err(build_error(
                        StatusCode::AgentControllerRuntimeError,
                        "SWITCH_TASK intent requires target_task_description",
                    ));
                }
            }
            IntentType::UnknownTask => {
                if blank(&self.clarification_prompt) {
                    return Err(build_error(
                        StatusCode::AgentControllerRuntimeError,
                        "UNKNOWN_TASK intent requires clarification_prompt",
                    ));
                }
            }
        }
        Ok(())
    }

    /// Null-tolerant metadata setter (mirrors java `setMetadata` null->empty).
    pub fn set_metadata(&mut self, metadata: Option<serde_json::Value>) {
        self.metadata = metadata;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controller::schema::event::{Event, EventType};

    fn ev() -> Event {
        Event::new(EventType::Input)
    }

    #[test]
    fn intent_type_roundtrip() {
        for it in [
            IntentType::CreateTask,
            IntentType::PauseTask,
            IntentType::ResumeTask,
            IntentType::ContinueTask,
            IntentType::SupplementTask,
            IntentType::CancelTask,
            IntentType::ModifyTask,
            IntentType::SwitchTask,
            IntentType::UnknownTask,
        ] {
            assert_eq!(IntentType::from_str(it.as_str()), Some(it));
        }
        assert_eq!(IntentType::from_str("nope"), None);
    }

    #[test]
    fn intent_type_serde_snake() {
        let s = serde_json::to_string(&IntentType::CreateTask).unwrap();
        assert_eq!(s, "\"create_task\"");
        let back: IntentType = serde_json::from_str(&s).unwrap();
        assert_eq!(back, IntentType::CreateTask);
    }

    #[test]
    fn intent_create_task_requires_description() {
        // Missing description -> error.
        let err = Intent::new(IntentType::CreateTask, ev(), None).unwrap_err();
        assert_eq!(err.status(), StatusCode::AgentControllerRuntimeError);
        // With description -> ok.
        let i = Intent::new_full(
            IntentType::CreateTask,
            ev(),
            None,
            Some("do thing".to_string()),
            None,
            None,
            None,
            0.9,
            None,
        )
        .unwrap();
        assert_eq!(i.confidence, 0.9);
    }

    #[test]
    fn intent_confidence_range() {
        let err = Intent::new_full(
            IntentType::CreateTask,
            ev(),
            None,
            Some("d".to_string()),
            None,
            None,
            None,
            1.5,
            None,
        )
        .unwrap_err();
        assert!(err.message().contains("Confidence"));
    }

    #[test]
    fn intent_pause_requires_target_task_id() {
        let err = Intent::new(IntentType::PauseTask, ev(), None).unwrap_err();
        assert!(err.message().contains("target_task_id"));
        Intent::new(IntentType::PauseTask, ev(), Some("t1".to_string())).unwrap();
    }

    #[test]
    fn intent_unknown_requires_clarification() {
        let err = Intent::new(IntentType::UnknownTask, ev(), None).unwrap_err();
        assert!(err.message().contains("clarification_prompt"));
        Intent::new_full(
            IntentType::UnknownTask,
            ev(),
            None,
            None,
            None,
            None,
            None,
            1.0,
            Some("what do you mean?".to_string()),
        )
        .unwrap();
    }

    #[test]
    fn intent_serde_roundtrip() {
        let i = Intent::new_full(
            IntentType::SupplementTask,
            ev(),
            Some("t1".to_string()),
            None,
            None,
            Some("more info".to_string()),
            None,
            0.8,
            None,
        )
        .unwrap();
        let json = serde_json::to_string(&i).unwrap();
        let back: Intent = serde_json::from_str(&json).unwrap();
        assert_eq!(i, back);
    }
}
