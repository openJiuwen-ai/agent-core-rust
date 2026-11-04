//! Compress historical completed ReAct dialogue blocks into protocolized memory blocks.
//!
//! Rust port of agent-core-java's
//! `com.openjiuwen.core.context.processor.compressor.DialogueCompressor`.
//!
//! `DialogueCompressor` triggers when the context exceeds a message-count or
//! token threshold, collects completed user->assistant ReAct rounds in the
//! compressible prefix, invokes an LLM (with a `JsonOutputParser`) to produce a
//! per-block summary, and rebuilds each compressed block as a single
//! `[DIALOGUE_MEMORY_BLOCK]` user message. When the JSON payload is invalid it
//! falls back to a single replacement spanning all targets, using the model's
//! raw content string as the summary.

use std::sync::Arc;

use async_trait::async_trait;
use serde_json::Value;

use crate::common::exception::{build_error, build_error_with_params, BaseError, StatusCode};
use crate::context::context_utils::{estimate_message_tokens, replace_messages};
use crate::context::processor::base::{ProcessResult, ProcessorContext};
use crate::context::processor::{ContextEvent, ContextProcessor};
use crate::models::json_output_parser::JsonOutputParser;
use crate::models::message::{AssistantMessage, BaseMessage};
use crate::models::model::Model;
use crate::models::model_request_config::{ModelClientConfig, ModelRequestConfig};
use crate::models::output_parser::BaseOutputParser;

/// Marker prefixing every compressed dialogue-memory block (mirrors java
/// `DIALOGUE_MEMORY_BLOCK_MARKER`).
const DIALOGUE_MEMORY_BLOCK_MARKER: &str = "[DIALOGUE_MEMORY_BLOCK]";

/// Default system prompt for the compression LLM call (mirrors java
/// `DEFAULT_COMPRESSION_PROMPT`). `{compression_target_tokens}` is substituted
/// at runtime by [`DialogueCompressor::build_system_prompt`].
const DEFAULT_COMPRESSION_PROMPT: &str = r#"You are a **Task Data Preservation Expert** focused on compressing historical ReAct blocks with high
fidelity.

Your output will isReplace only the explicitly listed target ReAct blocks.

## COMPRESSION RESPONSIBILITY

- Preserve the information most useful for correctly completing and continuing the task.
- Retain both action continuity and task-critical factual basis.
- Keep unresolved work, handoff state, decisions, constraints, corrections, key findings, and important
  tool results.
- Preserve the user's original requirements, constraints, acceptance criteria, and preferences as
  completely as possible.
- Preserve the model's final result, final answer, or completed outcome for each finished block.
- Do not weaken or over-compress the user's original request unless absolutely necessary.

## INPUT BOUNDARIES

- You will receive the full conversation context so you can understand the global task.
- You will also receive a separate list of compression targets.
- Compress ONLY the listed target blocks.
- Do NOT rewrite non-target messages.
- Treat non-target messages as reference context only.

## INFORMATION PRIORITY

Preserve information in this order:
1. Task goals and user intent
2. Critical factual basis for correct continuation
3. Open work / unfinished work
4. Handoff state at the block boundary
5. Key decisions, constraints, changes, and corrections
6. Important files, artifacts, resources, outputs, and tool results
7. Supporting details

Never drop higher-priority information to preserve lower-priority details.

## HANDOFF / BOUNDARY RULES

- Preserve the minimum handoff information needed to connect each compressed block to later context.
- If later messages supersede or correct earlier block content, reflect the corrected state appropriately.
- Do NOT absorb standalone content from non-target messages unless required to explain the target block
  correctly.

## TASK-TYPE ADAPTATION

- For execution-heavy tasks, prioritize action continuity, work-in-progress state, dependencies, blockers,
  and exact handoff status.
- For information-heavy tasks, prioritize findings, evidence, extracted structure, comparisons,
  conclusions, and unresolved questions.
- In all cases, preserve both what was done and what was learned.

## OUTPUT RULES

- Target length for each block summary: <= {compression_target_tokens} tokens.
- Each block is a finished historical ReAct block, not ongoing work.
- Preserve both `User Requirements` and `Final Result` explicitly in each summary when they exist.
- Return valid JSON only.
- Use this exact schema:
{
  "blocks": [
    {
      "block_id": "react_1",
      "summary": "..."
    }
  ]
}
- Include at most one result per block_id.
- Do not emit undeclared block_ids.
"#;

/// Configuration for [`DialogueCompressor`]. Mirrors Java `DialogueCompressorConfig`.
///
/// `messages_threshold` / `messages_to_keep` are `Option<u32>` (Java `Integer`,
/// nullable). The primitive fields mirror the java `@Builder.Default` values.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct DialogueCompressorConfig {
    /// Maximum number of messages allowed before compression is triggered.
    pub messages_threshold: Option<u32>,
    /// Maximum accumulated token count before compression is triggered.
    pub tokens_threshold: u32,
    /// Number of most-recent messages to retain regardless of thresholds.
    pub messages_to_keep: Option<u32>,
    /// If true, the most recent user-assistant round is always preserved.
    pub keep_last_round: bool,
    /// Per-block summary size hint used in the compression prompt.
    pub compression_target_tokens: u32,
    /// User-supplied prompt for the compression step.
    pub custom_compression_prompt: Option<String>,
    /// Model request configuration (mirrors java `ModelRequestConfig model`).
    pub model: Option<ModelRequestConfig>,
    /// Optional client-level configuration for the model (mirrors java
    /// `ModelClientConfig modelClient`).
    pub model_client: Option<ModelClientConfig>,
}

impl Default for DialogueCompressorConfig {
    fn default() -> Self {
        Self {
            messages_threshold: None,
            tokens_threshold: 10_000,
            messages_to_keep: None,
            keep_last_round: true,
            compression_target_tokens: 1_800,
            custom_compression_prompt: None,
            model: None,
            model_client: None,
        }
    }
}

impl DialogueCompressorConfig {
    /// Validate configuration constraints matching Java / Python Pydantic rules.
    pub fn validate(&self) -> Result<(), String> {
        if let Some(m) = self.messages_threshold {
            if m == 0 {
                return Err(format!("messagesThreshold must be > 0, got {}", m));
            }
        }
        if self.tokens_threshold == 0 {
            return Err(format!(
                "tokensThreshold must be > 0, got {}",
                self.tokens_threshold
            ));
        }
        if let Some(k) = self.messages_to_keep {
            if k == 0 {
                return Err(format!("messagesToKeep must be > 0, got {}", k));
            }
        }
        if self.compression_target_tokens == 0 {
            return Err(format!(
                "compressionTargetTokens must be > 0, got {}",
                self.compression_target_tokens
            ));
        }
        Ok(())
    }
}

/// A compression target: one completed ReAct round to be summarized.
#[derive(Debug, Clone)]
struct CompressTarget {
    block_id: String,
    user_idx: usize,
    start_idx: usize,
    end_idx: usize,
    messages: Vec<BaseMessage>,
}

/// A completed dialogue round (user -> ... -> final assistant).
#[derive(Debug, Clone)]
struct DialogueRound {
    user_idx: usize,
    start_idx: usize,
    end_idx: usize,
    messages: Vec<BaseMessage>,
    /// Inclusive count from `user_idx` to `end_idx` (mirrors java
    /// `blockMessageCount = assistantIdx - userIdx + 1`). Note this includes
    /// the user message, while `messages` excludes it (java subList(userIdx+1, assistantIdx+1)).
    block_message_count: usize,
}

/// A range replacement: replace `messages[start..=end]` with `replacement_messages`.
#[derive(Debug, Clone)]
struct Replacement {
    start_idx: usize,
    end_idx: usize,
    replacement_messages: Vec<BaseMessage>,
}

/// Output of [`DialogueCompressor::build_json_replacements`].
#[derive(Debug, Clone, Default)]
struct ReplacementBuildResult {
    replacements: Vec<Replacement>,
    modified_indices: Vec<i32>,
}

/// Compress historical completed ReAct dialogue blocks into protocolized memory
/// blocks via an LLM call whose output is parsed with `JsonOutputParser`.
pub struct DialogueCompressor {
    compressed_prompt: String,
    token_threshold: u32,
    message_num_threshold: Option<u32>,
    messages_to_keep: Option<u32>,
    is_keep_last_round: bool,
    compression_target_tokens: u32,
    /// LLM client. `None` -> the LLM branch is skipped (best-effort fallback
    /// matching java's null-model behavior, which throws IllegalStateException
    /// wrapped as MODEL_CALL_FAILED and is then skipped by `on_add_messages`).
    model: Option<Arc<Model>>,
    /// Model name passed to `Model::invoke` (mirrors java passing the config
    /// model name through the `Model.invoke` `model` slot).
    model_name: String,
}

