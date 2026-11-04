//! Offload large messages by replacing them with an LLM-generated summary.
//!
//! Rust port of agent-core-java's
//! `com.openjiuwen.core.context.processor.offloader.MessageSummaryOffloader`.
//!
//! Java `MessageSummaryOffloader extends MessageOffloader`. Rust has no
//! subclassing, so we COMPOSE: `MessageSummaryOffloader` owns a
//! `MessageOffloader` and delegates `should_offload_message` /
//! `offload_message` (the base trim path) / `get_offload_range` /
//! `has_offload_candidate` / `is_protected_tool_message` to it. The override
//! of `offload_message` is the whole point of this class: instead of trimming
//! to a fixed window it invokes an LLM to summarise the offloaded message
//! range, then prepends the summary to the replacement message.

use std::collections::HashMap;
use std::sync::Arc;

use async_trait::async_trait;
use serde_json::Value;

use crate::common::exception::{build_error_with_kv, BaseError, StatusCode};
use crate::context::context_utils::{
    estimate_message_tokens, resolve_tool_call_from_message,
};
use crate::context::processor::base::{
    extract_extra_fields, is_offload_message, offload_messages, ContextProcessor, OffloadType,
    ProcessResult, ProcessorContext,
};
use crate::context::processor::offloader::message_offloader::{
    MessageOffloader, MessageOffloaderConfig, OffloadTarget,
};
use crate::context::schema::ContextEvent;
use crate::models::message::BaseMessage;
use crate::models::model::Model;
use crate::models::model_request_config::{ModelClientConfig, ModelRequestConfig};
use crate::models::tool_call::ToolCall;

/// Appended to the middle of a smartly-truncated payload to mark the elision.
/// Mirrors Java `MessageSummaryOffloader.TRUNCATED_MARKER`.
pub const TRUNCATED_MARKER: &str = "...[TRUNCATED]...";

/// Substrings (lower-cased) that mark an LLM error as a context-window
/// overflow, so we retry with a shorter payload instead of failing.
///
/// **Single source of truth (A0004 C-02)**: this is the only overflow keyword
/// set in the crate. The B3b ladder (`full_compact::is_context_overflow_error`
/// import) and the B3a transient classifier
/// (`full_compact::is_transient_summary_error`) must both classify through it,
/// so an overflow error is never "transient" and always "overflow".
///
/// Rust extends Java's `CONTEXT_OVERFLOW_KEYWORDS` with the two spellings that
/// the B3a non-retryable list used to carry separately (`context_length`,
/// `context overflow`); keeping them here closes the C-02 gap where a
/// `context overflow` message failed B3a retries but silently skipped the
/// ladder.
pub(crate) const CONTEXT_OVERFLOW_KEYWORDS: &[&str] = &[
    "context length",
    "context_length",
    "context overflow",
    "token limit",
    "too long",
    "exceeds",
    "maximum context",
    "context window",
];

/// Configuration for [`MessageSummaryOffloader`]. Mirrors Java
/// `MessageSummaryOffloaderConfig`.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct MessageSummaryOffloaderConfig {
    pub messages_threshold: Option<u32>,
    pub tokens_threshold: u32,
    pub large_message_threshold: u32,
    pub offload_message_type: Vec<String>,
    pub protected_tool_names: Vec<String>,
    pub messages_to_keep: Option<u32>,
    pub keep_last_round: bool,
    /// Per-call model request config (model name / temperature / ...). Mirrors
    /// Java `MessageSummaryOffloaderConfig.model`.
    pub model: Option<ModelRequestConfig>,
    /// Provider connection config. Mirrors Java
    /// `MessageSummaryOffloaderConfig.modelClient`. When `None`, no LLM is
    /// constructed and the summarising offload degrades to the base trim path.
    pub model_client: Option<ModelClientConfig>,
    pub summary_max_tokens: u32,
    pub enable_precise_step: bool,
    pub step_summary_max_context_messages: u32,
    pub content_max_chars_for_compression: u32,
}

impl Default for MessageSummaryOffloaderConfig {
    fn default() -> Self {
        Self {
            messages_threshold: None,
            tokens_threshold: 20_000,
            large_message_threshold: 1_000,
            offload_message_type: vec!["tool".to_string()],
            protected_tool_names: vec!["reload_original_context_messages".to_string()],
            messages_to_keep: None,
            keep_last_round: true,
            model: None,
            model_client: None,
            summary_max_tokens: 900,
            enable_precise_step: false,
            step_summary_max_context_messages: 8,
            content_max_chars_for_compression: 200_000,
        }
    }
}

impl MessageSummaryOffloaderConfig {
    /// Validate field ranges. Mirrors Java
    /// `MessageSummaryOffloaderConfig.validate`.
    pub fn validate(&self) -> Result<(), String> {
        if let Some(mt) = self.messages_threshold {
            if mt == 0 {
                return Err(format!("messagesThreshold must be > 0, got {}", mt));
            }
        }
        if self.tokens_threshold == 0 {
            return Err(format!(
                "tokensThreshold must be > 0, got {}",
                self.tokens_threshold
            ));
        }
        if self.large_message_threshold == 0 {
            return Err(format!(
                "largeMessageThreshold must be > 0, got {}",
                self.large_message_threshold
            ));
        }
        if let Some(mk) = self.messages_to_keep {
            if mk == 0 {
                return Err(format!("messagesToKeep must be > 0, got {}", mk));
            }
        }
        if self.summary_max_tokens == 0 {
            return Err(format!(
                "summaryMaxTokens must be > 0, got {}",
                self.summary_max_tokens
            ));
        }
        if self.step_summary_max_context_messages == 0 {
            return Err(format!(
                "stepSummaryMaxContextMessages must be > 0, got {}",
                self.step_summary_max_context_messages
            ));
        }
        if self.content_max_chars_for_compression == 0 {
            return Err(format!(
                "contentMaxCharsForCompression must be > 0, got {}",
                self.content_max_chars_for_compression
            ));
        }
        Ok(())
    }

    /// Build the base offloader's config from this summary config. Mirrors
    /// Java `toOffloaderConfig`: every shared field is copied verbatim; the
    /// base's `trim_size` is clamped to `max(1, min(large_message_threshold - 1, 100))`.
    fn to_offloader_config(&self) -> MessageOffloaderConfig {
        MessageOffloaderConfig {
            messages_threshold: self.messages_threshold,
            tokens_threshold: self.tokens_threshold,
            large_message_threshold: self.large_message_threshold,
            offload_message_type: self.offload_message_type.clone(),
            protected_tool_names: self.protected_tool_names.clone(),
            messages_to_keep: self.messages_to_keep,
            keep_last_round: self.keep_last_round,
            trim_size: self.large_message_threshold.saturating_sub(1).clamp(1, 100),
        }
    }
}

