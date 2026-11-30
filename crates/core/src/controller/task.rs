use serde::{Deserialize, Serialize};
use std::collections::HashSet;

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::controller::schema::data_frame::DataFrame;
use crate::session::stream::OutputSchema;

/// Task status lifecycle. Mirrors java `TaskStatus` (9 variants) with
/// `getValue()` = kebab-case string (e.g. `input-required`).
///
/// `#[serde(rename_all = "kebab-case")]` makes the wire format match java's
/// `getValue()` (`"submitted"`, `"input-required"`, ...); without it serde
/// would emit the PascalCase variant names (`Submitted`, `InputRequired`)
/// which does NOT match java.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TaskStatus {
    Submitted,
    Working,
    Paused,
    InputRequired,
    Completed,
    Canceled,
    Failed,
    Waiting,
    Unknown,
}

impl TaskStatus {
    /// Mirrors java `getValue()`.
    pub fn as_str(&self) -> &'static str {
        match self {
            TaskStatus::Submitted => "submitted",
            TaskStatus::Working => "working",
            TaskStatus::Paused => "paused",
            TaskStatus::InputRequired => "input-required",
            TaskStatus::Completed => "completed",
            TaskStatus::Canceled => "canceled",
            TaskStatus::Failed => "failed",
            TaskStatus::Waiting => "waiting",
            TaskStatus::Unknown => "unknown",
        }
    }

    /// Mirrors java `fromValue(String)`; returns `None` for unknown values
    /// (rust idiom - callers decide how to handle, vs java's throw).
    pub fn from_str(value: &str) -> Option<Self> {
        match value {
            "submitted" => Some(TaskStatus::Submitted),
            "working" => Some(TaskStatus::Working),
            "paused" => Some(TaskStatus::Paused),
            "input-required" => Some(TaskStatus::InputRequired),
            "completed" => Some(TaskStatus::Completed),
            "canceled" => Some(TaskStatus::Canceled),
            "failed" => Some(TaskStatus::Failed),
            "waiting" => Some(TaskStatus::Waiting),
            "unknown" => Some(TaskStatus::Unknown),
            _ => None,
        }
    }

    /// Is this a terminal status (no further state transitions)?
    pub fn is_terminal(&self) -> bool {
        matches!(
            self,
            TaskStatus::Completed
                | TaskStatus::Canceled
                | TaskStatus::Failed
                | TaskStatus::Paused
                | TaskStatus::InputRequired
                | TaskStatus::Waiting
        )
    }

    /// Is this an active (non-terminal) status?
    pub fn is_active(&self) -> bool {
        matches!(self, TaskStatus::Submitted | TaskStatus::Working)
    }
}

/// Task — a unit of work managed by the controller.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Task {
    pub session_id: String,
    pub task_id: String,
    pub task_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default = "default_priority")]
    pub priority: i32,
    #[serde(default)]
    pub inputs: Vec<DataFrame>,
    #[serde(default)]
    pub outputs: Vec<OutputSchema>,
    #[serde(default = "default_status")]
    pub status: TaskStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_task_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input_required_fields: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<serde_json::Value>,
    /// Extension metadata (mirrors java `Task.extensions`). Used for
    /// additional task-scoped data not covered by `metadata`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extensions: Option<serde_json::Value>,
}

fn default_priority() -> i32 {
    1
}
fn default_status() -> TaskStatus {
    TaskStatus::Submitted
}

impl Task {
    /// Mirrors java `Task(sessionId, taskId, taskType)`: trims the three
    /// required strings (java `.strip()`). Does NOT run full `validate()`
    /// (java's 3-arg ctor only checks the 3 strings are non-blank via
    /// `validateRequiredString`); callers that need full validation call
    /// [`Task::validate`] explicitly.
    pub fn new(session_id: &str, task_id: &str, task_type: &str) -> Self {
        Self {
            session_id: session_id.trim().to_string(),
            task_id: task_id.trim().to_string(),
            task_type: task_type.trim().to_string(),
            description: None,
            priority: 1,
            inputs: Vec::new(),
            outputs: Vec::new(),
            status: TaskStatus::Submitted,
            parent_task_id: None,
            context_id: None,
            input_required_fields: None,
            error_message: None,
            metadata: None,
            extensions: None,
        }
    }

