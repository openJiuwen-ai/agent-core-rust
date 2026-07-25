use async_trait::async_trait;
use futures::Stream;
use std::pin::Pin;

use crate::common::exception::{BaseError, StatusCode, build_error};
use crate::context_engine::context::ModelContext;
use crate::context_engine::engine::ContextEngine;
use crate::foundation::llm::chunk::AssistantMessageChunk;
use crate::foundation::llm::message::{AssistantMessage, BaseMessage, SystemMessage};
use crate::foundation::llm::model::Model;
use crate::foundation::tool::schema::ToolInfo;
use crate::session::session::{Session, create_agent_session};
use crate::session::stream::OutputSchema;
use crate::single_agent::ability::AbilityManager;
use crate::single_agent::base::BaseAgent;
use crate::single_agent::card::AgentCard;
use crate::single_agent::prompt_builder::{PromptSection, SystemPromptBuilder};
use crate::single_agent::react_config::ReActAgentConfig;
use crate::single_agent::rail::{AgentCallbackContext, AgentCallbackEvent, AgentRail};

/// ReActAgent — Reasoning + Acting paradigm agent implementation.
///
/// ReAct loop: Reasoning -> Acting -> Observation -> Repeat
///
/// Input format: {"query": "...", "conversation_id": "..."}
/// Output format: {"output": "...", "result_type": "answer|error"}
pub struct ReActAgent {
    card: AgentCard,
    config: ReActAgentConfig,
    ability_manager: AbilityManager,
    prompt_builder: SystemPromptBuilder,
    llm: Option<Model>,
    context_engine: ContextEngine,
    rails: Vec<Box<dyn AgentRail>>,
}

impl crate::single_agent::rail::AgentRef for ReActAgent {}

impl ReActAgent {
    pub fn new(card: AgentCard) -> Self {
        let config = ReActAgentConfig::default();
        let mut context_engine = ContextEngine::new(config.context_engine_config.clone());
        context_engine.set_processor_specs(config.context_processors.clone());

        Self {
            card,
            config,
            ability_manager: AbilityManager::new(),
            prompt_builder: SystemPromptBuilder::new(),
            llm: None,
            context_engine,
            rails: Vec::new(),
        }
    }

    pub fn with_config(card: AgentCard, config: ReActAgentConfig) -> Self {
        let mut context_engine = ContextEngine::new(config.context_engine_config.clone());
        context_engine.set_processor_specs(config.context_processors.clone());

        Self {
            card,
            config,
            ability_manager: AbilityManager::new(),
            prompt_builder: SystemPromptBuilder::new(),
            llm: None,
            context_engine,
            rails: Vec::new(),
        }
    }

    /// Configure the agent. Replaces config and resets LLM if provider changed.
    pub fn configure(&mut self, config: ReActAgentConfig) -> &mut Self {
        if self.config.model_provider != config.model_provider
            || self.config.api_key != config.api_key
            || self.config.api_base != config.api_base
        {
            self.llm = None;
        }

        if self.config.context_engine_config != config.context_engine_config {
            self.context_engine = ContextEngine::new(config.context_engine_config.clone());
        }
        // (Re)apply processor specs so a configure() with new processors takes
        // effect on subsequently-created contexts.
        self.context_engine.set_processor_specs(config.context_processors.clone());

        let system_content = config.prompt_template.iter()
            .filter_map(|msg| {
                if msg.get("role").and_then(|r| r.as_str()) == Some("system") {
                    msg.get("content").and_then(|c| c.as_str())
                } else {
                    None
                }
            })
            .collect::<Vec<_>>()
            .join("\n\n");

        self.config = config;

        self.prompt_builder = SystemPromptBuilder::new();
        self.prompt_builder.add_section(PromptSection {
            name: "identity".to_string(),
            content: serde_json::Value::String(system_content),
            priority: 10,
        });

        self
    }

    /// Get or lazy-create the LLM model instance.
    fn get_llm(&mut self) -> Result<&Model, BaseError> {
        if self.llm.is_none() {
            let client_config = self.config.model_client_config.as_ref()
                .ok_or_else(|| build_error(StatusCode::ModelServiceConfigError,
                    "model_client_config is required"))?;

            let model_config = self.config.model_config_obj.clone()
                .unwrap_or_default();

            self.llm = Some(Model::new(client_config.clone(), Some(model_config))?);
        }
        Ok(self.llm.as_ref().unwrap())
    }