/// Offload large messages by replacing them with an LLM-generated summary.
///
/// Mirrors Java `MessageSummaryOffloader`. Composes a [`MessageOffloader`]
/// for the shared offload mechanics (range / candidate / protected-tool /
/// trim fallback) and adds an LLM summarisation step.
pub struct MessageSummaryOffloader {
    summary_config: MessageSummaryOffloaderConfig,
    offloader: MessageOffloader,
    /// `None` when no `model_client` was configured (Java: `model == null`).
    /// In that state the summarising offload falls back to the base trim path.
    model: Option<Arc<Model>>,
    /// Model name passed to `Model::invoke` (mirrors Java's
    /// `ModelRequestConfig.modelName`; the Java host injects the client and
    /// this name selects the actual model).
    model_name: String,
    /// C-05: number of LLM invocations performed by this offloader instance
    /// (adaptive compression attempts + precise-step summaries). Read by the
    /// pipeline for the per-run compression ledger.
    llm_calls: std::sync::atomic::AtomicU32,
}

impl MessageSummaryOffloader {
    /// Construct from a summary config. Mirrors Java
    /// `MessageSummaryOffloader(MessageSummaryOffloaderConfig)`.
    pub fn new(config: MessageSummaryOffloaderConfig) -> Result<Self, String> {
        config.validate()?;
        // Java: validateConfig() is a no-op beyond summaryConfig.validate() when
        // summaryConfig is non-null, so nothing else to check here.
        let offloader = MessageOffloader::new(config.to_offloader_config())?;
        let model_name = config
            .model
            .as_ref()
            .map(|m| m.model_name.clone())
            .unwrap_or_default();
        let model = create_model(&config)?;
        Ok(Self {
            summary_config: config,
            offloader,
            model,
            model_name,
            llm_calls: std::sync::atomic::AtomicU32::new(0),
        })
    }

