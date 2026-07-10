use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Context engine configuration.
///
/// Mirrors Java `ContextEngineConfig`. Fields the context-window/compress paths
/// read (`default_window_message_num`, `context_window_tokens`, `model_name`,
/// `model_context_window_tokens`) are `Option` because Java `null` has semantic
/// meaning ("no truncation by that dimension" / "use builtin model map").
/// `default_window_round_num` is likewise `Option` (null = no round-based slice).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ContextEngineConfig {
    #[serde(default = "default_max_messages")]
    pub max_context_message_num: u32,
    #[serde(default = "default_window_rounds_opt")]
    pub default_window_round_num: Option<u32>,
    /// Default context-window message budget (null = no message-window slice).
    #[serde(default)]
    pub default_window_message_num: Option<u32>,
    #[serde(default)]
    pub enable_reload: bool,
    #[serde(default)]
    pub enable_kv_cache_release: bool,
    /// Fallback context-window token budget for `resolveContextMax` (telemetry).
    #[serde(default)]
    pub context_window_tokens: Option<u32>,
    /// Default model name for `resolveContextModelName` (telemetry).
    #[serde(default)]
    pub model_name: Option<String>,
    /// Per-model context-window token map for `resolveContextMax` (telemetry).
    #[serde(default)]
    pub model_context_window_tokens: Option<HashMap<String, u32>>,
}

fn default_max_messages() -> u32 { 200 }
fn default_window_rounds_opt() -> Option<u32> { Some(10) }

impl ContextEngineConfig {
    pub fn new() -> Self {
        Self {
            max_context_message_num: default_max_messages(),
            default_window_round_num: default_window_rounds_opt(),
            default_window_message_num: None,
            enable_reload: false,
            enable_kv_cache_release: false,
            context_window_tokens: None,
            model_name: None,
            model_context_window_tokens: None,
        }
    }
}

impl Default for ContextEngineConfig {
    fn default() -> Self {
        Self::new()
    }
}
