//! Python-compatible LLM controller: plan, execute sequentially, and replan.
//!
//! Unlike `ReActAgent`, this controller preserves the legacy Python task and
//! workflow interruption protocol, including resumptions that bypass the model.

use std::collections::HashMap;
use std::sync::Arc;

use async_trait::async_trait;
use futures::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::common::constants::{TaskType, INTERACTION};
use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::context::context_engine::ContextEngine;
use crate::context::context_engine_config::ContextEngineConfig;
use crate::context::model_context::ModelContext;
use crate::models::chunk::AssistantMessageChunk;
use crate::models::message::{AssistantMessage, BaseMessage};
use crate::models::model::Model;
use crate::models::tool_call::ToolCall;
use crate::session::interaction::InteractiveInput;
use crate::session::session::Session;
use crate::session::session_api::SessionApi;
use crate::session::stream::OutputSchema;
use crate::single_agent::ability::{AbilityManager, BaseAbilityManager};
use crate::single_agent::agent_callback_manager::AgentCallbackManager;
use crate::single_agent::llm_agent_config::{LLMAgentConfig, LLMWorkflowSchema};
use crate::single_agent::llm_agent_memory::LLMAgentMemory;
use crate::single_agent::prompt_builder::SystemPromptBuilder;
use crate::single_agent::rail::{
    AgentCallbackContext, AgentCallbackEvent, AgentRail, AgentRef, LLMAgentMemoryRail,
};
use crate::tools::tool_info::ToolInfo;

/// An executable task created from one model tool call.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LLMTask {
    pub task_id: String,
    pub task_type: TaskType,
    pub target_name: String,
    pub target_id: String,
    pub arguments: Value,
    #[serde(default)]
    pub interrupted: bool,
}

/// Complete continuation saved in the session when a workflow asks for input.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskInterruptionState {
    pub ai_message: AssistantMessage,
    pub remaining_tasks: Vec<LLMTask>,
    pub component_ids: Vec<String>,
    pub iteration: usize,
}

/// Workflow execution outcome. `stream_data` contains interaction requests
/// when interrupted, and optional workflow output frames on completion.
#[derive(Debug, Clone)]
pub struct LLMWorkflowOutput {
    pub output: Value,
    pub interrupted: bool,
    pub stream_data: Vec<OutputSchema>,
}

impl LLMWorkflowOutput {
    pub fn completed(output: Value) -> Self {
        Self {
            output,
            interrupted: false,
            stream_data: Vec::new(),
        }
    }

    pub fn interrupted(stream_data: Vec<OutputSchema>) -> Self {
        Self {
            output: serde_json::to_value(&stream_data).unwrap_or(Value::Null),
            interrupted: true,
            stream_data,
        }
    }
}

/// Workflow runner contract. A host can bind its runner without changing the
/// controller's task scheduling or the Python-compatible continuation format.
#[async_trait]
pub trait LLMAgentWorkflow: Send + Sync {
    async fn execute(
        &self,
        inputs: Value,
        session: &Session,
    ) -> Result<LLMWorkflowOutput, BaseError>;
}

/// Controller used by `LLMAgent` and directly by callers needing task control.
pub struct LLMController {
    config: LLMAgentConfig,
    context_engine: ContextEngine,
    ability_manager: BaseAbilityManager,
    callback_manager: AgentCallbackManager,
    prompt_builder: SystemPromptBuilder,
    model: Option<Model>,
    memory_rail: Option<LLMAgentMemoryRail>,
    memory_rail_key: Option<usize>,
    retired_memory_rails: Vec<LLMAgentMemoryRail>,
    memory_error: Option<BaseError>,
    workflows: HashMap<String, Arc<dyn LLMAgentWorkflow>>,
}

impl AgentRef for LLMController {}

impl LLMController {
    pub fn new(config: LLMAgentConfig) -> Self {
        Self::with_context_engine(config, ContextEngine::new(ContextEngineConfig::default()))
    }

    pub fn with_context_engine(config: LLMAgentConfig, context_engine: ContextEngine) -> Self {
        let mut ability_manager = BaseAbilityManager::new();
        ability_manager.inject_host_tool_call_id(false);
        Self {
            callback_manager: AgentCallbackManager::new(&config.id),
            config,
            context_engine,
            ability_manager,
            prompt_builder: SystemPromptBuilder::new(),
            model: None,
            memory_rail: None,
            memory_rail_key: None,
            retired_memory_rails: Vec::new(),
            memory_error: None,
            workflows: HashMap::new(),
        }
    }

    pub fn config(&self) -> &LLMAgentConfig {
        &self.config
    }
    pub fn configure(&mut self, config: LLMAgentConfig) -> Result<(), BaseError> {
        config.validate()?;
        self.config = config;
        self.model = None;
        Ok(())
    }
    pub fn set_model(&mut self, model: Model) -> &mut Self {
        self.model = Some(model);
        self
    }
    /// Enable memory with an initialized `Arc<LongTermMemory>` or an existing
    /// `Arc<LLMAgentMemory>` adapter. Both install the same memory lifecycle.
    pub fn set_memory(&mut self, memory: impl Into<LLMAgentMemoryRail>) -> &mut Self {
        self.set_memory_rail(memory.into())
    }
    pub fn memory(&self) -> Option<&Arc<LLMAgentMemory>> {
        self.memory_rail.as_ref().map(LLMAgentMemoryRail::memory)
    }

    pub fn memory_rail(&self) -> Option<&LLMAgentMemoryRail> {
        self.memory_rail.as_ref()
    }

    /// Install exactly one application-memory rail. Replaced rails keep their
    /// pending jobs and diagnostic errors until the next durability barrier.
    pub fn set_memory_rail(&mut self, rail: LLMAgentMemoryRail) -> &mut Self {
        self.install_memory_rail(rail.clone(), Box::new(rail));
        self
    }

    fn install_memory_rail(&mut self, rail: LLMAgentMemoryRail, mut boxed: Box<dyn AgentRail>) {
        self.clear_memory();
        boxed.init(self);
        let registered = self.callback_manager.register_rail(boxed);
        self.memory_rail_key = Some(registered as *const dyn AgentRail as *const () as usize);
        self.memory_rail = Some(rail);
    }

    /// Disable automatic memory while retaining pending writes for the barrier.
    pub fn clear_memory(&mut self) {
        if let Some(key) = self.memory_rail_key.take() {
            if let Some(mut old) = self.callback_manager.unregister_rail_by_key(key) {
                old.uninit(self);
            }
        }
        self.retire_memory_rail();
    }

    fn retire_memory_rail(&mut self) {
        if let Some(old) = self.memory_rail.take() {
            if old.has_pending_memory() {
                self.retired_memory_rails.push(old);
            }
        }
    }

    pub async fn wait_for_memory(&mut self) -> Result<(), BaseError> {
        while let Some(rail) = self.retired_memory_rails.last() {
            let result = rail.wait_for_memory().await;
            self.retired_memory_rails.pop();
            if self.memory_error.is_none() {
                self.memory_error = result.err();
            }
        }
        if let Some(rail) = &self.memory_rail {
            let result = rail.wait_for_memory().await;
            if self.memory_error.is_none() {
                self.memory_error = result.err();
            }
        }
        self.memory_error.take().map_or(Ok(()), Err)
    }
    pub fn ability_manager(&self) -> &BaseAbilityManager {
        &self.ability_manager
    }
    pub fn ability_manager_mut(&mut self) -> &mut BaseAbilityManager {
        &mut self.ability_manager
    }
    pub fn context_engine(&self) -> &ContextEngine {
        &self.context_engine
    }
    pub fn context_engine_mut(&mut self) -> &mut ContextEngine {
        &mut self.context_engine
    }
    pub fn callback_manager(&self) -> &AgentCallbackManager {
        &self.callback_manager
    }
    pub fn callback_manager_mut(&mut self) -> &mut AgentCallbackManager {
        &mut self.callback_manager
    }
    pub fn prompt_builder(&self) -> &SystemPromptBuilder {
        &self.prompt_builder
    }
    pub fn prompt_builder_mut(&mut self) -> &mut SystemPromptBuilder {
        &mut self.prompt_builder
    }

