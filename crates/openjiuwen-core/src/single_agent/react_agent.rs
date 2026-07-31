use async_trait::async_trait;
use futures::Stream;
use std::pin::Pin;
use std::sync::Arc;

use crate::common::exception::{BaseError, StatusCode, build_error};
use crate::context_engine::context::ModelContext;
use crate::context_engine::engine::ContextEngine;
use crate::foundation::llm::chunk::AssistantMessageChunk;
use crate::foundation::llm::message::{AssistantMessage, BaseMessage, SystemMessage};
use crate::foundation::llm::model::Model;
use crate::foundation::tool::schema::ToolInfo;
use crate::session::session::{Session, create_agent_session};
use crate::session::stream::OutputSchema;
use crate::single_agent::ability::{AbilityManager, BaseAbilityManager};
use crate::single_agent::agent_callback_manager::{AgentCallback, AgentCallbackManager};
use crate::single_agent::base::BaseAgent;
use crate::single_agent::card::AgentCard;
use crate::single_agent::prompt_builder::{PromptSection, SystemPromptBuilder};
use crate::single_agent::rail::{
    AgentCallbackContext, AgentCallbackEvent, AgentRail,
};
use crate::single_agent::react_config::ReActAgentConfig;
use crate::single_agent::skills::{GitHubTree, SkillUtil};

/// ReActAgent — Reasoning + Acting paradigm agent implementation.
///
/// ReAct loop: Reasoning -> Acting -> Observation -> Repeat
///
/// Input format: {"query": "...", "conversation_id": "..."}
/// Output format: {"output": "...", "result_type": "answer|error"}
pub struct ReActAgent {
    card: AgentCard,
    config: ReActAgentConfig,
    ability_manager: BaseAbilityManager,
    prompt_builder: SystemPromptBuilder,
    llm: Option<Model>,
    context_engine: ContextEngine,
    /// Callback/rail registry. Absorbs java `BaseAgent.agentCallbackManager`
    /// (rails + standalone callbacks), dispatching in-process via
    /// [`AgentCallbackManager::execute`] (rust has no `Runner.callbackFramework()`
    /// global registry). Replaces the prior `rails: Vec<Box<dyn AgentRail>>` +
    /// hand-rolled `fire_tool_event` dispatch.
    callback_manager: AgentCallbackManager,
    /// Lazy-initialized skill registry. `None` until `lazy_init_skill` runs with
    /// a non-empty `sys_operation_id` (mirrors java `BaseAgent.skillUtil`).
    skill_util: Option<SkillUtil>,
}

impl crate::single_agent::rail::AgentRef for ReActAgent {}

impl ReActAgent {
    pub fn new(card: AgentCard) -> Self {
        let config = ReActAgentConfig::default();
        let mut context_engine = ContextEngine::new(config.context_engine_config.clone());
        context_engine.set_processor_specs(config.context_processors.clone());

        let mut agent = Self {
            card: card.clone(),
            config,
            ability_manager: BaseAbilityManager::new(),
            prompt_builder: SystemPromptBuilder::new(),
            llm: None,
            context_engine,
            callback_manager: AgentCallbackManager::new(card.id()),
            skill_util: None,
        };
        // java `BaseAgent` ctor calls `lazyInitSkill()`; with the default config
        // `sys_operation_id` is `None`, so this is a no-op here (parity).
        agent.lazy_init_skill();
        agent
    }

    pub fn with_config(card: AgentCard, config: ReActAgentConfig) -> Self {
        let mut context_engine = ContextEngine::new(config.context_engine_config.clone());
        context_engine.set_processor_specs(config.context_processors.clone());

        let mut agent = Self {
            card: card.clone(),
            config,
            ability_manager: BaseAbilityManager::new(),
            prompt_builder: SystemPromptBuilder::new(),
            llm: None,
            context_engine,
            callback_manager: AgentCallbackManager::new(card.id()),
            skill_util: None,
        };
        // Parity with java ctor: lazy-init the skill registry if the config
        // carries a sys_operation_id. The prompt builder is intentionally left
        // empty here (matching the prior rust behavior) - it is populated by
        // `configure()` / `rebuild_prompt_builder_from_config()` when the host
        // applies a config explicitly.
        agent.lazy_init_skill();
        agent
    }

