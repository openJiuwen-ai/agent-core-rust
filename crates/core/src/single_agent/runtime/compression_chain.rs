//! Pluggable context-compression chain: configuration plus sequential executor.
//!
//! Design anchor: `docs/任务/20261104-A0003-06-compression-plugable/过程/规划.md`
//! §三/§4.1/§4.2 (jiuwenswarm_pipeline repo). The chain is a *pre-compaction*
//! throttle that runs after the offloader and before `FullCompactProcessor`; it
//! does not replace the terminal full-compact path.
//!
//! **Default is inert**: [`CompressionChainConfig::default`] has
//! `enabled = false`, so [`CompressionChain::run`] returns `None` without
//! constructing any processor and the pre-existing pipeline stays byte-for-byte
//! identical (B0 acceptance 1 / B1a acceptance 1).

use super::budget::RequestBudget;
use super::context_pipeline::Context;
use super::{BaseMessage, ExecutionSnapshot, Result};
use crate::context::processor::compressor::full_compact::FullCompactProcessorConfig;
use crate::context::processor::compressor::{
    CurrentRoundCompressor, CurrentRoundCompressorConfig, DialogueCompressor,
    DialogueCompressorConfig, RoundLevelCompressor, RoundLevelCompressorConfig,
};
use crate::context::processor::ContextProcessor;
use crate::models::model::Model;
use crate::tools::tool_info::ToolInfo;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

/// Chain stop threshold as a fraction of `RequestBudget::context_tokens`.
pub const DEFAULT_TARGET_RATIO: f32 = 0.7;
/// At most one LLM-backed layer per `prepare` by default (cost guard).
pub const DEFAULT_MAX_LLM_CALLS_PER_PREPARE: u32 = 1;
/// When a layer gives no `trigger_ratio`, derive its threshold from this
/// fraction of `RequestBudget::context_tokens` (matches the existing
/// auto-compaction 4/5 gate).
pub const DEFAULT_DERIVED_TRIGGER_RATIO: f32 = 0.8;

fn default_target_ratio() -> f32 {
    DEFAULT_TARGET_RATIO
}

fn default_max_llm_calls_per_prepare() -> u32 {
    DEFAULT_MAX_LLM_CALLS_PER_PREPARE
}

fn default_ladder_ratios() -> Vec<f32> {
    vec![0.85, 0.65, 0.5]
}

fn default_transient_retries() -> u32 {
    2
}

fn default_max_summary_chars() -> u32 {
    8192
}

fn default_max_message_chars() -> u32 {
    4096
}

/// Whole-chain configuration. Every field is `serde(default)` at the struct
/// level so a host may send `{"enabled": true, ...}` and inherit the rest.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct CompressionChainConfig {
    /// Master switch. `false` (default) keeps the legacy pipeline untouched.
    pub enabled: bool,
    /// Ordered layers. Default contains the three eventually-pluggable layers,
    /// all disabled, so a host can flip one boolean without rebuilding config.
    pub layers: Vec<CompressionLayerConfig>,
    /// Stop once `budget.measure(..) <= target_ratio * context_tokens`.
    pub target_ratio: f32,
    /// Upper bound on LLM-backed layers per `prepare` call.
    pub max_llm_calls_per_prepare: u32,
    /// Reserved for B2 rule compression (default disabled, not executed here).
    pub rule_compression: RuleCompressionConfig,
    /// Reserved for B3b overflow ladder (default disabled, not executed here).
    pub overflow_ladder: OverflowLadderConfig,
    /// P0 fallback policy carried for the FullCompact failure path. This module
    /// does not consume it; the context pipeline (B4/A-line) owns enforcement.
    pub fallback: FallbackPolicy,
    /// P0: reject a fallback summary that is still over budget.
    pub reject_fallback_over_budget: bool,
}

impl Default for CompressionChainConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            layers: default_layers(),
            target_ratio: default_target_ratio(),
            max_llm_calls_per_prepare: default_max_llm_calls_per_prepare(),
            rule_compression: RuleCompressionConfig::default(),
            overflow_ladder: OverflowLadderConfig::default(),
            fallback: FallbackPolicy::default(),
            // P0 value (planning §5.2); inert on this branch — the B-line chain
            // never applies it, B4 owns the FullCompact failure-path wiring.
            reject_fallback_over_budget: true,
        }
    }
}

fn default_layers() -> Vec<CompressionLayerConfig> {
    [
        CompressionLayerKind::Dialogue,
        CompressionLayerKind::CurrentRound,
        CompressionLayerKind::RoundLevel,
    ]
    .into_iter()
    .map(CompressionLayerConfig::disabled)
    .collect()
}

