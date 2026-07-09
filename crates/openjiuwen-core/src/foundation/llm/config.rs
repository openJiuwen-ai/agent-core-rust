use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::common::exception::{BaseError, StatusCode, build_error};

/// Model provider type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub enum ProviderType {
    OpenAI,
    OpenRouter,
    SiliconFlow,
    DashScope,
    DeepSeek,
    InferenceAffinity,
    IntelliRouter,
}

impl ProviderType {
    pub fn as_str(&self) -> &'static str {
        match self {
            ProviderType::OpenAI => "OpenAI",
            ProviderType::OpenRouter => "OpenRouter",
            ProviderType::SiliconFlow => "SiliconFlow",
            ProviderType::DashScope => "DashScope",
            ProviderType::DeepSeek => "DeepSeek",
            ProviderType::InferenceAffinity => "InferenceAffinity",
            ProviderType::IntelliRouter => "intelli_router",
        }
    }
}

impl std::fmt::Display for ProviderType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

/// Configuration for connecting to an LLM provider.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelClientConfig {
    pub client_id: String,
    pub client_provider: String,
    pub api_key: String,
    pub api_base: String,
    #[serde(default = "default_timeout")]
    pub timeout: f64,
    #[serde(default = "default_max_retries")]
    pub max_retries: u32,
    #[serde(default)]
    pub verify_ssl: bool,
    #[serde(default)]
    pub ssl_cert: Option<String>,
    #[serde(default)]
    pub custom_headers: Option<serde_json::Value>,
}

fn default_timeout() -> f64 { 60.0 }
fn default_max_retries() -> u32 { 3 }

impl ModelClientConfig {
    pub fn new(provider: &str, api_key: &str, api_base: &str) -> Self {
        Self {
            client_id: Uuid::new_v4().to_string(),
            client_provider: provider.to_string(),
            api_key: api_key.to_string(),
            api_base: api_base.to_string(),
            timeout: default_timeout(),
            max_retries: default_max_retries(),
            verify_ssl: false,
            ssl_cert: None,
            custom_headers: None,
        }
    }

    pub fn with_verify_ssl(mut self, verify: bool) -> Self {
        self.verify_ssl = verify;
        self
    }

    pub fn with_custom_headers(mut self, headers: serde_json::Value) -> Self {
        self.custom_headers = Some(headers);
        self
    }

    /// Validate and normalize client_provider string.
    pub fn validate_provider(&self) -> Result<ProviderType, BaseError> {
        // Check if it matches a known ProviderType
        for pt in [
            ProviderType::OpenAI,
            ProviderType::OpenRouter,
            ProviderType::SiliconFlow,
            ProviderType::DashScope,
            ProviderType::DeepSeek,
            ProviderType::InferenceAffinity,
            ProviderType::IntelliRouter,
        ] {
            if self.client_provider == pt.as_str() || self.client_provider.to_lowercase() == pt.as_str().to_lowercase() {
                return Ok(pt);
            }
        }
        // Accept any string as a custom provider (for extensibility)
        Err(build_error(StatusCode::ModelProviderInvalid,
            format!("unavailable model provider: {}", self.client_provider)))
    }
}

/// Configuration for model request parameters.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelRequestConfig {
    #[serde(default, alias = "model")]
    pub model_name: String,
    #[serde(default = "default_temperature")]
    pub temperature: f64,
    #[serde(default = "default_top_p")]
    pub top_p: f64,
    #[serde(default)]
    pub max_tokens: Option<u32>,
    #[serde(default)]
    pub stop: Option<String>,
}

fn default_temperature() -> f64 { 0.95 }
fn default_top_p() -> f64 { 0.1 }

impl ModelRequestConfig {
    pub fn new(model_name: &str) -> Self {
        Self {
            model_name: model_name.to_string(),
            temperature: default_temperature(),
            top_p: default_top_p(),
            max_tokens: None,
            stop: None,
        }
    }
}

impl Default for ModelRequestConfig {
    fn default() -> Self {
        Self::new("")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_type_display() {
        assert_eq!(ProviderType::OpenAI.to_string(), "OpenAI");
        assert_eq!(ProviderType::DeepSeek.to_string(), "DeepSeek");
    }

    #[test]
    fn model_client_config_new() {
        let cfg = ModelClientConfig::new("OpenAI", "key123", "https://api.openai.com/v1");
        assert_eq!(cfg.client_provider, "OpenAI");
        assert_eq!(cfg.api_key, "key123");
        assert_eq!(cfg.api_base, "https://api.openai.com/v1");
        assert_eq!(cfg.timeout, 60.0);
        assert_eq!(cfg.max_retries, 3);
        assert!(!cfg.verify_ssl);
    }

    #[test]
    fn model_client_config_validate_known_provider() {
        let cfg = ModelClientConfig::new("OpenAI", "key", "base");
        assert!(cfg.validate_provider().is_ok());
        assert_eq!(cfg.validate_provider().unwrap(), ProviderType::OpenAI);
    }

    #[test]
    fn model_client_config_validate_unknown_provider() {
        let cfg = ModelClientConfig::new("UnknownProvider", "key", "base");
        assert!(cfg.validate_provider().is_err());
    }

    #[test]
    fn model_client_config_validate_case_insensitive() {
        let cfg = ModelClientConfig::new("openai", "key", "base");
        assert!(cfg.validate_provider().is_ok());
    }

    #[test]
    fn model_request_config_defaults() {
        let cfg = ModelRequestConfig::new("gpt-4");
        assert_eq!(cfg.model_name, "gpt-4");
        assert_eq!(cfg.temperature, 0.95);
        assert_eq!(cfg.top_p, 0.1);
        assert!(cfg.max_tokens.is_none());
    }

    #[test]
    fn model_request_config_default_impl() {
        let cfg = ModelRequestConfig::default();
        assert_eq!(cfg.model_name, "");
    }
}