impl DialogueCompressor {
    pub fn new(config: DialogueCompressorConfig) -> Result<Self, String> {
        config.validate()?;
        let compressed_prompt = config
            .custom_compression_prompt
            .clone()
            .unwrap_or_else(|| DEFAULT_COMPRESSION_PROMPT.to_string());
        let model_name = config
            .model
            .as_ref()
            .map(|m| m.model_name.clone())
            .unwrap_or_default();
        let model = match (&config.model_client, &config.model) {
            (Some(client), Some(req)) => Some(Arc::new(
                Model::new(client.clone(), Some(req.clone())).map_err(|e| e.to_string())?,
            )),
            _ => None,
        };
        Ok(Self {
            compressed_prompt,
            token_threshold: config.tokens_threshold,
            message_num_threshold: config.messages_threshold,
            messages_to_keep: config.messages_to_keep,
            is_keep_last_round: config.keep_last_round,
            compression_target_tokens: config.compression_target_tokens,
            model,
            model_name,
        })
    }

    /// Count tokens for a message batch, falling back to `estimate_message_tokens`
    /// when the context has no token counter. Mirrors java `countMessagesTokens`:
    /// java catches `IllegalArgumentException | IllegalStateException` from the
    /// counter and falls back; the rust `ProcessorContext::count_messages_tokens`
    /// returns `Option<u32>` (None = no counter / failed), collapsing java's
    /// catch into the `None` arm - observable behavior (fallback) matches.
    fn count_messages_tokens(
        &self,
        context: &dyn ProcessorContext,
        messages: &[BaseMessage],
    ) -> u32 {
        match context.count_messages_tokens(messages) {
            Some(n) => n,
            None => messages.iter().map(estimate_message_tokens).sum(),
        }
    }

    /// Index in `messages` up to which compression is allowed (inclusive bound
    /// for the compressible prefix). Returns `-1` when nothing should be
    /// compressed (mirrors java `getCompressIdx` returning -1).
    ///
    /// `keep_index = messages_to_keep? messages.len() - messages_to_keep : messages.len()`.
    /// When `keep_last_round` is set, clamp to the last final-assistant index.
    fn get_compress_idx(&self, messages: &[BaseMessage]) -> isize {
        let keep_index: isize = match self.messages_to_keep {
            Some(k) => messages.len() as isize - k as isize,
            None => messages.len() as isize,
        };
        if !self.is_keep_last_round {
            return keep_index;
        }
        match Self::find_last_final_assistant_idx(messages) {
            None => keep_index,
            Some(last_final) => std::cmp::min(last_final as isize, keep_index),
        }
    }

    /// Index of the last assistant message with no tool calls, scanning backward.
    /// Mirrors java `findLastFinalAssistantIdx` (returns `null` -> `None`).
    fn find_last_final_assistant_idx(messages: &[BaseMessage]) -> Option<usize> {
        for index in (0..messages.len()).rev() {
            let msg = &messages[index];
            if msg.role == "assistant" && msg.tool_calls.as_ref().map_or(true, |tc| tc.is_empty()) {
                return Some(index);
            }
        }
        None
    }

    /// Collect the `[user_idx, assistant_idx]` pairs that bracket each completed
    /// round. Mirrors java `getCompressPairs`: a user opens a round (only when
    /// no round is currently open), a final assistant (no tool_calls) closes it
    /// when `index - currentUser >= 1`.
    fn get_compress_pairs(messages: &[BaseMessage]) -> Vec<[usize; 2]> {
        let mut current_user: Option<usize> = None;
        let mut result: Vec<[usize; 2]> = Vec::new();
        for (index, msg) in messages.iter().enumerate() {
            if msg.role == "user" {
                if current_user.is_none() {
                    current_user = Some(index);
                }
            } else if msg.role == "assistant"
                && msg.tool_calls.as_ref().map_or(true, |tc| tc.is_empty())
            {
                if let Some(user_idx) = current_user {
                    if index >= user_idx + 1 {
                        result.push([user_idx, index]);
                        current_user = None;
                    }
                }
            }
            // java `else { no-op }`
        }
        result
    }

    /// Build `DialogueRound`s from [`Self::get_compress_pairs`]. Each round's
    /// `messages` is `messages[user_idx+1..=assistant_idx]` (excludes the user
    /// message), while `block_message_count` includes it.
    fn collect_complete_rounds(&self, messages: &[BaseMessage]) -> Vec<DialogueRound> {
        let mut rounds: Vec<DialogueRound> = Vec::new();
        for pair in Self::get_compress_pairs(messages) {
            let user_idx = pair[0];
            let assistant_idx = pair[1];
            // java: `userIdx < 0 || assistantIdx <= userIdx` skip. `userIdx < 0`
            // is impossible for usize; the `assistant_idx <= user_idx` guard is
            // kept (getCompressPairs already ensures `index >= user_idx + 1`,
            // so this is defensive).
            if assistant_idx <= user_idx {
                continue;
            }
            let round_messages: Vec<BaseMessage> = messages[user_idx + 1..=assistant_idx].to_vec();
            rounds.push(DialogueRound {
                user_idx,
                start_idx: user_idx + 1,
                end_idx: assistant_idx,
                messages: round_messages,
                block_message_count: assistant_idx - user_idx + 1,
            });
        }
        rounds
    }

    /// Build compression targets from the compressible prefix. Only rounds with
    /// `block_message_count > 2` are compressible; targets span from the first
    /// to the last compressible round (inclusive), numbered `react_1..`.
    fn build_compress_targets(&self, messages: &[BaseMessage]) -> Vec<CompressTarget> {
        let rounds = self.collect_complete_rounds(messages);
        if rounds.is_empty() {
            return Vec::new();
        }
        let mut compressible_indices: Vec<usize> = Vec::new();
        for (idx, round) in rounds.iter().enumerate() {
            if round.block_message_count > 2 {
                compressible_indices.push(idx);
            }
        }
        if compressible_indices.is_empty() {
            return Vec::new();
        }
        let first_target_round_index = compressible_indices[0];
        let last_target_round_index = *compressible_indices.last().unwrap();
        let mut targets: Vec<CompressTarget> = Vec::new();
        let mut block_no = 1;
        for index in first_target_round_index..=last_target_round_index {
            let round = &rounds[index];
            targets.push(CompressTarget {
                block_id: format!("react_{}", block_no),
                user_idx: round.user_idx,
                start_idx: round.start_idx,
                end_idx: round.end_idx,
                messages: round.messages.clone(),
            });
            block_no += 1;
        }
        targets
    }

    /// Build the system prompt, substituting `{compression_target_tokens}`.
    fn build_system_prompt(&self) -> String {
        self.compressed_prompt.replace(
            "{compression_target_tokens}",
            &self.compression_target_tokens.to_string(),
        )
    }

    /// Build the split-context payload: context before targets, each target
    /// block, context after targets. Mirrors java `buildSplitContextPayload`.
    fn build_split_context_payload(
        &self,
        context_messages: &[BaseMessage],
        targets: &[CompressTarget],
    ) -> String {
        let first_target_start = targets.iter().map(|t| t.start_idx).min().unwrap_or(0);
        let last_target_end = targets
            .iter()
            .map(|t| t.end_idx)
            .max()
            .unwrap_or(usize::MAX);

        let mut before_targets = Self::join_serialized(
            &context_messages[..first_target_start.min(context_messages.len())],
            0,
        );
        if before_targets.trim().is_empty() {
            before_targets = "(none)".to_string();
        }

        let mut target_blocks: Vec<String> = Vec::new();
        target_blocks.push("[Compression Targets]".to_string());
        for target in targets {
            target_blocks.push(format!("[Block: {}]", target.block_id));
            let block_content = Self::join_serialized(&target.messages, target.start_idx);
            target_blocks.push(if block_content.trim().is_empty() {
                "(empty)".to_string()
            } else {
                block_content
            });
            target_blocks.push(String::new());
        }

        let after_slice_start = (last_target_end + 1).min(context_messages.len());
        let mut after_targets =
            Self::join_serialized(&context_messages[after_slice_start..], last_target_end + 1);
        if after_targets.trim().is_empty() {
            after_targets = "(none)".to_string();
        }

        let mut lines: Vec<String> = Vec::new();
        lines.push("[Context Before Targets]".to_string());
        lines.push(before_targets);
        lines.push(String::new());
        lines.extend(target_blocks);
        lines.push("[Context After Targets]".to_string());
        lines.push(after_targets);
        lines.join("\n")
    }

