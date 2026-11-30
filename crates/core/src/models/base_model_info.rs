use serde::{Deserialize, Serialize};

use crate::common::exception::{build_error, BaseError, StatusCode};

/// Simplified model configuration used by higher-level components.
///
/// Mirrors java `com.openjiuwen.core.foundation.llm.schema.BaseModelInfo`
/// (Python's `BaseModelInfo` model). POJO-style struct with `@JsonAnyGetter` /
/// `@JsonAnySetter` semantics for `extra_fields` (serde `flatten` captures any
/// unknown keys into the same `serde_json::Value::Object`).
///
/// Java uses lombok `@Builder` + `@NoArgsConstructor`; rust derives `Default`
/// (the serde defaults below match the java field initializers and the
/// `@Builder.Default` fallbacks in the all-args constructor).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BaseModelInfo {
    /// API key for authentication (java `apiKey`, `@JsonProperty("api_key")`).
    /// Defaults to `""` (java null-coalesces `apiKey == null ? ""` in builder).
    #[serde(default = "default_api_key", rename = "api_key")]
    pub api_key: String,

    /// Base URL for API requests (java `apiBase`, `@JsonProperty("api_base")`).
    /// Java leaves this `null` when unset; rust mirrors with `Option<String>`.
    #[serde(default, rename = "api_base", skip_serializing_if = "Option::is_none")]
    pub api_base: Option<String>,

    /// Model name (java `modelName`, `@JsonProperty("model")`). Accepts the
    /// `model_name` alias as well so the wire format used by some providers
    /// (and the rust `Model` struct's `model_name` field) round-trips cleanly.
    #[serde(default = "default_model_name", rename = "model", alias = "model_name")]
    pub model_name: String,

    /// Sampling temperature (java `temperature = 0.95`).
    #[serde(default = "default_temperature")]
    pub temperature: f64,

    /// Top-p sampling parameter (java `topP = 0.1`, `@JsonProperty("top_p")`).
    #[serde(default = "default_top_p", rename = "top_p")]
    pub top_p: f64,

    /// Whether to enable streaming (java `streaming = false`,
    /// `@JsonProperty("stream")`).
    #[serde(default = "default_streaming", rename = "stream")]
    pub streaming: bool,

    /// Request timeout in seconds (java `timeout = 60`). Must be `> 0`; use
    /// [`with_timeout`](Self::with_timeout) to validate on construction
    /// (mirrors java `validatePositive` in the setter + builder).
    #[serde(default = "default_timeout")]
    pub timeout: u32,

    /// Whether to verify SSL certificates (java `verifySsl = true`,
    /// `@JsonProperty("verify_ssl")`).
    #[serde(default = "default_verify_ssl", rename = "verify_ssl")]
    pub verify_ssl: bool,

    /// SSL certificate path (java `sslCert`, `@JsonProperty("ssl_cert")`).
    #[serde(default, rename = "ssl_cert", skip_serializing_if = "Option::is_none")]
    pub ssl_cert: Option<String>,

    /// Additional HTTP headers (java `headers` `Map<String,String>` in a
    /// `LinkedHashMap`). Rust stores the JSON object form directly; the wire
    /// shape is identical (`{"k":"v"}`).
    #[serde(default = "default_headers")]
    pub headers: serde_json::Value,

    /// Additional unknown fields captured by `@JsonAnyGetter` /
    /// `@JsonAnySetter` (java `extraFields` `HashMap`). `flatten` routes any
    /// keys serde does not recognize into this object.
    #[serde(default = "default_extra_fields", flatten)]
    pub extra_fields: serde_json::Value,
}

// ---- serde default helpers (match java field initializers) -----------------

fn default_api_key() -> String {
    String::new()
}

fn default_model_name() -> String {
    String::new()
}

fn default_temperature() -> f64 {
    0.95
}

fn default_top_p() -> f64 {
    0.1
}

fn default_streaming() -> bool {
    false
}

