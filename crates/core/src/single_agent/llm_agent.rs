//! Python application LLMAgent: controller execution plus shared memory writes.

use std::pin::Pin;
use std::sync::Arc;

use async_trait::async_trait;
use futures::Stream;
use serde_json::Value;

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::memory::long_term::LongTermMemory;
use crate::models::Model;
use crate::session::session::{create_agent_session, Session};
use crate::session::stream::OutputSchema;
use crate::single_agent::ability::BaseAbilityManager;
use crate::single_agent::agent_callback_manager::{AgentCallback, AgentCallbackManager};
use crate::single_agent::agent_card::AgentCard;
use crate::single_agent::base::BaseAgent;
use crate::single_agent::llm_agent_config::{LLMAgentConfig, LLMWorkflowSchema};
use crate::single_agent::llm_controller::{LLMAgentWorkflow, LLMController};
use crate::single_agent::prompt_builder::SystemPromptBuilder;
use crate::single_agent::rail::{
    AgentCallbackContext, AgentCallbackEvent, AgentRail, LLMAgentMemoryRail,
};
use crate::tools::Tool;

/// An application agent with Python-compatible planning and long-term memory.
///
/// Memory is disabled by default. Inject an initialized engine with
/// [`Self::set_memory`] or register an [`LLMAgentMemoryRail`]. The agent and
/// its controller share that engine. `invoke` schedules writes in
/// the background; [`Self::wait_for_memory`] is an explicit durability barrier.
pub struct LLMAgent {
    card: AgentCard,
    controller: LLMController,
}

impl LLMAgent {
    pub fn new(config: LLMAgentConfig) -> Result<Self, BaseError> {
        config.validate()?;
        let card = AgentCard::new(&config.id, &config.id, &config.description);
        let controller = LLMController::new(config);
        Ok(Self { card, controller })
    }

    pub fn config(&self) -> &LLMAgentConfig {
        self.controller.config()
    }
    pub fn controller(&self) -> &LLMController {
        &self.controller
    }
    pub fn controller_mut(&mut self) -> &mut LLMController {
        &mut self.controller
    }
    /// The explicitly installed engine, or `None` when memory is disabled.
    pub fn memory(&self) -> Option<&Arc<LongTermMemory>> {
        self.controller.memory().map(|memory| memory.engine())
    }

    /// Enable memory using the caller's initialized engine. Replaces any
    /// previously installed memory rail without recreating stores or models.
    pub fn set_memory(&mut self, memory: Arc<LongTermMemory>) -> &mut Self {
        self.controller.set_memory(memory);
        self
    }

    /// Disable automatic recall and writes. Previously scheduled writes remain
    /// available through [`Self::wait_for_memory`].
    pub fn clear_memory(&mut self) {
        self.controller.clear_memory();
    }

    pub fn set_model(&mut self, model: Model) {
        self.controller.set_model(model);
    }

    pub fn set_prompt_template(&mut self, template: Vec<Value>) {
        self.controller.set_llm_controller_prompt_template(template);
    }

    pub fn configure(&mut self, config: LLMAgentConfig) -> Result<(), BaseError> {
        config.validate()?;
        self.controller.configure(config.clone())?;
        self.card = AgentCard::new(&config.id, &config.id, &config.description);
        Ok(())
    }

    pub fn register_tool(&mut self, tool: Arc<dyn Tool>) -> Result<(), BaseError> {
        self.controller.ability_manager_mut().add_tool(tool);
        Ok(())
    }

    pub fn add_tools(
        &mut self,
        tools: impl IntoIterator<Item = Arc<dyn Tool>>,
    ) -> Result<(), BaseError> {
        for tool in tools {
            self.register_tool(tool)?;
        }
        Ok(())
    }

    pub fn remove_tool(&mut self, name: &str) -> bool {
        self.controller.remove_tool(name)
    }

