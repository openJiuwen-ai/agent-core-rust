//! Configuration for the Python application `LLMAgent` / `LLMController`.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::common::constants::ControllerType;
use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::memory::long_term_memory_contract::AgentMemoryConfig;
use crate::models::{Model, ModelClientConfig, ModelConfig, ModelRequestConfig};
use crate::tools::tool_info::ToolInfo;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LLMConstrainConfig {
    pub reserved_max_chat_rounds: usize,
    pub max_iteration: usize,
}

impl Default for LLMConstrainConfig {
    fn default() -> Self {
        Self {
            reserved_max_chat_rounds: 10,
            max_iteration: 5,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct LLMWorkflowSchema {
    pub id: String,
    pub name: String,
    pub description: String,
    pub version: String,
    pub inputs: serde_json::Map<String, Value>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct LLMPluginSchema {
    pub id: String,
    pub version: String,
    pub name: String,
    pub description: String,
    pub inputs: serde_json::Map<String, Value>,
    pub plugin_id: String,
}

/// Separate from the Java-style `ReActAgentConfig`: this follows the Python
/// application agent's legacy configuration, including memory scope/variables.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LLMAgentConfig {
    pub id: String,
    pub version: String,
    pub description: String,
    pub controller_type: ControllerType,
    #[serde(deserialize_with = "deserialize_model")]
    pub model: Option<ModelConfig>,
    /// Rust convenience alternative to the Python nested `model` field.
    pub model_client_config: Option<ModelClientConfig>,
    #[serde(alias = "model_config_obj")]
    pub model_request_config: Option<ModelRequestConfig>,
    pub prompt_template_name: String,
    pub prompt_template: Vec<Value>,
    pub constrain: LLMConstrainConfig,
    pub workflows: Vec<LLMWorkflowSchema>,
    pub plugins: Vec<LLMPluginSchema>,
    /// Accepts both Python resource-name strings and Rust tool schemas in JSON.
    #[serde(deserialize_with = "deserialize_tools")]
    pub tools: Vec<ToolInfo>,
    /// Scope used by an explicitly installed memory engine/rail. This field
    /// alone does not enable memory or create an engine.
    pub memory_scope_id: String,
    /// Recall/write policy, applied only after memory has been injected.
    pub agent_memory_config: AgentMemoryConfig,
}

// Keep Python's optional sampling values local to this agent configuration:
// BaseModelInfo retains the numeric defaults used by the Java-style agents.
// Null request extras mark absent optional sampling fields; the OpenAI-compatible
// transport omits them instead of sending the Java-style numeric defaults.
fn deserialize_model<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<ModelConfig>, D::Error> {
    let Some(mut value) = Option::<Value>::deserialize(deserializer)? else {
        return Ok(None);
    };
    let mut null_sampling = Vec::new();
    if let Some(model) = value.as_object_mut() {
        let info = model
            .entry("model_info")
            .or_insert_with(|| serde_json::json!({}));
        if let Some(info) = info.as_object_mut() {
            for name in ["temperature", "top_p"] {
                if info.get(name).is_none_or(Value::is_null) {
                    info.remove(name);
                    null_sampling.push(name);
                }
            }
            if let Some(custom_headers) = info.remove("custom_headers") {
                let headers = info
                    .get("headers")
                    .cloned()
                    .unwrap_or_else(|| serde_json::json!({}));
                let headers = model_http_headers(&headers, Some(&custom_headers))
                    .map_err(serde::de::Error::custom)?;
                info.insert("headers".into(), headers);
            }
        }
    }
    let mut model: ModelConfig = serde_json::from_value(value).map_err(serde::de::Error::custom)?;
    for name in null_sampling {
        model.model_info.extra_fields[name] = Value::Null;
    }
    Ok(Some(model))
}

fn model_http_headers(
    headers: &Value,
    custom_headers: Option<&Value>,
) -> Result<Value, &'static str> {
    match custom_headers {
        None | Some(Value::Null) => Ok(headers.clone()),
        Some(Value::Object(custom)) => {
            let mut merged = match headers {
                Value::Null => serde_json::Map::new(),
                Value::Object(headers) => headers.clone(),
                _ => return Err("LLMAgent model headers must be an object or null"),
            };
            merged.extend(custom.clone());
            Ok(Value::Object(merged))
        }
        Some(_) => Err("LLMAgent model custom_headers must be an object or null"),
    }
}

fn deserialize_tools<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<ToolInfo>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum ToolReference {
        Name(String),
        Schema(ToolInfo),
    }
    let values = Vec::<ToolReference>::deserialize(deserializer)?;
    Ok(values
        .into_iter()
        .map(|value| match value {
            ToolReference::Name(name) => ToolInfo::new(&name, "", serde_json::json!({})),
            ToolReference::Schema(schema) => schema,
        })
        .collect())
}

impl Default for LLMAgentConfig {
    fn default() -> Self {
        Self {
            id: String::new(),
            version: String::new(),
            description: String::new(),
            controller_type: ControllerType::ReactController,
            model: None,
            model_client_config: None,
            model_request_config: None,
            prompt_template_name: "react_system_prompt".into(),
            prompt_template: Vec::new(),
            constrain: LLMConstrainConfig::default(),
            workflows: Vec::new(),
            plugins: Vec::new(),
            tools: Vec::new(),
            memory_scope_id: String::new(),
            agent_memory_config: AgentMemoryConfig::default(),
        }
    }
}

impl LLMAgentConfig {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn validate(&self) -> Result<(), BaseError> {
        if self.controller_type != ControllerType::ReactController {
            return Err(build_error(
                StatusCode::ConfigError,
                "LLMAgent requires controller_type = react",
            ));
        }
        if self.constrain.max_iteration == 0 || self.constrain.reserved_max_chat_rounds == 0 {
            return Err(build_error(
                StatusCode::ConfigError,
                "max_iteration and reserved_max_chat_rounds must be greater than zero",
            ));
        }
        if self
            .model
            .as_ref()
            .is_some_and(|m| m.model_info.timeout == 0)
        {
            return Err(build_error(
                StatusCode::ConfigError,
                "model timeout must be greater than zero",
            ));
        }
        Ok(())
    }