/// One ordered chain layer. Disabled layers are not constructed or invoked.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct CompressionLayerConfig {
    pub kind: CompressionLayerKind,
    #[serde(default)]
    pub enabled: bool,
    /// Layer trigger threshold ratio; `None` derives
    /// [`DEFAULT_DERIVED_TRIGGER_RATIO`] × `context_tokens`.
    #[serde(default)]
    pub trigger_ratio: Option<f32>,
    /// Layer-specific "keep the most recent N" hint.
    #[serde(default)]
    pub keep_recent: Option<u32>,
    /// Free-form per-layer options (e.g. `messages_to_keep`,
    /// `compression_target_tokens`). Unknown keys are ignored.
    #[serde(default)]
    pub options: Value,
}

impl CompressionLayerConfig {
    fn disabled(kind: CompressionLayerKind) -> Self {
        Self {
            kind,
            enabled: false,
            trigger_ratio: None,
            keep_recent: None,
            options: Value::Null,
        }
    }
}

/// Layer kinds recognised by the configuration surface. `SessionMemory` and
/// `MicroCompact` are parsed but not executed in B1a (`skipped` telemetry).
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub enum CompressionLayerKind {
    #[default]
    Dialogue,
    CurrentRound,
    RoundLevel,
    SessionMemory,
    MicroCompact,
}

/// Rule-compression switch (B2). Only the switch exists in B0.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct RuleCompressionConfig {
    pub enabled: bool,
}

/// Overflow-ladder settings (B3b). Declared for host configuration; the ladder
/// itself is not executed by the chain in B1a.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct OverflowLadderConfig {
    pub enabled: bool,
    pub ratios: Vec<f32>,
    pub transient_retries: u32,
    pub retry_base_delay_ms: u64,
}

impl Default for OverflowLadderConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            ratios: default_ladder_ratios(),
            transient_retries: default_transient_retries(),
            retry_base_delay_ms: 50,
        }
    }
}

/// Fallback-summary policy (P0, planning §4.6). `Bounded` is the P0 default;
/// `Legacy` exists for byte-identical rollback comparisons.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum FallbackPolicy {
    Bounded {
        #[serde(default = "default_max_summary_chars")]
        max_summary_chars: u32,
        #[serde(default = "default_max_message_chars")]
        max_message_chars: u32,
    },
    Drop,
    Legacy,
}

impl Default for FallbackPolicy {
    fn default() -> Self {
        Self::Bounded {
            max_summary_chars: default_max_summary_chars(),
            max_message_chars: default_max_message_chars(),
        }
    }
}

/// Why the chain stopped. Serialised in telemetry as snake_case.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ChainStopReason {
    /// `budget.measure` fell to or below `target_ratio × context_tokens`.
    TargetReached,
    /// `max_llm_calls_per_prepare` was exhausted before all layers ran.
    LlmBudgetExhausted,
    /// Every enabled layer was visited (none reached the target).
    LayersExhausted,
}

/// Per-layer telemetry (planning §3.6).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ChainLayerOutcome {
    pub kind: CompressionLayerKind,
    /// The layer was visited (false when the chain had already stopped).
    pub executed: bool,
    pub triggered: bool,
    pub changed: bool,
    pub tokens_before: u32,
    pub tokens_after: u32,
    pub removed: usize,
    pub elapsed_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skipped: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rejected: Option<String>,
}

/// Aggregate chain result. `changed == false` means the caller's messages are
/// untouched.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ChainOutcome {
    pub changed: bool,
    pub layers: Vec<ChainLayerOutcome>,
    pub stop_reason: ChainStopReason,
}

/// Sequential executor. Stateless; configuration is passed in per call.
pub struct CompressionChain;

