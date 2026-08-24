//! Policy helpers for Matcher + LLM parallel coordination. Mirrors Java
//! `ParallelCoordination`.
//!
//! Per the `MatcherParallelCoordination` design, LLM fallback is implemented by
//! [`crate::duplexagent::matcher::coordinator::react_llm_runner::ReactLlmRunner`]
//! / [`LlmAsyncRunner`], not by registering an `LlmMatcher` in
//! [`MatcherRegistry`].
//!
//! Java `isEnabled(ControllerConfig, MatcherRegistry)` `instanceof`-downcasts
//! the base config to `DuplexControllerConfig` via
//! `DuplexControllerConfigSupport.asDuplex`; rust has no runtime polymorphism,
//! so the caller passes the duplex config as `Option<&DuplexControllerConfig>`
//! (`None` == "not a duplex config", matching the Java `null`-return
//! semantics).

use crate::duplexagent::base::{duplex_controller_config_support, DuplexControllerConfig};
use crate::duplexagent::matcher::MatcherRegistry;

/// Whether the handler should route through `ParallelCoordinator`. Mirrors Java
/// `ParallelCoordination.isEnabled`.
///
/// Requires the feature flag and at least one registered matcher so Matcher and
/// LLM can actually run in parallel.
pub fn is_enabled(config: Option<&DuplexControllerConfig>, registry: &MatcherRegistry) -> bool {
    duplex_controller_config_support::is_parallel_coordination_enabled(config)
        && registry.size() > 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::duplexagent::base::DuplexControllerConfig;
    use crate::duplexagent::matcher::TaskMatcher;
    use std::sync::Arc;

    /// A minimal non-matching matcher so the registry reports `size() > 0`.
    struct DummyMatcher {
        id: String,
    }
    impl TaskMatcher for DummyMatcher {
        fn get_priority(&self) -> i32 {
            1
        }
        fn get_matcher_id(&self) -> &str {
            &self.id
        }
        fn match_query(
            &self,
            _query: &str,
            _context: &crate::duplexagent::matcher::MatchContext,
        ) -> crate::duplexagent::matcher::MatchResult {
            crate::duplexagent::matcher::MatchResult::no_match(&self.id, 1)
        }
        fn build_tool_calls(
            &self,
            _result: &crate::duplexagent::matcher::MatchResult,
            _context: &crate::duplexagent::matcher::MatchContext,
            _task: &crate::controller::task::Task,
        ) -> Vec<crate::foundation::llm::tool_call::ToolCall> {
            Vec::new()
        }
    }

    #[test]
    fn disabled_when_config_none() {
        let registry = MatcherRegistry::new();
        assert!(!is_enabled(None, &registry));
    }

    #[test]
    fn disabled_when_flag_off() {
        let config = DuplexControllerConfig::default();
        let registry = MatcherRegistry::new();
        assert!(!is_enabled(Some(&config), &registry));
    }

    #[test]
    fn disabled_when_flag_on_but_registry_empty() {
        let mut config = DuplexControllerConfig::default();
        config.enable_parallel_coordination = true;
        let registry = MatcherRegistry::new();
        assert!(!is_enabled(Some(&config), &registry));
    }

    #[test]
    fn enabled_when_flag_on_and_registry_non_empty() {
        let mut config = DuplexControllerConfig::default();
        config.enable_parallel_coordination = true;
        let registry = MatcherRegistry::new();
        registry.register_matcher(Arc::new(DummyMatcher {
            id: "d1".to_string(),
        }));
        assert!(is_enabled(Some(&config), &registry));
    }
}
