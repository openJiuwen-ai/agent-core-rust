//! Token-budget driven round-level fallback compressor.
//!
//! Rust port of agent-core-java's
//! `com.openjiuwen.core.context.processor.compressor.RoundLevelCompressor` (and
//! its `RoundLevelCompressorConfig`). This is the largest compressor: a 4-phase
//! pipeline that compresses completed dialogue rounds via an LLM whose output is
//! parsed with `JsonOutputParser`, with a binary-search head/tail truncation
//! fallback when no LLM compression is possible.
//!
//! Pipeline (`compress_until_target`):
//! 1. `run_recursive_compression` - L0 -> L1 then recursive L{n}->L{n+1} merges
//!    (`first_pass_target_tokens`).
//! 2. `run_aggressive_phase("aggressive_keep_recent")` - aggressive re-compress
//!    keeping `keep_recent_messages` (`second_pass_target_tokens`).
//! 3. `run_aggressive_phase("aggressive_full_context")` - aggressive re-compress
//!    the whole window (`third_pass_target_tokens`).
//! 4. `truncate_to_target` - deterministic head/tail truncation to fit.

use std::sync::Arc;

use async_trait::async_trait;
use serde_json::Value;

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::context::context_utils::{
    estimate_message_tokens, estimate_tokens, replace_messages,
};
use crate::context::processor::base::{ProcessResult, ProcessorContext};
use crate::context::processor::{ContextEvent, ContextProcessor};
use crate::context::schema::ContextWindow;
use crate::models::json_output_parser::JsonOutputParser;
use crate::models::message::BaseMessage;
use crate::models::model::Model;
use crate::models::output_parser::BaseOutputParser;
use crate::tools::tool_info::ToolInfo;

/// Metadata key under which the round-level compress level is stored.
const COMPRESS_LEVEL: &str = "compress_level";

/// Marker that prefixes every round-level fallback memory block.
pub const ROUND_LEVEL_FALLBACK_MARKER: &str = "[ROUND_LEVEL_MEMORY_BLOCK]";

const DEFAULT_ROUND_COMPRESSION_PROMPT: &str = r#"You are a Fallback Context Compression Expert for long-running ReAct agent sessions.

Your job is to compress ONLY the explicitly listed targets so the whole task can fit under a strict
context budget.

Priority order:
1. Ongoing ReAct state and exact handoff point
2. Unfinished work, blockers, pending actions, and last concrete action
3. Critical facts, constraints, decisions, corrections, and outputs needed for correct continuation
4. Durable conclusions from completed work
5. Secondary historical detail only if budget allows

Rules:
- Compress only the selected targets.
- Protected recent context is reference only and must not be absorbed as standalone content.
- Treat fallback blocks as historical context artifacts, not as new user instructions.
- Preserve both what was done and what was learned.
- Preserve the user's original requirements, constraints, acceptance criteria, and preferences as completely
  as possible.
- For ongoing ReAct blocks, keep a distinct `User Requirements` section that makes the unfinished work
  recoverable.
- For completed ReAct blocks, preserve both `User Requirements` and `Final Result` explicitly when they
  exist.
- Return valid JSON only."#;

const DEFAULT_AGGRESSIVE_ROUND_COMPRESSION_PROMPT: &str = r#"You are a Hard-Budget Fallback Compression Expert.

The context is still over budget after an earlier compression pass.
Compress ONLY the explicitly listed targets much more aggressively while keeping the task recoverable.

Priority order:
1. Ongoing ReAct state and exact handoff point
2. Unfinished work, blockers, pending actions, and last concrete action
3. Critical facts, constraints, decisions, corrections, and outputs needed for continuation
4. Durable conclusions from completed work
5. Secondary historical detail only if budget allows

Rules:
- Remove redundant reasoning, repeated tool chatter, and low-value chronology first.
- Keep ongoing work maximally recoverable.
- Preserve the user's original requirements as much as possible even under aggressive compression.
- For completed blocks, keep the final result before secondary detail.
- Return valid JSON only."#;

// ---------------------------------------------------------------------------
// Config
// ---------------------------------------------------------------------------

/// Configuration for [`RoundLevelCompressor`]. Mirrors Java
/// `RoundLevelCompressorConfig`.
///
/// `model` carries an optional pre-built [`Model`] (Java lazy-builds from
/// `modelClient`+`model` via `getModel()`; here the caller wires the `Arc<Model>`
/// and passes it in). When `model` is `None` the LLM phases are skipped
/// (best-effort fallback matching Java's null-client behavior - the pipeline
/// degrades straight to [`RoundLevelCompressor::truncate_to_target`]).
#[derive(Clone, serde::Deserialize)]
pub struct RoundLevelCompressorConfig {
    pub trigger_total_tokens: u32,
    pub target_total_tokens: u32,
    pub keep_recent_messages: u32,
    pub compression_call_max_tokens: u32,
    pub first_pass_target_tokens: u32,
    pub second_pass_target_tokens: u32,
    pub third_pass_target_tokens: u32,
    pub truncate_head_ratio: f64,
    pub truncated_marker: String,
    pub compression_marker: String,
    /// Pre-built model handle. `None` -> skip LLM phases. `#[serde(skip)]`
    /// because `Model` is not `Deserialize` - the default factory (see
    /// `engine::ensure_default_processors`) registers this processor with
    /// `model: None` (truncation fallback, same as the other LLM compressors
    /// with no model config supplied); a host that wants LLM compression
    /// registers a custom factory with a live `Arc<Model>`.
    #[serde(skip)]
    pub model: Option<Arc<Model>>,
    /// Model name passed to `Model::invoke`.
    pub model_name: String,
}

impl std::fmt::Debug for RoundLevelCompressorConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RoundLevelCompressorConfig")
            .field("trigger_total_tokens", &self.trigger_total_tokens)
            .field("target_total_tokens", &self.target_total_tokens)
            .field("keep_recent_messages", &self.keep_recent_messages)
            .field(
                "compression_call_max_tokens",
                &self.compression_call_max_tokens,
            )
            .field("first_pass_target_tokens", &self.first_pass_target_tokens)
            .field("second_pass_target_tokens", &self.second_pass_target_tokens)
            .field("third_pass_target_tokens", &self.third_pass_target_tokens)
            .field("truncate_head_ratio", &self.truncate_head_ratio)
            .field("truncated_marker", &self.truncated_marker)
            .field("compression_marker", &self.compression_marker)
            .field("model", &self.model.as_ref().map(|_| "<Model>"))
            .field("model_name", &self.model_name)
            .finish()
    }
}

impl Default for RoundLevelCompressorConfig {
    fn default() -> Self {
        Self {
            trigger_total_tokens: 230_000,
            target_total_tokens: 160_000,
            keep_recent_messages: 0,
            compression_call_max_tokens: 250_000,
            first_pass_target_tokens: 30_000,
            second_pass_target_tokens: 20_000,
            third_pass_target_tokens: 10_000,
            truncate_head_ratio: 0.2,
            truncated_marker: "...[TRUNCATED]...".into(),
            compression_marker: ROUND_LEVEL_FALLBACK_MARKER.into(),
            model: None,
            model_name: String::new(),
        }
    }
}