    pub fn set_llm_controller_prompt_template(&mut self, template: Vec<Value>) {
        self.config.prompt_template = template;
    }

    pub async fn register_rail(&mut self, mut rail: Box<dyn AgentRail>) -> Result<(), BaseError> {
        if let Some(memory_rail) = rail.as_llm_agent_memory_rail().cloned() {
            self.install_memory_rail(memory_rail, rail);
            return Ok(());
        }
        rail.init(self);
        for card in rail.tools() {
            self.ability_manager.add(card);
        }
        for tool in rail.tool_instances() {
            self.ability_manager.add_tool(tool);
        }
        for section in rail.prompt_sections() {
            self.prompt_builder.add_section(section);
        }
        self.callback_manager.register_rail(rail);
        Ok(())
    }

    pub async fn unregister_rail(&mut self, rail: &dyn AgentRail) -> Result<(), BaseError> {
        if let Some(mut removed) = self.callback_manager.unregister_rail(rail) {
            if removed.as_llm_agent_memory_rail().is_some() {
                self.memory_rail_key = None;
                self.retire_memory_rail();
            }
            for card in removed.tools() {
                self.ability_manager.remove(card.name());
            }
            for tool in removed.tool_instances() {
                self.ability_manager.remove(tool.card().name());
            }
            for section in removed.prompt_sections() {
                self.prompt_builder.remove_section(&section.name);
            }
            removed.uninit(self);
        }
        Ok(())
    }

    pub fn register_workflow(
        &mut self,
        schema: LLMWorkflowSchema,
        workflow: Arc<dyn LLMAgentWorkflow>,
    ) {
        let key = workflow_key(&schema);
        self.workflows.insert(key, workflow);
        if let Some(existing) = self
            .config
            .workflows
            .iter_mut()
            .find(|item| item.name == schema.name)
        {
            *existing = schema;
        } else {
            self.config.workflows.push(schema);
        }
    }

    pub fn remove_workflow(&mut self, name: &str) -> bool {
        let keys: Vec<String> = self
            .config
            .workflows
            .iter()
            .filter(|schema| schema.name == name)
            .map(workflow_key)
            .collect();
        let removed = !keys.is_empty();
        for key in keys {
            self.workflows.remove(&key);
        }
        self.config.workflows.retain(|schema| schema.name != name);
        removed
    }

    pub fn remove_tool(&mut self, name: &str) -> bool {
        let registered = self
            .ability_manager
            .list_tool_info()
            .iter()
            .any(|tool| tool.name == name);
        let configured = self.config.tools.iter().any(|tool| tool.name == name)
            || self.config.plugins.iter().any(|plugin| plugin.name == name);
        self.ability_manager.remove(name);
        self.config.tools.retain(|tool| tool.name != name);
        self.config.plugins.retain(|plugin| plugin.name != name);
        registered || configured
    }

    /// Bind the Rust workflow engine directly, including its persistent
    /// interactive-input resume support.
    #[cfg(feature = "workflow")]
    pub fn register_native_workflow(
        &mut self,
        schema: LLMWorkflowSchema,
        workflow: Arc<tokio::sync::Mutex<crate::workflow::Workflow>>,
    ) {
        self.register_workflow(
            schema,
            Arc::new(NativeWorkflow {
                workflow,
                sessions: tokio::sync::Mutex::new(HashMap::new()),
            }),
        );
    }

    /// Batch and streaming calls intentionally use the same model streaming
    /// path, as Python's `_call_llm_get_output` does in both modes.
    pub async fn invoke(
        &mut self,
        inputs: Value,
        session: &mut Session,
    ) -> Result<Value, BaseError> {
        self.config.validate()?;
        let mut callback = AgentCallbackContext::new();
        callback.config = serde_json::to_value(&self.config).ok();
        let memory_invocation = self.memory_rail.as_ref().map(|rail| {
            rail.invocation(
                query_text(&inputs),
                inputs
                    .get("query")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                inputs
                    .get("user_id")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
                self.config.memory_scope_id.clone(),
                session.get_session_id().to_owned(),
                self.config.agent_memory_config.clone(),
            )
        });
        callback.invocation_state = memory_invocation
            .as_ref()
            .map(|state| state.clone() as Arc<_>);
        callback.inputs = json!({
            "query": query_value(&inputs).as_str(),
            "query_payload": query_value(&inputs),
            "conversation_id": session.get_session_id(),
            "user_id": inputs.get("user_id"),
            "result": null
        });
        self.callback_manager
            .execute(AgentCallbackEvent::BeforeInvoke, &mut callback)
            .await;
        if let Some(finish) = callback.consume_force_finish() {
            if let Some(state) = &memory_invocation {
                state.commit_result(&finish.result);
            }
            return Ok(finish.result);
        }
        let memory_fields = match &memory_invocation {
            Some(state) => state.take_fields()?,
            None => Map::new(),
        };

        let mut context = self.context_engine.recover_context(session).await?;
        let result = self
            .run(&inputs, memory_fields, session, &mut context)
            .await;
        // Save on failure as well: successful tools and workflow continuations
        // must survive a subsequent provider failure.
        self.context_engine
            .update_context(session.get_session_id(), context);
        let save_result = self.context_engine.save_contexts(session).await;
        let result = match result {
            Ok(value) => {
                save_result?;
                Ok(value)
            }
            Err(error) => Err(error),
        };
        if let Ok(value) = &result {
            callback.inputs["result"] = value.clone();
        }
        self.callback_manager
            .execute(AgentCallbackEvent::AfterInvoke, &mut callback)
            .await;
        let result = match (result, callback.consume_force_finish()) {
            (_, Some(finish)) => Ok(finish.result),
            (result, None) => result,
        };
        // A callback can replace the result or recover a failed invocation.
        // Commit only the exact successful value returned to the caller, after
        // every callback override has been resolved. The rail owns scheduling.
        if let (Some(state), Ok(value)) = (&memory_invocation, &result) {
            state.commit_result(value);
        }
        result
    }

    pub async fn invoke_stream(
        &mut self,
        inputs: Value,
        session: &mut Session,
    ) -> Result<Value, BaseError> {
        self.invoke(inputs, session).await
    }

    async fn run(
        &mut self,
        inputs: &Value,
        memory_fields: Map<String, Value>,
        session: &Session,
        context: &mut ModelContext,
    ) -> Result<Value, BaseError> {
        let query = query_value(inputs);
        if !context
            .get_messages()
            .last()
            .is_some_and(|last| last.role == "user" && last.content == query)
        {
            context.add_message(message("user", query.clone())).await;
        }
        // Snapshot prompt inputs and recalled memory once for this invocation.
        // Tool completion carries no new user query or identity; rebuilding
        // fields from that event would lose both memory and template values.
        // Keep this local so a later invocation always recalls for its own user.
        let fields = self.prepare_plan_fields(inputs, memory_fields);

        // An explicit node id identifies a saved continuation without asking
        // the model to rediscover the workflow.
        if let Some(interactive) = interactive_input(inputs) {
            if let Some(mut saved) =
                find_interrupted_by_nodes(session, interactive.user_inputs().keys())?
            {
                let iteration = saved.iteration.saturating_add(1);
                if iteration > self.config.constrain.max_iteration {
                    return final_answer("Maximum iteration reached", session).await;
                }
                if let Some(task) = saved.remaining_tasks.first_mut() {
                    task.arguments = interactive.to_value();
                    task.interrupted = true;
                }
                // The original call ids already have interruption responses.
                // Resume only unfinished tasks under fresh ids, so providers
                // never see duplicated calls or a second response to one id.
                let assistant =
                    resumed_assistant(saved.ai_message, &mut saved.remaining_tasks, None);
                context.add_message(assistant_base(&assistant)?).await;
                return self
                    .execute_loop(
                        &fields,
                        saved.remaining_tasks,
                        assistant,
                        iteration,
                        session,
                        context,
                    )
                    .await;
            }
        }

        let (mut tasks, mut assistant) = self.generate_plan(&fields, session, context).await?;
        if tasks.is_empty() {
            return final_answer(&assistant.content_str(), session).await;
        }
        let mut iteration = 1;
        if let Some(workflow_task) = tasks
            .iter()
            .find(|task| task.task_type == TaskType::Workflow)
        {
            if let Some(mut saved) = load_interruption(session, &workflow_task.target_id)? {
                iteration = saved.iteration.saturating_add(1);
                if iteration > self.config.constrain.max_iteration {
                    cancel_tasks(&tasks, "Maximum iteration reached", context).await;
                    return final_answer("Maximum iteration reached", session).await;
                }
                if let Some(task) = saved.remaining_tasks.first_mut() {
                    // Match the newly-generated assistant tool call id.
                    task.task_id = workflow_task.task_id.clone();
                    task.arguments = match interactive_input(inputs) {
                        Some(input) => input.to_value(),
                        None => query_resume_input(&saved.component_ids, query.clone())?,
                    };
                    task.interrupted = true;
                }
                tasks = saved.remaining_tasks;
                let first_id = tasks.first().map(|task| task.task_id.clone());
                assistant = resumed_assistant(assistant, &mut tasks, first_id);
                // generate_plan has just appended this message. Replace it
                // with the actual continuation queue, including saved tasks
                // the model did not need to regenerate.
                let mut messages = context.get_messages().to_vec();
                if let Some(last) = messages.last_mut() {
                    *last = assistant_base(&assistant)?;
                }
                context.set_messages(messages);
            }
        }
        self.execute_loop(&fields, tasks, assistant, iteration, session, context)
            .await
    }

