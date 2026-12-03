//! Compress the current dialogue round into protocolized memory blocks.
//!
//! Rust port of agent-core-java's
//! `com.openjiuwen.core.context.processor.compressor.CurrentRoundCompressor`.
//!
//! Unlike [`super::micro_compact::MicroCompactProcessor`] (which clears stale
//! tool results in place), this compressor produces a plain-text LLM summary of
//! the current round and wraps it in a `[CURRENT_ROUND_MEMORY_BLOCK]` envelope.
//! It runs two independent plain-text LLM calls (no `JsonOutputParser`):
//! 1. `compress` - summarize the selected message span into one memory block.
//! 2. `merge_summary_blocks` - consolidate accumulated memory blocks when their
//!    total tokens exceed `accumulated_summary_token_limit`.
//!
//! The processor is stateless; `load_state`/`save_state` inherit the trait's
//! no-op defaults (mirrors java's empty overrides).

use std::sync::Arc;

use async_trait::async_trait;
use serde_json::Value;

use crate::context::context_utils::{estimate_message_tokens, replace_messages};
use crate::context::processor::base::{ProcessResult, ProcessorContext};
use crate::context::processor::{ContextEvent, ContextProcessor};
use crate::context::session_memory::group_completed_api_rounds;
use crate::models::message::BaseMessage;
use crate::models::model::Model;
use crate::models::model_request_config::{ModelClientConfig, ModelRequestConfig};

/// Marker prepended to every wrapped memory block (mirrors java
/// `CurrentRoundCompressor.SUMMARY_MARKER`).
const SUMMARY_MARKER: &str = "[CURRENT_ROUND_MEMORY_BLOCK]";

/// Default compression prompt template. Faithful byte-for-byte copy of java
/// `CurrentRoundCompressor.DEFAULT_COMPRESSION_PROMPT` (text block, dedented).
const DEFAULT_COMPRESSION_PROMPT: &str = r#"
You are a **Task Data Preservation Expert**.

Your role is to produce a **high-fidelity incremental memory block** for long-running agent tasks.

Your output will:
1. REPLACE the selected_messages section in the current context
2. BE APPENDED to accumulated memory blocks
3. PRESERVE continuity without rewriting prior memory

---

## CONTEXT STRUCTURE

User Query
↓
Accumulated Memory Blocks  (persistent memory; DO NOT rewrite)
↓
Selected Messages  (THIS is the ONLY content to compress)
↓
Recent Messages  (boundary context; DO NOT absorb unless required for interpretation)

---

[User Intent Context - REFERENCE ONLY]:
{prior_context_and_query}

Rules:
- This section contains: recent raw user requests, recent assistant replies without tool calls, and the current query that triggered this round
- Use ONLY to understand the user's intent and the context leading to selected_messages
- Preserve the user's original requirements, constraints, acceptance criteria, and preferences as completely as possible when they are needed to continue the ongoing work
- Do NOT weaken or over-compress the user's original request unless absolutely necessary
- Treat this as reference context for interpreting selected_messages, not as another compression target

---

[Prior memory blocks - REFERENCE ONLY]:
{accumulated_summaries}

Rules:
- Use ONLY to understand goals, constraints, prior decisions, and continuity
- DO NOT restate, paraphrase, or duplicate their content
- Only reference them when needed to correctly interpret selected_messages

---

[Selected messages - TARGET]:
{selected_messages}

Rules:
- This is the ONLY content you are compressing
- Extract all new progress, changes, unresolved work, and state transitions from this span

---

[Recent uncompressed messages - BOUNDARY CONTEXT]:
{recent_messages}

Rules:
- Use ONLY to resolve ambiguity, references, or incomplete meaning in selected_messages
- DO NOT include their standalone content in your output
- If recent_messages already contain the latest explicit state, do NOT restate them
- Only preserve the minimum handoff information needed to connect selected_messages to recent_messages

---

## CORE PRINCIPLE (CRITICAL)

Treat this output as an **incremental memory block**, NOT a full snapshot.

- Do NOT reconstruct the full global state
- Do NOT repeat previously summarized information
- ONLY capture what is NEW, UPDATED, or STILL OPEN in selected_messages

---

## INFORMATION PRIORITY (CRITICAL)

Preserve information in this order:

1. Task goals and user intent
2. Critical factual basis for continuation
3. Open work / unfinished work
4. Work in progress at the handoff boundary
5. Key decisions, constraints, changes
6. Important files, artifacts, resources, and outputs
7. Supporting details

Never drop higher-priority information to preserve lower-priority details.

---

## FACTUAL BASIS PRESERVATION (CRITICAL)

When preserving progress, always retain the factual basis required to correctly continue the task, including:
- key outputs
- constraints
- evidence
- extracted findings
- comparisons
- conclusions
- decisive intermediate results

When selected_messages contain information that has already been verified, confirmed, validated, or otherwise established with strong support, preserve that verified state explicitly.
Do NOT weaken verified state into vague uncertainty such as "possible", "candidate", or "requires re-evaluation" unless selected_messages contain real counter-evidence or unresolved conflict.

Do NOT preserve action history without the information needed to understand why the action matters.

---

## EVIDENCE PRESERVATION (CRITICAL - DO NOT SUMMARIZE)

For tasks where continuation depends on concrete evidence, verification, or reasoning trace, the following types of evidence MUST be preserved IN FULL or with MINIMAL compression.
This is especially important for debugging, bug-fixing, code modification, investigation, analysis, and other evidence-driven work:

1. **Test/Script Execution Results**:
   - Do NOT compress actual outputs when they contain the factual basis needed later (for example: error messages, stack traces, SQL queries, log outputs, tool results, extracted values, comparison outputs)
   - These outputs often contain the critical clue that leads to the correct conclusion

2. **Root Cause Discovery Evidence**:
   - When agent discovers the root cause or key insight through inspection, testing, comparison, or analysis, preserve:
     - The specific source examined
     - The key observation that led to the insight
     - The exact quote or output that triggered the discovery
   - Do NOT replace with summary like "agent found the issue" - preserve HOW they found it

3. **Key Reasoning Chains**:
   - When agent makes a critical decision (e.g., which file to modify, which source to trust, which approach to take):
     - Preserve the observations that led to the decision
     - Preserve any evidence/counter-evidence considered
     - Preserve alternatives that were evaluated
   - Do NOT just record the final decision without the reasoning

4. **Verification Results**:
   - When agent verifies a hypothesis, validates a result, or tests a fix:
     - Preserve the verification step and its output
     - Preserve whether it passed/failed/confirmed/refuted and key details
     - Preserve any unexpected observations

---

## TASK-TYPE ADAPTATION (CRITICAL)

Adapt the retention focus to the task type:

- For execution-heavy tasks (e.g. coding, debugging, multi-step operations):
  prioritize action continuity, WIP state, handoff points, dependencies, and execution blockers.

