//! Inference Affinity (vLLM-style) model client with KV-cache sharing + release.
//!
//! Mirrors java `com.openjiuwen.core.foundation.llm.model_clients.InferenceAffinityModelClient`.
//! Distinct from `OpenAIModelClient` because vLLM-style endpoints:
//! - expose chat at `/v1/chat/completions` (note the `/v1/` prefix vs OpenAI's
//!   bare `/chat/completions`),
//! - accept unauthenticated configs (vLLM often runs without an api_key, so
//!   `validate_config` only checks `api_base`),
//! - support `/release_kv_cache` for KV-cache release between turns, and
//! - expect assistant `tool_calls` rebuilt into the OpenAI delta shape
//!   `{id, type:"function", index, function:{name, arguments}}` (see
//!   `sanitize_tool_calls`).
//!
//! `session_id` / `enable_cache_sharing` travel per-call via
//! `ModelRequestConfig.extra_fields` (the rust equivalent of the java `kwargs`
//! positional arg); `build_and_sanitize_params` extracts + re-injects them as
//! top-level `cache_salt` / `cache_sharing` request keys.

use async_trait::async_trait;
use futures::{Stream, StreamExt};
use std::pin::Pin;

use crate::common::exception::{
    build_error, build_error_with_cause, build_error_with_params, BaseError, StatusCode,
};
use crate::models::chunk::AssistantMessageChunk;
use crate::models::client::{merge_request_config, BaseModelClient, ModelClientFactory};
use crate::models::message::{AssistantMessage, BaseMessage};
use crate::models::model_clients::http_retry_observation::{record_4xx, HttpStatusPoint};
use crate::models::model_request_config::{ModelClientConfig, ModelRequestConfig};
use crate::models::tool_call::ToolCall;
use crate::models::usage::UsageMetadata;
use crate::tools::tool_info::ToolInfo;

/// Inference Affinity (vLLM-style) model client.
#[derive(Debug)]
pub struct InferenceAffinityModelClient {
    model_config: ModelRequestConfig,
    model_client_config: ModelClientConfig,
    http_client: reqwest::Client,
}

impl InferenceAffinityModelClient {
    pub const CLIENT_NAME: &'static str = "InferenceAffinity client";

    /// Build a client from request + connection config. Only `api_base` is
    /// required (vLLM often runs unauthenticated); `api_key` may be empty.
    pub fn new(
        model_config: ModelRequestConfig,
        model_client_config: ModelClientConfig,
    ) -> Result<Self, BaseError> {
        Self::validate_config(&model_client_config)?;
        let http_client = super::client::build_provider_http_client(
            &model_client_config,
            super::client::http_timeout(&model_client_config, 1),
        )
        .map_err(|e| {
            build_error_with_cause(
                StatusCode::ModelServiceConfigError,
                format!(
                    "Failed to create HTTP client for {}: {}",
                    Self::CLIENT_NAME,
                    e
                ),
                e,
            )
        })?;
        Ok(Self {
            model_config,
            model_client_config,
            http_client,
        })
    }