    async fn execute_loop(
        &mut self,
        fields: &Map<String, Value>,
        mut tasks: Vec<LLMTask>,
        mut assistant: AssistantMessage,
        mut iteration: usize,
        session: &Session,
        context: &mut ModelContext,
    ) -> Result<Value, BaseError> {
        while !tasks.is_empty() && iteration <= self.config.constrain.max_iteration {
            for (index, task) in tasks.iter().enumerate() {
                match self.execute_task(task, session).await {
                    Ok(outcome) if outcome.interrupted => {
                        let saved = TaskInterruptionState {
                            ai_message: assistant.clone(),
                            remaining_tasks: tasks[index..].to_vec(),
                            component_ids: component_ids(&outcome.stream_data),
                            iteration,
                        };
                        save_interruption(session, &task.target_id, &saved)?;
                        // Every declared call needs a response before a new
                        // user turn. Later queued tasks remain saved, and are
                        // assigned fresh ids when the workflow resumes.
                        for pending in &tasks[index..] {
                            context
                                .add_message(tool_message(
                                    &pending.task_id,
                                    "[INTERRUPTED - Waiting for user input]",
                                ))
                                .await;
                        }
                        let first = first_interrupt(&outcome.stream_data);
                        for chunk in &first {
                            write_chunk(session, chunk.clone()).await?;
                        }
                        return Ok(serde_json::to_value(first).unwrap_or(Value::Null));
                    }
                    Ok(outcome) => {
                        if task.task_type == TaskType::Workflow {
                            clear_interruption(session, &task.target_id)?;
                            for chunk in outcome.stream_data {
                                write_chunk(session, chunk).await?;
                            }
                        }
                        let content = if task.task_type == TaskType::Plugin {
                            // Python stores a plugin TaskResult as the list of
                            // plugin_final frames (workflow results are unwrapped).
                            json!([OutputSchema::new(
                                "plugin_final",
                                0,
                                json!({"output":outcome.output,"result_type":"answer"})
                            )])
                        } else {
                            outcome.output
                        };
                        context
                            .add_message(tool_message(&task.task_id, &content.to_string()))
                            .await;
                    }
                    Err(error) => {
                        context
                            .add_message(tool_message(
                                &task.task_id,
                                &format!("[FAILED - {}]", error.message()),
                            ))
                            .await;
                        write_chunk(
                            session,
                            OutputSchema::new(
                                "final",
                                0,
                                json!({
                                    "error": true, "message": error.message(), "status": "failed"
                                }),
                            ),
                        )
                        .await?;
                    }
                }
            }
            // Reuse this invocation's original prompt fields and memory snapshot
            // while the tool results accumulate in conversation history.
            let (next_tasks, next_assistant) = self.generate_plan(fields, session, context).await?;
            if next_tasks.is_empty() {
                return final_answer(&next_assistant.content_str(), session).await;
            }
            if iteration == self.config.constrain.max_iteration {
                // Python performs this final replan even after the last
                // allowed task batch. Close every advertised call before
                // returning so a later user turn is a valid provider request.
                cancel_tasks(&next_tasks, "Maximum iteration reached", context).await;
                return final_answer("Maximum iteration reached", session).await;
            }
            tasks = next_tasks;
            assistant = next_assistant;
            iteration += 1;
        }
        final_answer("Maximum iteration reached", session).await
    }

    async fn execute_task(
        &self,
        task: &LLMTask,
        session: &Session,
    ) -> Result<LLMWorkflowOutput, BaseError> {
        if task.task_type == TaskType::Workflow {
            let workflow = self.workflows.get(&task.target_id).ok_or_else(|| {
                build_error(
                    StatusCode::AgentWorkflowExecutionError,
                    format!("Workflow not found: {}", task.target_id),
                )
            })?;
            return workflow.execute(task.arguments.clone(), session).await;
        }
        let call = ToolCall::new(
            &task.task_id,
            &task.target_name,
            &task.arguments.to_string(),
        );
        let result = self
            .ability_manager
            .execute_single_tool_call(&call, Some(session), Some(&self.config.id))
            .await
            .map_err(|error| error.inner)?;
        Ok(LLMWorkflowOutput::completed(result.result))
    }

    fn prepare_plan_fields(
        &self,
        inputs: &Value,
        memory_fields: Map<String, Value>,
    ) -> Map<String, Value> {
        let mut fields = match query_value(inputs) {
            Value::Object(map) => map,
            query => Map::from_iter([("query".to_string(), query)]),
        };
        fields.extend(memory_fields);
        fields
    }

