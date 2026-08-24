//! Offload oversized tool results round-by-round until each round fits budget.
//!
//! Rust port of agent-core-java's `com.openjiuwen.core.context.processor.offloader.ToolResultBudgetProcessor`.

use std::cmp::Reverse;
use std::collections::HashMap;

use async_trait::async_trait;
use serde_json::Value;

use crate::context_engine::context_utils::{estimate_message_tokens, find_all_dialogue_round};
use crate::context_engine::processor::base::{
    create_offload_message, is_offload_message, offload_handle as offload_handle_of,
    offload_type as offload_type_of, ContextProcessor, ProcessResult, ProcessorContext,
};
use crate::context_engine::schema::ContextEvent;
use crate::foundation::llm::message::BaseMessage;

pub const PERSISTED_OUTPUT_TAG: &str = "<persisted-output>";
pub const PERSISTED_OUTPUT_CLOSING_TAG: &str = "</persisted-output>";

#[derive(Debug, Clone, serde::Deserialize)]
pub struct ToolResultBudgetProcessorConfig {
    pub tokens_threshold: u32,
    pub large_message_threshold: u32,
    pub trim_size: u32,
    pub tool_name_allowlist: Option<Vec<String>>,
    pub offload_message_type: Vec<String>,
    pub offload_file_prefix: String,
    pub messages_threshold: Option<u32>,
    pub messages_to_keep: Option<u32>,
}

impl Default for ToolResultBudgetProcessorConfig {
    fn default() -> Self {
        Self {
            tokens_threshold: 50_000,
            large_message_threshold: 10_000,
            trim_size: 3_000,
            tool_name_allowlist: None,
            offload_message_type: vec!["tool".to_string()],
            offload_file_prefix: "ToolResultBudgetProcessor".to_string(),
            messages_threshold: None,
            messages_to_keep: None,
        }
    }
}

impl ToolResultBudgetProcessorConfig {
    pub fn validate(&self) -> Result<(), String> {
        if self.tokens_threshold == 0 {
            return Err("tokensThreshold must be > 0".into());
        }
        if self.large_message_threshold == 0 {
            return Err("largeMessageThreshold must be > 0".into());
        }
        if self.trim_size == 0 {
            return Err("trimSize must be > 0".into());
        }
        if let Some(mt) = self.messages_threshold {
            if mt == 0 {
                return Err("messagesThreshold must be > 0".into());
            }
        }
        if let Some(mk) = self.messages_to_keep {
            if mk == 0 {
                return Err("messagesToKeep must be > 0".into());
            }
        }
        Ok(())
    }
}

/// Offload oversized tool results round-by-round until each round fits budget.
pub struct ToolResultBudgetProcessor {
    config: ToolResultBudgetProcessorConfig,
}

impl ToolResultBudgetProcessor {
    pub fn new(config: ToolResultBudgetProcessorConfig) -> Result<Self, String> {
        config.validate()?;
        Ok(Self { config })
    }

    fn is_tool_message(msg: &BaseMessage) -> bool {
        msg.role == "tool" || msg.tool_call_id.is_some()
    }

    /// message size (tokens when counter present, else estimate).
    fn message_size(&self, message: &BaseMessage, context: &dyn ProcessorContext) -> u32 {
        if let Some(n) = context.count_messages_tokens(std::slice::from_ref(message)) {
            return n;
        }
        estimate_message_tokens(message)
    }

    /// Should this message be offloaded? Mirrors `shouldOffloadMessage`.
    fn should_offload_message(
        &self,
        message: &BaseMessage,
        context_messages: &[BaseMessage],
        context: &dyn ProcessorContext,
    ) -> bool {
        if !Self::is_tool_message(message) {
            return false;
        }
        if is_offload_message(message) {
            return false;
        }
        // content must be a string
        if !matches!(message.content, Value::String(_)) {
            return false;
        }
        if let (Some(tool_name), Some(allow)) = (
            crate::context_engine::context_utils::resolve_tool_name_from_message(
                context_messages
                    .iter()
                    .position(|m| std::ptr::eq(m, message))
                    .unwrap_or(0),
                context_messages,
            ),
            &self.config.tool_name_allowlist,
        ) {
            if allow.contains(&tool_name) {
                return false;
            }
        }
        self.message_size(message, context) > self.config.large_message_threshold
    }

