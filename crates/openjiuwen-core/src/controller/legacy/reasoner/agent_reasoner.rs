//! Minimal legacy reasoner composing an intent detector and a planner. Mirrors
//! Java `com.openjiuwen.core.controller.legacy.reasoner.AgentReasoner` (lombok
//! `@Data @NoArgsConstructor @AllArgsConstructor` POJO).

use std::sync::Arc;

use crate::controller::legacy::config::ReasonerConfig;
use crate::controller::legacy::event::Event;
use crate::controller::legacy::intent_detection_controller::Intent;
use crate::controller::legacy::reasoner::intent_detector::IntentDetector;
use crate::controller::legacy::reasoner::planner::Planner;
use crate::controller::legacy::task::Task;
use crate::session::agent_session::AgentSessionApi;

/// Minimal legacy reasoner. Mirrors Java `AgentReasoner`.
///
/// Holds an optional [`IntentDetector`] + [`Planner`] + [`ReasonerConfig`].
/// `detect` / `plan` return `None` when the respective component is absent
/// (java returns `null`).
pub struct AgentReasoner {
    pub intent_detector: Option<Box<dyn IntentDetector + Send + Sync>>,
    pub planner: Option<Box<dyn Planner + Send + Sync>>,
    pub config: ReasonerConfig,
}

impl AgentReasoner {
    /// No-arg constructor (mirrors Java `@NoArgsConstructor`): no detector,
    /// no planner, default config.
    pub fn new() -> Self {
        Self {
            intent_detector: None,
            planner: None,
            config: ReasonerConfig::new(),
        }
    }

    /// Full constructor (mirrors Java `@AllArgsConstructor`).
    pub fn with(
        intent_detector: Box<dyn IntentDetector + Send + Sync>,
        planner: Box<dyn Planner + Send + Sync>,
        config: ReasonerConfig,
    ) -> Self {
        Self {
            intent_detector: Some(intent_detector),
            planner: Some(planner),
            config,
        }
    }

    /// Detect intent for an event (mirrors Java `detect`). Returns `None` when
    /// no intent detector is wired.
    pub async fn detect(&self, event: &Event, session: Arc<AgentSessionApi>) -> Option<Intent> {
        let detector = self.intent_detector.as_ref()?;
        detector.detect(event, session, &self.config).await
    }

    /// Plan a task for an intent (mirrors Java `plan`). Returns `None` when no
    /// planner is wired.
    pub async fn plan(&self, intent: &Intent, session: Arc<AgentSessionApi>) -> Option<Task> {
        let planner = self.planner.as_ref()?;
        planner.plan(intent, session).await
    }
}

impl Default for AgentReasoner {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::constants::TaskType;
    use crate::context_engine::context_engine_config::ContextEngineConfig;
    use crate::context_engine::engine::ContextEngine;
    use crate::controller::legacy::reasoner::default_intent_detector::DefaultIntentDetector;
    use crate::controller::legacy::reasoner::default_planner::DefaultPlanner;
    use serde_json::{Map, Value};
    use tokio::sync::Mutex;

    #[tokio::test]
    async fn empty_reasoner_returns_none() {
        let r = AgentReasoner::new();
        let event =
            Event::create_user_event(Some(Value::String("hi".into())), "c", None, Map::new());
        let session = Arc::new(AgentSessionApi::with_id(Some("s1")));
        assert!(r.detect(&event, session.clone()).await.is_none());
        assert!(r.plan(&Intent::default(), session).await.is_none());
    }

    #[tokio::test]
    async fn reasoner_delegates_to_components() {
        let ce = Arc::new(Mutex::new(ContextEngine::new(
            ContextEngineConfig::default(),
        )));
        let session = Arc::new(AgentSessionApi::with_id(Some("s1")));
        let detector = Box::new(DefaultIntentDetector::new(
            crate::controller::legacy::config::IntentDetectionConfig::default(),
            None,
            ce,
            session.clone(),
        ));
        let planner = Box::new(DefaultPlanner::new(None, None, None));
        let r = AgentReasoner::with(detector, planner, ReasonerConfig::default());

        let event =
            Event::create_user_event(Some(Value::String("hi".into())), "c", None, Map::new());
        let intent = r.detect(&event, session.clone()).await.unwrap();
        assert_eq!(
            intent.intent_type,
            crate::controller::legacy::intent_detection_controller::IntentType::ExecNewTask
        );

        let task = r.plan(&intent, session).await.unwrap();
        assert_eq!(task.task_type, TaskType::Undefined);
    }
}