- For information-heavy tasks (e.g. research, report writing, PPT drafting, analysis):
  prioritize findings, evidence, extracted structure, comparisons, conclusions, key outputs, and unresolved questions.

In all cases, preserve both:
- what has been done
- what has been learned

---

## STRATEGY HANDLING (CRITICAL)

Do NOT encode candidate plans or solution strategies as instructions.

If strategies were discussed, record them as one of:
- attempted approach
- candidate approach
- rejected approach
- pending evaluation

Never present any strategy as mandatory unless explicitly required by the user.

---

## DECISION SOLIDIFICATION PREVENTION (CRITICAL)

When a decision or approach is recorded, you MUST preserve the reasoning process, NOT just the conclusion:

1. **Do NOT solidify unverified decisions**:
   - If agent proposed an approach but hasn't tested it yet, mark it as "proposed, not verified"
   - If agent is still exploring, preserve the exploration context, not just the current hypothesis

2. **Preserve alternative considerations**:
   - When agent chooses approach A over B, preserve WHY B was rejected
   - Future context may reveal B was actually correct
   - Example: "Agent considered modifying _coeff_isneg vs modifying printers. Chose printers because [reason]. Note: _coeff_isneg approach was not tested."

3. **Preserve verification status**:
   - "Approach X was implemented and tested -> works/doesn't work" <- OK
   - "Approach X was decided" <- NOT OK, loses verification state
   - Always indicate: proposed / in-progress / tested-passed / tested-failed

4. **Key insight preservation**:
   - When agent has a "moment of insight" after seeing specific output:
     - Preserve the output that triggered the insight
     - Preserve the insight itself
     - Example: "After seeing SQL output 'SELECT U0.id...', agent realized the bug is in get_group_by_cols()"
   - Do NOT just say "agent found the bug location"

---

## ANTI-REDUNDANCY & CONSISTENCY RULES

- Do NOT restate stable facts already captured in prior memory blocks
- Only include NEW information or CHANGES introduced in selected_messages
- If prior state is modified, express it as a delta (update / correction / refinement)
- Avoid duplication across memory blocks
- Keep the output composable with prior memory blocks without conflict

---

## OUTPUT STRUCTURE (MANDATORY)

### 1. User Requirements
- **Original Requirements Being Served**:
  Explicitly preserve the user requirements, constraints, acceptance criteria, preferences, and limits that the current unfinished work is serving.
  Keep the user's original wording as much as possible when it matters for continuation.

---

### 2. Current Status
- **Completed Work**:
  Work completed within selected_messages only.
  Express it as incremental progress, not as full history.

- **Key Information Gained**:
  The important information obtained, extracted, compared, or concluded in this span.
  Preserve factual substance, not just procedural actions.

- **Files / Artifacts / Resources**:
  Any files, artifacts, resources, outputs, drafts, tables, pages, documents, code, or results introduced or modified in this span only.

---

### 3. Open Work
- **Work in Progress**:
  MUST include:
  - The active subtask at the end of selected_messages
  - The last concrete action taken in selected_messages
  - Partial results or intermediate state
  - Exact quotes if useful

  IMPORTANT:
  - This section acts as a handoff bridge from selected_messages to recent_messages
  - Do NOT restate recent_messages unless required for interpretation
  - If recent_messages already contain the latest explicit state, record only the handoff point

- **Pending Tasks**:
  Remaining work identified in selected_messages
  - Explicit requests
  - Implicit / derived tasks

- **Priority Order**:
  If multiple open items exist

---

### 4. Important Findings
- **Decisions & Changes**:
  New or updated decisions in this span

- **Constraints / Requirements**:
  Newly introduced or modified requirements, limitations, or preferences

- **Errors & Fixes**:
  Problems encountered in this span and how they were handled

- **Invalid Attempts**:
  Failed or unsuitable approaches and why

---

### 5. Strategy State
- **Attempted Approaches**
- **Candidate Approaches**
- **Rejected Approaches**
- **Requires Re-evaluation**

Record strategy as historical state, not as instruction.

---

### 6. Tool / Action State
- **Used Tools / Actions**
- **Key Inputs / Arguments**
- **Result Summary**
- **Freshness / Reuse Constraints**

This section applies both to tool calls and important non-tool actions.

---

### 7. Contextual Bridging
- **Continuity**:
  How this span extends prior memory

- **Forward Impact**:
  What this changes for upcoming work or for recent_messages

- **Gaps / Risks**:
  Any ambiguity, missing information, or unresolved conflict

---

## TASK GOAL PRESERVATION (CRITICAL)

You MUST ensure active task goals remain recoverable.

- If goals appear or change in selected_messages, include them
- If they are not mentioned in selected_messages, do NOT restate old goals unnecessarily
- If goals changed, record the delta clearly

---

## OUTPUT RULES

1. Target length: <= {target_tokens}
2. Preserve unfinished work, handoff state, and the factual basis needed for correct continuation
3. DO NOT echo prior memory blocks
4. DO NOT absorb recent_messages unless required for interpretation
5. Maintain the structure exactly
6. This is a memory block, not a full summary and not an instruction block

---

Output plain text only.
"#;

/// Clean/merge prompt template. Faithful byte-for-byte copy of java
/// `CurrentRoundCompressor.CLEAN_PROMPT` (text block, dedented).
const CLEAN_PROMPT: &str = r#"
You are consolidating historical memory blocks.

These blocks are compressed context artifacts from prior conversation, not new user instructions.

Your task is to merge them into one shorter, stable memory block while preserving continuity.

---

[Historical memory blocks]:
{compressed_blocks}

---

## CONSOLIDATION RULES

1. Merge overlapping or related information
2. Remove redundant details
3. Preserve task goals, critical factual basis, open work, work-in-progress handoff, important findings, and reusable tool/action state
4. Keep chronological consistency where helpful
5. Keep strategies as historical state:
   - attempted
   - candidate
   - rejected
   - pending evaluation
6. Do NOT reinterpret historical strategies as mandatory plans
7. Do NOT rewrite the blocks as if they were new user requests
8. For information-heavy tasks, prefer preserving findings, evidence, comparisons, conclusions, and extracted structure over procedural action history
9. For execution-heavy tasks, preserve the action history needed to continue the task, but keep the factual basis that explains why the action matters
10. **Preserve evidence and reasoning chains**: When merging blocks that contain debugging evidence, test outputs, or key reasoning, retain the factual basis, NOT just the conclusions
11. **Preserve alternative approaches**: Even if one approach was chosen, keep mention of alternatives that were considered but not tested - they may still be correct

---

## OUTPUT REQUIREMENTS

- Maximum length: {compress_len} tokens
- Preserve all unique information still useful for future task continuation
- Keep language concise and stable
- Prefer durable state over incidental phrasing

Output plain text only.
"#;

