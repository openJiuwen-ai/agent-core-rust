//! OpenAI 兼容模型客户端 —— GPT / OpenRouter / SiliconFlow / DeepSeek /
//! DashScope(text) / intelli_router 共用一套 chat-completions 线协议。
//!
//! **物理拆自原 `client.rs`（《jiuwen-core-feature切分-方案与计划》§3.2 models 组
//! 前置重构）**，整块随 **`models-openai`** 刀出图：`OpenAIModelClient` 本体、
//! 其 provider 侧 HTTP 错误分类助手（`provider_http_error` /
//! `classify_provider_http_error` / `response_error` 一族）与
//! `OpenAICompatibleFactory`（注册名 `OpenAI` 等六个）。面（trait / 消息转换 /
//! 注册表）在 [`super::client`]，本文件 `use` 之。
//!
//! DashScope 多模态客户端 [`super::dash_scope_client`] 的 chat 半边**委托本文件的
//! `OpenAIModelClient`**，故 `models-dashscope` 依赖 `models-openai`（§3.2）。

use async_trait::async_trait;
use futures::Stream;
use std::pin::Pin;

use crate::common::exception::{build_error, build_error_with_cause, BaseError, StatusCode};
use crate::common::security::configure_http_client_ssl;
use crate::models::chunk::AssistantMessageChunk;
use crate::models::message::{AssistantMessage, BaseMessage};
use crate::models::model_request_config::{ModelClientConfig, ModelRequestConfig};
use crate::models::tool_call::ToolCall;
use crate::tools::tool_info::ToolInfo;

use super::client::{
    convert_messages_to_dict, merge_request_config, BaseModelClient, ModelClientFactory,
};

/// OpenAI-compatible API client.
///
/// Supports GPT models and any OpenAI-compatible service (DeepSeek, SiliconFlow, DashScope, etc.)
#[derive(Debug)]
pub struct OpenAIModelClient {
    model_config: ModelRequestConfig,
    model_client_config: ModelClientConfig,
    http_client: reqwest::Client,
    runtime_diagnostics: bool,
}

impl OpenAIModelClient {
    const CLIENT_NAME: &'static str = "OpenAIModelClient";

    pub fn new(
        model_config: ModelRequestConfig,
        model_client_config: ModelClientConfig,
    ) -> Result<Self, BaseError> {
        Self::validate_config(&model_client_config)?;
        // SSL/TLS config mirrors java `BaseModelClient.buildHttpClient` ->
        // `SslUtils.configureHttpClientSsl(builder, apiBase, verifySsl, sslCert)`:
        // strict (default CAs + optional pinned cert via SAFE_CERT_DIR) when
        // verify_ssl, danger_accept_invalid_certs when not. Reuses the common
        // SslUtils so cert-path validation + rustls TLS 1.2+ floor stay uniform
        // across HTTP clients (previously this was a reqwest-only
        // danger_accept_invalid_certs shortcut that skipped `ssl_cert`).
        let mut builder = reqwest::Client::builder().timeout(std::time::Duration::from_secs(
            model_client_config.timeout as u64,
        ));
        // A machine-wide proxy returns 502 for 127.0.0.1 instead of a local
        // connection error. Loopback stays direct.
        if api_base_is_loopback(&model_client_config.api_base) {
            builder = builder.no_proxy();
        }
        let builder = configure_http_client_ssl(
            builder,
            &model_client_config.api_base,
            model_client_config.verify_ssl,
            model_client_config.ssl_cert.as_deref(),
        );
        let http_client = builder.build().map_err(|e| {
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
            runtime_diagnostics: false,
        })
    }

