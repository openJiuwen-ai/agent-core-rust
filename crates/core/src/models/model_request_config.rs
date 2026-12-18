use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::common::exception::{build_error, BaseError, StatusCode};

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
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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
    /// Custom HTTP headers forwarded on every provider request (auth tokens,
    /// proxy headers, provider-specific overrides). Mirrors java gold
    /// `ModelClientConfig.headers` (`@JsonProperty("headers")`). Field name is
    /// snake_case of the gold field (`headers` → `headers`); wire key = rust
    /// field name, no rename. Note: `ReActConfig` has a distinct
    /// `custom_headers` field (gold `customHeaders`) — different field, keep
    /// names distinct.
    #[serde(default)]
    pub headers: Option<serde_json::Value>,
    /// 是否复用进程级 LLM HTTP 连接池。默认关闭，指定自定义证书时始终使用独立连接池。
    #[serde(default)]
    pub use_shared_llm_http_client: bool,
    /// 流式请求等待首个数据片的超时时间（秒）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stream_first_chunk_timeout: Option<f64>,
    /// 流式请求片间最大空闲等待时间（秒）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stream_idle_timeout: Option<f64>,
    /// Extra connection-level config keys flattened from java
    /// `ModelClientConfig.extraFields` (`@JsonAnyGetter`/`@JsonAnySetter`).
    /// Captures every JSON key not claimed by a named field above (`headers`
    /// is already claimed by the `headers` field). Mirrors
    /// `ModelRequestConfig.extra_fields` so provider-specific connection
    /// overrides survive the java->rust JSON crossing instead of being
    /// silently dropped by serde (no `deny_unknown_fields`).
    #[serde(default, flatten, skip_serializing_if = "Option::is_none")]
    pub extra_fields: Option<serde_json::Value>,
}

fn default_timeout() -> f64 {
    60.0
}
fn default_max_retries() -> u32 {
    3
}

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
            headers: None,
            use_shared_llm_http_client: false,
            stream_first_chunk_timeout: None,
            stream_idle_timeout: None,
            extra_fields: None,
        }
    }

    pub fn with_verify_ssl(mut self, verify: bool) -> Self {
        self.verify_ssl = verify;
        self
    }

    pub fn with_headers(mut self, headers: serde_json::Value) -> Self {
        self.headers = Some(headers);
        self
    }

    /// 配置是否复用进程级共享 LLM HTTP 客户端连接池。
    pub fn with_use_shared_llm_http_client(mut self, use_shared: bool) -> Self {
        self.use_shared_llm_http_client = use_shared;
        self
    }

    /// 配置流式首片等待超时（秒）。
    pub fn with_stream_first_chunk_timeout(mut self, seconds: Option<f64>) -> Self {
        self.stream_first_chunk_timeout = seconds;
        self
    }

    /// 配置流式片间空闲超时（秒）。
    pub fn with_stream_idle_timeout(mut self, seconds: Option<f64>) -> Self {
        self.stream_idle_timeout = seconds;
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
            if self.client_provider == pt.as_str()
                || self.client_provider.to_lowercase() == pt.as_str().to_lowercase()
            {
                return Ok(pt);
            }
        }
        // Accept any string as a custom provider (for extensibility)
        Err(build_error(
            StatusCode::ModelProviderInvalid,
            format!("unavailable model provider: {}", self.client_provider),
        ))
    }
}

/// Configuration for model request parameters.
///
/// Mirrors java `ModelRequestConfig`. Fields `user` / `seed` / `extra_fields`
/// cover the OpenAI request params the java POJO carries beyond the core
/// five (model_name/temperature/top_p/max_tokens/stop): `user` (end-user id
/// for abuse monitoring), `seed` (deterministic sampling), and the
/// `@JsonAnyGetter`/`@JsonAnySetter` `extraFields` map that flattens
/// provider-specific params (frequency_penalty / presence_penalty / logit_bias
/// / ...) to top-level JSON keys. `#[serde(flatten)]` on `extra_fields`
/// captures those unknown keys so they survive the java->rust JSON crossing
/// and `OpenAIModelClient::build_request_body_with_config` forwards them to
/// the provider - otherwise they deserialize into nothing (serde drops
/// unknown keys silently, no `deny_unknown_fields`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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
    /// OpenAI `user` id (end-user identifier for abuse monitoring).
    #[serde(default)]
    pub user: Option<String>,
    /// OpenAI `seed` (sampling seed for deterministic output).
    #[serde(default)]
    pub seed: Option<u32>,
    /// Extra provider-specific params flattened from java `extraFields`
    /// (`@JsonAnyGetter`/`@JsonAnySetter`). Captures every JSON key not
    /// consumed by a named field above.
    #[serde(default, flatten)]
    pub extra_fields: Option<serde_json::Value>,
}

fn default_temperature() -> f64 {
    0.95
}
fn default_top_p() -> f64 {
    0.1
}