    async fn generate_plan(
        &mut self,
        fields: &Map<String, Value>,
        session: &Session,
        context: &mut ModelContext,
    ) -> Result<(Vec<LLMTask>, AssistantMessage), BaseError> {
        let messages = self.format_messages(context, fields)?;
        let tools = self.tool_infos();
        if self.model.is_none() {
            self.model = Some(self.config.build_model()?);
        }
        let model = self.model.as_ref().expect("model initialized");
        let configured_model_name = self.config.model_name();
        let model_name = if configured_model_name.is_empty() {
            model.model_name().to_string()
        } else {
            configured_model_name
        };
        let mut callback = AgentCallbackContext::new();
        callback.config = serde_json::to_value(&self.config).ok();
        callback.inputs =
            json!({"messages": messages, "tools": tools, "model_context": null, "response": null});
        self.callback_manager
            .execute(AgentCallbackEvent::BeforeModelCall, &mut callback)
            .await;
        let effective_messages: Vec<BaseMessage> =
            serde_json::from_value(callback.inputs["messages"].clone()).map_err(|_| {
                build_error(
                    StatusCode::AgentControllerInvokeCallFailed,
                    "Invalid model rail messages",
                )
            })?;
        let effective_tools: Vec<ToolInfo> =
            serde_json::from_value(callback.inputs["tools"].clone()).map_err(|_| {
                build_error(
                    StatusCode::AgentControllerInvokeCallFailed,
                    "Invalid model rail tools",
                )
            })?;
        let mut stream = model.stream(
            &model_name,
            &effective_messages,
            if effective_tools.is_empty() {
                None
            } else {
                Some(&effective_tools)
            },
        );
        let mut accumulated: Option<AssistantMessageChunk> = None;
        let mut index = 0;
        while let Some(chunk) = stream.next().await {
            let chunk = match chunk {
                Ok(chunk) => chunk,
                Err(error) => {
                    callback.exception = Some("LLM streaming request failed".into());
                    self.callback_manager
                        .execute(AgentCallbackEvent::OnModelException, &mut callback)
                        .await;
                    return Err(error);
                }
            };
            if let Some(reasoning) = chunk
                .reasoning_content
                .as_deref()
                .filter(|value| !value.is_empty())
            {
                write_chunk(
                    session,
                    OutputSchema::new(
                        "llm_reasoning",
                        index,
                        json!({"output":reasoning,"result_type":"answer"}),
                    ),
                )
                .await?;
                index += 1;
            }
            if let Some(content) = chunk.content.as_deref().filter(|value| !value.is_empty()) {
                write_chunk(
                    session,
                    OutputSchema::new(
                        "llm_output",
                        index,
                        json!({"output":content,"result_type":"answer"}),
                    ),
                )
                .await?;
                index += 1;
            }
            match &mut accumulated {
                Some(current) => current.add(&chunk),
                None => accumulated = Some(chunk),
            }
        }
        let chunk = accumulated.ok_or_else(|| {
            build_error(
                StatusCode::AgentControllerInvokeCallFailed,
                "LLM returned empty response",
            )
        })?;
        let mut assistant = AssistantMessage::new(chunk.content.as_deref().unwrap_or(""));
        assistant.tool_calls = chunk.tool_calls;
        assistant.reasoning_content = chunk.reasoning_content;
        assistant.usage_metadata = chunk.usage_metadata;
        assistant.finish_reason = chunk.finish_reason;
        assistant.parser_content = chunk.parser_content;
        assistant.name = chunk.name;
        assistant.metadata = chunk.metadata;
        assistant.prompt_token_ids = chunk.prompt_token_ids;
        assistant.completion_token_ids = chunk.completion_token_ids;
        assistant.logprobs = chunk.logprobs;
        callback.inputs["response"] = serde_json::to_value(&assistant).unwrap_or(Value::Null);
        self.callback_manager
            .execute(AgentCallbackEvent::AfterModelCall, &mut callback)
            .await;
        assistant = serde_json::from_value(callback.inputs["response"].clone()).map_err(|_| {
            build_error(
                StatusCode::AgentControllerInvokeCallFailed,
                "Invalid model rail response",
            )
        })?;
        let tasks =
            self.create_tasks_from_tool_calls(assistant.tool_calls.as_deref().unwrap_or(&[]))?;
        context.add_message(assistant_base(&assistant)?).await;
        Ok((tasks, assistant))
    }

    pub fn create_tasks_from_tool_calls(
        &self,
        tool_calls: &[ToolCall],
    ) -> Result<Vec<LLMTask>, BaseError> {
        let mut tasks = Vec::new();
        for call in tool_calls {
            let name = normalize_tool_name(&call.name);
            let workflow = self
                .config
                .workflows
                .iter()
                .find(|schema| schema.name == name);
            let plugin = self.config.plugins.iter().any(|schema| schema.name == name)
                || self.config.tools.iter().any(|tool| tool.name == name)
                || self
                    .ability_manager
                    .list_tool_info()
                    .iter()
                    .any(|tool| tool.name == name);
            if workflow.is_none() && !plugin {
                // Reject the complete batch before its assistant message is
                // appended. Skipping one call would leave it unanswered when
                // known sibling calls trigger the next provider request.
                return Err(build_error(
                    StatusCode::AgentToolNotFound,
                    format!("Tool not found: {name}"),
                ));
            }
            let arguments = serde_json::from_str(&call.arguments).map_err(|_| {
                build_error(
                    StatusCode::AgentControllerToolExecutionProcessError,
                    format!("LLM-generated tool ({name}) arguments are invalid"),
                )
            })?;
            tasks.push(LLMTask {
                task_id: call.id.clone().unwrap_or_default(),
                task_type: if workflow.is_some() {
                    TaskType::Workflow
                } else {
                    TaskType::Plugin
                },
                target_name: name,
                target_id: workflow.map(workflow_key).unwrap_or_default(),
                arguments,
                interrupted: false,
            });
        }
        Ok(tasks)
    }

    fn tool_infos(&self) -> Vec<ToolInfo> {
        let mut infos = self.ability_manager.list_tool_info();
        for tool in &self.config.tools {
            merge_tool_info(&mut infos, tool.clone());
        }
        // Schema extraction through serde keeps the legacy JSON-schema field
        // shape compatible with both plugin and workflow configuration.
        for schema in self
            .config
            .plugins
            .iter()
            .map(|schema| serde_json::to_value(schema).unwrap_or(Value::Null))
            .chain(
                self.config
                    .workflows
                    .iter()
                    .map(|schema| serde_json::to_value(schema).unwrap_or(Value::Null)),
            )
        {
            let name = schema.get("name").and_then(Value::as_str).unwrap_or("");
            if name.is_empty() {
                continue;
            }
            let description = schema
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or("");
            let parameters = schema
                .get("inputs")
                .or_else(|| schema.get("parameters"))
                .map(legacy_parameters)
                .unwrap_or_else(|| json!({"type":"object","properties":{}}));
            merge_tool_info(&mut infos, ToolInfo::new(name, description, parameters));
        }
        infos.sort_by(|a, b| a.name.cmp(&b.name));
        infos
    }

    fn format_messages(
        &self,
        context: &ModelContext,
        fields: &Map<String, Value>,
    ) -> Result<Vec<BaseMessage>, BaseError> {
        let history = context.get_messages();
        let limit = self
            .config
            .constrain
            .reserved_max_chat_rounds
            .saturating_mul(2);
        // Python history[-0:] means the complete history.
        let mut start = if limit == 0 {
            0
        } else {
            history.len().saturating_sub(limit)
        };
        // A round limit can land inside a batch of tool results. Include its
        // initiating assistant rather than sending orphaned tool responses.
        if history
            .get(start)
            .is_some_and(|message| message.role == "tool")
        {
            let requested_start = start;
            while start > 0 && history[start].role == "tool" {
                start -= 1;
            }
            if history[start].role != "assistant"
                || history[start]
                    .tool_calls
                    .as_ref()
                    .map_or(true, Vec::is_empty)
            {
                // A context processor may already have removed the initiating
                // message; drop those orphaned results in that case.
                start = requested_start;
                while start < history.len() && history[start].role == "tool" {
                    start += 1;
                }
            }
        }
        let history = &history[start..];
        let mut messages = Vec::new();
        if !history
            .first()
            .is_some_and(|message| message.role == "system")
        {
            let template = crate::models::prompt::PromptTemplate::from_value(&Value::Array(
                self.config.prompt_template.clone(),
            ))?;
            messages.extend(
                template
                    .format(Some(&Value::Object(fields.clone())))?
                    .to_messages(),
            );
            let extra = self.prompt_builder.build();
            if !extra.is_empty() {
                messages.push(message("system", Value::String(extra)));
            }
        }
        messages.extend_from_slice(history);
        Ok(messages)
    }
}