    /// Mirror of java `BaseModelClient.getClientName()` — the concrete client
    /// class name, surfaced in `validate_config` error messages. Rust has no
    /// subclassing here, so this is a fixed constant rather than a reflected
    /// class name.
    pub fn get_client_name(&self) -> &'static str {
        Self::CLIENT_NAME
    }

    /// Mirror of java `BaseModelClient.validateConfig()` — rejects empty
    /// `api_key` / `api_base` with `MODEL_SERVICE_CONFIG_ERROR` before the
    /// client is built, so an invalid provider config fails fast at
    /// `create_model_client` rather than surfacing on the first HTTP call.
    pub fn validate_config(client_config: &ModelClientConfig) -> Result<(), BaseError> {
        if client_config.api_key.is_empty() {
            return Err(build_error(
                StatusCode::ModelServiceConfigError,
                format!(
                    "model client config api_key is required for {}.",
                    Self::CLIENT_NAME
                ),
            ));
        }
        if client_config.api_base.is_empty() {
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

    fn build_request_body(
        &self,
        model: &str,
        messages: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
        stream: bool,
    ) -> serde_json::Value {
        self.build_request_body_with_config(model, messages, tools, stream, &self.model_config)
    }

    /// Build the OpenAI chat-completions request body using an explicit
    /// `request_config`. The plain `build_request_body` delegates with the
    /// build-time config; per-call overrides go through this entry point with
    /// the merged config from {@link merge_request_config}.
    fn build_request_body_with_config(
        &self,
        model: &str,
        messages: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
        stream: bool,
        request_config: &ModelRequestConfig,
    ) -> serde_json::Value {
        // Mirrors java `BaseModelClient.convertMessagesToDict` (see
        // `convert_messages_to_dict` for why the nested tool_calls shape is
        // load-bearing).
        let msg_array = convert_messages_to_dict(messages);

        let mut body = serde_json::json!({
            "model": model,
            "messages": msg_array,
            "temperature": request_config.temperature,
            "top_p": request_config.top_p,
            "stream": stream,
        });

        // When streaming, ask OpenAI-compatible endpoints to include a final
        // chunk with `usage`. Without this most providers never send usage in
        // stream mode, so token tracking (llm_usage → MODEL_CALL_END) stays 0.
        if stream {
            body["stream_options"] = serde_json::json!({"include_usage": true});
        }

        if let Some(max_tokens) = request_config.max_tokens {
            body["max_tokens"] = serde_json::Value::Number(max_tokens.into());
        }

        if let Some(stop) = &request_config.stop {
            body["stop"] = serde_json::Value::String(stop.clone());
        }

        // Forward OpenAI `user` (end-user id) and `seed` (deterministic
        // sampling) when the config carries them - mirrors java
        // `ModelRequestConfig.user`/`seed` which flatten to top-level request
        // keys. Without this the params survive the java->rust JSON crossing
        // but never reach the provider.
        if let Some(user) = &request_config.user {
            body["user"] = serde_json::Value::String(user.clone());
        }
        if let Some(seed) = request_config.seed {
            body["seed"] = serde_json::Value::Number(seed.into());
        }

        // Flatten extra provider-specific params (frequency_penalty /
        // presence_penalty / logit_bias / ...) to top-level keys, matching
        // java `ModelRequestConfig` `@JsonAnyGetter` flattening. Keys already
        // set above can be overridden by extra_fields, as in Python kwargs.
        if let Some(serde_json::Value::Object(extra)) = &request_config.extra_fields {
            for (key, value) in extra {
                body[key] = value.clone();
            }
        }

        // Optional sampling fields are absent when configured as null.
        // The shared request config can still carry those keys as JSON null.
        for name in ["temperature", "top_p"] {
            if body.get(name).is_some_and(serde_json::Value::is_null) {
                body.as_object_mut()
                    .expect("request body is an object")
                    .remove(name);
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
            body["tools"] = serde_json::Value::Array(tools_json);
            // Tool_choice auto with tools — mirrors Java ModelCallIdBuildRequestParams.
            body["tool_choice"] = serde_json::Value::String("auto".to_string());
        }

        // Call-id aware layer (mirrors Java extension
        // `ModelCallIdAwareOpenAiCompatibleModelClient` overriding
        // `buildRequestParams` to route through `ModelCallIdBuildRequestParams.build`):
        // framework Before-request log + `[LLM-WIRE-IN]` parser tag.
        super::model_call_id_aware_openai_compatible_model_client::log_before_request_ready(
            model,
            &self.model_client_config.client_provider,
            messages,
            &body,
            request_config,
            stream,
        );

        body
    }

    fn build_request(&self, body: &serde_json::Value) -> reqwest::RequestBuilder {
        let url = format!("{}/chat/completions", self.model_client_config.api_base);
        let mut request = self
            .http_client
            .post(&url)
            .header(
                "Authorization",
                format!("Bearer {}", self.model_client_config.api_key),
            )
            .header("Content-Type", "application/json")
            .json(body);

        if let Some(headers) = &self.model_client_config.headers {
            if let serde_json::Value::Object(map) = headers {
                for (key, value) in map {
                    if let serde_json::Value::String(v) = value {
                        request = request.header(key.as_str(), v.as_str());
                    }
                }
            }
        }

        request
    }

    fn parse_invoke_response(
        response_json: &serde_json::Value,
    ) -> Result<AssistantMessage, BaseError> {
        let choice = response_json
            .get("choices")
            .and_then(|c| c.get(0))
            .ok_or_else(|| {
                build_error(StatusCode::ModelCallFailed, "No choices in LLM response")
            })?;

        let message_obj = choice.get("message").ok_or_else(|| {
            build_error(
                StatusCode::ModelCallFailed,
                "No message in LLM response choice",
            )
        })?;

        let content = message_obj
            .get("content")
            .and_then(|c| c.as_str())
            .unwrap_or("")
            .to_string();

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

        let usage = response_json.get("usage").map(Self::parse_usage_metadata);

        Ok(AssistantMessage {
            role: "assistant".to_string(),
            content: serde_json::Value::String(content),
            tool_calls,
            usage_metadata: usage,
            finish_reason: choice
                .get("finish_reason")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            reasoning_content: message_obj
                .get("reasoning_content")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            prompt_token_ids: None,
            completion_token_ids: None,
            logprobs: None,
            name: None,
            metadata: None,
            parser_content: None,
        })
    }

    /// Normalize usage returned by OpenAI-compatible providers.
    ///
    /// OpenAI and vLLM expose prompt-cache hits as
    /// `prompt_tokens_details.cached_tokens`. Some compatible gateways use
    /// the Responses-style `input_tokens_details` object; DeepSeek and some
    /// gateways expose a top-level cache-hit/cache-read counter. Keep those
    /// aliases here so both streaming and non-streaming calls feed the same
    /// durable usage metadata.
    fn parse_usage_metadata(usage: &serde_json::Value) -> crate::models::usage::UsageMetadata {
        let input_tokens = usage
            .get("prompt_tokens")
            .or_else(|| usage.get("input_tokens"))
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let output_tokens = usage
            .get("completion_tokens")
            .or_else(|| usage.get("output_tokens"))
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let cache_tokens = [
            "/prompt_tokens_details/cached_tokens",
            "/prompt_tokens_details/cache_read_tokens",
            "/input_tokens_details/cached_tokens",
            "/input_tokens_details/cache_read_tokens",
            "/prompt_cache_hit_tokens",
            "/cache_read_input_tokens",
            "/cache_read_tokens",
            "/cached_tokens",
            "/cache_tokens",
        ]
        .iter()
        .find_map(|pointer| usage.pointer(pointer).and_then(|v| v.as_u64()))
        .unwrap_or(0)
        .min(input_tokens);
        let mut metadata = crate::models::usage::UsageMetadata::new(input_tokens, output_tokens);
        metadata.total_tokens = usage
            .get("total_tokens")
            .and_then(|v| v.as_u64())
            .filter(|total| *total > 0)
            .unwrap_or(input_tokens.saturating_add(output_tokens));
        metadata.cache_tokens = cache_tokens;
        metadata
    }
}

/// Structured, credential-free errors; response bodies and request URLs can
/// contain secrets and must not be copied into checkpoints or event payloads.
fn provider_http_error(status: reqwest::StatusCode) -> BaseError {
    crate::common::exception::build_error_with_params(
        StatusCode::ModelCallFailed,
        format!("LLM HTTP error {}", status.as_u16()),
        std::collections::HashMap::from([
            ("http_status".into(), serde_json::json!(status.as_u16())),
            (
                "retriable".into(),
                serde_json::json!(
                    status.as_u16() == 429 || status.as_u16() == 408 || status.is_server_error()
                ),
            ),
        ]),
    )
}

fn classify_provider_http_error(
    status: reqwest::StatusCode,
    body: &serde_json::Value,
) -> BaseError {
    let mut error = provider_http_error(status);
    // Only persist fixed categories. Provider messages may echo prompts or secrets.
    let code = body
        .pointer("/error/code")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("");
    let message = body
        .pointer("/error/message")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("")
        .to_lowercase();
    let reason = match code {
        "tool_use_failed" | "tool_call_generation_failed" => Some("tool_generation_failed"),
        "unsupported_parameter" | "unsupported_value" => Some("unsupported_parameter"),
        "invalid_function_parameters" | "invalid_tool_schema" => Some("invalid_tool_schema"),
        "model_not_found" => Some("model_not_found"),
        "context_length_exceeded" => Some("context_length_exceeded"),
        "content_filter" | "content_policy_violation" => Some("content_policy_violation"),
        _ if message.contains("invalid schema") => Some("invalid_tool_schema"),
        _ if message.contains("tool_calls")
            && (message.contains("tool_call_id") || message.contains("must be followed")) =>
        {
            Some("invalid_tool_history")
        }
        _ => None,
    };
    if let Some(reason) = reason {
        let mut params = error.params().clone();
        params.insert("provider_reason".into(), serde_json::json!(reason));
        if reason == "tool_generation_failed" && status.as_u16() == 400 {
            params.insert("retriable".into(), serde_json::json!(true));
        }
        error = crate::common::exception::build_error_with_params(
            StatusCode::ModelCallFailed,
            error.message(),
            params,
        );
    }
    error
}

async fn provider_response_error(mut response: reqwest::Response) -> BaseError {
    let status = response.status();
    let mut bytes = Vec::new();
    // Bound diagnostic parsing and discard raw bodies after classification.
    while let Ok(Some(chunk)) = response.chunk().await {
        if bytes.len() + chunk.len() > 16384 {
            break;
        }
        bytes.extend_from_slice(&chunk);
    }
    let body = serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null);
    classify_provider_http_error(status, &body)
}
fn api_base_is_loopback(api_base: &str) -> bool {
    let Ok(url) = url::Url::parse(api_base) else {
        return false;
    };
    match url.host_str() {
        Some("localhost") | Some("::1") => true,
        Some(host) => host == "127.0.0.1" || host.starts_with("127."),
        None => false,
    }
}

/// 把 reqwest 的失败归成几类，供日志与界面共用。
///
/// 超时说明请求预算给少了，拒连说明端点在挡或网断了，读取中断说明响应传到
/// 一半没了——三种残局的修法完全不同，混成一句 `connection or timeout error`
/// 就分不清。
fn transport_kind(error: &reqwest::Error) -> &'static str {
    if error.is_timeout() {
        "timeout"
    } else if error.is_connect() {
        "connect"
    } else if error.is_body() {
        "body"
    } else if error.is_decode() {
        "decode"
    } else if error.is_request() {
        "request"
    } else {
        "unknown"
    }
}

