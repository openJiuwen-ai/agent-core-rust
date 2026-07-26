//! Legacy reasoner configuration composing the sub-module configs. Mirrors
//! Java `com.openjiuwen.core.controller.legacy.config.ReasonerConfig` (lombok
//! `@Data @Builder` with `@Builder.Default` initializers; itself a mirror of
//! Python's `ReasonerConfig` dataclass).
//!
//! Composes [`IntentDetectionConfig`], [`PlannerConfig`],
//! [`ProactiveIdentifierConfig`], [`ReflectorConfig`] plus `enable_metrics`,
//! `enable_logging`, and free-form `metadata`.

use serde_json::Value;

use super::{
    IntentDetectionConfig, PlannerConfig, ProactiveIdentifierConfig, ReflectorConfig,
};

/// Legacy reasoner configuration. All fields default to the Java
/// `@Builder.Default` values; [`Default`] is implemented manually so the
/// composed sub-config defaults (e.g. `IntentDetectionConfig.default_class`)
/// are preserved by `..Default::default()`.
#[derive(Debug, Clone, PartialEq)]
pub struct ReasonerConfig {
    pub intent_detection: IntentDetectionConfig,
    pub planner: PlannerConfig,
    pub proactive_identifier: ProactiveIdentifierConfig,
    pub reflector: ReflectorConfig,
    /// Whether metrics collection is enabled (Java default `true`).
    pub enable_metrics: bool,
    /// Whether logging is enabled (Java default `true`).
    pub enable_logging: bool,
    /// Free-form metadata map (Java default empty `LinkedHashMap`).
    pub metadata: serde_json::Map<String, Value>,
}

impl ReasonerConfig {
    /// Construct with Java `@Builder.Default` values.
    pub fn new() -> Self {
        Self {
            intent_detection: IntentDetectionConfig::new(),
            planner: PlannerConfig::new(),
            proactive_identifier: ProactiveIdentifierConfig::new(),
            reflector: ReflectorConfig::new(),
            enable_metrics: true,
            enable_logging: true,
            metadata: serde_json::Map::new(),
        }
    }
}

impl Default for ReasonerConfig {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_java() {
        let c = ReasonerConfig::new();
        assert_eq!(c.intent_detection.default_class, "分类0");
        assert_eq!(c.intent_detection.chat_history_max_turn, 100);
        assert!(c.enable_metrics);
        assert!(c.enable_logging);
        assert!(c.metadata.is_empty());
    }

    #[test]
    fn struct_update_preserves_subconfig_defaults() {
        let c = ReasonerConfig {
            enable_metrics: false,
            ..Default::default()
        };
        assert!(!c.enable_metrics);
        assert!(c.enable_logging);
        assert_eq!(c.intent_detection.default_class, "分类0");
    }
}
