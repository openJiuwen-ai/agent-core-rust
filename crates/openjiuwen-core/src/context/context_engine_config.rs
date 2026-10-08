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
    /// Java `ContextEngineConfig` uses `Integer` (nullable "no cap"); an explicit
    /// JSON `null` therefore means "use the default cap", not a parse error.
    #[serde(
        default = "default_max_messages",
        deserialize_with = "null_to_max_messages_default"
    )]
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
    /// Whether to enable the Python-compatible tiktoken counter flag (mirrors
    /// Java `ContextEngineConfig.isTiktokenCounterEnabled`,
    /// `@JsonProperty("enable_tiktoken_counter")`). Rust has no tiktoken binding
    /// (`SimpleTokenCounter` is a char-heuristic estimator), so this is a serde
    /// parity flag today - it round-trips through config JSON without being
    /// dropped, and gates a future tiktoken-backed counter when one is wired.
    #[serde(default)]
    pub enable_tiktoken_counter: bool,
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

fn default_max_messages() -> u32 {
    200
}

/// Tolerate an explicit JSON `null` for `max_context_message_num` — Java's
/// Jackson serializes the unset `Integer` builder field as null, and a parse
/// error here would silently drop the whole config (including
/// `default_window_round_num`). Null falls back to the default cap, NOT 0
/// (a 0 cap would drain the whole message buffer).
fn null_to_max_messages_default<'de, D>(deserializer: D) -> Result<u32, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = Option::<u32>::deserialize(deserializer)?;
    Ok(value.unwrap_or_else(default_max_messages))
}
fn default_window_rounds_opt() -> Option<u32> {
    Some(10)
}

impl ContextEngineConfig {
    pub fn new() -> Self {
        Self {
            max_context_message_num: default_max_messages(),
            default_window_round_num: default_window_rounds_opt(),
            default_window_message_num: None,
            enable_reload: false,
            enable_kv_cache_release: false,
            enable_tiktoken_counter: false,
            context_window_tokens: None,
            model_name: None,
            model_context_window_tokens: None,
        }
    }

    /// Validate configuration constraints, mirroring Java `ContextEngineConfig.validate()`
    /// / Python Pydantic `Field(gt=0)` rules. Returns `Err(message)` on the first
    /// violation (same `greater_than` message shape as Java's
    /// `IllegalArgumentException`). Java's `maxContextMessageNum` is `Integer`
    /// (nullable); rust `max_context_message_num` is `u32` (always set), so it
    /// is checked unconditionally — a caller explicitly setting it to `0` is a
    /// violation. The three `Option<u32>` fields are only checked when `Some`.
    pub fn validate(&self) -> Result<(), String> {
        if self.max_context_message_num == 0 {
            return Err(format!(
                "Input should be greater than 0 [type=greater_than, input_value={}, input_type=int]",
                self.max_context_message_num
            ));
        }
        for (name, val) in [
            (
                "default_window_message_num",
                self.default_window_message_num,
            ),
            ("default_window_round_num", self.default_window_round_num),
            ("context_window_tokens", self.context_window_tokens),
        ] {
            if let Some(v) = val {
                if v == 0 {
                    return Err(format!(
                        "Input should be greater than 0 [type=greater_than, input_value={}, input_type=int]",
                        v
                    ));
                }
            }
            let _ = name; // keep field name in scope for future richer messages
        }
        Ok(())
    }
}

impl Default for ContextEngineConfig {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_validate_accepts_default() {
        // Default config: max=200, round=Some(10), others None — all valid.
        assert!(ContextEngineConfig::default().validate().is_ok());
    }

    #[test]
    fn config_validate_rejects_zero_max_context_message_num() {
        let mut cfg = ContextEngineConfig::default();
        cfg.max_context_message_num = 0;
        let err = cfg.validate().unwrap_err();
        assert!(
            err.contains("greater_than") && err.contains("input_value=0"),
            "expected greater_than error for 0, got: {}",
            err
        );
    }

    #[test]
    fn config_validate_rejects_zero_optional_fields() {
        // Each Option<u32> field set to Some(0) should be rejected.
        let mut cfg = ContextEngineConfig::default();
        cfg.default_window_message_num = Some(0);
        assert!(cfg.validate().is_err());

        let mut cfg = ContextEngineConfig::default();
        cfg.default_window_round_num = Some(0);
        assert!(cfg.validate().is_err());

        let mut cfg = ContextEngineConfig::default();
        cfg.context_window_tokens = Some(0);
        assert!(cfg.validate().is_err());
    }

    #[test]
    fn config_validate_accepts_positive_optionals() {
        let mut cfg = ContextEngineConfig::default();
        cfg.default_window_message_num = Some(20);
        cfg.default_window_round_num = Some(5);
        cfg.context_window_tokens = Some(8192);
        assert!(cfg.validate().is_ok());
    }

    #[test]
    fn config_validate_accepts_none_optionals() {
        // None = "no truncation by that dimension" — valid, not a violation.
        let cfg = ContextEngineConfig {
            default_window_message_num: None,
            default_window_round_num: None,
            context_window_tokens: None,
            ..ContextEngineConfig::default()
        };
        assert!(cfg.validate().is_ok());
    }

    #[test]
    fn config_enable_tiktoken_counter_serde_roundtrip() {
        // Java `@JsonProperty("enable_tiktoken_counter")` field round-trips
        // without being dropped (serde parity - rust has no tiktoken impl, so
        // the flag is stored but not yet acted on).
        let json = r#"{"max_context_message_num":100,"enable_tiktoken_counter":true}"#;
        let cfg: ContextEngineConfig = serde_json::from_str(json).unwrap();
        assert!(cfg.enable_tiktoken_counter);
        let back = serde_json::to_string(&cfg).unwrap();
        assert!(back.contains("\"enable_tiktoken_counter\":true"));
        // default = false
        assert!(!ContextEngineConfig::default().enable_tiktoken_counter);
    }
}