    pub fn get_client_name(&self) -> &'static str {
        Self::CLIENT_NAME
    }

    /// Validate only `api_base` (vLLM is often unauthenticated, so `api_key`
    /// is optional — distinct from `OpenAIModelClient::validate_config` which
    /// requires both). Mirrors java `InferenceAffinityModelClient.validateConfig`.
    pub fn validate_config(client_config: &ModelClientConfig) -> Result<(), BaseError> {
        if client_config.api_base.trim().is_empty() {
            return Err(build_error(
                StatusCode::ModelServiceConfigError,
                format!(
                    "model client config api_base is required for {}.",
                    Self::CLIENT_NAME
                ),
            ));
        }
        Ok(())
    }

    /// Strip trailing slashes from `api_base` so the `/v1/chat/completions`
    /// and `/release_kv_cache` suffixes join cleanly.
    fn normalized_api_base(&self) -> String {
        self.model_client_config
            .api_base
            .trim_end_matches('/')
            .to_string()
    }

    /// Resolve the model name: explicit override > config `model_name` >
    /// `response_map.model` (last-resort fallback from the provider response).
    fn resolve_model_name(
        &self,
        explicit: Option<&str>,
        response_map: Option<&serde_json::Value>,
    ) -> String {
        if let Some(m) = explicit {
            if !m.trim().is_empty() {
                return m.to_string();
            }
        }
        if !self.model_config.model_name.trim().is_empty() {
            return self.model_config.model_name.clone();
        }
        response_map
            .and_then(|r| r.get("model"))
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .unwrap_or_default()
    }

    /// Resolve `finish_reason`: if blank, infer `"tool_calls"` when tool calls
    /// are present, else `"stop"`. Mirrors java `resolveFinishReason`.
    fn resolve_finish_reason(finish_reason: Option<&str>, tool_calls: &[ToolCall]) -> String {
        if let Some(fr) = finish_reason {
            if !fr.trim().is_empty() {
                return fr.to_string();
            }
        }
        if !tool_calls.is_empty() {
            "tool_calls".to_string()
        } else {
            "stop".to_string()
        }
    }

    /// Build `UsageMetadata` from the provider `usage` object. vLLM reports
    /// cache hit tokens under `prompt_tokens_details.cached_tokens`; surface
    /// them on `UsageMetadata.cache_tokens` (mirrors java `buildUsageMetadata`).
    fn build_usage_metadata(
        usage: Option<&serde_json::Value>,
        model_name: &str,
    ) -> Option<UsageMetadata> {
        let (usage_present, model_present) = (usage.is_some(), !model_name.trim().is_empty());
        if !usage_present && !model_present {
            return None;
        }
        let cache_tokens = usage
            .and_then(|u| u.get("prompt_tokens_details"))
            .and_then(|d| d.get("cached_tokens"))
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        Some(UsageMetadata {
            input_tokens: usage
                .and_then(|u| u.get("prompt_tokens"))
                .and_then(|v| v.as_u64())
                .unwrap_or(0),
            output_tokens: usage
                .and_then(|u| u.get("completion_tokens"))
                .and_then(|v| v.as_u64())
                .unwrap_or(0),
            total_tokens: usage
                .and_then(|u| u.get("total_tokens"))
                .and_then(|v| v.as_u64())
                .unwrap_or(0),
            cache_tokens,
            model_name: model_name.to_string(),
            code: None,
            err_msg: None,
            prompt: None,
            task_id: None,
            total_latency: None,
            first_token_time: None,
            request_start_time: None,
        })
    }

    /// Rebuild assistant `tool_calls` into the OpenAI delta shape expected by
    /// vLLM: `{id, type:"function", index, function:{name, arguments}}`.
    /// Non-assistant messages pass through unchanged. Mirrors java
    /// `sanitizeToolCalls` — the host may carry the java-shaped tool_calls
    /// (with extra fields) which vLLM rejects, so each is rewritten cleanly.
    fn sanitize_tool_calls(messages: &mut [serde_json::Value]) {
        for message in messages.iter_mut() {
            let is_assistant = message
                .get("role")
                .and_then(|r| r.as_str())
                .map(|r| r == "assistant")
                .unwrap_or(false);
            if !is_assistant {
                continue;
            }
            let raw_tool_calls = match message.get("tool_calls") {
                Some(serde_json::Value::Array(_)) => message.get("tool_calls").cloned(),
                _ => continue,
            };
            let raw_array = match raw_tool_calls {
                Some(serde_json::Value::Array(arr)) => arr,
                _ => continue,
            };
            let cleaned: Vec<serde_json::Value> = raw_array
                .iter()
                .filter_map(|item| {
                    let obj = item.as_object()?;
                    let function = obj.get("function").and_then(|f| f.as_object());
                    let name = function
                        .and_then(|f| f.get("name"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    let arguments = function
                        .and_then(|f| f.get("arguments"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    let id = obj
                        .get("id")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    let index = obj.get("index").cloned();
                    let mut cleaned = serde_json::Map::new();
                    cleaned.insert("id".into(), serde_json::Value::String(id));
                    cleaned.insert(
                        "type".into(),
                        serde_json::Value::String("function".to_string()),
                    );
                    if let Some(idx) = index {
                        cleaned.insert("index".into(), idx);
                    }
                    let mut func = serde_json::Map::new();
                    func.insert("name".into(), serde_json::Value::String(name));
                    func.insert("arguments".into(), serde_json::Value::String(arguments));
                    cleaned.insert("function".into(), serde_json::Value::Object(func));
                    Some(serde_json::Value::Object(cleaned))
                })
                .collect();
            message["tool_calls"] = serde_json::Value::Array(cleaned);
        }
    }

    /// Build the chat-completions request body, applying per-call overrides and
    /// the InferenceAffinity-specific sanitization:
    /// 1. strip `session_id` / `enable_cache_sharing` from `extra_fields` (they
    ///    are not provider chat params),
    /// 2. build the OpenAI-shaped body,
    /// 3. `sanitize_tool_calls` on the assistant messages,
    /// 4. re-inject `cache_sharing=true` + `cache_salt=<session_id>` when both
    ///    `enable_cache_sharing` is true and `session_id` is present.
    fn build_and_sanitize_params(
        &self,
        model: &str,
        messages: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
        stream: bool,
        override_config: Option<&ModelRequestConfig>,
    ) -> serde_json::Value {
        let request_config = merge_request_config(&self.model_config, override_config);

        // Extract + strip session_id / enable_cache_sharing from extra_fields.
        let mut session_id: Option<String> = None;
        let mut enable_cache_sharing = false;
        let mut cleaned_extra: Option<serde_json::Value> = None;
        if let Some(serde_json::Value::Object(extra)) = &request_config.extra_fields {
            let mut filtered = serde_json::Map::new();
            for (key, value) in extra {
                match key.as_str() {
                    "session_id" => {
                        session_id = value.as_str().map(|s| s.to_string());
                    }
                    "enable_cache_sharing" => {
                        enable_cache_sharing = value.as_bool().unwrap_or(false);
                    }
                    _ => {
                        filtered.insert(key.clone(), value.clone());
                    }
                }
            }
            if !filtered.is_empty() {
                cleaned_extra = Some(serde_json::Value::Object(filtered));
            }
        }
        let mut request_config = request_config;
        request_config.extra_fields = cleaned_extra;

        // Same OpenAI-nested `tool_calls` reshape as the plain OpenAI client;
        // java `InferenceAffinityModelClient.normalizeToolCalls` does the
        // equivalent cleanup. See `client::convert_messages_to_dict`.
        let msg_array = crate::models::client::convert_messages_to_dict(messages);

        let mut params = serde_json::json!({
            "model": model,
            "messages": msg_array,
            "temperature": request_config.temperature,
            "top_p": request_config.top_p,
            "stream": stream,
        });

        if stream {
            params["stream_options"] = serde_json::json!({"include_usage": true});
        }
        if let Some(max_tokens) = request_config.max_tokens {
            params["max_tokens"] = serde_json::Value::Number(max_tokens.into());
        }
        if let Some(stop) = &request_config.stop {
            params["stop"] = serde_json::Value::String(stop.clone());
        }
        if let Some(user) = &request_config.user {
            params["user"] = serde_json::Value::String(user.clone());
        }
        if let Some(seed) = request_config.seed {
            params["seed"] = serde_json::Value::Number(seed.into());
        }
        if let Some(serde_json::Value::Object(extra)) = &request_config.extra_fields {
            for (key, value) in extra {
                params[key] = value.clone();
            }
        }
        // 仅在宿主明确要求时省略空采样参数，保留原有显式 null 的请求语义。
        if self
            .model_client_config
            .extra_fields
            .as_ref()
            .and_then(|extra| extra.get("openjiuwen.inference_affinity.omit_null_sampling"))
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false)
        {
            if let Some(fields) = params.as_object_mut() {
                fields.retain(|key, value| {
                    !matches!(key.as_str(), "temperature" | "top_p") || !value.is_null()
                });
            }
        }
        if let Some(tool_infos) = tools {
            let tools_json: Vec<serde_json::Value> = tool_infos
                .iter()
                .map(|t| {
                    serde_json::json!({
                        "type": "function",
                        "function": {
                            "name": t.name,
                            "description": t.description,
                            "parameters": t.parameters,
                        }
                    })
                })
                .collect();
            params["tools"] = serde_json::Value::Array(tools_json);
            // Tool_choice auto with tools — mirrors Java ModelCallIdBuildRequestParams.
            params["tool_choice"] = serde_json::Value::String("auto".to_string());
        }

        // Sanitize assistant tool_calls into the vLLM-expected shape.
        if let serde_json::Value::Array(ref mut arr) = params["messages"] {
            Self::sanitize_tool_calls(arr);
        }

        // Re-inject cache sharing as top-level provider params (distinct from
        // the chat-params extra_fields above). Mirrors java buildAndSanitizeParams.
        if enable_cache_sharing {
            if let Some(sid) = session_id {
                params["cache_sharing"] = serde_json::Value::Bool(true);
                params["cache_salt"] = serde_json::Value::String(sid);
            }
        }

        // Call-id aware layer (mirrors Java extension
        // `ModelCallIdAwareInferenceAffinityModelClient` overriding
        // `buildRequestParams` to route through `ModelCallIdBuildRequestParams.build`):
        // framework Before-request log + `[LLM-WIRE-IN]` parser tag.
        super::model_call_id_aware_inference_affinity_model_client::log_before_request_ready(
            model,
            &self.model_client_config.client_provider,
            messages,
            &params,
            &request_config,
            stream,
        );

        params
    }

    fn build_request(&self, suffix: &str, body: &serde_json::Value) -> reqwest::RequestBuilder {
        let url = format!("{}{}", self.normalized_api_base(), suffix);
        let mut request = self
            .http_client
            .post(&url)
            .header("Content-Type", "application/json");
        if !self.model_client_config.api_key.trim().is_empty() {
            request = request.header(
                "Authorization",
                format!("Bearer {}", self.model_client_config.api_key),
            );
        }
        if let Some(headers) = &self.model_client_config.headers {
            if let serde_json::Value::Object(map) = headers {
                for (key, value) in map {
                    if let serde_json::Value::String(v) = value {
                        request = request.header(key.as_str(), v.as_str());
                    }
                }
            }
        }
        request.json(body)
    }

    /// Parse a non-streaming chat-completions response into `AssistantMessage`.
    /// Mirrors java `parseAssistantMessage`. `resolved_model` is the
    /// externally-resolved model name (explicit > config > response.model).
    fn parse_assistant_message(
        response_json: &serde_json::Value,
        resolved_model: &str,
    ) -> Result<AssistantMessage, BaseError> {
        let choice = response_json
            .get("choices")
            .and_then(|c| c.get(0))
            .ok_or_else(|| {
                build_error(
                    StatusCode::ModelCallFailed,
                    format!(
                        "No choices in InferenceAffinity response: {}",
                        response_json
                    ),
                )
            })?;

        let message_obj = choice.get("message").ok_or_else(|| {
            build_error(
                StatusCode::ModelCallFailed,
                "No message in InferenceAffinity response choice",
            )
        })?;

        let content = message_obj
            .get("content")
            .map(|c| match c {
                serde_json::Value::String(s) => serde_json::Value::String(s.clone()),
                other => other.clone(),
            })
            .unwrap_or(serde_json::Value::String(String::new()));

        let tool_calls: Option<Vec<ToolCall>> = message_obj.get("tool_calls").map(|tc_array| {
            tc_array
                .as_array()
                .unwrap_or(&vec![])
                .iter()
                .map(|tc| {
                    let function = tc.get("function").unwrap_or(&serde_json::Value::Null);
                    ToolCall {
                        id: tc.get("id").and_then(|v| v.as_str()).map(|s| s.to_string()),
                        type_: tc
                            .get("type")
                            .and_then(|v| v.as_str())
                            .unwrap_or("function")
                            .to_string(),
                        name: function
                            .get("name")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string(),
                        arguments: function
                            .get("arguments")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string(),
                        index: tc.get("index").and_then(|v| v.as_u64()).map(|i| i as u32),
                    }
                })
                .collect()
        });
        let tool_calls_vec = tool_calls.clone().unwrap_or_default();

        let usage = Self::build_usage_metadata(response_json.get("usage"), resolved_model);
        let finish_reason = Some(Self::resolve_finish_reason(
            choice.get("finish_reason").and_then(|v| v.as_str()),
            &tool_calls_vec,
        ));
        let reasoning_content = message_obj
            .get("reasoning_content")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());

        Ok(AssistantMessage {
            role: "assistant".to_string(),
            content,
            tool_calls,
            usage_metadata: usage,
            finish_reason,
            reasoning_content,
            prompt_token_ids: None,
            completion_token_ids: None,
            logprobs: None,
            name: None,
            metadata: None,
            parser_content: None,
        })
    }
}

/// vLLM has no image/speech/video endpoint: the capability is absent by
/// design, so retrying the same call cannot succeed. Explicitly non-retriable
/// under the W4-B default flip.
fn unsupported_generation(operation: &str) -> BaseError {
    build_error_with_params(
        StatusCode::ModelCallFailed,
        format!("{operation} generation is not supported by InferenceAffinityModelClient"),
        std::collections::HashMap::from([("retriable".to_string(), serde_json::json!(false))]),
    )
}

#[async_trait]
impl BaseModelClient for InferenceAffinityModelClient {
    async fn invoke(
        &self,
        model: &str,
        messages: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
    ) -> Result<AssistantMessage, BaseError> {
        self.invoke_with_config(model, messages, tools, None).await
    }

    fn stream(
        &self,
        model: &str,
        messages: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
    ) -> Pin<Box<dyn Stream<Item = Result<AssistantMessageChunk, BaseError>> + Send>> {
        self.stream_with_config(model, messages, tools, None)
    }

    async fn invoke_with_config(
        &self,
        model: &str,
        messages: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
        override_config: Option<&ModelRequestConfig>,
    ) -> Result<AssistantMessage, BaseError> {
        let body = self.build_and_sanitize_params(model, messages, tools, false, override_config);
        let request = self.build_request("/v1/chat/completions", &body);
        let resolved_model = self.resolve_model_name(Some(model), None);

        let response = request.send().await.map_err(|e| {
            log::error!("InferenceAffinity invoke request failed: {}", e);
            build_error_with_cause(
                StatusCode::ModelCallFailed,
                format!("InferenceAffinity invoke request failed: {}", e),
                e,
            )
        })?;

        if !response.status().is_success() {
            let status = response.status();
            // A0004 遗留#4: 4xx observation only (no retriable change).
            if status.is_client_error() {
                record_4xx(HttpStatusPoint::InferenceInvoke, status.as_u16());
            }
            let error_text = response.text().await.unwrap_or_default();
            log::error!(
                "InferenceAffinity API error: status={}, body={}",
                status,
                error_text
            );
            return Err(build_error(
                StatusCode::ModelCallFailed,
                format!(
                    "InferenceAffinity API error: status={}, body={}",
                    status, error_text
                ),
            ));
        }

        let response_json: serde_json::Value = response.json().await.map_err(|e| {
            log::error!("Failed to parse InferenceAffinity response: {}", e);
            build_error_with_cause(
                StatusCode::ModelCallFailed,
                format!("Failed to parse InferenceAffinity response: {}", e),
                e,
            )
        })?;

        Self::parse_assistant_message(&response_json, &resolved_model)
    }

    fn stream_with_config(
        &self,
        model: &str,
        messages: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
        override_config: Option<&ModelRequestConfig>,
    ) -> Pin<Box<dyn Stream<Item = Result<AssistantMessageChunk, BaseError>> + Send>> {
        let body = self.build_and_sanitize_params(model, messages, tools, true, override_config);
        let request = self.build_request("/v1/chat/completions", &body);
        let resolved_model = self.resolve_model_name(Some(model), None);

        let stream = async_stream::stream! {
            let response = request.send().await;
            let response = match response {
                Ok(r) => r,
                Err(e) => {
                    log::error!("InferenceAffinity stream request failed: {}", e);
                    yield Err(build_error_with_cause(
                        StatusCode::ModelCallFailed,
                        format!("InferenceAffinity stream request failed: {}", e),
                        e,
                    ));
                    return;
                }
            };

            if !response.status().is_success() {
                let status = response.status();
                // A0004 遗留#4: 4xx observation only (no retriable change).
                if status.is_client_error() {
                    record_4xx(HttpStatusPoint::InferenceStream, status.as_u16());
                }
                let error_text = response.text().await.unwrap_or_default();
                log::error!("InferenceAffinity API stream error: status={}, body={}", status, error_text);
                yield Err(build_error(
                    StatusCode::ModelCallFailed,
                    format!("InferenceAffinity API stream error: status={}, body={}", status, error_text),
                ));
                return;
            }

            let mut buffer = String::new();
            let mut byte_stream = Box::pin(response.bytes_stream());

            while let Some(chunk_result) = byte_stream.next().await {
                let bytes = match chunk_result {
                    Ok(b) => b,
                    Err(e) => {
                        log::error!("InferenceAffinity stream read error: {}", e);
                        yield Err(build_error_with_cause(
                            StatusCode::ModelCallFailed,
                            format!("InferenceAffinity stream read error: {}", e),
                            e,
                        ));
                        return;
                    }
                };

                buffer.push_str(&String::from_utf8_lossy(&bytes));

                while let Some(pos) = buffer.find('\n') {
                    let line = buffer[..pos].trim().to_string();
                    buffer = buffer[pos + 1..].to_string();

                    if line.is_empty() || !line.starts_with("data:") {
                        continue;
                    }
                    let data = line["data:".len()..].trim();
                    if data == "[DONE]" {
                        return;
                    }
                    if let Ok(json) = serde_json::from_str::<serde_json::Value>(data) {
                        let choice = json.get("choices").and_then(|c| c.get(0));
                        let finish_reason_raw = choice
                            .and_then(|c| c.get("finish_reason"))
                            .and_then(|v| v.as_str());
                        let usage = InferenceAffinityModelClient::build_usage_metadata(
                            json.get("usage"),
                            &resolved_model,
                        );

                        // No choices + no usage → skip (keep-alive). No choices
                        // + usage → emit a usage-only chunk (java pattern).
                        if choice.is_none() {
                            if let Some(usage) = usage {
                                yield Ok(AssistantMessageChunk {
                                    content: None,
                                    reasoning_content: None,
                                    tool_calls: None,
                                    usage_metadata: Some(usage),
                                    finish_reason: Some("null".to_string()),
                                    prompt_token_ids: None,
                                    completion_token_ids: None,
                                    logprobs: None,
                                    role: None,
                                    name: None,
                                    metadata: None,
                                    parser_content: None,
                                });
                            }
                            continue;
                        }

                        let delta = choice.and_then(|c| c.get("delta"));
                        let content = delta
                            .and_then(|d| d.get("content"))
                            .and_then(|c| c.as_str())
                            .map(|s| s.to_string());
                        let reasoning_content = delta
                            .and_then(|d| d.get("reasoning_content"))
                            .and_then(|c| c.as_str())
                            .map(|s| s.to_string());

                        let chunk_tool_calls: Option<Vec<ToolCall>> = delta
                            .and_then(|d| d.get("tool_calls"))
                            .and_then(|tc_delta| tc_delta.as_array())
                            .map(|tc_array| {
                                tc_array.iter().map(|tc_item| {
                                    let idx = tc_item.get("index")
                                        .and_then(|v| v.as_u64())
                                        .unwrap_or(0) as u32;
                                    let function = tc_item.get("function")
                                        .unwrap_or(&serde_json::Value::Null);
                                    ToolCall {
                                        id: tc_item.get("id").and_then(|v| v.as_str()).map(|s| s.to_string()),
                                        type_: tc_item.get("type").and_then(|v| v.as_str()).unwrap_or("function").to_string(),
                                        name: function.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                                        arguments: function.get("arguments").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                                        index: Some(idx),
                                    }
                                }).collect()
                            });

                        // Normalize blank finish_reason → "null" (java pattern:
                        // mid-stream chunks carry a blank finish_reason which
                        // surfaces as the literal "null" on the serde boundary).
                        let normalized_finish_reason = match finish_reason_raw {
                            Some(fr) if !fr.trim().is_empty() => Some(fr.to_string()),
                            _ => Some("null".to_string()),
                        };

                        // Skip fully-empty keep-alive chunks (java pattern).
                        let is_empty_content = content.as_deref().map(|c| c.is_empty()).unwrap_or(true);
                        let has_tool_calls = chunk_tool_calls
                            .as_ref()
                            .map(|t| !t.is_empty())
                            .unwrap_or(false);
                        if is_empty_content
                            && !has_tool_calls
                            && reasoning_content.is_none()
                            && usage.is_none()
                            && normalized_finish_reason.as_deref() == Some("null")
                        {
                            continue;
                        }

                        // Resolve finish_reason for the chunk (blank → infer
                        // tool_calls/stop) so downstream sees a terminal value.
                        let resolved = InferenceAffinityModelClient::resolve_finish_reason(
                            finish_reason_raw,
                            chunk_tool_calls.as_deref().unwrap_or(&[]),
                        );
                        let finish_reason = if normalized_finish_reason.as_deref() == Some("null") {
                            Some(resolved)
                        } else {
                            normalized_finish_reason.clone()
                        };

                        yield Ok(AssistantMessageChunk {
                            content,
                            reasoning_content,
                            tool_calls: chunk_tool_calls,
                            usage_metadata: usage,
                            finish_reason,
                            prompt_token_ids: None,
                            completion_token_ids: None,
                            logprobs: None,
                            role: None,
                            name: None,
                            metadata: None,
                            parser_content: None,
                        });
                    }
                }
            }
        };

        super::client::with_stream_timeouts(stream, &self.model_client_config)
    }

    /// vLLM does not support image / speech / video generation — mirror the
    /// java `UnsupportedOperationException` via the trait default
    /// (`ModelCallFailed`).
    async fn generate_image(
        &self,
        model: &str,
        messages: &[BaseMessage],
        size: &str,
        negative_prompt: &str,
        n: u32,
        prompt_extend: bool,
        watermark: bool,
        seed: u32,
    ) -> Result<crate::models::generation::ImageGenerationResponse, BaseError> {
        let _ = (
            model,
            messages,
            size,
            negative_prompt,
            n,
            prompt_extend,
            watermark,
            seed,
        );
        Err(unsupported_generation("Image"))
    }

    async fn generate_speech(
        &self,
        model: &str,
        messages: &[BaseMessage],
        voice: &str,
        language_type: &str,
    ) -> Result<crate::models::generation::AudioGenerationResponse, BaseError> {
        let _ = (model, messages, voice, language_type);
        Err(unsupported_generation("Speech"))
    }

    async fn generate_video(
        &self,
        model: &str,
        messages: &[BaseMessage],
        img_url: &str,
        audio_url: &str,
        size: &str,
        resolution: &str,
        duration: u32,
        prompt_extend: bool,
        watermark: bool,
        negative_prompt: &str,
        seed: Option<u32>,
    ) -> Result<crate::models::generation::VideoGenerationResponse, BaseError> {
        let _ = (
            model,
            messages,
            img_url,
            audio_url,
            size,
            resolution,
            duration,
            prompt_extend,
            watermark,
            negative_prompt,
            seed,
        );
        Err(unsupported_generation("Video"))
    }

    /// vLLM supports KV-cache release — surface this to `Model` so it can
    /// delegate `release_kv_cache` to this client.
    fn supports_kv_cache_release(&self) -> bool {
        true
    }
}

impl InferenceAffinityModelClient {
    /// Release the KV cache for a session. POST `/release_kv_cache` with
    /// `cache_salt=<session_id>` + `cache_sharing=true` + the released
    /// messages/tools and their release indices. Returns `true` on HTTP 2xx.
    /// Mirrors java `release`.
    pub async fn release(
        &self,
        session_id: &str,
        messages: &[BaseMessage],
        messages_released_index: i32,
        tools: Option<&[ToolInfo]>,
        tools_released_index: Option<i32>,
        model: &str,
    ) -> Result<bool, BaseError> {
        let resolved_model = self.resolve_model_name(Some(model), None);
        let msg_array: Vec<serde_json::Value> = messages
            .iter()
            .map(|m| {
                serde_json::json!({
                    "role": m.role,
                    "content": m.content,
                })
            })
            .collect();

        let mut body = serde_json::json!({
            "model": resolved_model,
            "cache_salt": session_id,
            "cache_sharing": true,
            "messages": msg_array,
            "messages_released_index": messages_released_index,
        });

        if let Some(tool_infos) = tools {
            let tools_json: Vec<serde_json::Value> = tool_infos
                .iter()
                .map(|t| {
                    serde_json::json!({
                        "type": "function",
                        "function": {
                            "name": t.name,
                            "description": t.description,
                            "parameters": t.parameters,
                        }
                    })
                })
                .collect();
            body["tools"] = serde_json::Value::Array(tools_json);
        }
        if let Some(idx) = tools_released_index {
            body["tools_released_index"] = serde_json::Value::Number(idx.into());
        }

        let request = self.build_request("/release_kv_cache", &body);
        let response = request.send().await.map_err(|e| {
            log::error!("InferenceAffinity release request failed: {}", e);
            build_error_with_cause(
                StatusCode::ModelCallFailed,
                format!("InferenceAffinity release request failed: {}", e),
                e,
            )
        })?;
        let status = response.status();
        Ok(status.is_success())
    }
}

/// Parameterized factory for InferenceAffinity clients. Registered under both
/// `"InferenceAffinity"` and `"inference_affinity"` (java registers under the
/// constructor-provided name; rust registers under both the PascalCase provider
/// name and its snake_case alias so callers using either form resolve).
pub struct InferenceAffinityFactory {
    provider_name: &'static str,
}

impl InferenceAffinityFactory {
    pub fn new(provider_name: &'static str) -> Self {
        Self { provider_name }
    }

    /// Default factory registered under "InferenceAffinity" / "inference_affinity".
    pub fn default_factory() -> Self {
        Self::new("InferenceAffinity")
    }
}

impl ModelClientFactory for InferenceAffinityFactory {
    fn provider_name(&self) -> &str {
        self.provider_name
    }

    fn create(
        &self,
        model_config: ModelRequestConfig,
        client_config: ModelClientConfig,
    ) -> Result<Box<dyn BaseModelClient>, BaseError> {
        Ok(Box::new(InferenceAffinityModelClient::new(
            model_config,
            client_config,
        )?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::model_request_config::ModelRequestConfig;

    fn client_config() -> ModelClientConfig {
        ModelClientConfig::new("InferenceAffinity", "", "http://localhost:8000")
    }

    #[test]
    fn transport_options_do_not_change_explicit_null_sampling() {
        use crate::models::ModelTransportOptions;

        let mut request = ModelRequestConfig::new("m");
        request.extra_fields = Some(serde_json::json!({"temperature": null, "top_p": 0.0}));
        let shared = ModelTransportOptions {
            use_shared_llm_http_client: true,
            ..Default::default()
        };
        for config in [
            client_config(),
            client_config().with_transport_options(ModelTransportOptions::default()),
            client_config().with_transport_options(shared),
        ] {
            let client = InferenceAffinityModelClient::new(request.clone(), config).unwrap();
            let params = client.build_and_sanitize_params("m", &[], None, false, None);
            assert_eq!(params.get("temperature"), Some(&serde_json::Value::Null));
            assert_eq!(params["top_p"], 0.0);
        }
    }

    #[test]
    fn omit_null_sampling_requires_a_boolean_opt_in_and_preserves_zero() {
        let mut request = ModelRequestConfig::new("m");
        request.extra_fields = Some(serde_json::json!({"temperature": null, "top_p": 0.0}));
        for flag in [
            serde_json::json!(false),
            serde_json::json!("true"),
            serde_json::json!(true),
        ] {
            let mut config = client_config();
            config.extra_fields = Some(serde_json::json!({
                "openjiuwen.inference_affinity.omit_null_sampling": flag
            }));
            let client = InferenceAffinityModelClient::new(request.clone(), config).unwrap();
            let params = client.build_and_sanitize_params("m", &[], None, false, None);
            assert_eq!(
                params.get("temperature").is_none(),
                flag.as_bool() == Some(true)
            );
            assert_eq!(params["top_p"], 0.0);
        }
    }

    #[test]
    fn validate_config_requires_api_base() {
        let mut cc = client_config();
        cc.api_base = "   ".to_string();
        let err = InferenceAffinityModelClient::validate_config(&cc).unwrap_err();
        assert_eq!(err.status(), StatusCode::ModelServiceConfigError);
    }

    #[test]
    fn validate_config_accepts_empty_api_key() {
        // vLLM is often unauthenticated — empty api_key must NOT fail.
        let mut cc = client_config();
        cc.api_key = String::new();
        assert!(InferenceAffinityModelClient::validate_config(&cc).is_ok());
    }

    #[test]
    fn new_builds_client_with_empty_api_key() {
        let mut cc = client_config();
        cc.api_key = String::new();
        let client = InferenceAffinityModelClient::new(ModelRequestConfig::default(), cc);
        assert!(client.is_ok(), "empty api_key must be accepted");
        assert_eq!(
            client.unwrap().get_client_name(),
            "InferenceAffinity client"
        );
    }

    #[test]
    fn normalized_api_base_strips_trailing_slashes() {
        let mut cc = client_config();
        cc.api_base = "http://localhost:8000///".to_string();
        let client = InferenceAffinityModelClient::new(ModelRequestConfig::default(), cc).unwrap();
        assert_eq!(client.normalized_api_base(), "http://localhost:8000");
    }

    #[test]
    fn resolve_model_name_explicit_wins() {
        let client =
            InferenceAffinityModelClient::new(ModelRequestConfig::default(), client_config())
                .unwrap();
        assert_eq!(
            client.resolve_model_name(Some("explicit-model"), None),
            "explicit-model"
        );
    }

    #[test]
    fn resolve_model_name_falls_back_to_config() {
        let mut mc = ModelRequestConfig::default();
        mc.model_name = "config-model".to_string();
        let client = InferenceAffinityModelClient::new(mc, client_config()).unwrap();
        assert_eq!(client.resolve_model_name(None, None), "config-model");
    }

    #[test]
    fn resolve_model_name_falls_back_to_response() {
        let client =
            InferenceAffinityModelClient::new(ModelRequestConfig::default(), client_config())
                .unwrap();
        let resp = serde_json::json!({"model": "response-model"});
        assert_eq!(
            client.resolve_model_name(None, Some(&resp)),
            "response-model"
        );
    }

    #[test]
    fn resolve_finish_reason_blank_with_tool_calls() {
        assert_eq!(
            InferenceAffinityModelClient::resolve_finish_reason(
                None,
                &[ToolCall {
                    id: Some("1".into()),
                    type_: "function".into(),
                    name: "f".into(),
                    arguments: "{}".into(),
                    index: Some(0),
                }]
            ),
            "tool_calls"
        );
    }

    #[test]
    fn resolve_finish_reason_blank_no_tool_calls() {
        assert_eq!(
            InferenceAffinityModelClient::resolve_finish_reason(Some(""), &[]),
            "stop"
        );
    }

    #[test]
    fn resolve_finish_reason_explicit_wins() {
        assert_eq!(
            InferenceAffinityModelClient::resolve_finish_reason(Some("length"), &[]),
            "length"
        );
    }

    #[test]
    fn build_usage_metadata_extracts_cache_tokens() {
        let usage = serde_json::json!({
            "prompt_tokens": 10,
            "completion_tokens": 5,
            "total_tokens": 15,
            "prompt_tokens_details": {"cached_tokens": 8}
        });
        let m = InferenceAffinityModelClient::build_usage_metadata(Some(&usage), "m").unwrap();
        assert_eq!(m.input_tokens, 10);
        assert_eq!(m.output_tokens, 5);
        assert_eq!(m.total_tokens, 15);
        assert_eq!(m.cache_tokens, 8);
        assert_eq!(m.model_name, "m");
    }

    #[test]
    fn build_usage_metadata_none_without_usage_or_model() {
        assert!(InferenceAffinityModelClient::build_usage_metadata(None, "").is_none());
    }

    #[test]
    fn build_usage_metadata_model_only_no_usage() {
        let m = InferenceAffinityModelClient::build_usage_metadata(None, "m").unwrap();
        assert_eq!(m.input_tokens, 0);
        assert_eq!(m.cache_tokens, 0);
        assert_eq!(m.model_name, "m");
    }

    #[test]
    fn sanitize_tool_calls_rebuilds_assistant_shape() {
        let mut messages = vec![serde_json::json!({
            "role": "assistant",
            "content": "",
            "tool_calls": [{
                "id": "call_1",
                "type": "function",
                "extra": "noise",
                "function": {"name": "lookup", "arguments": "{\"q\":1}"}
            }]
        })];
        InferenceAffinityModelClient::sanitize_tool_calls(&mut messages);
        let tc = &messages[0]["tool_calls"][0];
        assert_eq!(tc["id"], "call_1");
        assert_eq!(tc["type"], "function");
        assert!(tc.get("extra").is_none(), "extra fields must be stripped");
        assert_eq!(tc["function"]["name"], "lookup");
        assert_eq!(tc["function"]["arguments"], "{\"q\":1}");
    }

    #[test]
    fn sanitize_tool_calls_skips_non_assistant() {
        let mut messages = vec![serde_json::json!({
            "role": "user",
            "content": "hi",
            "tool_calls": [{"id": "x", "type": "function"}]
        })];
        let before = messages[0].clone();
        InferenceAffinityModelClient::sanitize_tool_calls(&mut messages);
        assert_eq!(messages[0], before, "non-assistant must be untouched");
    }

    #[test]
    fn sanitize_tool_calls_assistant_without_tool_calls_untouched() {
        let mut messages = vec![serde_json::json!({"role": "assistant", "content": "hi"})];
        let before = messages[0].clone();
        InferenceAffinityModelClient::sanitize_tool_calls(&mut messages);
        assert_eq!(messages[0], before);
    }

    #[test]
    fn parse_assistant_message_extracts_fields() {
        let resp = serde_json::json!({
            "choices": [{
                "message": {
                    "content": "hello",
                    "tool_calls": [{
                        "id": "1", "type": "function",
                        "function": {"name": "f", "arguments": "{}"}
                    }],
                    "reasoning_content": "thinking"
                },
                "finish_reason": ""
            }],
            "usage": {"prompt_tokens": 3, "completion_tokens": 4, "total_tokens": 7}
        });
        let am = InferenceAffinityModelClient::parse_assistant_message(&resp, "model-x").unwrap();
        assert_eq!(am.content, serde_json::Value::String("hello".into()));
        assert_eq!(am.tool_calls.as_ref().unwrap().len(), 1);
        assert_eq!(am.finish_reason.as_deref(), Some("tool_calls"));
        assert_eq!(am.usage_metadata.as_ref().unwrap().cache_tokens, 0);
        assert_eq!(am.reasoning_content.as_deref(), Some("thinking"));
    }

    #[test]
    fn parse_assistant_message_no_choices_errors() {
        let resp = serde_json::json!({});
        let err = InferenceAffinityModelClient::parse_assistant_message(&resp, "m").unwrap_err();
        assert_eq!(err.status(), StatusCode::ModelCallFailed);
    }

    /// W4-B / A0003 C2 guard: vLLM's unavailable capabilities stay terminal
    /// after the `ModelCallFailed` default flip, with byte-identical messages.
    #[test]
    fn unsupported_generation_errors_are_explicitly_non_retriable() {
        for (operation, message) in [
            (
                "Image",
                "Image generation is not supported by InferenceAffinityModelClient",
            ),
            (
                "Speech",
                "Speech generation is not supported by InferenceAffinityModelClient",
            ),
            (
                "Video",
                "Video generation is not supported by InferenceAffinityModelClient",
            ),
        ] {
            let error = unsupported_generation(operation);
            assert_eq!(error.status(), StatusCode::ModelCallFailed);
            assert_eq!(error.params()["retriable"], serde_json::json!(false));
            assert_eq!(error.message(), message);
        }
    }

    #[test]
    fn factory_provider_name_default() {
        let f = InferenceAffinityFactory::default_factory();
        assert_eq!(f.provider_name(), "InferenceAffinity");
    }

    #[test]
    fn factory_create_returns_client() {
        let f = InferenceAffinityFactory::default_factory();
        let cc = client_config();
        let client = f.create(ModelRequestConfig::default(), cc).unwrap();
        assert!(client.supports_kv_cache_release());
    }
}