fn workflow_key(schema: &LLMWorkflowSchema) -> String {
    format!("{}_{}", schema.id, schema.version)
}
fn normalize_tool_name(name: &str) -> String {
    let trimmed = name.trim();
    trimmed
        .strip_prefix('<')
        .and_then(|value| value.strip_suffix('>'))
        .unwrap_or(trimmed)
        .trim()
        .to_string()
}
fn merge_tool_info(infos: &mut Vec<ToolInfo>, info: ToolInfo) {
    if !infos.iter().any(|existing| existing.name == info.name) {
        infos.push(info);
    }
}
fn legacy_parameters(inputs: &Value) -> Value {
    if inputs.get("type").and_then(Value::as_str) == Some("object") {
        return inputs.clone();
    }
    let Some(fields) = inputs.as_object() else {
        return json!({"type":"object","properties":{}});
    };
    let mut properties = Map::new();
    let mut required = Vec::new();
    for (name, specification) in fields {
        let mut specification = specification.clone();
        if specification.get("required").and_then(Value::as_bool) == Some(true) {
            required.push(name.clone());
        }
        if let Some(map) = specification.as_object_mut() {
            map.remove("required");
        }
        properties.insert(name.clone(), specification);
    }
    json!({"type":"object","properties":properties,"required":required})
}
fn message(role: &str, content: Value) -> BaseMessage {
    BaseMessage {
        role: role.into(),
        content,
        name: None,
        tool_call_id: None,
        tool_calls: None,
        reasoning_content: None,
        metadata: None,
    }
}
fn assistant_base(assistant: &AssistantMessage) -> Result<BaseMessage, BaseError> {
    serde_json::from_value(serde_json::to_value(assistant).unwrap_or(Value::Null)).map_err(|_| {
        build_error(
            StatusCode::AgentControllerRuntimeError,
            "Invalid assistant message",
        )
    })
}
fn resumed_assistant(
    mut assistant: AssistantMessage,
    tasks: &mut [LLMTask],
    first_id: Option<String>,
) -> AssistantMessage {
    let calls = tasks
        .iter_mut()
        .enumerate()
        .map(|(index, task)| {
            task.task_id = if index == 0 {
                first_id
                    .clone()
                    .filter(|id| !id.is_empty())
                    .unwrap_or_else(|| format!("call_{}", uuid::Uuid::new_v4().simple()))
            } else {
                format!("call_{}", uuid::Uuid::new_v4().simple())
            };
            ToolCall::new(
                &task.task_id,
                &task.target_name,
                &task.arguments.to_string(),
            )
        })
        .collect();
    assistant.tool_calls = Some(calls);
    assistant
}
fn tool_message(id: &str, content: &str) -> BaseMessage {
    let mut result = message("tool", Value::String(content.into()));
    result.tool_call_id = Some(id.into());
    result
}
async fn cancel_tasks(tasks: &[LLMTask], reason: &str, context: &mut ModelContext) {
    for task in tasks {
        context
            .add_message(tool_message(
                &task.task_id,
                &format!("[CANCELLED - {reason}]"),
            ))
            .await;
    }
}
fn query_value(inputs: &Value) -> Value {
    if let Some(interactive) = inputs
        .get("interactive_input")
        .or_else(|| inputs.get("query"))
        .or(Some(inputs))
        .filter(|candidate| InteractiveInput::is_serialized_shape(candidate))
        .and_then(|candidate| InteractiveInput::from_value(candidate.clone()))
    {
        return interactive
            .raw_inputs()
            .cloned()
            .or_else(|| {
                let mut entries: Vec<_> = interactive.user_inputs().iter().collect();
                entries.sort_by(|a, b| a.0.cmp(b.0));
                entries.first().map(|(_, value)| (*value).clone())
            })
            .unwrap_or(Value::String(String::new()));
    }
    match inputs {
        Value::Object(map) => map
            .get("query")
            .or_else(|| map.get("content"))
            .cloned()
            .unwrap_or_else(|| Value::String(String::new())),
        Value::String(_) => inputs.clone(),
        _ => Value::String(String::new()),
    }
}
fn query_text(inputs: &Value) -> String {
    match query_value(inputs) {
        Value::String(value) => value,
        Value::Object(map) => map
            .get("query")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        _ => String::new(),
    }
}
fn interactive_input(inputs: &Value) -> Option<InteractiveInput> {
    let candidate = inputs
        .get("interactive_input")
        .or_else(|| inputs.get("query"))
        .unwrap_or(inputs);
    InteractiveInput::is_serialized_shape(candidate)
        .then(|| InteractiveInput::from_value(candidate.clone()))
        .flatten()
}
async fn write_chunk(session: &Session, chunk: OutputSchema) -> Result<(), BaseError> {
    session.write_stream(chunk).await.map_err(|_| {
        build_error(
            StatusCode::AgentControllerExecutionCallFailed,
            "Failed to write controller stream",
        )
    })
}
async fn final_answer(content: &str, session: &Session) -> Result<Value, BaseError> {
    write_chunk(
        session,
        OutputSchema::new(
            "answer",
            0,
            json!({"output":content,"result_type":"answer"}),
        ),
    )
    .await?;
    Ok(json!({"output":content.trim(),"result_type":"answer"}))
}
fn interruption_map(session: &Session) -> Map<String, Value> {
    session
        .get_state("llm_controller")
        .and_then(|state| state.get("interrupted_tasks").cloned())
        .and_then(|value| value.as_object().cloned())
        .unwrap_or_default()
}
fn write_interruption_map(session: &Session, map: Map<String, Value>) -> Result<(), BaseError> {
    // Clear first because SessionState::update merges nested objects.
    SessionApi::update_state(
        session,
        &HashMap::from_iter([("llm_controller".into(), Value::Null)]),
    )?;
    SessionApi::update_state(
        session,
        &HashMap::from_iter([("llm_controller".into(), json!({"interrupted_tasks": map}))]),
    )
}
fn save_interruption(
    session: &Session,
    workflow_id: &str,
    saved: &TaskInterruptionState,
) -> Result<(), BaseError> {
    let mut map = interruption_map(session);
    map.insert(
        workflow_id.replace('.', "_"),
        serde_json::to_value(saved).map_err(|_| {
            build_error(
                StatusCode::AgentControllerRuntimeError,
                "Invalid workflow continuation",
            )
        })?,
    );
    write_interruption_map(session, map)
}
fn load_interruption(
    session: &Session,
    workflow_id: &str,
) -> Result<Option<TaskInterruptionState>, BaseError> {
    interruption_map(session)
        .get(&workflow_id.replace('.', "_"))
        .cloned()
        .map(decode_interruption)
        .transpose()
}
fn decode_interruption(value: Value) -> Result<TaskInterruptionState, BaseError> {
    serde_json::from_value(value).map_err(|_| {
        build_error(
            StatusCode::AgentControllerRuntimeError,
            "Invalid saved workflow continuation",
        )
    })
}
fn clear_interruption(session: &Session, workflow_id: &str) -> Result<(), BaseError> {
    let mut map = interruption_map(session);
    map.remove(&workflow_id.replace('.', "_"));
    write_interruption_map(session, map)
}
fn find_interrupted_by_nodes<'a>(
    session: &Session,
    nodes: impl Iterator<Item = &'a String>,
) -> Result<Option<TaskInterruptionState>, BaseError> {
    let nodes: Vec<_> = nodes.collect();
    for value in interruption_map(session).into_values() {
        let saved = decode_interruption(value)?;
        if saved
            .component_ids
            .iter()
            .any(|id| nodes.iter().any(|node| *node == id))
        {
            return Ok(Some(saved));
        }
    }
    Ok(None)
}
fn component_ids(chunks: &[OutputSchema]) -> Vec<String> {
    let mut ids = Vec::new();
    for chunk in chunks.iter().filter(|chunk| chunk.type_ == INTERACTION) {
        if let Some(id) = chunk.payload.get("id").and_then(Value::as_str) {
            if !ids.iter().any(|existing| existing == id) {
                ids.push(id.to_string());
            }
        }
    }
    if ids.is_empty() {
        ids.push("questioner".into());
    }
    ids
}
fn first_interrupt(chunks: &[OutputSchema]) -> Vec<OutputSchema> {
    let mut found = false;
    chunks
        .iter()
        .filter(|chunk| {
            if chunk.type_ != INTERACTION {
                return true;
            }
            if found {
                return false;
            }
            found = true;
            true
        })
        .cloned()
        .collect()
}
fn query_resume_input(ids: &[String], query: Value) -> Result<Value, BaseError> {
    let mut input = InteractiveInput::new();
    if ids.is_empty() {
        return Ok(InteractiveInput::from_raw(query)?.to_value());
    }
    if ids[0] == "questioner" {
        for id in ids {
            input.update(id, query.clone())?;
        }
    } else {
        input.update(&ids[0], query)?;
    }
    Ok(input.to_value())
}

#[cfg(feature = "workflow")]
struct NativeWorkflowParent {
    session_id: String,
    agent_id: Option<String>,
    config: crate::session::config::Config,
    state: Arc<crate::session::state::SessionState>,
    checkpointer: Option<crate::store::checkpoint::SharedCheckpointer>,
    callbacks: crate::session::callback::CallbackManager,
}