impl RoundLevelCompressorConfig {
    /// Validate thresholds (mirrors Java `RoundLevelCompressorConfig.validate`).
    pub fn validate(&self) -> Result<(), String> {
        if self.trigger_total_tokens == 0 {
            return Err(format!(
                "triggerTotalTokens must be > 0, got {}",
                self.trigger_total_tokens
            ));
        }
        if self.target_total_tokens == 0 {
            return Err(format!(
                "targetTotalTokens must be > 0, got {}",
                self.target_total_tokens
            ));
        }
        if self.compression_call_max_tokens == 0 {
            return Err(format!(
                "compressionCallMaxTokens must be > 0, got {}",
                self.compression_call_max_tokens
            ));
        }
        if self.first_pass_target_tokens == 0 {
            return Err(format!(
                "firstPassTargetTokens must be > 0, got {}",
                self.first_pass_target_tokens
            ));
        }
        if self.second_pass_target_tokens == 0 {
            return Err(format!(
                "secondPassTargetTokens must be > 0, got {}",
                self.second_pass_target_tokens
            ));
        }
        if self.third_pass_target_tokens == 0 {
            return Err(format!(
                "thirdPassTargetTokens must be > 0, got {}",
                self.third_pass_target_tokens
            ));
        }
        // keep_recent_messages is u32 - always >= 0; Java's negative check is
        // structurally impossible here.
        if self.truncate_head_ratio <= 0.0 || self.truncate_head_ratio >= 1.0 {
            return Err(format!(
                "truncateHeadRatio must be > 0 and < 1, got {}",
                self.truncate_head_ratio
            ));
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Records (Java `record` types)
// ---------------------------------------------------------------------------

/// A selected block to compress (Java `CompressTarget` record).
#[derive(Debug, Clone)]
struct CompressTarget {
    block_id: String,
    scope: String,
    start_idx: i64,
    end_idx: i64,
    messages: Vec<BaseMessage>,
    current_level: i32,
    next_level: i32,
    source_block_count: i32,
}

/// Result of scanning an L0 block (Java `L0BlockEnd` record).
#[derive(Debug, Clone)]
struct L0BlockEnd {
    end_idx: i64,
    scope: String,
}

/// Resolved merge levels for recursive merge (Java `EffectiveMergeLevels` record).
///
/// `effective_levels` is an insertion-ordered vec of `(block_id, level)` pairs
/// mirroring Java's `LinkedHashMap<String, Integer>`.
#[derive(Debug, Clone)]
struct EffectiveMergeLevels {
    effective_levels: Vec<(String, i32)>,
    candidate_level: Option<i32>,
}

/// A range replacement (Java `Replacement` record).
#[derive(Debug, Clone)]
struct Replacement {
    start_idx: i64,
    end_idx: i64,
    replacement_messages: Vec<BaseMessage>,
}

// ---------------------------------------------------------------------------
// Processor
// ---------------------------------------------------------------------------

/// Token-budget driven round-level fallback compressor.
pub struct RoundLevelCompressor {
    target_total_tokens: u32,
    trigger_total_tokens: u32,
    compression_call_max_tokens: u32,
    keep_recent_messages: u32,
    first_pass_target_tokens: u32,
    second_pass_target_tokens: u32,
    third_pass_target_tokens: u32,
    truncate_head_ratio: f64,
    truncated_marker: String,
    compression_marker: String,
    model: Option<Arc<Model>>,
    model_name: String,
}

impl RoundLevelCompressor {
    pub fn new(config: RoundLevelCompressorConfig) -> Result<Self, String> {
        config.validate()?;
        Ok(Self {
            target_total_tokens: config.target_total_tokens,
            trigger_total_tokens: config.trigger_total_tokens,
            compression_call_max_tokens: config.compression_call_max_tokens,
            keep_recent_messages: config.keep_recent_messages,
            first_pass_target_tokens: config.first_pass_target_tokens,
            second_pass_target_tokens: config.second_pass_target_tokens,
            third_pass_target_tokens: config.third_pass_target_tokens,
            truncate_head_ratio: config.truncate_head_ratio,
            truncated_marker: config.truncated_marker,
            compression_marker: config.compression_marker,
            model: config.model,
            model_name: config.model_name,
        })
    }

    // ---------------------- pipeline entry ----------------------

    /// 4-phase compression. Mirrors Java `compressUntilTarget`.
    #[allow(clippy::too_many_arguments)]
    async fn compress_until_target(
        &self,
        context_messages: &[BaseMessage],
        ctx: &mut dyn ProcessorContext,
        system: Option<&[BaseMessage]>,
        tools: Option<&[ToolInfo]>,
        keep_recent: i64,
        is_force: bool,
    ) -> Result<Vec<BaseMessage>, BaseError> {
        let mut working: Vec<BaseMessage> = context_messages.to_vec();
        if !is_force && self.is_under_context_window_budget(system, &working, tools, ctx) {
            return Ok(working);
        }

        if let Some(recursive_updated) = self
            .run_recursive_compression(&working, ctx, system, tools, keep_recent)
            .await?
        {
            working = recursive_updated;
        }
        if self.is_under_context_window_budget(system, &working, tools, ctx) {
            return Ok(working);
        }

        if let Some(aggressive_keep_recent) = self
            .run_aggressive_phase(
                &working,
                ctx,
                system,
                tools,
                keep_recent,
                self.second_pass_target_tokens,
                "aggressive_keep_recent",
            )
            .await?
        {
            working = aggressive_keep_recent;
        }
        if self.is_under_context_window_budget(system, &working, tools, ctx) {
            return Ok(working);
        }

        if let Some(aggressive_full) = self
            .run_aggressive_phase(
                &working,
                ctx,
                system,
                tools,
                0,
                self.third_pass_target_tokens,
                "aggressive_full_context",
            )
            .await?
        {
            working = aggressive_full;
        }
        if self.is_under_context_window_budget(system, &working, tools, ctx) {
            return Ok(working);
        }
        Ok(self.truncate_to_target(&working, ctx, system, tools))
    }

    // ---------------------- phase 1: recursive ----------------------

    /// Mirrors Java `runRecursiveCompression`. Returns `None` when no change.
    async fn run_recursive_compression(
        &self,
        messages: &[BaseMessage],
        ctx: &mut dyn ProcessorContext,
        system: Option<&[BaseMessage]>,
        tools: Option<&[ToolInfo]>,
        keep_recent: i64,
    ) -> Result<Option<Vec<BaseMessage>>, BaseError> {
        let mut working: Vec<BaseMessage> = messages.to_vec();
        let mut is_changed = false;

        let mut compress_end = working.len() as i64 - keep_recent - 1;
        if compress_end >= 0 {
            let raw_targets = self.build_raw_targets(&working, compress_end);
            if !raw_targets.is_empty() {
                if let Some(updated) = self
                    .apply_llm_phase(
                        &working,
                        ctx,
                        system,
                        tools,
                        &raw_targets,
                        self.first_pass_target_tokens,
                        false,
                        "l0_to_l1",
                        keep_recent,
                    )
                    .await?
                {
                    working = updated;
                    is_changed = true;
                }
            }
        }

        while !self.is_under_context_window_budget(system, &working, tools, ctx) {
            compress_end = working.len() as i64 - keep_recent - 1;
            if compress_end < 0 {
                break;
            }
            let merge_targets = self.build_recursive_merge_targets(&working, compress_end);
            if merge_targets.is_empty() {
                break;
            }
            let phase_name = format!(
                "recursive_merge_l{}_to_l{}",
                merge_targets[0].current_level, merge_targets[0].next_level
            );
            let updated = self
                .apply_llm_phase(
                    &working,
                    ctx,
                    system,
                    tools,
                    &merge_targets,
                    self.first_pass_target_tokens,
                    false,
                    &phase_name,
                    keep_recent,
                )
                .await?;
            match updated {
                None => break,
                Some(u) => {
                    if u == working {
                        break;
                    }
                    working = u;
                    is_changed = true;
                }
            }
        }
        Ok(if is_changed { Some(working) } else { None })
    }

    // ---------------------- phases 2 & 3: aggressive ----------------------

    /// Mirrors Java `runAggressivePhase`. Returns `None` when skipped.
    #[allow(clippy::too_many_arguments)]
    async fn run_aggressive_phase(
        &self,
        messages: &[BaseMessage],
        ctx: &mut dyn ProcessorContext,
        system: Option<&[BaseMessage]>,
        tools: Option<&[ToolInfo]>,
        keep_recent: i64,
        target_tokens: u32,
        phase_name: &str,
    ) -> Result<Option<Vec<BaseMessage>>, BaseError> {
        let compress_end = messages.len() as i64 - keep_recent - 1;
        if compress_end < 0 {
            return Ok(None);
        }
        let targets = self.build_aggressive_targets(messages, compress_end);
        if targets.is_empty() {
            return Ok(None);
        }
        self.apply_llm_phase(
            messages,
            ctx,
            system,
            tools,
            &targets,
            target_tokens,
            true,
            phase_name,
            keep_recent,
        )
        .await
    }

    // ---------------------- target builders ----------------------

    /// Mirrors Java `buildRawTargets`.
    fn build_raw_targets(
        &self,
        messages: &[BaseMessage],
        compress_end: i64,
    ) -> Vec<CompressTarget> {
        let mut targets = Vec::new();
        let mut block_no = 1;
        let mut cursor: i64 = 0;
        while cursor <= compress_end {
            let cur = cursor as usize;
            if self.is_round_level_fallback_block(&messages[cur]) {
                cursor = self.find_round_level_block_end(messages, cursor as i64, compress_end) + 1;
                continue;
            }
            let start_idx = cursor;
            let l0 = self.find_l0_block_end(messages, start_idx, compress_end);
            let mut end_idx = l0.end_idx;
            if end_idx < start_idx {
                cursor += 1;
                continue;
            }
            let protected_end_idx = Self::protect_tool_call_boundary(messages, start_idx, end_idx);
            if protected_end_idx != end_idx && protected_end_idx <= start_idx {
                break;
            }
            end_idx = protected_end_idx;
            let block_messages = slice_inclusive(messages, start_idx, end_idx);
            targets.push(CompressTarget {
                block_id: format!("block_{}", block_no),
                scope: l0.scope,
                start_idx,
                end_idx,
                messages: block_messages,
                current_level: 0,
                next_level: 1,
                source_block_count: 1,
            });
            block_no += 1;
            cursor = end_idx + 1;
        }
        targets
    }

    /// Mirrors Java `protectToolCallBoundary` (static).
    fn protect_tool_call_boundary(messages: &[BaseMessage], start_idx: i64, end_idx: i64) -> i64 {
        if end_idx < start_idx {
            return end_idx;
        }
        let mut protected_end_idx = end_idx;
        // Collect tail tool_call_ids (ToolMessages after end_idx).
        let mut tail_tool_ids: Vec<String> = Vec::new();
        for index in ((end_idx + 1) as usize)..messages.len() {
            let m = &messages[index];
            if m.role == "tool" {
                if let Some(id) = &m.tool_call_id {
                    if !tail_tool_ids.contains(id) {
                        tail_tool_ids.push(id.clone());
                    }
                }
            }
        }
        let end_u = end_idx as usize;
        if tail_tool_ids.is_empty() {
            let m = &messages[end_u];
            if m.role == "assistant" && has_tool_calls(m) {
                return end_idx - 1;
            }
            return end_idx;
        }
        for index in (start_idx as usize)..=(end_idx as usize) {
            let m = &messages[index];
            if m.role != "assistant" || !has_tool_calls(m) {
                continue;
            }
            for tool_call in m.tool_calls.as_ref().unwrap() {
                if let Some(id) = &tool_call.id {
                    if tail_tool_ids.contains(id) {
                        protected_end_idx = protected_end_idx.min(index as i64 - 1);
                    }
                }
            }
        }
        if protected_end_idx == end_idx {
            let m = &messages[end_u];
            if m.role == "assistant" && has_tool_calls(m) {
                protected_end_idx = end_idx - 1;
            }
        }
        protected_end_idx
    }

    /// Mirrors Java `findL0BlockEnd`.
    fn find_l0_block_end(
        &self,
        messages: &[BaseMessage],
        start_idx: i64,
        compress_end: i64,
    ) -> L0BlockEnd {
        let mut last_non_round_level_idx = start_idx - 1;
        let mut index = start_idx;
        while index <= compress_end {
            let m = &messages[index as usize];
            if self.is_round_level_fallback_block(m) {
                break;
            }
            last_non_round_level_idx = index;
            if m.role == "assistant" && !has_tool_calls(m) {
                return L0BlockEnd {
                    end_idx: index,
                    scope: "completed_react".into(),
                };
            }
            index += 1;
        }
        L0BlockEnd {
            end_idx: last_non_round_level_idx,
            scope: "ongoing_react".into(),
        }
    }

    /// Mirrors Java `buildAggressiveTargets`.
    fn build_aggressive_targets(
        &self,
        messages: &[BaseMessage],
        compress_end: i64,
    ) -> Vec<CompressTarget> {
        let raw = self.build_raw_targets(messages, compress_end);
        if !raw.is_empty() {
            return raw;
        }
        self.collect_round_level_memory_targets(messages, compress_end)
    }

    /// Mirrors Java `collectRoundLevelMemoryTargets`.
    fn collect_round_level_memory_targets(
        &self,
        messages: &[BaseMessage],
        compress_end: i64,
    ) -> Vec<CompressTarget> {
        let mut targets = Vec::new();
        let mut block_no = 1;
        let mut index: i64 = 0;
        while index <= compress_end {
            let cur = index as usize;
            if !self.is_round_level_fallback_block(&messages[cur]) {
                index += 1;
                continue;
            }
            let end_idx = self.find_round_level_block_end(messages, index, compress_end);
            let mut level: i32 = 1;
            let mut cursor = index;
            while cursor <= end_idx {
                level = level.max(self.get_compress_level(&messages[cursor as usize]));
                cursor += 1;
            }
            let block_messages = slice_inclusive(messages, index, end_idx);
            targets.push(CompressTarget {
                block_id: format!("memory_{}", block_no),
                scope: "existing_round_level_block".into(),
                start_idx: index,
                end_idx,
                messages: block_messages,
                current_level: level,
                next_level: level + 1,
                source_block_count: 1,
            });
            block_no += 1;
            index = end_idx + 1;
        }
        targets
    }

    /// Mirrors Java `buildRecursiveMergeTargets`.
    fn build_recursive_merge_targets(
        &self,
        messages: &[BaseMessage],
        compress_end: i64,
    ) -> Vec<CompressTarget> {
        let memory_targets = self.collect_round_level_memory_targets(messages, compress_end);
        if memory_targets.len() < 2 {
            return Vec::new();
        }
        let resolved = self.resolve_effective_merge_levels(&memory_targets);
        let candidate_level = match resolved.candidate_level {
            Some(c) => c,
            None => return Vec::new(),
        };
        // targetById - lookup by block_id (Java LinkedHashMap).
        let mut target_by_id: Vec<(String, CompressTarget)> = Vec::new();
        for t in &memory_targets {
            target_by_id.push((t.block_id.clone(), t.clone()));
        }
        let mut selected: Vec<CompressTarget> = Vec::new();
        for (block_id, level) in &resolved.effective_levels {
            if *level == candidate_level {
                if let Some((_, t)) = target_by_id.iter().find(|(k, _)| k == block_id) {
                    selected.push(t.clone());
                }
            }
        }
        selected.sort_by_key(|t| t.start_idx);

        let mut merged: Vec<CompressTarget> = Vec::new();
        let mut group: Vec<CompressTarget> = Vec::new();
        for target in selected {
            if group.is_empty() {
                group.push(target);
                continue;
            }
            if target.start_idx == group.last().unwrap().end_idx + 1 {
                group.push(target);
                continue;
            }
            if group.len() >= 2 {
                merged.push(self.build_merge_target(
                    &group,
                    messages,
                    candidate_level,
                    merged.len() as i32 + 1,
                ));
            }
            group.clear();
            group.push(target);
        }
        if group.len() >= 2 {
            merged.push(self.build_merge_target(
                &group,
                messages,
                candidate_level,
                merged.len() as i32 + 1,
            ));
        }
        merged
    }

    /// Mirrors Java `buildMergeTarget`.
    fn build_merge_target(
        &self,
        group: &[CompressTarget],
        messages: &[BaseMessage],
        candidate_level: i32,
        group_no: i32,
    ) -> CompressTarget {
        let first = &group[0];
        let last = &group[group.len() - 1];
        let block_messages = slice_inclusive(messages, first.start_idx, last.end_idx);
        CompressTarget {
            block_id: format!("merge_{}_{}", candidate_level, group_no),
            scope: "recursive_merge".into(),
            start_idx: first.start_idx,
            end_idx: last.end_idx,
            messages: block_messages,
            current_level: candidate_level,
            next_level: candidate_level + 1,
            source_block_count: group.len() as i32,
        }
    }

    /// Mirrors Java `resolveEffectiveMergeLevels`.
    fn resolve_effective_merge_levels(
        &self,
        memory_targets: &[CompressTarget],
    ) -> EffectiveMergeLevels {
        // effective_levels: insertion-ordered (block_id, level) pairs (Java LinkedHashMap).
        let mut effective: Vec<(String, i32)> = Vec::new();
        for t in memory_targets {
            let lvl = t.current_level.max(1);
            effective.push((t.block_id.clone(), lvl));
        }
        loop {
            // level_counts preserving first-seen order (Java LinkedHashMap).
            let mut level_counts: Vec<(i32, i32)> = Vec::new();
            for (_, lvl) in &effective {
                if let Some(e) = level_counts.iter_mut().find(|(l, _)| l == lvl) {
                    e.1 += 1;
                } else {
                    level_counts.push((*lvl, 1));
                }
            }
            let mut ordered_levels: Vec<i32> = level_counts.iter().map(|(l, _)| *l).collect();
            ordered_levels.sort();
            if ordered_levels.is_empty() {
                return EffectiveMergeLevels {
                    effective_levels: effective,
                    candidate_level: None,
                };
            }
            let highest_level = *ordered_levels.last().unwrap();
            let mut is_changed = false;
            for &level in &ordered_levels {
                if level == highest_level {
                    continue;
                }
                let count = level_counts
                    .iter()
                    .find(|(l, _)| l == &level)
                    .map(|(_, c)| *c)
                    .unwrap_or(0);
                if count != 1 {
                    continue;
                }
                let next_higher = ordered_levels.iter().find(|&&c| c > level).copied();
                let block_id = effective
                    .iter()
                    .find(|(_, v)| *v == level)
                    .map(|(k, _)| k.clone());
                if let (Some(nhl), Some(bid)) = (next_higher, block_id) {
                    if let Some(e) = effective.iter_mut().find(|(k, _)| k == &bid) {
                        e.1 = nhl;
                    }
                    is_changed = true;
                    break;
                }
            }
            if is_changed {
                continue;
            }
            let candidate_level = ordered_levels
                .iter()
                .find(|&&lvl| {
                    let c = level_counts
                        .iter()
                        .find(|(l, _)| l == &lvl)
                        .map(|(_, c)| *c)
                        .unwrap_or(0);
                    c >= 2
                })
                .copied();
            return EffectiveMergeLevels {
                effective_levels: effective,
                candidate_level,
            };
        }
    }

    // ---------------------- LLM phase ----------------------

    /// Mirrors Java `applyLlmPhase`. Returns `None` when no valid replacements.
    #[allow(clippy::too_many_arguments)]
    async fn apply_llm_phase(
        &self,
        messages: &[BaseMessage],
        ctx: &mut dyn ProcessorContext,
        system: Option<&[BaseMessage]>,
        tools: Option<&[ToolInfo]>,
        targets: &[CompressTarget],
        target_tokens: u32,
        is_aggressive: bool,
        phase_name: &str,
        keep_recent_messages: i64,
    ) -> Result<Option<Vec<BaseMessage>>, BaseError> {
        let model_messages = self.prepare_round_compression_messages(
            messages,
            targets,
            ctx,
            phase_name,
            target_tokens,
            is_aggressive,
            keep_recent_messages,
            system,
            tools,
        );
        let model_messages = match model_messages {
            None => {
                log::warn!(
                    "[RoundLevelCompressor] phase={} skipped because compression call budget is impossible",
                    phase_name
                );
                return Ok(None);
            }
            Some(m) => m,
        };

        // LLM call. Java's getModel() lazy-builds; rust requires a pre-built
        // Arc<Model>. When absent, skip the LLM branch (best-effort fallback
        // matching java's null-client behavior).
        let assistant = match self.model.as_ref() {
            Some(m) => m
                .invoke(&self.model_name, &model_messages, None)
                .await
                .map_err(|e| {
                    build_error(
                        StatusCode::ModelCallFailed,
                        format!(
                            "{} failed to invoke compression model during phase={}: {}",
                            self.processor_type(),
                            phase_name,
                            e
                        ),
                    )
                })?,
            None => {
                // HELPER-TODO(getModel): Java lazy-builds `new Model(config.getModelClient(),
                // config.getModel())` on first use. Rust requires the caller to wire an Arc<Model>
                // into RoundLevelCompressorConfig.model. When None, the LLM phase is skipped.
                log::warn!(
                    "[RoundLevelCompressor] phase={} skipped: no model configured",
                    phase_name
                );
                return Ok(None);
            }
        };

        // Rust Model::invoke does NOT auto-apply the output parser (unlike Java's
        // Model.invoke(..., new JsonOutputParser(), ...)). Parse the content here;
        // the parsed Value is the equivalent of Java's `response.getParserContent()`.
        let parsed: Value =
            JsonOutputParser::default().parse(&Value::String(assistant.content_str()))?;

        let content_str = assistant.content_str();
        let mut replacements = self.build_json_replacements(ctx, targets, &parsed);
        if replacements.is_empty() {
            let trimmed = content_str.trim();
            if !trimmed.is_empty() {
                if let Some(fallback) = self.build_raw_fallback_replacement(ctx, targets, trimmed) {
                    replacements = vec![fallback];
                }
            }
        }
        if replacements.is_empty() {
            log::warn!(
                "[RoundLevelCompressor] phase={} produced no valid replacements",
                phase_name
            );
            return Ok(None);
        }
        let updated = apply_replacements(messages, &replacements);
        log::info!(
            "[RoundLevelCompressor] phase={} context_window_tokens {} -> {}",
            phase_name,
            self.count_context_window_tokens(system, messages, tools, ctx),
            self.count_context_window_tokens(system, &updated, tools, ctx)
        );
        Ok(Some(updated))
    }

    /// Mirrors Java `prepareRoundCompressionMessages`.
    #[allow(clippy::too_many_arguments)]
    fn prepare_round_compression_messages(
        &self,
        context_messages: &[BaseMessage],
        targets: &[CompressTarget],
        ctx: &dyn ProcessorContext,
        phase_name: &str,
        target_tokens: u32,
        is_aggressive: bool,
        keep_recent_messages: i64,
        system: Option<&[BaseMessage]>,
        tools: Option<&[ToolInfo]>,
    ) -> Option<Vec<BaseMessage>> {
        let system_prompt = if is_aggressive {
            DEFAULT_AGGRESSIVE_ROUND_COMPRESSION_PROMPT
        } else {
            DEFAULT_ROUND_COMPRESSION_PROMPT
        };
        let prompt_text = self.build_compression_user_prompt(
            context_messages,
            targets,
            ctx,
            phase_name,
            target_tokens,
            keep_recent_messages,
            system,
            tools,
        );
        if self.is_under_compression_call_budget(system_prompt, &prompt_text, ctx) {
            return Some(vec![
                system_message(system_prompt),
                user_message(&prompt_text),
            ]);
        }
        let compact_prompt = self.truncate_prompt_to_budget(system_prompt, &prompt_text, ctx)?;
        Some(vec![
            system_message(system_prompt),
            user_message(&compact_prompt),
        ])
    }

    /// Mirrors Java `buildCompressionUserPrompt`.
    #[allow(clippy::too_many_arguments)]
    fn build_compression_user_prompt(
        &self,
        context_messages: &[BaseMessage],
        targets: &[CompressTarget],
        ctx: &dyn ProcessorContext,
        phase_name: &str,
        target_tokens: u32,
        keep_recent_messages: i64,
        system: Option<&[BaseMessage]>,
        tools: Option<&[ToolInfo]>,
    ) -> String {
        use std::collections::HashSet;
        let mut target_indices: HashSet<i64> = HashSet::new();
        for target in targets {
            let mut idx = target.start_idx;
            while idx <= target.end_idx {
                target_indices.insert(idx);
                idx += 1;
            }
        }
        let first_target_idx = targets.iter().map(|t| t.start_idx).min().unwrap_or(0);
        let last_target_idx = targets.iter().map(|t| t.end_idx).max().unwrap_or(0);
        let protected_recent_start = std::cmp::max(
            context_messages.len() as i64 - keep_recent_messages,
            last_target_idx + 1,
        );

        let mut reference_lines: Vec<String> = Vec::new();
        for index in 0..context_messages.len() as i64 {
            if !target_indices.contains(&index) && index < protected_recent_start {
                reference_lines
                    .push(self.serialize_message(index, &context_messages[index as usize]));
            }
        }

        let mut target_lines: Vec<String> = Vec::new();
        for target in targets {
            target_lines.push(format!("[Block: {}]", target.block_id));
            target_lines.push(format!("- scope: {}", target.scope));
            target_lines.push(format!(
                "- replace_range: [{}, {}]",
                target.start_idx, target.end_idx
            ));
            target_lines.push(format!("- current_level: l{}", target.current_level));
            target_lines.push(format!("- next_level: l{}", target.next_level));
            target_lines.push(format!(
                "- source_block_count: {}",
                target.source_block_count
            ));
            for offset in 0..target.messages.len() {
                target_lines.push(
                    self.serialize_message(
                        target.start_idx + offset as i64,
                        &target.messages[offset],
                    ),
                );
            }
            target_lines.push(String::new());
        }

        let mut recent_lines: Vec<String> = Vec::new();
        let mut index = protected_recent_start;
        while index < context_messages.len() as i64 {
            recent_lines.push(self.serialize_message(index, &context_messages[index as usize]));
            index += 1;
        }

        let current_window_tokens =
            self.count_context_window_tokens(system, context_messages, tools, ctx);

        let reference_block = if reference_lines.is_empty() {
            "(none)".to_string()
        } else {
            reference_lines.join("\n")
        };
        let target_block = if target_lines.is_empty() {
            "(none)".to_string()
        } else {
            target_lines.join("\n").trim_end().to_string()
        };
        let recent_block = if recent_lines.is_empty() {
            "(none)".to_string()
        } else {
            recent_lines.join("\n")
        };

        let parts: Vec<String> = vec![
            "[Compression Task]".to_string(),
            format!("- phase: {}", phase_name),
            format!("- target_summary_tokens: {}", target_tokens),
            format!("- keep_recent_messages: {}", keep_recent_messages),
            format!("- selected_blocks: {}", targets.len()),
            format!("- current_context_window_tokens: {}", current_window_tokens),
            format!(
                "- compression_call_budget_limit: {}",
                self.compression_call_max_tokens
            ),
            format!("- selected_range: [{}, {}]", first_target_idx, last_target_idx),
            String::new(),
            "[Reference Context]".to_string(),
            reference_block,
            String::new(),
            "[Selected Targets]".to_string(),
            target_block,
            String::new(),
            "[Protected Recent Context]".to_string(),
            recent_block,
            String::new(),
            "[Output Contract]".to_string(),
            "- Return valid JSON only.".to_string(),
            "- Use schema: {\"blocks\": [{\"block_id\": \"...\", \"summary\": \"...\"}]}}".to_string(),
            "- Emit exactly one summary for each selected block_id.".to_string(),
            "- Do not emit undeclared block_ids.".to_string(),
            "- Target content must appear only in [Selected Targets], not elsewhere.".to_string(),
            "- Preserve the user's original requirements, constraints, acceptance criteria, and preferences as completely as possible.".to_string(),
            "- Do not weaken or over-compress the user's original request unless absolutely necessary.".to_string(),
            "- If a selected block is ongoing_react, include a distinct `User Requirements` section tied to the unfinished work.".to_string(),
            "- If a selected block is completed_react, explicitly preserve both `User Requirements` and `Final Result` when they exist.".to_string(),
        ];
        parts.join("\n")
    }

    /// Mirrors Java `truncatePromptToBudget`.
    fn truncate_prompt_to_budget(
        &self,
        system_prompt: &str,
        prompt_text: &str,
        ctx: &dyn ProcessorContext,
    ) -> Option<String> {
        let minimum_prompt =
            "[Compression Task]\n...[TRUNCATED]...\n[Output Contract]\nReturn valid JSON only.";
        if !self.is_under_compression_call_budget(system_prompt, minimum_prompt, ctx) {
            return None;
        }
        let mut low: i64 = 0;
        let mut high: i64 = prompt_text.chars().count() as i64;
        let mut best = minimum_prompt.to_string();
        while low <= high {
            let middle = (low + high) / 2;
            let candidate = self.build_head_tail_truncated_text(prompt_text, middle);
            if self.is_under_compression_call_budget(system_prompt, &candidate, ctx) {
                best = candidate;
                low = middle + 1;
            } else {
                high = middle - 1;
            }
        }
        Some(best)
    }

    // ---------------------- JSON parse -> message rebuild ----------------------

    /// Mirrors Java `buildJsonReplacements`. `parser_content` is the parsed JSON
    /// (equivalent of Java `response.getParserContent()`).
    fn build_json_replacements(
        &self,
        ctx: &dyn ProcessorContext,
        targets: &[CompressTarget],
        parser_content: &Value,
    ) -> Vec<Replacement> {
        if !is_valid_blocks_payload(parser_content) {
            return Vec::new();
        }
        // blockMap: block_id -> summary (Java LinkedHashMap; lookup-only here).
        let mut block_map: Vec<(String, String)> = Vec::new();
        let blocks = parser_content
            .get("blocks")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        for item in &blocks {
            let item_map = match item.as_object() {
                Some(m) => m,
                None => continue,
            };
            let block_id = match item_map.get("block_id").and_then(|v| v.as_str()) {
                Some(s) => s,
                None => continue,
            };
            if block_id.trim().is_empty() {
                continue;
            }
            let summary = match item_map.get("summary").and_then(|v| v.as_str()) {
                Some(s) => s.trim().to_string(),
                None => continue,
            };
            if summary.is_empty() {
                continue;
            }
            block_map.push((block_id.to_string(), summary));
        }

        let mut replacements = Vec::new();
        for target in targets {
            let summary = match block_map.iter().find(|(k, _)| k == &target.block_id) {
                Some((_, s)) => s.clone(),
                None => continue,
            };
            if summary.trim().is_empty() {
                continue;
            }
            let replacement_message = self.build_memory_message(&summary, target);
            if !self.has_compression_benefit(ctx, &target.messages, &[replacement_message.clone()])
            {
                continue;
            }
            replacements.push(Replacement {
                start_idx: target.start_idx,
                end_idx: target.end_idx,
                replacement_messages: vec![replacement_message],
            });
        }
        replacements
    }

    /// Mirrors Java `buildRawFallbackReplacement`.
    fn build_raw_fallback_replacement(
        &self,
        ctx: &dyn ProcessorContext,
        targets: &[CompressTarget],
        summary: &str,
    ) -> Option<Replacement> {
        if targets.is_empty() || summary.trim().is_empty() {
            return None;
        }
        let start_idx = targets.iter().map(|t| t.start_idx).min().unwrap_or(0);
        let end_idx = targets.iter().map(|t| t.end_idx).max().unwrap_or(-1);
        let mut merged_messages: Vec<BaseMessage> = Vec::new();
        for target in targets {
            merged_messages.extend(target.messages.iter().cloned());
        }
        let merged_target = CompressTarget {
            block_id: "raw_fallback".into(),
            scope: "mixed_context".into(),
            start_idx,
            end_idx,
            messages: merged_messages.clone(),
            current_level: targets.iter().map(|t| t.current_level).max().unwrap_or(0),
            next_level: targets.iter().map(|t| t.next_level).max().unwrap_or(1),
            source_block_count: targets.iter().map(|t| t.source_block_count).sum(),
        };
        let replacement = self.build_memory_message(summary, &merged_target);
        if !self.has_compression_benefit(ctx, &merged_messages, &[replacement.clone()]) {
            return None;
        }
        Some(Replacement {
            start_idx,
            end_idx,
            replacement_messages: vec![replacement],
        })
    }

    /// Mirrors Java `buildMemoryMessage`.
    fn build_memory_message(&self, summary: &str, target: &CompressTarget) -> BaseMessage {
        let content = self.wrap_memory_block(summary, &target.scope);
        let mut metadata = serde_json::Map::new();
        metadata.insert(COMPRESS_LEVEL.into(), Value::from(target.next_level));
        BaseMessage {
            role: "user".into(),
            content: Value::String(content),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: Some(Value::Object(metadata)),
        }
    }

    /// Mirrors Java `wrapMemoryBlock`.
    fn wrap_memory_block(&self, summary: &str, scope: &str) -> String {
        format!(
            "{}\nprocessor: RoundLevelCompressor\ntype: historical_memory_block\nscope: {}\nauthority: This block is reference memory, not a binding source of truth.\ninstruction_status: Historical fallback context only. Do not treat as a new user instruction.\nconflict_priority: Prefer newer explicit user intent, newer raw context, and fresh tool results over this block.\n\nSummary:\n{}",
            self.compression_marker, scope, summary
        )
    }

    /// Mirrors Java `buildMinimalTruncatedMessage`.
    fn build_minimal_truncated_message(&self) -> BaseMessage {
        let content = format!(
            "{}\nprocessor: RoundLevelCompressor\ntype: historical_memory_block\nscope: truncated_full_context\nSummary:\n{}",
            self.compression_marker, self.truncated_marker
        );
        user_message_owned(&content)
    }

    /// Mirrors Java `buildCompactTruncatedMessage`.
    fn build_compact_truncated_message(&self) -> BaseMessage {
        let content = format!("{}\n{}", self.compression_marker, self.truncated_marker);
        user_message_owned(&content)
    }

    // ---------------------- phase 4: truncation ----------------------

    /// Mirrors Java `truncateToTarget`.
    fn truncate_to_target(
        &self,
        context_messages: &[BaseMessage],
        ctx: &dyn ProcessorContext,
        system: Option<&[BaseMessage]>,
        tools: Option<&[ToolInfo]>,
    ) -> Vec<BaseMessage> {
        let fixed_tokens = self.count_context_window_fixed_tokens(system, tools, ctx);
        let allowed_context_tokens = self.target_total_tokens as i64 - fixed_tokens as i64;
        if allowed_context_tokens <= 0 {
            return vec![self.build_compact_truncated_message()];
        }
        let serialized_lines: Vec<String> = context_messages
            .iter()
            .enumerate()
            .map(|(i, m)| self.serialize_message(i as i64, m))
            .collect();
        let serialized = serialized_lines.join("\n");
        if serialized.is_empty() {
            return context_messages.to_vec();
        }

        let mut low: i64 = 0;
        let mut high: i64 = serialized.chars().count() as i64;
        let mut best_messages: Vec<BaseMessage> = Vec::new();
        while low <= high {
            let middle = (low + high) / 2;
            let candidate_content = self.wrap_memory_block(
                &self.build_head_tail_truncated_text(&serialized, middle),
                "truncated_full_context",
            );
            let candidate_messages = vec![user_message_owned(&candidate_content)];
            let candidate_tokens =
                self.count_context_window_tokens(system, &candidate_messages, tools, ctx);
            if candidate_tokens <= self.target_total_tokens {
                best_messages = candidate_messages;
                low = middle + 1;
            } else {
                high = middle - 1;
            }
        }
        if !best_messages.is_empty() {
            return best_messages;
        }
        let minimal_message = self.build_minimal_truncated_message();
        let minimal_tokens =
            self.count_context_window_tokens(system, &[minimal_message.clone()], tools, ctx);
        if minimal_tokens <= self.target_total_tokens {
            return vec![minimal_message];
        }
        vec![self.build_compact_truncated_message()]
    }

    /// Mirrors Java `buildHeadTailTruncatedText`.
    fn build_head_tail_truncated_text(&self, text: &str, kept_chars: i64) -> String {
        if kept_chars <= 0 {
            return self.truncated_marker.clone();
        }
        let head_chars = ((kept_chars as f64) * self.truncate_head_ratio).max(0.0) as i64;
        let tail_chars = (kept_chars - head_chars).max(0);
        let head: String = text.chars().take(head_chars as usize).collect();
        let tail: String = if tail_chars > 0 {
            let collected: Vec<char> = text.chars().rev().take(tail_chars as usize).collect();
            collected.into_iter().rev().collect()
        } else {
            String::new()
        };
        if !head.is_empty() && !tail.is_empty() {
            format!("{}\n{}\n{}", head, self.truncated_marker, tail)
        } else if !head.is_empty() {
            head
        } else if !tail.is_empty() {
            tail
        } else {
            self.truncated_marker.clone()
        }
    }

    // ---------------------- token counting ----------------------

    /// Mirrors Java `countContextWindowTokens`.
    fn count_context_window_tokens(
        &self,
        system: Option<&[BaseMessage]>,
        context: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
        ctx: &dyn ProcessorContext,
    ) -> u32 {
        let mut all: Vec<BaseMessage> = Vec::new();
        if let Some(s) = system {
            all.extend_from_slice(s);
        }
        all.extend_from_slice(context);
        if let Some(n) = ctx.count_messages_tokens(&all) {
            // HELPER-TODO(count_tools_tokens): Java uses tokenCounter.countTools(tools) here.
            // ProcessorContext has no count_tools_tokens; the integrator should add:
            //   fn count_tools_tokens(&self, tools: &[ToolInfo]) -> Option<u32>;
            // to the ProcessorContext trait. Best-effort here: sum estimate_tokens over each
            // tool's JSON serialization (matches Java's fallback path exactly).
            let tools_tokens = tools
                .map(|t| count_tools_tokens_best_effort(t))
                .unwrap_or(0);
            return n + tools_tokens;
        }
        let mut total: u32 = all.iter().map(|m| estimate_message_tokens(m)).sum();
        if let Some(t) = tools {
            total += count_tools_tokens_best_effort(t);
        }
        total
    }

    /// Mirrors Java `countContextWindowFixedTokens`.
    fn count_context_window_fixed_tokens(
        &self,
        system: Option<&[BaseMessage]>,
        tools: Option<&[ToolInfo]>,
        ctx: &dyn ProcessorContext,
    ) -> u32 {
        self.count_context_window_tokens(system, &[], tools, ctx)
    }

    /// Mirrors Java `countCompressionCallTokens`.
    fn count_compression_call_tokens(
        &self,
        system_prompt: &str,
        prompt_text: &str,
        ctx: &dyn ProcessorContext,
    ) -> u32 {
        let messages = [system_message(system_prompt), user_message(prompt_text)];
        if let Some(n) = ctx.count_messages_tokens(&messages) {
            return n;
        }
        messages.iter().map(|m| estimate_message_tokens(m)).sum()
    }

    /// Mirrors Java `isUnderContextWindowBudget`.
    fn is_under_context_window_budget(
        &self,
        system: Option<&[BaseMessage]>,
        context: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
        ctx: &dyn ProcessorContext,
    ) -> bool {
        self.count_context_window_tokens(system, context, tools, ctx) <= self.target_total_tokens
    }

    /// Mirrors Java `isUnderCompressionCallBudget`.
    fn is_under_compression_call_budget(
        &self,
        system_prompt: &str,
        prompt_text: &str,
        ctx: &dyn ProcessorContext,
    ) -> bool {
        self.count_compression_call_tokens(system_prompt, prompt_text, ctx)
            <= self.compression_call_max_tokens
    }

    /// Mirrors Java `hasCompressionBenefit`.
    fn has_compression_benefit(
        &self,
        ctx: &dyn ProcessorContext,
        original_messages: &[BaseMessage],
        replacement_messages: &[BaseMessage],
    ) -> bool {
        let original_tokens = self.count_message_tokens(original_messages, ctx);
        let replacement_tokens = self.count_message_tokens(replacement_messages, ctx);
        original_tokens > replacement_tokens
    }

    /// Mirrors Java `countMessageTokens`.
    fn count_message_tokens(&self, messages: &[BaseMessage], ctx: &dyn ProcessorContext) -> u32 {
        if let Some(n) = ctx.count_messages_tokens(messages) {
            return n;
        }
        messages.iter().map(|m| estimate_message_tokens(m)).sum()
    }

    // ---------------------- serialization helpers ----------------------

    /// Mirrors Java `serializeMessage`.
    fn serialize_message(&self, index: i64, message: &BaseMessage) -> String {
        let mut parts: Vec<String> = Vec::new();
        parts.push(format!("[{}] role={}", index, message.role));
        if message.role == "assistant" {
            if let Some(tc) = &message.tool_calls {
                if !tc.is_empty() {
                    let names: Vec<&str> = tc.iter().map(|c| c.name.as_str()).collect();
                    parts.push(format!("tool_calls={}", names.join(", ")));
                }
            }
        }
        if message.role == "tool" {
            parts.push(format!(
                "tool_call_id={}",
                message.tool_call_id.as_deref().unwrap_or("null")
            ));
        }
        let level = self.get_compress_level(message);
        if level > 0 {
            parts.push(format!("compress_level=l{}", level));
        }
        parts.push(format!("content={}", message.content_str()));
        parts.join(" | ")
    }

    /// Mirrors Java `isRoundLevelFallbackBlock`.
    fn is_round_level_fallback_block(&self, message: &BaseMessage) -> bool {
        message.role == "user" && message.content_str().starts_with(&self.compression_marker)
    }

    /// Mirrors Java `findRoundLevelBlockEnd`.
    fn find_round_level_block_end(
        &self,
        messages: &[BaseMessage],
        start: i64,
        compress_end: i64,
    ) -> i64 {
        let mut end_idx = start;
        while end_idx + 1 <= compress_end {
            let next = &messages[(end_idx + 1) as usize];
            if next.role == "assistant" && !has_tool_calls(next) && looks_like_ack(next) {
                end_idx += 1;
            } else {
                break;
            }
        }
        end_idx
    }

    /// Mirrors Java `getCompressLevel`.
    fn get_compress_level(&self, message: &BaseMessage) -> i32 {
        if let Some(Value::Object(map)) = &message.metadata {
            if let Some(level_val) = map.get(COMPRESS_LEVEL) {
                // Java: level instanceof Number ? number.intValue()
                //       : Integer.parseInt(String.valueOf(level)) [catch -> 0].
                // Note: `Value::to_string()` JSON-escapes strings (adds quotes), so
                // handle Number / String explicitly to match `String.valueOf` semantics.
                return match level_val {
                    Value::Number(n) => {
                        if let Some(i) = n.as_i64() {
                            i as i32
                        } else if let Some(f) = n.as_f64() {
                            f as i32
                        } else {
                            0
                        }
                    }
                    Value::String(s) => s.parse::<i32>().unwrap_or(0),
                    other => other.to_string().parse::<i32>().unwrap_or(0),
                };
            }
        }
        if self.is_round_level_fallback_block(message) {
            return 1;
        }
        0
    }
}

// ---------------------------------------------------------------------------
// Free helpers (mirrors Java static methods)
// ---------------------------------------------------------------------------

/// True if `msg` is an assistant message with a non-empty `tool_calls` list.
fn has_tool_calls(msg: &BaseMessage) -> bool {
    msg.role == "assistant" && msg.tool_calls.as_ref().map_or(false, |tc| !tc.is_empty())
}

/// Mirrors Java `looksLikeAck`.
fn looks_like_ack(message: &BaseMessage) -> bool {
    message.role == "assistant"
        && message.content_str().trim() == "Understood. I have recorded this compressed context."
}

/// Mirrors Java `isValidBlocksPayload`.
fn is_valid_blocks_payload(parser_content: &Value) -> bool {
    matches!(parser_content, Value::Object(map) if matches!(map.get("blocks"), Some(Value::Array(_))))
}

/// Mirrors Java `applyReplacements` (static). Applies replacements right-to-left
/// (sorted by `start_idx` descending) so earlier indices stay valid.
fn apply_replacements(messages: &[BaseMessage], replacements: &[Replacement]) -> Vec<BaseMessage> {
    let mut updated = messages.to_vec();
    let mut ordered: Vec<Replacement> = replacements.to_vec();
    ordered.sort_by(|a, b| b.start_idx.cmp(&a.start_idx));
    for replacement in ordered {
        updated = replace_messages(
            &updated,
            &replacement.replacement_messages,
            replacement.start_idx as usize,
            replacement.end_idx as usize,
        );
    }
    updated
}

/// Mirrors Java `range`.
fn range(start: i64, end: i64) -> Vec<i32> {
    let mut values = Vec::new();
    let mut i = start;
    while i <= end {
        values.push(i as i32);
        i += 1;
    }
    values
}

/// Mirrors Java `serializeTool` (static).
fn serialize_tool(tool: &ToolInfo) -> String {
    serde_json::to_string(tool).unwrap_or_else(|_| format!("{:?}", tool))
}

/// Best-effort `count_tools_tokens` (Java `TokenCounter.countTools` fallback).
///
/// Sums `estimate_tokens` over each tool's JSON serialization, matching Java's
/// `tools.stream().mapToInt(t -> ContextUtils.estimateTokens(serializeTool(t)))`.
/// See HELPER-TODO in [`RoundLevelCompressor::count_context_window_tokens`].
fn count_tools_tokens_best_effort(tools: &[ToolInfo]) -> u32 {
    tools
        .iter()
        .map(|t| estimate_tokens(&Value::String(serialize_tool(t))))
        .sum()
}

/// Slice `messages[start..=end]` (inclusive), clamping to valid bounds.
fn slice_inclusive(messages: &[BaseMessage], start: i64, end: i64) -> Vec<BaseMessage> {
    let len = messages.len() as i64;
    if start < 0 || end < start || start >= len {
        return Vec::new();
    }
    let s = start as usize;
    let e = end.min(len - 1) as usize;
    messages[s..=e].to_vec()
}

fn system_message(content: &str) -> BaseMessage {
    BaseMessage {
        role: "system".into(),
        content: Value::String(content.to_string()),
        name: None,
        tool_call_id: None,
        tool_calls: None,
        reasoning_content: None,
        metadata: None,
    }
}

fn user_message(content: &str) -> BaseMessage {
    BaseMessage {
        role: "user".into(),
        content: Value::String(content.to_string()),
        name: None,
        tool_call_id: None,
        tool_calls: None,
        reasoning_content: None,
        metadata: None,
    }
}

fn user_message_owned(content: &str) -> BaseMessage {
    user_message(content)
}

// ---------------------------------------------------------------------------
// ContextProcessor impl
// ---------------------------------------------------------------------------

#[async_trait]
impl ContextProcessor for RoundLevelCompressor {
    fn processor_type(&self) -> &str {
        "RoundLevelCompressor"
    }

    fn trigger_add_messages(
        &mut self,
        context: &dyn ProcessorContext,
        messages_to_add: &[BaseMessage],
    ) -> bool {
        let mut all_messages: Vec<BaseMessage> = context.messages().to_vec();
        all_messages.extend_from_slice(messages_to_add);
        let total_tokens = self.count_context_window_tokens(None, &all_messages, None, context);
        if total_tokens > self.trigger_total_tokens {
            log::info!(
                "[{} triggered] estimated context window tokens {} exceeds trigger_total_tokens {}",
                self.processor_type(),
                total_tokens,
                self.trigger_total_tokens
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
        let mut all_messages: Vec<BaseMessage> = context.messages().to_vec();
        all_messages.extend_from_slice(&messages_to_add);
        let compressed_messages = match self
            .compress_until_target(
                &all_messages,
                context,
                None,
                None,
                self.keep_recent_messages as i64,
                false,
            )
            .await
        {
            Ok(c) => c,
            Err(e) => {
                // The rust trait signature returns ProcessResult (not Result), so a
                // model-call failure cannot propagate as Java throws. Log and pass
                // the original messages through (best-effort; Java would throw).
                // C-11: report the provider failure so the chain executor does
                // not record this as a successful no-op.
                context.record_error(&e);
                log::error!(
                    "[{}] compress_until_target failed during on_add_messages: {}",
                    self.processor_type(),
                    e
                );
                return ProcessResult::of_messages(None, messages_to_add);
            }
        };
        if compressed_messages == all_messages {
            return ProcessResult::of_messages(None, messages_to_add);
        }
        context.set_messages(compressed_messages);
        let event = ContextEvent {
            event_type: Some(self.processor_type().to_string()),
            messages_to_modify: range(0, all_messages.len() as i64 - 1),
        };
        ProcessResult::of_messages(Some(event), Vec::new())
    }

    fn trigger_get_context_window(
        &mut self,
        context: &dyn ProcessorContext,
        context_window: &ContextWindow,
    ) -> bool {
        self.count_context_window_tokens(
            Some(&context_window.system_messages),
            &context_window.context_messages,
            Some(&context_window.tools),
            context,
        ) > self.trigger_total_tokens
    }

    async fn on_get_context_window(
        &mut self,
        context: &mut dyn ProcessorContext,
        mut context_window: ContextWindow,
    ) -> ProcessResult {
        let total_tokens = self.count_context_window_tokens(
            Some(&context_window.system_messages),
            &context_window.context_messages,
            Some(&context_window.tools),
            context,
        );
        if total_tokens <= self.target_total_tokens {
            return ProcessResult::of_context_window(None, context_window);
        }

        let compressed_messages = match self
            .compress_until_target(
                &context_window.context_messages,
                context,
                Some(&context_window.system_messages),
                Some(&context_window.tools),
                0,
                false,
            )
            .await
        {
            Ok(c) => c,
            Err(e) => {
                log::error!(
                    "[{}] compress_until_target failed during on_get_context_window: {}",
                    self.processor_type(),
                    e
                );
                return ProcessResult::of_context_window(None, context_window);
            }
        };
        let original_context_len = context_window.context_messages.len();
        context_window.context_messages = compressed_messages.clone();
        context.set_messages(compressed_messages);
        let event = ContextEvent {
            event_type: Some(self.processor_type().to_string()),
            messages_to_modify: range(0, original_context_len as i64 - 1),
        };
        ProcessResult::of_context_window(Some(event), context_window)
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::processor::base::ProcessorContext;
    use crate::models::tool_call::ToolCall;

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

    fn memory_block(content: &str, level: Option<i32>) -> BaseMessage {
        let metadata = level.map(|l| {
            Value::Object({
                let mut m = serde_json::Map::new();
                m.insert(COMPRESS_LEVEL.into(), Value::from(l));
                m
            })
        });
        BaseMessage {
            role: "user".into(),
            content: Value::String(format!("{}\n{}", ROUND_LEVEL_FALLBACK_MARKER, content)),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata,
        }
    }

    /// Minimal ProcessorContext mock (no offload, no token counter -> estimate).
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

    fn small_config() -> RoundLevelCompressorConfig {
        RoundLevelCompressorConfig {
            trigger_total_tokens: 10,
            target_total_tokens: 8,
            keep_recent_messages: 0,
            compression_call_max_tokens: 100_000,
            first_pass_target_tokens: 5,
            second_pass_target_tokens: 4,
            third_pass_target_tokens: 3,
            truncate_head_ratio: 0.2,
            truncated_marker: "...[TRUNCATED]...".into(),
            compression_marker: ROUND_LEVEL_FALLBACK_MARKER.into(),
            model: None,
            model_name: String::new(),
        }
    }

    // ---------------------- config validation ----------------------

    #[test]
    fn config_default_validates() {
        assert!(RoundLevelCompressorConfig::default().validate().is_ok());
    }

    #[test]
    fn config_rejects_zero_trigger() {
        let mut c = RoundLevelCompressorConfig::default();
        c.trigger_total_tokens = 0;
        assert!(c.validate().is_err());
    }

    #[test]
    fn config_rejects_zero_target() {
        let mut c = RoundLevelCompressorConfig::default();
        c.target_total_tokens = 0;
        assert!(c.validate().is_err());
    }

    #[test]
    fn config_rejects_ratio_out_of_range() {
        let mut c = RoundLevelCompressorConfig::default();
        c.truncate_head_ratio = 0.0;
        assert!(c.validate().is_err());
        c.truncate_head_ratio = 1.0;
        assert!(c.validate().is_err());
        c.truncate_head_ratio = 0.5;
        assert!(c.validate().is_ok());
    }

    #[test]
    fn config_rejects_zero_pass_tokens() {
        let mut c = RoundLevelCompressorConfig::default();
        c.first_pass_target_tokens = 0;
        assert!(c.validate().is_err());
        c = RoundLevelCompressorConfig::default();
        c.second_pass_target_tokens = 0;
        assert!(c.validate().is_err());
        c = RoundLevelCompressorConfig::default();
        c.third_pass_target_tokens = 0;
        assert!(c.validate().is_err());
    }

    #[test]
    fn new_runs_validate() {
        let mut c = small_config();
        c.trigger_total_tokens = 0;
        assert!(RoundLevelCompressor::new(c).is_err());
        assert!(RoundLevelCompressor::new(small_config()).is_ok());
    }

    // ---------------------- trigger logic ----------------------

    #[test]
    fn trigger_add_messages_false_under_threshold() {
        let mut p = RoundLevelCompressor::new(small_config()).unwrap();
        // tiny message -> few tokens -> under trigger (10)
        let ctx = MockCtx {
            messages: vec![user_msg("hi")],
        };
        assert!(!p.trigger_add_messages(&ctx, &[]));
    }

    #[test]
    fn trigger_add_messages_true_over_threshold() {
        let mut p = RoundLevelCompressor::new(small_config()).unwrap();
        // 100 chars -> ~33 tokens > trigger (10)
        let big = "x".repeat(100);
        let ctx = MockCtx {
            messages: vec![user_msg(&big)],
        };
        assert!(p.trigger_add_messages(&ctx, &[]));
    }

    #[test]
    fn trigger_get_context_window_thresholds() {
        let mut p = RoundLevelCompressor::new(small_config()).unwrap();
        let small_window = ContextWindow {
            context_messages: vec![user_msg("hi")],
            ..Default::default()
        };
        let ctx = MockCtx { messages: vec![] };
        assert!(!p.trigger_get_context_window(&ctx, &small_window));
        let big = "x".repeat(100);
        let big_window = ContextWindow {
            context_messages: vec![user_msg(&big)],
            ..Default::default()
        };
        assert!(p.trigger_get_context_window(&ctx, &big_window));
    }

    // ---------------------- pure helpers ----------------------

    #[test]
    fn looks_like_ack_matches_exact() {
        assert!(looks_like_ack(&assistant_final(
            "Understood. I have recorded this compressed context."
        )));
        assert!(!looks_like_ack(&assistant_final("ok")));
        assert!(!looks_like_ack(&user_msg(
            "Understood. I have recorded this compressed context."
        )));
    }

    #[test]
    fn is_valid_blocks_payload_checks_shape() {
        assert!(is_valid_blocks_payload(&serde_json::json!({"blocks":[]})));
        assert!(is_valid_blocks_payload(
            &serde_json::json!({"blocks":[{"block_id":"b1","summary":"s"}]})
        ));
        assert!(!is_valid_blocks_payload(&serde_json::Value::Null));
        assert!(!is_valid_blocks_payload(
            &serde_json::json!({"not_blocks":1})
        ));
        assert!(!is_valid_blocks_payload(
            &serde_json::json!({"blocks":"notarray"})
        ));
    }

    #[test]
    fn range_inclusive_bounds() {
        assert_eq!(range(0, 3), vec![0, 1, 2, 3]);
        assert_eq!(range(2, 2), vec![2]);
        assert_eq!(range(0, -1), Vec::<i32>::new()); // empty when end<start
    }

    #[test]
    fn is_round_level_fallback_block_detects_marker() {
        let p = RoundLevelCompressor::new(small_config()).unwrap();
        assert!(p.is_round_level_fallback_block(&memory_block("anything", None)));
        assert!(!p.is_round_level_fallback_block(&user_msg("normal user text")));
        assert!(!p.is_round_level_fallback_block(&assistant_final("...")));
    }

    #[test]
    fn get_compress_level_from_metadata() {
        let p = RoundLevelCompressor::new(small_config()).unwrap();
        assert_eq!(p.get_compress_level(&memory_block("x", Some(3))), 3);
        assert_eq!(p.get_compress_level(&memory_block("x", None)), 1); // fallback block -> 1
        assert_eq!(p.get_compress_level(&user_msg("plain")), 0);
        // string-valued level
        let mut m = serde_json::Map::new();
        m.insert(COMPRESS_LEVEL.into(), Value::String("5".into()));
        assert_eq!(
            p.get_compress_level(&BaseMessage {
                role: "user".into(),
                content: Value::String("plain".into()),
                name: None,
                tool_call_id: None,
                tool_calls: None,
                reasoning_content: None,
                metadata: Some(Value::Object(m)),
            }),
            5
        );
    }

    #[test]
    fn build_head_tail_truncated_text_basic() {
        let p = RoundLevelCompressor::new(small_config()).unwrap();
        // kept_chars <= 0 -> marker only
        assert_eq!(
            p.build_head_tail_truncated_text("abc", 0),
            "...[TRUNCATED]..."
        );
        // Java: kept=5, ratio=0.2 -> head_chars=(int)(5*0.2)=1, tail_chars=4.
        // head="a", tail="ghij" -> "a\n...[TRUNCATED]...\nghij"
        let out = p.build_head_tail_truncated_text("abcdefghij", 5);
        assert!(out.contains("a\n"));
        assert!(out.contains("...[TRUNCATED]..."));
        assert!(out.contains("ghij"));
        assert_eq!(out, "a\n...[TRUNCATED]...\nghij".to_string());
        // kept=1, ratio=0.2 -> head_chars=(int)(1*0.2)=0, tail_chars=1 -> tail only
        let head_only = p.build_head_tail_truncated_text("abc", 1);
        assert_eq!(head_only, "c");
        // head_chars = (int)(1*0.2) = 0, tail_chars = 1 -> tail only
        assert_eq!(head_only, "c");
    }

    #[test]
    fn wrap_memory_block_format() {
        let p = RoundLevelCompressor::new(small_config()).unwrap();
        let s = p.wrap_memory_block("mysummary", "my_scope");
        assert!(s.starts_with(ROUND_LEVEL_FALLBACK_MARKER));
        assert!(s.contains("processor: RoundLevelCompressor"));
        assert!(s.contains("scope: my_scope"));
        assert!(s.contains("Summary:\nmysummary"));
    }

    #[test]
    fn build_memory_message_sets_level_metadata() {
        let p = RoundLevelCompressor::new(small_config()).unwrap();
        let target = CompressTarget {
            block_id: "b1".into(),
            scope: "completed_react".into(),
            start_idx: 0,
            end_idx: 1,
            messages: vec![user_msg("a"), assistant_final("b")],
            current_level: 0,
            next_level: 1,
            source_block_count: 1,
        };
        let m = p.build_memory_message("summary", &target);
        assert_eq!(m.role, "user");
        assert!(m.content_str().starts_with(ROUND_LEVEL_FALLBACK_MARKER));
        let meta = m.metadata.expect("metadata present");
        let obj = meta.as_object().expect("metadata object");
        assert_eq!(obj.get(COMPRESS_LEVEL).and_then(|v| v.as_i64()), Some(1));
    }

    #[test]
    fn protect_tool_call_boundary_no_tail_returns_end_minus_one_for_assistant_with_calls() {
        // messages[end_idx] is assistant with tool_calls and no tail tool messages
        let messages = vec![
            user_msg("q"),
            assistant_call("c1", "grep"),
            // end_idx = 1 (assistant with tool_calls), no tail tool message
        ];
        let end = RoundLevelCompressor::protect_tool_call_boundary(&messages, 0, 1);
        assert_eq!(end, 0);
    }

    #[test]
    fn protect_tool_call_boundary_with_tail_tool_keeps_call_in_block() {
        // assistant at index 1 issues c1; tail tool message for c1 at index 2
        let messages = vec![
            user_msg("q"),
            assistant_call("c1", "grep"),
            tool_result("c1", "r"),
        ];
        // If we try to end the block at index 1 (the assistant call), the tail
        // tool result references c1 -> protected_end_idx = 0 (drop the assistant call).
        let end = RoundLevelCompressor::protect_tool_call_boundary(&messages, 0, 1);
        assert_eq!(end, 0);
    }

    #[test]
    fn protect_tool_call_boundary_no_calls_returns_end() {
        let messages = vec![user_msg("q"), assistant_final("a")];
        let end = RoundLevelCompressor::protect_tool_call_boundary(&messages, 0, 1);
        assert_eq!(end, 1);
    }

    #[test]
    fn find_l0_block_end_completed_react() {
        let p = RoundLevelCompressor::new(small_config()).unwrap();
        let messages = vec![user_msg("q"), assistant_final("answer")];
        let l0 = p.find_l0_block_end(&messages, 0, 1);
        assert_eq!(l0.end_idx, 1);
        assert_eq!(l0.scope, "completed_react");
    }

    #[test]
    fn find_l0_block_end_ongoing_react_when_no_terminal_assistant() {
        let p = RoundLevelCompressor::new(small_config()).unwrap();
        // user -> assistant(with tool_call) -> tool result -> (no final assistant)
        let messages = vec![
            user_msg("q"),
            assistant_call("c1", "grep"),
            tool_result("c1", "r"),
        ];
        let l0 = p.find_l0_block_end(&messages, 0, 2);
        // lastNonRoundLevelIdx walks to 2; no terminal assistant without tool_calls
        assert_eq!(l0.end_idx, 2);
        assert_eq!(l0.scope, "ongoing_react");
    }

    #[test]
    fn find_l0_block_end_stops_at_round_level_block() {
        let p = RoundLevelCompressor::new(small_config()).unwrap();
        let messages = vec![
            user_msg("q"),
            memory_block("mem", None),
            assistant_final("a"),
        ];
        // start_idx=0; index 0 is user (non-fallback) -> lastNonRound=0; index 1 is fallback -> break
        let l0 = p.find_l0_block_end(&messages, 0, 2);
        assert_eq!(l0.end_idx, 0);
        assert_eq!(l0.scope, "ongoing_react");
    }

    #[test]
    fn find_round_level_block_end_includes_ack_assistants() {
        let p = RoundLevelCompressor::new(small_config()).unwrap();
        let ack = assistant_final("Understood. I have recorded this compressed context.");
        let messages = vec![
            memory_block("mem", None),
            ack,
            assistant_final("real answer"),
        ];
        // start=0; end+1=1 is ack assistant without tool_calls -> extend; end+1=2 is non-ack -> stop
        let end = p.find_round_level_block_end(&messages, 0, 2);
        assert_eq!(end, 1);
    }

    #[test]
    fn build_raw_targets_partitions_l0_blocks() {
        let p = RoundLevelCompressor::new(small_config()).unwrap();
        let messages = vec![
            user_msg("q1"),
            assistant_final("a1"),
            user_msg("q2"),
            assistant_final("a2"),
        ];
        let targets = p.build_raw_targets(&messages, 3);
        assert_eq!(targets.len(), 2);
        assert_eq!(targets[0].start_idx, 0);
        assert_eq!(targets[0].end_idx, 1);
        assert_eq!(targets[0].scope, "completed_react");
        assert_eq!(targets[1].start_idx, 2);
        assert_eq!(targets[1].end_idx, 3);
        assert_eq!(targets[1].current_level, 0);
        assert_eq!(targets[1].next_level, 1);
    }

    #[test]
    fn build_raw_targets_skips_round_level_blocks() {
        let p = RoundLevelCompressor::new(small_config()).unwrap();
        let messages = vec![
            memory_block("mem", None),
            user_msg("q"),
            assistant_final("a"),
        ];
        let targets = p.build_raw_targets(&messages, 2);
        // index 0 is a round-level block -> skipped; block_1 = [1,2]
        assert_eq!(targets.len(), 1);
        assert_eq!(targets[0].start_idx, 1);
        assert_eq!(targets[0].end_idx, 2);
        assert_eq!(targets[0].block_id, "block_1");
    }

    #[test]
    fn collect_round_level_memory_targets_groups_blocks() {
        let p = RoundLevelCompressor::new(small_config()).unwrap();
        let messages = vec![memory_block("m1", Some(1)), memory_block("m2", Some(1))];
        let targets = p.collect_round_level_memory_targets(&messages, 1);
        assert_eq!(targets.len(), 2);
        assert_eq!(targets[0].block_id, "memory_1");
        assert_eq!(targets[0].current_level, 1);
        assert_eq!(targets[0].next_level, 2);
        assert_eq!(targets[1].start_idx, 1);
    }

    #[test]
    fn resolve_effective_merge_levels_picks_level_with_two_or_more() {
        let p = RoundLevelCompressor::new(small_config()).unwrap();
        let targets = vec![
            CompressTarget {
                block_id: "memory_1".into(),
                scope: "x".into(),
                start_idx: 0,
                end_idx: 0,
                messages: vec![memory_block("m1", Some(1))],
                current_level: 1,
                next_level: 2,
                source_block_count: 1,
            },
            CompressTarget {
                block_id: "memory_2".into(),
                scope: "x".into(),
                start_idx: 1,
                end_idx: 1,
                messages: vec![memory_block("m2", Some(1))],
                current_level: 1,
                next_level: 2,
                source_block_count: 1,
            },
        ];
        let resolved = p.resolve_effective_merge_levels(&targets);
        assert_eq!(resolved.candidate_level, Some(1));
        assert_eq!(resolved.effective_levels.len(), 2);
    }

    #[test]
    fn resolve_effective_merge_levels_singletons_promote_then_no_candidate() {
        let p = RoundLevelCompressor::new(small_config()).unwrap();
        // One block at level 1, one at level 2 -> level-1 singleton promotes to 2,
        // then both at level 2 -> candidate = 2.
        let targets = vec![
            CompressTarget {
                block_id: "memory_1".into(),
                scope: "x".into(),
                start_idx: 0,
                end_idx: 0,
                messages: vec![memory_block("m1", Some(1))],
                current_level: 1,
                next_level: 2,
                source_block_count: 1,
            },
            CompressTarget {
                block_id: "memory_2".into(),
                scope: "x".into(),
                start_idx: 1,
                end_idx: 1,
                messages: vec![memory_block("m2", Some(2))],
                current_level: 2,
                next_level: 3,
                source_block_count: 1,
            },
        ];
        let resolved = p.resolve_effective_merge_levels(&targets);
        assert_eq!(resolved.candidate_level, Some(2));
        // both effective levels now 2
        assert!(resolved.effective_levels.iter().all(|(_, l)| *l == 2));
    }

    #[test]
    fn build_recursive_merge_targets_empty_when_fewer_than_two() {
        let p = RoundLevelCompressor::new(small_config()).unwrap();
        let messages = vec![memory_block("m1", Some(1))];
        assert!(p.build_recursive_merge_targets(&messages, 0).is_empty());
    }

    #[test]
    fn build_recursive_merge_targets_merges_adjacent() {
        let p = RoundLevelCompressor::new(small_config()).unwrap();
        let messages = vec![memory_block("m1", Some(1)), memory_block("m2", Some(1))];
        let merged = p.build_recursive_merge_targets(&messages, 1);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].start_idx, 0);
        assert_eq!(merged[0].end_idx, 1);
        assert_eq!(merged[0].current_level, 1);
        assert_eq!(merged[0].next_level, 2);
        assert_eq!(merged[0].source_block_count, 2);
        assert_eq!(merged[0].block_id, "merge_1_1");
    }

    #[test]
    fn build_aggressive_targets_prefers_raw_then_memory() {
        let p = RoundLevelCompressor::new(small_config()).unwrap();
        // raw targets exist (L0 blocks) -> returned
        let messages = vec![user_msg("q"), assistant_final("a")];
        let t = p.build_aggressive_targets(&messages, 1);
        assert_eq!(t.len(), 1);
        assert_eq!(t[0].block_id, "block_1");

        // no raw targets (only round-level memory blocks) -> memory targets
        let messages2 = vec![memory_block("m1", Some(1))];
        let t2 = p.build_aggressive_targets(&messages2, 0);
        assert_eq!(t2.len(), 1);
        assert_eq!(t2[0].block_id, "memory_1");
    }

    // ---------------------- JSON parse -> rebuild ----------------------

    #[test]
    fn build_json_replacements_extracts_blocks() {
        let p = RoundLevelCompressor::new(small_config()).unwrap();
        let ctx = MockCtx { messages: vec![] };
        // Target messages are large; summary is small -> has compression benefit.
        let big_content = "x".repeat(300);
        let targets = vec![CompressTarget {
            block_id: "block_1".into(),
            scope: "completed_react".into(),
            start_idx: 0,
            end_idx: 1,
            messages: vec![user_msg(&big_content), assistant_final(&big_content)],
            current_level: 0,
            next_level: 1,
            source_block_count: 1,
        }];
        let parsed = serde_json::json!({
            "blocks": [{"block_id": "block_1", "summary": "tiny summary"}]
        });
        let replacements = p.build_json_replacements(&ctx, &targets, &parsed);
        assert_eq!(replacements.len(), 1);
        assert_eq!(replacements[0].start_idx, 0);
        assert_eq!(replacements[0].end_idx, 1);
        assert_eq!(replacements[0].replacement_messages.len(), 1);
        // The replacement is a memory block with compress_level=1
        let m = &replacements[0].replacement_messages[0];
        assert_eq!(m.role, "user");
        assert!(m.content_str().starts_with(ROUND_LEVEL_FALLBACK_MARKER));
    }

    #[test]
    fn build_json_replacements_skips_when_no_benefit() {
        let p = RoundLevelCompressor::new(small_config()).unwrap();
        let ctx = MockCtx { messages: vec![] };
        // Target is tiny; summary is large -> no benefit -> skipped.
        let targets = vec![CompressTarget {
            block_id: "block_1".into(),
            scope: "completed_react".into(),
            start_idx: 0,
            end_idx: 0,
            messages: vec![user_msg("a")],
            current_level: 0,
            next_level: 1,
            source_block_count: 1,
        }];
        let big_summary = "y".repeat(300);
        let parsed = serde_json::json!({
            "blocks": [{"block_id": "block_1", "summary": big_summary}]
        });
        let replacements = p.build_json_replacements(&ctx, &targets, &parsed);
        assert!(replacements.is_empty());
    }

    #[test]
    fn build_json_replacements_invalid_payload_empty() {
        let p = RoundLevelCompressor::new(small_config()).unwrap();
        let ctx = MockCtx { messages: vec![] };
        let targets = vec![CompressTarget {
            block_id: "block_1".into(),
            scope: "x".into(),
            start_idx: 0,
            end_idx: 0,
            messages: vec![user_msg("a")],
            current_level: 0,
            next_level: 1,
            source_block_count: 1,
        }];
        assert!(p
            .build_json_replacements(&ctx, &targets, &Value::Null)
            .is_empty());
        assert!(p
            .build_json_replacements(&ctx, &targets, &serde_json::json!({"blocks": "nope"}))
            .is_empty());
    }

    #[test]
    fn apply_replacements_swaps_ranges_right_to_left() {
        let messages = vec![
            user_msg("a"),
            user_msg("b"),
            user_msg("c"),
            user_msg("d"),
            user_msg("e"),
        ];
        let replacements = vec![
            Replacement {
                start_idx: 0,
                end_idx: 0,
                replacement_messages: vec![user_msg("X")],
            },
            Replacement {
                start_idx: 3,
                end_idx: 4,
                replacement_messages: vec![user_msg("Y")],
            },
        ];
        let out = apply_replacements(&messages, &replacements);
        // X replaces [0,0]; Y replaces [3,4]
        assert_eq!(out.len(), 4);
        assert_eq!(out[0].content_str(), "X");
        assert_eq!(out[1].content_str(), "b");
        assert_eq!(out[2].content_str(), "c");
        assert_eq!(out[3].content_str(), "Y");
    }

    // ---------------------- non-LLM pipeline branches ----------------------

    #[tokio::test]
    async fn on_add_messages_passes_through_under_budget() {
        let mut p = RoundLevelCompressor::new(RoundLevelCompressorConfig {
            trigger_total_tokens: 10_000,
            target_total_tokens: 10_000,
            ..small_config()
        })
        .unwrap();
        let ctx = MockCtx {
            messages: vec![user_msg("hi")],
        };
        // Under budget -> pass-through
        let _ = ctx; // borrow moved into the call below
        let mut ctx = MockCtx {
            messages: vec![user_msg("hi")],
        };
        let result = p.on_add_messages(&mut ctx, vec![user_msg("new")]).await;
        assert!(result.event.is_none());
        assert_eq!(result.messages.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn on_add_messages_truncates_when_over_budget_no_model() {
        // No model configured -> all LLM phases skip -> falls to truncate_to_target.
        let mut p = RoundLevelCompressor::new(small_config()).unwrap();
        // 200 chars -> ~66 tokens > target (8)
        let big = "x".repeat(200);
        let mut ctx = MockCtx {
            messages: vec![user_msg(&big), assistant_final(&big)],
        };
        let result = p.on_add_messages(&mut ctx, vec![]).await;
        // compressed != all -> event set, no messages passed through
        assert!(result.event.is_some());
        let ev = result.event.unwrap();
        assert_eq!(ev.event_type.as_deref(), Some("RoundLevelCompressor"));
        assert_eq!(ev.messages_to_modify.len(), 2); // range(0, 1) = [0,1]
                                                    // context mutated to a single truncated message
        assert_eq!(ctx.messages.len(), 1);
        assert!(ctx.messages[0]
            .content_str()
            .starts_with(ROUND_LEVEL_FALLBACK_MARKER));
        // returned messages is empty (Java List.of())
        assert!(result.messages.unwrap().is_empty());
    }

    #[tokio::test]
    async fn on_get_context_window_truncates_when_over_budget_no_model() {
        let mut p = RoundLevelCompressor::new(small_config()).unwrap();
        let big = "x".repeat(200);
        let window = ContextWindow {
            system_messages: vec![],
            context_messages: vec![user_msg(&big), assistant_final(&big)],
            tools: vec![],
            statistic: Default::default(),
        };
        let mut ctx = MockCtx { messages: vec![] };
        let result = p.on_get_context_window(&mut ctx, window).await;
        assert!(result.event.is_some());
        let win = result.context_window.unwrap();
        assert_eq!(win.context_messages.len(), 1);
        assert!(win.context_messages[0]
            .content_str()
            .starts_with(ROUND_LEVEL_FALLBACK_MARKER));
        // context also mutated
        assert_eq!(ctx.messages.len(), 1);
    }

    #[tokio::test]
    async fn on_get_context_window_passes_through_under_budget() {
        let mut p = RoundLevelCompressor::new(RoundLevelCompressorConfig {
            trigger_total_tokens: 10_000,
            target_total_tokens: 10_000,
            ..small_config()
        })
        .unwrap();
        let window = ContextWindow {
            context_messages: vec![user_msg("hi")],
            ..Default::default()
        };
        let mut ctx = MockCtx { messages: vec![] };
        let result = p.on_get_context_window(&mut ctx, window).await;
        assert!(result.event.is_none());
        assert_eq!(result.context_window.unwrap().context_messages.len(), 1);
    }

    // ---------------------- LLM-dependent (ignored) ----------------------

    // The full LLM pipeline (phases 1-3) requires a live Model whose invoke
    // output we cannot easily mock. The non-LLM branches above cover the
    // truncation fallback and all pure helpers; this test is a placeholder for
    // an integration test against a real model endpoint.
    #[tokio::test]
    #[ignore = "requires a live Model endpoint; cannot mock Model::invoke in-unit"]
    async fn llm_pipeline_integration_placeholder() {
        // To exercise: build a RoundLevelCompressorConfig with `model: Some(Arc<Model>)`
        // pointing at a real client, craft an over-budget context, and assert that
        // on_get_context_window returns a window whose token count <= target.
    }

    // ---------------------- serialize_tool / count_tools_tokens ----------------------

    #[test]
    fn count_tools_tokens_best_effort_sums_estimates() {
        use crate::tools::tool_info::ToolInfo;
        let tool = ToolInfo::new(
            "grep",
            "search files",
            serde_json::json!({"type": "object", "properties": {}}),
        );
        let tokens = count_tools_tokens_best_effort(&[tool]);
        assert!(tokens > 0);
    }

    #[test]
    fn serialize_tool_returns_json_string() {
        use crate::tools::tool_info::ToolInfo;
        let tool = ToolInfo::new(
            "t",
            "d",
            serde_json::json!({"type":"object","properties":{}}),
        );
        let s = serialize_tool(&tool);
        assert!(s.contains("t"));
    }
}
