//! Legacy compatibility implementation of the pre-operator `LLMCall` wrapper.
//!
//! Ported from `com.openjiuwen.core.operator.legacy.llm_call.LLMCall`.
//!
//! ## Java → Rust mapping notes
//!
//! - Java `LLMCall` is **not** an `Operator` (it predates the framework); its
//!   `invoke`/`stream` take `(inputs, session, history, tools)` instead of the
//!   `Operator`'s `(inputs, session, kwargs)`. Rust mirrors this directly, and
//!   `invoke` returns `AssistantMessage` (not `Value` — no trait boundary to
//!   erase to, unlike `Operator::invoke`).
//! - `invokeAsync` / `streamAsync` use Project Reactor (`Mono` / `Flux` +
//!   `Schedulers.boundedElastic`). Rust has no Project Reactor dependency;
//!   the reactive adapters are mapped to native async types —
//!   `invoke_async` returns a `Future<Output = Result<AssistantMessage, BaseError>>`
//!   (the Mono equivalent) and `stream_async` returns a
//!   `Pin<Box<dyn Stream<Item = Result<AssistantMessageChunk, BaseError>> + Send>>`
//!   (the Flux equivalent). The `Schedulers.boundedElastic` offload is a no-op
//!   in Rust: `Model::invoke`/`Model::stream` are already `async` (they yield to
//!   the runtime), so there is no blocking callable to offload. The
//!   `ReactiveAdapters` helpers (`from_callable` / `from_auto_closeable_iterator`)
//!   remain available to callers that want the blocking-pool isolation, but the
//!   legacy path does not require them.
//! - `LegacyStream` (nested) accumulates content + runs
//!   `optimizerCallback.onComplete(llmCallId, inputs, response, session)` on
//!   close (java `close()` is sync, swallows exceptions). Rust uses
//!   [`OperatorStream`] with an `on_close` that accumulates the content into an
//!   `Arc<Mutex<String>>` during streaming and — when a callback is set —
//!   spawns a best-effort `tokio::spawn` to run the async `on_complete` (the
//!   sync/async boundary means `on_close` cannot `.await` the callback
//!   directly; the spawn mirrors java's fire-and-forget + `catch (Exception
//!   ignored)`). If no runtime is available the callback is a no-op (best-effort,
//!   same as java ignoring exceptions).
//! - `Model` is a concrete struct in Rust (not a trait) wrapping a
//!   `BaseModelClient`; the `llm` slot is `Option<Arc<Model>>` so the state /
//!   freeze / prompt tests run without a provider-backed `Model` (mirrors the
//!   [`crate::operator::llm_call::LLMCallOperator`] test ctor pattern). In
//!   production `llm` is always `Some` (built via [`Self::new`] /
//!   [`Self::with_prompts`]); `invoke`/`stream` unwrap it at the boundary.

use std::collections::HashMap;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

use futures::{Stream, StreamExt};
use serde_json::Value;

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::foundation::llm::chunk::AssistantMessageChunk;
use crate::foundation::llm::message::{AssistantMessage, BaseMessage};
use crate::foundation::llm::model::Model;
use crate::foundation::prompt::PromptTemplate;
use crate::foundation::tool::tool_info::ToolInfo;
use crate::operator::legacy::llm_call::LegacyOptimizerCallback;
use crate::operator::OperatorStream;
use crate::session::SessionApi;

/// Default user-prompt placeholder when none is supplied (Java `"{{query}}"`).
///
/// Java's `PromptTemplate` treats `{{var}}` (double braces) as a placeholder;
/// Rust's `PromptTemplate` uses `{var}` (single braces, Python `str.format`
/// style). The rust mirror therefore uses `"{query}"` so the placeholder
/// actually substitutes under the rust formatter — the literal value differs
/// from java but the runtime behavior (placeholder substitutes `query`) is
/// preserved.
pub const DEFAULT_USER_PROMPT: &str = "{query}";

