use async_trait::async_trait;
use futures::Stream;
use std::pin::Pin;
use std::sync::Arc;

use crate::common::exception::{BaseError, StatusCode, build_error};
use crate::controller::base::Controller;
use crate::controller::config::ControllerConfig;
use crate::controller::modules::event_handler::EventHandler;
use crate::controller::schema::event::InputEvent;
use crate::context_engine::engine::ContextEngine;
use crate::session::session::{Session, create_agent_session};
use crate::session::stream::OutputSchema;
use crate::single_agent::ability::AbilityManager;
use crate::single_agent::base::BaseAgent;
use crate::single_agent::card::AgentCard;
use crate::single_agent::prompt_builder::SystemPromptBuilder;

/// ControllerAgent — wraps a Controller, implements BaseAgent.
///
/// Handles complex event-driven tasks with task scheduling and
/// event handling. Foundation for developing nav, pc, and other agents.
pub struct ControllerAgent {
    card: AgentCard,
    controller: Arc<Controller>,
}

impl ControllerAgent {
    pub fn new(card: AgentCard, config: ControllerConfig) -> Self {
        let ability_mgr = AbilityManager::new();
        let ctx_engine = ContextEngine::new(crate::context_engine::config::ContextEngineConfig::default());
        let controller = Arc::new(Controller::init(card.clone(), config, ability_mgr, ctx_engine));
        Self { card, controller }
    }

    pub fn with_components(
        card: AgentCard,
        config: ControllerConfig,
        ability_manager: AbilityManager,
        context_engine: ContextEngine,
    ) -> Self {
        let controller = Arc::new(Controller::init(card.clone(), config, ability_manager, context_engine));
        Self { card, controller }
    }

    pub fn controller(&self) -> &Arc<Controller> {
        &self.controller
    }

    /// Set the event handler for the controller.
    pub async fn set_event_handler(&self, handler: Arc<dyn EventHandler>) {
        self.controller.set_event_handler(handler).await;
    }

    /// Register a task executor for a given task type.
    pub async fn add_task_executor(
        &self,
        task_type: &str,
        builder: Box<dyn Fn(crate::controller::modules::task_executor::TaskExecutorDependencies) -> Box<dyn crate::controller::modules::task_executor::TaskExecutor> + Send + Sync>,
    ) {
        self.controller.add_task_executor(task_type, builder).await;
    }
}

#[async_trait]
impl BaseAgent for ControllerAgent {
    fn card(&self) -> &AgentCard { &self.card }

    fn ability_manager(&self) -> &AbilityManager {
        // ControllerAgent uses Arc<Mutex<AbilityManager>> — not directly accessible
        // as a simple reference. Callers should use controller.ability_manager() instead.
        // This method is required by BaseAgent trait but not practical for ControllerAgent.
        panic!("ControllerAgent.ability_manager() not supported — use controller().ability_manager() instead");
    }

    fn ability_manager_mut(&mut self) -> &mut AbilityManager {
        panic!("ControllerAgent.ability_manager_mut() not supported — use controller().ability_manager() instead");
    }

    fn prompt_builder(&self) -> &SystemPromptBuilder {
        panic!("ControllerAgent does not use SystemPromptBuilder");
    }

    fn prompt_builder_mut(&mut self) -> &mut SystemPromptBuilder {
        panic!("ControllerAgent does not use SystemPromptBuilder");
    }

    async fn register_rail(&mut self, _rail: Box<dyn crate::single_agent::rail::AgentRail>) -> Result<(), BaseError> {
        Ok(())
    }

    async fn invoke(
        &mut self,
        inputs: serde_json::Value,
        session: Option<Session>,
    ) -> Result<serde_json::Value, BaseError> {
        let conversation_id = inputs.get("conversation_id").and_then(|c| c.as_str());
        let session = match session {
            Some(s) => s,
            None => create_agent_session(conversation_id, Some(self.card.id())),
        };

        let input_event = if let Some(query) = inputs.get("query").and_then(|q| q.as_str()) {
            InputEvent::from_text(query)
        } else {
            InputEvent::from_json(inputs)
        };

        let output = self.controller.invoke(input_event, session).await?;
        Ok(serde_json::to_value(output).unwrap_or(serde_json::Value::Null))
    }

    fn stream(
        &mut self,
        inputs: serde_json::Value,
        session: Option<Session>,
    ) -> Pin<Box<dyn Stream<Item = OutputSchema> + Send>> {
        let conversation_id = inputs.get("conversation_id").and_then(|c| c.as_str());
        let session = match session {
            Some(s) => s,
            None => create_agent_session(conversation_id, Some(self.card.id())),
        };

        // ControllerAgent.stream() is complex (requires async setup).
        // The BaseAgent trait's stream() is a sync method returning a Stream.
        // For ControllerAgent, callers should use controller().stream() directly
        // which returns (Vec<ControllerOutputChunk>, Session).
        // This returns an empty stream as placeholder.
        Box::pin(futures::stream::empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn controller_agent_new() {
        let card = AgentCard::new("nav1", "NavigationAgent", "Handles navigation tasks");
        let config = ControllerConfig::default();
        let agent = ControllerAgent::new(card, config);
        assert_eq!(agent.card().id(), "nav1");
        assert_eq!(agent.card().name(), "NavigationAgent");
    }

    #[test]
    fn controller_agent_with_components() {
        let card = AgentCard::new("pc1", "PCAgent", "Handles PC automation");
        let config = ControllerConfig::default();
        let ability_mgr = AbilityManager::new();
        let ctx_engine = ContextEngine::new(crate::context_engine::config::ContextEngineConfig::default());
        let agent = ControllerAgent::with_components(card, config, ability_mgr, ctx_engine);
        assert_eq!(agent.card().id(), "pc1");
    }
}
