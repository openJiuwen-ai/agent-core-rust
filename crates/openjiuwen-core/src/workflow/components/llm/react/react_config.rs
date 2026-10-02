//! `react/react_config.py` — `ReActAgentCompConfig`.
//!
//! Python's class is `pass` (react_config.py:8-10, "May add workflow-specific
//! configurations later"): it inherits every field of `ReActAgentConfig` and
//! adds neither field nor behaviour.

use serde::{Deserialize, Serialize};

use crate::single_agent::react_agent_config::ReActAgentConfig;

/// Python `ReActAgentCompConfig` (react_config.py:8) — a pydantic subclass of
/// `ReActAgentConfig` whose body is `pass`.
///
/// # Divergence (documented)
///
/// Rust has no inheritance, so the subclass is a newtype over the parent.
/// `#[serde(transparent)]` keeps the JSON shape identical to the parent's
/// (pydantic serialises the inherited fields only — the subclass contributes
/// no key of its own), while the distinct Rust type preserves the Python
/// `isinstance(config, ReActAgentCompConfig)` distinction that the component
/// signatures read.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ReActAgentCompConfig(pub ReActAgentConfig);

impl ReActAgentCompConfig {
    /// Wrap a [`ReActAgentConfig`] — the only constructor shape the Python
    /// subclass allows beyond the inherited keyword form.
    pub fn new(config: ReActAgentConfig) -> Self {
        Self(config)
    }

    /// The inherited config (`self` under Python's inheritance).
    pub fn config(&self) -> &ReActAgentConfig {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The subclass adds no field (`pass`), so its JSON is the parent's —
    /// `#[serde(transparent)]` keeps that true in Rust.
    #[test]
    fn serde_shape_is_the_parents() {
        let inner = ReActAgentConfig {
            model_name: "qwen-plus".to_string(),
            model_provider: "SiliconFlow".to_string(),
            max_iterations: 5,
            ..Default::default()
        };
        let comp = ReActAgentCompConfig::new(inner.clone());
        assert_eq!(
            serde_json::to_value(&comp).unwrap(),
            serde_json::to_value(&inner).unwrap()
        );
        // And the parent's JSON deserializes straight back into the subclass.
        let back: ReActAgentCompConfig =
            serde_json::from_value(serde_json::to_value(&inner).unwrap()).unwrap();
        assert_eq!(back.0.model_name, "qwen-plus");
        assert_eq!(back.0.max_iterations, 5);
    }

    /// `Default` is the parent's default, wrap-for-wrap.
    #[test]
    fn default_wraps_the_parent_default() {
        let comp = ReActAgentCompConfig::default();
        assert_eq!(comp.0.model_provider, "openai");
        assert_eq!(comp.0.max_iterations, 5);
        assert_eq!(comp.config().model_name, "");
    }
}
