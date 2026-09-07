//! Result handler for matcher output: builds tasks, commits UA/TA pairs,
//! dispatches immediate tool calls, and emits preset answers / completion
//! signals. Mirrors Java `com.openjiuwen.core.duplexagent.matcher.MatcherResultHandler`.
//!
//! Java is a `final class` with a private constructor + static methods; Rust
//! mirrors that as a unit struct with associated async functions. Java methods
//! taking `Event` for `extractQuery` take `&InputEvent` here (Rust `Event` has
//! no `input_data`; only `InputEvent` carries the query frames). Java threads
//! a live mutable `ModelContext` from `ContextEngine.getContext`; Rust obtains
//! an owned snapshot via `resolve_or_create_context`, mutates it, then writes
//! it back once with `ContextEngine::update_context` (the
//! `InFlightPlaceholderService` precedent). Java `Object abilityManager` +
//! `instanceof AbilityManager` collapses to a concrete `&AbilityManager`.
//! Java `commitUaPair` has overloads taking an `AssistantMessage` or a raw
//! `String` answer; Rust mirrors with `commit_ua_pair` (`&BaseMessage`) and
//! `commit_ua_pair_text` (`Option<&str>`).

use serde_json::{json, Value};
use uuid::Uuid;

use crate::context_engine::context::ModelContext;
use crate::context_engine::engine::ContextEngine;
use crate::controller::modules::task_manager::AsyncTaskManager;
use crate::controller::schema::controller_output::{
    ControllerOutputChunk, ControllerOutputPayload,
};
use crate::controller::schema::data_frame::DataFrame;
use crate::controller::schema::event::{EventType, InputEvent};
use crate::controller::task::{Task, TaskStatus};
use crate::duplexagent::base::duplex_controller_config::DuplexControllerConfig;
use crate::duplexagent::base::duplex_controller_config_support as config_support;
use crate::duplexagent::base::duplex_controller_parallel_support as parallel_support;
use crate::duplexagent::base::duplex_controller_parallel_support::TASK_ID_METADATA_KEY;
use crate::duplexagent::matcher::match_context::MatchContext;
use crate::duplexagent::matcher::match_result::MatchResult;
use crate::duplexagent::matcher::matcher_query_utils::MatcherQueryUtils;
use crate::duplexagent::matcher::matcher_registry::MatcherRegistry;
use crate::duplexagent::schema::result_type_keys::ResultTypeKeys;
use crate::duplexagent::schema::message_stamper as stamper;
use crate::duplexagent::ua::ua_commit_helper::{
    commit_ta_pair, commit_ua_pair, commit_ua_pair_text,
};
use crate::duplexagent::ua::UaCommitListener;
use crate::foundation::llm::message::ToolMessage;
use crate::foundation::llm::{BaseMessage, ToolCall};
use crate::session::agent_session::TaskScopedAgentSessionApi;
use crate::session::stream::OutputSchema;
use crate::single_agent::ability::AbilityManager;

/// Synthetic assistant text used when committing a TA pair for an immediate
/// tool dispatch. Mirrors Java `SYNTHETIC_TA_ASSISTANT_TEXT`.
const SYNTHETIC_TA_ASSISTANT_TEXT: &str = "Tool completed.";

/// Mirrors Java `MatcherResultHandler` (static-only). Unit struct: no state.
pub struct MatcherResultHandler;

impl MatcherResultHandler {
    /// Convenience overload mirroring Java 8-arg `handleForTaskScheduler`:
    /// delegates to the 10-arg form with `uaTurnSeq = 0` and a no-op listener
    /// (Rust `None` == Java `NoOpUaCommitListener`: both skip the callback).
    pub async fn handle_for_task_scheduler_defaults(
        match_result: &MatchResult,
        event: &InputEvent,
        session: &TaskScopedAgentSessionApi,
        matcher_registry: &MatcherRegistry,
        context_engine: &mut ContextEngine,
        task_manager: &AsyncTaskManager,
        ability_manager: &dyn AbilityManager,
        config: Option<&DuplexControllerConfig>,
    ) -> Result<(), String> {
        Self::handle_for_task_scheduler(
            match_result,
            event,
            session,
            matcher_registry,
            context_engine,
            task_manager,
            ability_manager,
            config,
            0,
            None,
        )
        .await
    }