    pub fn register_workflow(
        &mut self,
        schema: LLMWorkflowSchema,
        workflow: Arc<dyn LLMAgentWorkflow>,
    ) {
        self.controller.register_workflow(schema, workflow);
    }

    pub fn add_workflows(
        &mut self,
        workflows: impl IntoIterator<Item = (LLMWorkflowSchema, Arc<dyn LLMAgentWorkflow>)>,
    ) {
        for (schema, workflow) in workflows {
            self.register_workflow(schema, workflow);
        }
    }

    pub fn remove_workflow(&mut self, name: &str) -> bool {
        self.controller.remove_workflow(name)
    }

    #[cfg(feature = "workflow")]
    pub fn register_native_workflow(
        &mut self,
        schema: LLMWorkflowSchema,
        workflow: Arc<tokio::sync::Mutex<crate::workflow::Workflow>>,
    ) {
        self.controller.register_native_workflow(schema, workflow);
    }

    /// The active memory rail. `set_memory` installs one automatically.
    pub fn memory_rail(&self) -> Option<&LLMAgentMemoryRail> {
        self.controller.memory_rail()
    }

    /// Replace the memory lifecycle with a dedicated rail. Pending writes on
    /// the previous rail remain included in `wait_for_memory`.
    pub fn set_memory_rail(&mut self, rail: LLMAgentMemoryRail) -> &mut Self {
        self.controller.set_memory_rail(rail);
        self
    }

    /// Wait for all writes, including replaced rails. Safe to cancel and await again.
    pub async fn wait_for_memory(&mut self) -> Result<(), BaseError> {
        self.controller.wait_for_memory().await
    }

    async fn execute(&mut self, inputs: Value, session: &mut Session) -> Result<Value, BaseError> {
        self.controller.invoke(inputs, session).await
    }
}

#[async_trait]
impl BaseAgent for LLMAgent {
    fn card(&self) -> &AgentCard {
        &self.card
    }
    fn ability_manager(&self) -> &BaseAbilityManager {
        self.controller.ability_manager()
    }
    fn ability_manager_mut(&mut self) -> &mut BaseAbilityManager {
        self.controller.ability_manager_mut()
    }
    fn prompt_builder(&self) -> &SystemPromptBuilder {
        self.controller.prompt_builder()
    }
    fn prompt_builder_mut(&mut self) -> &mut SystemPromptBuilder {
        self.controller.prompt_builder_mut()
    }
    fn agent_callback_manager(&self) -> &AgentCallbackManager {
        self.controller.callback_manager()
    }
    fn agent_callback_manager_mut(&mut self) -> &mut AgentCallbackManager {
        self.controller.callback_manager_mut()
    }

    async fn configure(&mut self, config: Value) -> Result<(), BaseError> {
        let config = serde_json::from_value(config).map_err(|error| {
            build_error(
                StatusCode::ConfigError,
                format!("invalid LLMAgentConfig: {error}"),
            )
        })?;
        LLMAgent::configure(self, config)
    }

    fn get_config(&self) -> Value {
        serde_json::to_value(self.config()).unwrap_or(Value::Null)
    }

    async fn register_rail(&mut self, rail: Box<dyn AgentRail>) -> Result<(), BaseError> {
        self.controller.register_rail(rail).await
    }

    fn register_callback(
        &mut self,
        event: AgentCallbackEvent,
        callback: Arc<dyn AgentCallback>,
        priority: i32,
    ) {
        self.controller
            .callback_manager_mut()
            .register_callback(event, callback, priority);
    }

    async fn unregister_rail(&mut self, rail: &dyn AgentRail) -> Result<(), BaseError> {
        self.controller.unregister_rail(rail).await
    }

    fn fire_callback_event<'a, 'b>(
        &'b self,
        event: AgentCallbackEvent,
        context: &'b mut AgentCallbackContext<'a>,
    ) -> Pin<Box<dyn std::future::Future<Output = ()> + Send + 'b>>
    where
        'a: 'b,
    {
        Box::pin(self.controller.callback_manager().execute(event, context))
    }