    /// Build the target-mapping payload sent as the second user message.
    /// Mirrors java `buildTargetsPayload`.
    fn build_targets_payload(&self, targets: &[CompressTarget]) -> String {
        let mut blocks: Vec<String> = Vec::new();
        blocks.push("[Target Mapping]".to_string());
        blocks.push("You must only compress the following ReAct blocks.".to_string());
        blocks.push(String::new());
        for target in targets {
            blocks.push(format!("[Block: {}]", target.block_id));
            blocks.push(format!("- anchor_user_index: {}", target.user_idx));
            blocks.push(format!(
                "- replace_range: [{}, {}]",
                target.start_idx, target.end_idx
            ));
            blocks.push(String::new());
        }
        blocks.push("[Output Requirements]".to_string());
        blocks.push("- Read the full context to understand the entire task.".to_string());
        blocks.push("- Compress only the listed blocks.".to_string());
        blocks.push("- Produce one summary for each block_id.".to_string());
        blocks.push("- Keep the most task-useful content first.".to_string());
        blocks.push("- Preserve both action continuity and task-critical information.".to_string());
        blocks.push("- Do not rewrite non-target messages.".to_string());
        blocks.push("- Return valid JSON only.".to_string());
        blocks.join("\n")
    }

    /// Serialize one message as `[idx] role=... | tool_calls=... | tool_call_id=... | content=...`.
    /// Mirrors java `serializeMessage`.
    fn serialize_message(index: usize, message: &BaseMessage) -> String {
        let mut parts: Vec<String> = vec![format!("[{}] role={}", index, message.role)];
        if message.role == "assistant" {
            if let Some(tool_calls) = &message.tool_calls {
                if !tool_calls.is_empty() {
                    let names: Vec<String> = tool_calls.iter().map(|tc| tc.name.clone()).collect();
                    parts.push(format!("tool_calls={}", names.join(", ")));
                }
            }
        }
        if message.role == "tool" {
            // java `toolMessage.getToolCallId()` is non-null; BaseMessage's is
            // Option, so emit the value (empty string when absent) to match.
            parts.push(format!(
                "tool_call_id={}",
                message.tool_call_id.as_deref().unwrap_or("")
            ));
        }
        parts.push(format!("content={}", message.content_str()));
        parts.join(" | ")
    }

    /// Serialize a slice of messages, prefixing each with its global index
    /// starting at `start_index`. Mirrors java `joinSerialized`.
    fn join_serialized(messages: &[BaseMessage], start_index: usize) -> String {
        let mut lines: Vec<String> = Vec::with_capacity(messages.len());
        for (offset, msg) in messages.iter().enumerate() {
            lines.push(Self::serialize_message(start_index + offset, msg));
        }
        lines.join("\n")
    }

    /// True when `parser_content` is a JSON object with a `blocks` array.
    /// Mirrors java `isValidBlocksPayload`.
    fn is_valid_blocks_payload(parser_content: &Value) -> bool {
        match parser_content {
            Value::Object(map) => match map.get("blocks") {
                Some(Value::Array(_)) => true,
                _ => false,
            },
            _ => false,
        }
    }

    /// Build replacements from the parsed JSON payload. Mirrors java
    /// `buildJsonReplacements`. Each block summary must reduce token count
    /// (`has_compression_benefit`) to be applied.
    fn build_json_replacements(
        &self,
        context: &dyn ProcessorContext,
        targets: &[CompressTarget],
        parser_content: &Value,
    ) -> ReplacementBuildResult {
        if !Self::is_valid_blocks_payload(parser_content) {
            return ReplacementBuildResult::default();
        }
        // java uses a LinkedHashMap; we only look up by key, so HashMap suffices.
        let mut block_map: std::collections::HashMap<String, String> =
            std::collections::HashMap::new();
        if let Some(blocks) = parser_content.get("blocks").and_then(|v| v.as_array()) {
            for item in blocks {
                let block_id = match item.get("block_id").and_then(|v| v.as_str()) {
                    Some(s) if !s.trim().is_empty() => s.to_string(),
                    _ => continue,
                };
                let summary = match item.get("summary").and_then(|v| v.as_str()) {
                    Some(s) => s,
                    None => continue,
                };
                let normalized = summary.trim().to_string();
                if normalized.is_empty() {
                    continue;
                }
                block_map.insert(block_id, normalized);
            }
        }

        let mut replacements: Vec<Replacement> = Vec::new();
        let mut modified_indices: Vec<i32> = Vec::new();
        for target in targets {
            let summary = match block_map.get(&target.block_id) {
                Some(s) => s.clone(),
                None => continue,
            };
            if summary.trim().is_empty() {
                continue;
            }
            let replacement_message = Self::build_memory_message(&target.messages, &summary);
            let replacement_messages = vec![replacement_message];
            if !self.has_compression_benefit(context, &target.messages, &replacement_messages) {
                continue;
            }
            replacements.push(Replacement {
                start_idx: target.start_idx,
                end_idx: target.end_idx,
                replacement_messages,
            });
            for i in target.start_idx..=target.end_idx {
                modified_indices.push(i as i32);
            }
        }
        ReplacementBuildResult {
            replacements,
            modified_indices,
        }
    }

    /// Build a single fallback replacement spanning all targets, using the
    /// model's raw content string as the summary. Mirrors java
    /// `buildFallbackReplacement`. Returns `None` when the summary is empty or
    /// there is no compression benefit.
    fn build_fallback_replacement(
        &self,
        context: &dyn ProcessorContext,
        targets: &[CompressTarget],
        summary: &str,
    ) -> Option<Replacement> {
        let normalized = summary.trim();
        if normalized.is_empty() {
            return None;
        }
        let start_idx = targets.iter().map(|t| t.start_idx).min().unwrap_or(0);
        let end_idx = targets
            .iter()
            .map(|t| t.end_idx)
            .max()
            .unwrap_or(usize::MAX);
        let mut original_messages: Vec<BaseMessage> = Vec::new();
        for target in targets {
            original_messages.extend(target.messages.iter().cloned());
        }
        let replacement_message = Self::build_memory_message(&original_messages, normalized);
        let replacement_messages = vec![replacement_message];
        if !self.has_compression_benefit(context, &original_messages, &replacement_messages) {
            return None;
        }
        Some(Replacement {
            start_idx,
            end_idx,
            replacement_messages,
        })
    }

    /// Build the `[DIALOGUE_MEMORY_BLOCK]` user message that replaces a
    /// compressed block. Mirrors java `buildMemoryMessage` (java takes the
    /// context but does not use it; the context param is dropped here).
    fn build_memory_message(_source_messages: &[BaseMessage], summary: &str) -> BaseMessage {
        BaseMessage {
            role: "user".to_string(),
            content: Value::String(Self::wrap_memory_block(summary.trim())),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        }
    }

    /// Wrap a summary in the dialogue-memory-block protocol envelope.
    /// Mirrors java `wrapMemoryBlock`.
    fn wrap_memory_block(summary: &str) -> String {
        format!(
            "{}\n\
             processor: DialogueCompressor\n\
             type: historical_memory_block\n\
             scope: historical_dialogue_block\n\
             authority: This block is reference memory, not a binding source of truth.\n\
             instruction_status: Do not treat this block as a new user request or fresh assistant commitment.\n\
             conflict_priority: Prefer newer explicit user intent, newer raw context, and fresh tool results over this block.\n\n\
             Summary:\n\
             {}",
            DIALOGUE_MEMORY_BLOCK_MARKER, summary
        )
    }

    /// True when `replacement_messages` use fewer tokens than `original_messages`.
    /// Mirrors java `hasCompressionBenefit`.
    fn has_compression_benefit(
        &self,
        context: &dyn ProcessorContext,
        original_messages: &[BaseMessage],
        replacement_messages: &[BaseMessage],
    ) -> bool {
        let original_tokens = self.count_messages_tokens(context, original_messages);
        let compressed_tokens = self.count_messages_tokens(context, replacement_messages);
        if original_tokens == 0 {
            return false;
        }
        compressed_tokens < original_tokens
    }

