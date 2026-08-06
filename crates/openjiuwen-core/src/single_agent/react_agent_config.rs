use serde::{Deserialize, Serialize};

use crate::context_engine::context_engine_config::ContextEngineConfig;
use crate::context_engine::schema::ProcessorSpec;
use crate::foundation::llm::model_request_config::{ModelClientConfig, ModelRequestConfig};

/// ReActAgent configuration.
///
/// Rust port of Java `com.openjiuwen.core.singleagent.agents.ReActAgentConfig`
/// (lombok `@Data @Builder`). All fields are `#[serde(default)]` so a partial
/// JSON config (the common case — JNI/PyO3 pass a config map with only a few
/// keys set) deserializes cleanly. Fields added beyond the original rust port
/// to reach java parity: `prompt_mode` (java `promptMode`, default `"full"`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReActAgentConfig {
    #[serde(default)]
    pub mem_scope_id: String,
    #[serde(default)]
    pub model_name: String,
    #[serde(default = "default_model_provider")]
    pub model_provider: String,
    #[serde(default)]
    pub api_key: String,
    #[serde(default)]
    pub api_base: String,
    #[serde(default)]
    pub custom_headers: Option<serde_json::Value>,
    #[serde(default)]
    pub prompt_template_name: String,
    #[serde(default)]
    pub prompt_template: Vec<serde_json::Value>,
    /// Prompt-build mode (java `promptMode`, default `"full"`). Selects how
    /// `ReActAgent.rebuild_prompt_builder_from_config` assembles the system
    /// prompt from the identity section + template. `"full"` keeps every
    /// section; other modes (e.g. `"min"`) trim non-essential sections — the
    /// set is open for the agent to interpret.
    #[serde(default = "default_prompt_mode")]
    pub prompt_mode: String,
    #[serde(default = "default_max_iterations")]
    pub max_iterations: u32,
    #[serde(default)]
    pub model_client_config: Option<ModelClientConfig>,
    #[serde(default)]
    pub model_config_obj: Option<ModelRequestConfig>,
    #[serde(default)]
    pub sys_operation_id: Option<String>,
    #[serde(default)]
    pub context_engine_config: ContextEngineConfig,
    /// Processor specs to attach to each context the engine creates (mirrors
    /// Java `ReActAgentConfig.contextProcessors`, a `List<ContextEngine.ProcessorSpec>`).
    /// The ReActAgent forwards these to `ContextEngine::set_processor_specs`.
    #[serde(default)]
    pub context_processors: Vec<ProcessorSpec>,
    #[serde(default)]
    pub workspace: Option<serde_json::Value>,
}

fn default_model_provider() -> String { "openai".to_string() }
fn default_max_iterations() -> u32 { 5 }
fn default_prompt_mode() -> String { "full".to_string() }

impl ReActAgentConfig {
    pub fn new() -> Self {
        Self {
            mem_scope_id: String::new(),
            model_name: String::new(),
            model_provider: default_model_provider(),
            api_key: String::new(),
            api_base: String::new(),
            custom_headers: None,
            prompt_template_name: String::new(),
            prompt_template: Vec::new(),
            prompt_mode: default_prompt_mode(),
            max_iterations: default_max_iterations(),
            model_client_config: None,
            model_config_obj: None,
            sys_operation_id: None,
            context_engine_config: ContextEngineConfig::default(),
            context_processors: Vec::new(),
            workspace: None,
        }
    }

    /// Configure model client for LLM initialization.
    pub fn configure_model_client(
        &mut self,
        provider: &str,
        api_key: &str,
        api_base: &str,
        model_name: &str,
        verify_ssl: bool,
    ) -> &mut Self {
        self.model_provider = provider.to_string();
        self.api_key = api_key.to_string();
        self.api_base = api_base.to_string();
        self.model_name = model_name.to_string();

        self.model_client_config = Some(ModelClientConfig::new(provider, api_key, api_base)
            .with_verify_ssl(verify_ssl));

        if self.model_config_obj.is_none() {
            self.model_config_obj = Some(ModelRequestConfig::new(model_name));
        } else {
            self.model_config_obj.as_mut().unwrap().model_name = model_name.to_string();
        }

        self
    }

    /// Set the model name only. Mirrors java `configureModel(modelName)`.
    pub fn configure_model(&mut self, model_name: &str) -> &mut Self {
        self.model_name = model_name.to_string();
        self
    }

    /// Set the model provider credentials. Mirrors java
    /// `configureModelProvider(provider, apiKey, apiBase)`.
    pub fn configure_model_provider(
        &mut self,
        provider: &str,
        api_key: &str,
        api_base: &str,
    ) -> &mut Self {
        self.model_provider = provider.to_string();
        self.api_key = api_key.to_string();
        self.api_base = api_base.to_string();
        self
    }

