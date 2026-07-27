//! Legacy compatibility facade. Mirrors Java
//! `com.openjiuwen.core.singleagent.legacy.LegacyApi`.

use std::collections::HashMap;
use std::sync::Arc;

use crate::foundation::llm::model_config::ModelConfig;
use crate::single_agent::legacy::config::LegacyReActAgentConfig;
use crate::single_agent::legacy::legacy_react_agent;
use crate::single_agent::legacy::workflow_factory::WorkflowFactory;

/// Legacy compatibility facade for the single-agent module (`@Deprecated`).
///
/// Mirrors Java `com.openjiuwen.core.singleagent.legacy.LegacyApi` - the
/// package-level exports `workflowProvider(...)`, `createReActAgentConfig(...)`,
/// and the `emitDeprecationWarning(...)` helper. All factory methods are
/// deprecated; use the modern single-agent API instead.
pub struct LegacyApi;

impl LegacyApi {
    /// Create a [`WorkflowFactory`] from a factory closure (java
    /// `workflowProvider`, mirrors Python's `@workflow_provider` decorator).
    #[allow(clippy::too_many_arguments)]
    pub fn workflow_provider(
        workflow_id: &str,
        workflow_version: &str,
        workflow_name: Option<&str>,
        workflow_description: Option<&str>,
        input_schema: Option<serde_json::Value>,
        factory: Arc<dyn Fn() -> serde_json::Value + Send + Sync>,
    ) -> WorkflowFactory {
        log::warn!(
            "workflowProvider() is deprecated and will be removed in v1.0.0. \
             Use Workflow class directly."
        );
        WorkflowFactory::new(
            workflow_id,
            workflow_version,
            factory,
            workflow_name,
            workflow_description,
            input_schema,
        )
    }

    /// Shorthand without optional metadata (java 3-arg `workflowProvider`).
    pub fn workflow_provider_bare(
        workflow_id: &str,
        workflow_version: &str,
        factory: Arc<dyn Fn() -> serde_json::Value + Send + Sync>,
    ) -> WorkflowFactory {
        Self::workflow_provider(workflow_id, workflow_version, None, None, None, factory)
    }

    /// Package-level factory for [`LegacyReActAgentConfig`] (java
    /// `createReActAgentConfig`). Delegates to
    /// [`legacy_react_agent::create_react_agent_config`].
    pub fn create_react_agent_config(
        agent_id: &str,
        agent_version: &str,
        description: &str,
        model: ModelConfig,
        prompt_template: Option<Vec<HashMap<String, String>>>,
    ) -> LegacyReActAgentConfig {
        log::warn!(
            "createReActAgentConfig() is deprecated. Use ReActAgentConfig from \
             openjiuwen.core.singleagent.agents instead."
        );
        legacy_react_agent::create_react_agent_config(
            agent_id,
            agent_version,
            description,
            model,
            prompt_template,
        )
    }

    /// Issue a runtime deprecation warning via the agent logger (java
    /// `emitDeprecationWarning`).
    pub fn emit_deprecation_warning(class_name: &str, alternative: &str) {
        log::warn!(
            "{} is deprecated and will be removed in v1.0.0. Please use {} instead.",
            class_name,
            alternative
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workflow_provider_builds_factory_with_metadata() {
        let f = LegacyApi::workflow_provider(
            "wf-1",
            "1.0",
            Some("Weather"),
            Some("Fetches weather"),
            None,
            Arc::new(|| serde_json::json!({})),
        );
        assert_eq!(f.card()["id"], "wf-1");
        assert_eq!(f.card()["name"], "Weather");
    }

    #[test]
    fn workflow_provider_bare_uses_empty_metadata() {
        let f = LegacyApi::workflow_provider_bare(
            "wf-2",
            "2.0",
            Arc::new(|| serde_json::json!({})),
        );
        assert_eq!(f.card()["id"], "wf-2");
        assert_eq!(f.card()["name"], "");
    }

    #[test]
    fn create_react_agent_config_delegates_to_legacy_react_agent() {
        let cfg = LegacyApi::create_react_agent_config(
            "a",
            "v",
            "d",
            ModelConfig::new("OpenAI"),
            None,
        );
        assert_eq!(cfg.base.id, "a");
        assert_eq!(cfg.base.version, "v");
    }
}