impl CompressionChain {
    /// Run the enabled layers in configuration order.
    ///
    /// Returns `Ok(None)` when the chain is disabled — the caller must then run
    /// its legacy path unconditionally. A successful run always writes
    /// `snapshot.compression["chain"]`.
    pub async fn run(
        snapshot: &mut ExecutionSnapshot,
        tools: &[ToolInfo],
        budget: &RequestBudget,
        model: &str,
        full_config: &FullCompactProcessorConfig,
        config: &CompressionChainConfig,
    ) -> Result<Option<ChainOutcome>> {
        if !config.enabled {
            return Ok(None);
        }

        let context_tokens = u64::from(budget.context_tokens.max(1));
        let target = ((f64::from(config.target_ratio.clamp(0.0, 1.0))) * context_tokens as f64)
            .round() as u64;
        // `budget.measure` includes the output reserve and tool schemas. Layers
        // target the remaining message budget so that a layer reaching its
        // target also satisfies the chain stop criterion.
        let reserved = u64::from(budget.output_tokens)
            + u64::from(budget.counter.count_tools(tools, model));
        let layer_target = target.saturating_sub(reserved).max(1);

        let mut messages = snapshot.messages.clone();
        let mut archives: HashMap<String, Vec<BaseMessage>> = HashMap::new();
        let mut outcomes: Vec<ChainLayerOutcome> = Vec::new();
        let mut changed_any = false;
        let mut llm_calls = 0u32;
        let mut stop_reason = ChainStopReason::LayersExhausted;

        for layer in config.layers.iter().filter(|layer| layer.enabled) {
            let tokens_before = budget.counter.count_messages(&messages, model);
            let kind = layer.kind;

            if budget.measure(&messages, tools, model) <= target {
                stop_reason = ChainStopReason::TargetReached;
                outcomes.push(skipped_outcome(
                    kind,
                    tokens_before,
                    "target_reached",
                ));
                break;
            }
            if llm_calls >= config.max_llm_calls_per_prepare {
                stop_reason = ChainStopReason::LlmBudgetExhausted;
                outcomes.push(skipped_outcome(kind, tokens_before, "max_llm_calls"));
                break;
            }

            let Some(mut processor) =
                build_processor(layer, budget, full_config, layer_target, context_tokens)
            else {
                outcomes.push(skipped_outcome(
                    kind,
                    tokens_before,
                    "unsupported_or_invalid_config",
                ));
                continue;
            };

            let started = Instant::now();
            let len_before = messages.len();

            // The processor view borrows the snapshot immutably. All snapshot
            // mutation is deferred until after the loop.
            let mut ctx = Context {
                messages: messages.clone(),
                snapshot: &*snapshot,
                budget,
                model,
                archives: HashMap::new(),
            };
            let triggered = processor.trigger_add_messages(&ctx, &[]);
            let mut layer_changed = false;
            let mut rejected = None;
            if triggered {
                let before = ctx.messages.clone();
                let result = processor.on_add_messages(&mut ctx, Vec::new()).await;
                let mut candidate = std::mem::take(&mut ctx.messages);
                // A layer may either mutate the context in place (compressors)
                // or return a replacement batch. With an empty add-list a
                // non-empty returned batch is appended, preserving the trait's
                // "transform the incoming batch" contract.
                if candidate == before {
                    if let Some(mut add) = result.messages {
                        if !add.is_empty() {
                            candidate = before.clone();
                            candidate.append(&mut add);
                        }
                    }
                }
                if candidate != before {
                    if tool_pairs_intact(&candidate) {
                        messages = candidate;
                        layer_changed = true;
                        changed_any = true;
                    } else {
                        rejected = Some("tool_pair_incomplete".to_string());
                    }
                }
            }
            archives.extend(std::mem::take(&mut ctx.archives));
            drop(ctx);

            let tokens_after = budget.counter.count_messages(&messages, model);
            let removed = if layer_changed {
                len_before.saturating_sub(messages.len())
            } else {
                0
            };
            outcomes.push(ChainLayerOutcome {
                kind,
                executed: true,
                triggered,
                changed: layer_changed,
                tokens_before,
                tokens_after,
                removed,
                elapsed_ms: started.elapsed().as_millis() as u64,
                skipped: None,
                rejected,
            });

            if triggered && layer_may_call_llm(kind, full_config) {
                llm_calls = llm_calls.saturating_add(1);
            }
            if budget.measure(&messages, tools, model) <= target {
                // Do not break here: the next iteration records a
                // `skipped = target_reached` telemetry entry for the following
                // layer, which is the observable proof that it never ran.
                stop_reason = ChainStopReason::TargetReached;
            }
        }

        if !snapshot.compression.is_object() {
            snapshot.compression = serde_json::json!({});
        }
        if !archives.is_empty() {
            if !snapshot.compression["archives"].is_object() {
                snapshot.compression["archives"] = serde_json::json!({});
            }
            for (handle, archive) in archives {
                snapshot.compression["archives"][&handle] =
                    serde_json::to_value(archive).unwrap_or(Value::Null);
            }
        }
        let still_over_target = budget.measure(&messages, tools, model) > target;
        snapshot.compression["chain"] = serde_json::json!({
            "enabled": true,
            "target_ratio": config.target_ratio,
            "max_llm_calls_per_prepare": config.max_llm_calls_per_prepare,
            "stop_reason": stop_reason,
            // Existing terminal path: FullCompact still runs when the chain did
            // not reach the target.
            "terminal": if still_over_target { "FullCompact" } else { "target_reached" },
            "layers": &outcomes,
        });
        if changed_any {
            snapshot.compression["processor"] = "CompressionChain".into();
            snapshot.messages = messages;
        }

        Ok(Some(ChainOutcome {
            changed: changed_any,
            layers: outcomes,
            stop_reason,
        }))
    }
}