    /// Build messages for LLM from context + system prompt.
    fn build_messages(&self, context: &ModelContext) -> Vec<BaseMessage> {
        let system_prompt = self.prompt_builder.build();

        let mut messages = Vec::new();

        if !system_prompt.is_empty() {
            messages.push(BaseMessage {
                role: "system".to_string(),
                content: serde_json::Value::String(system_prompt),
                name: None,
                tool_call_id: None,
                tool_calls: None,
                reasoning_content: None,
                metadata: None,
            });
        }

        for msg in context.get_messages() {
            messages.push(msg.clone());
        }

        messages
    }

    /// Core ReAct loop — invoke (non-streaming) mode.
    pub async fn react_loop_invoke(
        &mut self,
        session: &mut Session,
        query: &str,
    ) -> Result<serde_json::Value, BaseError> {
        let mut context = self.context_engine.create_context(session.get_session_id());

        context.add_message(BaseMessage {
            role: "user".to_string(),
            content: serde_json::Value::String(query.to_string()),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        })
        .await;

        let tools = self.ability_manager.list_tool_info();

        for iteration in 0..self.config.max_iterations {
            log::info!("ReAct iteration {}/{}", iteration + 1, self.config.max_iterations);

            let messages = self.build_messages(&context);
            let model_name = self.config.model_name.clone();

            let llm = self.get_llm()?;
            let ai_message = llm.invoke(&model_name, &messages, Some(&tools)).await?;

            // Add assistant message to context (preserving tool_calls and reasoning_content for LLM)
            context.add_message(BaseMessage {
                role: "assistant".to_string(),
                content: ai_message.content.clone(),
                name: None,
                tool_call_id: None,
                tool_calls: ai_message.tool_calls.clone(),
                reasoning_content: ai_message.reasoning_content.clone(),
                metadata: None,
            })
            .await;

            if !ai_message.has_tool_calls() {
                let output = ai_message.content_str();
                return Ok(serde_json::json!({
                    "output": output,
                    "result_type": "answer",
                }));
            }

            // Execute tool calls
            let tool_calls = ai_message.tool_calls.unwrap_or_default();

            log::debug!(
                "react_loop tool_calls len={} iter={}",
                tool_calls.len(), iteration
            );

            for tc in &tool_calls {
                let schema = OutputSchema::tool_call(
                    &tc.name,
                    serde_json::from_str(&tc.arguments).unwrap_or(serde_json::Value::String(tc.arguments.clone())),
                    tc.id.as_deref(),
                );
                let _ = session.write_stream(schema).await;
            }

            let results = self.ability_manager.execute(&tool_calls, Some(session)).await;

            for (i, (_, tool_msg)) in results.iter().enumerate() {
                if let Some(msg) = tool_msg {
                    let tc_id = tool_calls.get(i)
                        .and_then(|tc| tc.id.as_deref())
                        .unwrap_or("");
                    context.add_message(BaseMessage {
                        role: "tool".to_string(),
                        content: msg.content.clone(),
                        name: msg.name.clone(),
                        tool_call_id: Some(tc_id.to_string()),
                        tool_calls: None,
                        reasoning_content: None,
                        metadata: msg.metadata.clone(),
                    })
                    .await;
                }
            }
        }

        Ok(serde_json::json!({
            "output": "Max iterations reached without completion",
            "result_type": "error",
        }))
    }