    /// C-05: LLM invocations performed by this offloader instance.
    pub fn llm_calls(&self) -> u32 {
        self.llm_calls.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Reference to the underlying base offloader (used by tests / callers
    /// that need the shared mechanics).
    pub fn offloader(&self) -> &MessageOffloader {
        &self.offloader
    }

    /// Reference to the summary config.
    pub fn config(&self) -> &MessageSummaryOffloaderConfig {
        &self.summary_config
    }

    // ----- delegate to the composed MessageOffloader -------------------------

    /// Whether `message` is eligible for summary offload. Mirrors the Java
    /// `MessageSummaryOffloader.shouldOffloadMessage` override, which differs
    /// from the base `MessageOffloader.shouldOffloadMessage` in two ways:
    ///   1. Size gate is TOKEN-based (`messageSize` -> token counter or
    ///      `estimate_message_tokens`) instead of char-based `content.length()`.
    ///      This is the key behavioural difference vs. the base offloader.
    ///   2. The protected-tool check is gated on `role == "tool"` explicitly
    ///      (functionally identical, since `is_protected_tool_message` already
    ///      returns `false` for non-tool messages).
    ///
    /// The `OffloadMixin` skip and the role-allowlist gate are identical.
    ///
    /// NOT delegated to `self.offloader` (which would use char-based sizing).
    pub fn should_offload_message(
        &self,
        message: &BaseMessage,
        context_messages: &[BaseMessage],
        context: &dyn ProcessorContext,
    ) -> bool {
        let config = &self.summary_config;
        if !config
            .offload_message_type
            .iter()
            .any(|t| t == &message.role)
        {
            return false;
        }
        if is_offload_message(message) {
            return false;
        }
        if message.role == "tool" && self.is_protected_tool_message(message, context_messages) {
            return false;
        }
        self.message_size(message, context) > config.large_message_threshold
    }

    /// Delegate `getOffloadRange` to the base offloader. Not overridden in
    /// Java and has no virtual-dispatch dependency on `should_offload_message`.
    pub fn get_offload_range(&self, messages: &[BaseMessage]) -> usize {
        self.offloader.get_offload_range(messages)
    }

    /// Whether any message in range is eligible. Mirrors Java
    /// `hasOffloadCandidate` (defined on the base, but virtually dispatches to
    /// THIS class's `should_offload_message`). Implemented locally so it uses
    /// the token-based override above, NOT the base's char-based check.
    pub fn has_offload_candidate(
        &self,
        messages: &[BaseMessage],
        context: &dyn ProcessorContext,
    ) -> bool {
        let offload_range = self.get_offload_range(messages);
        for idx in (0..offload_range).rev() {
            if self.should_offload_message(&messages[idx], messages, context) {
                return true;
            }
        }
        false
    }

    /// Delegate `isProtectedToolMessage` to the base offloader. Not overridden
    /// in Java; the base implementation is correct for both offloaders.
    pub fn is_protected_tool_message(
        &self,
        message: &BaseMessage,
        context_messages: &[BaseMessage],
    ) -> bool {
        self.offloader
            .is_protected_tool_message(message, context_messages)
    }

    /// Delegate `newOffloadTarget` to the base offloader (uses the summary
    /// processor type string for the file name).
    pub fn new_offload_target(
        &self,
        context: &dyn ProcessorContext,
        processor_type: &str,
    ) -> OffloadTarget {
        self.offloader.new_offload_target(context, processor_type)
    }

    /// Offload a single message via LLM summarisation. Mirrors the Java
    /// `MessageSummaryOffloader.offloadMessage` override, which delegates to
    /// `offloadMessageAdaptive(message, context, context.getMessages())`.
    /// NOT delegated to the base `offloader.offload_message` (which would do
    /// the simple fixed-window trim - the whole point of this subclass is the
    /// LLM summary replacement).
    pub async fn offload_message(
        &self,
        message: &BaseMessage,
        context: &mut dyn ProcessorContext,
        processor_type: &str,
    ) -> Result<BaseMessage, BaseError> {
        let context_messages = context.messages().to_vec();
        self.offload_message_adaptive(message, context, &context_messages, processor_type)
            .await
    }
}

// ----- private helpers (file-scoped free fns / methods) --------------------

/// Construct the LLM `Model` from the config, mirroring Java `createModel`:
/// `None` when `config` or `config.modelClient` is `None`.
fn create_model(config: &MessageSummaryOffloaderConfig) -> Result<Option<Arc<Model>>, String> {
    let Some(client_cfg) = config.model_client.as_ref() else {
        return Ok(None);
    };
    let model = Model::new(client_cfg.clone(), config.model.clone())
        .map_err(|e| format!("Failed to create summary model: {}", e.message()))?;
    Ok(Some(Arc::new(model)))
}

impl MessageSummaryOffloader {
    /// Per-message token size, preferring the context's token counter and
    /// falling back to `estimate_message_tokens`. Mirrors Java `messageSize`.
    fn message_size(&self, message: &BaseMessage, context: &dyn ProcessorContext) -> u32 {
        if let Some(n) = context.count_messages_tokens(std::slice::from_ref(message)) {
            return n;
        }
        estimate_message_tokens(message)
    }

    /// Resolve the ToolCall that produced `tool_message` by scanning backward.
    /// Mirrors Java `getFunctionCallFromChain` -> `ContextUtils.resolveToolCallFromMessage`.
    fn get_function_call_from_chain(
        tool_message: &BaseMessage,
        context_messages: &[BaseMessage],
    ) -> Option<ToolCall> {
        // resolve_tool_call_from_message needs the index; find it by identity.
        let idx = context_messages
            .iter()
            .position(|m| std::ptr::eq(m, tool_message))
            .or_else(|| {
                // Fall back to a linear search by tool_call_id when the
                // message was cloned into the list (it usually is).
                if let Some(id) = &tool_message.tool_call_id {
                    context_messages.iter().position(|m| {
                        m.tool_call_id.as_deref() == Some(id.as_str()) && m.role == "tool"
                    })
                } else {
                    None
                }
            })?;
        resolve_tool_call_from_message(idx, context_messages)
    }

    /// Last user message's content, scanning backward. Mirrors Java
    /// `getStepFromChainDefault`. Returns "" when no user message exists.
    fn get_step_from_chain_default(context_messages: &[BaseMessage]) -> String {
        for msg in context_messages.iter().rev() {
            if msg.role == "user" {
                return to_json_compatible_string(&msg.content);
            }
        }
        String::new()
    }

    /// Use the LLM to summarise the current user task in one sentence.
    /// Mirrors Java `getStepFromChainPrecise`. Returns "" when no model is
    /// configured or the call fails with a context-overflow error.
    async fn get_step_from_chain_precise(
        &self,
        context_messages: &[BaseMessage],
        current_message: &BaseMessage,
    ) -> Result<String, BaseError> {
        let Some(model) = self.model.as_ref() else {
            return Ok(String::new());
        };
        let selected = self.select_messages_for_step_summary(context_messages, current_message);
        if selected.len() <= 1 {
            return Ok(String::new());
        }
        let mut context_text = String::new();
        for (index, message) in selected.iter().enumerate() {
            if index > 0 {
                context_text.push_str("\n\n");
            }
            let mut content = to_json_compatible_string(&message.content);
            if content.chars().count() > 2000 {
                // Java truncates by `String.substring(0, 2000)` (UTF-16 units).
                // We truncate by char count to stay byte-safe while preserving
                // the same visible-prefix semantics for ASCII content.
                content = content.chars().take(2000).collect();
            }
            context_text.push_str(&format!("[{}] {}", message.role, content));
        }
        let prompt = format!(
            "Summarize the current user task in one concise sentence\nReturn the task only\n\nConversation context -\n{}",
            context_text
        );
        let prompt_msgs = vec![BaseMessage {
            role: "user".into(),
            content: Value::String(prompt),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        }];
        self.llm_calls
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let response = match model.invoke(&self.model_name, &prompt_msgs, None).await {
            Ok(r) => r,
            Err(e) => {
                if is_context_overflow_error(&e) {
                    return Ok(String::new());
                }
                return Err(build_error_with_kv(
                    StatusCode::ContextExecutionError,
                    format!("Failed to generate precise step summary: {}", e.message()),
                    &[("error_msg", Value::String(e.message().to_string()))],
                ));
            }
        };
        let s = response.content_str();
        Ok(s.trim().to_string())
    }

    /// Filter context to user messages + final assistant messages (no tool
    /// calls), keep the last `step_summary_max_context_messages`. Mirrors
    /// Java `selectMessagesForStepSummary`.
    fn select_messages_for_step_summary(
        &self,
        context_messages: &[BaseMessage],
        current_message: &BaseMessage,
    ) -> Vec<BaseMessage> {
        let mut filtered: Vec<BaseMessage> = Vec::new();
        for message in context_messages.iter() {
            if message.role == "user" {
                filtered.push(message.clone());
            } else if message.role == "assistant" {
                let no_tool_calls = message.tool_calls.as_ref().map_or(true, |tc| tc.is_empty());
                if no_tool_calls {
                    filtered.push(message.clone());
                }
            }
        }
        let contains_current = filtered.iter().any(|m| std::ptr::eq(m, current_message))
            || context_messages
                .iter()
                .any(|m| std::ptr::eq(m, current_message));
        if !contains_current && current_message.role == "user" {
            filtered.push(current_message.clone());
        }
        let max = self.summary_config.step_summary_max_context_messages as usize;
        if filtered.len() <= max {
            return filtered;
        }
        let start = filtered.len().saturating_sub(max);
        filtered[start..].to_vec()
    }

    /// Run the adaptive compression prompt against the LLM, retrying with a
    /// shorter payload on context-overflow errors. Mirrors Java
    /// `compressWithFallback`. Returns an empty map (no `summary` key) when
    /// every attempt overflows; the caller treats that as "no summary".
    async fn compress_with_fallback(
        &self,
        step: &str,
        function_call: Option<&ToolCall>,
        tool_content: &str,
    ) -> Result<HashMap<String, Value>, BaseError> {
        let model = match self.model.as_ref() {
            Some(m) => m,
            None => return Ok(HashMap::new()),
        };
        let attempts = self.build_compression_attempts(tool_content);
        for (index, content_to_compress) in attempts.iter().enumerate() {
            let prompt = self.build_compression_prompt(step, function_call, content_to_compress);
            let prompt_msgs = vec![BaseMessage {
                role: "user".into(),
                content: Value::String(prompt),
                name: None,
                tool_call_id: None,
                tool_calls: None,
                reasoning_content: None,
                metadata: None,
            }];
            self.llm_calls
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let response = model.invoke(&self.model_name, &prompt_msgs, None).await;
            match response {
                Ok(response) => {
                    let response_content = response.content_str();
                    match self.parse_compression_result(&response_content) {
                        Ok(result) => return Ok(result),
                        Err(_parse_error) => {
                            // Java: if response length >= tool_content length,
                            // give up (the model echoed the input - no useful
                            // summary). Otherwise fall back to the raw response
                            // text as the summary, with an empty explanation.
                            if response_content.chars().count() >= tool_content.chars().count() {
                                return Ok(HashMap::new());
                            }
                            let mut fallback = HashMap::new();
                            fallback.insert(
                                "summary".to_string(),
                                Value::String(response_content.clone()),
                            );
                            fallback.insert(
                                "offload_data_explanation".to_string(),
                                Value::Object(serde_json::Map::new()),
                            );
                            return Ok(fallback);
                        }
                    }
                }
                Err(e) => {
                    if !is_context_overflow_error(&e) {
                        return Err(build_error_with_kv(
                            StatusCode::ContextExecutionError,
                            format!("Failed to compress message: {}", e.message()),
                            &[("error_msg", Value::String(e.message().to_string()))],
                        ));
                    }
                    if index >= attempts.len() - 1 {
                        return Err(build_error_with_kv(
                            StatusCode::ContextExecutionError,
                            format!(
                                "Failed to compress message after {} attempts: {}",
                                attempts.len(),
                                e.message()
                            ),
                            &[("error_msg", Value::String(e.message().to_string()))],
                        ));
                    }
                    // else: retry with the next (shorter) attempt
                }
            }
        }
        Ok(HashMap::new())
    }

    /// Build the list of payloads to try, longest first. Mirrors Java
    /// `buildCompressionAttempts`.
    fn build_compression_attempts(&self, tool_content: &str) -> Vec<String> {
        let mut attempts = vec![tool_content.to_string()];
        let max_chars = self.summary_config.content_max_chars_for_compression as usize;
        let tool_len = tool_content.chars().count();
        if tool_len <= max_chars {
            return attempts;
        }
        attempts.push(smart_truncate_content(tool_content, max_chars));
        let reduced_limit = std::cmp::max(max_chars / 2, 1);
        if reduced_limit < max_chars {
            attempts.push(smart_truncate_content(tool_content, reduced_limit));
        }
        attempts
    }

    /// Fill the adaptive-compression prompt template. Mirrors Java
    /// `buildCompressionPrompt`.
    fn build_compression_prompt(
        &self,
        step: &str,
        function_call: Option<&ToolCall>,
        tool_content: &str,
    ) -> String {
        let function_call_text = match function_call {
            None => "N/A".to_string(),
            Some(tc) => to_json_compatible_string(&serde_json::to_value(tc).unwrap_or(Value::Null)),
        };
        let output_schema = format!(
            "{{
  \"compression_strategy\": \"extractive\" | \"abstractive\",
  \"summary\": \"A compact result generated based on the selected strategy (within {} tokens). If using extractive strategy, directly concatenate key original text; if using abstractive strategy, provide a condensed summary. Ensure it contains all key information needed for the step, with clear structure and appropriate length.\",
  \"offload_data_explanation\": {{
    \"category\": \"The category of information offloaded (e.g., 'raw log data', 'complete product list', 'detailed calculation steps')\",
    \"description\": \"Briefly describe what detailed information is missing from the compressed text and its potential use cases, for subsequent on-demand loading of these offloaded information.\",
    \"inferability\": \"high\" | \"medium\" | \"low\"
  }}
}}",
            self.summary_config.summary_max_tokens
        );
        let step_text = if step.trim().is_empty() { "N/A" } else { step };
        ADAPTIVE_OFFLOAD_PROMPT_TEMPLATE
            .replace("{step}", step_text)
            .replace("{function_call}", &function_call_text)
            .replace("{tool_content}", tool_content)
            .replace("{output_json_schema}", &output_schema)
    }

    /// Parse the LLM's response into a map. Mirrors Java
    /// `parseCompressionResult`: tries the whole string first, then the
    /// substring between the first `{` and last `}`. Requires a `summary`
    /// field. Errors mirror Java's ContextExecutionError shapes.
    #[allow(clippy::result_large_err)] // BaseError is a large enum; consistent with Model::invoke etc.
    fn parse_compression_result(
        &self,
        response_content: &str,
    ) -> Result<HashMap<String, Value>, BaseError> {
        let trimmed = response_content.trim();
        match serde_json::from_str::<HashMap<String, Value>>(trimmed) {
            Ok(result) => {
                if !result.contains_key("summary") {
                    return Err(build_error_with_kv(
                        StatusCode::ContextExecutionError,
                        "Missing 'summary' field in compression result".to_string(),
                        &[(
                            "error_msg",
                            Value::String(
                                "Missing 'summary' field in compression result".to_string(),
                            ),
                        )],
                    ));
                }
                Ok(result)
            }
            Err(_original) => {
                let json_start = response_content.find('{');
                let json_end = response_content.rfind('}');
                match (json_start, json_end) {
                    (Some(s), Some(e)) if e > s => {
                        let slice = &response_content[s..=e];
                        match serde_json::from_str::<HashMap<String, Value>>(slice) {
                            Ok(result) => {
                                if !result.contains_key("summary") {
                                    return Err(build_error_with_kv(
                                        StatusCode::ContextExecutionError,
                                        "Missing 'summary' field in compression result".to_string(),
                                        &[(
                                            "error_msg",
                                            Value::String(
                                                "Missing 'summary' field in compression result"
                                                    .to_string(),
                                            ),
                                        )],
                                    ));
                                }
                                Ok(result)
                            }
                            Err(_) => Err(build_error_with_kv(
                                StatusCode::ContextExecutionError,
                                format!(
                                    "Failed to parse compression result as JSON: {}",
                                    preview(response_content)
                                ),
                                &[(
                                    "error_msg",
                                    Value::String(format!(
                                        "Failed to parse compression result as JSON: {}",
                                        preview(response_content)
                                    )),
                                )],
                            )),
                        }
                    }
                    _ => Err(build_error_with_kv(
                        StatusCode::ContextExecutionError,
                        format!(
                            "No JSON found in compression result: {}",
                            preview(response_content)
                        ),
                        &[(
                            "error_msg",
                            Value::String(format!(
                                "No JSON found in compression result: {}",
                                preview(response_content)
                            )),
                        )],
                    )),
                }
            }
        }
    }

    /// Compress a single message: resolve the function call, build the step
    /// description (precise LLM summary or default last-user fallback), then
    /// run the adaptive compression. Returns `None` when no model is
    /// configured (mirrors Java's `compressMessage` returning `null`).
    async fn compress_message(
        &self,
        message: &BaseMessage,
        context_messages: &[BaseMessage],
    ) -> Result<Option<HashMap<String, Value>>, BaseError> {
        if self.model.is_none() {
            return Ok(None);
        }
        let function_call = Self::get_function_call_from_chain(message, context_messages);
        let mut step = if self.summary_config.enable_precise_step {
            self.get_step_from_chain_precise(context_messages, message)
                .await?
        } else {
            String::new()
        };
        if step.trim().is_empty() {
            step = Self::get_step_from_chain_default(context_messages);
        }
        let tool_content = to_json_compatible_string(&message.content);
        Ok(Some(
            self.compress_with_fallback(&step, function_call.as_ref(), &tool_content)
                .await?,
        ))
    }

    /// Offload a single message via LLM summarisation. Mirrors Java
    /// `offloadMessageAdaptive`. Returns the original message when no summary
    /// could be produced (no model / null compression result / offload
    /// helper returned None).
    async fn offload_message_adaptive(
        &self,
        message: &BaseMessage,
        context: &mut dyn ProcessorContext,
        context_messages: &[BaseMessage],
        processor_type: &str,
    ) -> Result<BaseMessage, BaseError> {
        let compression_result = match self.compress_message(message, context_messages).await? {
            Some(result) => result,
            None => return Ok(message.clone()),
        };
        let summary = compression_result
            .get("summary")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .unwrap_or_default();
        let mut final_content = summary.clone();
        if let Some(Value::Object(explanation_map)) =
            compression_result.get("offload_data_explanation")
        {
            if !explanation_map.is_empty() {
                let category = string_value(
                    &explanation_map
                        .get("category")
                        .cloned()
                        .unwrap_or(Value::Null),
                );
                let description = string_value(
                    &explanation_map
                        .get("description")
                        .cloned()
                        .unwrap_or(Value::Null),
                );
                let inferability = string_value(
                    &explanation_map
                        .get("inferability")
                        .cloned()
                        .unwrap_or(Value::Null),
                );
                final_content = format!(
                    "{}\n\n[offloaded_info]\ncategory: {}\ndescription: {}\ninferability: {}",
                    summary, category, description, inferability
                );
            }
        }
        let offload_target = self.new_offload_target(context, processor_type);
        let extra_fields = extract_extra_fields(message);
        let offload_type = match &offload_target.path {
            Some(p) => OffloadType::Filesystem {
                path: Some(p.clone()),
            },
            None => OffloadType::InMemory,
        };
        let offload_message = offload_messages(
            &message.role,
            &final_content,
            std::slice::from_ref(message),
            context,
            Some(&offload_target.handle),
            &offload_type,
            &extra_fields,
        );
        Ok(offload_message.unwrap_or_else(|| message.clone()))
    }
}

