//! InferenceAffinity (vLLM-style) unified invocation entry point.
//!
//! Mirrors java `com.openjiuwen.core.foundation.llm.InferenceAffinityModel` —
//! a thin wrapper around `InferenceAffinityModelClient` that:
//! - constructs the client directly (bypassing the factory registry), so the
//!   caller does not need to register a provider first, and
//! - injects `session_id` / `enable_cache_sharing` into the per-call
//!   `ModelRequestConfig.extra_fields` (the rust equivalent of the java
//!   `kwargs` positional arg) before delegating to the client.
//!
//! `release` delegates to the client's `/release_kv_cache` endpoint.

use futures::Stream;
use std::pin::Pin;

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::foundation::llm::chunk::AssistantMessageChunk;
use crate::foundation::llm::client::BaseModelClient;
use crate::foundation::llm::inference_affinity_client::InferenceAffinityModelClient;
use crate::foundation::llm::message::{AssistantMessage, BaseMessage};
use crate::foundation::llm::model_request_config::{ModelClientConfig, ModelRequestConfig};
use crate::foundation::tool::tool_info::ToolInfo;

/// Unified entry point for InferenceAffinity (vLLM-style) invocation.
#[derive(Debug)]
pub struct InferenceAffinityModel {
    model_config: ModelRequestConfig,
    model_client_config: ModelClientConfig,
    client: InferenceAffinityModelClient,
}

impl InferenceAffinityModel {
    /// Construct directly from configs. `model_client_config` must not be null
    /// (rust: `None` is not an option for a struct field, so this rejects the
    /// caller-error case explicitly to match the java null-guard). Bypasses
    /// the factory registry — the client is built inline.
    pub fn new(
        model_client_config: ModelClientConfig,
        model_config: Option<ModelRequestConfig>,
    ) -> Result<Self, BaseError> {
        // Mirrors java null-guard (modelClientConfig == null → error). Rust
        // callers cannot pass null, but the explicit check documents the
        // contract and stays consistent with the java sink.
        if model_client_config.api_base.trim().is_empty() {
            return Err(build_error(
                StatusCode::ModelServiceConfigError,
                "model client config is none",
            ));
        }
        let model_config = model_config.unwrap_or_default();
        let client =
            InferenceAffinityModelClient::new(model_config.clone(), model_client_config.clone())?;
        Ok(Self {
            model_config,
            model_client_config,
            client,
        })
    }

    pub fn get_model_config(&self) -> &ModelRequestConfig {
        &self.model_config
    }

    pub fn get_model_client_config(&self) -> &ModelClientConfig {
        &self.model_client_config
    }

    /// Merge `session_id` / `enable_cache_sharing` into `extra_fields` on the
    /// per-call override config (the rust equivalent of the java `kwargs` map).
    /// If `override_config` is `None`, a fresh config seeded from the
    /// build-time config is used so the session params still reach the client.
    fn inject_session_params(
        &self,
        override_config: Option<ModelRequestConfig>,
        session_id: Option<&str>,
        enable_cache_sharing: bool,
        kwargs: Option<&serde_json::Value>,
    ) -> ModelRequestConfig {
        let mut cfg = override_config.unwrap_or_else(|| self.model_config.clone());

        // Seed extra_fields from existing (preserve caller-supplied params).
        let mut extra = match &cfg.extra_fields {
            Some(serde_json::Value::Object(m)) => m.clone(),
            _ => serde_json::Map::new(),
        };

        // Merge caller kwargs first (caller-supplied provider params).
        if let Some(serde_json::Value::Object(kwargs_map)) = kwargs {
            for (k, v) in kwargs_map {
                extra.insert(k.clone(), v.clone());
            }
        }

        // Then inject session_id / enable_cache_sharing (mirrors java: options
        // built from kwargs, then session_id/enable_cache_sharing put on top).
        if let Some(sid) = session_id {
            extra.insert(
                "session_id".into(),
                serde_json::Value::String(sid.to_string()),
            );
        }
        extra.insert(
            "enable_cache_sharing".into(),
            serde_json::Value::Bool(enable_cache_sharing),
        );

        cfg.extra_fields = Some(serde_json::Value::Object(extra));
        cfg
    }

    /// Non-streaming invocation with session_id / enable_cache_sharing kwargs.
    pub async fn invoke(
        &self,
        model: &str,
        messages: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
        override_config: Option<ModelRequestConfig>,
        session_id: Option<&str>,
        enable_cache_sharing: bool,
        kwargs: Option<&serde_json::Value>,
    ) -> Result<AssistantMessage, BaseError> {
        let merged =
            self.inject_session_params(override_config, session_id, enable_cache_sharing, kwargs);
        self.client
            .invoke_with_config(model, messages, tools, Some(&merged))
            .await
    }

