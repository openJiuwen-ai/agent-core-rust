//! Legacy task model for controller compatibility. Mirrors Java
//! `com.openjiuwen.core.controller.legacy.task.Task`.
//!
//! Java models `Task` as a lombok `@Data @Builder` POJO with three nested
//! `@Data` classes (`TaskDependency` / `TaskInput` / `TaskResult`) and two
//! nested enums (`TaskStatus` / `DependencyType`). Rust ports each as a plain
//! struct / enum here.
//!
//! IMPORTANT: [`TaskStatus`] is DISTINCT from the new-controller
//! `controller::task::TaskStatus` - the legacy variant set is
//! `PENDING/RUNNING/SUCCESS/FAILED/CANCELLED/INTERRUPTED` and serializes as
//! SCREAMING_SNAKE_CASE (matching java `enum.name()`). The two types live in
//! separate modules and never collide.

use std::collections::HashSet;

use serde_json::{Map, Value};

use crate::common::constants::TaskType;

/// Legacy task status. Mirrors Java `Task.TaskStatus`. Distinct from the
/// new-controller `TaskStatus` (different variant set + wire format).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TaskStatus {
    Pending,
    Running,
    Success,
    Failed,
    Cancelled,
    Interrupted,
}

impl TaskStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            TaskStatus::Pending => "PENDING",
            TaskStatus::Running => "RUNNING",
            TaskStatus::Success => "SUCCESS",
            TaskStatus::Failed => "FAILED",
            TaskStatus::Cancelled => "CANCELLED",
            TaskStatus::Interrupted => "INTERRUPTED",
        }
    }
}

impl Default for TaskStatus {
    fn default() -> Self {
        TaskStatus::Pending
    }
}

/// Task dependency type. Mirrors Java `Task.DependencyType`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DependencyType {
    Sequential,
    Parallel,
    Conditional,
    Data,
}

impl Default for DependencyType {
    fn default() -> Self {
        DependencyType::Sequential
    }
}

/// A single task dependency. Mirrors Java `Task.TaskDependency`.
#[derive(Debug, Clone, PartialEq)]
pub struct TaskDependency {
    pub dependency_id: String,
    pub dependency_type: DependencyType,
    pub condition: Option<String>,
    pub data_mapping: std::collections::HashMap<String, String>,
    pub required: bool,
}

impl TaskDependency {
    pub fn new(dependency_id: impl Into<String>) -> Self {
        Self {
            dependency_id: dependency_id.into(),
            dependency_type: DependencyType::Sequential,
            condition: None,
            data_mapping: std::collections::HashMap::new(),
            required: true,
        }
    }
}

impl Default for TaskDependency {
    fn default() -> Self {
        Self {
            dependency_id: String::new(),
            dependency_type: DependencyType::Sequential,
            condition: None,
            data_mapping: std::collections::HashMap::new(),
            required: true,
        }
    }
}

/// Task input. Mirrors Java `Task.TaskInput`.
///
/// `arguments` defaults to an empty JSON object (Java `new LinkedHashMap<>()`).
/// For the resume path it is replaced with a serialized `InteractiveInput`.
#[derive(Debug, Clone, PartialEq)]
pub struct TaskInput {
    pub target_id: String,
    pub target_name: String,
    pub arguments: Value,
}

impl TaskInput {
    pub fn new() -> Self {
        Self {
            target_id: String::new(),
            target_name: String::new(),
            arguments: Value::Object(Map::new()),
        }
    }
}

impl Default for TaskInput {
    fn default() -> Self {
        Self::new()
    }
}

/// Task execution result. Mirrors Java `Task.TaskResult`.
#[derive(Debug, Clone, PartialEq)]
pub struct TaskResult {
    pub status: Option<TaskStatus>,
    pub output: Option<Value>,
    pub error: Option<String>,
    pub metadata: Map<String, Value>,
}

impl TaskResult {
    pub fn new() -> Self {
        Self {
            status: None,
            output: None,
            error: None,
            metadata: Map::new(),
        }
    }
}

