use async_trait::async_trait;
use futures::Stream;
use std::pin::Pin;

use crate::common::exception::BaseError;
use crate::session::stream::OutputSchema;
use crate::session::session::Session;
use crate::single_agent::ability::AbilityManager;
use crate::single_agent::card::AgentCard;
use crate::single_agent::prompt_builder::SystemPromptBuilder;
use crate::single_agent::rail::AgentRail;

/// Base agent trait — the core interface for all agents.
#[async_trait]
pub trait BaseAgent: Send + Sync {
    fn card(&self) -> &AgentCard;
    fn ability_manager(&self) -> &AbilityManager;
    fn ability_manager_mut(&mut self) -> &mut AbilityManager;
    fn prompt_builder(&self) -> &SystemPromptBuilder;
    fn prompt_builder_mut(&mut self) -> &mut SystemPromptBuilder;

    /// Register a rail (lifecycle hook).
    async fn register_rail(&mut self, rail: Box<dyn AgentRail>) -> Result<(), BaseError>;

    /// Batch execution — invoke the agent.
    async fn invoke(
        &mut self,
        inputs: serde_json::Value,
        session: Option<Session>,
    ) -> Result<serde_json::Value, BaseError>;

    /// Streaming execution — stream agent output.
    fn stream(
        &mut self,
        inputs: serde_json::Value,
        session: Option<Session>,
    ) -> Pin<Box<dyn Stream<Item = OutputSchema> + Send>>;
}