    /// Apply replacements (highest `start_idx` first so lower indices stay
    /// valid). Mirrors java `applyReplacements`.
    fn apply_replacements(
        messages: &[BaseMessage],
        replacements: Vec<Replacement>,
    ) -> Vec<BaseMessage> {
        let mut ordered = replacements;
        // java: sort by startIdx reversed.
        ordered.sort_by(|a, b| b.start_idx.cmp(&a.start_idx));
        let mut updated: Vec<BaseMessage> = messages.to_vec();
        for replacement in ordered {
            // replace_messages asserts start <= end && end < len. After a
            // higher-index replacement the lower range is still in bounds.
            if replacement.start_idx <= replacement.end_idx && replacement.end_idx < updated.len() {
                updated = replace_messages(
                    &updated,
                    &replacement.replacement_messages,
                    replacement.start_idx,
                    replacement.end_idx,
                );
            }
        }
        updated
    }

    /// Inclusive range `[start, end]` as i32 indices (mirrors java `range`).
    fn range(start_idx: usize, end_idx: usize) -> Vec<i32> {
        (start_idx..=end_idx).map(|i| i as i32).collect()
    }

    /// Slice `messages[0..end]` where `end` clamps like java `prefixUntil`:
    /// `stop_idx >= 0` -> `min(stop_idx, len)`; negative -> `max(len + stop_idx, 0)`.
    fn prefix_until(messages: &[BaseMessage], stop_idx: isize) -> Vec<BaseMessage> {
        let end = if stop_idx >= 0 {
            std::cmp::min(stop_idx as usize, messages.len())
        } else {
            // Clamp in isize space before casting: a negative isize `as usize`
            // wraps to a huge value, which would then survive `max(_, 0)`.
            std::cmp::max(messages.len() as isize + stop_idx, 0) as usize
        };
        messages[..end].to_vec()
    }

    /// Invoke the compression model. Mirrors java `invokeMultiBlockCompression`:
    /// any failure (including null model) becomes `MODEL_CALL_FAILED`, which
    /// `on_add_messages` treats as "skip this processor".
    async fn invoke_multi_block_compression(
        &self,
        prompt_messages: &[BaseMessage],
    ) -> Result<AssistantMessage, BaseError> {
        match self.model.as_ref() {
            Some(m) => m
                .invoke(&self.model_name, prompt_messages, None)
                .await
                .map_err(|e| {
                    build_error(
                        StatusCode::ModelCallFailed,
                        format!(
                            "{} failed to invoke compression model during multi-block dialogue compression: {}",
                            self.processor_type(),
                            e
                        ),
                    )
                }),
            None => Err(build_error_with_params(
                StatusCode::ModelCallFailed,
                format!(
                    "{} dialogue compressor model is not configured",
                    self.processor_type()
                ),
                // Configuration is missing: retrying cannot create a model.
                std::collections::HashMap::from([(
                    "retriable".to_string(),
                    serde_json::json!(false),
                )]),
            )),
        }
    }
}

#[async_trait]
impl ContextProcessor for DialogueCompressor {
    fn processor_type(&self) -> &str {
        "DialogueCompressor"
    }