    /// Configure the agent. Replaces config and resets LLM if provider changed.
    ///
    /// Mirrors java `ReActAgent.configure(ReActAgentConfig)`: resets the LLM
    /// when the model provider/key/base changes, rebuilds the context engine
    /// when its config changes, (re)inits the skill registry when
    /// `sys_operation_id` changes, and rebuilds the prompt builder from the
    /// new config. `initMemoryScope` (LongTermMemory) is deferred - see
    /// [`Self::init_memory_scope`].
    pub fn configure(&mut self, config: ReActAgentConfig) -> &mut Self {
        let old_config = std::mem::replace(&mut self.config, config);

        // Reset LLM if model config changed.
        if old_config.model_provider != self.config.model_provider
            || old_config.api_key != self.config.api_key
            || old_config.api_base != self.config.api_base
        {
            self.llm = None;
        }

        // Rebuild context engine if its config changed.
        if old_config.context_engine_config != self.config.context_engine_config {
            self.context_engine = ContextEngine::new(self.config.context_engine_config.clone());
        }
        // (Re)apply processor specs so a configure() with new processors takes
        // effect on subsequently-created contexts.
        self.context_engine.set_processor_specs(self.config.context_processors.clone());

        // Re-init memory scope if changed (deferred - LongTermMemory not ported).
        if old_config.mem_scope_id != self.config.mem_scope_id {
            self.init_memory_scope();
        }

        // Reset skill registry if sys_operation_id changed.
        if old_config.sys_operation_id != self.config.sys_operation_id {
            self.lazy_init_skill();
        }

        self.rebuild_prompt_builder_from_config();

        self
    }

    /// Rebuild the prompt builder from the current config. Mirrors java
    /// `rebuildPromptBuilderFromConfig()`: collects the `system` role messages
    /// from `prompt_template` into an identity section, and constructs the
    /// builder with the config's `prompt_mode` (java 2-arg ctor
    /// `new SystemPromptBuilder(DEFAULT_LANGUAGE, promptMode)`).
    fn rebuild_prompt_builder_from_config(&mut self) {
        let system_content = self.config.prompt_template.iter()
            .filter_map(|msg| {
                if msg.get("role").and_then(|r| r.as_str()) == Some("system") {
                    msg.get("content").and_then(|c| c.as_str())
                } else {
                    None
                }
            })
            .collect::<Vec<_>>()
            .join("\n\n");

        self.prompt_builder = SystemPromptBuilder::with_language_mode(
            crate::single_agent::prompt_builder::DEFAULT_LANGUAGE,
            &self.config.prompt_mode,
        );
        self.prompt_builder.add_section(PromptSection::single(
            "cn", "identity", system_content, 10,
        ));
    }

    /// Lazy-init the skill registry from the config's `sys_operation_id`.
    /// Mirrors java `BaseAgent.lazyInitSkill()`: creates a `SkillUtil` on first
    /// sight of a non-empty sys op id, or updates the existing one's id.
    /// No-op when `sys_operation_id` is `None`.
    fn lazy_init_skill(&mut self) {
        let Some(sysop) = self.config.sys_operation_id.as_ref() else {
            return;
        };
        if sysop.is_empty() {
            return;
        }
        if let Some(util) = self.skill_util.as_mut() {
            util.set_sys_operation_id(sysop);
        } else {
            self.skill_util = Some(SkillUtil::new(sysop));
        }
    }

    /// Initialize the long-term memory scope. **Deferred**: rust has no
    /// `LongTermMemory` singleton (the memory module is a separate proposal).
    /// Kept as a no-op stub so `configure`'s parity flow (java calls
    /// `initMemoryScope` when `memScopeId` changes) compiles and is documented;
    /// the actual memory-scope wiring lands with the memory module sink.
    fn init_memory_scope(&self) {
        // no-op: LongTermMemory not yet ported (see plan §DEFER).
    }

    /// Return the active LLM instance, or `None` when it has not been
    /// initialized. Mirrors java `peekLlm()`. Does NOT lazy-create (use
    /// [`Self::get_llm`] for the lazy-create path).
    pub fn peek_llm(&self) -> Option<&Model> {
        self.llm.as_ref()
    }

