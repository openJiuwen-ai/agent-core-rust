use async_trait::async_trait;
use futures::Stream;
use std::collections::HashMap;
use std::pin::Pin;
use std::sync::Arc;

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::context_engine::engine::ContextEngine;
use crate::controller::base::Controller;
use crate::controller::config::ControllerConfig;
use crate::controller::modules::event_handler::EventHandler;
use crate::controller::schema::event::InputEvent;
use crate::session::checkpointer::get_default_checkpointer;
use crate::session::agent_session::AgentSessionApi;
use crate::session::session::{create_agent_session, Session};
use crate::session::stream::OutputSchema;
use crate::single_agent::ability::BaseAbilityManager;
use crate::single_agent::agent_card::AgentCard;
use crate::single_agent::base::BaseAgent;
use crate::single_agent::prompt_builder::SystemPromptBuilder;

/// ControllerAgent — wraps a Controller, implements BaseAgent.
///
/// Handles complex event-driven tasks with task scheduling and
/// event handling. Foundation for developing nav, pc, and other agents.
pub struct ControllerAgent {
    card: AgentCard,
    controller: Arc<Controller>,
    /// The most recently applied config. Kept in addition to the controller's
    /// own `config` field because the controller is behind an `Arc` (no
    /// `&mut`); the controller's stored config is updated only on rebuild.
    /// `get_config` returns this snapshot (mirrors java `getConfig()`).
    config: ControllerConfig,
}

impl ControllerAgent {
    pub fn new(card: AgentCard, config: ControllerConfig) -> Self {
        let ability_mgr = BaseAbilityManager::new();
        let ctx_engine = ContextEngine::new(
            crate::context_engine::context_engine_config::ContextEngineConfig::default(),
        );
        let controller = Arc::new(Controller::init(
            card.clone(),
            config.clone(),
            ability_mgr,
            ctx_engine,
        ));
        Self {
            card,
            controller,
            config,
        }
    }

    pub fn with_components(
        card: AgentCard,
        config: ControllerConfig,
        ability_manager: BaseAbilityManager,
        context_engine: ContextEngine,
    ) -> Self {
        let controller = Arc::new(Controller::init(
            card.clone(),
            config.clone(),
            ability_manager,
            context_engine,
        ));
        Self {
            card,
            controller,
            config,
        }
    }

    pub fn controller(&self) -> &Arc<Controller> {
        &self.controller
    }

    /// The most recently applied config snapshot. Mirrors java `getConfig()`.
    pub fn config(&self) -> &ControllerConfig {
        &self.config
    }

    /// Set the event handler for the controller.
    pub async fn set_event_handler(&self, handler: Arc<dyn EventHandler>) {
        self.controller.set_event_handler(handler).await;
    }

    /// Register a task executor for a given task type.
    pub async fn add_task_executor(
        &self,
        task_type: &str,
        builder: Box<
            dyn Fn(
                    crate::controller::modules::task_executor::TaskExecutorDependencies,
                )
                    -> Box<dyn crate::controller::modules::task_executor::TaskExecutor>
                + Send
                + Sync,
        >,
    ) {
        self.controller.add_task_executor(task_type, builder).await;
    }

    /// Release session resources. Mirrors java `releaseSession(sessionId)`:
    /// unsubscribe the controller's event queue for this (agent, session) pair
    /// and clear the session's persisted state via the default checkpointer.
    pub async fn release_session(&self, session_id: &str) {
        self.controller
            .event_queue()
            .unsubscribe(self.card.id(), session_id)
            .await;
        let cp = get_default_checkpointer();
        if let Err(e) = cp.release(session_id).await {
            log::warn!(
                "release_session({}): checkpointer release failed: {}",
                session_id,
                e.message()
            );
        }
    }