    /// Validate the task for consistency. Mirrors java `validate()`:
    /// session/task/type non-blank, priority >= 0, parent_task_id non-blank
    /// if present and != task_id, FAILED requires error_message,
    /// INPUT_REQUIRED requires input_required_fields. Java throws
    /// `IllegalArgumentException` for these; rust returns `BaseError` via
    /// `build_error(StatusCode::AgentControllerRuntimeError, ...)` so the
    /// validation composes into async controller paths.
    pub fn validate(&self) -> Result<(), BaseError> {
        let req = |v: &str, name: &str| -> Result<(), BaseError> {
            if v.trim().is_empty() {
                return Err(build_error(
                    StatusCode::AgentControllerRuntimeError,
                    format!("{} field cannot be empty", name),
                ));
            }
            Ok(())
        };
        req(&self.session_id, "session_id")?;
        req(&self.task_id, "task_id")?;
        req(&self.task_type, "task_type")?;

        if self.priority < 0 {
            return Err(build_error(
                StatusCode::AgentControllerRuntimeError,
                "Priority must be a non-negative integer",
            ));
        }

        if let Some(parent) = &self.parent_task_id {
            if parent.trim().is_empty() {
                return Err(build_error(
                    StatusCode::AgentControllerRuntimeError,
                    "parent_task_id cannot be an empty string if provided",
                ));
            }
            if parent == &self.task_id {
                return Err(build_error(
                    StatusCode::AgentControllerRuntimeError,
                    "task_id cannot be the same as parent_task_id (circular reference)",
                ));
            }
        }

        if self.status == TaskStatus::Failed
            && self
                .error_message
                .as_ref()
                .map_or(true, |m| m.trim().is_empty())
        {
            return Err(build_error(
                StatusCode::AgentControllerRuntimeError,
                "error_message is required when status is FAILED",
            ));
        }

        if self.status == TaskStatus::InputRequired && self.input_required_fields.is_none() {
            return Err(build_error(
                StatusCode::AgentControllerRuntimeError,
                "input_required_fields is required when status is INPUT_REQUIRED",
            ));
        }

        Ok(())
    }

    /// Mirrors java `setParentTaskId`: strip + nullify if blank.
    pub fn set_parent_task_id(&mut self, parent: Option<&str>) {
        match parent {
            Some(p) if !p.trim().is_empty() => {
                self.parent_task_id = Some(p.trim().to_string());
            }
            _ => self.parent_task_id = None,
        }
    }

    pub fn with_description(mut self, desc: &str) -> Self {
        self.description = Some(desc.to_string());
        self
    }

    pub fn with_priority(mut self, priority: i32) -> Self {
        self.priority = priority;
        self
    }

    pub fn with_inputs(mut self, inputs: Vec<DataFrame>) -> Self {
        self.inputs = inputs;
        self
    }

    pub fn with_parent(mut self, parent_id: &str) -> Self {
        self.set_parent_task_id(Some(parent_id));
        self
    }

    pub fn with_metadata(mut self, metadata: serde_json::Value) -> Self {
        self.metadata = Some(metadata);
        self
    }

    pub fn with_extensions(mut self, extensions: serde_json::Value) -> Self {
        self.extensions = Some(extensions);
        self
    }
}

/// Task filter - query parameters for TaskManager. Mirrors java
/// `TaskFilter` (all fields optional, combinable). Java models `taskId` as
/// `Object (String | List<String>)` and `priority` as `Object (Integer |
/// "highest")`; rust splits each union into explicit fields
/// (`task_id`/`task_ids`, `priority`/`highest_priority`) for type safety.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct TaskFilter {
    pub task_id: Option<String>,
    pub task_ids: Option<Vec<String>>,
    pub session_id: Option<String>,
    /// Filter by `task.metadata["user_id"]` (mirrors java `userId`).
    pub user_id: Option<String>,
    pub priority: Option<i32>,
    /// Sentinel for java `priority = "highest"` (select max-priority task).
    pub highest_priority: bool,
    pub status: Option<TaskStatus>,
    pub is_root: bool,
    pub with_children: bool,
}