    /// Dialogue-round ranges (start..=end inclusive), iterated last-round-first.
    /// Mirrors `iterRoundRanges`.
    fn iter_round_ranges(messages: &[BaseMessage]) -> Vec<[usize; 2]> {
        let rounds = find_all_dialogue_round(messages);
        let mut ranges = Vec::new();
        for i in (0..rounds.len()).rev() {
            let round = rounds[i];
            let start_idx = round[0] as usize;
            let end_idx = if round[1] >= 0 {
                round[1] as usize
            } else {
                messages.len().saturating_sub(1)
            };
            if start_idx <= end_idx {
                ranges.push([start_idx, end_idx]);
            }
        }
        ranges
    }

    /// Total tool-result size in a round range.
    fn round_tool_result_size(
        &self,
        messages: &[BaseMessage],
        start_idx: usize,
        end_idx: usize,
        context: &dyn ProcessorContext,
    ) -> u32 {
        let mut size = 0u32;
        for idx in start_idx..=end_idx {
            let message = &messages[idx];
            if Self::is_tool_message(message) {
                size += self.message_size(message, context);
            }
        }
        size
    }

    /// Rounds whose tool results exceed the token budget and have candidates.
    fn rounds_exceeding_budget(
        &self,
        messages: &[BaseMessage],
        context: &dyn ProcessorContext,
    ) -> Vec<[usize; 2]> {
        let mut exceeded = Vec::new();
        for range in Self::iter_round_ranges(messages) {
            if self.round_tool_result_size(messages, range[0], range[1], context)
                > self.config.tokens_threshold
            {
                if !self
                    .collect_round_candidates(messages, range[0], range[1], context)
                    .is_empty()
                {
                    exceeded.push(range);
                }
            }
        }
        exceeded
    }

    /// (index, size) pairs for offloadable tool messages in a round.
    fn collect_round_candidates(
        &self,
        messages: &[BaseMessage],
        start_idx: usize,
        end_idx: usize,
        context: &dyn ProcessorContext,
    ) -> Vec<(usize, u32)> {
        let mut candidates = Vec::new();
        for idx in start_idx..=end_idx {
            let message = &messages[idx];
            if self.should_offload_message(message, messages, context)
                && Self::is_tool_message(message)
            {
                candidates.push((idx, self.message_size(message, context)));
            }
        }
        candidates
    }

    /// Shrink one round to budget by offloading largest tool results first.
    /// Returns the modified indices. Mutates `messages` in place.
    fn shrink_round_to_budget(
        &self,
        messages: &mut Vec<BaseMessage>,
        start_idx: usize,
        end_idx: usize,
        context: &mut dyn ProcessorContext,
    ) -> Vec<i32> {
        let mut modified = Vec::new();
        while self.round_tool_result_size(messages, start_idx, end_idx, context)
            > self.config.tokens_threshold
        {
            let candidates = self.collect_round_candidates(messages, start_idx, end_idx, context);
            if candidates.is_empty() {
                break;
            }
            // sort by size descending (Java: Comparator.comparingInt(item[1]).reversed())
            let mut sorted = candidates.clone();
            sorted.sort_by_key(|&(_, size)| Reverse(size));
            let target_idx = sorted[0].0;
            let offloaded = self.offload_tool_message(messages[target_idx].clone(), context);
            messages[target_idx] = offloaded;
            modified.push(target_idx as i32);
        }
        modified
    }

