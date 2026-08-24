//! LLM invocation operator with prompt tunables.
//!
//! Ported from `com.openjiuwen.core.operator.llm_call.LLMCallOperator`.
//!
//! ## Java → Rust mapping notes
//!
//! - Java `BiConsumer<String, Object> onParameterUpdated` → Rust
//!   `Arc<dyn Fn(String, Value) + Send + Sync>` (the java functional callback
//!   becomes a trait-object closure).
//! - Java `Model.invoke(messages, tools, null×5, modelName, null×2, passthroughKwargs)`
//!   (10-arg) → Rust `Model::invoke(model, &messages, tools)` (4-arg async). The
//!   5 java `null`s + the `emptyMap` passthrough kwargs are no-ops (java itself
//!   only ever passes `Collections.emptyMap()`), so they're dropped.
//! - Java `Model.stream(...)` returns `Iterator<AssistantMessageChunk>`; Rust
//!   `Model::stream(...)` returns an async `Stream<Item=Result<AssistantMessageChunk, BaseError>>`.
//!   The operator wraps it in an [`OperatorStream`] (chunk-to-`Value` mapped at the
//!   `Operator::stream` trait boundary, which returns `OperatorStream<Value>`).
//! - Java `PromptTemplate.format(inputs).toMessages()` returns `List<BaseMessage>`;
//!   Rust `PromptTemplate::format(&Value)` returns a rendered `PromptTemplate` (no
//!   `to_messages`). The operator builds `BaseMessage { role:"system", content, name }`
//!   directly from the rendered string.
//! - `invoke` returns `AssistantMessage` in java (specialized); the `Operator` trait
//!   returns `Value`, so the assistant message is serialized to `Value` here.

use std::collections::HashMap;
use std::sync::Arc;

use async_trait::async_trait;
use futures::StreamExt;
use serde_json::Value;

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::foundation::llm::message::BaseMessage;
use crate::foundation::llm::model::Model;
use crate::foundation::prompt::PromptTemplate;
use crate::foundation::tool::tool_info::ToolInfo;
use crate::operator::tunable_spec::TunableSpec;
use crate::operator::Operator;
use crate::operator::OperatorStream;
use crate::session::SessionApi;

/// Default user-prompt placeholder when none is supplied (Java `"{{query}}"`).
///
/// Java's `PromptTemplate` treats `{{var}}` (double braces) as a placeholder;
/// Rust's `PromptTemplate` uses `{var}` (single braces, Python `str.format`
/// style). The Rust mirror therefore uses `"{query}"` so the placeholder
/// actually substitutes under the rust formatter — the literal value differs
/// from java but the runtime behavior (placeholder substitutes `query`) is
/// preserved.
pub const DEFAULT_USER_PROMPT: &str = "{query}";

/// LLM invocation operator (Java `LLMCallOperator extends Operator`).
///
/// The `llm` slot is `Option<Arc<Model>>` rather than a bare `Arc<Model>` so
/// the state / tunable / freeze / parameter logic can be unit-tested without
/// constructing a real (provider-backed) `Model`. In production `llm` is always
/// `Some` (built via [`Self::new`] / [`Self::with_prompts`]); `invoke`/`stream`
/// unwrap it at the call boundary.
pub struct LLMCallOperator {
    llm: Option<Arc<Model>>,
    model_name: String,
    llm_call_id: String,
    on_parameter_updated: Option<Arc<dyn Fn(String, Value) + Send + Sync>>,
    system_prompt: PromptTemplate,
    user_prompt: PromptTemplate,
    freeze_system_prompt: bool,
    freeze_user_prompt: bool,
}