    /// Set the system prompt template name. Mirrors java
    /// `configurePrompt(promptName)`.
    pub fn configure_prompt(&mut self, prompt_name: &str) -> &mut Self {
        self.prompt_template_name = prompt_name.to_string();
        self
    }

    /// Configure the context engine window limits. Mirrors java
    /// `configureContextEngine(maxContextMessageNum, defaultWindowRoundNum, enableReload)`.
    /// `None` arguments fall back to the java defaults (200 / 10).
    pub fn configure_context_engine(
        &mut self,
        max_context_message_num: Option<u32>,
        default_window_round_num: Option<u32>,
        enable_reload: bool,
    ) -> &mut Self {
        let mut cfg = ContextEngineConfig::default();
        cfg.max_context_message_num = max_context_message_num.unwrap_or(200);
        // rust stores `Option<u32>` (null = no round slice); java's `int`
        // default of 10 becomes `Some(10)` here to match java semantics.
        cfg.default_window_round_num = Some(default_window_round_num.unwrap_or(10));
        cfg.enable_reload = enable_reload;
        self.context_engine_config = cfg;
        self
    }

    /// Set the memory scope identifier. Mirrors java
    /// `configureMemScope(memScopeId)`.
    pub fn configure_mem_scope(&mut self, mem_scope_id: &str) -> &mut Self {
        self.mem_scope_id = mem_scope_id.to_string();
        self
    }

    /// Configure additional headers sent with each LLM request. Mirrors java
    /// `configureCustomHeaders(Map)`. The value is an opaque JSON object (java
    /// `Map<String,?>`, normalized to `Map<String,String>` in java; rust keeps
    /// the `Value` and lets the model client serialize/normalize at use).
    pub fn configure_custom_headers(&mut self, custom_headers: serde_json::Value) -> &mut Self {
        self.custom_headers = Some(custom_headers);
        self
    }

    /// Configure context-engine processors. Mirrors java
    /// `configureContextProcessors(List)`.
    pub fn configure_context_processors(&mut self, processors: Vec<ProcessorSpec>) -> &mut Self {
        self.context_processors = processors;
        self
    }

    pub fn configure_max_iterations(&mut self, max: u32) -> &mut Self {
        self.max_iterations = max;
        self
    }

    pub fn configure_prompt_template(&mut self, template: Vec<serde_json::Value>) -> &mut Self {
        self.prompt_template = template;
        self
    }

    /// Set the prompt-build mode. Mirrors java `setPromptMode` (lombok setter).
    pub fn configure_prompt_mode(&mut self, mode: &str) -> &mut Self {
        self.prompt_mode = mode.to_string();
        self
    }
}

impl Default for ReActAgentConfig {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_java() {
        let c = ReActAgentConfig::new();
        assert_eq!(c.model_provider, "openai");
        assert_eq!(c.max_iterations, 5);
        assert_eq!(c.prompt_mode, "full");
        assert_eq!(c.mem_scope_id, "");
    }

    #[test]
    fn partial_json_deserializes_with_defaults() {
        // Only model_name set; everything else must fall back to defaults.
        let json = serde_json::json!({"model_name": "gpt-4o"});
        let c: ReActAgentConfig = serde_json::from_value(json).unwrap();
        assert_eq!(c.model_name, "gpt-4o");
        assert_eq!(c.model_provider, "openai");
        assert_eq!(c.prompt_mode, "full");
        assert_eq!(c.max_iterations, 5);
    }

    #[test]
    fn builder_methods_set_fields() {
        let mut c = ReActAgentConfig::new();
        c.configure_model("gpt-4o")
            .configure_model_provider("openai", "key", "https://api")
            .configure_prompt("tpl")
            .configure_mem_scope("scope-1")
            .configure_prompt_mode("min")
            .configure_max_iterations(10);
        assert_eq!(c.model_name, "gpt-4o");
        assert_eq!(c.model_provider, "openai");
        assert_eq!(c.api_key, "key");
        assert_eq!(c.api_base, "https://api");
        assert_eq!(c.prompt_template_name, "tpl");
        assert_eq!(c.mem_scope_id, "scope-1");
        assert_eq!(c.prompt_mode, "min");
        assert_eq!(c.max_iterations, 10);
    }

    #[test]
    fn configure_context_engine_applies_limits() {
        let mut c = ReActAgentConfig::new();
        c.configure_context_engine(Some(50), Some(5), true);
        assert_eq!(c.context_engine_config.max_context_message_num, 50);
        assert_eq!(c.context_engine_config.default_window_round_num, Some(5));
        assert!(c.context_engine_config.enable_reload);
    }

    #[test]
    fn configure_custom_headers_stores_value() {
        let mut c = ReActAgentConfig::new();
        c.configure_custom_headers(serde_json::json!({"X-Trace": "abc"}));
        assert_eq!(c.custom_headers.unwrap()["X-Trace"], "abc");
    }
}