impl TaskFilter {
    pub fn by_task_id(id: &str) -> Self {
        Self {
            task_id: Some(id.to_string()),
            ..Default::default()
        }
    }

    /// Mirrors java `byTaskIds(List<String>)`.
    pub fn by_task_ids(ids: Vec<String>) -> Self {
        Self {
            task_ids: Some(ids),
            ..Default::default()
        }
    }

    pub fn by_session_id(sid: &str) -> Self {
        Self {
            session_id: Some(sid.to_string()),
            ..Default::default()
        }
    }

    /// Mirrors java `userId` filter (matches `task.metadata["user_id"]`).
    pub fn by_user_id(uid: &str) -> Self {
        Self {
            user_id: Some(uid.to_string()),
            ..Default::default()
        }
    }

    pub fn by_status(status: TaskStatus) -> Self {
        Self {
            status: Some(status),
            ..Default::default()
        }
    }

    pub fn root_tasks() -> Self {
        Self {
            is_root: true,
            ..Default::default()
        }
    }

    /// Mirrors java `byHighestPriority()`.
    pub fn by_highest_priority() -> Self {
        Self {
            highest_priority: true,
            ..Default::default()
        }
    }

    /// Mirrors java `isHighestPriority()`.
    pub fn is_highest_priority(&self) -> bool {
        self.highest_priority
    }

    /// Validate that at least one filter parameter is provided. Mirrors java
    /// `validate()` (throws `AGENT_CONTROLLER_TASK_PARAM_ERROR` if all empty).
    pub fn validate(&self) -> Result<(), BaseError> {
        let all_empty = self.task_id.is_none()
            && self.task_ids.is_none()
            && self.session_id.is_none()
            && self.user_id.is_none()
            && self.priority.is_none()
            && !self.highest_priority
            && self.status.is_none()
            && !self.is_root;
        if all_empty {
            return Err(build_error(
                StatusCode::AgentControllerTaskParamError,
                "At least one filter parameter must be provided",
            ));
        }
        Ok(())
    }

    /// The task-id list this filter constrains on (mirrors java
    /// `getTaskIdList()`): `task_id` singleton + `task_ids` list merged.
    pub fn task_id_list(&self) -> Option<Vec<String>> {
        let mut out: Vec<String> = Vec::new();
        if let Some(id) = &self.task_id {
            out.push(id.clone());
        }
        if let Some(ids) = &self.task_ids {
            out.extend(ids.iter().cloned());
        }
        if out.is_empty() {
            None
        } else {
            Some(out)
        }
    }

