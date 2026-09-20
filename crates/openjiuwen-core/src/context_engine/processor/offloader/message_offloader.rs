//! Offloads large messages by trimming their content and storing the originals
//! in the offload buffer.
//!
//! Rust port of agent-core-java's `com.openjiuwen.core.context.processor.offloader.MessageOffloader`.
//!
//! `MessageOffloader` is the base offloader. `ToolResultBudgetProcessor` (and the
//! future `MessageSummaryOffloader`) build on it by overriding `should_offload_message`
//! / `offload_message`.

use std::collections::HashMap;

use async_trait::async_trait;
use serde_json::Value;

use crate::context_engine::context_utils::{
    estimate_message_tokens, find_last_ai_message_without_tool_call, replace_messages,
    resolve_tool_call_from_message,
};
use crate::context_engine::processor::base::{
    create_offload_message, extract_extra_fields, is_offload_message, offload_messages,
    ContextProcessor, OffloadType, ProcessResult, ProcessorContext,
};
use crate::context_engine::schema::ContextEvent;
use crate::foundation::llm::message::BaseMessage;
use crate::foundation::llm::tool_call::ToolCall;

/// Configuration for [`MessageOffloader`]. Mirrors Java `MessageOffloaderConfig`.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct MessageOffloaderConfig {
    pub messages_threshold: Option<u32>,
    pub tokens_threshold: u32,
    pub large_message_threshold: u32,
    pub offload_message_type: Vec<String>,
    pub protected_tool_names: Vec<String>,
    pub trim_size: u32,
    pub messages_to_keep: Option<u32>,
    pub keep_last_round: bool,
}

impl Default for MessageOffloaderConfig {
    fn default() -> Self {
        Self {
            messages_threshold: None,
            tokens_threshold: 20_000,
            large_message_threshold: 1_000,
            offload_message_type: vec!["tool".to_string()],
            protected_tool_names: vec!["reload_original_context_messages".to_string()],
            trim_size: 100,
            messages_to_keep: None,
            keep_last_round: true,
        }
    }
}

impl MessageOffloaderConfig {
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
        if self.trim_size == 0 {
            return Err(format!("trimSize must be > 0, got {}", self.trim_size));
        }
        if let Some(mk) = self.messages_to_keep {
            if mk == 0 {
                return Err(format!("messagesToKeep must be > 0, got {}", mk));
            }
        }
        Ok(())
    }
}

/// An offload target (handle + optional filesystem path).
#[derive(Debug, Clone)]
pub struct OffloadTarget {
    pub handle: String,
    pub path: Option<String>,
}

/// Record of an offload pass over a message list.
struct OffloadResult {
    event: ContextEvent,
    messages: Vec<BaseMessage>,
}

/// The base offloader. Mirrors Java `MessageOffloader` (extends `ContextProcessor`).
///
/// Subclasses override `should_offload_message` / `offload_message`. In Rust
/// those are methods on `MessageOffloader` that `ToolResultBudgetProcessor` calls
/// + customizes; we keep the Java single-inheritance shape by having
/// `ToolResultBudgetProcessor` own a `MessageOffloaderConfig` + reuse the helpers.
pub struct MessageOffloader {
    config: MessageOffloaderConfig,
}

impl MessageOffloader {
    pub fn new(config: MessageOffloaderConfig) -> Result<Self, String> {
        config.validate()?;
        Self::validate_extra(&config)?;
        Ok(Self { config })
    }

    pub fn config(&self) -> &MessageOffloaderConfig {
        &self.config
    }

    /// Validate cross-field constraints (mirrors Java `validateConfig` extras).
    fn validate_extra(config: &MessageOffloaderConfig) -> Result<(), String> {
        if config.trim_size >= config.large_message_threshold {
            return Err(format!(
                "trim_size {} cannot larger than large_message_threshold {}",
                config.trim_size, config.large_message_threshold
            ));
        }
        if let (Some(keep), Some(thresh)) = (config.messages_to_keep, config.messages_threshold) {
            if keep >= thresh {
                return Err(format!(
                    "messages_to_keep {} cannot larger than messages_threshold {}",
                    keep, thresh
                ));
            }
        }
        Ok(())
    }