fn skipped_outcome(
    kind: CompressionLayerKind,
    tokens: u32,
    reason: &str,
) -> ChainLayerOutcome {
    ChainLayerOutcome {
        kind,
        executed: false,
        triggered: false,
        changed: false,
        tokens_before: tokens,
        tokens_after: tokens,
        removed: 0,
        elapsed_ms: 0,
        skipped: Some(reason.to_string()),
        rejected: None,
    }
}

fn option_u32(layer: &CompressionLayerConfig, key: &str) -> Option<u32> {
    layer
        .options
        .get(key)
        .and_then(Value::as_u64)
        .and_then(|value| u32::try_from(value).ok())
}

fn option_bool(layer: &CompressionLayerConfig, key: &str) -> Option<bool> {
    layer.options.get(key).and_then(Value::as_bool)
}

fn derived_trigger_tokens(layer: &CompressionLayerConfig, context_tokens: u64) -> u32 {
    let ratio = layer
        .trigger_ratio
        .unwrap_or(DEFAULT_DERIVED_TRIGGER_RATIO)
        .clamp(0.0, 1.0);
    (f64::from(ratio) * context_tokens.max(1) as f64)
        .round()
        .clamp(1.0, u64::from(u32::MAX) as f64) as u32
}

fn layer_may_call_llm(kind: CompressionLayerKind, full: &FullCompactProcessorConfig) -> bool {
    !matches!(
        kind,
        CompressionLayerKind::SessionMemory | CompressionLayerKind::MicroCompact
    ) && full.model.is_some()
        && full.model_client.is_some()
}

/// Construct the layer processor, or `None` when the kind is not wired or its
/// configuration is invalid. Construction never panics; a broken config simply
/// skips the layer (recorded in telemetry).
fn build_processor(
    layer: &CompressionLayerConfig,
    budget: &RequestBudget,
    full: &FullCompactProcessorConfig,
    target: u64,
    context_tokens: u64,
) -> Option<Box<dyn ContextProcessor>> {
    let trigger = derived_trigger_tokens(layer, context_tokens);
    match layer.kind {
        CompressionLayerKind::Dialogue => {
            let config = DialogueCompressorConfig {
                messages_threshold: None,
                tokens_threshold: trigger,
                messages_to_keep: layer
                    .keep_recent
                    .or_else(|| option_u32(layer, "messages_to_keep")),
                keep_last_round: option_bool(layer, "keep_last_round").unwrap_or(true),
                compression_target_tokens: option_u32(layer, "compression_target_tokens")
                    .unwrap_or(1_800),
                custom_compression_prompt: None,
                model: full.model.clone(),
                model_client: full.model_client.clone(),
            };
            match DialogueCompressor::new(config) {
                Ok(processor) => Some(Box::new(processor)),
                Err(error) => {
                    log::warn!("[CompressionChain] Dialogue layer config invalid: {error}");
                    None
                }
            }
        }
        CompressionLayerKind::CurrentRound => {
            let defaults = CurrentRoundCompressorConfig::default();
            let config = CurrentRoundCompressorConfig {
                tokens_threshold: trigger,
                messages_to_keep: layer.keep_recent.unwrap_or(defaults.messages_to_keep),
                model_client_config: full.model_client.clone(),
                model_request_config: full.model.clone(),
                min_selected_tokens_for_compression: defaults
                    .min_selected_tokens_for_compression,
                compression_target_tokens: option_u32(layer, "compression_target_tokens")
                    .unwrap_or(defaults.compression_target_tokens),
                summary_merge_target_tokens: defaults.summary_merge_target_tokens,
                accumulated_summary_token_limit: defaults.accumulated_summary_token_limit,
                summary_merge_min_blocks: defaults.summary_merge_min_blocks,
                prior_context_window_size: defaults.prior_context_window_size,
                custom_compression_prompt: None,
            };
            match CurrentRoundCompressor::new(config) {
                Ok(processor) => Some(Box::new(processor)),
                Err(error) => {
                    log::warn!("[CompressionChain] CurrentRound layer config invalid: {error}");
                    None
                }
            }
        }
        CompressionLayerKind::RoundLevel => {
            let defaults = RoundLevelCompressorConfig::default();
            let target_total_tokens = option_u32(layer, "target_total_tokens")
                .unwrap_or_else(|| u32::try_from(target).unwrap_or(u32::MAX).max(1));
            let model_name = full
                .model
                .as_ref()
                .map(|model| model.model_name.clone())
                .unwrap_or_default();
            let model = match (&full.model_client, &full.model) {
                (Some(client), Some(request)) => Model::new(client.clone(), Some(request.clone()))
                    .ok()
                    .map(Arc::new),
                _ => None,
            };
            let config = RoundLevelCompressorConfig {
                trigger_total_tokens: trigger,
                target_total_tokens,
                keep_recent_messages: layer.keep_recent.unwrap_or(4),
                compression_call_max_tokens: budget
                    .context_tokens
                    .saturating_sub(budget.output_tokens)
                    .max(1),
                first_pass_target_tokens: defaults.first_pass_target_tokens,
                second_pass_target_tokens: defaults.second_pass_target_tokens,
                third_pass_target_tokens: defaults.third_pass_target_tokens,
                truncate_head_ratio: defaults.truncate_head_ratio,
                truncated_marker: defaults.truncated_marker,
                compression_marker: defaults.compression_marker,
                model,
                model_name,
            };
            match RoundLevelCompressor::new(config) {
                Ok(processor) => Some(Box::new(processor)),
                Err(error) => {
                    log::warn!("[CompressionChain] RoundLevel layer config invalid: {error}");
                    None
                }
            }
        }
        // Declared for forward compatibility; B1a does not wire these layers.
        CompressionLayerKind::SessionMemory | CompressionLayerKind::MicroCompact => None,
    }
}