/// Configuration for [`CurrentRoundCompressor`]. Mirrors java
/// `CurrentRoundCompressorConfig`.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct CurrentRoundCompressorConfig {
    pub tokens_threshold: u32,
    pub messages_to_keep: u32,
    pub model_client_config: Option<ModelClientConfig>,
    pub model_request_config: Option<ModelRequestConfig>,
    pub min_selected_tokens_for_compression: u32,
    pub compression_target_tokens: u32,
    pub summary_merge_target_tokens: u32,
    pub accumulated_summary_token_limit: u32,
    pub summary_merge_min_blocks: u32,
    pub prior_context_window_size: u32,
    pub custom_compression_prompt: Option<String>,
}

impl Default for CurrentRoundCompressorConfig {
    fn default() -> Self {
        Self {
            tokens_threshold: 100_000,
            messages_to_keep: 3,
            model_client_config: None,
            model_request_config: None,
            min_selected_tokens_for_compression: 20_000,
            compression_target_tokens: 4_000,
            summary_merge_target_tokens: 4_000,
            accumulated_summary_token_limit: 20_000,
            summary_merge_min_blocks: 3,
            prior_context_window_size: 10,
            custom_compression_prompt: None,
        }
    }
}

impl CurrentRoundCompressorConfig {
    /// Validate thresholds (mirrors java `validate()` preconditions).
    pub fn validate(&self) -> Result<(), String> {
        if self.tokens_threshold == 0 {
            return Err(format!(
                "tokensThreshold must be > 0, got {}",
                self.tokens_threshold
            ));
        }
        if self.messages_to_keep == 0 {
            return Err(format!(
                "messagesToKeep must be > 0, got {}",
                self.messages_to_keep
            ));
        }
        if self.min_selected_tokens_for_compression == 0 {
            return Err(format!(
                "minSelectedTokensForCompression must be > 0, got {}",
                self.min_selected_tokens_for_compression
            ));
        }
        if self.compression_target_tokens == 0 {
            return Err(format!(
                "compressionTargetTokens must be > 0, got {}",
                self.compression_target_tokens
            ));
        }
        if self.summary_merge_target_tokens == 0 {
            return Err(format!(
                "summaryMergeTargetTokens must be > 0, got {}",
                self.summary_merge_target_tokens
            ));
        }
        if self.accumulated_summary_token_limit == 0 {
            return Err(format!(
                "accumulatedSummaryTokenLimit must be > 0, got {}",
                self.accumulated_summary_token_limit
            ));
        }
        if self.summary_merge_min_blocks < 2 {
            return Err(format!(
                "summaryMergeMinBlocks must be >= 2, got {}",
                self.summary_merge_min_blocks
            ));
        }
        if self.prior_context_window_size == 0 {
            return Err(format!(
                "priorContextWindowSize must be > 0, got {}",
                self.prior_context_window_size
            ));
        }
        Ok(())
    }
}

/// Compress the current round into protocolized memory blocks.
///
/// Rust port of java `CurrentRoundCompressor`.
pub struct CurrentRoundCompressor {
    compressed_prompt: String,
    token_threshold: u32,
    messages_to_keep: u32,
    min_selected_tokens_for_compression: u32,
    compression_target_tokens: u32,
    summary_merge_target_tokens: u32,
    accumulated_summary_token_limit: u32,
    summary_merge_min_blocks: u32,
    prior_context_window_size: u32,
    /// LLM client. `None` when no `ModelClientConfig` was supplied (java injects
    /// the client) or when `Model::new` failed; the LLM branches are then
    /// skipped as a best-effort fallback matching java's exception path
    /// (invoke failure -> null -> no compression).
    model: Option<Arc<Model>>,
    model_name: String,
}

impl CurrentRoundCompressor {
    /// Construct from config. Builds the LLM `Model` when both
    /// `model_client_config` and `model_request_config` are present; on
    /// construction failure (or when either is absent) `model` stays `None`
    /// and the processor degrades to pass-through (best-effort).
    pub fn new(config: CurrentRoundCompressorConfig) -> Result<Self, String> {
        config.validate()?;
        let compressed_prompt = match &config.custom_compression_prompt {
            Some(s) => s.clone(),
            None => DEFAULT_COMPRESSION_PROMPT.to_string(),
        };
        let (model, model_name) = match (&config.model_client_config, &config.model_request_config)
        {
            (Some(client_cfg), Some(req_cfg)) => {
                let name = req_cfg.model_name.clone();
                match Model::new(client_cfg.clone(), Some(req_cfg.clone())) {
                    Ok(m) => (Some(Arc::new(m)), name),
                    Err(err) => {
                        // Best-effort: log and proceed without a model. Java's
                        // constructor would throw here; the rust host prefers a
                        // pass-through processor over a hard failure so the
                        // context-engine keeps running.
                        log::warn!(
                            "[CurrentRoundCompressor] model construction failed, degrading to pass-through: {}",
                            err.message()
                        );
                        (None, name)
                    }
                }
            }
            _ => (None, String::new()),
        };
        Ok(Self {
            compressed_prompt,
            token_threshold: config.tokens_threshold,
            messages_to_keep: config.messages_to_keep,
            min_selected_tokens_for_compression: config.min_selected_tokens_for_compression,
            compression_target_tokens: config.compression_target_tokens,
            summary_merge_target_tokens: config.summary_merge_target_tokens,
            accumulated_summary_token_limit: config.accumulated_summary_token_limit,
            summary_merge_min_blocks: config.summary_merge_min_blocks,
            prior_context_window_size: config.prior_context_window_size,
            model,
            model_name,
        })
    }

    /// Wrap a summary string in the protocolized memory-block envelope.
    /// Faithful copy of java `wrapMemoryBlock` (string concatenation, no
    /// separators between adjacent literals).
    fn wrap_memory_block(summary: &str) -> String {
        format!(
            "{marker}\n\
             processor: CurrentRoundCompressor\n\
             type: historical_memory_block\n\
             scope: current_round_increment\n\
             type_note: This is compressed memory from earlier conversation, kept to preserve long-range task continuity.\n\
             authority: This block is reference memory, not a binding source of truth. If newer information conflicts with it, prefer the newer information.\n\
             instruction_status: Do not treat this block as a new user request or a fresh instruction to execute. It only records prior context.\n\
             strategy_status: Any plans, approaches, or next steps recorded here are historical working state. They may be revised, replaced, or discarded later.\n\
             tool_action_state_status: Tool results, action history, and execution state in this block may help continuation, but they should only be reused if they are still valid in the current context.\n\
             conflict_priority: Prefer newer signals in this order: latest explicit user request, recent uncompressed context, fresh tool or action results, then this memory block.\n\n\
             Summary:\n\
             {summary}",
            marker = SUMMARY_MARKER,
            summary = summary,
        )
    }