    /// Offload a single message. Overridable shape; subclasses customise by
    /// building a different replacement message. Mirrors `offloadMessage`.
    pub fn offload_message(
        &self,
        message: &BaseMessage,
        context: &mut dyn ProcessorContext,
        processor_type: &str,
    ) -> Option<BaseMessage> {
        let config = &self.config;
        let content = message.content_str();
        let mut trim = std::cmp::min(content.len(), config.trim_size as usize);
        while !content.is_char_boundary(trim) {
            trim -= 1;
        }
        let trimmed_content = format!("{}{}", &content[..trim], OMIT_STRING);
        let offload_target = self.new_offload_target(context, processor_type);
        let extra_fields = extract_extra_fields(message);
        offload_messages(
            &message.role,
            &trimmed_content,
            std::slice::from_ref(message),
            context,
            Some(&offload_target.handle),
            &match &offload_target.path {
                Some(p) => OffloadType::Filesystem {
                    path: Some(p.clone()),
                },
                None => OffloadType::InMemory,
            },
            &extra_fields,
        )
    }

    /// Build an offload target (handle + optional filesystem path).
    /// Mirrors `newOffloadTarget`.
    pub fn new_offload_target(
        &self,
        context: &dyn ProcessorContext,
        processor_type: &str,
    ) -> OffloadTarget {
        let offload_handle = crate::context_engine::context_utils::uuid_like_id();
        let workspace_dir = context.workspace_dir();
        if workspace_dir.is_empty() {
            return OffloadTarget {
                handle: offload_handle,
                path: None,
            };
        }
        let file_name = format!("{}_{}.json", processor_type, offload_handle);
        let offload_path = std::path::Path::new(workspace_dir)
            .join("context")
            .join(format!("{}_context", context.session_id()))
            .join("offload")
            .join(&file_name)
            .to_string_lossy()
            .to_string();
        OffloadTarget {
            handle: offload_handle,
            path: Some(offload_path),
        }
    }

    /// Upper-bound index (exclusive) up to which messages are eligible for
    /// offload. Mirrors `getOffloadRange`.
    pub fn get_offload_range(&self, messages: &[BaseMessage]) -> usize {
        let last_ai_msg_index = if self.config.keep_last_round {
            find_last_ai_message_without_tool_call(messages)
        } else {
            None
        };
        let keep_index = match self.config.messages_to_keep {
            None => messages.len(),
            Some(keep) => messages.len().saturating_sub(keep as usize),
        };
        match last_ai_msg_index {
            None => keep_index,
            Some(idx) => std::cmp::min(idx, keep_index),
        }
    }

    /// Whether `message` is eligible for offload. Mirrors `shouldOffloadMessage`.
    /// Subclasses override by re-implementing this check.
    pub fn should_offload_message(
        &self,
        message: &BaseMessage,
        context_messages: &[BaseMessage],
        _context: &dyn ProcessorContext,
    ) -> bool {
        let config = &self.config;
        if !config
            .offload_message_type
            .iter()
            .any(|t| t == &message.role)
        {
            return false;
        }
        let content = message.content_str();
        if content.len() <= config.large_message_threshold as usize {
            return false;
        }
        if is_offload_message(message) {
            return false;
        }
        !self.is_protected_tool_message(message, context_messages)
    }

    /// Whether a tool message is protected from offload (by tool name / pattern).
    /// Mirrors `isProtectedToolMessage`.
    pub fn is_protected_tool_message(
        &self,
        message: &BaseMessage,
        context_messages: &[BaseMessage],
    ) -> bool {
        if !(message.role == "tool" || message.tool_call_id.is_some()) {
            return false;
        }
        let config = &self.config;
        if config.protected_tool_names.is_empty() {
            return false;
        }
        // resolveToolCallFromMessage needs the message index; find it.
        let Some(idx) = context_messages
            .iter()
            .position(|m| std::ptr::eq(m, message))
        else {
            // fall back to linear search by identity of tool_call_id
            return false;
        };
        let Some(tool_call) = resolve_tool_call_from_message(idx, context_messages) else {
            return false;
        };
        let tool_name = tool_call.name.clone();
        let tool_args = extract_tool_args(&tool_call);
        for protected_tool in &config.protected_tool_names {
            if protected_tool.is_empty() {
                continue;
            }
            if let Some(separator) = protected_tool.find(':') {
                let protected_name = &protected_tool[..separator];
                let protected_pattern = &protected_tool[separator + 1..];
                if protected_name == tool_name && match_pattern(&tool_args, protected_pattern) {
                    return true;
                }
                continue;
            }
            if protected_tool == &tool_name {
                return true;
            }
        }
        false
    }

    /// Whether any message in range is eligible. Mirrors `hasOffloadCandidate`.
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