    /// Mirrors Java 10-arg `handleForTaskScheduler`.
    pub async fn handle_for_task_scheduler(
        match_result: &MatchResult,
        event: &InputEvent,
        session: &TaskScopedAgentSessionApi,
        matcher_registry: &MatcherRegistry,
        context_engine: &mut ContextEngine,
        task_manager: &AsyncTaskManager,
        ability_manager: &dyn AbilityManager,
        config: Option<&DuplexControllerConfig>,
        ua_turn_seq: i32,
        listener: Option<&dyn UaCommitListener>,
    ) -> Result<(), String> {
        if config_support::is_session_ua_atomicity_enabled(config) {
            Self::handle_with_ua_atomicity(
                match_result,
                event,
                session,
                matcher_registry,
                context_engine,
                task_manager,
                ability_manager,
                config,
                ua_turn_seq,
                listener,
            )
            .await?;
            return Ok(());
        }

        if match_result.preset_answer().is_some() {
            Self::emit_preset_answer(match_result, event, session, config).await?;
            log::info!(
                "Matcher {} returned presetAnswer directly",
                match_result.matcher_id()
            );
            return Ok(());
        }

        Self::handle_matcher_task(
            match_result,
            event,
            session,
            matcher_registry,
            context_engine,
            task_manager,
            ability_manager,
            config,
        )
        .await
    }

    /// Mirrors Java `handleWithUaAtomicity`.
    async fn handle_with_ua_atomicity(
        match_result: &MatchResult,
        event: &InputEvent,
        session: &TaskScopedAgentSessionApi,
        matcher_registry: &MatcherRegistry,
        context_engine: &mut ContextEngine,
        task_manager: &AsyncTaskManager,
        ability_manager: &dyn AbilityManager,
        config: Option<&DuplexControllerConfig>,
        ua_turn_seq: i32,
        listener: Option<&dyn UaCommitListener>,
    ) -> Result<(), String> {
        let query = MatcherQueryUtils::extract_query(event)
            .map_err(|e| format!("handleForTaskScheduler extractQuery failed: {}", e))?;
        let session_id = session.session_id().to_string();
        // Java guards `if (modelContext != null)`; Rust `resolve_or_create_context`
        // always returns an owned context, so the null branch is dead.
        let mut model_context = Self::resolve_or_create_context(context_engine, &session_id);

        if let Some(preset) = match_result.preset_answer() {
            let answer = Self::value_to_string(preset);
            let task_ref = Self::resolve_task_ref(event);
            commit_ua_pair_text(
                &mut model_context,
                &query,
                Some(&answer),
                &task_ref,
                ua_turn_seq,
                &session_id,
                listener,
            )
            .await;
            context_engine.update_context(&session_id, model_context);
            Self::emit_preset_answer(match_result, event, session, config).await?;
            log::info!(
                "Matcher {} returned presetAnswer with UA commit",
                match_result.matcher_id()
            );
            return Ok(());
        }

        let matcher = matcher_registry.get_matcher_by_id(match_result.matcher_id());
        let task_id = Self::resolve_task_id(event);
        let task_type = Self::resolve_task_type(match_result, config);
        let priority = config.map(|c| c.base.default_task_priority).unwrap_or(1);
        let mut task = Task::new(&session_id, &task_id, &task_type)
            .with_description(&query)
            .with_priority(priority);
        task.context_id = Some(format!("{}_{}", session_id, task_id));

        if let Some(matcher) = matcher {
            let match_context = MatchContext::from_session(session.inner_arc(), context_engine);
            let tool_calls = matcher.build_tool_calls(match_result, &match_context, &task);
            let assistant_message = matcher.build_assistant_message(&tool_calls, match_result);
            commit_ua_pair(
                &mut model_context,
                &query,
                &assistant_message,
                &task_id,
                ua_turn_seq,
                &session_id,
                listener,
            )
            .await;
            Self::set_task_inputs(
                &mut task,
                match_result,
                Some(&tool_calls),
                config,
                session,
                ability_manager,
                Some(&mut model_context),
                &task_id,
                true,
            )
            .await;
            context_engine.update_context(&session_id, model_context);
            task.status = TaskStatus::Submitted;
            task_manager
                .add_task(task)
                .await
                .map_err(|e| e.to_string())?;
            log::info!(
                "Matcher {} created task {} with UA commit, taskType={}",
                match_result.matcher_id(),
                task_id,
                task_type
            );
            return Ok(());
        }

        // Fallback: matcher not found in registry.
        Self::set_task_inputs(
            &mut task,
            match_result,
            None,
            config,
            session,
            ability_manager,
            None,
            &task_id,
            false,
        )
        .await;
        task.status = TaskStatus::Submitted;
        task_manager
            .add_task(task)
            .await
            .map_err(|e| e.to_string())?;
        log::warn!(
            "Matcher {} not found in registry, created fallback task {}",
            match_result.matcher_id(),
            task_id
        );
        Ok(())
    }