/// Adaptive-compression prompt template. Mirrors Java
/// `ADAPTIVE_OFFLOAD_PROMPT_TEMPLATE`.
const ADAPTIVE_OFFLOAD_PROMPT_TEMPLATE: &str = r#"# Adaptive Information Compression Expert

## Core Role
You are an adaptive information compression expert in a React Agent. Your task is to intelligently analyze the information density and structural characteristics of tool return content, automatically select the most suitable compression strategy, generate an optimal condensed text, and offload detailed content to the file system for on-demand loading.

## Constraints
- Strictly prohibited from executing the step: You are only responsible for compression; you must not execute any steps, calculations, or operations from the step.
- Based solely on provided information: Only use the information in {tool_content} for compression.
- No speculative operations: Do not perform additional queries, calculations, or analysis based on step content.

# Compression Logic Flow

## Step 1: Analyze User Intent
- Tool Purpose: Understand the core purpose of this tool call (e.g., querying information, performing calculations, obtaining status).
- Key Parameters: What parameters were isPassed in the function_call? This directly indicates the focus of required information.
- Role in the step: What subtasks in the current step is this tool call meant to accomplish?

## Step 2: Select Compression Strategy
Based on the analyzed user intent, quickly scan the important information in tool_content:

### Characteristics favoring EXTRACTIVE compression:
- Clear and direct results: Key information related to user intent is explicitly present in the tool return results.
- No deep processing needed: The answer already exists directly in the return content; it only needs to be extracted to satisfy user intent without summarization or reasoning.
- Clear structure: For example, batches of key information, attribute lists, keyword collections, address details, etc.