    /// Convert a `Session` to an `AgentSessionApi`. Mirrors java
    /// `toAgentSession(session)`: if the session is already an
    /// `AgentSessionApi`, return it as-is; otherwise build a fresh one bound
    /// to this agent's card.
    ///
    /// **Documented divergence:** java's `session instanceof AgentSessionApi`
    /// upcast is dynamic (the session may BE an `AgentSessionApi`). Rust's
    /// `Session` is a concrete struct (not a trait object), so a plain
    /// `Session` is never already-an-`AgentSessionApi`; this always builds a
    /// fresh `AgentSessionApi` from the session id + card. Returned as
    /// `Arc<AgentSessionApi>` (the java return type) - note the rust
    /// `Controller::invoke` consumes a `Session` directly, so in rust this
    /// façade is built for parity/host use rather than for the controller's
    /// own invoke path.
    pub fn to_agent_session(&self, session: &Session) -> Arc<AgentSessionApi> {
        let envs: Option<&HashMap<String, serde_json::Value>> = None;
        // Bridge the agent's `single_agent::agent_card::AgentCard` (a struct) to the
        // session layer's `session::agent_session::AgentCard` (an enum wrapping
        // `BaseCard`). The agent card flattens its `BaseCard` via `#[serde(flatten)]`,
        // so the identity (id/name/description) is the `base` field.
        let session_card = crate::session::agent_session::AgentCard::Base(self.card.base.clone());
        let asa = AgentSessionApi::create(Some(session.get_session_id()), envs, session_card);
        Arc::new(asa)
    }

    /// Apply a new configuration. Mirrors java `configure(Object config)`.
    /// Inherent entrypoint; the [`BaseAgent::configure`] trait method
    /// delegates here (the trait method is the `Box<dyn BaseAgent>` dispatch
    /// path; the inherent is the concrete-typed path).
    ///
    /// Accepts a `serde_json::Value` that is either a serialized
    /// [`ControllerConfig`] (object) or a partial config map. The value is
    /// deserialized into `ControllerConfig` (java `instanceof ControllerConfig`
    /// / `Map` — rust unifies both as JSON since a `ControllerConfig` IS a
    /// map-shaped object). The merged config is stored on this agent and
    /// propagated to the controller's components.
    ///
    /// **Documented divergence:** java calls `controller.setConfig(this.config)`
    /// which updates the controller's own `config` field. The rust `Controller`
    /// is behind an `Arc` (shared, no `&mut`), so the controller's stored
    /// `config` field is NOT updated here; only the components that expose
    /// `set_config(&self)` (task_manager / event_queue / task_scheduler, each
    /// `Arc<...>` with interior mutability) are updated — which is where the
    /// load-bearing runtime behavior reacts to config changes. A future
    /// `Arc<Mutex<Controller>>` or rebuild-on-configure variant would also push
    /// the config into the controller itself.
    pub async fn apply_config(&mut self, config: serde_json::Value) -> Result<(), BaseError> {
        let merged: ControllerConfig = if config.is_null() {
            self.config.clone()
        } else {
            serde_json::from_value(config).map_err(|e| {
                build_error(
                    StatusCode::AgentControllerRuntimeError,
                    format!("Failed to merge ControllerConfig from value: {}", e),
                )
            })?
        };
        self.config = merged.clone();
        // Propagate to the components reachable through the Arc<Controller>.
        // Each component's `set_config(&self)` is async with interior mutability.
        self.controller
            .task_manager()
            .set_config(merged.clone())
            .await;
        self.controller
            .event_queue()
            .set_config(merged.clone())
            .await;
        self.controller.task_scheduler().set_config(merged).await;
        Ok(())
    }
}

#[async_trait]
impl BaseAgent for ControllerAgent {
    fn card(&self) -> &AgentCard {
        &self.card
    }

    fn ability_manager(&self) -> &BaseAbilityManager {
        // ControllerAgent uses Arc<Mutex<BaseAbilityManager>> — not directly accessible
        // as a simple reference. Callers should use controller.ability_manager() instead.
        // This method is required by BaseAgent trait but not practical for ControllerAgent.
        panic!("ControllerAgent.ability_manager() not supported — use controller().ability_manager() instead");
    }

    fn ability_manager_mut(&mut self) -> &mut BaseAbilityManager {
        panic!("ControllerAgent.ability_manager_mut() not supported — use controller().ability_manager() instead");
    }

    fn prompt_builder(&self) -> &SystemPromptBuilder {
        panic!("ControllerAgent does not use SystemPromptBuilder");
    }