    /// Mirrors Java `handleMatcherTask` (non-UA-atomicity path).
    async fn handle_matcher_task(
        match_result: &MatchResult,
        event: &InputEvent,
        session: &TaskScopedAgentSessionApi,
        matcher_registry: &MatcherRegistry,
        context_engine: &mut ContextEngine,
        task_manager: &AsyncTaskManager,
        ability_manager: &dyn AbilityManager,
        config: Option<&DuplexControllerConfig>,
    ) -> Result<(), String> {
        let matcher = matcher_registry.get_matcher_by_id(match_result.matcher_id());
        let session_id = session.session_id().to_string();
        let task_id = Self::resolve_task_id(event);
        let task_type = Self::resolve_task_type(match_result, config);
        let query = MatcherQueryUtils::extract_query(event)
            .map_err(|e| format!("handleForTaskScheduler extractQuery failed: {}", e))?;
        let priority = config.map(|c| c.base.default_task_priority).unwrap_or(1);
        let mut task = Task::new(&session_id, &task_id, &task_type)
            .with_description(&query)
            .with_priority(priority);
        task.context_id = Some(format!("{}_{}", session_id, task_id));

        if let Some(matcher) = matcher {
            let match_context = MatchContext::from_session(session.inner_arc(), context_engine);
            let tool_calls = matcher.build_tool_calls(match_result, &match_context, &task);
            let assistant_message = matcher.build_assistant_message(&tool_calls, match_result);
            let mut model_context = Self::resolve_or_create_context(context_engine, &session_id);
            let to_stamp = vec![assistant_message];
            let stamped = stamper::stamp_list(&to_stamp, &task_id, -1);
            model_context.add_messages(stamped).await;
            Self::set_task_inputs(
                &mut task,
                match_result,
                Some(&tool_calls),
                config,
                session,
                ability_manager,
                Some(&mut model_context),
                &task_id,
                false,
            )
            .await;
            context_engine.update_context(&session_id, model_context);
            task.status = TaskStatus::Submitted;
            task_manager
                .add_task(task)
                .await
                .map_err(|e| e.to_string())?;
            log::info!(
                "Matcher {} created task {}, taskType={}",
                match_result.matcher_id(),
                task_id,
                task_type
            );
            return Ok(());
        }

        // Fallback: matcher not found in registry.
        Self::set_task_inputs(
            &mut task,
            match_result,
            None,
            config,
            session,
            ability_manager,
            None,
            &task_id,
            false,
        )
        .await;
        task.status = TaskStatus::Submitted;
        task_manager
            .add_task(task)
            .await
            .map_err(|e| e.to_string())?;
        log::warn!(
            "Matcher {} not found in registry, created fallback task {}",
            match_result.matcher_id(),
            task_id
        );
        Ok(())
    }

    /// Mirrors Java `sendCompletionSignal`. Emits a final
    /// `all_tasks_processed` controller-output chunk.
    pub async fn send_completion_signal(session: &TaskScopedAgentSessionApi) -> Result<(), String> {
        let chunk = ControllerOutputChunk::new(
            0,
            ControllerOutputPayload::all_tasks_processed(
                "All tasks have been successfully processed",
            ),
        )
        .with_last_chunk();
        session
            .write_stream(chunk.to_output_schema())
            .await
            .map_err(|e| e.to_string())
    }