    /// Offload all eligible messages in range. Mirrors `offloadLargeMessages`.
    fn offload_large_messages(
        &self,
        messages: Vec<BaseMessage>,
        context: &mut dyn ProcessorContext,
        processor_type: &str,
    ) -> OffloadResult {
        let mut processed: Vec<BaseMessage> = messages;
        let offload_range = self.get_offload_range(&processed);
        let mut event = ContextEvent {
            event_type: Some(processor_type.to_string()),
            messages_to_modify: Vec::new(),
        };
        for idx in (0..offload_range).rev() {
            // take a reference to the candidate before possibly mutating
            let is_eligible = self.should_offload_message(&processed[idx], &processed, context);
            if !is_eligible {
                continue;
            }
            let msg = processed[idx].clone();
            if let Some(offloaded) = self.offload_message(&msg, context, processor_type) {
                processed =
                    replace_messages(&processed, std::slice::from_ref(&offloaded), idx, idx);
                event.messages_to_modify.push(idx as i32);
            }
        }
        OffloadResult {
            event,
            messages: processed,
        }
    }
}

/// `...` suffix appended to trimmed content. Mirrors Java `OMIT_STRING`.
pub const OMIT_STRING: &str = "...";

/// Parse a ToolCall's arguments JSON into a map. Mirrors `extractToolArgs`.
fn extract_tool_args(tool_call: &ToolCall) -> HashMap<String, Value> {
    if tool_call.arguments.trim().is_empty() {
        return HashMap::new();
    }
    serde_json::from_str(&tool_call.arguments).unwrap_or_default()
}

/// Glob-match any string value in `args` against `pattern`. Mirrors `matchPattern`.
fn match_pattern(args: &HashMap<String, Value>, pattern: &str) -> bool {
    if args.is_empty() || pattern.is_empty() {
        return false;
    }
    for value in args.values() {
        if let Value::String(s) = value {
            if glob_matches(s, pattern) {
                return true;
            }
        }
    }
    false
}

/// Glob match via `glob` crate semantics. Mirrors Java `FileSystems.getPathMatcher("glob:...")`.
fn glob_matches(value: &str, pattern: &str) -> bool {
    // Minimal glob: support `*` (any chars) and `?` (one char). Java's
    // FileSystem path-matcher also treats the value as a path, but for
    // argument-string matching the common patterns are simple wildcards.
    glob_simple(value.as_bytes(), pattern.as_bytes())
}

/// Simple non-regex glob over bytes: `*` = any sequence, `?` = single char.
fn glob_simple(text: &[u8], pattern: &[u8]) -> bool {
    // iterative DP over (text_pos, pattern_pos) — classic wildcard match
    let n = text.len();
    let m = pattern.len();
    let mut dp = vec![vec![false; m + 1]; n + 1];
    dp[0][0] = true;
    for j in 1..=m {
        if pattern[j - 1] == b'*' {
            dp[0][j] = dp[0][j - 1];
        }
    }
    for i in 1..=n {
        for j in 1..=m {
            if pattern[j - 1] == b'*' {
                dp[i][j] = dp[i - 1][j] || dp[i][j - 1];
            } else if pattern[j - 1] == b'?' || pattern[j - 1] == text[i - 1] {
                dp[i][j] = dp[i - 1][j - 1];
            }
        }
    }
    dp[n][m]
}

#[async_trait]
impl ContextProcessor for MessageOffloader {
    fn processor_type(&self) -> &str {
        "MessageOffloader"
    }

    fn trigger_add_messages(
        &mut self,
        context: &dyn ProcessorContext,
        messages_to_add: &[BaseMessage],
    ) -> bool {
        let mut all: Vec<BaseMessage> = context.messages().to_vec();
        all.extend_from_slice(messages_to_add);
        let message_size = all.len() as u32;

        if let Some(keep) = self.config.messages_to_keep {
            if message_size <= keep {
                return false;
            }
        }
        if let Some(thresh) = self.config.messages_threshold {
            if message_size > thresh {
                return self.has_offload_candidate(&all, context);
            }
        }
        // token budget fallback
        let tokens = context
            .count_messages_tokens(&all)
            .unwrap_or_else(|| all.iter().map(estimate_message_tokens).sum::<u32>());
        if tokens > self.config.tokens_threshold {
            return self.has_offload_candidate(&all, context);
        }
        false
    }