impl ModelRequestConfig {
    pub fn new(model_name: &str) -> Self {
        Self {
            model_name: model_name.to_string(),
            temperature: default_temperature(),
            top_p: default_top_p(),
            max_tokens: None,
            stop: None,
            user: None,
            seed: None,
            extra_fields: None,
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

    #[test]
    fn model_client_config_headers_json_key_deserializes() {
        // Wire contract is `headers` (rust field name = snake of gold
        // `ModelClientConfig.headers`, no rename). The JNI bridge adapter
        // (ReActConfig.toConfigMap) puts the gold `headers` value under
        // the same `headers` key when serializing the `model_client_config`
        // sub-map that crosses to rust.
        let json = r#"{
            "client_id": "c1", "client_provider": "OpenAI",
            "api_key": "k", "api_base": "https://x/v1",
            "headers": {"X-Custom": "v", "Authorization": "Bearer t"}
        }"#;
        let cfg: ModelClientConfig = serde_json::from_str(json).unwrap();
        let headers = cfg.headers.expect("headers should deserialize");
        let map = headers.as_object().expect("headers is an object");
        assert_eq!(map.get("X-Custom").and_then(|v| v.as_str()), Some("v"));
        assert_eq!(
            map.get("Authorization").and_then(|v| v.as_str()),
            Some("Bearer t")
        );
    }

    #[test]
    fn model_client_config_headers_roundtrip_uses_headers_key() {
        let cfg = ModelClientConfig::new("OpenAI", "k", "https://x/v1")
            .with_headers(serde_json::json!({"X-Trace": "abc"}));
        let json = serde_json::to_string(&cfg).unwrap();
        assert!(
            json.contains("\"headers\""),
            "serialized JSON must use the `headers` key: {}",
            json
        );
    }

    #[test]
    fn model_request_config_user_seed_extra_fields_deserialize() {
        // java ModelRequestConfig flattens extraFields (@JsonAnyGetter) to
        // top-level keys; rust #[serde(flatten)] extra_fields captures them.
        let json = r#"{
            "model": "gpt-4", "temperature": 0.5,
            "user": "u-123", "seed": 42,
            "frequency_penalty": 0.1, "presence_penalty": 0.2
        }"#;
        let cfg: ModelRequestConfig = serde_json::from_str(json).unwrap();
        assert_eq!(cfg.model_name, "gpt-4");
        assert_eq!(cfg.user.as_deref(), Some("u-123"));
        assert_eq!(cfg.seed, Some(42));
        let extra = cfg.extra_fields.as_ref().expect("extra_fields captured");
        let map = extra.as_object().expect("extra_fields is object");
        assert_eq!(
            map.get("frequency_penalty").and_then(|v| v.as_f64()),
            Some(0.1)
        );
        assert_eq!(
            map.get("presence_penalty").and_then(|v| v.as_f64()),
            Some(0.2)
        );
    }

    #[test]
    fn model_request_config_extra_fields_empty_when_no_unknown_keys() {
        // serde flatten on Option<Value> always yields Some(Object) (empty
        // when no unknown keys were captured) - never None. The
        // build_request_body path iterates the object's keys, so an empty
        // object is a no-op (no params forwarded).
        let json = r#"{"model": "gpt-4", "temperature": 0.5}"#;
        let cfg: ModelRequestConfig = serde_json::from_str(json).unwrap();
        let extra = cfg.extra_fields.as_ref().expect("flatten yields Some");
        let map = extra.as_object().expect("flatten yields Object");
        assert!(
            map.is_empty(),
            "no unknown keys -> empty Object, got {:?}",
            map
        );
    }

    #[test]
    fn model_request_config_extra_fields_serialize_flattens() {
        let mut cfg = ModelRequestConfig::new("gpt-4");
        cfg.extra_fields = Some(serde_json::json!({"frequency_penalty": 0.3}));
        let json = serde_json::to_string(&cfg).unwrap();
        assert!(
            json.contains("frequency_penalty"),
            "extra_fields should flatten to top-level: {}",
            json
        );
        assert!(
            !json.contains("extra_fields"),
            "should not nest under extra_fields key: {}",
            json
        );
    }

    #[test]
    fn model_client_config_extra_fields_captures_unknown_keys() {
        // java ModelClientConfig flattens extraFields (@JsonAnyGetter) to
        // top-level keys; rust #[serde(flatten)] extra_fields captures them.
        // `headers` is claimed by the rust field (wire key = field name,
        // no rename), so only genuinely unknown keys land in extra_fields.
        let json = r#"{
            "client_id": "c1", "client_provider": "OpenAI",
            "api_key": "k", "api_base": "https://x/v1",
            "headers": {"X-Custom": "v"},
            "proxy_url": "http://proxy:8080", "region": "cn-east-1"
        }"#;
        let cfg: ModelClientConfig = serde_json::from_str(json).unwrap();
        assert_eq!(cfg.client_provider, "OpenAI");
        // headers is claimed by the field, not extra_fields
        assert!(cfg.headers.is_some());
        let extra = cfg.extra_fields.as_ref().expect("extra_fields captured");
        let map = extra.as_object().expect("extra_fields is object");
        assert_eq!(
            map.get("proxy_url").and_then(|v| v.as_str()),
            Some("http://proxy:8080")
        );
        assert_eq!(
            map.get("region").and_then(|v| v.as_str()),
            Some("cn-east-1")
        );
        // headers must NOT leak into extra_fields
        assert!(
            !map.contains_key("headers"),
            "headers must route to the field, not extra_fields: {:?}",
            map
        );
    }

    #[test]
    fn model_client_config_extra_fields_serialize_flattens() {
        let mut cfg = ModelClientConfig::new("OpenAI", "k", "https://x/v1");
        cfg.extra_fields = Some(serde_json::json!({"region": "cn-east-1"}));
        let json = serde_json::to_string(&cfg).unwrap();
        assert!(
            json.contains("\"region\":\"cn-east-1\""),
            "extra_fields should flatten to top-level: {}",
            json
        );
        assert!(
            !json.contains("extra_fields"),
            "should not nest under extra_fields key: {}",
            json
        );
    }
}
