//! Message handler utility methods for legacy controllers. Mirrors Java
//! `com.openjiuwen.core.controller.legacy.utils.MessageHandlerUtils` (itself a
//! mirror of Python's `MessageHandlerUtils`).
//!
//! Java exposes these as `static` methods on a final utility class with a
//! private constructor. Rust uses a unit struct [`MessageHandlerUtils`] with
//! associated functions.
//!
//! Divergences (documented):
//! - Java methods take a `Session` and call `session.getSessionId()`; the rust
//!   helpers take `session_id: &str` directly (the caller extracts it). Every
//!   java usage only consults the session id.
//! - Java `ContextEngine.getContext(null, sessionId)` (two-arg) becomes
//!   `ContextEngine::get_context(session_id)` (single-arg) - rust's engine
//!   keys contexts by session id only.
//! - Mutating helpers (`add_user_message` / `add_ai_message` / `add_tool_result`)
//!   take `&mut ContextEngine` and use the clone -> mutate -> `update_context`
//!   pattern (the sunk `IntentRecognizer` precedent), since `ModelContext::
//!   add_messages` requires `&mut self`.
//! - `add_tool_result`: java's `taskResult instanceof OutputSchema` branch is
//!   dropped - legacy `EventContent.task_result` is a `serde_json::Value`, not
//!   an `OutputSchema`, so the branch is unreachable in rust.

use serde_json::{Map, Value};

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::context_engine::engine::ContextEngine;
use crate::controller::legacy::event::Event;
use crate::controller::legacy::task::Task;
use crate::foundation::llm::message::{AssistantMessage, BaseMessage, ToolMessage, UserMessage};
use crate::foundation::llm::tool_call::ToolCall;

/// Message handler utility methods (Java final utility class port).
pub struct MessageHandlerUtils;

impl MessageHandlerUtils {
    /// Format LLM inputs by combining a system prompt with chat history.
    /// Mirrors Java `formatLlmInputs`. The `inputs` / `keywords` params are
    /// vestigial in java (the body ignores them) and kept here for API parity.
    pub fn format_llm_inputs(
        _inputs: Option<&Value>,
        chat_history: &[BaseMessage],
        prompt_template: &str,
        _keywords: Option<&Map<String, Value>>,
    ) -> Vec<BaseMessage> {
        let mut system_prompt: Vec<BaseMessage> = Vec::new();
        if !prompt_template.is_empty() {
            system_prompt.push(BaseMessage {
                role: "system".to_string(),
                content: Value::String(prompt_template.to_string()),
                name: None,
                tool_call_id: None,
                tool_calls: None,
                reasoning_content: None,
                metadata: None,
            });
        }
        Self::concat_system_prompt_with_chat_history(system_prompt, chat_history)
    }

    /// Concatenate a system prompt with chat history. Mirrors Java
    /// `concatSystemPromptWithChatHistory`.
    ///
    /// The system prompt is prepended only when the chat history is empty or
    /// does not already begin with a `system` message (avoids duplicate system
    /// prompts).
    pub fn concat_system_prompt_with_chat_history(
        system_prompt: Vec<BaseMessage>,
        chat_history: &[BaseMessage],
    ) -> Vec<BaseMessage> {
        let mut result: Vec<BaseMessage> = Vec::new();
        let prepend = chat_history
            .first()
            .map(|first| first.role != "system")
            .unwrap_or(true);
        if prepend {
            result.extend(system_prompt);
        }
        result.extend_from_slice(chat_history);
        result
    }

    /// Parse LLM output tool calls into tasks. Mirrors Java `parseLlmOutput`.
    pub fn parse_llm_output(
        response: Option<&AssistantMessage>,
        agent_config: Option<&Value>,
    ) -> Result<Vec<Task>, BaseError> {
        let Some(response) = response else {
            return Ok(Vec::new());
        };
        let Some(tool_calls) = response.tool_calls.as_ref() else {
            return Ok(Vec::new());
        };
        Self::create_tasks_from_tool_calls(tool_calls, agent_config)
    }

