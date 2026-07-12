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

    /// Streaming execution - stream agent output.
    ///
    /// Consumes the agent (`self: Box<Self>`) so the implementation can move
    /// the owned agent into a worker task that drives the streaming loop. This
    /// mirrors how the JNI/PyO3 bindings stream: they own the agent (there via
    /// `Arc<Mutex<>>`; here via `Box`) and spawn a task that runs the
    /// type-specific streaming loop, writing `OutputSchema` chunks into the
    /// session's stream channel while the caller drains the receiver. The
    /// receiver type `Box<Self>` is object-safe, so this remains callable on a
    /// `Box<dyn BaseAgent>`.
    fn stream(
        self: Box<Self>,
        inputs: serde_json::Value,
        session: Option<Session>,
    ) -> Pin<Box<dyn Stream<Item = OutputSchema> + Send>>;
}