impl LLMCallOperator {
    /// Full constructor (Java 8-arg `LLMCallOperator(modelName, llm, systemPrompt,
    /// userPrompt, freezeSystemPrompt, freezeUserPrompt, llmCallId,
    /// onParameterUpdated)`).
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        model_name: impl Into<String>,
        llm: Arc<Model>,
        system_prompt: impl PromptContent,
        user_prompt: impl PromptContent,
        freeze_system_prompt: bool,
        freeze_user_prompt: bool,
        llm_call_id: Option<&str>,
        on_parameter_updated: Option<Arc<dyn Fn(String, Value) + Send + Sync>>,
    ) -> Self {
        let user_content = resolve_user_prompt_value(user_prompt);
        Self {
            model_name: model_name.into(),
            llm: Some(llm),
            system_prompt: PromptTemplate::new(&stringify_prompt(&system_prompt.to_string_lossy())),
            user_prompt: PromptTemplate::new(&user_content),
            freeze_system_prompt,
            freeze_user_prompt,
            llm_call_id: llm_call_id.unwrap_or("llm_call").to_string(),
            on_parameter_updated,
        }
    }

    /// Java 4-arg convenience `LLMCallOperator(modelName, llm, systemPrompt,
    /// userPrompt)` — delegates with `freezeSystem=false, freezeUser=true,
    /// llmCallId="llm_call", onParameterUpdated=null`.
    pub fn with_prompts(
        model_name: impl Into<String>,
        llm: Arc<Model>,
        system_prompt: impl PromptContent,
        user_prompt: impl PromptContent,
    ) -> Self {
        Self::new(
            model_name,
            llm,
            system_prompt,
            user_prompt,
            false, // freezeSystem
            true,  // freezeUser
            None,
            None,
        )
    }

    pub fn get_system_prompt(&self) -> &PromptTemplate {
        &self.system_prompt
    }

    pub fn get_user_prompt(&self) -> &PromptTemplate {
        &self.user_prompt
    }

    /// `updateSystemPrompt(value)` — no-op when frozen (Java parity).
    pub fn update_system_prompt(&mut self, value: impl PromptContent) {
        if !self.freeze_system_prompt {
            self.system_prompt = PromptTemplate::new(&value.to_string_lossy());
        }
    }

    /// `updateUserPrompt(value)` — no-op when frozen.
    pub fn update_user_prompt(&mut self, value: impl PromptContent) {
        if !self.freeze_user_prompt {
            self.user_prompt = PromptTemplate::new(&value.to_string_lossy());
        }
    }

    pub fn set_freeze_system_prompt(&mut self, freeze: bool) {
        self.freeze_system_prompt = freeze;
    }

    pub fn set_freeze_user_prompt(&mut self, freeze: bool) {
        self.freeze_user_prompt = freeze;
    }

    pub fn get_freeze_system_prompt(&self) -> bool {
        self.freeze_system_prompt
    }

    pub fn get_freeze_user_prompt(&self) -> bool {
        self.freeze_user_prompt
    }

    /// Extract `history` from kwargs (Java `extractHistory`): a `List<BaseMessage>`
    /// carried as a JSON array of message objects.
    fn extract_history(kwargs: &HashMap<String, Value>) -> Option<Vec<BaseMessage>> {
        match kwargs.get("history")? {
            Value::Array(arr) => {
                let mut msgs = Vec::with_capacity(arr.len());
                for item in arr {
                    let msg: BaseMessage = serde_json::from_value(item.clone()).ok()?;
                    msgs.push(msg);
                }
                Some(msgs)
            }
            _ => None,
        }
    }

    /// Extract `tools` from kwargs as a `Vec<ToolInfo>` if present and parseable
    /// (Java passes the `tools` object straight through to `Model.invoke`).
    fn extract_tools(kwargs: &HashMap<String, Value>) -> Option<Vec<ToolInfo>> {
        match kwargs.get("tools")? {
            Value::Array(arr) => {
                let mut tools = Vec::with_capacity(arr.len());
                for item in arr {
                    let info: ToolInfo = serde_json::from_value(item.clone()).ok()?;
                    tools.push(info);
                }
                Some(tools)
            }
            Value::Null | Value::Bool(false) => None,
            // Java `Object tools` non-array → opaque, drop (rust `Model` only
            // takes `&[ToolInfo]`; can't pass an arbitrary object).
            _ => None,
        }
    }

    /// Build the message list (Java `formatMessages` → `formatPassthrough` /
    /// `formatLlmInput`).
    fn format_messages(
        &self,
        inputs: &HashMap<String, Value>,
        history: Option<&[BaseMessage]>,
    ) -> Result<Vec<BaseMessage>, BaseError> {
        let inputs_val = serde_json::to_value(inputs).unwrap_or(Value::Null);
        // `inputs["messages"]` passthrough: if a list of BaseMessage, use it
        // directly (Java `formatPassthrough`), still prefixing system messages.
        if let Some(Value::Array(passthrough)) = inputs.get("messages") {
            let mut messages: Vec<BaseMessage> = Vec::new();
            // system prompt rendered → SystemMessage → BaseMessage.
            let sys_rendered = self.system_prompt.format(&inputs_val);
            messages.push(system_message_from_rendered(&sys_rendered));
            for item in passthrough {
                let msg: BaseMessage = serde_json::from_value(item.clone()).map_err(|e| {
                    build_error(
                        StatusCode::Error,
                        format!("passthrough message parse failed: {e}"),
                    )
                })?;
                messages.push(msg);
            }
            return Ok(messages);
        }

        // `formatLlmInput`: system + history + user.
        let mut messages: Vec<BaseMessage> = Vec::new();
        let sys_rendered = self.system_prompt.format(&inputs_val);
        messages.push(system_message_from_rendered(&sys_rendered));
        if let Some(history) = history {
            messages.extend_from_slice(history);
        }
        let user_rendered = self.user_prompt.format(&inputs_val);
        messages.push(user_message_from_rendered(&user_rendered));
        Ok(messages)
    }
}