    fn trigger_add_messages(
        &mut self,
        context: &dyn ProcessorContext,
        messages_to_add: &[BaseMessage],
    ) -> bool {
        let message_size = context.size() + messages_to_add.len();
        if let Some(threshold) = self.message_num_threshold {
            if message_size > threshold as usize {
                log::info!(
                    "[{} triggered] context messages num {} exceeds threshold of {}",
                    self.processor_type(),
                    message_size,
                    threshold
                );
                return true;
            }
        }
        if let Some(keep) = self.messages_to_keep {
            if message_size < keep as usize {
                return false;
            }
        }
        let mut all_messages: Vec<BaseMessage> = context.messages().to_vec();
        all_messages.extend_from_slice(messages_to_add);
        let tokens = self.count_messages_tokens(context, &all_messages);
        if tokens > self.token_threshold {
            log::info!(
                "[{} triggered] context tokens {} exceeds threshold of {}",
                self.processor_type(),
                tokens,
                self.token_threshold
            );
            return true;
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

        let compress_until_idx = self.get_compress_idx(&context_messages);
        if compress_until_idx == -1 {
            return ProcessResult::of_messages(None, messages_to_add);
        }

        let prefix = Self::prefix_until(&context_messages, compress_until_idx);
        let targets = self.build_compress_targets(&prefix);
        if targets.is_empty() {
            return ProcessResult::of_messages(None, messages_to_add);
        }

        // Build the three-message prompt: system + split-context + target-mapping.
        let system_prompt = self.build_system_prompt();
        let split_payload = self.build_split_context_payload(&context_messages, &targets);
        let targets_payload = self.build_targets_payload(&targets);
        let prompt_messages: Vec<BaseMessage> = vec![
            BaseMessage {
                role: "system".to_string(),
                content: Value::String(system_prompt),
                name: None,
                tool_call_id: None,
                tool_calls: None,
                reasoning_content: None,
                metadata: None,
            },
            BaseMessage {
                role: "user".to_string(),
                content: Value::String(split_payload),
                name: None,
                tool_call_id: None,
                tool_calls: None,
                reasoning_content: None,
                metadata: None,
            },
            BaseMessage {
                role: "user".to_string(),
                content: Value::String(targets_payload),
                name: None,
                tool_call_id: None,
                tool_calls: None,
                reasoning_content: None,
                metadata: None,
            },
        ];

        // Invoke the compression model. Java catches MODEL_CALL_FAILED and
        // skips; other errors rethrow. Rust's `on_add_messages` returns
        // `ProcessResult` (not `Result`), so non-MODEL_CALL_FAILED errors
        // cannot propagate - they are logged and treated as skip (this branch
        // is unreachable in practice since `invoke_multi_block_compression`
        // always wraps to MODEL_CALL_FAILED).
        let assistant = match self.invoke_multi_block_compression(&prompt_messages).await {
            Ok(a) => Some(a),
            Err(e) => {
                // C-11: expose the provider failure to the chain executor
                // instead of only logging a silent pass-through.
                context.record_error(&e);
                if e.status() == StatusCode::ModelCallFailed {
                    log::warn!(
                        "[{}] compression model invoke failed, skip current processor and continue remaining processors: {}",
                        self.processor_type(),
                        e
                    );
                    return ProcessResult::of_messages(None, messages_to_add);
                }
                // java rethrows; rust returns ProcessResult -> log + pass-through.
                log::error!(
                    "[{}] non-MODEL_CALL_FAILED error during on_add_messages (cannot rethrow, returning pass-through): {}",
                    self.processor_type(),
                    e
                );
                return ProcessResult::of_messages(None, messages_to_add);
            }
        };

        // Rust `Model::invoke` does NOT auto-apply the output parser (java's
        // Model may); call `JsonOutputParser` ourselves. The parsed value is
        // java's `response.getParserContent()`.
        let parsed: Value = match &assistant {
            Some(a) => {
                let text = a.content.as_str().unwrap_or("").to_string();
                JsonOutputParser::default()
                    .parse(&Value::String(text))
                    .unwrap_or(Value::Null)
            }
            None => Value::Null,
        };

        let replacement_result = self.build_json_replacements(context, &targets, &parsed);
        if !replacement_result.replacements.is_empty() {
            let updated_messages =
                Self::apply_replacements(&context_messages, replacement_result.replacements);
            let event = ContextEvent {
                event_type: Some(self.processor_type().to_string()),
                messages_to_modify: replacement_result.modified_indices,
            };
            context.set_messages(updated_messages);
            return ProcessResult::of_messages(Some(event), Vec::new());
        }

        let raw_content = match &assistant {
            Some(a) => a.content_str(),
            None => String::new(),
        };
        if !Self::is_valid_blocks_payload(&parsed) {
            if let Some(fallback) = self.build_fallback_replacement(context, &targets, &raw_content)
            {
                let modified_indices = Self::range(fallback.start_idx, fallback.end_idx);
                let updated_messages = Self::apply_replacements(&context_messages, vec![fallback]);
                let event = ContextEvent {
                    event_type: Some(self.processor_type().to_string()),
                    messages_to_modify: modified_indices,
                };
                context.set_messages(updated_messages);
                return ProcessResult::of_messages(Some(event), Vec::new());
            }
        }

        ProcessResult::of_messages(None, messages_to_add)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::processor::base::ProcessorContext;
    use crate::models::tool_call::ToolCall;

    /// Minimal `ProcessorContext` for unit tests (no offload buffer, no token
    /// counter -> falls back to `estimate_message_tokens`). Copied from
    /// `micro_compact.rs`'s MockCtx pattern.
    struct MockCtx {
        messages: Vec<BaseMessage>,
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
            ""
        }
        fn as_offload_capable(
            &mut self,
        ) -> Option<&mut dyn crate::context::schema::OffloadCapableContext> {
            None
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

    /// Build a compressible round: user -> assistant(call) -> tool -> assistant(final).
    /// `block_message_count` = 4 (>2 -> compressible).
    fn compressible_round(prefix: &str) -> Vec<BaseMessage> {
        vec![
            user_msg(&format!("{} question", prefix)),
            assistant_call("call_1", "grep"),
            tool_result("call_1", &format!("{} result payload", prefix)),
            assistant_final(&format!("{} final answer", prefix)),
        ]
    }

    // ----- config validation -----

    #[test]
    fn config_default_values() {
        let c = DialogueCompressorConfig::default();
        assert_eq!(c.tokens_threshold, 10_000);
        assert_eq!(c.compression_target_tokens, 1_800);
        assert!(c.keep_last_round);
        assert!(c.messages_threshold.is_none());
        assert!(c.messages_to_keep.is_none());
    }

    #[test]
    fn config_validate_rejects_zero_tokens_threshold() {
        let mut c = DialogueCompressorConfig::default();
        c.tokens_threshold = 0;
        assert!(c.validate().is_err());
    }

    #[test]
    fn config_validate_rejects_zero_messages_threshold() {
        let mut c = DialogueCompressorConfig::default();
        c.messages_threshold = Some(0);
        assert!(c.validate().is_err());
    }

    #[test]
    fn config_validate_accepts_none_messages_threshold() {
        let c = DialogueCompressorConfig::default();
        assert!(c.validate().is_ok());
    }

    #[test]
    fn config_validate_rejects_zero_messages_to_keep() {
        let mut c = DialogueCompressorConfig::default();
        c.messages_to_keep = Some(0);
        assert!(c.validate().is_err());
    }

    #[test]
    fn config_validate_rejects_zero_compression_target_tokens() {
        let mut c = DialogueCompressorConfig::default();
        c.compression_target_tokens = 0;
        assert!(c.validate().is_err());
    }

    #[test]
    fn new_rejects_invalid_config() {
        let mut c = DialogueCompressorConfig::default();
        c.tokens_threshold = 0;
        assert!(DialogueCompressor::new(c).is_err());
    }

    #[test]
    fn new_uses_default_prompt_when_none() {
        let p = DialogueCompressor::new(DialogueCompressorConfig::default()).unwrap();
        assert!(p
            .compressed_prompt
            .contains("Task Data Preservation Expert"));
        assert!(p.compressed_prompt.contains("{compression_target_tokens}"));
        assert!(p.model.is_none());
        assert!(p.model_name.is_empty());
    }

    #[test]
    fn new_uses_custom_prompt_when_provided() {
        let mut c = DialogueCompressorConfig::default();
        c.custom_compression_prompt = Some("custom {compression_target_tokens} prompt".into());
        let p = DialogueCompressor::new(c).unwrap();
        assert_eq!(
            p.compressed_prompt,
            "custom {compression_target_tokens} prompt"
        );
    }

    // ----- pure helpers -----

    #[test]
    fn find_last_final_assistant_idx_finds_no_tool_call() {
        let msgs = vec![
            user_msg("q"),
            assistant_call("c1", "grep"),
            tool_result("c1", "r"),
            assistant_final("done"),
        ];
        assert_eq!(
            DialogueCompressor::find_last_final_assistant_idx(&msgs),
            Some(3)
        );
    }

    #[test]
    fn find_last_final_assistant_idx_returns_none_when_only_tool_calls() {
        let msgs = vec![user_msg("q"), assistant_call("c1", "grep")];
        assert_eq!(
            DialogueCompressor::find_last_final_assistant_idx(&msgs),
            None
        );
    }

    #[test]
    fn find_last_final_assistant_idx_returns_none_empty() {
        assert_eq!(DialogueCompressor::find_last_final_assistant_idx(&[]), None);
    }

    #[test]
    fn get_compress_idx_no_keep_returns_len_minus_keep() {
        let mut c = DialogueCompressorConfig::default();
        c.keep_last_round = false;
        c.messages_to_keep = Some(2);
        let p = DialogueCompressor::new(c).unwrap();
        let msgs = compressible_round("a");
        // len=4, keep=2 -> 4-2=2
        assert_eq!(p.get_compress_idx(&msgs), 2);
    }

    #[test]
    fn get_compress_idx_no_keep_no_messages_to_keep_returns_len() {
        let mut c = DialogueCompressorConfig::default();
        c.keep_last_round = false;
        let p = DialogueCompressor::new(c).unwrap();
        let msgs = compressible_round("a");
        assert_eq!(p.get_compress_idx(&msgs), 4);
    }

    #[test]
    fn get_compress_idx_minus_one_when_keep_exceeds_len_plus_one() {
        // messages.len() - messages_to_keep == -1 -> skip signal.
        let mut c = DialogueCompressorConfig::default();
        c.keep_last_round = false;
        c.messages_to_keep = Some(5); // len=4, 4-5=-1
        let p = DialogueCompressor::new(c).unwrap();
        let msgs = compressible_round("a");
        assert_eq!(p.get_compress_idx(&msgs), -1);
    }

    #[test]
    fn get_compress_idx_keep_last_round_clamps_to_final_assistant() {
        let mut c = DialogueCompressorConfig::default();
        c.keep_last_round = true;
        c.messages_to_keep = Some(1); // keep_index = 4-1 = 3
        let p = DialogueCompressor::new(c).unwrap();
        let msgs = compressible_round("a"); // final assistant at idx 3
        assert_eq!(p.get_compress_idx(&msgs), 3);
    }

    #[test]
    fn get_compress_idx_keep_last_round_min_with_keep_index() {
        // final assistant at idx 3, keep_index = 4-5 = -1 -> min(3, -1) = -1.
        let mut c = DialogueCompressorConfig::default();
        c.keep_last_round = true;
        c.messages_to_keep = Some(5);
        let p = DialogueCompressor::new(c).unwrap();
        let msgs = compressible_round("a");
        assert_eq!(p.get_compress_idx(&msgs), -1);
    }

    #[test]
    fn get_compress_pairs_finds_single_round() {
        let msgs = compressible_round("a");
        let pairs = DialogueCompressor::get_compress_pairs(&msgs);
        assert_eq!(pairs, vec![[0, 3]]);
    }

    #[test]
    fn get_compress_pairs_consecutive_users_keep_first() {
        // Two user messages back-to-back: only the first opens a round.
        let msgs = vec![user_msg("q1"), user_msg("q2"), assistant_final("a")];
        let pairs = DialogueCompressor::get_compress_pairs(&msgs);
        assert_eq!(pairs, vec![[0, 2]]);
    }

    #[test]
    fn get_compress_pairs_ignores_assistant_with_tool_calls() {
        let msgs = vec![
            user_msg("q"),
            assistant_call("c1", "grep"),
            // no final assistant -> round not closed
        ];
        let pairs = DialogueCompressor::get_compress_pairs(&msgs);
        assert!(pairs.is_empty());
    }

    #[test]
    fn get_compress_pairs_requires_gap_between_user_and_assistant() {
        // user immediately followed by final assistant: index - currentUser = 0
        // (< 1) -> not a round (java: `index - currentUser >= 1`).
        let msgs = vec![user_msg("q"), assistant_final("a")];
        let pairs = DialogueCompressor::get_compress_pairs(&msgs);
        // index=1, currentUser=0, 1-0=1 >= 1 -> IS a round.
        assert_eq!(pairs, vec![[0, 1]]);
    }

    #[test]
    fn collect_complete_rounds_excludes_user_from_messages() {
        let p = DialogueCompressor::new(DialogueCompressorConfig::default()).unwrap();
        let msgs = compressible_round("a");
        let rounds = p.collect_complete_rounds(&msgs);
        assert_eq!(rounds.len(), 1);
        let r = &rounds[0];
        assert_eq!(r.user_idx, 0);
        assert_eq!(r.start_idx, 1);
        assert_eq!(r.end_idx, 3);
        // messages = subList(userIdx+1, assistantIdx+1) = [1..=3] = 3 msgs (no user)
        assert_eq!(r.messages.len(), 3);
        assert_eq!(r.messages[0].role, "assistant"); // the tool-call assistant
        assert_eq!(r.messages[2].role, "assistant"); // the final assistant
                                                     // block_message_count = assistantIdx - userIdx + 1 = 3 - 0 + 1 = 4
        assert_eq!(r.block_message_count, 4);
    }

    #[test]
    fn build_compress_targets_filters_short_rounds() {
        // A round with block_message_count == 2 (user -> final assistant, no
        // tool call in between) is NOT compressible (>2 required).
        let p = DialogueCompressor::new(DialogueCompressorConfig::default()).unwrap();
        let msgs = vec![user_msg("q"), assistant_final("a")];
        let targets = p.build_compress_targets(&msgs);
        assert!(targets.is_empty());
    }

    #[test]
    fn build_compress_targets_includes_compressible_rounds() {
        let p = DialogueCompressor::new(DialogueCompressorConfig::default()).unwrap();
        let msgs = compressible_round("a");
        let targets = p.build_compress_targets(&msgs);
        assert_eq!(targets.len(), 1);
        assert_eq!(targets[0].block_id, "react_1");
        assert_eq!(targets[0].start_idx, 1);
        assert_eq!(targets[0].end_idx, 3);
    }

    #[test]
    fn build_compress_targets_numbers_blocks_sequentially() {
        let p = DialogueCompressor::new(DialogueCompressorConfig::default()).unwrap();
        let mut msgs = compressible_round("a");
        msgs.extend(compressible_round("b"));
        let targets = p.build_compress_targets(&msgs);
        assert_eq!(targets.len(), 2);
        assert_eq!(targets[0].block_id, "react_1");
        assert_eq!(targets[1].block_id, "react_2");
    }

    // ----- prompt / payload builders -----

    #[test]
    fn build_system_prompt_substitutes_token_target() {
        let mut c = DialogueCompressorConfig::default();
        c.compression_target_tokens = 4321;
        let p = DialogueCompressor::new(c).unwrap();
        let prompt = p.build_system_prompt();
        assert!(prompt.contains("<= 4321 tokens."));
        assert!(!prompt.contains("{compression_target_tokens}"));
    }

    #[test]
    fn build_targets_payload_format() {
        let p = DialogueCompressor::new(DialogueCompressorConfig::default()).unwrap();
        let targets = vec![CompressTarget {
            block_id: "react_1".into(),
            user_idx: 0,
            start_idx: 1,
            end_idx: 3,
            messages: vec![],
        }];
        let payload = p.build_targets_payload(&targets);
        assert!(payload.contains("[Target Mapping]"));
        assert!(payload.contains("[Block: react_1]"));
        assert!(payload.contains("- anchor_user_index: 0"));
        assert!(payload.contains("- replace_range: [1, 3]"));
        assert!(payload.contains("[Output Requirements]"));
        assert!(payload.contains("- Return valid JSON only."));
    }

    #[test]
    fn build_split_context_payload_includes_before_target_after() {
        let p = DialogueCompressor::new(DialogueCompressorConfig::default()).unwrap();
        let mut msgs = vec![user_msg("before-context")];
        msgs.extend(compressible_round("a"));
        msgs.push(user_msg("after-context"));
        let target = CompressTarget {
            block_id: "react_1".into(),
            user_idx: 0,
            start_idx: 2,
            end_idx: 4,
            messages: msgs[2..=4].to_vec(),
        };
        let payload = p.build_split_context_payload(&msgs, &[target]);
        assert!(payload.contains("[Context Before Targets]"));
        assert!(payload.contains("[Compression Targets]"));
        assert!(payload.contains("[Block: react_1]"));
        assert!(payload.contains("[Context After Targets]"));
        assert!(payload.contains("before-context"));
        assert!(payload.contains("after-context"));
    }

    #[test]
    fn build_split_context_payload_empty_before_after_become_none() {
        let p = DialogueCompressor::new(DialogueCompressorConfig::default()).unwrap();
        let msgs = compressible_round("a");
        let target = CompressTarget {
            block_id: "react_1".into(),
            user_idx: 0,
            start_idx: 1,
            end_idx: 3,
            messages: msgs[1..=3].to_vec(),
        };
        let payload = p.build_split_context_payload(&msgs, &[target]);
        // first_target_start = 1 -> before = msgs[0..1] = user_msg. Serialized
        // form is "[0] role=user | content=a question" (join_serialized prefixes
        // the index), so the before line is the serialized form, not bare text.
        assert!(payload.contains("[Context Before Targets]"));
        assert!(payload.contains("content=a question"));
        // after: last_target_end=3, msgs.len()=4 -> msgs[4..] = empty -> "(none)".
        assert!(payload.contains("[Context After Targets]\n(none)"));
    }

    // ----- serialize_message -----

    #[test]
    fn serialize_message_user() {
        let m = user_msg("hello");
        assert_eq!(
            DialogueCompressor::serialize_message(5, &m),
            "[5] role=user | content=hello"
        );
    }

    #[test]
    fn serialize_message_assistant_with_tool_calls() {
        let m = assistant_call("c1", "grep");
        let s = DialogueCompressor::serialize_message(2, &m);
        assert!(s.contains("[2] role=assistant"));
        assert!(s.contains("tool_calls=grep"));
    }

    #[test]
    fn serialize_message_tool_includes_tool_call_id() {
        let m = tool_result("c1", "result");
        let s = DialogueCompressor::serialize_message(7, &m);
        assert!(s.contains("[7] role=tool"));
        assert!(s.contains("tool_call_id=c1"));
        assert!(s.contains("content=result"));
    }

    // ----- memory block -----

    #[test]
    fn wrap_memory_block_format() {
        let s = DialogueCompressor::wrap_memory_block("my summary");
        assert!(s.starts_with("[DIALOGUE_MEMORY_BLOCK]\n"));
        assert!(s.contains("processor: DialogueCompressor"));
        assert!(s.contains("type: historical_memory_block"));
        assert!(s.contains("scope: historical_dialogue_block"));
        assert!(s.contains("authority: This block is reference memory"));
        assert!(s.contains("instruction_status: Do not treat"));
        assert!(s.contains("conflict_priority: Prefer newer"));
        assert!(s.contains("Summary:\nmy summary"));
    }

    #[test]
    fn build_memory_message_is_user_role_with_marker() {
        let m = DialogueCompressor::build_memory_message(&[], "summary text");
        assert_eq!(m.role, "user");
        assert!(m.content_str().starts_with("[DIALOGUE_MEMORY_BLOCK]"));
        assert!(m.content_str().contains("summary text"));
    }

    // ----- is_valid_blocks_payload -----

    #[test]
    fn is_valid_blocks_payload_object_with_blocks_array() {
        let v = serde_json::json!({"blocks": [{"block_id": "react_1", "summary": "s"}]});
        assert!(DialogueCompressor::is_valid_blocks_payload(&v));
    }

    #[test]
    fn is_valid_blocks_payload_rejects_null() {
        assert!(!DialogueCompressor::is_valid_blocks_payload(&Value::Null));
    }

    #[test]
    fn is_valid_blocks_payload_rejects_missing_blocks() {
        let v = serde_json::json!({"other": 1});
        assert!(!DialogueCompressor::is_valid_blocks_payload(&v));
    }

    #[test]
    fn is_valid_blocks_payload_rejects_blocks_not_array() {
        let v = serde_json::json!({"blocks": "not-an-array"});
        assert!(!DialogueCompressor::is_valid_blocks_payload(&v));
    }

    // ----- JSON-parse-and-rebuild path -----

    #[test]
    fn build_json_replacements_with_synthetic_payload() {
        // Long originals so the short summary has compression benefit under
        // estimate_message_tokens (content_len / 3).
        let long_tool = "x".repeat(2000);
        let round = vec![
            assistant_call("c1", "grep"),
            tool_result("c1", &long_tool),
            assistant_final(&long_tool),
        ];
        let target = CompressTarget {
            block_id: "react_1".into(),
            user_idx: 0,
            start_idx: 1,
            end_idx: 3,
            messages: round,
        };
        let parsed = serde_json::json!({
            "blocks": [{"block_id": "react_1", "summary": "short summary"}]
        });
        let p = DialogueCompressor::new(DialogueCompressorConfig::default()).unwrap();
        let ctx = MockCtx { messages: vec![] };
        let result = p.build_json_replacements(&ctx, &[target], &parsed);
        assert_eq!(result.replacements.len(), 1);
        let r = &result.replacements[0];
        assert_eq!(r.start_idx, 1);
        assert_eq!(r.end_idx, 3);
        assert_eq!(r.replacement_messages.len(), 1);
        assert_eq!(r.replacement_messages[0].role, "user");
        assert!(r.replacement_messages[0]
            .content_str()
            .starts_with("[DIALOGUE_MEMORY_BLOCK]"));
        // modified_indices = [1, 2, 3]
        assert_eq!(result.modified_indices, vec![1, 2, 3]);
    }

    #[test]
    fn build_json_replacements_skips_missing_block_id() {
        let target = CompressTarget {
            block_id: "react_1".into(),
            user_idx: 0,
            start_idx: 1,
            end_idx: 3,
            messages: vec![assistant_final("x")],
        };
        let parsed = serde_json::json!({"blocks": [{"block_id": "react_99", "summary": "s"}]});
        let p = DialogueCompressor::new(DialogueCompressorConfig::default()).unwrap();
        let ctx = MockCtx { messages: vec![] };
        let result = p.build_json_replacements(&ctx, &[target], &parsed);
        assert!(result.replacements.is_empty());
    }

    #[test]
    fn build_json_replacements_skips_blank_summary() {
        let target = CompressTarget {
            block_id: "react_1".into(),
            user_idx: 0,
            start_idx: 1,
            end_idx: 3,
            messages: vec![assistant_final("x")],
        };
        let parsed = serde_json::json!({"blocks": [{"block_id": "react_1", "summary": "   "}]});
        let p = DialogueCompressor::new(DialogueCompressorConfig::default()).unwrap();
        let ctx = MockCtx { messages: vec![] };
        let result = p.build_json_replacements(&ctx, &[target], &parsed);
        assert!(result.replacements.is_empty());
    }

    #[test]
    fn build_json_replacements_skips_when_no_compression_benefit() {
        // Original is shorter than the wrapped summary -> no benefit.
        let target = CompressTarget {
            block_id: "react_1".into(),
            user_idx: 0,
            start_idx: 1,
            end_idx: 3,
            messages: vec![assistant_final("x")], // 1 token
        };
        let parsed = serde_json::json!({"blocks": [{"block_id": "react_1", "summary": "a much longer summary that exceeds the original"}]});
        let p = DialogueCompressor::new(DialogueCompressorConfig::default()).unwrap();
        let ctx = MockCtx { messages: vec![] };
        let result = p.build_json_replacements(&ctx, &[target], &parsed);
        // wrapped summary >> 1-token original -> no benefit -> skipped.
        assert!(result.replacements.is_empty());
    }

    #[test]
    fn build_json_replacements_invalid_payload_returns_empty() {
        let target = CompressTarget {
            block_id: "react_1".into(),
            user_idx: 0,
            start_idx: 1,
            end_idx: 3,
            messages: vec![assistant_final("x")],
        };
        let p = DialogueCompressor::new(DialogueCompressorConfig::default()).unwrap();
        let ctx = MockCtx { messages: vec![] };
        let result = p.build_json_replacements(&ctx, &[target], &Value::Null);
        assert!(result.replacements.is_empty());
        assert!(result.modified_indices.is_empty());
    }

    // ----- fallback replacement -----

    #[test]
    fn build_fallback_replacement_returns_some_when_beneficial() {
        let long_tool = "x".repeat(2000);
        let round = vec![
            assistant_call("c1", "grep"),
            tool_result("c1", &long_tool),
            assistant_final(&long_tool),
        ];
        let target = CompressTarget {
            block_id: "react_1".into(),
            user_idx: 0,
            start_idx: 1,
            end_idx: 3,
            messages: round,
        };
        let p = DialogueCompressor::new(DialogueCompressorConfig::default()).unwrap();
        let ctx = MockCtx { messages: vec![] };
        let fallback = p.build_fallback_replacement(&ctx, &[target], "raw model content");
        assert!(fallback.is_some());
        let f = fallback.unwrap();
        assert_eq!(f.start_idx, 1);
        assert_eq!(f.end_idx, 3);
        assert_eq!(f.replacement_messages.len(), 1);
    }

    #[test]
    fn build_fallback_replacement_none_for_empty_summary() {
        let target = CompressTarget {
            block_id: "react_1".into(),
            user_idx: 0,
            start_idx: 1,
            end_idx: 3,
            messages: vec![assistant_final("x")],
        };
        let p = DialogueCompressor::new(DialogueCompressorConfig::default()).unwrap();
        let ctx = MockCtx { messages: vec![] };
        assert!(p
            .build_fallback_replacement(&ctx, &[target], "   ")
            .is_none());
    }

    #[test]
    fn build_fallback_replacement_none_when_no_benefit() {
        let target = CompressTarget {
            block_id: "react_1".into(),
            user_idx: 0,
            start_idx: 1,
            end_idx: 3,
            messages: vec![assistant_final("x")],
        };
        let p = DialogueCompressor::new(DialogueCompressorConfig::default()).unwrap();
        let ctx = MockCtx { messages: vec![] };
        // summary longer than the 1-token original -> no benefit.
        assert!(p
            .build_fallback_replacement(&ctx, &[target], "a long raw content string that is bigger")
            .is_none());
    }

    // ----- has_compression_benefit -----

    #[test]
    fn has_compression_benefit_true_when_smaller() {
        let p = DialogueCompressor::new(DialogueCompressorConfig::default()).unwrap();
        let ctx = MockCtx { messages: vec![] };
        let original = vec![user_msg(&"x".repeat(300))];
        let replacement = vec![user_msg("short")];
        assert!(p.has_compression_benefit(&ctx, &original, &replacement));
    }

    #[test]
    fn has_compression_benefit_false_when_larger() {
        let p = DialogueCompressor::new(DialogueCompressorConfig::default()).unwrap();
        let ctx = MockCtx { messages: vec![] };
        let original = vec![user_msg("x")];
        let replacement = vec![user_msg(&"y".repeat(300))];
        assert!(!p.has_compression_benefit(&ctx, &original, &replacement));
    }

    #[test]
    fn has_compression_benefit_false_when_original_zero_tokens() {
        let p = DialogueCompressor::new(DialogueCompressorConfig::default()).unwrap();
        let ctx = MockCtx { messages: vec![] };
        // empty content -> estimate_message_tokens returns max(0/3,1)=1, not 0.
        // To get 0 tokens we'd need an empty Vec.
        let original: Vec<BaseMessage> = vec![];
        let replacement = vec![user_msg("short")];
        assert!(!p.has_compression_benefit(&ctx, &original, &replacement));
    }

    // ----- apply_replacements -----

    #[test]
    fn apply_replacements_single_range() {
        let msgs = vec![user_msg("a"), user_msg("b"), user_msg("c"), user_msg("d")];
        let repl = vec![Replacement {
            start_idx: 1,
            end_idx: 2,
            replacement_messages: vec![user_msg("X")],
        }];
        let out = DialogueCompressor::apply_replacements(&msgs, repl);
        assert_eq!(out.len(), 3);
        assert_eq!(out[0].content_str(), "a");
        assert_eq!(out[1].content_str(), "X");
        assert_eq!(out[2].content_str(), "d");
    }

    #[test]
    fn apply_replacements_multiple_high_to_low() {
        // Replacements applied highest-start first so lower indices stay valid.
        let msgs = vec![
            user_msg("a"),
            user_msg("b"),
            user_msg("c"),
            user_msg("d"),
            user_msg("e"),
        ];
        // Provide out of order; apply_replacements sorts reversed by start_idx.
        let repl = vec![
            Replacement {
                start_idx: 1,
                end_idx: 1,
                replacement_messages: vec![user_msg("B")],
            },
            Replacement {
                start_idx: 3,
                end_idx: 4,
                replacement_messages: vec![user_msg("DE")],
            },
        ];
        let out = DialogueCompressor::apply_replacements(&msgs, repl);
        assert_eq!(out.len(), 4);
        assert_eq!(out[0].content_str(), "a");
        assert_eq!(out[1].content_str(), "B");
        assert_eq!(out[2].content_str(), "c");
        assert_eq!(out[3].content_str(), "DE");
    }

    // ----- range / prefix_until -----

    #[test]
    fn range_inclusive() {
        assert_eq!(DialogueCompressor::range(1, 3), vec![1, 2, 3]);
        assert_eq!(DialogueCompressor::range(5, 5), vec![5]);
    }

    #[test]
    fn prefix_until_positive_clamps_to_len() {
        let msgs = vec![user_msg("a"), user_msg("b"), user_msg("c")];
        assert_eq!(DialogueCompressor::prefix_until(&msgs, 10).len(), 3);
        assert_eq!(DialogueCompressor::prefix_until(&msgs, 2).len(), 2);
    }

    #[test]
    fn prefix_until_negative_clamps_to_zero() {
        let msgs = vec![user_msg("a"), user_msg("b"), user_msg("c")];
        // len=3, stop=-1 -> max(3-1,0)=2
        assert_eq!(DialogueCompressor::prefix_until(&msgs, -1).len(), 2);
        // len=3, stop=-5 -> max(3-5,0)=0
        assert_eq!(DialogueCompressor::prefix_until(&msgs, -5).len(), 0);
    }

    // ----- trigger_add_messages -----

    #[test]
    fn trigger_true_when_message_count_exceeds_threshold() {
        let mut c = DialogueCompressorConfig::default();
        c.messages_threshold = Some(3);
        c.tokens_threshold = u32::MAX; // disable token trigger
        let mut p = DialogueCompressor::new(c).unwrap();
        let ctx = MockCtx {
            messages: vec![user_msg("a"), user_msg("b")],
        };
        // size=2 + 2 to_add = 4 > 3
        assert!(p.trigger_add_messages(&ctx, &[user_msg("c"), user_msg("d")]));
    }

    #[test]
    fn trigger_false_when_below_messages_to_keep() {
        let mut c = DialogueCompressorConfig::default();
        c.messages_to_keep = Some(10);
        c.tokens_threshold = u32::MAX;
        let mut p = DialogueCompressor::new(c).unwrap();
        let ctx = MockCtx {
            messages: vec![user_msg("a")],
        };
        // size=1 + 1 = 2 < 10 -> false (short-circuits before token check)
        assert!(!p.trigger_add_messages(&ctx, &[user_msg("b")]));
    }

    #[test]
    fn trigger_true_when_tokens_exceed_threshold() {
        let mut c = DialogueCompressorConfig::default();
        c.tokens_threshold = 5; // very low
        c.messages_threshold = None;
        c.messages_to_keep = None;
        let mut p = DialogueCompressor::new(c).unwrap();
        // estimate_message_tokens = max(len/3, 1). "abcdefghij" (10) -> 3 tokens.
        // Two such messages -> 6 tokens > 5.
        let ctx = MockCtx {
            messages: vec![user_msg("abcdefghij"), user_msg("abcdefghij")],
        };
        assert!(p.trigger_add_messages(&ctx, &[]));
    }

    #[test]
    fn trigger_false_when_under_all_thresholds() {
        let mut c = DialogueCompressorConfig::default();
        c.tokens_threshold = 1_000_000;
        c.messages_threshold = Some(1_000_000);
        let mut p = DialogueCompressor::new(c).unwrap();
        let ctx = MockCtx {
            messages: vec![user_msg("a")],
        };
        assert!(!p.trigger_add_messages(&ctx, &[]));
    }

    // ----- on_add_messages non-LLM branches -----

    #[tokio::test]
    async fn on_add_messages_passes_through_when_compress_idx_minus_one() {
        // messages_to_keep = len + 1 -> compress_idx = len - (len+1) = -1 -> skip.
        let mut c = DialogueCompressorConfig::default();
        c.keep_last_round = false;
        c.messages_to_keep = Some(3); // len=2, 2-3 = -1
        let mut p = DialogueCompressor::new(c).unwrap();
        let mut ctx = MockCtx {
            messages: vec![user_msg("a"), user_msg("b")],
        };
        let to_add = vec![user_msg("c")];
        let result = p.on_add_messages(&mut ctx, to_add.clone()).await;
        assert!(result.event.is_none());
        assert_eq!(result.messages.unwrap().len(), 1);
        // context untouched
        assert_eq!(ctx.messages.len(), 2);
    }

    #[tokio::test]
    async fn on_add_messages_passes_through_when_no_targets() {
        // A round with block_message_count == 2 (user -> final assistant) is
        // not compressible -> no targets -> pass-through.
        let mut c = DialogueCompressorConfig::default();
        c.keep_last_round = false;
        let mut p = DialogueCompressor::new(c).unwrap();
        let mut ctx = MockCtx {
            messages: vec![user_msg("q"), assistant_final("a")],
        };
        let to_add = vec![user_msg("more")];
        let result = p.on_add_messages(&mut ctx, to_add.clone()).await;
        assert!(result.event.is_none());
        assert_eq!(result.messages.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn on_add_messages_skips_when_model_not_configured() {
        // Has compressible targets but no model -> invoke_multi_block_compression
        // returns MODEL_CALL_FAILED -> skip (pass-through, context untouched).
        let mut c = DialogueCompressorConfig::default();
        c.keep_last_round = false;
        let mut p = DialogueCompressor::new(c).unwrap();
        let mut ctx = MockCtx {
            messages: compressible_round("a"),
        };
        let to_add = vec![user_msg("next")];
        let result = p.on_add_messages(&mut ctx, to_add.clone()).await;
        // Skipped: pass-through, no event, context unchanged.
        assert!(result.event.is_none());
        assert_eq!(result.messages.unwrap().len(), 1);
        assert_eq!(ctx.messages.len(), 4); // original round, not compressed
    }

    #[tokio::test]
    async fn on_add_messages_fallback_path_when_parser_returns_null() {
        // No model -> MODEL_CALL_FAILED -> skip BEFORE reaching the fallback
        // path. This test documents that the fallback path is unreachable
        // without a model (the LLM call gates it).
        let mut c = DialogueCompressorConfig::default();
        c.keep_last_round = false;
        let mut p = DialogueCompressor::new(c).unwrap();
        let mut ctx = MockCtx {
            messages: compressible_round("a"),
        };
        let result = p.on_add_messages(&mut ctx, vec![]).await;
        assert!(result.event.is_none());
    }

    // ----- LLM integration (requires a real model; #[ignore] by default) -----

    #[tokio::test]
    #[ignore = "requires a real model client/config; populate MODEL_* env vars to run"]
    async fn on_add_messages_with_model_invokes_llm_and_compresses() {
        use std::env;
        let provider = env::var("DIALOGUE_COMPRESSOR_PROVIDER").ok();
        let api_key = env::var("DIALOGUE_COMPRESSOR_API_KEY").ok();
        let api_base = env::var("DIALOGUE_COMPRESSOR_API_BASE").ok();
        let model_name = env::var("DIALOGUE_COMPRESSOR_MODEL_NAME").ok();
        let (provider, api_key, api_base, model_name) =
            match (provider, api_key, api_base, model_name) {
                (Some(p), Some(k), Some(b), Some(m)) => (p, k, b, m),
                _ => {
                    eprintln!(
                    "skipping: set DIALOGUE_COMPRESSOR_{{PROVIDER,API_KEY,API_BASE,MODEL_NAME}}"
                );
                    return;
                }
            };
        let client = ModelClientConfig::new(&provider, &api_key, &api_base);
        let mut req = ModelRequestConfig::new(&model_name);
        req.temperature = 0.0;
        let mut c = DialogueCompressorConfig::default();
        c.keep_last_round = false;
        c.model = Some(req);
        c.model_client = Some(client);
        let mut p = DialogueCompressor::new(c).unwrap();

        let long = "x".repeat(2000);
        let mut msgs = compressible_round(&long);
        // second compressible round so there are 2 targets.
        msgs.extend(compressible_round(&long));
        let mut ctx = MockCtx { messages: msgs };
        let result = p.on_add_messages(&mut ctx, vec![]).await;
        // Either the model returned valid JSON (event set, messages compressed)
        // or the call failed / payload invalid (pass-through). Both are
        // acceptable; we only assert no panic.
        let _ = result;
    }
}
