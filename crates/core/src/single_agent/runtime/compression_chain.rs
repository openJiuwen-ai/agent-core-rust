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
use super::{ExecutionSnapshot, Result};
use crate::context::processor::compressor::full_compact::FullCompactProcessorConfig;
use crate::tools::tool_info::ToolInfo;
use serde::{Deserialize, Serialize};
use serde_json::Value;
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

/// Sequential executor. B0 ships the frozen configuration surface and a
/// placeholder: the real executor lands with B1a.
pub struct CompressionChain;

impl CompressionChain {
    /// B0 placeholder — always returns `None`; B1a replaces this body with the
    /// sequential layer executor.
    pub async fn run(
        _snapshot: &mut ExecutionSnapshot,
        _tools: &[ToolInfo],
        _budget: &RequestBudget,
        _model: &str,
        _full_config: &FullCompactProcessorConfig,
        _config: &CompressionChainConfig,
    ) -> Result<Option<ChainOutcome>> {
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::message::BaseMessage;
    use crate::single_agent::runtime::budget::EstimateTokenCounter;
    use crate::single_agent::runtime::{
        Cancellation, ExecutionBackend, RunIdentity, ToolExecutionContext, WorkspaceBinding,
    };
    use std::sync::Arc;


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
}