    /// Create tasks from tool calls. Mirrors Java `createTasksFromToolCalls`.
    /// Throws `AGENT_TOOL_NOT_FOUND` (via [`build_error`]) when no tasks could
    /// be created - matching java's `ErrorHelper.buildError` throw.
    pub fn create_tasks_from_tool_calls(
        tool_calls: &[ToolCall],
        _agent_config: Option<&Value>,
    ) -> Result<Vec<Task>, BaseError> {
        let mut result: Vec<Task> = Vec::new();
        for tool_call in tool_calls {
            let task_input = crate::controller::legacy::task::TaskInput {
                target_name: tool_call.name.clone(),
                arguments: Value::String(tool_call.arguments.clone()),
                ..Default::default()
            };
            let task = Task {
                task_id: tool_call.id.clone().unwrap_or_default(),
                input: task_input,
                ..Default::default()
            };
            result.push(task);
        }
        if result.is_empty() {
            return Err(build_error(
                StatusCode::AgentToolNotFound,
                "error_msg: failed to create task from tool calls",
            ));
        }
        Ok(result)
    }

    /// Check if an exec result is an interaction (interrupt) result. Mirrors
    /// Java `isInteractionResult`: `{error: true, value: [...]}`.
    pub fn is_interaction_result(exec_result: &Value) -> bool {
        if let Value::Object(map) = exec_result {
            let error = map.get("error").and_then(|v| v.as_bool()).unwrap_or(false);
            let value_is_list = map.get("value").map(|v| v.is_array()).unwrap_or(false);
            return error && value_is_list;
        }
        false
    }

    /// Create an interrupt result map. Mirrors Java `createInterruptResult`.
    pub fn create_interrupt_result(error_message: &str, tool_name: &str) -> Value {
        serde_json::json!({
            "error": true,
            "value": error_message,
            "tool_name": tool_name
        })
    }

    /// Validate execution inputs. Mirrors Java `validateExecutionInputs` -
    /// returns `true` when `exec_result` is present.
    pub fn validate_execution_inputs(
        exec_result: Option<&Value>,
        _sub_task_result: Option<&Value>,
    ) -> bool {
        exec_result.is_some()
    }

    /// Check whether a user message should be added (avoids duplicates and
    /// post-tool messages). Mirrors Java `shouldAddUserMessage`.
    pub fn should_add_user_message(
        query: &str,
        context_engine: &ContextEngine,
        session_id: &str,
    ) -> bool {
        let Some(agent_context) = context_engine.get_context(session_id) else {
            return true;
        };
        let last_messages = agent_context.get_messages_with(Some(1), true);
        if last_messages.is_empty() {
            return true;
        }
        let last_message = &last_messages[last_messages.len() - 1];
        if last_message.role == "tool" {
            log::info!("Skipping user message - post-tool-call request");
            return false;
        }
        if last_message.role == "user" && query == last_message.content_str() {
            log::info!("Skipping duplicate user message");
            return false;
        }
        true
    }

    /// Add a user message to the context. Mirrors Java `addUserMessage`.
    pub async fn add_user_message(
        query: &str,
        context_engine: &mut ContextEngine,
        session_id: &str,
    ) {
        if !Self::should_add_user_message(query, context_engine, session_id) {
            return;
        }
        let Some(mut ctx) = context_engine.get_context(session_id).cloned() else {
            return;
        };
        ctx.add_messages(vec![Self::user_to_base(&UserMessage::new(query))])
            .await;
        context_engine.update_context(session_id, ctx);
        log::info!("Added user message");
    }

    /// Add an AI message to the context. Mirrors Java `addAiMessage`.
    pub async fn add_ai_message(
        ai_message: &AssistantMessage,
        context_engine: &mut ContextEngine,
        session_id: &str,
    ) {
        let Some(mut ctx) = context_engine.get_context(session_id).cloned() else {
            return;
        };
        ctx.add_messages(vec![Self::assistant_to_base(ai_message)])
            .await;
        context_engine.update_context(session_id, ctx);
    }

    /// Add a tool result to the context. Mirrors Java `addToolResult`.
    pub async fn add_tool_result(
        event: &Event,
        context_engine: &mut ContextEngine,
        session_id: &str,
    ) {
        let Some(task_result) = event.content.task_result.as_ref() else {
            return;
        };
        let Some(mut ctx) = context_engine.get_context(session_id).cloned() else {
            return;
        };
        let content = value_to_string(task_result);
        let task_id = event.context.task_id.clone().unwrap_or_default();
        let tool_message = ToolMessage::new(&task_id, &content);
        ctx.add_messages(vec![Self::tool_to_base(&tool_message)])
            .await;
        context_engine.update_context(session_id, ctx);
    }