    /// Streaming invocation with session_id / enable_cache_sharing kwargs.
    pub fn stream(
        &self,
        model: &str,
        messages: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
        override_config: Option<ModelRequestConfig>,
        session_id: Option<&str>,
        enable_cache_sharing: bool,
        kwargs: Option<&serde_json::Value>,
    ) -> Pin<Box<dyn Stream<Item = Result<AssistantMessageChunk, BaseError>> + Send>> {
        let merged =
            self.inject_session_params(override_config, session_id, enable_cache_sharing, kwargs);
        self.client
            .stream_with_config(model, messages, tools, Some(&merged))
    }

    /// Release the KV cache for a session (delegates to the client).
    pub async fn release(
        &self,
        session_id: &str,
        messages: &[BaseMessage],
        messages_released_index: i32,
        tools: Option<&[ToolInfo]>,
        tools_released_index: Option<i32>,
        model: &str,
    ) -> Result<bool, BaseError> {
        self.client
            .release(
                session_id,
                messages,
                messages_released_index,
                tools,
                tools_released_index,
                model,
            )
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn client_config() -> ModelClientConfig {
        ModelClientConfig::new("InferenceAffinity", "", "http://localhost:8000")
    }

    #[test]
    fn new_rejects_empty_api_base() {
        let mut cc = client_config();
        cc.api_base = String::new();
        let err = InferenceAffinityModel::new(cc, None).unwrap_err();
        assert_eq!(err.status(), StatusCode::ModelServiceConfigError);
    }

    #[test]
    fn new_builds_with_empty_api_key() {
        let mut cc = client_config();
        cc.api_key = String::new();
        let m = InferenceAffinityModel::new(cc, None);
        assert!(m.is_ok());
    }

    #[test]
    fn inject_session_params_seeds_from_build_config() {
        let m = InferenceAffinityModel::new(client_config(), None).unwrap();
        let cfg = m.inject_session_params(None, Some("sess-1"), true, None);
        let extra = cfg.extra_fields.unwrap();
        assert_eq!(extra["session_id"], "sess-1");
        assert_eq!(extra["enable_cache_sharing"], true);
    }

    #[test]
    fn inject_session_params_preserves_caller_kwargs() {
        let m = InferenceAffinityModel::new(client_config(), None).unwrap();
        let kwargs = serde_json::json!({"extra_param": 42, "another": "x"});
        let cfg = m.inject_session_params(None, Some("s"), true, Some(&kwargs));
        let extra = cfg.extra_fields.unwrap();
        assert_eq!(extra["extra_param"], 42);
        assert_eq!(extra["another"], "x");
        assert_eq!(extra["session_id"], "s");
        assert_eq!(extra["enable_cache_sharing"], true);
    }

    #[test]
    fn inject_session_params_session_id_none_skips_key() {
        let m = InferenceAffinityModel::new(client_config(), None).unwrap();
        let cfg = m.inject_session_params(None, None, false, None);
        let extra = cfg.extra_fields.unwrap();
        assert!(extra.get("session_id").is_none());
        assert_eq!(extra["enable_cache_sharing"], false);
    }

    #[test]
    fn inject_session_params_overrides_session_id_in_kwargs() {
        // session_id arg put AFTER kwargs → wins (java: options.put over kwargs merge).
        let m = InferenceAffinityModel::new(client_config(), None).unwrap();
        let kwargs = serde_json::json!({"session_id": "from-kwargs"});
        let cfg = m.inject_session_params(None, Some("arg"), true, Some(&kwargs));
        let extra = cfg.extra_fields.unwrap();
        assert_eq!(
            extra["session_id"], "arg",
            "positional session_id arg must win over kwargs"
        );
    }

    #[test]
    fn get_model_config_returns_built_config() {
        let mut mc = ModelRequestConfig::default();
        mc.model_name = "vllm-model".to_string();
        let m = InferenceAffinityModel::new(client_config(), Some(mc)).unwrap();
        assert_eq!(m.get_model_config().model_name, "vllm-model");
    }

    #[test]
    fn get_model_client_config_roundtrips() {
        let cc = client_config();
        let m = InferenceAffinityModel::new(cc.clone(), None).unwrap();
        assert_eq!(m.get_model_client_config().api_base, cc.api_base);
    }
}
