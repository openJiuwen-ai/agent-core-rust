use serde::{Deserialize, Serialize};
use std::collections::HashSet;

use crate::controller::schema::dataframe::DataFrame;
use crate::session::stream::OutputSchema;

/// Task status lifecycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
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
}

fn default_priority() -> i32 { 1 }
fn default_status() -> TaskStatus { TaskStatus::Submitted }

impl Task {
    pub fn new(session_id: &str, task_id: &str, task_type: &str) -> Self {
        Self {
            session_id: session_id.to_string(),
            task_id: task_id.to_string(),
            task_type: task_type.to_string(),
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
        self.parent_task_id = Some(parent_id.to_string());
        self
    }

    pub fn with_metadata(mut self, metadata: serde_json::Value) -> Self {
        self.metadata = Some(metadata);
        self
    }
}

/// Task filter — query parameters for TaskManager.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct TaskFilter {
    pub task_id: Option<String>,
    pub task_ids: Option<Vec<String>>,
    pub session_id: Option<String>,
    pub priority: Option<i32>,
    pub status: Option<TaskStatus>,
    pub is_root: bool,
    pub with_children: bool,
}

impl TaskFilter {
    pub fn by_task_id(id: &str) -> Self {
        Self { task_id: Some(id.to_string()), ..Default::default() }
    }

    pub fn by_session_id(sid: &str) -> Self {
        Self { session_id: Some(sid.to_string()), ..Default::default() }
    }

    pub fn by_status(status: TaskStatus) -> Self {
        Self { status: Some(status), ..Default::default() }
    }

    pub fn root_tasks() -> Self {
        Self { is_root: true, ..Default::default() }
    }

    /// Collect candidate task IDs from the filter fields.
    pub fn candidate_ids(&self, all_tasks: &std::collections::HashMap<String, Task>) -> HashSet<String> {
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
        if let Some(p) = &self.priority {
            for t in all_tasks.values() {
                if t.priority == *p {
                    candidates.insert(t.task_id.clone());
                }
            }
        }
        if self.is_root {
            // Root tasks have no parent_task_id — will be checked separately
            for t in all_tasks.values() {
                if t.parent_task_id.is_none() {
                    candidates.insert(t.task_id.clone());
                }
            }
        }

        // If no primary filter specified but status is given, scan all tasks
        if self.task_id.is_none() && self.task_ids.is_none()
            && self.session_id.is_none() && self.priority.is_none()
            && !self.is_root && self.status.is_some()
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
}