/// 一次请求的日志序号，让「发出」与「返回 / 失败」两行能在日志里配对。
static TRANSPORT_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// 请求发出前记一行：规模、是否流式、超时预算，不碰提示词与请求体。
fn log_request_start(
    model: &str,
    stream: bool,
    messages: usize,
    tools: usize,
    timeout_seconds: f64,
) -> (u64, std::time::Instant) {
    let seq = TRANSPORT_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    log::info!(
        target: "openjiuwen.transport",
        "LLM request start: seq={seq} model={model} stream={stream} messages={messages} \
         tools={tools} timeout_seconds={timeout_seconds}"
    );
    (seq, std::time::Instant::now())
}

/// 拿到响应头就记一行。非流式请求在响应头到达时模型已经写完，`elapsed_ms`
/// 就是这一轮的生成耗时；与 `timeout_seconds` 一比便知是不是撞了超时。
fn log_request_done(seq: u64, model: &str, status: u16, started: std::time::Instant) {
    log::info!(
        target: "openjiuwen.transport",
        "LLM response: seq={seq} model={model} status={status} elapsed_ms={}",
        started.elapsed().as_millis()
    );
}

/// 传输层失败：带上类别与耗时，事后不用再猜是慢还是断。
fn log_request_failed(seq: u64, model: &str, kind: &str, started: std::time::Instant) {
    log::warn!(
        target: "openjiuwen.transport",
        "LLM request failed: seq={seq} model={model} kind={kind} elapsed_ms={}",
        started.elapsed().as_millis()
    );
}