    async fn invoke(
        &mut self,
        inputs: Value,
        session: Option<Session>,
    ) -> Result<Value, BaseError> {
        let owns_session = session.is_none();
        let id = inputs
            .get("conversation_id")
            .and_then(Value::as_str)
            .unwrap_or("default_session");
        let mut session =
            session.unwrap_or_else(|| create_agent_session(Some(id), Some(self.card.id())));
        if owns_session {
            session.pre_run(Some(inputs.clone())).await?;
        }
        // The controller streams in both modes, as Python does. Batch callers
        // drain those frames concurrently so long responses cannot fill mpsc.
        let drain = if owns_session {
            session
                .take_stream_rx()
                .map(|mut rx| tokio::spawn(async move { while rx.recv().await.is_some() {} }))
        } else {
            None
        };
        let result = self.execute(inputs.clone(), &mut session).await;
        let cleanup = if owns_session {
            session.post_run().await
        } else {
            Ok(())
        };
        if let Some(drain) = drain {
            drain.abort();
        }
        cleanup?;
        result
    }

    fn stream(
        mut self: Box<Self>,
        inputs: Value,
        session: Option<Session>,
    ) -> Pin<Box<dyn Stream<Item = OutputSchema> + Send>> {
        Box::pin(async_stream::stream! {
            let owns_session = session.is_none();
            let id = inputs.get("conversation_id").and_then(Value::as_str).unwrap_or("default_session");
            let mut session = session.unwrap_or_else(|| create_agent_session(Some(id), Some(self.card.id())));
            if owns_session {
                if let Err(error) = session.pre_run(Some(inputs.clone())).await {
                    yield OutputSchema::error(&error.to_string());
                    return;
                }
            }
            // External sessions own their stream even when their private
            // receiver has not yet been taken (e.g. a parent/shared emitter).
            let receiver = if owns_session { session.take_stream_rx() } else { None };
            if let Some(mut receiver) = receiver {
                let worker = tokio::spawn(async move {
                    let result = self.execute(inputs.clone(), &mut session).await;
                    if result.is_ok() {
                        let _ = self.wait_for_memory().await;
                    } else if let Err(error) = &result {
                        let _ = session.write_stream(OutputSchema::error(&error.to_string())).await;
                    }
                    session.post_run().await
                });
                while let Some(chunk) = receiver.recv().await {
                    if chunk.type_ == "end_frame" { break; }
                    yield chunk;
                }
                match worker.await {
                    Ok(Ok(())) => {}
                    Ok(Err(error)) => yield OutputSchema::error(&error.to_string()),
                    Err(error) => yield OutputSchema::error(&error.to_string()),
                }
            } else {
                // A parent owns the session's receiver; controller chunks go
                // there, and this iterator supplies only its final result.
                match self.execute(inputs.clone(), &mut session).await {
                    Ok(result) => {
                        let _ = self.wait_for_memory().await;
                        if let Value::Array(items) = result {
                            for item in items {
                                if let Ok(chunk) = serde_json::from_value::<OutputSchema>(item) { yield chunk; }
                            }
                        } else { yield OutputSchema::new("answer", 0, result); }
                    }
                    Err(error) => yield OutputSchema::error(&error.to_string()),
                }
            }
        })
    }
}

/// Build an agent and register its workflows and tools (Python factory equivalent).
/// Rust workflows are paired with their public schema explicitly.
pub fn create_llm_agent(
    config: LLMAgentConfig,
    workflows: Vec<(LLMWorkflowSchema, Arc<dyn LLMAgentWorkflow>)>,
    tools: Vec<Arc<dyn Tool>>,
) -> Result<LLMAgent, BaseError> {
    let mut agent = LLMAgent::new(config)?;
    agent.add_workflows(workflows);
    agent.add_tools(tools)?;
    Ok(agent)
}