    /// Mirrors Java `emitPresetAnswer`.
    async fn emit_preset_answer(
        match_result: &MatchResult,
        event: &InputEvent,
        session: &TaskScopedAgentSessionApi,
        config: Option<&DuplexControllerConfig>,
    ) -> Result<(), String> {
        let preset = match_result.preset_answer().unwrap_or(&Value::Null);
        let answer = Self::value_to_string(preset);
        let payload = json!({
            "output": answer,
            "result_type": ResultTypeKeys::ANSWER,
        });

        let stream_task_id = parallel_support::resolve_stream_task_id(&event.base);
        if config_support::is_parallel_session_queries_enabled(config) {
            if let Some(stid) = stream_task_id {
                let completion_payload = ControllerOutputPayload {
                    type_: EventType::TaskCompletion.as_str().to_string(),
                    data: vec![DataFrame::json(payload)],
                    metadata: Some(json!({ TASK_ID_METADATA_KEY: stid.clone() })),
                };
                let chunk = ControllerOutputChunk::new(0, completion_payload).with_last_chunk();
                session
                    .write_stream_for_task(Some(&stid), chunk.to_output_schema())
                    .await
                    .map_err(|e| e.to_string())?;
                return Ok(());
            }
        }

        session
            .write_stream(OutputSchema::new(ResultTypeKeys::ANSWER, 0, payload))
            .await
            .map_err(|e| e.to_string())?;
        Self::send_completion_signal(session).await?;
        Ok(())
    }

    /// Mirrors Java `resolveTaskId`.
    fn resolve_task_id(event: &InputEvent) -> String {
        Self::resolve_task_ref(event)
    }

    /// Mirrors Java `resolveTaskRef`: prefer the stream task id, else a UUID.
    fn resolve_task_ref(event: &InputEvent) -> String {
        parallel_support::resolve_stream_task_id(&event.base)
            .unwrap_or_else(|| Uuid::new_v4().to_string())
    }

    /// Mirrors Java `resolveOrCreateContext`. Java `getContext(null, sessionId)`
    /// / `createContext(null, ...)` collapse to the session-id-keyed context
    /// (Rust `ContextEngine` is session-id keyed with no processor-specs arg).
    fn resolve_or_create_context(
        context_engine: &mut ContextEngine,
        session_id: &str,
    ) -> ModelContext {
        let mut ctx = if let Some(existing) = context_engine.get_context(session_id) {
            existing.clone()
        } else {
            context_engine.create_context(session_id)
        };
        if crate::duplexagent::ua::is_checkpoint_persist_enabled() {
            if let Some(messages) =
                crate::duplexagent::ua::session_shared_context_buffer::load_messages(
                    ctx.session_id(),
                    ctx.context_id(),
                )
            {
                ctx.set_messages(messages);
                context_engine.update_context(session_id, ctx.clone());
            }
        }
        ctx
    }

    /// Mirrors Java 9-arg `setTaskInputs` (the 8-arg overload delegates with
    /// `taAtomicityEnabled = false`; callers pass the flag explicitly here).
    async fn set_task_inputs(
        task: &mut Task,
        match_result: &MatchResult,
        tool_calls: Option<&[ToolCall]>,
        config: Option<&DuplexControllerConfig>,
        session: &TaskScopedAgentSessionApi,
        ability_manager: &dyn AbilityManager,
        model_context: Option<&mut ModelContext>,
        task_id: &str,
        ta_atomicity_enabled: bool,
    ) {
        match tool_calls {
            Some(tc) if !tc.is_empty() => {
                if Self::should_dispatch_immediately(config) {
                    Self::dispatch_tool_calls(
                        tc,
                        session,
                        ability_manager,
                        model_context,
                        task_id,
                        ta_atomicity_enabled,
                    )
                    .await;
                }
                task.inputs = tc
                    .iter()
                    .map(|c| DataFrame::json(serde_json::to_value(c).unwrap_or(Value::Null)))
                    .collect();
            }
            _ => {
                // Java: `else if (params != null) setInputs([params]); else
                // setInputs([])`. Rust `params()` is `Option<&HashMap>`:
                // `Some(map)` (even an empty map) mirrors the non-null branch
                // -> one JSON frame; `None` (Java null, noMatch/qaMatched)
                // mirrors the null branch -> empty inputs.
                match match_result.params() {
                    Some(params) => {
                        task.inputs = vec![DataFrame::json(
                            serde_json::to_value(params).unwrap_or(Value::Null),
                        )];
                    }
                    None => {
                        task.inputs = Vec::new();
                    }
                }
            }
        }
    }