fn provider_transport_error(error: &reqwest::Error) -> BaseError {
    // 这里只承载传输层的失败（连接、超时、读取响应体中断）；HTTP 状态错误
    // 走 `response_error`。传输层失败一律可重试：reqwest 的
    // `is_timeout`/`is_connect`/`is_body` 覆盖不到丢包后连接被重置这类真实
    // 中断形态，按它判定会让一次抖动把整轮判死。
    //
    // 代价是界面上只剩一句 `181002 connection or timeout error`。分类随错误
    // 一起上浮（界面显示 `(timeout)` 这类后缀），日志侧由调用点记录耗时。
    // 只带类别，不带 URL、请求体与响应体。
    let kind = transport_kind(error);
    crate::common::exception::build_error_with_params(
        StatusCode::ModelCallFailed,
        "LLM transport failed",
        std::collections::HashMap::from([
            ("retriable".into(), serde_json::json!(true)),
            ("transport_kind".into(), serde_json::json!(kind)),
        ]),
    )
}

/// HTTP 成功但响应体不是合法 JSON：网关截断、空响应或代理错误页。与传输层
/// 中断同类——重试一次往往就能拿到正常响应，不该一次判死整轮（成员一轮可能
/// 已经跑了几十分钟）。
fn provider_parse_error(error: impl std::fmt::Display) -> BaseError {
    log::error!("Failed to parse LLM response: {}", error);
    crate::common::exception::build_error_with_params(
        StatusCode::ModelCallFailed,
        format!("Failed to parse LLM response: {}", error),
        std::collections::HashMap::from([("retriable".into(), serde_json::json!(true))]),
    )
}

fn transport_error(error: reqwest::Error, runtime: bool, operation: &str) -> BaseError {
    if runtime {
        return provider_transport_error(&error);
    }
    log::error!("LLM {}: {}", operation, error);
    build_error_with_cause(
        StatusCode::ModelCallFailed,
        format!("LLM {}: {}", operation, error),
        error,
    )
}
async fn response_error(response: reqwest::Response, runtime: bool, streaming: bool) -> BaseError {
    if runtime {
        return provider_response_error(response).await;
    }
    let status = response.status();
    let body = response.text().await.unwrap_or_default();
    let label = if streaming {
        "LLM API stream error"
    } else {
        "LLM API error"
    };
    log::error!("{}: status={}, body={}", label, status, body);
    build_error(
        StatusCode::ModelCallFailed,
        format!("{}: status={}, body={}", label, status, body),
    )
}