    /// Core ReAct loop — stream mode.
    pub async fn react_loop_stream(
        &mut self,
        session: &mut Session,
        query: &str,
    ) -> Result<serde_json::Value, BaseError> {
        // Recover prior conversation history from the checkpointer (if any).
        // On a fresh session this is a no-op; on a resumed session it loads
        // prior messages into the context so the LLM sees the full history.
        let mut context = self.context_engine.recover_context(session).await?;

        context.add_message(BaseMessage {
            role: "user".to_string(),
            content: serde_json::Value::String(query.to_string()),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        })
        .await;

        let tools = self.ability_manager.list_tool_info();

        for iteration in 0..self.config.max_iterations {
            let messages = self.build_messages(&context);
            log::debug!(
                "react_loop_stream: iter={} sending {} messages to LLM",
                iteration, messages.len()
            );
            let model_name = self.config.model_name.clone();

            let llm = self.get_llm()?;
            let mut accumulated = AssistantMessageChunk::empty();

            use futures::StreamExt;
            let mut stream = llm.stream(&model_name, &messages, Some(&tools));

            while let Some(chunk_result) = stream.next().await {
                match chunk_result {
                    Ok(chunk) => {
                        if let Some(content) = &chunk.content {
                            let _ = session.write_stream(OutputSchema::llm_output(content)).await;
                        }
                        if let Some(rc) = &chunk.reasoning_content {
                            let _ = session.write_stream(OutputSchema::llm_reasoning(rc)).await;
                        }
                        // Note: usage_metadata is NOT emitted per-chunk here. With
                        // stream_options.include_usage=true, OpenAI-compatible providers
                        // send usage on many stream chunks (each reporting the running
                        // total). Emitting llm_usage per-chunk would cause downstream
                        // MODEL_CALL_END counters to over-count (one "model call" per
                        // chunk) and token accumulators to sum every chunk's total.
                        // Instead, we accumulate (AssistantMessageChunk.add keeps the
                        // last usage_metadata) and emit a single llm_usage after the
                        // stream closes — one per LLM call, matching agent-core-java's
                        // MODEL_CALL_END semantics.
                        accumulated.add(&chunk);
                    }
                    Err(e) => {
                        let _ = session.write_stream(OutputSchema::error(e.message())).await;
                        return Err(e);
                    }
                }
            }

            // One llm_usage per LLM call (the final accumulated usage). Emitted
            // here so downstream MODEL_CALL_END fires exactly once per iteration.
            if let Some(usage) = &accumulated.usage_metadata {
                let _ = session.write_stream(OutputSchema::llm_usage(usage)).await;
            }

            // Build final assistant message from accumulated chunk
            let ai_message = AssistantMessage {
                role: "assistant".to_string(),
                content: accumulated.content
                    .map(|s| serde_json::Value::String(s))
                    .unwrap_or(serde_json::Value::String(String::new())),
                tool_calls: accumulated.tool_calls,
                usage_metadata: accumulated.usage_metadata,
                finish_reason: None,
                reasoning_content: accumulated.reasoning_content,
                prompt_token_ids: None,
                completion_token_ids: None,
                logprobs: None,
                name: None,
                metadata: None,
                parser_content: None,
            };

            context.add_message(BaseMessage {
                role: "assistant".to_string(),
                content: ai_message.content.clone(),
                name: None,
                tool_call_id: None,
                tool_calls: ai_message.tool_calls.clone(),
                reasoning_content: ai_message.reasoning_content.clone(),
                metadata: None,
            })
            .await;

            if !ai_message.has_tool_calls() {
                let output = ai_message.content_str();
                let _ = session.write_stream(OutputSchema::answer(&output)).await;
                // post_agent_execute: persist the completed conversation (final
                // answer included) so a restart resumes from here. Mirrors
                // Python's post_agent_execute → agent_storage.save(session).
                self.context_engine.update_context(session.get_session_id(), context);
                if let Err(e) = self.context_engine.save_contexts(session).await {
                    log::warn!("checkpointer save (answer) failed for session {}: {}",
                        session.get_session_id(), e.message());
                }
                return Ok(serde_json::json!({
                    "output": output,
                    "result_type": "answer",
                }));
            }

            let tool_calls = ai_message.tool_calls.unwrap_or_default();

            log::debug!(
                "react_loop_stream tool_calls len={} iter={}",
                tool_calls.len(), iteration
            );

            // Pre-compute each tool call's parsed args + a JSON tool_call descriptor
            // (id/name/arguments) so both the OutputSchema emit and the rail fire
            // share the same values.
            let tc_prepared: Vec<(String, String, serde_json::Value, serde_json::Value)> = tool_calls
                .iter()
                .map(|tc| {
                    let args = serde_json::from_str(&tc.arguments)
                        .unwrap_or(serde_json::Value::String(tc.arguments.clone()));
                    let tc_json = serde_json::json!({
                        "id": tc.id,
                        "name": tc.name,
                        "arguments": tc.arguments,
                    });
                    (tc.name.clone(), tc.arguments.clone(), args, tc_json)
                })
                .collect();

            for (i, (name, _args_str, _args, tc_json)) in tc_prepared.iter().enumerate() {
                // Fire BEFORE_TOOL_CALL to registered rails before the tool runs.
                // JiuwenSaAgent relies on this to emit the tool_call card.
                self.fire_tool_event(
                    AgentCallbackEvent::BeforeToolCall,
                    tc_json,
                    name,
                    &serde_json::Value::Null,
                    None,
                    None,
                    None,
                )
                .await;

                let tc_id = tool_calls.get(i).and_then(|tc| tc.id.as_deref());
                let schema = OutputSchema::tool_call(name, _args.clone(), tc_id);
                let _ = session.write_stream(schema).await;
            }

            let results = self.ability_manager.execute(&tool_calls, Some(session)).await;

            for (i, (result, tool_msg)) in results.iter().enumerate() {
                let tool_name = tool_calls.get(i).map(|tc| tc.name.as_str()).unwrap_or("");
                let tc_id = tool_calls.get(i).and_then(|tc| tc.id.as_deref());
                let result_str = serde_json::to_string(result).unwrap_or_default();
                let tool_args = tc_prepared.get(i).map(|(_, _, a, _)| a.clone()).unwrap_or(serde_json::Value::Null);
                let tc_json = tc_prepared.get(i).map(|(_, _, _, j)| j.clone()).unwrap_or(serde_json::Value::Null);
                let is_error = result.get("error").is_some();
                let schema = OutputSchema::tool_result(tool_name, &result_str, tool_args.clone(), tc_id);
                let _ = session.write_stream(schema).await;

                // Fire AFTER_TOOL_CALL (or ON_TOOL_EXCEPTION if the result is an
                // error) so JiuwenSaAgent can emit the tool_result card.
                let exception_msg = if is_error {
                    result.get("error").and_then(|e| e.as_str()).map(|s| s.to_string())
                } else {
                    None
                };
                self.fire_tool_event(
                    if is_error { AgentCallbackEvent::OnToolException } else { AgentCallbackEvent::AfterToolCall },
                    &tc_json,
                    tool_name,
                    &tool_args,
                    Some(result),
                    tool_msg.as_ref().map(|m| serde_json::json!({
                        "content": m.content,
                        "name": m.name,
                        "tool_call_id": m.tool_call_id,
                    })),
                    exception_msg.as_deref(),
                )
                .await;

                if let Some(msg) = tool_msg {
                    let tc_id = tool_calls.get(i)
                        .and_then(|tc| tc.id.as_deref())
                        .unwrap_or("");
                    context.add_message(BaseMessage {
                        role: "tool".to_string(),
                        content: msg.content.clone(),
                        name: msg.name.clone(),
                        tool_call_id: Some(tc_id.to_string()),
                        tool_calls: None,
                        reasoning_content: None,
                        metadata: msg.metadata.clone(),
                    })
                    .await;
                }
            }

            // after_tool_call: persist conversation (assistant tool_calls +
            // tool results) so an interrupt/crash mid-loop resumes from the
            // last completed tool round, not from scratch. Mirrors Python's
            // save_contexts(session) calls after each tool round.
            // Clone into the engine (the local `context` stays alive for the
            // next iteration) — ModelContext is cheap to clone (Vec of messages).
            self.context_engine.update_context(session.get_session_id(), context.clone());
            if let Err(e) = self.context_engine.save_contexts(session).await {
                log::warn!("checkpointer save (tool round) failed for session {}: {}",
                    session.get_session_id(), e.message());
            }
        }

        let _ = session.write_stream(OutputSchema::error("Max iterations reached")).await;
        Ok(serde_json::json!({
            "output": "Max iterations reached without completion",
            "result_type": "error",
        }))
    }