impl Default for TaskResult {
    fn default() -> Self {
        Self::new()
    }
}

/// Legacy task. Mirrors Java `Task`.
#[derive(Debug, Clone, PartialEq)]
pub struct Task {
    pub agent_id: Option<String>,
    pub task_id: String,
    pub task_type: TaskType,
    pub description: Option<String>,
    pub status: TaskStatus,
    pub metadata: Map<String, Value>,
    pub input: TaskInput,
    pub result: Option<TaskResult>,
    pub dependencies: Vec<TaskDependency>,
    pub dependents: HashSet<String>,
    pub parent_task_id: Option<String>,
    pub child_task_ids: HashSet<String>,
    pub group_id: Option<String>,
    pub level: i32,
}

impl Task {
    /// Construct with Java `@Builder.Default` values.
    pub fn new() -> Self {
        Self {
            agent_id: None,
            task_id: String::new(),
            task_type: TaskType::Undefined,
            description: None,
            status: TaskStatus::Pending,
            metadata: Map::new(),
            input: TaskInput::new(),
            result: None,
            dependencies: Vec::new(),
            dependents: HashSet::new(),
            parent_task_id: None,
            child_task_ids: HashSet::new(),
            group_id: None,
            level: 0,
        }
    }

    /// Set the agent id (Java explicit setter - present for codecheck parity).
    pub fn set_agent_id(&mut self, agent_id: impl Into<String>) {
        self.agent_id = Some(agent_id.into());
    }
}

impl Default for Task {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn task_defaults_match_java() {
        let t = Task::new();
        assert_eq!(t.task_id, "");
        assert_eq!(t.task_type, TaskType::Undefined);
        assert_eq!(t.status, TaskStatus::Pending);
        assert_eq!(t.level, 0);
        assert!(t.dependencies.is_empty());
        assert!(t.dependents.is_empty());
        assert!(t.child_task_ids.is_empty());
        assert_eq!(t.input.target_id, "");
        assert_eq!(t.input.arguments, Value::Object(Map::new()));
    }

    #[test]
    fn task_status_distinct_from_new_controller() {
        // Legacy variant set + SCREAMING_SNAKE_CASE wire format.
        assert_eq!(TaskStatus::Interrupted.as_str(), "INTERRUPTED");
        assert_eq!(TaskStatus::Cancelled.as_str(), "CANCELLED");
        let json = serde_json::to_string(&TaskStatus::Running).unwrap();
        assert_eq!(json, "\"RUNNING\"");
    }

    #[test]
    fn task_dependency_defaults() {
        let d = TaskDependency::new("dep-1");
        assert_eq!(d.dependency_id, "dep-1");
        assert_eq!(d.dependency_type, DependencyType::Sequential);
        assert!(d.required);
    }

    #[test]
    fn task_result_defaults() {
        let r = TaskResult::new();
        assert!(r.status.is_none());
        assert!(r.output.is_none());
        assert!(r.error.is_none());
        assert!(r.metadata.is_empty());
    }

    #[test]
    fn task_struct_update_and_set_agent_id() {
        let mut t = Task {
            task_id: "t-1".into(),
            task_type: TaskType::Workflow,
            ..Default::default()
        };
        assert_eq!(t.task_id, "t-1");
        assert_eq!(t.task_type, TaskType::Workflow);
        assert_eq!(t.status, TaskStatus::Pending);
        t.set_agent_id("agent-1");
        assert_eq!(t.agent_id.as_deref(), Some("agent-1"));
    }

    #[test]
    fn task_serde_roundtrip() {
        let t = Task {
            task_id: "t-1".into(),
            task_type: TaskType::Workflow,
            status: TaskStatus::Running,
            ..Default::default()
        };
        let json = serde_json::to_string(&t.task_type).unwrap();
        assert_eq!(json, "\"workflow\"");
        let s = serde_json::to_string(&t.status).unwrap();
        assert_eq!(s, "\"RUNNING\"");
    }
}