#[async_trait]
impl BaseModelClient for OpenAIModelClient {
    fn enable_runtime_diagnostics(&mut self) {
        self.runtime_diagnostics = true;
    }

    async fn invoke(
        &self,
        model: &str,
        messages: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
    ) -> Result<AssistantMessage, BaseError> {
        let body = self.build_request_body(model, messages, tools, false);
        let request = self.build_request(&body);
        let (seq, started) = log_request_start(
            model,
            false,
            messages.len(),
            tools.map_or(0, <[ToolInfo]>::len),
            self.model_client_config.timeout,
        );

        let response = request.send().await.map_err(|e| {
            log_request_failed(seq, model, transport_kind(&e), started);
            transport_error(e, self.runtime_diagnostics, "invoke request failed")
        })?;
        log_request_done(seq, model, response.status().as_u16(), started);

        if !response.status().is_success() {
            return Err(response_error(response, self.runtime_diagnostics, false).await);
        }

        let response_json: serde_json::Value =
            response.json().await.map_err(provider_parse_error)?;

        Self::parse_invoke_response(&response_json)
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
        let request_config = merge_request_config(&self.model_config, override_config);
        let body =
            self.build_request_body_with_config(model, messages, tools, false, &request_config);
        let request = self.build_request(&body);
        let (seq, started) = log_request_start(
            model,
            false,
            messages.len(),
            tools.map_or(0, <[ToolInfo]>::len),
            self.model_client_config.timeout,
        );

        let response = request.send().await.map_err(|e| {
            log_request_failed(seq, model, transport_kind(&e), started);
            transport_error(e, self.runtime_diagnostics, "invoke request failed")
        })?;
        log_request_done(seq, model, response.status().as_u16(), started);

        if !response.status().is_success() {
            return Err(response_error(response, self.runtime_diagnostics, false).await);
        }

        let response_json: serde_json::Value =
            response.json().await.map_err(provider_parse_error)?;

        Self::parse_invoke_response(&response_json)
    }