### Characteristics favoring ABSTRACTIVE compression:
- Requires integration and understanding: To obtain an answer that matches user intent, it is necessary to summarize and synthesize multiple paragraphs, viewpoints, or data.
- Highly narrative: For example, long analytical reports, article content, Q&A responses, log analysis, etc.

## Step 3: Execute Compression Strategy
Based on the above evaluation, select a compression strategy according to the following process:

### If EXTRACTIVE compression was selected in the previous step:
Analyze tool_content and perform the following operations:
- Identify core information: Find sentences and key data that directly answer the calling intent.
- Execute extractive compression:
  - RETAIN: All original sentences or phrases that directly contain core answers, key facts, final results, main status, and necessary definitions. Prefer not to rewrite; use original expressions when possible.
  - DELETE:
    - Background introductions and process descriptions unrelated to the core answer.
    - Sentences that express the same meaning repeatedly.
    - Overly detailed examples and explanatory expansions (if their main points are already covered).
    - Pure formatting metadata, internal log information, redundant transitional statements.
- Ensure coherence: Connect the retained original sentences or fragments in a logically clear way to form coherent key information.

### If ABSTRACTIVE compression was selected in the previous step:
Compress the tool message content to generate a high-density, high-integrity summary that can adequately support the current step's task needs without loading the original text.

Summary requirements:
- Integrity priority: The summary should retain all key facts, data, conclusions, conditions, and limitations related to the current step from the original text. Do not omit information that substantially impacts understanding or decision-making.
- Strict accuracy: All data, names, relationships, and judgments must be strictly accurate; do not distort, blur, or simplify to the point of potential misunderstanding
- Focus and conciseness: Center around the step requirements; organize in concise, clear language; remove redundant descriptions, repetitive examples, and irrelevant background buildup, but do not oversimplify core information.
- Clear structure: Maintain logical coherence; reasonably segment or bulletize to ensure clear information hierarchy and easy reading comprehension.
- Objective neutrality: Make only factual statements; do not add explanations, evaluations, or speculations not present in the original text.

[Current step requirements]
{step}

[Current tool call function call]
{function_call}

[Tool message content begins]
{tool_content}
[Tool message content ends]

Return JSON with this schema:
{output_json_schema}"#;

/// Smartly truncate `content` to `max_chars`, keeping head + middle + tail
/// separated by `TRUNCATED_MARKER`. Mirrors Java `smartTruncateContent`.
/// Operates on `char` counts to stay Unicode-safe (Java `String.length` is
/// UTF-16 units; for ASCII content this is identical).
pub fn smart_truncate_content(content: &str, max_chars: usize) -> String {
    let chars: Vec<char> = content.chars().collect();
    let len = chars.len();
    if len <= max_chars {
        return content.to_string();
    }
    let joiner_overhead = 4usize; // two "\n" separators (1+1+1+1 bytes for ASCII; Java counts chars)
    let marker_len = TRUNCATED_MARKER.chars().count();
    if max_chars <= marker_len * 2 + joiner_overhead + 3 {
        let result: String = chars.iter().take(max_chars).collect();
        return result;
    }
    let available_chars = max_chars.saturating_sub(marker_len * 2 + joiner_overhead);
    let head_chars = std::cmp::max(available_chars / 3, 1);
    let tail_chars = std::cmp::max(available_chars / 3, 1);
    let middle_chars = std::cmp::max(available_chars.saturating_sub(head_chars + tail_chars), 1);

    let center = len / 2;
    let mut middle_start = std::cmp::max(center.saturating_sub(middle_chars / 2), head_chars);
    let mut middle_end = std::cmp::min(middle_start + middle_chars, len.saturating_sub(tail_chars));
    middle_start = std::cmp::max(head_chars, middle_end.saturating_sub(middle_chars));
    // guard against middle_end < middle_start after the recompute above
    if middle_end < middle_start {
        middle_end = middle_start;
    }

    let head: String = chars.iter().take(head_chars).collect();
    let middle: String = chars[middle_start..middle_end].iter().collect();
    let tail: String = chars[len.saturating_sub(tail_chars)..].iter().collect();
    format!(
        "{}\n{}\n{}\n{}\n{}",
        head, TRUNCATED_MARKER, middle, TRUNCATED_MARKER, tail
    )
}

/// True when an error message mentions a context-overflow keyword. Mirrors
/// Java `isContextOverflowError`. Shared with the B3b overflow ladder.
pub(crate) fn is_context_overflow_error(error: &BaseError) -> bool {
    let msg = error.message().to_lowercase();
    CONTEXT_OVERFLOW_KEYWORDS.iter().any(|kw| msg.contains(kw))
}

/// `null` -> `""`, `String` -> the string, anything else -> its JSON
/// serialization. Mirrors Java `toJsonCompatibleString`.
fn to_json_compatible_string(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        other => serde_json::to_string(other).unwrap_or_else(|_| other.to_string()),
    }
}