    /// Get chat history limited by max rounds. Mirrors Java `getChatHistory`.
    pub fn get_chat_history(
        context_engine: &ContextEngine,
        session_id: &str,
        max_rounds: usize,
    ) -> Vec<BaseMessage> {
        let Some(agent_context) = context_engine.get_context(session_id) else {
            return Vec::new();
        };
        let chat_history = agent_context.get_messages();
        let limit = 2 * max_rounds;
        if chat_history.len() <= limit {
            return chat_history.to_vec();
        }
        chat_history[chat_history.len() - limit..].to_vec()
    }

    /// Filter and validate user input, extracting fields by schema. Mirrors
    /// Java `filterInputs`. Throws when a required field is missing.
    pub fn filter_inputs(
        schema: &Map<String, Value>,
        user_data: &Map<String, Value>,
    ) -> Result<Map<String, Value>, BaseError> {
        if schema.is_empty() {
            return Ok(Map::new());
        }
        let mut filtered = Map::new();
        for (key, spec) in schema {
            let required = spec
                .as_object()
                .and_then(|spec_map| spec_map.get("required"))
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            if !user_data.contains_key(key) {
                if required {
                    return Err(build_error(
                        StatusCode::AgentControllerRuntimeError,
                        format!("error_msg: missing required parameter: {}", key),
                    ));
                }
                continue;
            }
            filtered.insert(
                key.clone(),
                user_data.get(key).cloned().unwrap_or(Value::Null),
            );
        }
        Ok(filtered)
    }

    // -- BaseMessage conversion helpers (private; mirror intent_recognizer) --

    fn user_to_base(m: &UserMessage) -> BaseMessage {
        BaseMessage {
            role: m.role.clone(),
            content: m.content.clone(),
            name: m.name.clone(),
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: m.metadata.clone(),
        }
    }

    fn assistant_to_base(m: &AssistantMessage) -> BaseMessage {
        BaseMessage {
            role: m.role.clone(),
            content: m.content.clone(),
            name: m.name.clone(),
            tool_call_id: None,
            tool_calls: m.tool_calls.clone(),
            reasoning_content: m.reasoning_content.clone(),
            metadata: m.metadata.clone(),
        }
    }

    fn tool_to_base(m: &ToolMessage) -> BaseMessage {
        BaseMessage {
            role: m.role.clone(),
            content: m.content.clone(),
            name: m.name.clone(),
            tool_call_id: Some(m.tool_call_id.clone()),
            tool_calls: None,
            reasoning_content: None,
            metadata: m.metadata.clone(),
        }
    }
}