    /// Build the `<persisted-output>` replacement for an offloaded tool result.
    fn offload_tool_message(
        &self,
        message: BaseMessage,
        context: &mut dyn ProcessorContext,
    ) -> BaseMessage {
        let content = message.content_str();
        let offload_handle = crate::context_engine::context_utils::uuid_like_id();
        let mut offload_path: Option<String> = None;
        let workspace_dir = context.workspace_dir();
        if !workspace_dir.is_empty() {
            let file_name = format!(
                "{}_{}.json",
                self.config.offload_file_prefix, offload_handle
            );
            offload_path = Some(
                std::path::Path::new(workspace_dir)
                    .join("context")
                    .join(format!("{}_context", context.session_id()))
                    .join("offload")
                    .join(&file_name)
                    .to_string_lossy()
                    .to_string(),
            );
        }
        let preview_len = std::cmp::min(content.len(), self.config.trim_size as usize);
        let preview = &content[..preview_len];
        let has_more = content.len() > self.config.trim_size as usize;
        let persisted_content =
            build_persisted_output_message(content.len(), "pending", preview, has_more);

        // Build the offloaded replacement directly (we know it's a tool message).
        let mut extra = HashMap::new();
        if let Some(id) = &message.tool_call_id {
            extra.insert("tool_call_id".to_string(), Value::String(id.clone()));
        }
        if let Some(name) = &message.name {
            extra.insert("name".to_string(), Value::String(name.clone()));
        }
        let mut offload_msg = create_offload_message(
            "tool",
            &persisted_content,
            &offload_handle,
            "in_memory",
            &extra,
        );
        let actual_handle = offload_handle_of(&offload_msg).unwrap_or_else(|| "unknown".into());
        let actual_type = offload_type_of(&offload_msg).unwrap_or_else(|| "unknown".into());
        let path_str = offload_path.clone().unwrap_or_else(|| "null".into());
        let final_content = build_persisted_output_message(
            content.len(),
            &format!(
                "[[OFFLOAD: handle={}, type={}, path={}]]",
                actual_handle, actual_type, path_str
            ),
            preview,
            has_more,
        );
        offload_msg.content = Value::String(final_content);
        // store in offload buffer
        if let Some(offload_capable) = context.as_offload_capable() {
            offload_capable.offload_messages(&offload_handle, vec![message]);
        }
        offload_msg
    }
}

#[async_trait]
impl ContextProcessor for ToolResultBudgetProcessor {
    fn processor_type(&self) -> &str {
        "ToolResultBudgetProcessor"
    }

    fn trigger_add_messages(
        &mut self,
        context: &dyn ProcessorContext,
        messages_to_add: &[BaseMessage],
    ) -> bool {
        let mut all: Vec<BaseMessage> = context.messages().to_vec();
        all.extend_from_slice(messages_to_add);
        !self.rounds_exceeding_budget(&all, context).is_empty()
    }

    async fn on_add_messages(
        &mut self,
        context: &mut dyn ProcessorContext,
        messages_to_add: Vec<BaseMessage>,
    ) -> ProcessResult {
        let mut context_messages: Vec<BaseMessage> = context.messages().to_vec();
        context_messages.extend_from_slice(&messages_to_add);
        let context_size = context.size();
        let mut updated: Vec<BaseMessage> = context_messages.clone();
        let mut modified_indices: Vec<i32> = Vec::new();

        for range in Self::iter_round_ranges(&updated.clone()) {
            let round_modified =
                self.shrink_round_to_budget(&mut updated, range[0], range[1], context);
            modified_indices.extend(round_modified);
        }

        if modified_indices.is_empty() {
            return ProcessResult::of_messages(None, messages_to_add);
        }

        // context holds the first context_size messages; the rest are the new batch
        let new_context: Vec<BaseMessage> = updated[..context_size].to_vec();
        let new_messages_to_add: Vec<BaseMessage> = updated[context_size..].to_vec();
        context.set_messages(new_context);

        let mut distinct: Vec<i32> = modified_indices;
        distinct.sort();
        distinct.dedup();
        let event = ContextEvent {
            event_type: Some(self.processor_type().to_string()),
            messages_to_modify: distinct,
        };
        ProcessResult::of_messages(Some(event), new_messages_to_add)
    }
}

