use serde::{Deserialize, Serialize};

use crate::context_engine::config::ContextEngineConfig;
use crate::context_engine::schema::ProcessorSpec;
use crate::foundation::llm::config::{ModelClientConfig, ModelRequestConfig};

/// ReActAgent configuration.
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

    pub fn configure_max_iterations(&mut self, max: u32) -> &mut Self {
        self.max_iterations = max;
        self
    }

    pub fn configure_prompt_template(&mut self, template: Vec<serde_json::Value>) -> &mut Self {
        self.prompt_template = template;
        self
    }
}

impl Default for ReActAgentConfig {
    fn default() -> Self {
        Self::new()
    }
}