/// Render a `Value` as a plain string (Java `String.valueOf(Object)`).
fn value_to_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context_engine::context_engine_config::ContextEngineConfig;
    use crate::foundation::llm::tool_call::ToolCall;

    fn fresh_engine(session_id: &str) -> ContextEngine {
        let mut ce = ContextEngine::new(ContextEngineConfig::default());
        ce.create_context(session_id);
        ce
    }

    #[test]
    fn format_llm_inputs_prepends_system_prompt() {
        let history = vec![UserMessage::new("hi").into_base()];
        let out = MessageHandlerUtils::format_llm_inputs(None, &history, "be helpful", None);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].role, "system");
        assert_eq!(out[1].role, "user");
    }

    #[test]
    fn format_llm_inputs_skips_system_when_history_starts_with_system() {
        let history: Vec<BaseMessage> = vec![BaseMessage {
            role: "system".into(),
            content: Value::String("existing".into()),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        }];
        let out = MessageHandlerUtils::format_llm_inputs(None, &history, "be helpful", None);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].content_str(), "existing");
    }

    #[test]
    fn create_tasks_from_tool_calls_builds_tasks() {
        let tc = ToolCall::new("call-1", "search", "{\"q\": \"x\"}");
        let tasks = MessageHandlerUtils::create_tasks_from_tool_calls(&[tc], None).unwrap();
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].task_id, "call-1");
        assert_eq!(tasks[0].input.target_name, "search");
        assert_eq!(
            tasks[0].input.arguments,
            Value::String("{\"q\": \"x\"}".into())
        );
    }

    #[test]
    fn create_tasks_from_tool_calls_empty_throws() {
        let err = MessageHandlerUtils::create_tasks_from_tool_calls(&[], None).unwrap_err();
        assert_eq!(err.status(), StatusCode::AgentToolNotFound);
    }

    #[test]
    fn is_interaction_result_detection() {
        let inter = serde_json::json!({"error": true, "value": [1, 2]});
        assert!(MessageHandlerUtils::is_interaction_result(&inter));
        let not_inter = serde_json::json!({"error": true, "value": "x"});
        assert!(!MessageHandlerUtils::is_interaction_result(&not_inter));
        assert!(!MessageHandlerUtils::is_interaction_result(&Value::Null));
    }

    #[test]
    fn create_interrupt_result_shape() {
        let r = MessageHandlerUtils::create_interrupt_result("boom", "tool-1");
        let m = r.as_object().unwrap();
        assert_eq!(m.get("error"), Some(&Value::Bool(true)));
        assert_eq!(m.get("value"), Some(&Value::String("boom".into())));
        assert_eq!(m.get("tool_name"), Some(&Value::String("tool-1".into())));
    }

    #[test]
    fn filter_inputs_required_missing_throws() {
        let mut schema = Map::new();
        schema.insert(
            "name".into(),
            serde_json::json!({"type": "string", "required": true}),
        );
        let user_data = Map::new();
        let err = MessageHandlerUtils::filter_inputs(&schema, &user_data).unwrap_err();
        assert_eq!(err.status(), StatusCode::AgentControllerRuntimeError);
    }

    #[test]
    fn filter_inputs_extracts_present_fields() {
        let mut schema = Map::new();
        schema.insert("name".into(), serde_json::json!({"required": true}));
        schema.insert("opt".into(), serde_json::json!({"required": false}));
        let mut user_data = Map::new();
        user_data.insert("name".into(), Value::String("alice".into()));
        let filtered = MessageHandlerUtils::filter_inputs(&schema, &user_data).unwrap();
        assert_eq!(filtered.get("name"), Some(&Value::String("alice".into())));
        assert!(!filtered.contains_key("opt"));
    }

    #[tokio::test]
    async fn add_user_message_appends_and_dedups() {
        let mut ce = fresh_engine("s1");
        MessageHandlerUtils::add_user_message("hello", &mut ce, "s1").await;
        let history = MessageHandlerUtils::get_chat_history(&ce, "s1", 10);
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].role, "user");

        // Duplicate query is skipped.
        MessageHandlerUtils::add_user_message("hello", &mut ce, "s1").await;
        let history2 = MessageHandlerUtils::get_chat_history(&ce, "s1", 10);
        assert_eq!(history2.len(), 1);
    }

    #[tokio::test]
    async fn add_ai_and_tool_messages() {
        let mut ce = fresh_engine("s2");
        let ai = AssistantMessage::new("hi there");
        MessageHandlerUtils::add_ai_message(&ai, &mut ce, "s2").await;
        let event = Event::create_task_completed(
            "c",
            "t-1",
            Value::String("tool-output".into()),
            None,
            Vec::new(),
        );
        MessageHandlerUtils::add_tool_result(&event, &mut ce, "s2").await;
        let history = MessageHandlerUtils::get_chat_history(&ce, "s2", 10);
        assert_eq!(history.len(), 2);
        assert_eq!(history[0].role, "assistant");
        assert_eq!(history[1].role, "tool");
        assert_eq!(history[1].tool_call_id.as_deref(), Some("t-1"));
    }

    /// Test helper: convert [`UserMessage`] to [`BaseMessage`].
    trait ToBase {
        fn into_base(self) -> BaseMessage;
    }
    impl ToBase for UserMessage {
        fn into_base(self) -> BaseMessage {
            BaseMessage {
                role: self.role,
                content: self.content,
                name: self.name,
                tool_call_id: None,
                tool_calls: None,
                reasoning_content: None,
                metadata: self.metadata,
            }
        }
    }
}
