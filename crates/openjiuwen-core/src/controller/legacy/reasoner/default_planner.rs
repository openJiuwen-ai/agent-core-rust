//! Default `Planner` implementation. Mirrors Java
//! `com.openjiuwen.core.controller.legacy.reasoner.DefaultPlanner` (a mirror of
//! Python's concrete `Planner` class).
//!
//! Plans and decomposes tasks. The default impl builds a single placeholder
//! task per message/intent (`TaskType::Undefined`).

use std::sync::Arc;

use async_trait::async_trait;
use serde_json::{Map, Value};

use crate::common::constants::TaskType;
use crate::controller::legacy::event::Event;
use crate::controller::legacy::intent_detection_controller::Intent;
use crate::controller::legacy::reasoner::planner::Planner;
use crate::controller::legacy::task::{Task, TaskStatus};
use crate::session::agent_session::AgentSessionApi;

/// Default planner. Mirrors Java `DefaultPlanner`.
///
/// The `config` / `context_engine` / `session` fields are stored for
/// constructor parity with java but are not consulted by `plan` / `processMessage`
/// (matching java, which ignores them).
pub struct DefaultPlanner {
    #[allow(dead_code)]
    config: Option<Value>,
    #[allow(dead_code)]
    context_engine: Option<Value>,
    #[allow(dead_code)]
    session: Option<Arc<AgentSessionApi>>,
}

impl DefaultPlanner {
    /// Construct (mirrors Java `DefaultPlanner(config, contextEngine, session)`).
    pub fn new(
        config: Option<Value>,
        context_engine: Option<Value>,
        session: Option<Arc<AgentSessionApi>>,
    ) -> Self {
        Self {
            config,
            context_engine,
            session,
        }
    }

    /// Process a message into a task list. Mirrors Java `processMessage`.
    pub async fn process_message(&self, event: &Event) -> Vec<Task> {
        log::debug!("Processing message {} with Planner", event.event_id);
        vec![Self::create_default_task_from_event(event)]
    }

    /// Build the default task from an event. Mirrors Java private
    /// `createDefaultTask(Event)`.
    fn create_default_task_from_event(event: &Event) -> Task {
        let query_text = event.content.query_text();
        let desc = format!("Planner task for message: {}", query_text);
        let mut meta = Map::new();
        meta.insert(
            "original_message_id".to_string(),
            Value::String(event.event_id.clone()),
        );
        meta.insert(
            "task_source".to_string(),
            Value::String("planner".to_string()),
        );
        Task {
            task_type: TaskType::Undefined,
            description: Some(desc),
            status: TaskStatus::Pending,
            metadata: meta,
            ..Default::default()
        }
    }

    /// Build the default task from an intent. Mirrors Java private
    /// `createDefaultTask(Intent)`.
    fn create_default_task_from_intent(_intent: &Intent) -> Task {
        let mut meta = Map::new();
        meta.insert(
            "task_source".to_string(),
            Value::String("planner".to_string()),
        );
        Task {
            task_type: TaskType::Undefined,
            description: Some("Planner task from intent".to_string()),
            status: TaskStatus::Pending,
            metadata: meta,
            ..Default::default()
        }
    }
}

#[async_trait]
impl Planner for DefaultPlanner {
    async fn plan(&self, intent: &Intent, _session: Arc<AgentSessionApi>) -> Option<Task> {
        Some(Self::create_default_task_from_intent(intent))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn plan_returns_undefined_task() {
        let p = DefaultPlanner::new(None, None, None);
        let intent = Intent::default();
        let task = p
            .plan(&intent, Arc::new(AgentSessionApi::with_id(Some("s1"))))
            .await
            .unwrap();
        assert_eq!(task.task_type, TaskType::Undefined);
        assert_eq!(task.status, TaskStatus::Pending);
        assert_eq!(
            task.description.as_deref(),
            Some("Planner task from intent")
        );
        assert_eq!(
            task.metadata.get("task_source"),
            Some(&Value::String("planner".into()))
        );
    }

    #[tokio::test]
    async fn process_message_carries_event_id() {
        let p = DefaultPlanner::new(None, None, None);
        let event =
            Event::create_user_event(Some(Value::String("hi".into())), "c", None, Map::new());
        let tasks = p.process_message(&event).await;
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].task_type, TaskType::Undefined);
        assert_eq!(
            tasks[0].metadata.get("original_message_id"),
            Some(&Value::String(event.event_id.clone()))
        );
        assert!(tasks[0].description.as_deref().unwrap().contains("hi"));
    }
}