#[cfg(feature = "workflow")]
impl NativeWorkflowParent {
    fn from_session(session: &Session) -> Self {
        Self {
            session_id: session.get_session_id().to_string(),
            agent_id: session.agent_id().map(str::to_string),
            config: session.config().clone(),
            state: session.state_handle(),
            checkpointer: session.checkpointer(),
            callbacks: crate::session::callback::CallbackManager::new(),
        }
    }
}

#[cfg(feature = "workflow")]
impl crate::store::checkpoint::CheckpointSession for NativeWorkflowParent {
    fn session_id(&self) -> &str {
        &self.session_id
    }
    fn agent_id(&self) -> &str {
        self.agent_id.as_deref().unwrap_or(&self.session_id)
    }
    fn state_map(&self) -> Map<String, Value> {
        crate::session::state_traits::RecoverableState::get_state(&*self.state)
    }
    fn set_state_map(&self, state: Map<String, Value>) {
        crate::session::state_traits::RecoverableState::set_state(&*self.state, state)
    }
    fn update_state(&self, data: Map<String, Value>) -> Result<(), BaseError> {
        crate::session::state_traits::State::update(&*self.state, data)
    }
    fn force_delete_workflow_state(&self) -> bool {
        self.config.force_delete_workflow_state()
    }
}

#[cfg(feature = "workflow")]
impl crate::session::internal::BaseSession for NativeWorkflowParent {
    fn tracer(&self) -> Option<&crate::session::tracer::tracer::Tracer> {
        None
    }
    fn stream_writer_manager(
        &self,
    ) -> Option<&crate::session::stream_emitter::StreamWriterManager> {
        None
    }
    fn callback_manager(&self) -> &crate::session::callback::CallbackManager {
        &self.callbacks
    }
    fn checkpointer(&self) -> Option<&crate::store::checkpoint::SharedCheckpointer> {
        self.checkpointer.as_ref()
    }
    fn config(&self) -> &crate::session::config::Config {
        &self.config
    }
    fn state(&self) -> &dyn crate::session::state_traits::State {
        &*self.state
    }
    fn shared_state(&self) -> Arc<dyn crate::session::state_traits::State> {
        self.state.clone()
    }
    fn as_checkpoint_session(&self) -> &dyn crate::store::checkpoint::CheckpointSession {
        self
    }
}

#[cfg(feature = "workflow")]
struct NativeWorkflow {
    workflow: Arc<tokio::sync::Mutex<crate::workflow::Workflow>>,
    // Preserve the carrier's inherited parent and configuration while paused.
    // Execution state itself is restored from that parent's checkpointer.
    sessions: tokio::sync::Mutex<HashMap<String, Arc<dyn crate::session::internal::BaseSession>>>,
}