    /// Fire a tool-call lifecycle event to all registered rails.
    ///
    /// Builds an `AgentCallbackContext` whose `inputs` is a serialized
    /// `ToolCallInputs` (matching the Java rail contract: tool_call/tool_name/
    /// tool_args/tool_result/tool_msg) and dispatches to each rail's matching
    /// event method. Used at the before/after/exception boundaries of tool
    /// execution in `react_loop_stream` so Java-side `registerCallback` hooks
    /// (which JiuwenSaAgent relies on to emit tool_call/tool_result cards) fire.
    ///
    /// Exceptions swallowed: a rail failure must never break the ReAct loop.
    async fn fire_tool_event(
        &self,
        event: AgentCallbackEvent,
        tool_call: &serde_json::Value,
        tool_name: &str,
        tool_args: &serde_json::Value,
        tool_result: Option<&serde_json::Value>,
        tool_msg: Option<serde_json::Value>,
        exception: Option<&str>,
    ) {
        if self.rails.is_empty() {
            return;
        }
        let inputs = serde_json::json!({
            "tool_call": tool_call,
            "tool_name": tool_name,
            "tool_args": tool_args,
            "tool_result": tool_result,
            "tool_msg": tool_msg,
        });
        let ctx = AgentCallbackContext {
            event: Some(event),
            inputs,
            extra: std::collections::HashMap::new(),
            exception: exception.map(|s| s.to_string()),
            retry_attempt: 0,
            ..AgentCallbackContext::default()
        };
        for rail in &self.rails {
            // Rail event methods return () (default impls are no-ops). One
            // failing rail must not poison the others or the loop — but since
            // they return (), there's nothing to propagate; just call them.
            match event {
                AgentCallbackEvent::BeforeToolCall => rail.before_tool_call(&ctx).await,
                AgentCallbackEvent::AfterToolCall => rail.after_tool_call(&ctx).await,
                AgentCallbackEvent::OnToolException => rail.on_tool_exception(&ctx).await,
                _ => {}
            }
        }
    }
}