    /// Override the active LLM instance for subsequent model calls. Mirrors java
    /// `setLlm(Model)`: a `None` clears the override and lets the agent lazily
    /// rebuild from configuration on the next [`Self::get_llm`].
    pub fn set_llm(&mut self, llm: Option<Model>) {
        self.llm = llm;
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

            let ctx = AgentCallbackContext::new();
            let results = self
                .ability_manager
                .execute(&ctx, &tool_calls, Some(&*session), None)
                .await;

            for (i, entry) in results.iter().enumerate() {
                if let Some(msg) = &entry.tool_message {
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

            let ctx = AgentCallbackContext::new();
            let results = self
                .ability_manager
                .execute(&ctx, &tool_calls, Some(&*session), None)
                .await;

            for (i, entry) in results.iter().enumerate() {
                let result = &entry.result;
                let tool_msg = &entry.tool_message;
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

                if let Some(msg) = tool_msg.as_ref() {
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
        if !self.callback_manager.has_hooks(event) {
            return;
        }
        let inputs = serde_json::json!({
            "tool_call": tool_call,
            "tool_name": tool_name,
            "tool_args": tool_args,
            "tool_result": tool_result,
            "tool_msg": tool_msg,
        });
        let mut ctx = AgentCallbackContext {
            event: Some(event),
            inputs,
            extra: std::collections::HashMap::new(),
            exception: exception.map(|s| s.to_string()),
            retry_attempt: 0,
            ..AgentCallbackContext::default()
        };
        self.callback_manager.execute(event, &mut ctx).await;
    }
}

#[async_trait]
impl BaseAgent for ReActAgent {
    fn card(&self) -> &AgentCard { &self.card }
    fn ability_manager(&self) -> &BaseAbilityManager { &self.ability_manager }
    fn ability_manager_mut(&mut self) -> &mut BaseAbilityManager { &mut self.ability_manager }
    fn prompt_builder(&self) -> &SystemPromptBuilder { &self.prompt_builder }
    fn prompt_builder_mut(&mut self) -> &mut SystemPromptBuilder { &mut self.prompt_builder }

    fn agent_callback_manager(&self) -> &AgentCallbackManager {
        &self.callback_manager
    }

    fn agent_callback_manager_mut(&mut self) -> &mut AgentCallbackManager {
        &mut self.callback_manager
    }

    /// Mirrors java `BaseAgent.configure(Object)`. The trait dispatch path
    /// takes a `serde_json::Value` (object-safe; java `Object`); the concrete
    /// [`ReActAgent::configure`] (takes `ReActAgentConfig`) is the host path
    /// used by the PyO3 bindings. Here we deserialize the value into a
    /// `ReActAgentConfig` and delegate.
    async fn configure(&mut self, config: serde_json::Value) -> Result<(), BaseError> {
        let cfg: ReActAgentConfig = if config.is_null() {
            ReActAgentConfig::default()
        } else {
            serde_json::from_value(config).map_err(|e| {
                build_error(
                    StatusCode::ConfigError,
                    format!("invalid ReActAgentConfig: {}", e),
                )
            })?
        };
        ReActAgent::configure(self, cfg);
        Ok(())
    }

    fn get_config(&self) -> serde_json::Value {
        serde_json::to_value(&self.config).unwrap_or(serde_json::Value::Null)
    }

    /// Register skills from a path holder. Mirrors java
    /// `BaseAgent.registerSkill(skillPath)`: lazy-inits the `SkillUtil`, then
    /// delegates. `skill_path` is a JSON string or array of strings.
    fn register_skill(&mut self, skill_path: &serde_json::Value) {
        self.lazy_init_skill();
        if let Some(util) = self.skill_util.as_mut() {
            util.register_skills(skill_path);
        }
    }

    /// Register remote skills from GitHub. Mirrors java
    /// `registerRemoteSkills(skillsDir, githubTree, token)`: delegates to the
    /// `SkillUtil` (lazy-inited first so a host can call this before
    /// `register_skill`).
    async fn register_remote_skills(
        &mut self,
        skills_dir: &str,
        github_tree: &GitHubTree,
        token: Option<&str>,
    ) -> Result<(), BaseError> {
        self.lazy_init_skill();
        if let Some(util) = self.skill_util.as_mut() {
            util.register_remote_skills(skills_dir, github_tree, token)
                .await
                .map_err(|e| BaseError::from(&e))?;
        }
        Ok(())
    }

    /// Register a standalone callback for an event. Mirrors java
    /// `BaseAgent.registerCallback(event, callback, priority)` -> forwards to
    /// the agent's callback manager.
    fn register_callback(
        &mut self,
        event: AgentCallbackEvent,
        callback: Arc<dyn AgentCallback>,
        priority: i32,
    ) {
        self.callback_manager.register_callback(event, callback, priority);
    }

    /// Unregister a rail. Mirrors java `BaseAgent.unregisterRail(rail)`: removes
    /// it from the manager, then runs `uninit` and removes the rail's tools
    /// from the `AbilityManager`. The manager matches by raw pointer identity
    /// (rust has no `Object.equals`).
    async fn unregister_rail(&mut self, rail: &dyn AgentRail) -> Result<(), BaseError> {
        let key = rail as *const dyn AgentRail as *const () as usize;
        let removed = self.callback_manager.unregister_rail_by_key(key);
        if let Some(mut r) = removed {
            r.uninit(self as &dyn crate::single_agent::rail::AgentRef);
            // Drop the rail's tools from the ability manager (java parity).
            for tool in r.tools() {
                self.ability_manager.remove(tool.name());
            }
        }
        Ok(())
    }

    /// Dispatch a callback event to all registered rails/callbacks. Mirrors
    /// java `BaseAgent.fireCallbackEvent(event, ctx)` ->
    /// `agentCallbackManager.execute`.
    fn fire_callback_event<'a, 'b>(
        &'b self,
        event: AgentCallbackEvent,
        ctx: &'b mut AgentCallbackContext<'a>,
    ) -> Pin<Box<dyn std::future::Future<Output = ()> + Send + 'b>>
    where
        'a: 'b,
    {
        Box::pin(self.callback_manager.execute(event, ctx))
    }

    async fn register_rail(&mut self, mut rail: Box<dyn AgentRail>) -> Result<(), BaseError> {
        // `init` receives the agent as an opaque `AgentRef` (Java: `init(Object
        // agent)`). ReActAgent implements the empty AgentRef marker trait.
        rail.init(self as &dyn crate::single_agent::rail::AgentRef);
        // Add the rail's tools to the ability manager (java `BaseAgent.registerRail`
        // loops `rail.tools()` into `abilityManager.add`).
        for tool in rail.tools() {
            self.ability_manager.add(tool);
        }
        self.callback_manager.register_rail(rail);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::foundation::tool::base::ToolCard;
    use crate::single_agent::prompt_builder::PromptSection;
    use std::sync::{Arc, Mutex};

    /// Build a config with the given system-role prompt content, prompt mode,
    /// and optional `sys_operation_id`.
    fn config_with(system_content: &str, prompt_mode: &str, sysop: Option<&str>) -> ReActAgentConfig {
        let mut cfg = ReActAgentConfig::default();
        if !system_content.is_empty() {
            cfg.prompt_template = vec![serde_json::json!({
                "role": "system",
                "content": system_content,
            })];
        }
        cfg.prompt_mode = prompt_mode.to_string();
        cfg.sys_operation_id = sysop.map(|s| s.to_string());
        cfg
    }

    #[test]
    fn peek_llm_none_on_new_agent() {
        let agent = ReActAgent::new(AgentCard::new("a1", "A", ""));
        assert!(agent.peek_llm().is_none());
    }

    #[test]
    fn set_llm_clear_overrides_to_none() {
        let mut agent = ReActAgent::new(AgentCard::new("a1", "A", ""));
        // set_llm(None) on an uninitialized agent stays None (clears override).
        agent.set_llm(None);
        assert!(agent.peek_llm().is_none());
    }

    #[test]
    fn lazy_init_skill_noop_without_sysop() {
        let agent = ReActAgent::new(AgentCard::new("a1", "A", ""));
        assert!(agent.skill_util.is_none());
    }

    #[test]
    fn lazy_init_skill_creates_skill_util_for_sysop() {
        let agent = ReActAgent::with_config(
            AgentCard::new("a1", "A", ""),
            config_with("", "full", Some("sysop-1")),
        );
        assert!(agent.skill_util.is_some());
    }

    #[test]
    fn configure_applies_identity_section() {
        let mut agent = ReActAgent::new(AgentCard::new("a1", "A", ""));
        agent.configure(config_with("hello-system", "full", None));
        assert!(agent.prompt_builder().build().contains("hello-system"));
    }

    #[test]
    fn configure_prompt_mode_none_excludes_non_identity_sections() {
        let mut agent = ReActAgent::new(AgentCard::new("a1", "A", ""));
        agent.configure(config_with("id-content", "none", None));
        agent
            .prompt_builder_mut()
            .add_section(PromptSection::single("cn", "extra", "EXTRA", 5));
        let built = agent.prompt_builder().build();
        assert!(built.contains("id-content"));
        assert!(!built.contains("EXTRA"));
    }

    #[test]
    fn configure_prompt_mode_full_includes_non_identity_sections() {
        let mut agent = ReActAgent::new(AgentCard::new("a1", "A", ""));
        agent.configure(config_with("id-content", "full", None));
        agent
            .prompt_builder_mut()
            .add_section(PromptSection::single("cn", "extra", "EXTRA", 5));
        let built = agent.prompt_builder().build();
        assert!(built.contains("EXTRA"));
    }

    #[tokio::test]
    async fn trait_configure_deserializes_value() {
        let mut agent = ReActAgent::new(AgentCard::new("a1", "A", ""));
        let val = serde_json::json!({
            "prompt_mode": "full",
            "prompt_template": [{"role": "system", "content": "from-json"}],
        });
        BaseAgent::configure(&mut agent, val).await.unwrap();
        assert!(agent.prompt_builder().build().contains("from-json"));
    }

    #[tokio::test]
    async fn trait_configure_rejects_invalid_value() {
        let mut agent = ReActAgent::new(AgentCard::new("a1", "A", ""));
        let err = BaseAgent::configure(&mut agent, serde_json::json!("not-an-object"))
            .await
            .unwrap_err();
        assert_eq!(err.status(), StatusCode::ConfigError);
    }

    #[test]
    fn get_config_serializes_config() {
        let mut agent = ReActAgent::new(AgentCard::new("a1", "A", ""));
        agent.configure(config_with("", "minimal", Some("sysop-x")));
        let cfg = agent.get_config();
        assert_eq!(
            cfg.get("prompt_mode").and_then(|v| v.as_str()),
            Some("minimal")
        );
        assert_eq!(
            cfg.get("sys_operation_id").and_then(|v| v.as_str()),
            Some("sysop-x")
        );
    }

    // --- callback manager wiring ---

    /// A test rail that exposes tools and records the tool-lifecycle events it
    /// receives (mirrors the `RecordingRail` pattern in agent_callback_manager).
    struct ToolRail {
        tools: Vec<ToolCard>,
        events: Arc<Mutex<Vec<AgentCallbackEvent>>>,
    }

    #[async_trait]
    impl AgentRail for ToolRail {
        fn tools(&self) -> Vec<ToolCard> {
            self.tools.clone()
        }
        async fn before_tool_call(&self, _ctx: &AgentCallbackContext<'_>) {
            self.events
                .lock()
                .unwrap()
                .push(AgentCallbackEvent::BeforeToolCall);
        }
        async fn after_tool_call(&self, _ctx: &AgentCallbackContext<'_>) {
            self.events
                .lock()
                .unwrap()
                .push(AgentCallbackEvent::AfterToolCall);
        }
    }

    #[tokio::test]
    async fn register_rail_adds_rail_tools_to_ability_manager() {
        let mut agent = ReActAgent::new(AgentCard::new("a1", "A", ""));
        let rail = Box::new(ToolRail {
            tools: vec![ToolCard::new("t1", "search", "search the web")],
            events: Arc::new(Mutex::new(vec![])),
        });
        agent.register_rail(rail).await.unwrap();
        let infos = agent.ability_manager().list_tool_info();
        assert!(infos.iter().any(|t| t.name == "search"));
    }

    #[tokio::test]
    async fn fire_tool_event_dispatches_via_callback_manager() {
        let mut agent = ReActAgent::new(AgentCard::new("a1", "A", ""));
        let events = Arc::new(Mutex::new(vec![]));
        let rail = Box::new(ToolRail {
            tools: vec![],
            events: events.clone(),
        });
        agent.register_rail(rail).await.unwrap();
        agent
            .fire_tool_event(
                AgentCallbackEvent::BeforeToolCall,
                &serde_json::Value::Null,
                "search",
                &serde_json::Value::Null,
                None,
                None,
                None,
            )
            .await;
        assert!(events
            .lock()
            .unwrap()
            .contains(&AgentCallbackEvent::BeforeToolCall));
    }

    #[tokio::test]
    async fn fire_tool_event_noop_without_hooks() {
        let agent = ReActAgent::new(AgentCard::new("a1", "A", ""));
        // No rails/callbacks registered -> fire is a no-op (must not panic).
        agent
            .fire_tool_event(
                AgentCallbackEvent::BeforeToolCall,
                &serde_json::Value::Null,
                "search",
                &serde_json::Value::Null,
                None,
                None,
                None,
            )
            .await;
    }
}