    pub fn context_window_limit(&self) -> usize {
        self.constrain.reserved_max_chat_rounds
    }

    pub fn model_name(&self) -> String {
        self.model_request_config
            .as_ref()
            .map(|m| m.model_name.clone())
            .or_else(|| self.model.as_ref().map(|m| m.model_info.model_name.clone()))
            .unwrap_or_default()
    }

    pub fn has_model_config(&self) -> bool {
        self.model.is_some() || self.model_client_config.is_some()
    }

    pub fn build_model(&self) -> Result<Model, BaseError> {
        let (client, request) = self.build_model_configs()?;
        Model::new(client, Some(request))
    }

    fn build_model_configs(&self) -> Result<(ModelClientConfig, ModelRequestConfig), BaseError> {
        self.validate()?;
        let (client, request) = if let Some(client) = &self.model_client_config {
            (
                client.clone(),
                self.model_request_config
                    .clone()
                    .unwrap_or_else(|| ModelRequestConfig::new(&self.model_name())),
            )
        } else if let Some(model) = &self.model {
            let info = &model.model_info;
            let provider = if model.model_provider.is_empty() {
                "OpenAI"
            } else {
                &model.model_provider
            };
            let Some(base) = info
                .api_base
                .as_deref()
                .map(str::trim)
                .filter(|base| !base.is_empty())
            else {
                return Err(build_error(
                    StatusCode::ConfigError,
                    "LLMAgent model api_base is required",
                ));
            };
            let mut client = ModelClientConfig::new(provider, &info.api_key, base)
                .with_verify_ssl(info.verify_ssl);
            client.timeout = f64::from(info.timeout);
            client.ssl_cert = info.ssl_cert.clone();
            let mut extra_fields = info.extra_fields.clone();
            let custom_headers = extra_fields
                .as_object_mut()
                .and_then(|extra| extra.remove("custom_headers"));
            client.headers = Some(
                model_http_headers(&info.headers, custom_headers.as_ref())
                    .map_err(|message| build_error(StatusCode::ConfigError, message))?,
            );
            let mut request = ModelRequestConfig::new(&info.model_name);
            request.temperature = info.temperature;
            request.top_p = info.top_p;
            request.extra_fields = Some(extra_fields);
            (client, self.model_request_config.clone().unwrap_or(request))
        } else {
            return Err(build_error(
                StatusCode::ConfigError,
                "LLMAgent model is not configured",
            ));
        };
        Ok((client, request))
    }
}

/// Python-compatible configuration factory, with typed optional tool schemas.
pub fn create_llm_agent_config(
    agent_id: &str,
    agent_version: &str,
    description: &str,
    workflows: Vec<LLMWorkflowSchema>,
    plugins: Vec<LLMPluginSchema>,
    model: Option<ModelConfig>,
    prompt_template: Vec<Value>,
    tools: Vec<ToolInfo>,
) -> LLMAgentConfig {
    LLMAgentConfig {
        id: agent_id.into(),
        version: agent_version.into(),
        description: description.into(),
        workflows,
        plugins,
        model,
        prompt_template,
        tools,
        ..LLMAgentConfig::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::BaseModelInfo;

    fn config_with_model(provider: &str, api_base: Option<&str>) -> LLMAgentConfig {
        LLMAgentConfig {
            id: "agent".into(),
            model: Some(ModelConfig::with_info(
                provider,
                BaseModelInfo::with_provider("sk-test", api_base.map(str::to_owned), "test-model"),
            )),
            ..LLMAgentConfig::default()
        }
    }

    #[test]
    fn build_model_requires_api_base() {
        for provider in ["DeepSeek", "OpenAI", ""] {
            let error = config_with_model(provider, None)
                .build_model()
                .err()
                .expect("missing api_base");
            assert_eq!(error.status(), StatusCode::ConfigError);
            assert!(error.message().contains("api_base is required"));
        }
        let error = config_with_model("DeepSeek", Some("  "))
            .build_model()
            .err()
            .expect("blank api_base");
        assert!(error.message().contains("api_base is required"));
    }

    #[test]
    fn build_model_accepts_configured_api_base() {
        config_with_model("DeepSeek", Some("https://example.invalid/v1"))
            .build_model()
            .expect("explicit api_base");
    }

    fn config_from_python_info(info: Value) -> LLMAgentConfig {
        serde_json::from_value(serde_json::json!({
            "model": {
                "model_provider": "DeepSeek",
                "model_info": info,
            },
        }))
        .expect("Python model configuration")
    }

    #[test]
    fn python_optional_sampling_preserves_omission_markers() {
        for info in [
            serde_json::json!({
                "api_base": "https://example.invalid/v1",
                "model": "deepseek-chat",
                "temperature": null,
                "top_p": null,
            }),
            serde_json::json!({
                "api_base": "https://example.invalid/v1",
                "model": "deepseek-chat",
            }),
        ] {
            let config = config_from_python_info(info);
            let (_, request) = config.build_model_configs().expect("model configuration");
            let extras = request.extra_fields.as_ref().expect("request extras");
            for name in ["temperature", "top_p"] {
                assert_eq!(extras.get(name), Some(&Value::Null));
            }
            let roundtrip: LLMAgentConfig =
                serde_json::from_value(serde_json::to_value(&config).unwrap()).unwrap();
            let (_, request) = roundtrip.build_model_configs().unwrap();
            assert_eq!(request.extra_fields.as_ref(), Some(extras));
        }
    }

    #[test]
    fn python_numeric_sampling_preserves_explicit_values() {
        let config = config_from_python_info(serde_json::json!({
            "api_base": "https://example.invalid/v1",
            "model": "deepseek-chat",
            "temperature": 0.4,
            "top_p": 0.8,
            "max_tokens": 100,
        }));
        let (_, request) = config.build_model_configs().unwrap();
        assert_eq!(request.temperature, 0.4);
        assert_eq!(request.top_p, 0.8);
        let extras = request.extra_fields.unwrap();
        assert!(extras.get("temperature").is_none());
        assert!(extras.get("top_p").is_none());
        assert_eq!(extras["max_tokens"], 100);
    }

    #[test]
    fn python_custom_headers_are_http_client_settings() {
        let config = config_from_python_info(serde_json::json!({
            "api_base": "https://example.invalid/v1",
            "model": "deepseek-chat",
            "headers": {"X-Rust": "retained", "X-Shared": "old"},
            "custom_headers": {"X-Python": "forwarded", "X-Shared": "new"},
            "vendor_option": true,
        }));
        let (client, request) = config.build_model_configs().unwrap();
        assert_eq!(
            client.headers,
            Some(serde_json::json!({
                "X-Rust": "retained",
                "X-Python": "forwarded",
                "X-Shared": "new",
            }))
        );
        let extras = request.extra_fields.unwrap();
        assert!(extras.get("custom_headers").is_none());
        assert!(extras.get("headers").is_none());
        assert_eq!(extras["vendor_option"], true);
    }

    #[test]
    fn typed_model_custom_headers_are_removed_from_request_extras() {
        let mut config = config_with_model("DeepSeek", Some("https://example.invalid/v1"));
        config.model.as_mut().unwrap().model_info.extra_fields = serde_json::json!({
            "custom_headers": {"X-Client": "value"},
            "vendor_option": 42,
        });
        let (client, request) = config.build_model_configs().unwrap();
        assert_eq!(
            client.headers,
            Some(serde_json::json!({"X-Client": "value"}))
        );
        assert_eq!(
            request.extra_fields,
            Some(serde_json::json!({"vendor_option": 42}))
        );
    }

    #[test]
    fn python_custom_headers_accept_null_and_reject_non_objects() {
        let config = config_from_python_info(serde_json::json!({
            "api_base": "https://example.invalid/v1",
            "custom_headers": null,
        }));
        let (client, request) = config.build_model_configs().unwrap();
        assert_eq!(client.headers, Some(serde_json::json!({})));
        assert!(request
            .extra_fields
            .unwrap()
            .get("custom_headers")
            .is_none());

        let error = serde_json::from_value::<LLMAgentConfig>(serde_json::json!({
            "model": {"model_info": {"custom_headers": "invalid"}},
        }))
        .unwrap_err();
        assert!(error
            .to_string()
            .contains("custom_headers must be an object or null"));
    }

    #[test]
    fn python_model_serde_keeps_global_base_model_defaults() {
        for value in [serde_json::json!({}), serde_json::json!({"model": null})] {
            let config: LLMAgentConfig = serde_json::from_value(value).unwrap();
            assert!(config.model.is_none());
        }
        let global: BaseModelInfo = serde_json::from_value(serde_json::json!({})).unwrap();
        assert_eq!(global.temperature, 0.95);
        assert_eq!(global.top_p, 0.1);
        assert!(serde_json::from_value::<BaseModelInfo>(serde_json::json!({
            "temperature": null,
        }))
        .is_err());
    }
}