#[async_trait]
impl BaseAgent for ReActAgent {
    fn card(&self) -> &AgentCard { &self.card }
    fn ability_manager(&self) -> &AbilityManager { &self.ability_manager }
    fn ability_manager_mut(&mut self) -> &mut AbilityManager { &mut self.ability_manager }
    fn prompt_builder(&self) -> &SystemPromptBuilder { &self.prompt_builder }
    fn prompt_builder_mut(&mut self) -> &mut SystemPromptBuilder { &mut self.prompt_builder }

    async fn register_rail(&mut self, mut rail: Box<dyn AgentRail>) -> Result<(), BaseError> {
        // `init` receives the agent as an opaque `AgentRef` (Java: `init(Object
        // agent)`). ReActAgent implements the empty AgentRef marker trait.
        rail.init(self as &dyn crate::single_agent::rail::AgentRef);
        self.rails.push(rail);
        Ok(())
    }

    async fn invoke(
        &mut self,
        inputs: serde_json::Value,
        session: Option<Session>,
    ) -> Result<serde_json::Value, BaseError> {
        let query = inputs.get("query").and_then(|q| q.as_str()).unwrap_or("")
            .to_string();
        let conversation_id = inputs.get("conversation_id").and_then(|c| c.as_str());

        let mut session = match session {
            Some(s) => s,
            None => create_agent_session(conversation_id, Some(self.card.id())),
        };

        self.react_loop_invoke(&mut session, &query).await
    }

    fn stream(
        self: Box<Self>,
        inputs: serde_json::Value,
        session: Option<Session>,
    ) -> Pin<Box<dyn Stream<Item = OutputSchema> + Send>> {
        let conversation_id = inputs.get("conversation_id").and_then(|c| c.as_str());
        let query = inputs
            .get("query")
            .and_then(|q| q.as_str())
            .unwrap_or("")
            .to_string();
        let agent_id = self.card.id().to_string();

        let mut session = match session {
            Some(s) => s,
            None => create_agent_session(conversation_id, Some(&agent_id)),
        };

        let rx = session.take_stream_rx().unwrap_or_else(|| {
            let (_, rx) = tokio::sync::mpsc::channel(1);
            rx
        });

        // Move the owned agent + session into a worker task that drives the
        // ReAct streaming loop. The loop writes OutputSchema chunks into the
        // session's stream channel (stream_tx); the caller drains `rx`. When
        // the loop finishes (or errors) the task drops the session, dropping
        // stream_tx, which closes the channel and ends the receiver stream.
        // This is the same shape as the JNI/PyO3 streaming bindings, minus
        // the `Arc<Mutex<>>` (the agent here is freshly built per call and
        // owned, not shared across calls).
        tokio::spawn(async move {
            let mut agent = *self;
            let _ = agent.react_loop_stream(&mut session, &query).await;
        });

        Box::pin(tokio_stream::wrappers::ReceiverStream::new(rx))
    }
}