/// Build the `<persisted-output>` wrapper. Mirrors `buildPersistedOutputMessage`.
fn build_persisted_output_message(
    original_size: usize,
    offload_handle: &str,
    preview: &str,
    has_more: bool,
) -> String {
    let suffix = if has_more { "\n...\n" } else { "\n" };
    format!(
        "{}\nOutput too large ({} bytes).\n{}\nPreview (first {} chars):\n{}{}{}",
        PERSISTED_OUTPUT_TAG,
        original_size,
        offload_handle,
        preview.len(),
        preview,
        suffix,
        PERSISTED_OUTPUT_CLOSING_TAG
    )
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

    fn tool_result_msg(call_id: &str, content: &str) -> BaseMessage {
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

    #[test]
    fn trigger_false_when_round_within_budget() {
        let mut p = ToolResultBudgetProcessor::new(ToolResultBudgetProcessorConfig {
            tokens_threshold: 500_000,
            large_message_threshold: 10,
            ..Default::default()
        })
        .unwrap();
        let msgs = vec![
            user_msg("q"),
            tool_result_msg("c1", "small"),
            assistant_final("done"),
        ];
        let ctx = MockCtx {
            messages: msgs,
            workspace_dir: String::new(),
            offloaded: RefCell::new(HashMap::new()),
        };
        assert!(!p.trigger_add_messages(&ctx, &[]));
    }

    #[test]
    fn trigger_true_when_round_exceeds_budget() {
        let mut p = ToolResultBudgetProcessor::new(ToolResultBudgetProcessorConfig {
            tokens_threshold: 50, // tiny budget → big tool result exceeds
            large_message_threshold: 10,
            ..Default::default()
        })
        .unwrap();
        let big = tool_result_msg("c1", &"x".repeat(500));
        let msgs = vec![user_msg("q"), big, assistant_final("done")];
        let ctx = MockCtx {
            messages: msgs,
            workspace_dir: String::new(),
            offloaded: RefCell::new(HashMap::new()),
        };
        assert!(p.trigger_add_messages(&ctx, &[]));
    }

    #[tokio::test]
    async fn on_add_offloads_to_persisted_output() {
        let mut p = ToolResultBudgetProcessor::new(ToolResultBudgetProcessorConfig {
            tokens_threshold: 50,
            large_message_threshold: 10,
            trim_size: 5,
            ..Default::default()
        })
        .unwrap();
        let big = tool_result_msg("c1", &"x".repeat(500));
        // round: user, tool(big), assistant(final) — context_size = 3 (all pre-existing)
        let msgs = vec![user_msg("q"), big, assistant_final("done")];
        let mut ctx = MockCtx {
            messages: msgs,
            workspace_dir: String::new(),
            offloaded: RefCell::new(HashMap::new()),
        };
        let result = p.on_add_messages(&mut ctx, Vec::new()).await;
        assert!(result.event.is_some());
        // the offloaded tool message now contains <persisted-output>
        let offloaded_tool = ctx
            .messages
            .iter()
            .find(|m| m.role == "tool")
            .expect("tool message present");
        assert!(offloaded_tool.content_str().contains("<persisted-output>"));
        // original stored in buffer
        assert_eq!(ctx.offloaded.borrow().len(), 1);
    }

    #[test]
    fn build_persisted_output_format() {
        let s = build_persisted_output_message(1000, "h1", "prev", true);
        assert!(s.starts_with("<persisted-output>"));
        assert!(s.ends_with("</persisted-output>"));
        assert!(s.contains("Output too large (1000 bytes)."));
        assert!(s.contains("Preview (first 4 chars):"));
    }
}