#[async_trait]
impl Operator for LLMCallOperator {
    fn get_operator_id(&self) -> &str {
        &self.llm_call_id
    }

    fn get_tunables(&self) -> HashMap<String, TunableSpec> {
        let mut tunables = HashMap::new();
        if !self.freeze_system_prompt {
            tunables.insert(
                "system_prompt".to_string(),
                TunableSpec::new("system_prompt", "prompt", "system_prompt"),
            );
        }
        if !self.freeze_user_prompt {
            tunables.insert(
                "user_prompt".to_string(),
                TunableSpec::new("user_prompt", "prompt", "user_prompt"),
            );
        }
        tunables
    }

    fn set_parameter(&mut self, target: &str, value: Value) {
        let content = normalize_prompt_content(&value);
        if target == "system_prompt" && !self.freeze_system_prompt {
            if let Some(c) = content {
                self.system_prompt = PromptTemplate::new(&c);
                self.notify_parameter_updated("system_prompt", Value::String(c));
            }
        } else if target == "user_prompt" && !self.freeze_user_prompt {
            if let Some(c) = content {
                self.user_prompt = PromptTemplate::new(&c);
                self.notify_parameter_updated("user_prompt", Value::String(c));
            }
        }
    }

    fn get_state(&self) -> HashMap<String, Value> {
        let mut state = HashMap::new();
        state.insert(
            "system_prompt".to_string(),
            Value::String(self.system_prompt.content().to_string()),
        );
        state.insert(
            "user_prompt".to_string(),
            Value::String(self.user_prompt.content().to_string()),
        );
        state
    }

    fn load_state(&mut self, state: &HashMap<String, Value>) {
        if let Some(Value::String(s)) = state.get("system_prompt") {
            self.system_prompt = PromptTemplate::new(s);
        }
        if let Some(Value::String(s)) = state.get("user_prompt") {
            self.user_prompt = PromptTemplate::new(s);
        }
    }

