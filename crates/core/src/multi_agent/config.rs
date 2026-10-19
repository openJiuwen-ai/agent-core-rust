//! Agent-team runtime configuration.
//!
//! Mirrors Python `openjiuwen.core.multi_agent.config.TeamConfig`
//! (`multi_agent/config.py`): a mutable runtime parameter bag handed to a team
//! at construction. Python's model is a pydantic `BaseModel` with
//! `model_config = {"extra": "allow"}` plus three chained setters; Rust keeps
//! it plain data with public fields, maps `extra="allow"` onto a flattened
//! `HashMap` (unknown keys survive a round trip instead of being rejected),
//! and expresses the chainers as self-consuming builders.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Python field defaults (`multi_agent/config.py:26-38`).
const DEFAULT_MAX_AGENTS: i64 = 10;
const DEFAULT_MAX_CONCURRENT_MESSAGES: i64 = 100;
const DEFAULT_MESSAGE_TIMEOUT: f64 = 30.0;

fn default_max_agents() -> i64 {
    DEFAULT_MAX_AGENTS
}

fn default_max_concurrent_messages() -> i64 {
    DEFAULT_MAX_CONCURRENT_MESSAGES
}

fn default_message_timeout() -> f64 {
    DEFAULT_MESSAGE_TIMEOUT
}

/// Mutable runtime parameters for an agent team (Python `TeamConfig`).
///
/// Python's class is *not* frozen: the team holds one instance and reads its
/// fields throughout the run, so Rust models them as public fields rather than
/// accessors.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TeamConfig {
    /// Maximum number of agents allowed in the team (Python `max_agents`).
    #[serde(default = "default_max_agents")]
    pub max_agents: i64,
    /// Maximum concurrent message processing (Python
    /// `max_concurrent_messages`).
    #[serde(default = "default_max_concurrent_messages")]
    pub max_concurrent_messages: i64,
    /// Message processing timeout, in seconds (Python `message_timeout`).
    #[serde(default = "default_message_timeout")]
    pub message_timeout: f64,
    /// Python `extra="allow"`: keys the model does not declare are carried
    /// verbatim (per-team knobs hang off the config in downstream code).
    #[serde(flatten)]
    pub extra: HashMap<String, Value>,
}

impl TeamConfig {
    pub fn new() -> Self {
        Self::default()
    }

    /// Python `configure_max_agents` (`multi_agent/config.py:41`) - chains in
    /// Python by mutating and returning `self`; Rust returns `Self`.
    pub fn configure_max_agents(mut self, max_agents: i64) -> Self {
        self.max_agents = max_agents;
        self
    }

    /// Python `configure_timeout` (`multi_agent/config.py:54`).
    pub fn configure_timeout(mut self, timeout: f64) -> Self {
        self.message_timeout = timeout;
        self
    }

    /// Python `configure_concurrency` (`multi_agent/config.py:66`).
    pub fn configure_concurrency(mut self, max_concurrent: i64) -> Self {
        self.max_concurrent_messages = max_concurrent;
        self
    }
}

impl Default for TeamConfig {
    fn default() -> Self {
        Self {
            max_agents: DEFAULT_MAX_AGENTS,
            max_concurrent_messages: DEFAULT_MAX_CONCURRENT_MESSAGES,
            message_timeout: DEFAULT_MESSAGE_TIMEOUT,
            extra: HashMap::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn defaults_match_python_field_defaults() {
        let cfg = TeamConfig::new();
        assert_eq!(cfg.max_agents, 10);
        assert_eq!(cfg.max_concurrent_messages, 100);
        assert_eq!(cfg.message_timeout, 30.0);
        assert!(cfg.extra.is_empty());
        assert_eq!(cfg, TeamConfig::default());
    }

    #[test]
    fn configure_chainers_set_their_fields() {
        let cfg = TeamConfig::new()
            .configure_max_agents(4)
            .configure_timeout(1.5)
            .configure_concurrency(7);
        assert_eq!(cfg.max_agents, 4);
        assert_eq!(cfg.message_timeout, 1.5);
        assert_eq!(cfg.max_concurrent_messages, 7);
    }

    /// `extra="allow"`: an unknown key deserializes into `extra` and survives
    /// the round trip (Python's pydantic model keeps it too).
    #[test]
    fn unknown_keys_round_trip_through_extra() {
        let cfg: TeamConfig =
            serde_json::from_value(json!({"max_agents": 2, "custom_knob": "on"})).unwrap();
        assert_eq!(cfg.max_agents, 2);
        assert_eq!(cfg.extra.get("custom_knob"), Some(&json!("on")));
        // Declared fields stay at their defaults when absent from the wire.
        assert_eq!(cfg.max_concurrent_messages, 100);
        assert_eq!(cfg.message_timeout, 30.0);

        let back = serde_json::to_value(&cfg).unwrap();
        assert_eq!(back["max_agents"], 2);
        assert_eq!(back["custom_knob"], "on");
    }

    #[test]
    fn empty_object_deserializes_to_defaults() {
        let cfg: TeamConfig = serde_json::from_value(json!({})).unwrap();
        assert_eq!(cfg, TeamConfig::new());
    }
}