    /// Mirrors Java `shouldDispatchImmediately`.
    fn should_dispatch_immediately(config: Option<&DuplexControllerConfig>) -> bool {
        config_support::is_immediate_matcher_tool_dispatch_enabled(config)
    }

    /// Mirrors Java 6-arg `dispatchToolCalls`. Java `instanceof AbilityManager`
    /// collapses (always true; `ability_manager` is already concrete). Java
    /// `executeSingleToolCall(toolCall, session, "")` threads the live
    /// `AgentSessionApi`; Rust `execute_single_tool_call` takes
    /// `Option<&Session>` and documents the session as unused on the rust
    /// invoke path, so `None` is passed (documented gap). The tag `""` is
    /// documented-ignored by the rust path, so `None` is passed.
    async fn dispatch_tool_calls(
        tool_calls: &[ToolCall],
        _session: &TaskScopedAgentSessionApi,
        ability_manager: &dyn AbilityManager,
        model_context: Option<&mut ModelContext>,
        task_id: &str,
        ta_atomicity_enabled: bool,
    ) {
        let mut tool_messages: Vec<ToolMessage> = Vec::new();
        for tool_call in tool_calls {
            match ability_manager
                .execute_single_tool_call(tool_call, None, None)
                .await
            {
                Ok(entry) => {
                    if let Some(tm) = entry.tool_message {
                        tool_messages.push(tm);
                    }
                }
                Err(e) => log::error!(
                    "Immediate matcher tool dispatch failed for {}: {}",
                    tool_call.name,
                    e
                ),
            }
        }

        // Java: `if (modelContext == null || toolMessages.isEmpty()) return;`.
        let model_context = match model_context {
            Some(mc) => mc,
            None => return,
        };
        if tool_messages.is_empty() {
            return;
        }

        let tool_bases: Vec<BaseMessage> = tool_messages
            .iter()
            .map(Self::tool_message_to_base)
            .collect();
        if ta_atomicity_enabled {
            let synthetic = BaseMessage {
                role: "assistant".to_string(),
                content: Value::String(SYNTHETIC_TA_ASSISTANT_TEXT.to_string()),
                name: None,
                tool_call_id: None,
                tool_calls: None,
                reasoning_content: None,
                metadata: None,
            };
            commit_ta_pair(model_context, &tool_bases, &synthetic, task_id, 0).await;
        } else {
            // Java 2-arg `stamp(toolMessages, taskId)` -> `stamp_list` round = -1.
            let stamped = stamper::stamp_list(&tool_bases, task_id, -1);
            model_context.add_messages(stamped).await;
        }
    }

    /// Mirrors Java `resolveTaskType`.
    fn resolve_task_type(
        match_result: &MatchResult,
        config: Option<&DuplexControllerConfig>,
    ) -> String {
        match match_result.task_type() {
            Some(t) if !t.trim().is_empty() => t.to_string(),
            _ => config_support::resolve_default_task_type(config),
        }
    }

    /// Mirrors Java `String.valueOf(Object)` for a preset-answer value: a JSON
    /// string is unwrapped (no quotes); anything else uses its JSON/textual
    /// representation (`Null` -> `"null"`, `Bool`/`Number`/`Object`/`Array` ->
    /// `to_string()`).
    fn value_to_string(v: &Value) -> String {
        match v {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        }
    }