    fn prompt_builder_mut(&mut self) -> &mut SystemPromptBuilder {
        panic!("ControllerAgent does not use SystemPromptBuilder");
    }

    async fn register_rail(
        &mut self,
        _rail: Box<dyn crate::single_agent::rail::AgentRail>,
    ) -> Result<(), BaseError> {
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
        self: Box<Self>,
        _inputs: serde_json::Value,
        _session: Option<Session>,
    ) -> Pin<Box<dyn Stream<Item = OutputSchema> + Send>> {
        // ControllerAgent streaming goes through `controller().stream()`,
        // which returns `(Vec<ControllerOutputChunk>, Session)` - a different
        // shape than the BaseAgent stream channel. The BaseAgent::stream
        // trait method is retained for trait completeness; ControllerAgent
        // callers should use `controller().stream()` directly. This drops the
        // owned agent and returns an empty stream.
        drop(self);
        Box::pin(futures::stream::empty())
    }

    // -- Step-2 trait overrides (java concrete methods on BaseAgent) --

    /// Apply a configuration. Mirrors java `configure(Object config)`. The
    /// `BaseAgent` default is a no-op; this override performs the real merge +
    /// component propagation by delegating to the inherent
    /// [`ControllerAgent::apply_config`] (which holds the actual logic, kept
    /// off the trait so a concrete `ControllerAgent` caller can `.await` it
    /// without the `#[async_trait]` boxing overhead).
    async fn configure(&mut self, config: serde_json::Value) -> Result<(), BaseError> {
        self.apply_config(config).await
    }

    /// Get the current config as JSON. Mirrors java `getConfig()`. Serializes
    /// the stored `ControllerConfig` snapshot.
    fn get_config(&self) -> serde_json::Value {
        serde_json::to_value(&self.config).unwrap_or(serde_json::Value::Null)
    }
}

/// Mirrors Java `agent instanceof ControllerAgent` for the rail subsystem
/// (Java `InFlightDelegationRailSupport.resolveControllerConfig` has a
/// `ControllerAgent` branch).
impl crate::single_agent::rail::AgentRef for ControllerAgent {
    fn as_controller_agent(&self) -> Option<&ControllerAgent> {
        Some(self)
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
        let ability_mgr = BaseAbilityManager::new();
        let ctx_engine = ContextEngine::new(
            crate::context_engine::context_engine_config::ContextEngineConfig::default(),
        );
        let agent = ControllerAgent::with_components(card, config, ability_mgr, ctx_engine);
        assert_eq!(agent.card().id(), "pc1");
    }

    #[tokio::test]
    async fn configure_merges_config_value() {
        let card = AgentCard::new("nav1", "NavigationAgent", "");
        let mut agent = ControllerAgent::new(card, ControllerConfig::default());
        // Apply a partial config map (java `Map` shape) — set max_concurrent_tasks.
        let patch = serde_json::json!({"max_concurrent_tasks": 7});
        agent.apply_config(patch).await.unwrap();
        assert_eq!(agent.config().max_concurrent_tasks, 7);
    }

    #[tokio::test]
    async fn configure_rejects_invalid_value() {
        let card = AgentCard::new("nav1", "NavigationAgent", "");
        let mut agent = ControllerAgent::new(card, ControllerConfig::default());
        // A non-object value cannot deserialize into ControllerConfig.
        let res = agent.apply_config(serde_json::json!("not-an-object")).await;
        assert!(res.is_err());
    }

    #[tokio::test]
    async fn release_session_runs_without_panic() {
        // release_session unsubscribes the event queue (no-op for an unknown
        // session id) and calls Runner::release (also a no-op for unknown).
        let card = AgentCard::new("nav1", "NavigationAgent", "");
        let agent = ControllerAgent::new(card, ControllerConfig::default());
        // Should not panic / hang.
        agent.release_session("no-such-session").await;
    }

    #[test]
    fn to_agent_session_binds_card_and_session_id() {
        let card = AgentCard::new("nav1", "NavigationAgent", "");
        let agent = ControllerAgent::new(card, ControllerConfig::default());
        let session = create_agent_session(Some("conv-1"), Some("nav1"));
        let asa = agent.to_agent_session(&session);
        assert_eq!(asa.session_id(), "conv-1");
    }
}