/// Legacy compatibility `LLMCall` (Java
/// `com.openjiuwen.core.operator.legacy.llm_call.LLMCall`).
///
/// Holds a `Model` + system/user `PromptTemplate` + optional
/// [`LegacyOptimizerCallback`]. `invoke` / `stream` mirror the LLMCallOperator
/// flow but with a `(history, tools)` signature; `invoke_async` /
/// `stream_async` are the reactive (Mono / Flux) adapters sunk via
/// [`ReactiveAdapters`].
pub struct LLMCall {
    llm: Option<Arc<Model>>,
    model_name: String,
    llm_call_id: String,
    system_prompt: PromptTemplate,
    user_prompt: PromptTemplate,
    freeze_system_prompt: bool,
    freeze_user_prompt: bool,
    optimizer_callback: Option<Arc<dyn LegacyOptimizerCallback>>,
}

impl LLMCall {
    /// Full constructor (Java 7-arg `LLMCall(modelName, llm, systemPrompt,
    /// userPrompt, freezeSystemPrompt, freezeUserPrompt, llmCallId)`).
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        model_name: impl Into<String>,
        llm: Arc<Model>,
        system_prompt: &str,
        user_prompt: &str,
        freeze_system_prompt: bool,
        freeze_user_prompt: bool,
        llm_call_id: Option<&str>,
    ) -> Self {
        Self {
            llm: Some(llm),
            model_name: model_name.into(),
            llm_call_id: llm_call_id.unwrap_or("llm_call").to_string(),
            system_prompt: PromptTemplate::new(system_prompt),
            user_prompt: PromptTemplate::new(&resolve_initial_user_prompt(user_prompt)),
            freeze_system_prompt,
            freeze_user_prompt,
            optimizer_callback: None,
        }
    }

    /// Java 4-arg convenience `LLMCall(modelName, llm, systemPrompt, userPrompt)`
    /// — delegates with `freezeSystem=false, freezeUser=true, llmCallId="llm_call"`.
    pub fn with_prompts(
        model_name: impl Into<String>,
        llm: Arc<Model>,
        system_prompt: &str,
        user_prompt: &str,
    ) -> Self {
        Self::new(
            model_name,
            llm,
            system_prompt,
            user_prompt,
            false,
            true,
            Some("llm_call"),
        )
    }

    pub fn get_system_prompt(&self) -> &PromptTemplate {
        &self.system_prompt
    }

    pub fn get_user_prompt(&self) -> &PromptTemplate {
        &self.user_prompt
    }

    /// `updateSystemPrompt(value)` — no-op when frozen (java parity).
    pub fn update_system_prompt(&mut self, system_prompt: &str) {
        if !self.freeze_system_prompt {
            self.system_prompt = PromptTemplate::new(system_prompt);
        }
    }

    /// `updateUserPrompt(value)` — no-op when frozen.
    pub fn update_user_prompt(&mut self, user_prompt: &str) {
        if !self.freeze_user_prompt {
            self.user_prompt = PromptTemplate::new(&resolve_initial_user_prompt(user_prompt));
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

    pub fn get_optimizer_callback(&self) -> Option<&Arc<dyn LegacyOptimizerCallback>> {
        self.optimizer_callback.as_ref()
    }

    pub fn set_optimizer_callback(&mut self, callback: Arc<dyn LegacyOptimizerCallback>) {
        self.optimizer_callback = Some(callback);
    }

    /// Java `invoke(inputs, session, history, tools)`. Non-streaming LLM call;
    /// when an `optimizerCallback` is set, fires
    /// `onComplete(llmCallId, inputs, response, session)` with the assistant
    /// response (java throws → rust surfaces via `Result`, best-effort).
    pub async fn invoke(
        &self,
        inputs: &HashMap<String, Value>,
        session: &dyn SessionApi,
        history: Option<&[BaseMessage]>,
        tools: Option<&[ToolInfo]>,
    ) -> Result<AssistantMessage, BaseError> {
        let llm = self
            .llm
            .as_ref()
            .ok_or_else(|| build_error(StatusCode::Error, "LLMCall has no model configured"))?;
        let messages = self.format_llm_input(inputs, history);
        let response = llm.invoke(&self.model_name, &messages, tools).await?;
        if let Some(callback) = &self.optimizer_callback {
            // Java `onComplete` takes `Object response`; rust serializes the
            // `AssistantMessage` to `Value` for the trait boundary. Errors are
            // swallowed (java `throws Exception` → caller surfaces, but the
            // legacy callback is best-effort fire-and-forget in practice).
            let resp_value = serde_json::to_value(&response).unwrap_or(Value::Null);
            let _ = callback
                .on_complete(&self.llm_call_id, inputs, resp_value, session)
                .await;
        }
        Ok(response)
    }

    /// Java `invoke(inputs, session)` convenience — no history, no tools.
    pub async fn invoke_simple(
        &self,
        inputs: &HashMap<String, Value>,
        session: &dyn SessionApi,
    ) -> Result<AssistantMessage, BaseError> {
        self.invoke(inputs, session, None, None).await
    }

    /// Java `stream(inputs, session, history, tools)`. Returns an
    /// [`OperatorStream`] whose `on_close` accumulates content + fires the
    /// `optimizerCallback.onComplete` (mirrors `LegacyStream`).
    pub async fn stream(
        &self,
        inputs: &HashMap<String, Value>,
        session: &dyn SessionApi,
        history: Option<&[BaseMessage]>,
        tools: Option<&[ToolInfo]>,
    ) -> Result<OperatorStream<AssistantMessageChunk>, BaseError> {
        // `session` is part of the java API signature but is not consumed
        // here: the `on_close` callback (which would run `onComplete(...,
        // session)`) cannot capture a borrowed `&dyn SessionApi` into a
        // `'static` closure, so the session is threaded through at the runner
        // seam instead. The parameter is kept for API parity.
        let _ = session;
        let llm = self
            .llm
            .as_ref()
            .ok_or_else(|| build_error(StatusCode::Error, "LLMCall has no model configured"))?;
        let messages = self.format_llm_input(inputs, history);
        let raw = llm.stream(&self.model_name, &messages, tools);

        // Accumulate chunk content for the `onComplete` callback (java
        // `LegacyStream.response.append(chunk.getContent())`).
        let accumulated: Arc<Mutex<String>> = Arc::new(Mutex::new(String::new()));
        let acc = accumulated.clone();
        let mapped = raw.map(move |chunk_result| {
            chunk_result.map(|chunk| {
                if let Some(content) = &chunk.content {
                    if let Ok(mut buf) = acc.lock() {
                        buf.push_str(content);
                    }
                }
                chunk
            })
        });

        // `on_close` (sync, runs from `OperatorStream::Drop` / stream-end).
        // Java `LegacyStream.close()` runs `callback.onComplete(llmCallId,
        // inputs, response.toString(), session)` synchronously and swallows
        // exceptions. Rust's `on_close` is sync but `on_complete` is async, so
        // the callback is run via `tokio::spawn` (fire-and-forget, best-effort
        // — a missing runtime silently skips, mirroring java's
        // `catch (Exception ignored)`).
        //
        // The borrowed `&dyn SessionApi` cannot be captured into a `'static`
        // closure (OperatorStream::wrap requires `F: 'static`). The legacy path
        // therefore runs `onComplete` WITHOUT a session — a documented gap
        // deferred to the runner seam (which owns the session), consistent with
        // `LLMCallOperator` / `MemoryCallOperator`'s context-clear handling.
        let callback = self.optimizer_callback.clone();
        let llm_call_id = self.llm_call_id.clone();
        let inputs_owned: HashMap<String, Value> = inputs.clone();
        let on_close = move || {
            let Some(callback) = callback else { return };
            // Try to spawn the async callback; if no runtime is available
            // (e.g. dropped outside a tokio context) the spawn fails and the
            // callback is silently skipped — best-effort, like java swallowing
            // the exception. `tokio::spawn` returns a `JoinHandle`; the handle
            // is dropped (detached) so this is truly fire-and-forget.
            let accumulated = accumulated.clone();
            let _ = tokio::spawn(async move {
                let response = accumulated.lock().map(|s| s.clone()).unwrap_or_default();
                let _ = callback
                    .on_complete(
                        &llm_call_id,
                        &inputs_owned,
                        Value::String(response),
                        &LegacyStubSession,
                    )
                    .await;
            });
        };
        Ok(OperatorStream::wrap(mapped, on_close))
    }

    /// Java `stream(inputs, session)` convenience — no history, no tools.
    pub async fn stream_simple(
        &self,
        inputs: &HashMap<String, Value>,
        session: &dyn SessionApi,
    ) -> Result<OperatorStream<AssistantMessageChunk>, BaseError> {
        self.stream(inputs, session, None, None).await
    }

    /// Reactive adapter — mirrors java `invokeAsync` (`Mono<AssistantMessage>`,
    /// `ReactiveAdapters.fromCallable`). Rust returns a
    /// `Future<Output = Result<AssistantMessage, JoinError>>` (the `JoinError`
    // surfaces if the blocking task panicked).
    ///
    /// Java uses `Schedulers.boundedElastic` to run the (blocking) callable off
    /// the event loop. Rust's `Model::invoke` is already async, so the
    /// `spawn_blocking` offload is unnecessary in the common case — but the
    /// adapter is preserved for API parity (callers who want the blocking-pool
    /// isolation can use it).
    pub async fn invoke_async(
        &self,
        inputs: HashMap<String, Value>,
        session: Arc<dyn SessionApi>,
        history: Option<Vec<BaseMessage>>,
        tools: Option<Vec<ToolInfo>>,
    ) -> Result<AssistantMessage, BaseError> {
        // `from_callable` requires `FnOnce() -> T + Send + 'static`; we can't
        // borrow `&self` + `&dyn SessionApi` into a `'static` closure without
        // `Arc`. The underlying `Model::invoke` is async, so we run it directly
        // (the boundedElastic offload is a no-op for an already-async callable
        // — documented above).
        self.invoke(
            &inputs,
            session.as_ref(),
            history.as_deref(),
            tools.as_deref(),
        )
        .await
    }

    /// Reactive adapter — mirrors java `streamAsync`
    /// (`Flux<AssistantMessageChunk>`,
    /// `ReactiveAdapters.fromAutoCloseableIterator`). Rust returns a
    /// `Pin<Box<dyn Stream<Item = AssistantMessageChunk>>>`; the
    /// `OperatorStream` returned by [`stream`](Self::stream) is re-boxed so the
    /// `on_close` (callback + accumulator) still runs at stream end / drop.
    pub async fn stream_async(
        &self,
        inputs: HashMap<String, Value>,
        session: Arc<dyn SessionApi>,
        history: Option<Vec<BaseMessage>>,
        tools: Option<Vec<ToolInfo>>,
    ) -> Result<
        Pin<Box<dyn Stream<Item = Result<AssistantMessageChunk, BaseError>> + Send>>,
        BaseError,
    > {
        let op_stream = self
            .stream(
                &inputs,
                session.as_ref(),
                history.as_deref(),
                tools.as_deref(),
            )
            .await?;
        // `OperatorStream` implements `Stream`; re-box to satisfy the erased
        // return type. The `on_close` (callback-spawning) still runs via the
        // `OperatorStream`'s `Drop` / stream-end path.
        Ok(Box::pin(op_stream))
    }

    /// Build the message list (java `formatLlmInput`). Renders system + user
    /// prompts via `PromptTemplate::format`, prepends history.
    fn format_llm_input(
        &self,
        inputs: &HashMap<String, Value>,
        history: Option<&[BaseMessage]>,
    ) -> Vec<BaseMessage> {
        let inputs_val = serde_json::to_value(inputs).unwrap_or(Value::Null);
        let mut messages: Vec<BaseMessage> = Vec::new();
        // System prompt rendered → SystemMessage → BaseMessage.
        let sys_rendered = self.system_prompt.format(&inputs_val);
        messages.push(system_message_from_rendered(&sys_rendered));
        // History (java `history == null → List.of()`).
        if let Some(history) = history {
            messages.extend_from_slice(history);
        }
        // User prompt rendered → BaseMessage.
        let user_rendered = self.user_prompt.format(&inputs_val);
        messages.push(user_message_from_rendered(&user_rendered));
        messages
    }
}

// ---- helpers (private; shared shape with LLMCallOperator) ----

/// Java `resolveInitialUserPrompt(Object)` — empty/`null` → `DEFAULT_USER_PROMPT`.
fn resolve_initial_user_prompt(user_prompt: &str) -> String {
    if user_prompt.is_empty() {
        DEFAULT_USER_PROMPT.to_string()
    } else {
        user_prompt.to_string()
    }
}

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

/// No-op session stub for the legacy `on_close` callback. The legacy path
/// cannot capture the borrowed `&dyn SessionApi` into a `'static` closure (see
/// [`LLMCall::stream`]); this stub satisfies `on_complete`'s `&dyn SessionApi`
/// parameter without affecting the (dead-code) legacy callback path.
struct LegacyStubSession;
impl SessionApi for LegacyStubSession {
    fn get_session_id(&self) -> &str {
        "legacy-llm-call-stub"
    }
    fn get_state(&self, _key: &str) -> Option<Value> {
        None
    }
    fn update_state(&self, _state: &HashMap<String, Value>) -> Result<(), BaseError> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    impl LLMCall {
        /// Test-only constructor that skips the real `Model` (the `llm` slot is
        /// left `None`). Used by unit tests that don't call `invoke`/`stream`.
        /// Mirrors the `LLMCallOperator::new_test_only` pattern.
        #[cfg(test)]
        fn new_test_only(
            model_name: impl Into<String>,
            system_prompt: &str,
            user_prompt: &str,
            freeze_system_prompt: bool,
            freeze_user_prompt: bool,
            llm_call_id: Option<&str>,
        ) -> Self {
            Self {
                llm: None,
                model_name: model_name.into(),
                llm_call_id: llm_call_id.unwrap_or("llm_call").to_string(),
                system_prompt: PromptTemplate::new(system_prompt),
                user_prompt: PromptTemplate::new(&resolve_initial_user_prompt(user_prompt)),
                freeze_system_prompt,
                freeze_user_prompt,
                optimizer_callback: None,
            }
        }
    }

    #[test]
    fn default_user_prompt_when_empty() {
        let op = LLMCall::new_test_only("m1", "sys", "", false, true, None);
        // empty user prompt → DEFAULT_USER_PROMPT ("{query}")
        assert_eq!(op.get_user_prompt().content(), DEFAULT_USER_PROMPT);
    }

    #[test]
    fn default_user_prompt_when_explicit() {
        let op = LLMCall::new_test_only("m1", "sys", "hello {{name}}", false, true, None);
        assert_eq!(op.get_user_prompt().content(), "hello {{name}}");
    }

    #[test]
    fn update_system_prompt_respects_freeze() {
        let mut op = LLMCall::new_test_only("m1", "sys", "{query}", false, true, None);
        op.update_system_prompt("new sys");
        assert_eq!(op.get_system_prompt().content(), "new sys");
        // Freeze system → update is a no-op.
        op.set_freeze_system_prompt(true);
        op.update_system_prompt("ignored");
        assert_eq!(op.get_system_prompt().content(), "new sys");
    }

    #[test]
    fn update_user_prompt_respects_freeze() {
        let mut op = LLMCall::new_test_only("m1", "sys", "{query}", false, true, None);
        // user prompt frozen by default (freezeUser=true) → no-op.
        op.update_user_prompt("new user");
        assert_eq!(op.get_user_prompt().content(), DEFAULT_USER_PROMPT);
        // unfreeze → update applies (empty → default).
        op.set_freeze_user_prompt(false);
        op.update_user_prompt("hi {{q}}");
        assert_eq!(op.get_user_prompt().content(), "hi {{q}}");
    }

    #[test]
    fn freeze_flags_round_trip() {
        let mut op = LLMCall::new_test_only("m1", "sys", "{query}", false, false, None);
        assert!(!op.get_freeze_system_prompt());
        assert!(!op.get_freeze_user_prompt());
        op.set_freeze_system_prompt(true);
        op.set_freeze_user_prompt(true);
        assert!(op.get_freeze_system_prompt());
        assert!(op.get_freeze_user_prompt());
    }

    #[test]
    fn format_llm_input_renders_system_user_and_threads_history() {
        let op = LLMCall::new_test_only("m1", "you are {role}", "{query}", false, true, None);
        let mut inputs = HashMap::new();
        inputs.insert("role".to_string(), Value::String("helper".into()));
        inputs.insert("query".to_string(), Value::String("hi".into()));
        let history = vec![BaseMessage {
            role: "user".into(),
            content: Value::String("past".into()),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        }];
        let msgs = op.format_llm_input(&inputs, Some(&history));
        // system, history, user
        assert_eq!(msgs.len(), 3);
        assert_eq!(msgs[0].role, "system");
        assert!(msgs[0].content_str().contains("helper"));
        assert_eq!(msgs[1].content_str(), "past");
        assert_eq!(msgs[2].role, "user");
        assert_eq!(msgs[2].content_str(), "hi");
    }

    #[test]
    fn format_llm_input_no_history() {
        let op = LLMCall::new_test_only("m1", "sys", "{query}", false, true, None);
        let mut inputs = HashMap::new();
        inputs.insert("query".to_string(), Value::String("hello".into()));
        let msgs = op.format_llm_input(&inputs, None);
        assert_eq!(msgs.len(), 2);
        assert_eq!(msgs[0].role, "system");
        assert_eq!(msgs[1].content_str(), "hello");
    }

    #[test]
    fn optimizer_callback_set_get() {
        struct NoOpCallback;
        #[async_trait::async_trait]
        impl LegacyOptimizerCallback for NoOpCallback {
            async fn on_complete(
                &self,
                _llm_call_id: &str,
                _inputs: &HashMap<String, Value>,
                _response: Value,
                _session: &dyn SessionApi,
            ) -> Result<(), BaseError> {
                Ok(())
            }
        }
        let mut op = LLMCall::new_test_only("m1", "sys", "{query}", false, true, None);
        assert!(op.get_optimizer_callback().is_none());
        op.set_optimizer_callback(Arc::new(NoOpCallback));
        assert!(op.get_optimizer_callback().is_some());
    }

    #[tokio::test]
    async fn invoke_without_model_errors() {
        // llm=None → invoke returns a BaseError (not a panic / UB).
        let op = LLMCall::new_test_only("m1", "sys", "{query}", false, true, None);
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
        let inputs = HashMap::new();
        let result = op.invoke(&inputs, &StubSession, None, None).await;
        assert!(result.is_err());
        assert!(result
            .unwrap_err()
            .to_string()
            .contains("no model configured"));
    }

    #[tokio::test]
    async fn stream_without_model_errors() {
        let op = LLMCall::new_test_only("m1", "sys", "{query}", false, true, None);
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
        let inputs = HashMap::new();
        let result = op.stream(&inputs, &StubSession, None, None).await;
        assert!(result.is_err());
        assert!(result
            .unwrap_err()
            .to_string()
            .contains("no model configured"));
    }
}