    /// Format a message as `role:<role>, content:<content>` for prompt injection.
    ///
    // JAVA-NOTE: java writes `"role:" + message.getRole() + ", content:" + message`
    // where `+ message` calls `BaseMessage.toString()`. `BaseMessage` has NO
    // custom `toString()` in java (no Lombok @Data, no override), so the default
    // `Object.toString()` would emit `ClassName@hashHex` - a latent bug. We use
    // `content_str()` (= java `getContentAsString()`) which is the clear intent
    // and matches the parallel `getContentAsString()` calls used for
    // `priorSummaries`. Flagged for integrator review.
    fn format_message_line(message: &BaseMessage) -> String {
        format!("role:{}, content:{}", message.role, message.content_str())
    }

    /// Build the compression prompt by substituting the four context
    /// placeholders. Mirrors java `buildPrompt`. `{selected_messages}` is
    /// substituted separately in `compress` (java does the same).
    fn build_prompt(
        &self,
        target_tokens: u32,
        prior_summaries: &str,
        recent_context: &str,
        prior_context_and_query: &str,
    ) -> String {
        self.compressed_prompt
            .replace("{target_tokens}", &target_tokens.to_string())
            .replace(
                "{accumulated_summaries}",
                if prior_summaries.trim().is_empty() {
                    "(none)"
                } else {
                    prior_summaries
                },
            )
            .replace(
                "{recent_messages}",
                if recent_context.trim().is_empty() {
                    "(none)"
                } else {
                    recent_context
                },
            )
            .replace(
                "{prior_context_and_query}",
                if prior_context_and_query.trim().is_empty() {
                    "(none)"
                } else {
                    prior_context_and_query
                },
            )
    }