/// `null` -> `""`, anything else -> `to_string`. Mirrors Java `stringValue`.
fn string_value(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// First 200 chars of `value` (or the whole thing if shorter). Mirrors Java
/// `preview`.
fn preview(value: &str) -> String {
    let chars: Vec<char> = value.chars().take(200).collect();
    chars.into_iter().collect()
}

#[async_trait]
impl ContextProcessor for MessageSummaryOffloader {
    fn processor_type(&self) -> &str {
        "MessageSummaryOffloader"
    }

    /// Whether to intervene before messages are appended. Mirrors Java
    /// `MessageSummaryOffloader.triggerAddMessages` - a COMPLETE override of
    /// the base: returns true iff any of the incoming `messages_to_add`
    /// individually passes `should_offload_message` (token-based). Does NOT
    /// consult the message-count / token-budget thresholds the base uses.
    fn trigger_add_messages(
        &mut self,
        context: &dyn ProcessorContext,
        messages_to_add: &[BaseMessage],
    ) -> bool {
        let mut context_messages: Vec<BaseMessage> = context.messages().to_vec();
        context_messages.extend_from_slice(messages_to_add);
        for message in messages_to_add {
            if self.should_offload_message(message, &context_messages, context) {
                return true;
            }
        }
        false
    }

    /// Replace each eligible incoming message with its LLM summary. Mirrors
    /// Java `MessageSummaryOffloader.onAddMessages` - a COMPLETE override of
    /// the base. Unlike the base (which splits context vs. new batch and
    /// mutates the context), this only rewrites the incoming batch in place
    /// and returns it; the context message list is left untouched. The
    /// `ContextEvent.messages_to_modify` indices are `context.size() + index`
    /// (absolute positions in the soon-to-be-appended list).
    async fn on_add_messages(
        &mut self,
        context: &mut dyn ProcessorContext,
        messages_to_add: Vec<BaseMessage>,
    ) -> ProcessResult {
        let mut processed_messages: Vec<BaseMessage> = messages_to_add.clone();
        let mut event = ContextEvent::with_event_type(self.processor_type());
        let base_index = context.size() as i32;
        let mut context_messages: Vec<BaseMessage> = context.messages().to_vec();
        context_messages.extend_from_slice(&messages_to_add);

        for index in 0..messages_to_add.len() {
            let message = messages_to_add[index].clone();
            if !self.should_offload_message(&message, &context_messages, context) {
                continue;
            }
            match self
                .offload_message_adaptive(
                    &message,
                    context,
                    &context_messages,
                    self.processor_type(),
                )
                .await
            {
                Ok(offloaded) => {
                    processed_messages[index] = offloaded;
                    event.messages_to_modify.push(base_index + index as i32);
                }
                Err(_e) => {
                    // Java's offloadMessageAdaptive doesn't throw (compressMessage
                    // returns null on LLM failure, offload helper returns null ->
                    // original message). The Rust port can surface BaseError from
                    // the LLM invoke; we preserve the Java "leave the message
                    // unchanged" behaviour by skipping the index on error.
                    // HELPER-TODO(error-propagation): Java swallows non-overflow
                    // LLM errors by rethrowing as ContextExecutionError; the rust
                    // caller currently prefers best-effort pass-through. Revisit
                    // if the host needs strict error surfacing.
                    continue;
                }
            }
        }

        if event.messages_to_modify.is_empty() {
            return ProcessResult::of_messages(None, messages_to_add);
        }
        ProcessResult::of_messages(Some(event), processed_messages)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    /// Minimal `ProcessorContext` for offloader tests, mirroring the `MockCtx`
    /// pattern in `micro_compact.rs` / `message_offloader.rs`. The
    /// `OffloadCapableContext` impl for `RefCell<HashMap<String, Vec<BaseMessage>>>`
    /// is defined once in `base.rs::tests` and visible crate-wide under test.
    struct MockCtx {
        messages: Vec<BaseMessage>,
        workspace_dir: String,
        offloaded: RefCell<HashMap<String, Vec<BaseMessage>>>,
    }
    impl ProcessorContext for MockCtx {
        fn messages(&self) -> &[BaseMessage] {
            &self.messages
        }
        fn set_messages(&mut self, messages: Vec<BaseMessage>) {
            self.messages = messages;
        }
        fn session_id(&self) -> &str {
            "s1"
        }
        fn workspace_dir(&self) -> &str {
            &self.workspace_dir
        }
        fn as_offload_capable(
            &mut self,
        ) -> Option<&mut dyn crate::context::schema::OffloadCapableContext> {
            Some(
                &mut self.offloaded
                    as &mut dyn crate::context::schema::OffloadCapableContext,
            )
        }
    }

    fn mock_ctx() -> MockCtx {
        MockCtx {
            messages: Vec::new(),
            workspace_dir: String::new(),
            offloaded: RefCell::new(HashMap::new()),
        }
    }

    fn user_msg(content: &str) -> BaseMessage {
        BaseMessage {
            role: "user".into(),
            content: Value::String(content.into()),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        }
    }

    fn assistant_final(content: &str) -> BaseMessage {
        BaseMessage {
            role: "assistant".into(),
            content: Value::String(content.into()),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        }
    }

    fn assistant_call(call_id: &str, tool: &str) -> BaseMessage {
        BaseMessage {
            role: "assistant".into(),
            content: Value::String(String::new()),
            name: None,
            tool_call_id: None,
            tool_calls: Some(vec![ToolCall::new(call_id, tool, "{}")]),
            reasoning_content: None,
            metadata: None,
        }
    }

    fn tool_result(call_id: &str, content: &str) -> BaseMessage {
        BaseMessage {
            role: "tool".into(),
            content: Value::String(content.into()),
            name: None,
            tool_call_id: Some(call_id.into()),
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        }
    }

    // ----- config validation -------------------------------------------------

    #[test]
    fn config_default_validates() {
        let cfg = MessageSummaryOffloaderConfig::default();
        assert!(cfg.validate().is_ok());
    }

    #[test]
    fn config_rejects_zero_tokens_threshold() {
        let cfg = MessageSummaryOffloaderConfig {
            tokens_threshold: 0,
            ..Default::default()
        };
        assert!(cfg.validate().is_err());
    }

    #[test]
    fn config_rejects_zero_large_message_threshold() {
        let cfg = MessageSummaryOffloaderConfig {
            large_message_threshold: 0,
            ..Default::default()
        };
        assert!(cfg.validate().is_err());
    }

    #[test]
    fn config_rejects_zero_summary_max_tokens() {
        let cfg = MessageSummaryOffloaderConfig {
            summary_max_tokens: 0,
            ..Default::default()
        };
        assert!(cfg.validate().is_err());
    }

    #[test]
    fn config_rejects_zero_step_summary_max_context_messages() {
        let cfg = MessageSummaryOffloaderConfig {
            step_summary_max_context_messages: 0,
            ..Default::default()
        };
        assert!(cfg.validate().is_err());
    }

    #[test]
    fn config_rejects_zero_content_max_chars_for_compression() {
        let cfg = MessageSummaryOffloaderConfig {
            content_max_chars_for_compression: 0,
            ..Default::default()
        };
        assert!(cfg.validate().is_err());
    }

    #[test]
    fn config_rejects_zero_messages_threshold() {
        let cfg = MessageSummaryOffloaderConfig {
            messages_threshold: Some(0),
            ..Default::default()
        };
        assert!(cfg.validate().is_err());
    }

    #[test]
    fn config_rejects_zero_messages_to_keep() {
        let cfg = MessageSummaryOffloaderConfig {
            messages_to_keep: Some(0),
            ..Default::default()
        };
        assert!(cfg.validate().is_err());
    }

    #[test]
    fn to_offloader_config_clamps_trim_size() {
        // large_message_threshold=50 -> trim_size = max(1, min(49, 100)) = 49
        let cfg = MessageSummaryOffloaderConfig {
            large_message_threshold: 50,
            ..Default::default()
        };
        let off = cfg.to_offloader_config();
        assert_eq!(off.trim_size, 49);
        assert_eq!(off.large_message_threshold, 50);
        assert_eq!(off.tokens_threshold, cfg.tokens_threshold);
        assert_eq!(off.offload_message_type, cfg.offload_message_type);
    }

    #[test]
    fn to_offloader_config_trim_size_floor_one() {
        // large_message_threshold=1 -> trim_size = max(1, min(0, 100)) = 1
        let cfg = MessageSummaryOffloaderConfig {
            large_message_threshold: 1,
            ..Default::default()
        };
        let off = cfg.to_offloader_config();
        assert_eq!(off.trim_size, 1);
    }

    // ----- construction ------------------------------------------------------

    #[test]
    fn new_without_model_client_succeeds() {
        let p = MessageSummaryOffloader::new(MessageSummaryOffloaderConfig::default());
        assert!(p.is_ok());
        let p = p.unwrap();
        assert!(p.model.is_none());
        assert_eq!(p.processor_type(), "MessageSummaryOffloader");
    }

    // ----- should_offload_message (token-based, the key override) -----------

    #[test]
    fn should_offload_skips_non_allowlisted_role() {
        let p = MessageSummaryOffloader::new(MessageSummaryOffloaderConfig::default()).unwrap();
        let ctx = mock_ctx();
        // default offload_message_type = ["tool"]; a user message is skipped
        let big_user = user_msg(&"x".repeat(10_000));
        assert!(!p.should_offload_message(&big_user, std::slice::from_ref(&big_user), &ctx));
    }

    #[test]
    fn should_offload_skips_already_offloaded_message() {
        // large_message_threshold must be >= 2 so the base offloader's
        // `trim_size < large_message_threshold` validation passes (trim_size
        // is clamped to `threshold - 1`).
        let p = MessageSummaryOffloader::new(MessageSummaryOffloaderConfig {
            large_message_threshold: 2,
            ..Default::default()
        })
        .unwrap();
        let ctx = mock_ctx();
        let mut big = tool_result("c1", &"x".repeat(500));
        big.metadata =
            Some(serde_json::json!({"offload_type": "in_memory", "offload_handle": "h1"}));
        assert!(!p.should_offload_message(&big, std::slice::from_ref(&big), &ctx));
    }

    #[test]
    fn should_offload_skips_protected_tool() {
        // default protected_tool_names = ["reload_original_context_messages"]
        let p = MessageSummaryOffloader::new(MessageSummaryOffloaderConfig {
            large_message_threshold: 2,
            ..Default::default()
        })
        .unwrap();
        let ctx = mock_ctx();
        // The base `is_protected_tool_message` uses std::ptr::eq to locate the
        // message in the slice, so the `message` argument must be a borrow of
        // a slice element (not a clone).
        let messages = vec![
            assistant_call("c1", "reload_original_context_messages"),
            tool_result("c1", &"x".repeat(500)),
        ];
        let big = &messages[1];
        assert!(!p.should_offload_message(big, &messages, &ctx));
    }

    #[test]
    fn should_offload_true_for_large_tool_by_tokens() {
        // token-based: estimate_message_tokens = max(len/3, 1). For 5000 chars
        // -> ~1666 tokens > threshold 1000 -> offload.
        let p = MessageSummaryOffloader::new(MessageSummaryOffloaderConfig::default()).unwrap();
        let ctx = mock_ctx();
        let big = tool_result("c1", &"x".repeat(5000));
        assert!(p.should_offload_message(&big, std::slice::from_ref(&big), &ctx));
    }

    #[test]
    fn should_offload_false_when_tokens_below_threshold() {
        // 1000 chars -> ~333 tokens < threshold 1000 -> no offload.
        // (The base char-based check would also pass here, but this still
        // exercises the token path.)
        let p = MessageSummaryOffloader::new(MessageSummaryOffloaderConfig::default()).unwrap();
        let ctx = mock_ctx();
        let small = tool_result("c1", &"x".repeat(1000));
        assert!(!p.should_offload_message(&small, std::slice::from_ref(&small), &ctx));
    }

    #[test]
    fn should_offload_token_threshold_differs_from_char_threshold() {
        // 3001 chars -> ~1000 tokens. With threshold=1000:
        //   token-based (summary): 1000 > 1000 -> false (no offload)
        //   char-based (base):     3001 > 1000 -> true  (offload)
        // This proves the summary override uses tokens, not chars.
        let summary_p =
            MessageSummaryOffloader::new(MessageSummaryOffloaderConfig::default()).unwrap();
        let base_p = MessageOffloader::new(MessageOffloaderConfig::default()).unwrap();
        let ctx = mock_ctx();
        let msg = tool_result("c1", &"x".repeat(3001));
        let by_summary = summary_p.should_offload_message(&msg, std::slice::from_ref(&msg), &ctx);
        let by_base = base_p.should_offload_message(&msg, std::slice::from_ref(&msg), &ctx);
        assert!(
            !by_summary,
            "summary (token-based) should NOT offload at ~1000 tokens"
        );
        assert!(by_base, "base (char-based) SHOULD offload at 3001 chars");
    }

    // ----- get_offload_range / has_offload_candidate (delegated/local) -------

    #[test]
    fn get_offload_range_respects_keep_last_round() {
        // keep_last_round=true (default) -> range capped at last AI w/o tool call
        let p = MessageSummaryOffloader::new(MessageSummaryOffloaderConfig::default()).unwrap();
        let messages = vec![
            user_msg("q1"),
            tool_result("c1", "r1"),
            assistant_final("a1"), // last AI without tool call at index 2
            user_msg("q2"),
            tool_result("c2", "r2"),
        ];
        let range = p.get_offload_range(&messages);
        assert_eq!(range, 2); // min(2, len=5) = 2 (messages_to_keep is None -> len)
    }

    #[test]
    fn has_offload_candidate_uses_token_based_check() {
        // big tool result (5000 chars -> ~1666 tokens > 1000) before the last
        // AI message -> candidate exists.
        let p = MessageSummaryOffloader::new(MessageSummaryOffloaderConfig::default()).unwrap();
        let ctx = mock_ctx();
        let messages = vec![
            user_msg("q"),
            tool_result("c1", &"x".repeat(5000)),
            assistant_final("done"),
        ];
        assert!(p.has_offload_candidate(&messages, &ctx));
    }

    #[test]
    fn has_offload_candidate_false_when_all_small() {
        let p = MessageSummaryOffloader::new(MessageSummaryOffloaderConfig::default()).unwrap();
        let ctx = mock_ctx();
        let messages = vec![
            user_msg("q"),
            tool_result("c1", "small"),
            assistant_final("done"),
        ];
        assert!(!p.has_offload_candidate(&messages, &ctx));
    }

    // ----- trigger_add_messages (complete override, no threshold gate) ------

    #[test]
    fn trigger_true_when_any_incoming_message_offloadable() {
        let mut p = MessageSummaryOffloader::new(MessageSummaryOffloaderConfig::default()).unwrap();
        let ctx = mock_ctx();
        let big = tool_result("c1", &"x".repeat(5000));
        // context empty, one big tool message incoming -> trigger
        assert!(p.trigger_add_messages(&ctx, std::slice::from_ref(&big)));
    }

    #[test]
    fn trigger_false_when_no_incoming_message_offloadable() {
        let mut p = MessageSummaryOffloader::new(MessageSummaryOffloaderConfig::default()).unwrap();
        let ctx = mock_ctx();
        let small = user_msg("hi"); // user role not in offload_message_type
        assert!(!p.trigger_add_messages(&ctx, std::slice::from_ref(&small)));
    }

    // ----- smart_truncate_content (pure helper) -----------------------------

    #[test]
    fn smart_truncate_returns_input_when_under_limit() {
        let s = smart_truncate_content("hello", 100);
        assert_eq!(s, "hello");
    }

    #[test]
    fn smart_truncate_short_limit_returns_prefix() {
        // max_chars <= marker*2 + joiner(4) + 3 -> raw prefix
        let s = smart_truncate_content("abcdefghij", 5);
        assert_eq!(s, "abcde");
    }

    #[test]
    fn smart_truncate_inserts_markers_for_long_content() {
        let content = "0123456789".repeat(1000); // 10000 chars
        let out = smart_truncate_content(&content, 500);
        assert!(
            out.contains(TRUNCATED_MARKER),
            "must contain truncation marker"
        );
        // head + middle + tail each non-empty
        let parts: Vec<&str> = out.split(TRUNCATED_MARKER).collect();
        assert_eq!(parts.len(), 3, "head / middle / tail");
    }

    // ----- parse_compression_result (pure helper) ---------------------------

    #[test]
    fn parse_compression_result_valid_json() {
        let p = MessageSummaryOffloader::new(MessageSummaryOffloaderConfig::default()).unwrap();
        let json = r#"{"summary":"the summary","offload_data_explanation":{"category":"logs"}}"#;
        let result = p.parse_compression_result(json).unwrap();
        assert_eq!(
            result.get("summary").and_then(|v| v.as_str()),
            Some("the summary")
        );
    }

    #[test]
    fn parse_compression_result_json_embedded_in_text() {
        let p = MessageSummaryOffloader::new(MessageSummaryOffloaderConfig::default()).unwrap();
        let wrapped = r#"Here is the result: {"summary":"s"} done."#;
        let result = p.parse_compression_result(wrapped).unwrap();
        assert_eq!(result.get("summary").and_then(|v| v.as_str()), Some("s"));
    }

    #[test]
    fn parse_compression_result_missing_summary_errors() {
        let p = MessageSummaryOffloader::new(MessageSummaryOffloaderConfig::default()).unwrap();
        let json = r#"{"offload_data_explanation":{}}"#;
        assert!(p.parse_compression_result(json).is_err());
    }

    #[test]
    fn parse_compression_result_no_json_errors() {
        let p = MessageSummaryOffloader::new(MessageSummaryOffloaderConfig::default()).unwrap();
        assert!(p.parse_compression_result("no json here").is_err());
    }

    // ----- on_add_messages: no-model path (best-effort pass-through) --------

    #[tokio::test]
    async fn on_add_without_model_passes_through_when_no_offload() {
        // No model_client -> model is None -> compress_message returns None ->
        // offload_message_adaptive returns the original message unchanged.
        // With a small tool result (below threshold), should_offload is false
        // anyway, so the whole batch passes through untouched.
        let mut p = MessageSummaryOffloader::new(MessageSummaryOffloaderConfig::default()).unwrap();
        let mut ctx = mock_ctx();
        let incoming = vec![user_msg("hi"), tool_result("c1", "small result")];
        let result = p.on_add_messages(&mut ctx, incoming.clone()).await;
        assert!(result.event.is_none());
        assert_eq!(result.messages.unwrap().len(), incoming.len());
    }

    #[tokio::test]
    async fn on_add_without_model_returns_original_for_large_too() {
        // No model -> compressMessage returns null -> offloadMessageAdaptive
        // returns the ORIGINAL message. But Java still records the index in
        // messagesToModify (the loop body runs unconditionally on a
        // should-offload candidate), so the event IS Some even though the
        // message payload is unchanged. This matches Java's exact control
        // flow: `processedMessages.set(index, offloadMessageAdaptive(...))`
        // happens regardless of whether offloadMessageAdaptive mutated.
        let mut p = MessageSummaryOffloader::new(MessageSummaryOffloaderConfig::default()).unwrap();
        let mut ctx = mock_ctx();
        let big = tool_result("c1", &"x".repeat(5000));
        let incoming = vec![big.clone()];
        let result = p.on_add_messages(&mut ctx, incoming).await;
        assert!(
            result.event.is_some(),
            "Java records the modify index even when no model -> message unchanged"
        );
        let ev = result.event.unwrap();
        assert_eq!(ev.messages_to_modify.len(), 1);
        assert_eq!(ev.messages_to_modify[0], 0); // base_index (0) + 0
                                                 // The returned message is the original (no offload marker).
        let msgs = result.messages.unwrap();
        assert!(!msgs[0].content_str().contains("[[OFFLOAD:"));
        // Offload buffer is empty (no model -> no offload helper call).
        assert!(ctx.offloaded.borrow().is_empty());
    }

    // ----- LLM-dependent integration tests (need a live model) ---------------

    #[tokio::test]
    #[ignore = "needs a live Model (configure model_client + model); cannot mock Model::invoke"]
    async fn on_add_with_model_offloads_and_summarizes() {
        // Configure with a real ModelClientConfig / ModelRequestConfig to run.
        let config = MessageSummaryOffloaderConfig {
            model_client: None, // replace with a real client config to exercise
            model: None,
            large_message_threshold: 100,
            ..Default::default()
        };
        let mut p = MessageSummaryOffloader::new(config).unwrap();
        let mut ctx = mock_ctx();
        let big = tool_result("c1", &"x".repeat(5000));
        let _result = p.on_add_messages(&mut ctx, vec![big]).await;
        // With a live model: result.event is Some, the tool message is
        // replaced with a summary + [[OFFLOAD: ...]] marker, and the offload
        // buffer holds the original.
    }
}
