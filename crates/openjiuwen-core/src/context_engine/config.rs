use serde::{Deserialize, Serialize};

/// Context engine configuration.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ContextEngineConfig {
    #[serde(default = "default_max_messages")]
    pub max_context_message_num: u32,
    #[serde(default = "default_window_rounds")]
    pub default_window_round_num: u32,
    #[serde(default)]
    pub enable_reload: bool,
    #[serde(default)]
    pub enable_kv_cache_release: bool,
}

fn default_max_messages() -> u32 { 200 }
fn default_window_rounds() -> u32 { 10 }

impl ContextEngineConfig {
    pub fn new() -> Self {
        Self {
            max_context_message_num: default_max_messages(),
            default_window_round_num: default_window_rounds(),
            enable_reload: false,
            enable_kv_cache_release: false,
        }
    }
}

impl Default for ContextEngineConfig {
    fn default() -> Self {
        Self::new()
    }
}