    /// Convert a `ToolMessage` to a `BaseMessage` (role `"tool"`), mirroring the
    /// private helper duplicated in `react_loop` (there is no
    /// `From<ToolMessage> for BaseMessage`).
    fn tool_message_to_base(tm: &ToolMessage) -> BaseMessage {
        BaseMessage {
            role: "tool".to_string(),
            content: tm.content.clone(),
            name: tm.name.clone(),
            tool_call_id: Some(tm.tool_call_id.clone()),
            tool_calls: None,
            reasoning_content: None,
            metadata: tm.metadata.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use serde_json::json;

    use super::*;
    use crate::context_engine::context_engine_config::ContextEngineConfig;
    use crate::context_engine::engine::ContextEngine;
    use crate::controller::config::ControllerConfig;
    use crate::controller::modules::task_manager::AsyncTaskManager;
    use crate::controller::schema::event::InputEvent;
    use crate::controller::task::TaskFilter;
    use crate::duplexagent::base::duplex_controller_config::DuplexControllerConfig;
    use crate::duplexagent::matcher::match_context::MatchContext;
    use crate::duplexagent::matcher::match_result::MatchResult;
    use crate::duplexagent::matcher::matcher_registry::MatcherRegistry;
    use crate::duplexagent::matcher::task_matcher::TaskMatcher;
    use crate::foundation::llm::tool_call::ToolCall;
    use crate::session::agent_session::{AgentCard, TaskScopedAgentSessionApi};
    use crate::single_agent::ability::{AbilityManager, BaseAbilityManager};

    /// Stub matcher that always builds a single `search` tool call.
    struct StubMatcher;
    impl TaskMatcher for StubMatcher {
        fn get_priority(&self) -> i32 {
            0
        }
        fn get_matcher_id(&self) -> &str {
            "stub"
        }
        fn match_query(&self, _query: &str, _context: &MatchContext) -> MatchResult {
            MatchResult::no_match("stub", 0)
        }
        fn build_tool_calls(
            &self,
            _result: &MatchResult,
            _context: &MatchContext,
            _task: &Task,
        ) -> Vec<ToolCall> {
            vec![ToolCall::new("call-1", "search", "{}")]
        }
    }

    fn session_for(sid: &str) -> TaskScopedAgentSessionApi {
        TaskScopedAgentSessionApi::new(Some(sid), None, AgentCard::None, None)
    }

    /// An `InputEvent` whose `stream_task_id` metadata resolves to `task_id`
    /// (so `resolve_task_id` is deterministic).
    fn input_with_task_id(text: &str, task_id: &str) -> InputEvent {
        let mut event = InputEvent::from_text(text);
        event.base.metadata = Some(json!({ "stream_task_id": task_id }));
        event
    }

    #[tokio::test]
    async fn preset_answer_emits_answer_stream() {
        let session = session_for("preset-sess");
        let mut engine = ContextEngine::new(ContextEngineConfig::default());
        let task_mgr = AsyncTaskManager::new(ControllerConfig::default());
        let registry = MatcherRegistry::new();
        let ability = BaseAbilityManager::new();
        let config = DuplexControllerConfig::default();
        let mr = MatchResult::qa_matched("qa", 0, json!("hello answer"));

        MatcherResultHandler::handle_for_task_scheduler_defaults(
            &mr,
            &InputEvent::from_text("hi"),
            &session,
            &registry,
            &mut engine,
            &task_mgr,
            &ability,
            Some(&config),
        )
        .await
        .unwrap();

        // Preset-answer path: an `answer` frame then a completion signal.
        let mut rx = session.take_stream_receiver().expect("receiver");
        let first = rx.recv().await.expect("first frame");
        assert_eq!(first.type_, "answer");
        assert_eq!(first.payload["output"], "hello answer");
        assert_eq!(first.payload["result_type"], "answer");
        // No task is created on the preset-answer path.
        let tasks = task_mgr
            .get_task(&TaskFilter::by_task_id("preset-sess"))
            .await
            .unwrap();
        assert!(tasks.is_empty());
    }

    #[tokio::test]
    async fn fallback_creates_task_with_params_inputs() {
        let session = session_for("fb-sess");
        let mut engine = ContextEngine::new(ContextEngineConfig::default());
        let task_mgr = AsyncTaskManager::new(ControllerConfig::default());
        let registry = MatcherRegistry::new(); // no matcher registered -> fallback
        let ability = BaseAbilityManager::new();
        let config = DuplexControllerConfig::default();
        let mut params = std::collections::HashMap::new();
        params.insert("key".to_string(), json!("value"));
        let mr = MatchResult::matched_with("none", 0, "nav", params);
        let event = input_with_task_id("go", "fb-task");

        MatcherResultHandler::handle_for_task_scheduler_defaults(
            &mr,
            &event,
            &session,
            &registry,
            &mut engine,
            &task_mgr,
            &ability,
            Some(&config),
        )
        .await
        .unwrap();

        let tasks = task_mgr
            .get_task(&TaskFilter::by_task_id("fb-task"))
            .await
            .unwrap();
        assert_eq!(tasks.len(), 1);
        let task = &tasks[0];
        assert_eq!(task.status, TaskStatus::Submitted);
        assert_eq!(task.context_id.as_deref(), Some("fb-sess_fb-task"));
        // Params branch: a single JSON frame carrying the params map.
        assert_eq!(task.inputs.len(), 1);
        match &task.inputs[0] {
            DataFrame::Json { data } => assert_eq!(data["key"], "value"),
            other => panic!("expected Json frame, got {:?}", other),
        }
    }

    #[tokio::test]
    async fn no_match_fallback_yields_empty_inputs() {
        // A non-matched result (Java `params == null`) that reaches the
        // matcher-not-found fallback must yield an empty inputs list, not a
        // stray `{}` frame. Mirrors Java `setTaskInputs` null branch.
        let session = session_for("nm-sess");
        let mut engine = ContextEngine::new(ContextEngineConfig::default());
        let task_mgr = AsyncTaskManager::new(ControllerConfig::default());
        let registry = MatcherRegistry::new(); // no matcher registered -> fallback
        let ability = BaseAbilityManager::new();
        let config = DuplexControllerConfig::default();
        let mr = MatchResult::no_match("none", 0);
        let event = input_with_task_id("go", "nm-task");

        MatcherResultHandler::handle_for_task_scheduler_defaults(
            &mr,
            &event,
            &session,
            &registry,
            &mut engine,
            &task_mgr,
            &ability,
            Some(&config),
        )
        .await
        .unwrap();

        let tasks = task_mgr
            .get_task(&TaskFilter::by_task_id("nm-task"))
            .await
            .unwrap();
        assert_eq!(tasks.len(), 1);
        let task = &tasks[0];
        assert_eq!(task.status, TaskStatus::Submitted);
        // Null-params branch: empty inputs (no `{}` frame).
        assert!(
            task.inputs.is_empty(),
            "expected empty inputs, got {:?}",
            task.inputs
        );
    }

    #[tokio::test]
    async fn matcher_branch_creates_task_with_tool_call_inputs() {
        let session = session_for("m-sess");
        let mut engine = ContextEngine::new(ContextEngineConfig::default());
        let task_mgr = AsyncTaskManager::new(ControllerConfig::default());
        let registry = MatcherRegistry::new();
        registry.register_matcher(Arc::new(StubMatcher));
        let ability = BaseAbilityManager::new();
        let config = DuplexControllerConfig::default();
        let mr = MatchResult::matched_with("stub", 0, "nav", std::collections::HashMap::new());
        let event = input_with_task_id("go", "m-task");

        MatcherResultHandler::handle_for_task_scheduler_defaults(
            &mr,
            &event,
            &session,
            &registry,
            &mut engine,
            &task_mgr,
            &ability,
            Some(&config),
        )
        .await
        .unwrap();

        let tasks = task_mgr
            .get_task(&TaskFilter::by_task_id("m-task"))
            .await
            .unwrap();
        assert_eq!(tasks.len(), 1);
        let task = &tasks[0];
        assert_eq!(task.status, TaskStatus::Submitted);
        // Tool-call branch (immediate dispatch disabled by default): a single
        // JSON frame carrying the serialized tool call.
        assert_eq!(task.inputs.len(), 1);
        match &task.inputs[0] {
            DataFrame::Json { data } => assert_eq!(data["name"], "search"),
            other => panic!("expected Json frame, got {:?}", other),
        }
        // The assistant message was stamped into the model context + persisted.
        let ctx = engine.get_context("m-sess").expect("context persisted");
        assert!(ctx.get_messages().iter().any(|m| m.role == "assistant"));
    }
}