    async fn invoke(
        &self,
        inputs: &HashMap<String, Value>,
        session: &dyn SessionApi,
        kwargs: &HashMap<String, Value>,
    ) -> Result<Value, BaseError> {
        let llm = self.llm.as_ref().ok_or_else(|| {
            build_error(StatusCode::Error, "LLMCallOperator has no model configured")
        })?;
        let history = Self::extract_history(kwargs);
        let messages = self.format_messages(inputs, history.as_deref())?;
        let tools = Self::extract_tools(kwargs);
        self.set_operator_context(session, Some(&self.llm_call_id));
        let result = llm
            .invoke(&self.model_name, &messages, tools.as_deref())
            .await;
        self.set_operator_context(session, None);
        let assistant = result?;
        // AssistantMessage → Value (Operator trait returns Value).
        Ok(serde_json::to_value(&assistant).unwrap_or(Value::Null))
    }

    async fn stream(
        &self,
        inputs: &HashMap<String, Value>,
        session: &dyn SessionApi,
        kwargs: &HashMap<String, Value>,
    ) -> Result<OperatorStream<Value>, BaseError> {
        let llm = self.llm.as_ref().ok_or_else(|| {
            build_error(StatusCode::Error, "LLMCallOperator has no model configured")
        })?;
        let history = Self::extract_history(kwargs);
        let messages = self.format_messages(inputs, history.as_deref())?;
        let tools = Self::extract_tools(kwargs);
        self.set_operator_context(session, Some(&self.llm_call_id));
        // Error path: clear context before returning.
        let raw_stream = llm.stream(&self.model_name, &messages, tools.as_deref());
        // Map `AssistantMessageChunk` → `Value` to match the `OperatorStream<Value>`
        // trait boundary (Java `OperatorStream<?>` erases the chunk type at the
        // `Operator` interface level).
        let mapped = raw_stream.map(|chunk_result| {
            chunk_result.and_then(|chunk| {
                serde_json::to_value(&chunk)
                    .map_err(|e| build_error(StatusCode::Error, format!("chunk serialize: {e}")))
            })
        });
        // Context clear on stream end is deferred to the runner seam (the
        // `OperatorStream` on_close requires `'static`; see `MemoryCallOperator`
        // for the same constraint + rationale).
        Ok(OperatorStream::without_close(mapped))
    }
}

impl LLMCallOperator {
    /// Java `notifyParameterUpdated(target, value)` — invoke the callback if set.
    fn notify_parameter_updated(&self, target: &str, value: Value) {
        if let Some(cb) = &self.on_parameter_updated {
            cb(target.to_string(), value);
        }
    }
}

// ---- helpers ----

/// Abstraction over prompt-content input (Java `Object systemPrompt/userPrompt`
/// accepts `String`, `List`, or any object). Rust stringifies via `to_string`.
pub trait PromptContent {
    fn to_string_lossy(&self) -> String;
}

impl PromptContent for String {
    fn to_string_lossy(&self) -> String {
        self.clone()
    }
}

impl PromptContent for &str {
    fn to_string_lossy(&self) -> String {
        (*self).to_string()
    }
}

impl PromptContent for Value {
    fn to_string_lossy(&self) -> String {
        match self {
            Value::String(s) => s.clone(),
            Value::Null => DEFAULT_USER_PROMPT.to_string(),
            other => other.to_string(),
        }
    }
}

/// Java `resolveUserPrompt(Object)` — empty/null → `DEFAULT_USER_PROMPT`.
/// Returns the resolved content string for the ctor.
fn resolve_user_prompt_value(content: impl PromptContent) -> String {
    let s = content.to_string_lossy();
    if s.is_empty() {
        DEFAULT_USER_PROMPT.to_string()
    } else {
        s
    }
}

/// Pass-through stringify for the system-prompt ctor (Java keeps the raw value;
/// empty string stays empty since only `resolveUserPrompt` — applied to the user
/// prompt — maps empty → default).
fn stringify_prompt(content: &str) -> String {
    content.to_string()
}