fn default_timeout() -> u32 {
    60
}

fn default_verify_ssl() -> bool {
    true
}

fn default_headers() -> serde_json::Value {
    serde_json::Value::Object(serde_json::Map::new())
}

fn default_extra_fields() -> serde_json::Value {
    serde_json::Value::Object(serde_json::Map::new())
}

impl Default for BaseModelInfo {
    /// Mirrors java `@NoArgsConstructor` field initializers. Must produce the
    /// same values as serde deserialization of `{}` so `Default::default()`
    /// and `serde_json::from_str("{}")` agree (asserted in tests).
    fn default() -> Self {
        Self {
            api_key: default_api_key(),
            api_base: None,
            model_name: default_model_name(),
            temperature: default_temperature(),
            top_p: default_top_p(),
            streaming: default_streaming(),
            timeout: default_timeout(),
            verify_ssl: default_verify_ssl(),
            ssl_cert: None,
            headers: default_headers(),
            extra_fields: default_extra_fields(),
        }
    }
}

impl BaseModelInfo {
    /// Construct a default `BaseModelInfo` (mirrors java `new BaseModelInfo()`).
    pub fn new() -> Self {
        Self::default()
    }

    /// Construct with provider credentials (mirrors the common java builder
    /// usage `BaseModelInfo.builder().apiKey(..).apiBase(..).modelName(..)`).
    pub fn with_provider(api_key: &str, api_base: Option<String>, model_name: &str) -> Self {
        Self {
            api_key: api_key.to_string(),
            api_base,
            model_name: model_name.to_string(),
            ..Self::default()
        }
    }