#[cfg(feature = "workflow")]
#[async_trait]
impl LLMAgentWorkflow for NativeWorkflow {
    async fn execute(
        &self,
        inputs: Value,
        session: &Session,
    ) -> Result<LLMWorkflowOutput, BaseError> {
        let workflow_session = {
            let mut sessions = self.sessions.lock().await;
            sessions
                .entry(session.get_session_id().to_string())
                .or_insert_with(|| {
                    // Workflow::invoke builds its execution session from the
                    // caller's parent. Carry the actual agent checkpointer in
                    // that parent so custom persistent backends are inherited.
                    let parent = Arc::new(NativeWorkflowParent::from_session(session));
                    Arc::new(crate::session::internal::WorkflowSession::new(
                        None,
                        Some(parent),
                        Some(session.get_session_id()),
                        None,
                        None,
                    ))
                })
                .clone()
        };
        workflow_session
            .config()
            .set_envs(&session.config().get_envs());
        let result = self
            .workflow
            .lock()
            .await
            .invoke(inputs, workflow_session, None)
            .await?;
        let interrupted = result.state == crate::workflow::WorkflowExecutionState::InputRequired;
        if !interrupted {
            self.sessions.lock().await.remove(session.get_session_id());
        }
        let stream_data = result
            .result
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| serde_json::from_value(item.clone()).ok())
                    .collect()
            })
            .unwrap_or_default();
        Ok(LLMWorkflowOutput {
            output: result.result,
            interrupted,
            stream_data,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::single_agent::llm_agent_config::LLMPluginSchema;

    #[cfg(feature = "store-sqlite")]
    #[tokio::test]
    async fn tool_replans_keep_invocation_memory_and_template_fields_without_cross_call_leaks() {
        use crate::common::schema::Param;
        use crate::memory::long_term::LongTermMemory;
        use crate::models::client::BaseModelClient;
        use crate::models::model_request_config::ModelClientConfig;
        use crate::store::Embedding;
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Mutex;

        struct FixedEmbedding;
        #[async_trait]
        impl Embedding for FixedEmbedding {
            async fn embed_query(&self, _: &str) -> Result<Vec<f64>, BaseError> {
                Ok(vec![1.0, 0.0])
            }
            async fn embed_documents(
                &self,
                texts: &[String],
                _: Option<i64>,
            ) -> Result<Vec<Vec<f64>>, BaseError> {
                Ok(vec![vec![1.0, 0.0]; texts.len()])
            }
            fn dimension(&self) -> i64 {
                2
            }
        }
        struct Extractor(AtomicUsize);
        #[async_trait]
        impl BaseModelClient for Extractor {
            async fn invoke(
                &self,
                _: &str,
                _: &[BaseMessage],
                _: Option<&[ToolInfo]>,
            ) -> Result<AssistantMessage, BaseError> {
                Ok(AssistantMessage::new(
                    match self.0.fetch_add(1, Ordering::SeqCst) {
                        0 => {
                            r#"{"has_key_information":true,"variables":[{"variable_key":"城市","variable_value":"上海"}],"summary":"上海 居住在上海"}"#
                        }
                        1 => r#"{"user_profile":[{"content":"上海 居住在上海"}]}"#,
                        2 => {
                            r#"{"has_key_information":true,"variables":[{"variable_key":"城市","variable_value":"北京"}],"summary":"北京 居住在北京"}"#
                        }
                        _ => r#"{"user_profile":[{"content":"北京 居住在北京"}]}"#,
                    },
                ))
            }
            fn stream(
                &self,
                _: &str,
                _: &[BaseMessage],
                _: Option<&[ToolInfo]>,
            ) -> futures::stream::BoxStream<'static, Result<AssistantMessageChunk, BaseError>>
            {
                unreachable!("memory extraction invokes")
            }
        }

        struct RecordingModel(Arc<Mutex<Vec<Vec<BaseMessage>>>>);
        #[async_trait]
        impl BaseModelClient for RecordingModel {
            async fn invoke(
                &self,
                _: &str,
                _: &[BaseMessage],
                _: Option<&[ToolInfo]>,
            ) -> Result<AssistantMessage, BaseError> {
                unreachable!("controller streams")
            }
            fn stream(
                &self,
                _: &str,
                messages: &[BaseMessage],
                _: Option<&[ToolInfo]>,
            ) -> futures::stream::BoxStream<'static, Result<AssistantMessageChunk, BaseError>>
            {
                let mut seen = self.0.lock().unwrap();
                let round = seen.len();
                seen.push(messages.to_vec());
                let mut chunk = AssistantMessageChunk::empty();
                if round % 3 < 2 {
                    chunk.tool_calls = Some(vec![ToolCall::new(
                        &format!("call-{round}"),
                        "snapshot_workflow",
                        "{}",
                    )]);
                } else {
                    chunk.content = Some("done".into());
                }
                Box::pin(futures::stream::iter([Ok(chunk)]))
            }
        }
        struct MutatingWorkflow {
            engine: Arc<LongTermMemory>,
            calls: Arc<AtomicUsize>,
        }
        #[async_trait]
        impl LLMAgentWorkflow for MutatingWorkflow {
            async fn execute(&self, _: Value, _: &Session) -> Result<LLMWorkflowOutput, BaseError> {
                if self.calls.fetch_add(1, Ordering::SeqCst) == 0 {
                    // A second recall would now see another city. The current
                    // invocation must retain the original variable snapshot.
                    self.engine
                        .update_variables(
                            &std::collections::BTreeMap::from_iter([(
                                "城市".into(),
                                "广州".into(),
                            )]),
                            "alice",
                            "scope",
                        )
                        .await?;
                }
                Ok(LLMWorkflowOutput::completed(json!({"weather":"sunny"})))
            }
        }

        let engine = Arc::new(
            LongTermMemory::with_sqlite_store(
                ":memory:",
                Model::with_client(
                    Box::new(Extractor(AtomicUsize::new(0))),
                    ModelClientConfig::new("OpenAI", "unused", "https://unused.invalid/v1"),
                    None,
                ),
                Arc::new(FixedEmbedding),
            )
            .await
            .unwrap(),
        );
        let mut config = LLMAgentConfig::default();
        config.memory_scope_id = "scope".into();
        config.agent_memory_config.mem_variables = vec![Param::string("城市", "home city", false)];
        config.prompt_template = vec![json!({"role":"system", "content":
            "style={{style}};variables={{sys_memory_variables}};memory={{sys_long_term_memory}}"})];
        let memory = Arc::new(LLMAgentMemory::new(engine.clone()));
        for (user, city) in [("alice", "上海"), ("bob", "北京")] {
            memory
                .write_messages(
                    Some(city),
                    Some("saved"),
                    user,
                    "scope",
                    "seed",
                    &config.agent_memory_config,
                )
                .await
                .unwrap();
        }
        let mut controller = LLMController::new(config);
        controller.set_memory(memory);
        let seen = Arc::new(Mutex::new(Vec::new()));
        controller.set_model(Model::with_client(
            Box::new(RecordingModel(seen.clone())),
            ModelClientConfig::new("OpenAI", "unused", "https://unused.invalid/v1"),
            None,
        ));
        let calls = Arc::new(AtomicUsize::new(0));
        controller.register_workflow(
            LLMWorkflowSchema {
                id: "snapshot".into(),
                name: "snapshot_workflow".into(),
                version: "1".into(),
                ..Default::default()
            },
            Arc::new(MutatingWorkflow {
                engine,
                calls: calls.clone(),
            }),
        );

        for (turn, user, style) in [
            ("first", Some("alice"), "alice-first"),
            ("next", Some("alice"), "alice-next"),
            ("bob", Some("bob"), "bob-only"),
            ("anonymous", None, "anonymous-only"),
        ] {
            let mut inputs = json!({"query":{"query":"上海 天气", "style":style}});
            if let Some(user) = user {
                inputs["user_id"] = json!(user);
            }
            let result = controller
                .invoke(inputs, &mut Session::new(Some(turn)))
                .await
                .unwrap();
            assert_eq!(result["output"], "done");
        }
        assert_eq!(
            calls.load(Ordering::SeqCst),
            8,
            "two real workflow executions per invoke"
        );
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 12);
        let systems: Vec<_> = seen
            .iter()
            .map(|messages| {
                messages
                    .iter()
                    .find(|message| message.role == "system")
                    .unwrap()
                    .content_str()
            })
            .collect();
        for group in systems.chunks_exact(3) {
            assert_eq!(
                group[0], group[1],
                "first tool replan must keep prompt snapshot"
            );
            assert_eq!(
                group[0], group[2],
                "second tool replan must keep prompt snapshot"
            );
        }
        assert!(systems[0].contains("alice-first") && systems[0].contains("上海 居住在上海"));
        assert!(systems[0].contains(r#""城市":"上海""#));
        assert!(systems[3].contains("alice-next") && systems[3].contains(r#""城市":"广州""#));
        assert!(!systems[3].contains("alice-first"));
        assert!(systems[6].contains("bob-only") && systems[6].contains(r#""城市":"北京""#));
        assert!(
            !systems[6].contains("上海")
                && !systems[6].contains("广州")
                && !systems[6].contains("alice")
        );
        assert!(systems[9].contains("anonymous-only"));
        assert!(
            !systems[9].contains("上海")
                && !systems[9].contains("广州")
                && !systems[9].contains("北京")
        );
    }

    #[tokio::test]
    async fn standalone_controller_validates_before_requesting_a_model() {
        let mut config = LLMAgentConfig::default();
        config.constrain.max_iteration = 0;
        let mut controller = LLMController::new(config);
        let error = controller
            .invoke(json!({"query":"hello"}), &mut Session::new(None))
            .await
            .expect_err("invalid controller config");
        assert_eq!(error.status(), StatusCode::ConfigError);
        assert!(error.message().contains("greater than zero"));
    }

    #[test]
    fn python_prompt_template_keeps_nested_multimodal_and_missing_placeholders() {
        let mut config = LLMAgentConfig::default();
        config.prompt_template = vec![json!({"role":"system","content":[
            {"type":"text","text":"{{user.name}}: {{sys_memory_variables}} {{missing}}"},
            {"type":"image_url","image_url":{"url":"{{image}}"}}
        ]})];
        let controller = LLMController::new(config);
        let fields = json!({"user":{"name":"Ada"},"sys_memory_variables":"prefers Rust","image":"https://example.com/image.png"});
        let messages = controller
            .format_messages(&ModelContext::new("prompt", 0), fields.as_object().unwrap())
            .unwrap();
        assert_eq!(messages.len(), 1);
        assert_eq!(
            messages[0].content[0]["text"],
            "Ada: prefers Rust {{missing}}"
        );
        assert_eq!(
            messages[0].content[1]["image_url"]["url"],
            "https://example.com/image.png"
        );
    }

    #[test]
    fn task_schema_normalization_strict_arguments_and_configuration_removal() {
        let mut config = LLMAgentConfig::default();
        config.plugins.push(LLMPluginSchema {
            name: "plugin".into(),
            inputs: json!({"value":{"type":"integer","required":true}})
                .as_object()
                .unwrap()
                .clone(),
            ..LLMPluginSchema::default()
        });
        config.workflows.push(LLMWorkflowSchema {
            id: "workflow.id".into(),
            version: "1".into(),
            name: "workflow".into(),
            ..LLMWorkflowSchema::default()
        });
        let mut controller = LLMController::new(config);
        let tasks = controller
            .create_tasks_from_tool_calls(&[
                ToolCall::new("first", " <plugin> ", r#"{"value":2}"#),
                ToolCall::new("second", "workflow", r#"{"query":"hello"}"#),
            ])
            .unwrap();
        assert_eq!(
            tasks
                .iter()
                .map(|task| task.task_id.as_str())
                .collect::<Vec<_>>(),
            ["first", "second"]
        );
        assert_eq!(tasks[0].task_type, TaskType::Plugin);
        assert_eq!(tasks[1].task_type, TaskType::Workflow);
        assert_eq!(tasks[1].target_id, "workflow.id_1");
        let infos = controller.tool_infos();
        let plugin = infos.iter().find(|tool| tool.name == "plugin").unwrap();
        assert_eq!(plugin.parameters["required"], json!(["value"]));
        assert!(plugin.parameters["properties"]["value"]
            .get("required")
            .is_none());
        assert!(controller
            .create_tasks_from_tool_calls(&[ToolCall::new("bad", "plugin", "{")])
            .is_err());
        assert!(controller
            .create_tasks_from_tool_calls(&[ToolCall::new("unknown", "absent", "{}")])
            .is_err());
        let mixed = controller
            .create_tasks_from_tool_calls(&[
                ToolCall::new("known", "plugin", "{\"value\":1}"),
                ToolCall::new("unknown", "absent", "{}"),
            ])
            .expect_err("mixed batch must not leave the unknown call unanswered");
        assert_eq!(mixed.status(), StatusCode::AgentToolNotFound);
        assert!(mixed.message().contains("absent"));
        assert!(controller.remove_tool("plugin"));
        assert!(!controller.remove_tool("plugin"));
        assert!(controller.remove_workflow("workflow"));
        assert!(!controller.remove_workflow("workflow"));
        assert!(controller.tool_infos().is_empty());
    }

    #[test]
    fn bounded_history_keeps_the_whole_tool_batch() {
        let mut config = LLMAgentConfig::default();
        config.constrain.reserved_max_chat_rounds = 1;
        let controller = LLMController::new(config);
        let assistant = AssistantMessage::with_tool_calls(
            "",
            vec![
                ToolCall::new("a", "plugin", "{}"),
                ToolCall::new("b", "plugin", "{}"),
                ToolCall::new("c", "plugin", "{}"),
            ],
        );
        let mut context = ModelContext::new("bounded", 0);
        context.set_messages(vec![
            message("user", json!("do three things")),
            assistant_base(&assistant).unwrap(),
            tool_message("a", "done"),
            tool_message("b", "done"),
            tool_message("c", "done"),
        ]);
        let messages = controller.format_messages(&context, &Map::new()).unwrap();
        assert_eq!(messages.len(), 4);
        assert_eq!(messages[0].role, "assistant");
        assert_eq!(messages[0].tool_calls.as_ref().unwrap().len(), 3);
        assert_eq!(
            messages[1..]
                .iter()
                .map(|message| message.tool_call_id.as_deref().unwrap())
                .collect::<Vec<_>>(),
            ["a", "b", "c"]
        );
        context.set_messages(vec![tool_message("orphan", "done")]);
        assert!(controller
            .format_messages(&context, &Map::new())
            .unwrap()
            .is_empty());
    }

    #[tokio::test]
    async fn cancelled_iteration_tasks_receive_matching_responses() {
        let mut context = ModelContext::new("cancelled", 16);
        let assistant = AssistantMessage::with_tool_calls(
            "",
            vec![
                ToolCall::new("a", "one", "{}"),
                ToolCall::new("b", "two", "{}"),
            ],
        );
        context
            .add_message(assistant_base(&assistant).unwrap())
            .await;
        let tasks = ["a", "b"].map(|id| LLMTask {
            task_id: id.into(),
            task_type: TaskType::Plugin,
            target_name: id.into(),
            target_id: String::new(),
            arguments: json!({}),
            interrupted: false,
        });
        cancel_tasks(&tasks, "Maximum iteration reached", &mut context).await;
        let messages = context.get_messages();
        assert_eq!(messages.len(), 3);
        for (response, id) in messages[1..].iter().zip(["a", "b"]) {
            assert_eq!(response.role, "tool");
            assert_eq!(response.tool_call_id.as_deref(), Some(id));
            assert!(response.content_str().contains("CANCELLED"));
            assert!(response.content_str().contains("Maximum iteration reached"));
        }
    }

    #[test]
    fn continuation_advertises_only_remaining_tasks_under_unused_ids() {
        let original = AssistantMessage::with_tool_calls(
            "",
            vec![
                ToolCall::new("completed", "a", "{}"),
                ToolCall::new("paused", "b", "{}"),
                ToolCall::new("pending", "c", "{}"),
            ],
        );
        let mut tasks = vec![
            LLMTask {
                task_id: "paused".into(),
                task_type: TaskType::Workflow,
                target_name: "b".into(),
                target_id: "b_1".into(),
                arguments: json!({}),
                interrupted: true,
            },
            LLMTask {
                task_id: "pending".into(),
                task_type: TaskType::Plugin,
                target_name: "c".into(),
                target_id: String::new(),
                arguments: json!({}),
                interrupted: false,
            },
        ];
        let resumed = resumed_assistant(original, &mut tasks, None);
        let calls = resumed.tool_calls.unwrap();
        assert_eq!(
            calls
                .iter()
                .map(|call| call.name.as_str())
                .collect::<Vec<_>>(),
            ["b", "c"]
        );
        for (call, task) in calls.iter().zip(&tasks) {
            assert_eq!(call.id.as_deref(), Some(task.task_id.as_str()));
            assert!(!["completed", "paused", "pending"].contains(&task.task_id.as_str()));
        }
        assert_ne!(tasks[0].task_id, tasks[1].task_id);
        let mut interactive = InteractiveInput::new();
        interactive.update("question", json!("answer")).unwrap();
        assert_eq!(
            query_value(&json!({"query":interactive.to_value()})),
            json!("answer")
        );
        assert_eq!(
            interactive_input(&json!({"query":interactive.to_value()})),
            Some(interactive)
        );
    }

    #[cfg(feature = "workflow")]
    #[tokio::test]
    async fn native_workflow_inherits_session_checkpointer_and_resumes_without_rerunning_start() {
        use crate::graph::{EdgeSource, Executable};
        use crate::session::internal::BaseSession;
        use crate::session::node_session_api::NodeSessionApi;
        use crate::store::checkpoint::{inmemory::InMemoryCheckpointer, SharedCheckpointer};
        use crate::workflow::{ComponentComposable, ComponentExecutable, Workflow, WorkflowCard};
        use std::sync::atomic::{AtomicUsize, Ordering};

        #[derive(Clone)]
        struct CountStart(Arc<AtomicUsize>);
        #[async_trait]
        impl ComponentExecutable for CountStart {
            async fn invoke(
                &self,
                inputs: Value,
                session: NodeSessionApi,
                _: Option<&Value>,
            ) -> Result<Value, BaseError> {
                assert_eq!(session.env("native_test_env"), Some(json!("inherited")));
                self.0.fetch_add(1, Ordering::SeqCst);
                Ok(inputs)
            }
        }
        impl ComponentComposable for CountStart {
            fn to_executable(&self) -> Arc<dyn Executable> {
                Arc::new(self.clone())
            }
        }
        #[derive(Clone)]
        struct Ask(SharedCheckpointer);
        #[async_trait]
        impl ComponentExecutable for Ask {
            async fn invoke(
                &self,
                _: Value,
                session: NodeSessionApi,
                _: Option<&Value>,
            ) -> Result<Value, BaseError> {
                assert!(Arc::ptr_eq(
                    session
                        .inner()
                        .checkpointer()
                        .expect("inherited checkpointer"),
                    &self.0,
                ));
                assert_eq!(session.env("native_test_env"), Some(json!("inherited")));
                session
                    .interact(json!("Name?"))
                    .map_err(|error| BaseError::from(&error))
            }
        }
        impl ComponentComposable for Ask {
            fn to_executable(&self) -> Arc<dyn Executable> {
                Arc::new(self.clone())
            }
        }

        let starts = Arc::new(AtomicUsize::new(0));
        let checkpointer = Arc::new(InMemoryCheckpointer::new());
        let expected_checkpointer: SharedCheckpointer = checkpointer.clone();
        let mut workflow = Workflow::new(WorkflowCard::default());
        workflow
            .set_start_comp("start", &CountStart(starts.clone()), None, None, None)
            .unwrap();
        workflow
            .set_end_comp(
                "question",
                &Ask(expected_checkpointer.clone()),
                None,
                None,
                None,
                None,
                None,
                None,
            )
            .unwrap();
        workflow
            .add_connection(EdgeSource::Single("start".into()), "question")
            .unwrap();
        let mut controller = LLMController::new(LLMAgentConfig::default());
        controller.register_native_workflow(
            LLMWorkflowSchema {
                id: "native".into(),
                version: "1".into(),
                name: "ask".into(),
                ..LLMWorkflowSchema::default()
            },
            Arc::new(tokio::sync::Mutex::new(workflow)),
        );
        let mut session = Session::new(None);
        session.set_checkpointer(Some(expected_checkpointer));
        session
            .config()
            .set_env("native_test_env", json!("inherited"));
        let mut task = LLMTask {
            task_id: "call-native".into(),
            task_type: TaskType::Workflow,
            target_name: "ask".into(),
            target_id: "native_1".into(),
            arguments: json!({"query":"go"}),
            interrupted: false,
        };
        let first = controller.execute_task(&task, &session).await.unwrap();
        assert!(first.interrupted);
        assert_eq!(component_ids(&first.stream_data), ["question"]);
        assert!(checkpointer.session_exists_sync(session.get_session_id()));
        let mut answer = InteractiveInput::new();
        answer.update("question", json!("Ada")).unwrap();
        task.arguments = answer.to_value();
        task.interrupted = true;
        let completed = controller.execute_task(&task, &session).await.unwrap();
        assert!(!completed.interrupted);
        assert!(
            completed.output.to_string().contains("Ada"),
            "{:?}",
            completed.output
        );
        assert_eq!(starts.load(Ordering::SeqCst), 1);
    }
}