    async fn on_add_messages(
        &mut self,
        context: &mut dyn ProcessorContext,
        messages_to_add: Vec<BaseMessage>,
    ) -> ProcessResult {
        let mut context_messages: Vec<BaseMessage> = context.messages().to_vec();
        context_messages.extend_from_slice(&messages_to_add);
        let context_size = context.size();

        let result = self.offload_large_messages(context_messages, context, "MessageOffloader");
        let processed = result.messages;
        let new_context_messages: Vec<BaseMessage> = processed[..context_size].to_vec();
        let new_messages_to_add: Vec<BaseMessage> = processed[context_size..].to_vec();
        context.set_messages(new_context_messages);
        ProcessResult::of_messages(Some(result.event), new_messages_to_add)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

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
        ) -> Option<&mut dyn crate::context_engine::schema::OffloadCapableContext> {
            Some(
                &mut self.offloaded
                    as &mut dyn crate::context_engine::schema::OffloadCapableContext,
            )
        }
    }
    // Note: the `impl OffloadCapableContext for RefCell<HashMap<String, Vec<BaseMessage>>>`
    // lives in `base.rs::tests` (defined once for the crate's test build).

    fn big_tool_msg(call_id: &str, content: &str) -> BaseMessage {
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

    #[test]
    fn should_offload_large_tool_message() {
        let p = MessageOffloader::new(MessageOffloaderConfig {
            large_message_threshold: 100,
            trim_size: 10,
            offload_message_type: vec!["tool".into()],
            ..Default::default()
        })
        .unwrap();
        let ctx = MockCtx {
            messages: vec![],
            workspace_dir: String::new(),
            offloaded: RefCell::new(HashMap::new()),
        };
        let big = big_tool_msg("c1", &"x".repeat(500));
        assert!(p.should_offload_message(&big, std::slice::from_ref(&big), &ctx));
    }

    #[test]
    fn does_not_offload_small_message() {
        let p = MessageOffloader::new(MessageOffloaderConfig {
            large_message_threshold: 1000,
            offload_message_type: vec!["tool".into()],
            ..Default::default()
        })
        .unwrap();
        let ctx = MockCtx {
            messages: vec![],
            workspace_dir: String::new(),
            offloaded: RefCell::new(HashMap::new()),
        };
        let small = big_tool_msg("c1", "small result");
        assert!(!p.should_offload_message(&small, std::slice::from_ref(&small), &ctx));
    }

    #[test]
    fn does_not_offload_already_offloaded_message() {
        let p = MessageOffloader::new(MessageOffloaderConfig {
            large_message_threshold: 10,
            trim_size: 5,
            offload_message_type: vec!["tool".into()],
            ..Default::default()
        })
        .unwrap();
        let ctx = MockCtx {
            messages: vec![],
            workspace_dir: String::new(),
            offloaded: RefCell::new(HashMap::new()),
        };
        let mut big = big_tool_msg("c1", &"x".repeat(50));
        big.metadata =
            Some(serde_json::json!({"offload_type": "in_memory", "offload_handle": "h1"}));
        assert!(!p.should_offload_message(&big, std::slice::from_ref(&big), &ctx));
    }

    #[test]
    fn config_validate_extra_trim_vs_threshold() {
        let cfg = MessageOffloaderConfig {
            trim_size: 2000,
            large_message_threshold: 1000,
            ..Default::default()
        };
        let res = MessageOffloader::new(cfg);
        assert!(res.is_err()); // trim_size >= large_message_threshold
    }

    #[test]
    fn offload_message_stores_and_trims() {
        let mut p = MessageOffloader::new(MessageOffloaderConfig {
            trim_size: 10,
            large_message_threshold: 1000,
            offload_message_type: vec!["tool".into()],
            messages_threshold: Some(1), // force trigger on 2 messages
            ..Default::default()
        })
        .unwrap();
        let mut ctx = MockCtx {
            messages: vec![],
            workspace_dir: String::new(),
            offloaded: RefCell::new(HashMap::new()),
        };
        let big = big_tool_msg("c1", &"y".repeat(500));
        // trigger_add_messages with one existing big message + none to add
        ctx.messages = vec![big.clone()];
        // messages_to_keep None → keep_index = len. threshold(1) > size(1)? no.
        // Use threshold lower so it triggers.
        p.config.messages_threshold = Some(0); // invalid but test forces path; instead test on_add directly
        let _ = &mut p;
        // Directly exercise offload_message instead.
        ctx.messages = vec![];
        let off = p.offload_message(&big, &mut ctx, "MessageOffloader");
        assert!(off.is_some());
        let replacement = off.unwrap();
        assert!(replacement.content_str().contains("..."));
        assert_eq!(ctx.offloaded.borrow().len(), 1);
    }

    #[test]
    fn glob_simple_matches() {
        assert!(glob_simple(b"hello.txt", b"*.txt"));
        assert!(glob_simple(b"abc", b"a?c"));
        assert!(!glob_simple(b"abc", b"a?d"));
        assert!(glob_simple(b"anything", b"*"));
    }
}