    /// Builder-style setter for `timeout` that mirrors java `validatePositive`:
    /// values `<= 0` return a `ModelServiceConfigError` with the java-shaped
    /// message `"Input should be greater than 0 [type=greater_than, input_value=N, input_type=int]"`.
    /// On success the struct is moved out with the new timeout applied.
    pub fn with_timeout(mut self, timeout: u32) -> Result<Self, BaseError> {
        if timeout == 0 {
            return Err(build_error(
                StatusCode::ModelServiceConfigError,
                format!(
                    "Input should be greater than 0 [type=greater_than, input_value={}, input_type=int]",
                    timeout
                ),
            ));
        }
        self.timeout = timeout;
        Ok(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_matches_java_field_initializers() {
        let info = BaseModelInfo::default();
        assert_eq!(info.api_key, "");
        assert!(info.api_base.is_none());
        assert_eq!(info.model_name, "");
        assert_eq!(info.temperature, 0.95);
        assert_eq!(info.top_p, 0.1);
        assert!(!info.streaming);
        assert_eq!(info.timeout, 60);
        assert!(info.verify_ssl);
        assert!(info.ssl_cert.is_none());
        assert_eq!(
            info.headers,
            serde_json::Value::Object(serde_json::Map::new())
        );
        assert_eq!(
            info.extra_fields,
            serde_json::Value::Object(serde_json::Map::new())
        );
    }

    #[test]
    fn serde_default_from_empty_object_matches_default() {
        // serde defaults must agree with Default::default() so JSON `{}` deserializes
        // to the same value the no-arg constructor produces (java @NoArgsConstructor parity).
        let from_empty: BaseModelInfo = serde_json::from_str("{}").unwrap();
        assert_eq!(from_empty, BaseModelInfo::default());
    }

    #[test]
    fn serde_roundtrip_preserves_all_fields() {
        let info = BaseModelInfo {
            api_key: "sk-xxx".to_string(),
            api_base: Some("https://api.example.com".to_string()),
            model_name: "gpt-4".to_string(),
            temperature: 0.5,
            top_p: 0.2,
            streaming: true,
            timeout: 120,
            verify_ssl: false,
            ssl_cert: Some("/etc/ssl/cert.pem".to_string()),
            headers: serde_json::json!({"X-Custom": "v1"}),
            extra_fields: serde_json::json!({"vendor": "openai"}),
        };
        let json = serde_json::to_string(&info).unwrap();
        let back: BaseModelInfo = serde_json::from_str(&json).unwrap();
        assert_eq!(info, back);
    }

    #[test]
    fn serde_uses_wire_names_api_key_api_base_model_top_p_stream_verify_ssl_ssl_cert() {
        let info = BaseModelInfo::with_provider("k", None, "m");
        let json = serde_json::to_string(&info).unwrap();
        // Renames must appear on the wire (java @JsonProperty parity).
        assert!(
            json.contains("\"api_key\""),
            "api_key rename missing: {}",
            json
        );
        assert!(json.contains("\"model\""), "model rename missing: {}", json);
        assert!(json.contains("\"top_p\""), "top_p rename missing: {}", json);
        assert!(
            json.contains("\"stream\""),
            "stream rename missing: {}",
            json
        );
        assert!(
            json.contains("\"verify_ssl\""),
            "verify_ssl rename missing: {}",
            json
        );
        // api_base is None and skip_serializing_if=Option::is_none must drop it.
        assert!(
            !json.contains("api_base"),
            "api_base should be skipped: {}",
            json
        );
    }

    #[test]
    fn alias_model_name_round_trips() {
        // Some providers / rust callers spell the field `model_name` instead of `model`.
        let json = r#"{"model_name":"gpt-4o"}"#;
        let info: BaseModelInfo = serde_json::from_str(json).unwrap();
        assert_eq!(info.model_name, "gpt-4o");
    }

    #[test]
    fn extra_fields_flatten_captures_unknown_keys() {
        // @JsonAnyGetter/@JsonAnySetter parity: unknown keys land in extra_fields.
        let json = r#"{"api_key":"k","custom_field":42,"nested":{"a":1}}"#;
        let info: BaseModelInfo = serde_json::from_str(json).unwrap();
        assert_eq!(info.api_key, "k");
        assert_eq!(info.extra_fields["custom_field"], 42);
        assert_eq!(info.extra_fields["nested"]["a"], 1);
        // Round-trip: unknown keys re-emit at the top level (flatten).
        let back = serde_json::to_string(&info).unwrap();
        assert!(
            back.contains("\"custom_field\":42"),
            "flatten re-emit: {}",
            back
        );
        assert!(
            back.contains("\"api_key\":\"k\""),
            "known field still present: {}",
            back
        );
    }

    #[test]
    fn headers_default_empty_object_on_wire() {
        // headers is not Option; default serializes as `{}` (not omitted).
        let info = BaseModelInfo::new();
        let json = serde_json::to_string(&info).unwrap();
        assert!(
            json.contains("\"headers\":{}"),
            "headers must serialize as {}: {}",
            "{}",
            json
        );
    }

    #[test]
    fn with_timeout_accepts_positive() {
        let info = BaseModelInfo::default().with_timeout(30).unwrap();
        assert_eq!(info.timeout, 30);
    }

    #[test]
    fn with_timeout_rejects_zero_with_java_shaped_message() {
        let res = BaseModelInfo::default().with_timeout(0);
        let err = res.err().unwrap();
        assert_eq!(err.status(), StatusCode::ModelServiceConfigError);
        assert!(
            err.message().contains("Input should be greater than 0"),
            "{}",
            err.message()
        );
        assert!(err.message().contains("input_value=0"), "{}", err.message());
        assert!(
            err.message().contains("input_type=int"),
            "{}",
            err.message()
        );
    }

    #[test]
    fn with_provider_sets_only_named_fields() {
        let info = BaseModelInfo::with_provider("sk-1", Some("https://x".to_string()), "gpt-4");
        assert_eq!(info.api_key, "sk-1");
        assert_eq!(info.api_base.as_deref(), Some("https://x"));
        assert_eq!(info.model_name, "gpt-4");
        // other fields keep Default values.
        assert_eq!(info.timeout, 60);
        assert!(info.verify_ssl);
    }
}