    fn stream_with_config(
        &self,
        model: &str,
        messages: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
        override_config: Option<&ModelRequestConfig>,
    ) -> Pin<Box<dyn Stream<Item = Result<AssistantMessageChunk, BaseError>> + Send>> {
        let request_config = merge_request_config(&self.model_config, override_config);
        let body =
            self.build_request_body_with_config(model, messages, tools, true, &request_config);
        let request = self.build_request(&body);

        let runtime_diagnostics = self.runtime_diagnostics;
        // 流式请求的耗时只能在这里量：`send` 在流内部才发生，返回的流形参要求
        // `'static`，所以模型名要拷一份带进去。
        let (seq, started) = log_request_start(
            model,
            true,
            messages.len(),
            tools.map_or(0, <[ToolInfo]>::len),
            self.model_client_config.timeout,
        );
        let model_for_log = model.to_string();
        // Use reqwest's built-in SSE stream support via bytes_stream
        let stream = async_stream::stream! {
            let response = request.send().await;
            let response = match response {
                Ok(r) => {
                    log_request_done(seq, &model_for_log, r.status().as_u16(), started);
                    r
                }
                Err(e) => {
                    log_request_failed(seq, &model_for_log, transport_kind(&e), started);
                    yield Err(transport_error(e, runtime_diagnostics, "stream request failed"));
                    return;
                }
            };

            if !response.status().is_success() {
                yield Err(response_error(response, runtime_diagnostics, true).await);
                return;
            }

            let mut buffer = String::new();

            let byte_stream = response.bytes_stream();
            use futures::StreamExt;

            let mut byte_stream = Box::pin(byte_stream);

            while let Some(chunk_result) = byte_stream.next().await {
                let bytes = match chunk_result {
                    Ok(b) => b,
                    Err(e) => {
                        // 流已开、读到一半断掉：耗时从请求发出算起，能看出是哪
                        // 一步断的（订阅头之前缩在几秒内，长时间后断则是整体超时）。
                        log::warn!(
                            target: "openjiuwen.transport",
                            "LLM stream read failed: seq={seq} model={} kind={} elapsed_ms={}",
                            model_for_log,
                            transport_kind(&e),
                            started.elapsed().as_millis()
                        );
                        yield Err(transport_error(e, runtime_diagnostics, "stream read error"));
                        return;
                    }
                };

                buffer.push_str(&String::from_utf8_lossy(&bytes));

                while let Some(pos) = buffer.find('\n') {
                    let line = buffer[..pos].trim().to_string();
                    buffer = buffer[pos + 1..].to_string();

                    if line == "data: [DONE]" {
                        // The SSE protocol is complete even when a proxy keeps
                        // the HTTP body open. Waiting for transport EOF here
                        // can turn a finished response into a later body error.
                        return;
                    }
                    if line.is_empty() {
                        continue;
                    }

                    if let Some(data) = line.strip_prefix("data: ") {
                        if let Ok(json) = serde_json::from_str::<serde_json::Value>(data) {
                            // `finish_reason` rides on the choice (null
                            // mid-stream, set on the final chunk). Hoist the
                            // choice once so both the delta and usage branches
                            // can read it.
                            let choice = json.get("choices").and_then(|c| c.get(0));
                            let finish_reason = choice
                                .and_then(|c| c.get("finish_reason"))
                                .and_then(|v| v.as_str())
                                .map(|s| s.to_string());
                            if let Some(delta) = choice.and_then(|c| c.get("delta"))
                            {
                                let content = delta.get("content")
                                    .and_then(|c| c.as_str())
                                    .map(|s| s.to_string());

                                let reasoning_content = delta.get("reasoning_content")
                                    .and_then(|c| c.as_str())
                                    .map(|s| s.to_string());

                                // Parse tool_call deltas from this SSE chunk
                                let chunk_tool_calls: Option<Vec<ToolCall>> = delta.get("tool_calls")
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

                                yield Ok(AssistantMessageChunk {
                                    content,
                                    reasoning_content,
                                    tool_calls: chunk_tool_calls,
                                    usage_metadata: None,
                                    finish_reason: finish_reason.clone(),
                                    prompt_token_ids: None,
                                    completion_token_ids: None,
                                    logprobs: None,
                                    role: None,
                                    name: None,
                                    metadata: None,
                                    parser_content: None,
                                });
                            }

                            if let Some(usage) = json.get("usage") {
                                let metadata = OpenAIModelClient::parse_usage_metadata(usage);
                                yield Ok(AssistantMessageChunk {
                                    content: None,
                                    reasoning_content: None,
                                    tool_calls: None,
                                    usage_metadata: Some(metadata),
                                    finish_reason: finish_reason.clone(),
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
                }
            }
        };

        Box::pin(stream)
    }
}

/// OpenAI-compatible factory - covers OpenAI/OpenRouter/SiliconFlow/DeepSeek/
/// DashScope(text)/intelli_router, all of which speak the OpenAI chat-completions
/// wire format. Registered under each provider name by the call-id observability
/// registrar (see `model_call_id_observability_registrar`).
pub(crate) struct OpenAICompatibleFactory;

impl ModelClientFactory for OpenAICompatibleFactory {
    fn provider_name(&self) -> &str {
        "OpenAI"
    }

    fn create(
        &self,
        model_config: ModelRequestConfig,
        client_config: ModelClientConfig,
    ) -> Result<Box<dyn BaseModelClient>, BaseError> {
        Ok(Box::new(OpenAIModelClient::new(
            model_config,
            client_config,
        )?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generate_image_default_returns_model_call_failed() {
        let cc = ModelClientConfig::new("OpenAI", "key", "https://x/v1");
        let mc = ModelRequestConfig::new("dall-e-3");
        let client = OpenAIModelClient::new(mc, cc).expect("valid OpenAIModelClient");
        let rt = tokio::runtime::Runtime::new().expect("tokio runtime");
        let res = rt.block_on(client.generate_image(
            "dall-e-3",
            &[],
            "1024x1024",
            "",
            1,
            false,
            false,
            0,
        ));
        assert!(res.is_err());
        assert_eq!(res.err().unwrap().status(), StatusCode::ModelCallFailed);
    }

    #[test]
    fn generate_speech_default_returns_model_call_failed() {
        let cc = ModelClientConfig::new("OpenAI", "key", "https://x/v1");
        let mc = ModelRequestConfig::new("tts-1");
        let client = OpenAIModelClient::new(mc, cc).expect("valid OpenAIModelClient");
        let rt = tokio::runtime::Runtime::new().expect("tokio runtime");
        let res = rt.block_on(client.generate_speech("tts-1", &[], "alloy", "en"));
        assert!(res.is_err());
        assert_eq!(res.err().unwrap().status(), StatusCode::ModelCallFailed);
    }

    #[test]
    fn generate_video_default_returns_model_call_failed() {
        let cc = ModelClientConfig::new("OpenAI", "key", "https://x/v1");
        let mc = ModelRequestConfig::new("sora");
        let client = OpenAIModelClient::new(mc, cc).expect("valid OpenAIModelClient");
        let rt = tokio::runtime::Runtime::new().expect("tokio runtime");
        let res = rt.block_on(client.generate_video(
            "sora",
            &[],
            "",
            "",
            "1920x1080",
            "1080p",
            5,
            false,
            false,
            "",
            None,
        ));
        assert!(res.is_err());
        assert_eq!(res.err().unwrap().status(), StatusCode::ModelCallFailed);
    }

    #[test]
    fn validate_config_rejects_empty_api_key() {
        let cc = ModelClientConfig::new("OpenAI", "", "https://x/v1");
        let res = OpenAIModelClient::validate_config(&cc);
        assert!(res.is_err());
        assert_eq!(
            res.err().unwrap().status(),
            StatusCode::ModelServiceConfigError
        );
    }

    #[test]
    fn validate_config_rejects_empty_api_base() {
        let cc = ModelClientConfig::new("OpenAI", "key", "");
        let res = OpenAIModelClient::validate_config(&cc);
        assert!(res.is_err());
        assert_eq!(
            res.err().unwrap().status(),
            StatusCode::ModelServiceConfigError
        );
    }

    #[test]
    fn validate_config_accepts_non_empty_key_and_base() {
        let cc = ModelClientConfig::new("OpenAI", "key", "https://x/v1");
        assert!(OpenAIModelClient::validate_config(&cc).is_ok());
    }

    #[test]
    fn new_rejects_empty_api_key_with_config_error() {
        // Empty api_key must fail at construction (fail-fast), not defer to
        // the first HTTP call. Mirrors java BaseModelClient.validateConfig.
        let cc = ModelClientConfig::new("OpenAI", "", "https://x/v1");
        let mc = ModelRequestConfig::new("gpt-4");
        let res = OpenAIModelClient::new(mc, cc);
        assert!(res.is_err());
        assert_eq!(
            res.err().unwrap().status(),
            StatusCode::ModelServiceConfigError
        );
    }

    #[test]
    fn get_client_name_returns_openai_model_client() {
        let cc = ModelClientConfig::new("OpenAI", "key", "https://x/v1");
        let mc = ModelRequestConfig::new("gpt-4");
        let client = OpenAIModelClient::new(mc, cc).expect("valid OpenAIModelClient");
        assert_eq!(client.get_client_name(), "OpenAIModelClient");
    }

    /// With tools present the request body must carry `tool_choice:"auto"`
    /// (mirrors Java `ModelCallIdBuildRequestParams.build`: when the tools dict
    /// is non-empty it sets `tools` + `tool_choice:"auto"`).
    #[test]
    fn build_request_body_sets_tool_choice_with_tools() {
        let cc = ModelClientConfig::new("OpenAI", "key", "https://x/v1");
        let mc = ModelRequestConfig::new("gpt-4");
        let client = OpenAIModelClient::new(mc, cc).expect("valid OpenAIModelClient");
        let tools = vec![ToolInfo {
            type_: "function".to_string(),
            name: "poi_search".to_string(),
            description: "search poi".to_string(),
            parameters: serde_json::json!({"type": "object"}),
        }];
        let body = client.build_request_body_with_config(
            "gpt-4",
            &[],
            Some(&tools),
            false,
            &ModelRequestConfig::new("gpt-4"),
        );
        assert_eq!(body["tool_choice"], "auto");
        assert!(body.get("tools").is_some(), "tools must be present");
    }

    /// Without tools the body must NOT carry `tool_choice` (Java only adds it
    /// inside the non-empty-tools branch).
    #[test]
    fn build_request_body_omits_tool_choice_without_tools() {
        let cc = ModelClientConfig::new("OpenAI", "key", "https://x/v1");
        let mc = ModelRequestConfig::new("gpt-4");
        let client = OpenAIModelClient::new(mc, cc).expect("valid OpenAIModelClient");
        let body = client.build_request_body_with_config(
            "gpt-4",
            &[],
            None,
            false,
            &ModelRequestConfig::new("gpt-4"),
        );
        assert!(
            body.get("tool_choice").is_none(),
            "no tool_choice without tools"
        );
    }

    #[test]
    fn build_request_body_omits_null_optional_sampling() {
        let cc = ModelClientConfig::new("OpenAI", "key", "https://x/v1");
        let mut request = ModelRequestConfig::new("gpt-4");
        request.temperature = 0.4;
        request.top_p = 0.8;
        let client = OpenAIModelClient::new(request.clone(), cc).unwrap();
        let default_body = client.build_request_body("gpt-4", &[], None, false);
        assert_eq!(default_body["temperature"], 0.4);
        assert_eq!(default_body["top_p"], 0.8);

        request.extra_fields = Some(serde_json::json!({
            "temperature": null,
            "top_p": null,
            "vendor_option": null,
        }));
        for stream in [false, true] {
            let body = client.build_request_body_with_config("gpt-4", &[], None, stream, &request);
            assert!(body.get("temperature").is_none());
            assert!(body.get("top_p").is_none());
            assert_eq!(body.get("vendor_option"), Some(&serde_json::Value::Null));
        }

        request.extra_fields = Some(serde_json::json!({"temperature": null}));
        let body = client.build_request_body_with_config("gpt-4", &[], None, false, &request);
        assert!(body.get("temperature").is_none());
        assert_eq!(body["top_p"], 0.8);
    }

    #[test]
    fn parse_usage_metadata_preserves_prompt_cache_hits() {
        let usage = serde_json::json!({
            "prompt_tokens": 100,
            "completion_tokens": 20,
            "total_tokens": 120,
            "prompt_tokens_details": {"cached_tokens": 75}
        });

        let metadata = OpenAIModelClient::parse_usage_metadata(&usage);

        assert_eq!(metadata.input_tokens, 100);
        assert_eq!(metadata.output_tokens, 20);
        assert_eq!(metadata.total_tokens, 120);
        assert_eq!(metadata.cache_tokens, 75);
    }

    #[test]
    fn parse_usage_metadata_accepts_compatible_cache_aliases_and_clamps_hits() {
        for usage in [
            serde_json::json!({
                "input_tokens": 80,
                "output_tokens": 5,
                "input_tokens_details": {"cached_tokens": 48}
            }),
            serde_json::json!({
                "prompt_tokens": 80,
                "completion_tokens": 5,
                "prompt_cache_hit_tokens": 48,
                "prompt_cache_miss_tokens": 32
            }),
        ] {
            let metadata = OpenAIModelClient::parse_usage_metadata(&usage);
            assert_eq!(metadata.input_tokens, 80);
            assert_eq!(metadata.output_tokens, 5);
            assert_eq!(metadata.total_tokens, 85);
            assert_eq!(metadata.cache_tokens, 48);
        }

        let malformed = serde_json::json!({
            "prompt_tokens": 10,
            "completion_tokens": 1,
            "prompt_tokens_details": {"cached_tokens": 99}
        });
        assert_eq!(
            OpenAIModelClient::parse_usage_metadata(&malformed).cache_tokens,
            10
        );
    }

    #[test]
    fn invoke_response_carries_cache_hits_into_assistant_usage() {
        let response = serde_json::json!({
            "choices": [{
                "message": {"role": "assistant", "content": "ok"},
                "finish_reason": "stop"
            }],
            "usage": {
                "prompt_tokens": 40,
                "completion_tokens": 2,
                "total_tokens": 42,
                "prompt_tokens_details": {"cached_tokens": 30}
            }
        });

        let message = OpenAIModelClient::parse_invoke_response(&response).unwrap();
        let usage = message.usage_metadata.unwrap();
        assert_eq!(usage.input_tokens, 40);
        assert_eq!(usage.cache_tokens, 30);
    }
}

#[cfg(test)]
mod coding_provider_errors {
    use super::*;

    #[test]
    fn http_400_diagnostics_are_safe_and_only_generation_errors_retry() {
        let status = reqwest::StatusCode::BAD_REQUEST;
        for (code, reason, retry) in [
            ("tool_use_failed", "tool_generation_failed", true),
            ("invalid_function_parameters", "invalid_tool_schema", false),
            ("unsupported_parameter", "unsupported_parameter", false),
        ] {
            let error = classify_provider_http_error(
                status,
                &serde_json::json!({
                    "error":{"code":code,"message":"api_key=secret private project contents"}
                }),
            );
            assert_eq!(error.params()["provider_reason"], serde_json::json!(reason));
            assert_eq!(error.params()["retriable"], serde_json::json!(retry));
            assert!(!format!("{error:?}").contains("secret"));
        }
        let error = classify_provider_http_error(
            status,
            &serde_json::json!({"error":{"code":"secret","message":"secret"}}),
        );
        assert!(!error.params().contains_key("provider_reason"));
        assert_eq!(error.params()["retriable"], serde_json::json!(false));
    }
    #[test]
    fn unparseable_responses_are_retriable() {
        // 200 但 body 不是 JSON（网关错误页 / 空响应）是传输层中断，不是请求
        // 本身有问题；判成不可重试会让一次抖动把整轮判死。
        let error = provider_parse_error(
            serde_json::from_str::<serde_json::Value>("<html>gateway</html>").unwrap_err(),
        );
        assert_eq!(error.params()["retriable"], serde_json::json!(true));
        assert!(error.message().starts_with("Failed to parse LLM response:"));
    }

    #[test]
    fn http_errors_classify_retry_without_response_bodies() {
        for (status, retry) in [
            (400, false),
            (401, false),
            (408, true),
            (429, true),
            (500, true),
            (503, true),
        ] {
            let error = provider_http_error(reqwest::StatusCode::from_u16(status).unwrap());
            assert_eq!(error.params()["http_status"], serde_json::json!(status));
            assert_eq!(error.params()["retriable"], serde_json::json!(retry));
        }
    }
}