/// Java `normalizePromptContent(Object value)` — keep `String` / `List` as-is,
/// else `.toString()`. Rust stringifies everything (lists become JSON).
fn normalize_prompt_content(value: &Value) -> Option<String> {
    match value {
        Value::Null => None,
        Value::String(s) => Some(s.clone()),
        // Java keeps `List<?>` as-is; Rust stringifies to JSON (the PromptTemplate
        // only stores a `content: String`, so any structured content is flattened).
        other => Some(other.to_string()),
    }
}

/// Build a `BaseMessage` (role=system) from a rendered `PromptTemplate`.
/// Mirrors Java `SystemMessage.builder().content(message.getContent()).name(message.getName()).build()`.
fn system_message_from_rendered(rendered: &PromptTemplate) -> BaseMessage {
    BaseMessage {
        role: "system".to_string(),
        content: Value::String(rendered.content().to_string()),
        name: None,
        tool_call_id: None,
        tool_calls: None,
        reasoning_content: None,
        metadata: None,
    }
}

/// Build a `BaseMessage` (role=user) from a rendered `PromptTemplate`.
fn user_message_from_rendered(rendered: &PromptTemplate) -> BaseMessage {
    BaseMessage {
        role: "user".to_string(),
        content: Value::String(rendered.content().to_string()),
        name: None,
        tool_call_id: None,
        tool_calls: None,
        reasoning_content: None,
        metadata: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;
    use std::sync::atomic::Ordering;

    struct StubSession;
    impl SessionApi for StubSession {
        fn get_session_id(&self) -> &str {
            "stub"
        }
        fn get_state(&self, _key: &str) -> Option<Value> {
            None
        }
        fn update_state(&self, _state: &HashMap<String, Value>) -> Result<(), BaseError> {
            Ok(())
        }
    }

    /// Construct an `LLMCallOperator` whose `Model` slot is a placeholder.
    ///
    /// `Model` is a concrete struct (not a trait) wrapping a `BaseModelClient`;
    /// constructing a real `Model` needs provider config. The state / tunable /
    /// freeze / parameter / format_messages tests below exercise logic that does
    /// **not** touch `self.llm`, so the placeholder is safe for them. The
    /// `invoke`/`stream` end-to-end paths require a real (or factory-injected
    /// mock) `Model` and are covered by integration tests, not unit tests.
    fn make_operator_no_model(
        system: &str,
        user: &str,
        freeze_sys: bool,
        freeze_user: bool,
        callback: Option<Arc<dyn Fn(String, Value) + Send + Sync>>,
    ) -> LLMCallOperator {
        // SAFETY: we never call `invoke`/`stream` on operators built here; all
        // tests below touch state/tunable/parameter/format_messages only. We
        // construct via `new_unchecked` to avoid a real `Model`. To keep this
        // honest without `unsafe`, we expose a test-only ctor below.
        LLMCallOperator::new_test_only(
            "m1",
            system.to_string(),
            user.to_string(),
            freeze_sys,
            freeze_user,
            Some("llm-test"),
            callback,
        )
    }

    impl LLMCallOperator {
        /// Test-only constructor that skips the real `Model` (the `llm` slot is
        /// left `None`). Used by unit tests that don't call `invoke`/`stream`.
        #[cfg(test)]
        fn new_test_only(
            model_name: impl Into<String>,
            system_prompt: String,
            user_prompt: String,
            freeze_system_prompt: bool,
            freeze_user_prompt: bool,
            llm_call_id: Option<&str>,
            on_parameter_updated: Option<Arc<dyn Fn(String, Value) + Send + Sync>>,
        ) -> Self {
            Self {
                llm: None, // NEVER USED in tests touching llm.
                model_name: model_name.into(),
                llm_call_id: llm_call_id.unwrap_or("llm_call").to_string(),
                on_parameter_updated,
                system_prompt: PromptTemplate::new(&system_prompt),
                user_prompt: PromptTemplate::new(&resolve_user_prompt_value(user_prompt)),
                freeze_system_prompt,
                freeze_user_prompt,
            }
        }
    }

    #[test]
    fn tunables_respect_freeze() {
        // freezeSystem=false, freezeUser=true → only system_prompt tunable.
        let op = make_operator_no_model("you are helpful", "{query}", false, true, None);
        let tunables = op.get_tunables();
        assert!(tunables.contains_key("system_prompt"));
        assert!(!tunables.contains_key("user_prompt"), "user_prompt frozen");
    }

    #[test]
    fn set_parameter_updates_unfrozen_prompt() {
        let mut op = make_operator_no_model("sys", "{query}", false, true, None);
        op.set_parameter("system_prompt", Value::String("new sys".into()));
        assert_eq!(op.get_system_prompt().content(), "new sys");
        // user_prompt frozen → no-op.
        op.set_parameter("user_prompt", Value::String("new user".into()));
        assert_eq!(op.get_user_prompt().content(), "{query}");
    }

    #[test]
    fn set_parameter_fires_callback() {
        let fired = Arc::new(AtomicBool::new(false));
        let f = fired.clone();
        let mut op = make_operator_no_model(
            "sys",
            "{query}",
            false,
            false,
            Some(Arc::new(move |target, _v| {
                if target == "user_prompt" {
                    f.store(true, Ordering::SeqCst);
                }
            })),
        );
        op.set_parameter("user_prompt", Value::String("new".into()));
        assert!(fired.load(Ordering::SeqCst));
    }

    #[test]
    fn state_round_trip() {
        let mut op = make_operator_no_model("sys", "{query}", false, true, None);
        op.set_parameter("system_prompt", Value::String("state-sys".into()));
        let state = op.get_state();
        assert_eq!(
            state.get("system_prompt"),
            Some(&Value::String("state-sys".into()))
        );

        let mut op2 = make_operator_no_model("orig-sys", "{query}", false, true, None);
        op2.load_state(&state);
        assert_eq!(op2.get_system_prompt().content(), "state-sys");
    }

    #[test]
    fn format_messages_renders_system_user_and_threads_history() {
        let op = make_operator_no_model("you are {role}", "{query}", false, true, None);
        let mut inputs = HashMap::new();
        inputs.insert("role".to_string(), Value::String("helper".into()));
        inputs.insert("query".to_string(), Value::String("hi".into()));
        // Build via the private method (accessible from within the module).
        let msgs = op.format_messages(&inputs, Some(&[])).unwrap();
        assert!(msgs
            .iter()
            .any(|m| m.role == "system" && m.content_str().contains("helper")));
        assert!(msgs
            .iter()
            .any(|m| m.role == "user" && m.content_str() == "hi"));
    }

    #[test]
    fn format_messages_passthrough_when_inputs_messages_set() {
        let op = make_operator_no_model("sys", "{query}", false, true, None);
        let mut inputs = HashMap::new();
        inputs.insert(
            "messages".to_string(),
            Value::Array(vec![
                serde_json::json!({"role":"user","content":"passthrough"}),
            ]),
        );
        let msgs = op.format_messages(&inputs, None).unwrap();
        // system first, then the passthrough user message.
        assert_eq!(msgs.len(), 2);
        assert_eq!(msgs[0].role, "system");
        assert_eq!(msgs[1].content_str(), "passthrough");
    }

    #[test]
    fn extract_history_parses_array() {
        let mut kwargs = HashMap::new();
        kwargs.insert(
            "history".to_string(),
            Value::Array(vec![
                serde_json::json!({"role":"user","content":"m1"}),
                serde_json::json!({"role":"assistant","content":"a1"}),
            ]),
        );
        let history = LLMCallOperator::extract_history(&kwargs).unwrap();
        assert_eq!(history.len(), 2);
        assert_eq!(history[0].role, "user");
    }

    #[test]
    fn default_user_prompt_when_empty() {
        let op = make_operator_no_model("sys", "", false, true, None);
        // empty user prompt → DEFAULT_USER_PROMPT ("{query}")
        assert_eq!(op.get_user_prompt().content(), DEFAULT_USER_PROMPT);
    }
}