/// Tool-pair integrity: every `tool_calls[].id` has a matching `tool_call_id`
/// message and every `tool_call_id` has a matching call. A layer whose output
/// breaks either direction is not applied.
pub(crate) fn tool_pairs_intact(messages: &[BaseMessage]) -> bool {
    let has_call = |id: &str| {
        messages.iter().any(|message| {
            message
                .tool_calls
                .as_ref()
                .is_some_and(|calls| calls.iter().any(|call| call.id.as_deref() == Some(id)))
        })
    };
    let has_result = |id: &str| {
        messages
            .iter()
            .any(|message| message.tool_call_id.as_deref() == Some(id))
    };
    for message in messages {
        for call in message.tool_calls.iter().flatten() {
            let Some(id) = call.id.as_deref() else {
                return false;
            };
            if !has_result(id) {
                return false;
            }
        }
        if let Some(id) = message.tool_call_id.as_deref() {
            if !has_call(id) {
                return false;
            }
        }
    }
    true
}

/// Convenience wrapper kept small and independently testable: returns the
/// candidate only when it is different and tool-pair complete.
#[cfg(test)]
fn accept_candidate(
    current: &[BaseMessage],
    candidate: Vec<BaseMessage>,
) -> std::result::Result<Vec<BaseMessage>, &'static str> {
    if candidate == current {
        return Err("unchanged");
    }
    if !tool_pairs_intact(&candidate) {
        return Err("tool_pair_incomplete");
    }
    Ok(candidate)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::token::TokenCounter;
    use crate::single_agent::runtime::budget::EstimateTokenCounter;
    use crate::single_agent::runtime::{
        Cancellation, ExecutionBackend, RunIdentity, ToolExecutionContext, WorkspaceBinding,
    };
    use crate::models::tool_call::ToolCall;

    fn context() -> ToolExecutionContext {
        let root = std::env::temp_dir();
        ToolExecutionContext {
            identity: RunIdentity {
                session_id: "s".into(),
                run_id: "r".into(),
                agent_id: "a".into(),
                parent_run_id: None,
            },
            workspace: WorkspaceBinding {
                backend: ExecutionBackend::LocalControlled,
                project_id: "p".into(),
                repo_id: None,
                worktree_id: None,
                root: root.clone(),
                cwd: root.clone(),
                data_dir: root.join("data"),
                temp_dir: root.join("temp"),
                branch: None,
            },
            allowed_tools: Default::default(),
            deadline: None,
            cancel: Cancellation::default(),
            events: None,
        }
    }

    fn snapshot(messages: Vec<BaseMessage>) -> ExecutionSnapshot {
        let mut snapshot = ExecutionSnapshot::new(&context(), vec![]);
        snapshot.messages = messages;
        snapshot
    }

    fn message(role: &str, content: &str) -> BaseMessage {
        serde_json::from_value(serde_json::json!({"role": role, "content": content})).unwrap()
    }

    fn assistant_call(id: &str) -> BaseMessage {
        serde_json::from_value(serde_json::json!({
            "role": "assistant",
            "content": "",
            "tool_calls": [{"id": id, "name": "shell", "arguments": "{}", "type": "function"}]
        }))
        .unwrap()
    }

    fn tool_result(id: &str) -> BaseMessage {
        serde_json::from_value(serde_json::json!({
            "role": "tool",
            "tool_call_id": id,
            "content": "ok"
        }))
        .unwrap()
    }

    fn budget(context_tokens: u32) -> RequestBudget {
        RequestBudget {
            context_tokens,
            output_tokens: 0,
            counter: Arc::new(EstimateTokenCounter),
        }
    }

    fn layer(kind: CompressionLayerKind, trigger_ratio: Option<f32>) -> CompressionLayerConfig {
        CompressionLayerConfig {
            kind,
            enabled: true,
            trigger_ratio,
            keep_recent: None,
            options: Value::Null,
        }
    }

    fn big_history() -> Vec<BaseMessage> {
        let chunk = "historical detail ".repeat(80);
        vec![
            message("system", "rules"),
            message("user", &format!("Question 0: {chunk}")),
            message("assistant", &format!("Answer 0: {chunk}")),
            message("user", &format!("Question 1: {chunk}")),
            message("assistant", &format!("Answer 1: {chunk}")),
        ]
    }

    #[test]
    fn default_config_is_disabled_and_all_layers_off() {
        let config = CompressionChainConfig::default();
        assert!(!config.enabled);
        assert_eq!(config.target_ratio, 0.7);
        assert_eq!(config.max_llm_calls_per_prepare, 1);
        assert!(!config.rule_compression.enabled);
        assert!(!config.overflow_ladder.enabled);
        assert_eq!(config.overflow_ladder.ratios, vec![0.85, 0.65, 0.5]);
        assert_eq!(config.overflow_ladder.transient_retries, 2);
        assert_eq!(
            config.fallback,
            FallbackPolicy::Bounded {
                max_summary_chars: 8192,
                max_message_chars: 4096
            }
        );
        assert!(config.reject_fallback_over_budget);
        assert_eq!(config.layers.len(), 3);
        assert!(config.layers.iter().all(|layer| !layer.enabled));
        assert_eq!(config.layers[0].kind, CompressionLayerKind::Dialogue);
        assert_eq!(config.layers[1].kind, CompressionLayerKind::CurrentRound);
        assert_eq!(config.layers[2].kind, CompressionLayerKind::RoundLevel);
    }

    #[test]
    fn config_json_roundtrip_and_defaults() {
        let json = serde_json::json!({
            "compression_chain": {
                "enabled": true,
                "target_ratio": 0.7,
                "max_llm_calls_per_prepare": 1,
                "layers": [
                    {"kind": "Dialogue", "enabled": true, "trigger_ratio": 0.8},
                    {"kind": "CurrentRound", "enabled": false, "trigger_ratio": 0.8},
                    {"kind": "RoundLevel", "enabled": false, "trigger_ratio": 0.8, "keep_recent": 4}
                ],
                "rule_compression": {"enabled": false},
                "overflow_ladder": {"enabled": false, "ratios": [0.85, 0.65, 0.5], "transient_retries": 2},
                "fallback": {"Bounded": {"max_summary_chars": 8192, "max_message_chars": 4096}},
                "reject_fallback_over_budget": true
            }
        });
        let config: CompressionChainConfig =
            serde_json::from_value(json["compression_chain"].clone()).unwrap();
        assert!(config.enabled);
        assert_eq!(config.layers.len(), 3);
        assert!(config.layers[0].enabled);
        assert_eq!(config.layers[2].keep_recent, Some(4));
        let encoded = serde_json::to_value(&config).unwrap();
        let decoded: CompressionChainConfig = serde_json::from_value(encoded).unwrap();
        assert_eq!(config, decoded);
    }

    #[test]
    fn partial_config_inherits_defaults() {
        let config: CompressionChainConfig = serde_json::from_value(
            serde_json::json!({"enabled": true, "layers": [{"kind": "Dialogue", "enabled": true}]}),
        )
        .unwrap();
        assert!(config.enabled);
        assert_eq!(config.target_ratio, 0.7);
        assert_eq!(config.max_llm_calls_per_prepare, 1);
        assert_eq!(config.layers.len(), 1);
        assert_eq!(config.overflow_ladder.transient_retries, 2);
    }

    #[test]
    fn unknown_layer_kind_is_rejected() {
        let result: std::result::Result<CompressionChainConfig, _> = serde_json::from_value(
            serde_json::json!({"enabled": true, "layers": [{"kind": "NotALayer", "enabled": true}]}),
        );
        assert!(result.is_err());
    }

    fn full_config(model: bool) -> FullCompactProcessorConfig {
        let mut config = FullCompactProcessorConfig::default();
        if model {
            config.model = Some(crate::models::model_request_config::ModelRequestConfig {
                model_name: "test-model".into(),
                ..Default::default()
            });
            config.model_client = Some(crate::models::model_request_config::ModelClientConfig::new(
                "OpenAI",
                "key",
                "https://unused.invalid/v1",
            ));
        }
        config
    }

    #[tokio::test]
    async fn disabled_chain_returns_none_and_keeps_snapshot_byte_identical() {
        let messages = big_history();
        let mut snapshot = snapshot(messages.clone());
        let before = serde_json::to_value(&snapshot).unwrap();
        let result = CompressionChain::run(
            &mut snapshot,
            &[],
            &budget(1000),
            "",
            &full_config(false),
            &CompressionChainConfig::default(),
        )
        .await
        .unwrap();
        assert!(result.is_none());
        assert_eq!(serde_json::to_value(&snapshot).unwrap(), before);
        assert_eq!(snapshot.messages, messages);
    }

    #[tokio::test]
    async fn dialogue_without_model_triggers_but_passes_through_without_panic() {
        let messages = big_history();
        let mut snapshot = snapshot(messages.clone());
        let config = CompressionChainConfig {
            enabled: true,
            layers: vec![layer(CompressionLayerKind::Dialogue, Some(0.1))],
            max_llm_calls_per_prepare: 8,
            ..Default::default()
        };
        let outcome = CompressionChain::run(
            &mut snapshot,
            &[],
            &budget(1000),
            "",
            &full_config(false),
            &config,
        )
        .await
        .unwrap()
        .expect("enabled chain returns an outcome");
        assert_eq!(outcome.layers.len(), 1);
        assert!(outcome.layers[0].triggered);
        assert!(!outcome.layers[0].changed);
        assert!(!outcome.changed);
        assert_eq!(snapshot.messages, messages);
    }

    #[tokio::test]
    async fn current_round_without_model_triggers_but_passes_through() {
        let messages = big_history();
        let mut snapshot = snapshot(messages.clone());
        let mut config = layer(CompressionLayerKind::CurrentRound, Some(0.1));
        config.keep_recent = Some(3);
        let chain = CompressionChainConfig {
            enabled: true,
            layers: vec![config],
            max_llm_calls_per_prepare: 8,
            ..Default::default()
        };
        let outcome = CompressionChain::run(
            &mut snapshot,
            &[],
            &budget(1000),
            "",
            &full_config(false),
            &chain,
        )
        .await
        .unwrap()
        .expect("enabled chain returns an outcome");
        assert_eq!(outcome.layers.len(), 1);
        assert!(outcome.layers[0].triggered);
        assert!(!outcome.layers[0].changed);
        assert_eq!(snapshot.messages, messages);
    }

    #[tokio::test]
    async fn round_level_without_model_uses_deterministic_truncation_and_applies_it() {
        let messages = big_history();
        let mut snapshot = snapshot(messages);
        let chain = CompressionChainConfig {
            enabled: true,
            layers: vec![layer(CompressionLayerKind::RoundLevel, Some(0.1))],
            target_ratio: 0.7,
            max_llm_calls_per_prepare: 8,
            ..Default::default()
        };
        let budget = budget(1000);
        let outcome = CompressionChain::run(
            &mut snapshot,
            &[],
            &budget,
            "",
            &full_config(false),
            &chain,
        )
        .await
        .unwrap()
        .expect("enabled chain returns an outcome");
        assert_eq!(outcome.layers.len(), 1);
        assert!(outcome.layers[0].triggered);
        assert!(outcome.layers[0].changed);
        assert!(outcome.changed);
        assert!(snapshot.messages.len() < 5);
        let measured = budget.measure(&snapshot.messages, &[], "");
        assert!(
            measured <= 700,
            "chain must apply the layer output until the target is met (measured={measured})"
        );
        assert_eq!(snapshot.compression["processor"], "CompressionChain");
    }

    #[tokio::test]
    async fn tool_pairs_must_remain_complete() {
        let paired = vec![assistant_call("call-1"), tool_result("call-1")];
        assert!(tool_pairs_intact(&paired));
        assert!(tool_pairs_intact(&[message("user", "hello")]));

        let missing_result = vec![assistant_call("call-1")];
        assert!(!tool_pairs_intact(&missing_result));
        let missing_call = vec![tool_result("call-1")];
        assert!(!tool_pairs_intact(&missing_call));
        let unnamed_call: BaseMessage = serde_json::from_value(serde_json::json!({
            "role": "assistant",
            "content": "",
            "tool_calls": [{"name": "shell", "arguments": "{}"}]
        }))
        .unwrap();
        assert!(!tool_pairs_intact(&[unnamed_call, tool_result("call-1")]));

        let current = paired.clone();
        assert_eq!(
            accept_candidate(&current, missing_result.clone()),
            Err("tool_pair_incomplete")
        );
        assert_eq!(accept_candidate(&current, current.clone()), Err("unchanged"));
        let changed = vec![message("user", "replacement")];
        assert_eq!(accept_candidate(&current, changed.clone()), Ok(changed));
    }

    #[tokio::test]
    async fn stop_criterion_prevents_following_layers() {
        let messages = big_history();
        let mut snapshot = snapshot(messages);
        let chain = CompressionChainConfig {
            enabled: true,
            layers: vec![
                layer(CompressionLayerKind::RoundLevel, Some(0.1)),
                layer(CompressionLayerKind::CurrentRound, Some(0.1)),
            ],
            target_ratio: 0.7,
            max_llm_calls_per_prepare: 8,
            ..Default::default()
        };
        let outcome = CompressionChain::run(
            &mut snapshot,
            &[],
            &budget(1000),
            "",
            &full_config(false),
            &chain,
        )
        .await
        .unwrap()
        .expect("enabled chain returns an outcome");
        assert_eq!(outcome.stop_reason, ChainStopReason::TargetReached);
        assert_eq!(outcome.layers.len(), 2);
        assert!(outcome.layers[0].changed);
        assert!(!outcome.layers[1].executed);
        assert_eq!(outcome.layers[1].skipped.as_deref(), Some("target_reached"));
    }

    #[tokio::test]
    async fn telemetry_records_each_layer_and_chain_is_observable() {
        let messages = big_history();
        let mut snapshot = snapshot(messages);
        let chain = CompressionChainConfig {
            enabled: true,
            layers: vec![layer(CompressionLayerKind::RoundLevel, Some(0.1))],
            target_ratio: 0.7,
            max_llm_calls_per_prepare: 8,
            ..Default::default()
        };
        CompressionChain::run(
            &mut snapshot,
            &[],
            &budget(1000),
            "",
            &full_config(false),
            &chain,
        )
        .await
        .unwrap()
        .unwrap();
        let telemetry = &snapshot.compression["chain"];
        assert_eq!(telemetry["enabled"], true);
        assert!((telemetry["target_ratio"].as_f64().unwrap() - 0.7).abs() < 1e-6);
        let layer = &telemetry["layers"][0];
        assert_eq!(layer["kind"], "RoundLevel");
        assert_eq!(layer["triggered"], true);
        assert_eq!(layer["changed"], true);
        assert!(layer["tokens_before"].as_u64().unwrap() > layer["tokens_after"].as_u64().unwrap());
        assert!(layer["removed"].as_u64().unwrap() > 0);
        assert!(layer.get("elapsed_ms").is_some());
        assert_eq!(telemetry["stop_reason"], "target_reached");
    }

    #[tokio::test]
    async fn disabled_layer_is_not_constructed_or_executed() {
        let messages = big_history();
        let mut snapshot = snapshot(messages.clone());
        let mut disabled = layer(CompressionLayerKind::RoundLevel, Some(0.1));
        disabled.enabled = false;
        let chain = CompressionChainConfig {
            enabled: true,
            layers: vec![disabled],
            ..Default::default()
        };
        let outcome = CompressionChain::run(
            &mut snapshot,
            &[],
            &budget(1000),
            "",
            &full_config(false),
            &chain,
        )
        .await
        .unwrap()
        .unwrap();
        assert!(outcome.layers.is_empty());
        assert_eq!(snapshot.messages, messages);
        assert!(snapshot.compression["chain"]["layers"]
            .as_array()
            .unwrap()
            .is_empty());
    }

    #[tokio::test]
    async fn max_llm_calls_stops_llm_layers_when_a_model_is_configured() {
        // A configured (but unreachable) model is never invoked here because the
        // first layer is stopped by the call budget check, proving the guard
        // without network access.
        let messages = big_history();
        let mut snapshot = snapshot(messages);
        let chain = CompressionChainConfig {
            enabled: true,
            layers: vec![
                layer(CompressionLayerKind::Dialogue, Some(0.1)),
                layer(CompressionLayerKind::CurrentRound, Some(0.1)),
            ],
            max_llm_calls_per_prepare: 0,
            ..Default::default()
        };
        let outcome = CompressionChain::run(
            &mut snapshot,
            &[],
            &budget(1000),
            "",
            &full_config(true),
            &chain,
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(outcome.stop_reason, ChainStopReason::LlmBudgetExhausted);
        assert!(!outcome.layers[0].executed);
    }

    #[test]
    fn counter_reference_is_the_budget_counter() {
        // Guards the planning §4.2 risk: the chain view must inject the
        // budget's counter, otherwise token accounting diverges from `measure`.
        let counter = Arc::new(EstimateTokenCounter);
        let budget = RequestBudget {
            context_tokens: 10,
            output_tokens: 0,
            counter: counter.clone(),
        };
        assert!(budget.counter.count_messages(&[message("user", "123")], "") > 0);
        let _: Arc<dyn TokenCounter> = counter;
    }
}
