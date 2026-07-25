use serde::{Deserialize, Serialize};

use crate::foundation::llm::base_model_info::BaseModelInfo;

/// Provider + connection-info wrapper (mirrors java `ModelConfig` record).
///
/// Distinct from [`crate::foundation::llm::Model`] (the orchestrator struct)
/// — this `ModelConfig` is the lightweight dataclass that bundles a provider
/// name (e.g. `"OpenAI"`, `"DashScope"`) with a [`BaseModelInfo`] describing
/// how to reach the provider. Java declares it as a `record`, so rust
/// derives `PartialEq` and the two fields are `pub`.
///
/// Mirrors Python's `ModelConfig` dataclass.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ModelConfig {
    /// Provider name (java `modelProvider`). serde default produces `""`
    /// when absent so `ModelConfig::default()` is well-defined even though
    /// the java record has no no-arg constructor.
    #[serde(default)]
    pub model_provider: String,

    /// Connection info (java `modelInfo`). Defaults to
    /// [`BaseModelInfo::default`] (mirrors the java record's compact
    /// constructor `this(modelProvider, new BaseModelInfo())`).
    #[serde(default)]
    pub model_info: BaseModelInfo,
}

impl ModelConfig {
    /// Construct a `ModelConfig` with the given provider and default model
    /// info (mirrors the java record's convenience constructor
    /// `ModelConfig(String modelProvider)`).
    pub fn new(model_provider: &str) -> Self {
        Self {
            model_provider: model_provider.to_string(),
            model_info: BaseModelInfo::default(),
        }
    }

    /// Construct a `ModelConfig` with both provider and connection info.
    pub fn with_info(model_provider: &str, model_info: BaseModelInfo) -> Self {
        Self {
            model_provider: model_provider.to_string(),
            model_info,
        }
    }
}

impl Default for ModelConfig {
    /// Mirrors `ModelConfig::new("")` for `Default` derivation parity (the
    /// java record has no no-arg constructor; rust provides one so struct
    /// literals and `serde_json::from_str("{}")` agree).
    fn default() -> Self {
        Self::new("")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_defaults_model_info() {
        let cfg = ModelConfig::new("OpenAI");
        assert_eq!(cfg.model_provider, "OpenAI");
        // model_info is a fresh BaseModelInfo with java defaults.
        assert_eq!(cfg.model_info, BaseModelInfo::default());
        assert_eq!(cfg.model_info.timeout, 60);
        assert!(cfg.model_info.verify_ssl);
    }

    #[test]
    fn with_info_roundtrip() {
        let info = BaseModelInfo::with_provider("sk-1", None, "gpt-4");
        let cfg = ModelConfig::with_info("DashScope", info.clone());
        assert_eq!(cfg.model_provider, "DashScope");
        assert_eq!(cfg.model_info.api_key, "sk-1");
        assert_eq!(cfg.model_info.model_name, "gpt-4");
    }

    #[test]
    fn serde_roundtrip_preserves_provider_and_info() {
        let info = BaseModelInfo {
            api_key: "k".to_string(),
            api_base: Some("https://api.x".to_string()),
            model_name: "qwen".to_string(),
            temperature: 0.8,
            top_p: 0.1,
            streaming: true,
            timeout: 90,
            verify_ssl: false,
            ssl_cert: None,
            headers: serde_json::json!({"h": "v"}),
            extra_fields: serde_json::json!({"extra": "field"}),
        };
        let cfg = ModelConfig::with_info("OpenAI", info);
        let json = serde_json::to_string(&cfg).unwrap();
        let back: ModelConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(cfg, back);
    }

    #[test]
    fn serde_default_from_empty_object_matches_default() {
        let from_empty: ModelConfig = serde_json::from_str("{}").unwrap();
        assert_eq!(from_empty, ModelConfig::default());
        assert_eq!(from_empty.model_provider, "");
    }

    #[test]
    fn serde_emits_model_provider_and_model_info_keys() {
        let cfg = ModelConfig::new("OpenAI");
        let json = serde_json::to_string(&cfg).unwrap();
        assert!(json.contains("\"model_provider\""), "{}", json);
        assert!(json.contains("\"model_info\""), "{}", json);
    }
}