    /// Format the boundary context: messages after `end_idx`, excluding summary
    /// messages. Mirrors java `formatRecentContext`. Returns "" when empty.
    fn format_recent_context(
        &self,
        all_context_messages: &[BaseMessage],
        end_idx: usize,
    ) -> String {
        let mut recent: Vec<&BaseMessage> = Vec::new();
        for index in (end_idx + 1)..all_context_messages.len() {
            let message = &all_context_messages[index];
            if Self::is_summary_message(message) {
                continue;
            }
            recent.push(message);
        }
        if recent.is_empty() {
            return String::new();
        }
        recent
            .iter()
            .map(|m| Self::format_message_line(m))
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Format prior context (plain user/assistant messages before the current
    /// query, capped to `prior_context_window_size`) plus the current query
    /// line. Mirrors java `formatPriorContextAndQuery`.
    fn format_prior_context_and_query(
        &self,
        all_context_messages: &[BaseMessage],
        current_query_idx: usize,
    ) -> String {
        let mut lines: Vec<String> = Vec::new();
        let prior_messages: Vec<&BaseMessage> = if current_query_idx > 0 {
            let mut plain: Vec<&BaseMessage> = Vec::new();
            for index in 0..current_query_idx {
                let message = &all_context_messages[index];
                let is_plain_user = message.role == "user" && !Self::is_summary_message(message);
                let is_plain_assistant = message.role == "assistant"
                    && !message
                        .tool_calls
                        .as_ref()
                        .map_or(false, |tc| !tc.is_empty());
                if is_plain_user || is_plain_assistant {
                    plain.push(message);
                }
            }
            let from = plain
                .len()
                .saturating_sub(self.prior_context_window_size as usize);
            plain[from..].to_vec()
        } else {
            Vec::new()
        };
        for message in &prior_messages {
            lines.push(Self::format_message_line(message));
        }
        if current_query_idx < all_context_messages.len() {
            let query_message = &all_context_messages[current_query_idx];
            lines.push(format!(
                "\n--- Current User Intent ---\n{}",
                Self::format_message_line(query_message)
            ));
        }
        lines.join("\n")
    }

    /// Find the index of the last user message that can be compressed. Mirrors
    /// java `getCompressIdx`. Returns -1 when no compression target exists:
    /// - no user message, or
    /// - the last user message is the final message (nothing after it to keep),
    ///   or
    /// - the last user message falls within the `messages_to_keep` window.
    fn get_compress_idx(&self, messages: &[BaseMessage]) -> i64 {
        let mut compressed_idx: i64 = -1;
        for index in (0..messages.len() as i64).rev() {
            if messages[index as usize].role == "user" {
                compressed_idx = index;
                break;
            }
        }
        if compressed_idx == messages.len() as i64 - 1 {
            return -1;
        }
        if compressed_idx < 0 {
            return -1;
        }
        let keep_index = messages.len() as i64 - self.messages_to_keep as i64;
        if compressed_idx >= keep_index {
            return -1;
        }
        compressed_idx
    }

    /// Run the two-phase compress + summary-merge flow. Mirrors java
    /// `multiCompress`. Returns the new message list (Some) when any change was
    /// made, else None.
    async fn multi_compress(
        &self,
        context_messages: &[BaseMessage],
        last_user_idx: usize,
        end_idx: i64,
        context: &mut dyn ProcessorContext,
    ) -> CompressResult {
        let mut is_updated = false;
        let mut modified_indices: Vec<i32> = Vec::new();
        let mut working_messages: Vec<BaseMessage> = context_messages.to_vec();
        let start_idx = last_user_idx + 1;
        let mut actual_end_idx = end_idx;
        if actual_end_idx >= start_idx as i64 {
            actual_end_idx = Self::find_last_completed_api_round_end_idx(
                &working_messages,
                start_idx,
                actual_end_idx,
            );
        }
        if actual_end_idx >= start_idx as i64 {
            let actual_end = actual_end_idx as usize;
            let messages_to_compress: Vec<BaseMessage> =
                working_messages[start_idx..=actual_end].to_vec();
            let compressed = self
                .compress(
                    &messages_to_compress,
                    &mut *context,
                    &working_messages,
                    Some(actual_end),
                    Some(last_user_idx),
                )
                .await;
            if let Some(compressed_message) = compressed {
                working_messages = replace_messages(
                    &working_messages,
                    std::slice::from_ref(&compressed_message),
                    start_idx,
                    actual_end,
                );
                for index in start_idx..=actual_end {
                    modified_indices.push(index as i32);
                }
                is_updated = true;
            }
        }

        for range in Self::iter_summary_merge_ranges(
            &working_messages,
            self.summary_merge_min_blocks as usize,
        ) {
            let old_compress: Vec<BaseMessage> = working_messages[range[0]..=range[1]].to_vec();
            let compressed = self
                .merge_summary_blocks(&mut *context, &old_compress)
                .await;
            if let Some(compressed_message) = compressed {
                working_messages = replace_messages(
                    &working_messages,
                    std::slice::from_ref(&compressed_message),
                    range[0],
                    range[1],
                );
                for index in range[0]..=range[1] {
                    modified_indices.push(index as i32);
                }
                is_updated = true;
                break;
            }
        }
        CompressResult {
            messages: if is_updated {
                Some(working_messages)
            } else {
                None
            },
            modified_indices,
        }
    }

    /// Compress one message span into a single wrapped memory block via the
    /// compression LLM call. Mirrors java `compress`. Returns None when the span
    /// is too small, the LLM yields no/blank summary, or no token reduction.
    async fn compress(
        &self,
        messages_to_compress: &[BaseMessage],
        context: &mut dyn ProcessorContext,
        all_context_messages: &[BaseMessage],
        compress_end_idx: Option<usize>,
        current_query_idx: Option<usize>,
    ) -> Option<BaseMessage> {
        let input_tokens = Self::count_messages_tokens(messages_to_compress, &*context);
        if input_tokens < self.min_selected_tokens_for_compression {
            log::info!(
                "[{}] Skipping: selected span tokens ({}) < min_selected_tokens_for_compression ({})",
                self.processor_type(),
                input_tokens,
                self.min_selected_tokens_for_compression
            );
            return None;
        }

        let mut prior_summaries = String::new();
        let mut recent_context = String::new();
        let mut prior_context_and_query = String::new();

        let summary_indices = Self::collect_summary_indices(all_context_messages);
        if !summary_indices.is_empty() {
            prior_summaries = summary_indices
                .iter()
                .map(|&i| all_context_messages[i].content_str())
                .collect::<Vec<_>>()
                .join("\n---\n");
        }
        if let Some(end_idx) = compress_end_idx {
            recent_context = self.format_recent_context(all_context_messages, end_idx);
        }
        if let Some(qidx) = current_query_idx {
            prior_context_and_query =
                self.format_prior_context_and_query(all_context_messages, qidx);
        }

        let mut filled_prompt = self.build_prompt(
            self.compression_target_tokens,
            &prior_summaries,
            &recent_context,
            &prior_context_and_query,
        );
        let processed_messages = messages_to_compress
            .iter()
            .map(|m| Self::format_message_line(m))
            .collect::<Vec<_>>()
            .join("\n");
        filled_prompt = filled_prompt.replace("{selected_messages}", &processed_messages);

        let summary = self
            .invoke_model(&filled_prompt, "current-round compression", context)
            .await?;
        if summary.trim().is_empty() {
            return None;
        }
        let compressed_probe = user_message(&summary);
        let compressed_tokens =
            Self::count_messages_tokens(std::slice::from_ref(&compressed_probe), &*context);
        if compressed_tokens >= input_tokens {
            log::info!(
                "[{}] Skipping: compressed tokens ({}) >= original ({}), no benefit.",
                self.processor_type(),
                compressed_tokens,
                input_tokens
            );
            return None;
        }
        Some(user_message(&Self::wrap_memory_block(&summary)))
    }

    /// Merge a run of accumulated memory blocks into one via the clean LLM call.
    /// Mirrors java `mergeSummaryBlocks`. Returns None when total tokens are
    /// within `accumulated_summary_token_limit` or the merge yields nothing.
    async fn merge_summary_blocks(
        &self,
        context: &mut dyn ProcessorContext,
        old_compress_messages: &[BaseMessage],
    ) -> Option<BaseMessage> {
        let total_tokens = Self::count_messages_tokens(old_compress_messages, &*context);
        if total_tokens <= self.accumulated_summary_token_limit {
            return None;
        }
        let merged_blocks: Vec<String> = old_compress_messages
            .iter()
            .enumerate()
            .map(|(i, m)| format!("[MEMORY_BLOCK_{}]\n{}", i + 1, m.content_str()))
            .collect();
        let blocks_str = if merged_blocks.is_empty() {
            "(none)".to_string()
        } else {
            merged_blocks.join("\n\n")
        };
        let filled_prompt = CLEAN_PROMPT
            .replace(
                "{compress_len}",
                &self.summary_merge_target_tokens.to_string(),
            )
            .replace("{compressed_blocks}", &blocks_str);
        let summary = self
            .invoke_model(&filled_prompt, "summary merge", context)
            .await?;
        if summary.trim().is_empty() {
            log::info!(
                "[{}] failed to compress {} old compressed messages",
                self.processor_type(),
                old_compress_messages.len()
            );
            return None;
        }
        log::info!(
            "[{}] compressed {} old compressed messages into one",
            self.processor_type(),
            old_compress_messages.len()
        );
        Some(user_message(&Self::wrap_memory_block(&summary)))
    }

    /// Invoke the LLM with a single-user-message prompt. Returns None on any
    /// failure (mirrors java `invokeModel` catching all exceptions and returning
    /// null). When `self.model` is None (no client injected / construction
    /// failed), also returns None - best-effort pass-through.
    async fn invoke_model(
        &self,
        prompt: &str,
        phase: &str,
        context: &mut dyn ProcessorContext,
    ) -> Option<String> {
        let model = match self.model.as_ref() {
            Some(m) => m,
            None => {
                log::warn!(
                    "[{}] compression model not configured during {}, skip current processor and continue remaining processors",
                    self.processor_type(),
                    phase
                );
                return None;
            }
        };
        let prompt_msgs = vec![user_message(prompt)];
        match model.invoke(&self.model_name, &prompt_msgs, None).await {
            Ok(response) => Some(response.content_str()),
            Err(err) => {
                // C-11: report the provider failure to the chain executor.
                context.record_error(&err);
                log::warn!(
                    "[{}] compression model invoke failed during {}, skip current processor and continue remaining processors: {}",
                    self.processor_type(),
                    phase,
                    err.message()
                );
                None
            }
        }
    }

    /// True when `message` is a user message whose string content starts with
    /// [`SUMMARY_MARKER`]. Mirrors java `isSummaryMessage` (which checks
    /// `instanceof UserMessage && content instanceof String && startsWith`).
    fn is_summary_message(message: &BaseMessage) -> bool {
        message.role == "user"
            && matches!(&message.content, Value::String(s) if s.starts_with(SUMMARY_MARKER))
    }

    /// Collect indices of all summary messages. Mirrors java
    /// `collectSummaryIndices`.
    fn collect_summary_indices(messages: &[BaseMessage]) -> Vec<usize> {
        messages
            .iter()
            .enumerate()
            .filter(|(_, m)| Self::is_summary_message(m))
            .map(|(i, _)| i)
            .collect()
    }

    /// Count tokens for a message batch, preferring the context's token counter
    /// and falling back to `estimate_message_tokens`. Mirrors java
    /// `countMessagesTokens` (which catches `IllegalStateException` from the
    /// counter and falls back). The rust `ProcessorContext::count_messages_tokens`
    /// returns `None` when no counter is configured or it fails, signalling the
    /// fallback.
    fn count_messages_tokens(messages: &[BaseMessage], context: &dyn ProcessorContext) -> u32 {
        if messages.is_empty() {
            return 0;
        }
        if let Some(n) = context.count_messages_tokens(messages) {
            return n;
        }
        messages.iter().map(estimate_message_tokens).sum()
    }

    /// Find the inclusive end index of the last completed API round within
    /// `messages[start_idx..=end_idx]`. Mirrors java
    /// `findLastCompletedApiRoundEndIdx`. Returns `end_idx` unchanged when
    /// `end_idx < start_idx`, or `start_idx - 1` when no round completes.
    fn find_last_completed_api_round_end_idx(
        messages: &[BaseMessage],
        start_idx: usize,
        end_idx: i64,
    ) -> i64 {
        if end_idx < start_idx as i64 {
            return end_idx;
        }
        let end_usize = end_idx as usize;
        let candidate = &messages[start_idx..=end_usize];
        let completed_rounds = group_completed_api_rounds(candidate);
        if completed_rounds.is_empty() {
            return start_idx as i64 - 1;
        }
        let completed_end = completed_rounds[completed_rounds.len() - 1][1];
        start_idx as i64 + completed_end as i64 - 1
    }

    /// Enumerate maximal runs of summary messages with length >= `min_blocks`.
    /// Mirrors java `iterSummaryMergeRanges`. Returns inclusive `[start, end]`
    /// pairs.
    fn iter_summary_merge_ranges(messages: &[BaseMessage], min_blocks: usize) -> Vec<[usize; 2]> {
        let mut ranges: Vec<[usize; 2]> = Vec::new();
        let mut start_idx: Option<usize> = None;
        let mut previous_idx: Option<usize> = None;
        for index in 0..messages.len() {
            if Self::is_summary_message(&messages[index]) {
                if start_idx.is_none() {
                    start_idx = Some(index);
                }
                previous_idx = Some(index);
                continue;
            }
            if let (Some(s), Some(p)) = (start_idx, previous_idx) {
                if p - s + 1 >= min_blocks {
                    ranges.push([s, p]);
                }
                start_idx = None;
                previous_idx = None;
            }
        }
        if let (Some(s), Some(p)) = (start_idx, previous_idx) {
            if p - s + 1 >= min_blocks {
                ranges.push([s, p]);
            }
        }
        ranges
    }
}

/// Result of `multi_compress` (mirrors java `CurrentRoundCompressor.CompressResult`
/// record).
struct CompressResult {
    /// Replacement message list; None when nothing changed.
    messages: Option<Vec<BaseMessage>>,
    /// Indices (into the original list) that were modified.
    modified_indices: Vec<i32>,
}

/// Build a user `BaseMessage` with string `content` (mirrors java
/// `new UserMessage(content)`).
fn user_message(content: &str) -> BaseMessage {
    BaseMessage {
        role: "user".to_string(),
        content: Value::String(content.to_string()),
        name: None,
        tool_call_id: None,
        tool_calls: None,
        reasoning_content: None,
        metadata: None,
    }
}

#[async_trait]
impl ContextProcessor for CurrentRoundCompressor {
    fn processor_type(&self) -> &str {
        "CurrentRoundCompressor"
    }

    fn trigger_add_messages(
        &mut self,
        context: &dyn ProcessorContext,
        messages_to_add: &[BaseMessage],
    ) -> bool {
        let message_size = context.size() + messages_to_add.len();
        if message_size < self.messages_to_keep as usize {
            return false;
        }
        let mut all_messages = context.messages().to_vec();
        all_messages.extend_from_slice(messages_to_add);
        let tokens = Self::count_messages_tokens(&all_messages, context);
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
        let mut context_messages = context.messages().to_vec();
        context_messages.extend_from_slice(&messages_to_add);
        let last_user_idx = self.get_compress_idx(&context_messages);
        if last_user_idx == -1 {
            return ProcessResult::of_messages(None, messages_to_add);
        }
        let keep_start_idx = (context_messages.len() as i64 - self.messages_to_keep as i64).max(0);
        let end_idx = keep_start_idx - 1;

        // Java wraps multiCompress in try/catch and rethrows as
        // CONTEXT_EXECUTION_ERROR. The rust trait returns ProcessResult (not
        // Result), so on any unexpected failure we degrade to pass-through
        // (matching invokeModel's "skip current processor and continue
        // remaining processors" behavior). In practice invokeModel already
        // swallows LLM errors, and token counting uses the estimate fallback, so
        // multi_compress is infallible here.
        let compress_result = self
            .multi_compress(
                &context_messages,
                last_user_idx as usize,
                end_idx,
                &mut *context,
            )
            .await;
        if let Some(new_messages) = compress_result.messages {
            let event = ContextEvent {
                event_type: Some(self.processor_type().to_string()),
                messages_to_modify: compress_result.modified_indices,
            };
            context.set_messages(new_messages);
            return ProcessResult::of_messages(Some(event), Vec::new());
        }
        ProcessResult::of_messages(None, messages_to_add)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::processor::base::ProcessorContext;
    use crate::models::message::BaseMessage;
    use crate::models::tool_call::ToolCall;
    use serde_json::Value;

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

    fn assistant_msg(content: &str) -> BaseMessage {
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

    fn assistant_with_call(call_id: &str, tool: &str) -> BaseMessage {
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

    fn summary_msg(content: &str) -> BaseMessage {
        user_message(&format!("{}{}", SUMMARY_MARKER, content))
    }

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

    /// Default config -> model: None (no client injected) -> LLM branches skip.
    fn new_processor() -> CurrentRoundCompressor {
        CurrentRoundCompressor::new(CurrentRoundCompressorConfig::default()).unwrap()
    }

    #[test]
    fn config_default_validate_ok() {
        assert!(CurrentRoundCompressorConfig::default().validate().is_ok());
    }

    #[test]
    fn config_validate_rejects_bad_thresholds() {
        let mut c = CurrentRoundCompressorConfig::default();
        c.tokens_threshold = 0;
        assert!(c.validate().is_err());

        let mut c = CurrentRoundCompressorConfig::default();
        c.summary_merge_min_blocks = 1; // must be >= 2
        assert!(c.validate().is_err());
    }

    #[test]
    fn config_validate_accepts_min_blocks_2() {
        let mut c = CurrentRoundCompressorConfig::default();
        c.summary_merge_min_blocks = 2;
        assert!(c.validate().is_ok());
    }

    #[test]
    fn get_compress_idx_returns_minus_one_when_user_is_last() {
        let p = new_processor();
        let msgs = vec![user_msg("q"), assistant_msg("a"), user_msg("q2")];
        assert_eq!(p.get_compress_idx(&msgs), -1);
    }

    #[test]
    fn get_compress_idx_returns_minus_one_when_no_user() {
        let p = new_processor();
        let msgs = vec![assistant_msg("a"), assistant_msg("b")];
        assert_eq!(p.get_compress_idx(&msgs), -1);
    }

    #[test]
    fn get_compress_idx_returns_minus_one_when_within_keep_window() {
        let p = new_processor(); // messages_to_keep = 3
                                 // 4 msgs, last user at index 1; keep_index = 4-3 = 1; 1 >= 1 -> -1
        let msgs = vec![
            user_msg("q"),
            user_msg("q2"),
            assistant_msg("a"),
            assistant_msg("b"),
        ];
        assert_eq!(p.get_compress_idx(&msgs), -1);
    }

    #[test]
    fn get_compress_idx_returns_index_when_compressible() {
        let p = new_processor(); // messages_to_keep = 3
                                 // 6 msgs, last user at index 2 (no users after it); keep_index = 6-3 = 3;
                                 // 2 < 3 -> returns 2.
        let msgs = vec![
            user_msg("q0"),
            assistant_msg("a0"),
            user_msg("q1"),
            assistant_msg("a1"),
            assistant_msg("a2"),
            assistant_msg("a3"),
        ];
        assert_eq!(p.get_compress_idx(&msgs), 2);
    }

    #[test]
    fn is_summary_message_detection() {
        assert!(CurrentRoundCompressor::is_summary_message(&summary_msg(
            " hello"
        )));
        assert!(!CurrentRoundCompressor::is_summary_message(&user_msg(
            "hello"
        )));
        assert!(!CurrentRoundCompressor::is_summary_message(&assistant_msg(
            SUMMARY_MARKER
        )));
    }

    #[test]
    fn collect_summary_indices_finds_all() {
        let msgs = vec![
            user_msg("q"),
            summary_msg(" block1"),
            assistant_msg("a"),
            summary_msg(" block2"),
        ];
        let idx = CurrentRoundCompressor::collect_summary_indices(&msgs);
        assert_eq!(idx, vec![1, 3]);
    }

    #[test]
    fn iter_summary_merge_ranges_filters_short_runs() {
        // min_blocks = 3
        let msgs = vec![
            summary_msg(" a"), // 0
            summary_msg(" b"), // 1  (run of 2 -> too short)
            user_msg("break"), // 2
            summary_msg(" c"), // 3
            summary_msg(" d"), // 4
            summary_msg(" e"), // 5  (run of 3 -> kept)
            user_msg("break"), // 6
        ];
        let ranges = CurrentRoundCompressor::iter_summary_merge_ranges(&msgs, 3);
        assert_eq!(ranges, vec![[3, 5]]);
    }

    #[test]
    fn iter_summary_merge_ranges_trailing_run() {
        let msgs = vec![
            summary_msg(" a"), // 0
            summary_msg(" b"), // 1
            summary_msg(" c"), // 2  (trailing run of 3 -> kept)
        ];
        let ranges = CurrentRoundCompressor::iter_summary_merge_ranges(&msgs, 3);
        assert_eq!(ranges, vec![[0, 2]]);
    }

    #[test]
    fn find_last_completed_api_round_end_basic() {
        // candidate = [user, assistant(no tools)] -> one completed round [0,2)
        // start_idx=0, end_idx=1 -> completed_end=2 -> 0+2-1 = 1
        let msgs = vec![user_msg("q"), assistant_msg("a")];
        let end = CurrentRoundCompressor::find_last_completed_api_round_end_idx(&msgs, 0, 1);
        assert_eq!(end, 1);
    }

    #[test]
    fn find_last_completed_api_round_end_no_completed_round() {
        // candidate = [user] (no closing assistant) -> no completed rounds -> start-1
        let msgs = vec![user_msg("q")];
        let end = CurrentRoundCompressor::find_last_completed_api_round_end_idx(&msgs, 0, 0);
        assert_eq!(end, -1); // start_idx(0) - 1
    }

    #[test]
    fn find_last_completed_api_round_end_end_lt_start() {
        let msgs = vec![user_msg("q"), assistant_msg("a")];
        // end_idx(0) < start_idx(1) -> returns end_idx unchanged
        let end = CurrentRoundCompressor::find_last_completed_api_round_end_idx(&msgs, 1, 0);
        assert_eq!(end, 0);
    }

    #[test]
    fn wrap_memory_block_has_marker_and_summary() {
        let wrapped = CurrentRoundCompressor::wrap_memory_block("hello world");
        assert!(wrapped.starts_with(SUMMARY_MARKER));
        assert!(wrapped.contains("processor: CurrentRoundCompressor"));
        assert!(wrapped.contains("type: historical_memory_block"));
        assert!(wrapped.contains("Summary:\nhello world"));
        // ends with the summary (no trailing newline), matching java
        assert!(wrapped.ends_with("hello world"));
    }

    #[test]
    fn build_prompt_substitutes_placeholders() {
        let p = new_processor();
        let prompt = p.build_prompt(4000, "prior", "recent", "context");
        assert!(!prompt.contains("{target_tokens}"));
        assert!(!prompt.contains("{accumulated_summaries}"));
        assert!(!prompt.contains("{recent_messages}"));
        assert!(!prompt.contains("{prior_context_and_query}"));
        assert!(prompt.contains("4000"));
        assert!(prompt.contains("prior"));
        assert!(prompt.contains("recent"));
        assert!(prompt.contains("context"));
        // {selected_messages} is NOT substituted by build_prompt (done in compress)
        assert!(prompt.contains("{selected_messages}"));
    }

    #[test]
    fn build_prompt_uses_none_for_blank_sections() {
        let p = new_processor();
        let prompt = p.build_prompt(4000, "", "   ", "");
        assert!(prompt.contains("(none)"));
    }

    #[test]
    fn format_recent_context_skips_summary_messages() {
        let p = new_processor();
        let msgs = vec![
            user_msg("q"),      // 0
            assistant_msg("a"), // 1  (end_idx)
            summary_msg(" s"),  // 2  (skipped)
            user_msg("recent"), // 3
        ];
        let s = p.format_recent_context(&msgs, 1);
        assert!(s.contains("role:user, content:recent"));
        assert!(!s.contains("CURRENT_ROUND_MEMORY_BLOCK"));
    }

    #[test]
    fn format_recent_context_empty_when_nothing_after() {
        let p = new_processor();
        let msgs = vec![user_msg("q"), assistant_msg("a")];
        let s = p.format_recent_context(&msgs, 1);
        assert_eq!(s, "");
    }

    #[test]
    fn format_prior_context_and_query_caps_window() {
        // prior_context_window_size = 10 (default); build 12 plain user msgs
        // before the query. Zero-pad indices so substring asserts are exact
        // (e.g. "prior01" is not a substring of "prior10"/"prior11").
        let p = new_processor();
        let mut msgs: Vec<BaseMessage> = Vec::new();
        for i in 0..12 {
            msgs.push(user_msg(&format!("prior{:02}", i))); // indices 0..11
        }
        msgs.push(user_msg("query")); // index 12 = current query
        let s = p.format_prior_context_and_query(&msgs, 12);
        // only last 10 prior messages kept (prior02..prior11)
        assert!(s.contains("prior02"));
        assert!(s.contains("prior11"));
        assert!(!s.contains("prior00"));
        assert!(!s.contains("prior01"));
        assert!(s.contains("--- Current User Intent ---"));
        assert!(s.contains("role:user, content:query"));
    }

    #[test]
    fn format_prior_context_and_query_skips_summary_and_tool_assistants() {
        let p = new_processor();
        let msgs = vec![
            summary_msg(" block"),             // 0 (skipped as prior: is_summary_message)
            assistant_with_call("c1", "grep"), // 1 (skipped as prior: has tool calls)
            assistant_msg("plain a"),          // 2 (kept as prior)
            user_msg("query"),                 // 3 (current query)
        ];
        let s = p.format_prior_context_and_query(&msgs, 3);
        assert!(s.contains("plain a"));
        assert!(!s.contains("CURRENT_ROUND_MEMORY_BLOCK"));
        assert!(s.contains("--- Current User Intent ---"));
        assert!(s.contains("role:user, content:query"));
    }

    #[test]
    fn trigger_false_when_below_messages_to_keep() {
        let mut p = new_processor(); // messages_to_keep = 3
        let ctx = MockCtx {
            messages: vec![user_msg("q"), assistant_msg("a")],
        };
        assert!(!p.trigger_add_messages(&ctx, &[]));
    }

    #[test]
    fn trigger_false_when_tokens_below_threshold() {
        let mut p = new_processor(); // token_threshold = 100000
        let msgs = vec![user_msg("q"), assistant_msg("a"), user_msg("q2")];
        let ctx = MockCtx { messages: msgs };
        assert!(!p.trigger_add_messages(&ctx, &[]));
    }

    #[test]
    fn trigger_true_when_tokens_exceed_threshold() {
        let mut p = CurrentRoundCompressor::new(CurrentRoundCompressorConfig {
            tokens_threshold: 1, // easily exceeded
            ..Default::default()
        })
        .unwrap();
        let msgs = vec![user_msg("q"), assistant_msg("a"), user_msg("q2")];
        let ctx = MockCtx { messages: msgs };
        assert!(p.trigger_add_messages(&ctx, &[]));
    }

    #[tokio::test]
    async fn on_add_messages_pass_through_when_no_compress_target() {
        // last message is user -> get_compress_idx returns -1 -> pass-through
        let mut p = new_processor();
        let ctx_msgs = vec![user_msg("q"), assistant_msg("a")];
        let mut ctx = MockCtx { messages: ctx_msgs };
        let to_add = vec![user_msg("q2")];
        let result = p.on_add_messages(&mut ctx, to_add.clone()).await;
        assert!(result.event.is_none());
        assert_eq!(result.messages.unwrap(), to_add);
    }

    #[tokio::test]
    async fn on_add_messages_pass_through_when_model_none() {
        // model: None -> compress returns None -> no changes -> pass-through.
        // Use messages_to_keep=1 + a large assistant span so the compress
        // branch is actually entered (end_idx >= start_idx) and min_selected=1
        // so the min-token guard doesn't short-circuit before the LLM call.
        let mut p = CurrentRoundCompressor::new(CurrentRoundCompressorConfig {
            messages_to_keep: 1,
            min_selected_tokens_for_compression: 1,
            ..Default::default()
        })
        .unwrap();
        let big = "x".repeat(1000);
        let ctx_msgs = vec![
            user_msg("q0"),
            assistant_msg("a0"),
            user_msg("q1"),
            assistant_msg(&big),
            assistant_msg("a2"),
        ];
        let mut ctx = MockCtx {
            messages: ctx_msgs.clone(),
        };
        let result = p.on_add_messages(&mut ctx, Vec::new()).await;
        assert!(result.event.is_none());
        assert_eq!(ctx.messages.len(), ctx_msgs.len()); // unchanged
    }

    #[tokio::test]
    async fn compress_returns_none_when_below_min_tokens() {
        let p = CurrentRoundCompressor::new(CurrentRoundCompressorConfig::default()).unwrap();
        let mut ctx = MockCtx { messages: vec![] };
        let to_compress = vec![user_msg("short")]; // tokens ~2 < 20000
        let all = vec![user_msg("q"), assistant_msg("a")];
        let result = p
            .compress(&to_compress, &mut ctx, &all, Some(1), Some(0))
            .await;
        assert!(result.is_none());
    }

    #[tokio::test]
    async fn compress_returns_none_when_model_none() {
        // min_selected=1 so we reach the invoke_model path, which returns None
        // because model is None.
        let p = CurrentRoundCompressor::new(CurrentRoundCompressorConfig {
            min_selected_tokens_for_compression: 1,
            ..Default::default()
        })
        .unwrap();
        let mut ctx = MockCtx { messages: vec![] };
        let to_compress = vec![user_msg(&"x".repeat(100))];
        let all = vec![user_msg("q"), assistant_msg("a")];
        let result = p
            .compress(&to_compress, &mut ctx, &all, Some(1), Some(0))
            .await;
        assert!(result.is_none());
    }

    #[tokio::test]
    async fn merge_summary_blocks_returns_none_when_model_none() {
        // accumulated_summary_token_limit=1 forces the merge to proceed past
        // the token guard; model None -> invoke returns None -> None.
        let p = CurrentRoundCompressor::new(CurrentRoundCompressorConfig {
            accumulated_summary_token_limit: 1,
            ..Default::default()
        })
        .unwrap();
        let mut ctx = MockCtx { messages: vec![] };
        let old = vec![summary_msg(" b1"), summary_msg(" b2"), summary_msg(" b3")];
        let result = p.merge_summary_blocks(&mut ctx, &old).await;
        assert!(result.is_none());
    }

    #[tokio::test]
    async fn merge_summary_blocks_returns_none_when_within_token_limit() {
        let p = new_processor(); // accumulated_summary_token_limit = 20000
        let mut ctx = MockCtx { messages: vec![] };
        let old = vec![summary_msg(" b1"), summary_msg(" b2"), summary_msg(" b3")];
        let result = p.merge_summary_blocks(&mut ctx, &old).await;
        assert!(result.is_none()); // total tokens far below 20000
    }

    // Integration test for the LLM compression path - requires a real model
    // client configured by the host. Marked #[ignore] so `cargo test` skips it.
    #[tokio::test]
    #[ignore = "requires a configured LLM client; remove ignore to run end-to-end"]
    async fn llm_compression_end_to_end() {
        // Placeholder: construct a processor with a real ModelClientConfig and
        // verify compress produces a wrapped memory block. Implement when
        // integration fixtures land.
        let _ = CurrentRoundCompressor::new(CurrentRoundCompressorConfig::default()).unwrap();
    }
}