    /// Collect candidate task IDs from the filter fields.
    pub fn candidate_ids(
        &self,
        all_tasks: &std::collections::HashMap<String, Task>,
    ) -> HashSet<String> {
        let mut candidates = HashSet::new();

        if let Some(id) = &self.task_id {
            candidates.insert(id.clone());
        }
        if let Some(ids) = &self.task_ids {
            candidates.extend(ids.iter().cloned());
        }
        if let Some(sid) = &self.session_id {
            for t in all_tasks.values() {
                if t.session_id == *sid {
                    candidates.insert(t.task_id.clone());
                }
            }
        }
        if let Some(uid) = &self.user_id {
            for t in all_tasks.values() {
                if t.metadata
                    .as_ref()
                    .and_then(|m| m.get("user_id"))
                    .and_then(|v| v.as_str())
                    == Some(uid.as_str())
                {
                    candidates.insert(t.task_id.clone());
                }
            }
        }
        if let Some(p) = &self.priority {
            for t in all_tasks.values() {
                if t.priority == *p {
                    candidates.insert(t.task_id.clone());
                }
            }
        }
        if self.highest_priority {
            // Select the max-priority task(s). Java's TaskManager resolves
            // "highest" at query time by picking the max priority among
            // candidates; here we seed candidates with all tasks and let the
            // manager filter to the max.
            for t in all_tasks.values() {
                candidates.insert(t.task_id.clone());
            }
        }
        if self.is_root {
            // Root tasks have no parent_task_id - will be checked separately
            for t in all_tasks.values() {
                if t.parent_task_id.is_none() {
                    candidates.insert(t.task_id.clone());
                }
            }
        }

        // If no primary filter specified but status is given, scan all tasks
        if self.task_id.is_none()
            && self.task_ids.is_none()
            && self.session_id.is_none()
            && self.user_id.is_none()
            && self.priority.is_none()
            && !self.highest_priority
            && !self.is_root
            && self.status.is_some()
        {
            candidates.extend(all_tasks.keys().cloned());
        }

        candidates
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn task_status_as_str() {
        assert_eq!(TaskStatus::Submitted.as_str(), "submitted");
        assert_eq!(TaskStatus::Working.as_str(), "working");
        assert_eq!(TaskStatus::Paused.as_str(), "paused");
        assert_eq!(TaskStatus::InputRequired.as_str(), "input-required");
        assert_eq!(TaskStatus::Completed.as_str(), "completed");
        assert_eq!(TaskStatus::Canceled.as_str(), "canceled");
        assert_eq!(TaskStatus::Failed.as_str(), "failed");
        assert_eq!(TaskStatus::Waiting.as_str(), "waiting");
        assert_eq!(TaskStatus::Unknown.as_str(), "unknown");
    }

    #[test]
    fn task_status_terminal() {
        assert!(TaskStatus::Completed.is_terminal());
        assert!(TaskStatus::Failed.is_terminal());
        assert!(!TaskStatus::Working.is_terminal());
        assert!(!TaskStatus::Submitted.is_terminal());
    }

    #[test]
    fn task_status_active() {
        assert!(TaskStatus::Submitted.is_active());
        assert!(TaskStatus::Working.is_active());
        assert!(!TaskStatus::Completed.is_active());
    }

    #[test]
    fn task_new() {
        let task = Task::new("s1", "t1", "nav");
        assert_eq!(task.session_id, "s1");
        assert_eq!(task.task_id, "t1");
        assert_eq!(task.task_type, "nav");
        assert_eq!(task.status, TaskStatus::Submitted);
        assert_eq!(task.priority, 1);
    }

    #[test]
    fn task_with_fields() {
        let task = Task::new("s1", "t1", "nav")
            .with_description("Navigate from X to Y")
            .with_priority(3)
            .with_parent("t0");
        assert_eq!(task.description, Some("Navigate from X to Y".to_string()));
        assert_eq!(task.priority, 3);
        assert_eq!(task.parent_task_id, Some("t0".to_string()));
    }

    #[test]
    fn task_filter_by_session_id() {
        let filter = TaskFilter::by_session_id("s1");
        assert_eq!(filter.session_id, Some("s1".to_string()));
    }

    #[test]
    fn task_filter_by_status() {
        let filter = TaskFilter::by_status(TaskStatus::Submitted);
        assert_eq!(filter.status, Some(TaskStatus::Submitted));
    }

    #[test]
    fn task_serde_roundtrip() {
        let task = Task::new("s1", "t1", "nav").with_priority(2);
        let json = serde_json::to_string(&task).unwrap();
        let back: Task = serde_json::from_str(&json).unwrap();
        assert_eq!(task, back);
    }

    #[test]
    fn task_status_serde_kebab() {
        // Wire format must match java TaskStatus.getValue() (kebab-case).
        let json = serde_json::to_string(&TaskStatus::InputRequired).unwrap();
        assert_eq!(json, "\"input-required\"");
        let back: TaskStatus = serde_json::from_str("\"input-required\"").unwrap();
        assert_eq!(back, TaskStatus::InputRequired);
        assert_eq!(
            TaskStatus::from_str("input-required"),
            Some(TaskStatus::InputRequired)
        );
        assert_eq!(TaskStatus::from_str("bogus"), None);
    }

    #[test]
    fn task_validate_errors() {
        // blank required field
        let t = Task::new("  ", "t1", "nav");
        assert!(t.validate().is_err());
        // negative priority
        let mut t = Task::new("s1", "t1", "nav");
        t.priority = -1;
        assert!(t.validate().is_err());
        // parent == task_id (circular)
        let mut t = Task::new("s1", "t1", "nav");
        t.parent_task_id = Some("t1".to_string());
        assert!(t.validate().is_err());
        // FAILED without error_message
        let mut t = Task::new("s1", "t1", "nav");
        t.status = TaskStatus::Failed;
        assert!(t.validate().is_err());
        // INPUT_REQUIRED without input_required_fields
        let mut t = Task::new("s1", "t1", "nav");
        t.status = TaskStatus::InputRequired;
        assert!(t.validate().is_err());
        // valid
        let mut t = Task::new("s1", "t1", "nav");
        t.status = TaskStatus::InputRequired;
        t.input_required_fields = Some(serde_json::json!({"fields": ["x"]}));
        assert!(t.validate().is_ok());
    }

    #[test]
    fn task_new_trims_strings() {
        let t = Task::new("  s1  ", " t1\t", " nav ");
        assert_eq!(t.session_id, "s1");
        assert_eq!(t.task_id, "t1");
        assert_eq!(t.task_type, "nav");
    }

    #[test]
    fn task_set_parent_task_id_blank_nullifies() {
        let mut t = Task::new("s1", "t1", "nav");
        t.set_parent_task_id(Some("   "));
        assert!(t.parent_task_id.is_none());
        t.set_parent_task_id(Some("p1"));
        assert_eq!(t.parent_task_id.as_deref(), Some("p1"));
    }

    #[test]
    fn task_filter_new_fields() {
        let f = TaskFilter::by_task_ids(vec!["a".into(), "b".into()]);
        assert_eq!(
            f.task_ids.as_deref(),
            Some(&["a".to_string(), "b".to_string()][..])
        );
        assert_eq!(f.task_id_list(), Some(vec!["a".into(), "b".into()]));

        let f = TaskFilter::by_task_id("x");
        assert_eq!(f.task_id_list(), Some(vec!["x".into()]));

        let f = TaskFilter::by_user_id("u1");
        assert_eq!(f.user_id.as_deref(), Some("u1"));

        let f = TaskFilter::by_highest_priority();
        assert!(f.is_highest_priority());
        assert!(f.highest_priority);

        // empty filter has no task_id_list
        let f = TaskFilter::default();
        assert!(f.task_id_list().is_none());
    }

    #[test]
    fn task_filter_validate() {
        // empty filter -> error (AGENT_CONTROLLER_TASK_PARAM_ERROR)
        let f = TaskFilter::default();
        let err = f.validate().unwrap_err();
        assert_eq!(err.status(), StatusCode::AgentControllerTaskParamError);

        // any single field set -> ok
        assert!(TaskFilter::by_session_id("s1").validate().is_ok());
        assert!(TaskFilter::by_highest_priority().validate().is_ok());
        assert!(TaskFilter::by_user_id("u1").validate().is_ok());
        assert!(TaskFilter::by_status(TaskStatus::Working)
            .validate()
            .is_ok());
    }

    #[test]
    fn task_filter_candidate_ids_user_and_highest() {
        let mut all = std::collections::HashMap::new();
        let mut t1 = Task::new("s1", "t1", "nav");
        t1.metadata = Some(serde_json::json!({"user_id": "u1"}));
        t1.priority = 5;
        all.insert("t1".to_string(), t1);
        let mut t2 = Task::new("s1", "t2", "nav");
        t2.metadata = Some(serde_json::json!({"user_id": "u2"}));
        t2.priority = 9;
        all.insert("t2".to_string(), t2);
        let t3 = Task::new("s1", "t3", "nav"); // no user_id
        all.insert("t3".to_string(), t3);

        // user_id filter
        let f = TaskFilter::by_user_id("u1");
        let ids = f.candidate_ids(&all);
        assert!(ids.contains("t1"));
        assert!(!ids.contains("t2"));

        // highest_priority seeds all tasks (manager resolves the max)
        let f = TaskFilter::by_highest_priority();
        let ids = f.candidate_ids(&all);
        assert!(ids.contains("t1") && ids.contains("t2") && ids.contains("t3"));
    }
}
