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
use std::time::Duration;

use crate::common::exception::{
    build_error, build_error_with_cause, build_error_with_params, BaseError, StatusCode,
};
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
        let mut builder = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(
                model_client_config.timeout as u64,
            ))
            // C5 (W5 v1-R1-05): pool keepalive tuning aligned with the py client
            // (openai_model_client.py:1171-1174). reqwest's 90s default idle
            // timeout outlives the ~60s idle cutoff of common gateways/LBs, so
            // a thinking pause of 1-2 minutes used to hand back server-closed
            // "dead" connections (connection reset). Drop idle connections at
            // 50s — under the cutoff — and probe liveness with a 15s TCP
            // keepalive; keep up to 20 idle connections per host.
            .pool_idle_timeout(std::time::Duration::from_secs(50))
            .pool_max_idle_per_host(20)
            .tcp_keepalive(std::time::Duration::from_secs(15));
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
        // C1 (W4 v1-R1-02 family, structural-break sites): the response arrived
        // and is valid JSON but unusable — a transient gateway condition like
        // the non-JSON-body flake, not a permanent failure. Mark retriable so
        // the retry layers engage instead of killing the run at zero retries.
        // Message strings stay byte-identical: `durable_model_error_message`
        // maps on them. One fix here covers both invoke variants — they share
        // this function.
        let choice = response_json
            .get("choices")
            .and_then(|c| c.get(0))
            .ok_or_else(|| {
                build_error_with_params(
                    StatusCode::ModelCallFailed,
                    "No choices in LLM response",
                    std::collections::HashMap::from([(
                        "retriable".to_string(),
                        serde_json::json!(true),
                    )]),
                )
            })?;

        let message_obj = choice.get("message").ok_or_else(|| {
            build_error_with_params(
                StatusCode::ModelCallFailed,
                "No message in LLM response choice",
                std::collections::HashMap::from([(
                    "retriable".to_string(),
                    serde_json::json!(true),
                )]),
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

// ======================== C4/C6 重试加固批助手 ========================

/// C4 (W5 v1-R1-04): `ModelClientConfig.max_retries` was a dead field —
/// declared (struct/serde default 3) but never consumed by any client, so the
/// config promised 3 retries and the wire did 0. This batch wires it as the
/// connection-retry budget behind the three entry points (invoke /
/// invoke_with_config / stream connection phase). The field is a plain u32,
/// so "never configured" (struct default 3) is indistinguishable from an
/// explicit 3 at this layer; this batch pins the effective default to 10 so an
/// untouched config aligns with the swarm-side S3 channel default (W2 ×10).
/// Every other explicitly configured value passes through unchanged.
fn effective_max_retries(configured: u32) -> u32 {
    if configured == 3 {
        10
    } else {
        configured
    }
}

/// Same whitelist semantics as the loop layer's `unwrap_or(false)` read of the
/// `retriable` param: only explicitly annotated errors retry.
fn error_is_retriable(error: &BaseError) -> bool {
    error
        .params()
        .get("retriable")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false)
}

/// W5-1 transport-layer curve: exponential 0.5s<<n capped at 8s.
fn transport_backoff_ms(attempt: u32) -> u64 {
    500_u64 << attempt.saturating_sub(1).min(4)
}

/// Additive jitter without a rand dependency: std seeds every `RandomState`
/// with per-instance randomness, so a fresh hasher's empty-state finish is
/// effectively random per call.
fn jitter_ms() -> u64 {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    RandomState::new().build_hasher().finish() % 1000
}

/// C6-A (W5 v2-R1-05): ceiling for honoring a provider Retry-After. A window
/// longer than this terminates the call early instead of retrying blind.
const RETRY_AFTER_CAP_SECS: u64 = 120;

/// C6-B (W5 v2-R1-05): when a 429 carries no usable Retry-After header, fall
/// back to long backoffs 30/60/120s (held at 120s) with jitter — at most this
/// many times per call, a dedicated cap separate from `max_retries` so the
/// short transport curve cannot burn the budget against a multi-minute window.
const RATE_LIMIT_FALLBACK_MAX: u32 = 5;

/// T0020／A′-1：**传输层错误的重试次数上限**（不含首次尝试）。
///
/// 与 `max_retries` 分开计：传输错误在这里拿 3 次尝试（1+2），不是 11 次。
/// 传输错误的每次失败都可能耗满请求超时（默认 360s），按上限算是 18 分钟，
/// 稳稳落在 runner 的 7200s 墙钟内；而 `max_retries=10` 的 66 分钟会被墙钟
/// 直接判成 AF，连工作区里已有的补丁都一起丢掉。
const TRANSPORT_RETRY_MAX: u32 = 2;

/// 传输错误还能不能再试一次：全局尝试不超 `max_retries`，且传输重试不超
/// `TRANSPORT_RETRY_MAX`（首发 1 次 + 重试 2 次 = 最多 3 次尝试）。
fn transport_retry_allowed(attempt: u32, max_retries: u32, transport_retries: u32) -> bool {
    attempt < max_retries && transport_retries < TRANSPORT_RETRY_MAX
}

fn rate_limit_fallback_backoff_ms(fallback_index: u32) -> u64 {
    const LONG_BACKOFFS_MS: [u64; 3] = [30_000, 60_000, 120_000];
    LONG_BACKOFFS_MS[(fallback_index.saturating_sub(1) as usize).min(2)] + jitter_ms()
}

/// C6-A1 (W5 v2-R1-05): `provider_response_error` used to read the body and
/// drop the response with its headers, physically losing Retry-After. Parse it
/// (delta-seconds or HTTP-date form) so it survives in the error params and
/// the retry loop can honor it.
fn parse_retry_after_header(headers: &reqwest::header::HeaderMap) -> Option<u64> {
    let raw = headers.get("Retry-After")?.to_str().ok()?.trim();
    if let Ok(secs) = raw.parse::<u64>() {
        return Some(secs);
    }
    chrono::DateTime::parse_from_rfc2822(raw)
        .ok()
        .map(|at| {
            let now = chrono::Utc::now();
            at.timestamp()
                .saturating_sub(now.timestamp())
                .max(0) as u64
        })
}

fn with_retry_after_param(error: BaseError, secs: u64) -> BaseError {
    let mut params = error.params().clone();
    params.insert("retry_after".to_string(), serde_json::json!(secs));
    crate::common::exception::build_error_with_params(
        StatusCode::ModelCallFailed,
        error.message(),
        params,
    )
}

/// C6-A2 semantics (W5 v2-R1-05): a rate-limit window longer than the backoff
/// cap gets an early, clear termination instead of blind retries against it —
/// the loop layer receives a non-retriable error whose message names the
/// window («限流窗口过长»).
fn rate_limit_window_too_long(error: BaseError, retry_after_secs: u64) -> BaseError {
    let mut params = error.params().clone();
    params.insert(
        "retry_after".to_string(),
        serde_json::json!(retry_after_secs),
    );
    params.insert("retriable".to_string(), serde_json::json!(false));
    crate::common::exception::build_error_with_params(
        StatusCode::ModelCallFailed,
        format!(
            "LLM rate limit window too long: Retry-After {}s exceeds the {}s backoff cap",
            retry_after_secs, RETRY_AFTER_CAP_SECS
        ),
        params,
    )
}

/// C4 (W5 v1-R1-04): the shared connection-retry loop behind the three entry
/// points. One attempt = send + status gate + `finish` (invoke paths parse and
/// validate here, so C1's retriable-annotated parse/structural failures are
/// consumed by this loop). Retries engage only on explicitly `retriable`
/// errors; backoff is 0.5s<<n capped at 8s, except 429/503 which honor
/// Retry-After up to `RETRY_AFTER_CAP_SECS` (C6-A) and headerless 429s which
/// take the long-backoff fallback (C6-B). Stream passes `finish` = identity:
/// once SSE bytes flow, interruptions belong to the rail/loop layers (W5-1
/// boundary).
async fn request_with_retry<T>(
    request: &reqwest::RequestBuilder,
    body: &serde_json::Value,
    max_retries: u32,
    runtime_diagnostics: bool,
    streaming: bool,
    operation: &'static str,
    finish: impl Fn(reqwest::Response)
        -> futures::future::BoxFuture<'static, Result<T, BaseError>>,
) -> Result<T, BaseError> {
    let mut attempt: u32 = 0;
    let mut rate_limit_fallbacks: u32 = 0;
    // T0020／A′-1：传输层重试单独计数，不与 `attempt` 共用预算（见
    // `TRANSPORT_RETRY_MAX`）。
    let mut transport_retries: u32 = 0;
    let mut http_sequence = 0;
    loop {
        let request = request.try_clone().ok_or_else(|| {
            // A non-replayable request cannot succeed on a retry (its body is
            // already consumed); keep it explicitly terminal.
            build_error_with_params(
                StatusCode::ModelCallFailed,
                format!("LLM {operation}: request is not replayable"),
                std::collections::HashMap::from([(
                    "retriable".to_string(),
                    serde_json::json!(false),
                )]),
            )
        })?;
        http_sequence += 1;
        let mut observation = crate::models::http_observation::Attempt::begin(http_sequence, streaming, body)?;
        match request.send().await {
            Ok(response) if response.status().is_success() => {
                let status = Some(response.status().as_u16());
                let error = match finish(response).await {
                    Ok(value) => { observation.end(if streaming { "headers_received" } else { "completed" }, status)?; return Ok(value); },
                    Err(error) => { observation.end("response_invalid", status)?; error },
                };
                if error_is_retriable(&error) && attempt < max_retries {
                    attempt += 1;
                    tokio::time::sleep(Duration::from_millis(transport_backoff_ms(attempt))).await;
                    continue;
                }
                return Err(error);
            }
            Ok(response) => {
                let status = response.status();
                observation.end("http_error", Some(status.as_u16()))?;
                if !runtime_diagnostics {
                    return Err(response_error(response, false, streaming).await);
                }
                // C6-A1: keep Retry-After instead of discarding it with the headers.
                let retry_after = if status.as_u16() == 429 || status.as_u16() == 503 {
                    parse_retry_after_header(response.headers())
                } else {
                    None
                };
                let error = provider_response_error(response).await;
                let error = match retry_after {
                    Some(secs) => with_retry_after_param(error, secs),
                    None => error,
                };
                if let Some(secs) = retry_after {
                    if secs.saturating_add(1) > RETRY_AFTER_CAP_SECS {
                        return Err(rate_limit_window_too_long(error, secs));
                    }
                    if attempt < max_retries {
                        attempt += 1;
                        let wait_ms = transport_backoff_ms(attempt)
                            .max(secs.saturating_add(1) * 1000);
                        tokio::time::sleep(Duration::from_millis(wait_ms)).await;
                        continue;
                    }
                    return Err(error);
                }
                // C6-B: headerless 429 takes the long-backoff fallback.
                if status.as_u16() == 429
                    && attempt < max_retries
                    && rate_limit_fallbacks < RATE_LIMIT_FALLBACK_MAX
                {
                    rate_limit_fallbacks += 1;
                    attempt += 1;
                    tokio::time::sleep(Duration::from_millis(rate_limit_fallback_backoff_ms(
                        rate_limit_fallbacks,
                    )))
                    .await;
                    continue;
                }
                if error_is_retriable(&error) && attempt < max_retries {
                    attempt += 1;
                    tokio::time::sleep(Duration::from_millis(transport_backoff_ms(attempt))).await;
                    continue;
                }
                return Err(error);
            }
            Err(e) => {
                observation.end("transport_error", None)?;
                let error = transport_error(e, runtime_diagnostics, operation);
                // T0020／A′-1：传输错误现在默认可重试，但只给独立的小预算
                // （`TRANSPORT_RETRY_MAX`），不跟着 `max_retries` 放大。
                if error_is_retriable(&error)
                    && transport_retry_allowed(attempt, max_retries, transport_retries)
                {
                    attempt += 1;
                    transport_retries += 1;
                    tokio::time::sleep(Duration::from_millis(transport_backoff_ms(attempt))).await;
                    continue;
                }
                return Err(error);
            }
        }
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

/// T0020／A′-1：传输层失败**默认可重试**。
///
/// 旧实现把可重试面收窄成 `is_timeout() || is_connect() || is_body()`，三者
/// 之外（`is_decode`／`is_request` 等）一律 `retriable:false` —— 网关一次
/// 半截响应或 502 就把整个 run 判死，而这类抖动正是重试能救回来的。
///
/// 新口径：只有**构造期错误**（`is_builder`：请求还没发出去，重试结果不会变）
/// 保持不可重试；其余传输错误标 `retriable:true` 并带上 `transport` 标记，
/// 由 [`request_with_retry`] 用**独立的小预算**（`TRANSPORT_RETRY_MAX`）约束，
/// 不吃主模型的 `max_retries`——否则 10 次 × 请求超时 360s ≈ 66 分钟，会撞死
/// runner 的 7200s 墙钟。
fn provider_transport_error(error: &reqwest::Error) -> BaseError {
    crate::common::exception::build_error_with_params(
        StatusCode::ModelCallFailed,
        "LLM transport failed",
        transport_error_params(error.is_builder()),
    )
}

/// Format an error with its full `source()` chain. reqwest's top-level
/// display ("error sending request for url (...)") hides the actual
/// transport cause (DNS / TCP / TLS); the chain carries the answer.
fn format_error_chain(error: &dyn std::error::Error) -> String {
    let mut chain = error.to_string();
    let mut current = error.source();
    while let Some(source) = current {
        chain.push_str("; caused by: ");
        chain.push_str(&source.to_string());
        current = source.source();
    }
    chain
}

/// [`provider_transport_error`] 的参数面，抽成纯函数以便单测（`reqwest::Error`
/// 没法直接构造）。
fn transport_error_params(is_builder: bool) -> std::collections::HashMap<String, serde_json::Value> {
    std::collections::HashMap::from([
        ("retriable".into(), serde_json::json!(!is_builder)),
        ("transport".into(), serde_json::json!(true)),
    ])
}

fn transport_error(error: reqwest::Error, runtime: bool, operation: &str) -> BaseError {
    if runtime {
        return provider_transport_error(&error);
    }
    let chain = format_error_chain(&error);
    log::error!("LLM {}: {}", operation, chain);
    build_error_with_cause(
        StatusCode::ModelCallFailed,
        format!("LLM {}: {}", operation, chain),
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
    // Non-runtime fallback: same rationale as `transport_error`.
    build_error_with_params(
        StatusCode::ModelCallFailed,
        format!("{}: status={}, body={}", label, status, body),
        std::collections::HashMap::from([("retriable".to_string(), serde_json::json!(false))]),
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

        // C1 (W4 v1-R1-02 family, parse-failure site): a 200 whose body fails
        // to parse is the gateway-flake shape (HTML error page / truncated
        // body) — transient, proven by cross-batch completions. Annotate
        // retriable (switched from `build_error_with_cause`, whose cause was
        // log-only; the message keeps the parse error and its prefix stays
        // byte-identical for `durable_model_error_message` mapping) so this
        // loop and the loop layer can retry it.
        let finish = |response: reqwest::Response| {
            Box::pin(async move {
                let response_json: serde_json::Value = response.json().await.map_err(|e| {
                    log::error!("Failed to parse LLM response: {}", e);
                    build_error_with_params(
                        StatusCode::ModelCallFailed,
                        format!("Failed to parse LLM response: {}", e),
                        std::collections::HashMap::from([(
                            "retriable".to_string(),
                            serde_json::json!(true),
                        )]),
                    )
                })?;
                Self::parse_invoke_response(&response_json)
            })
                as futures::future::BoxFuture<'static, Result<AssistantMessage, BaseError>>
        };
        request_with_retry(
            &request,
            &body,
            effective_max_retries(self.model_client_config.max_retries),
            self.runtime_diagnostics,
            false,
            "invoke request failed",
            finish,
        )
        .await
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

        // C1 (W4 v1-R1-02 family, parse-failure site) — same annotation as
        // `invoke`; see there for the rationale.
        let finish = |response: reqwest::Response| {
            Box::pin(async move {
                let response_json: serde_json::Value = response.json().await.map_err(|e| {
                    log::error!("Failed to parse LLM response: {}", e);
                    build_error_with_params(
                        StatusCode::ModelCallFailed,
                        format!("Failed to parse LLM response: {}", e),
                        std::collections::HashMap::from([(
                            "retriable".to_string(),
                            serde_json::json!(true),
                        )]),
                    )
                })?;
                Self::parse_invoke_response(&response_json)
            })
                as futures::future::BoxFuture<'static, Result<AssistantMessage, BaseError>>
        };
        request_with_retry(
            &request,
            &body,
            effective_max_retries(self.model_client_config.max_retries),
            self.runtime_diagnostics,
            false,
            "invoke request failed",
            finish,
        )
        .await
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
        let max_retries = effective_max_retries(self.model_client_config.max_retries);
        // Use reqwest's built-in SSE stream support via bytes_stream
        let stream = async_stream::stream! {
            // C4 (W5 v1-R1-04): the stream entry retries the connection/header
            // phase only — once SSE bytes flow, interruptions belong to the
            // rail/loop layers (W5-1 boundary), so `finish` is the identity.
            let finish = |response: reqwest::Response| {
                Box::pin(async move { Ok(response) })
                    as futures::future::BoxFuture<'static, Result<reqwest::Response, BaseError>>
            };
            let response = match request_with_retry(
                &request,
                &body,
                max_retries,
                runtime_diagnostics,
                true,
                "stream request failed",
                finish,
            )
            .await
            {
                Ok(r) => r,
                Err(e) => {
                    yield Err(e);
                    return;
                }
            };

            let mut buffer = String::new();

            let byte_stream = response.bytes_stream();
            use futures::StreamExt;

            let mut byte_stream = Box::pin(byte_stream);

            while let Some(chunk_result) = byte_stream.next().await {
                let bytes = match chunk_result {
                    Ok(b) => b,
                    Err(e) => {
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

    /// T0020／A′-1：传输错误默认可重试，只有构造期错误保持终局。
    #[test]
    fn transport_errors_are_retriable_unless_the_request_never_left() {
        let retriable = |is_builder| {
            transport_error_params(is_builder)["retriable"]
                .as_bool()
                .unwrap()
        };
        assert!(retriable(false), "网关抖动必须可重试");
        assert!(!retriable(true), "构造期错误重试结果不会变");
        assert_eq!(
            transport_error_params(false)["transport"],
            serde_json::json!(true),
            "传输错误必须带标记，才能拿独立预算"
        );
    }

    /// T0020／A′-1：传输重试不跟随 `max_retries`（默认被映射成 10），
    /// 最多 3 次尝试——否则 3+1 × 360s 会撞上 runner 的 7200s 墙钟。
    #[test]
    fn transport_retries_are_capped_independently_of_max_retries() {
        assert!(transport_retry_allowed(0, 10, 0));
        assert!(transport_retry_allowed(1, 10, 1));
        assert!(
            !transport_retry_allowed(2, 10, 2),
            "第 3 次重试必须被独立预算挡住，即使 max_retries 还有余额"
        );
        assert!(!transport_retry_allowed(0, 0, 0), "全局预算更小时以全局为准");
    }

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

    /// C1 (W4 v1-R1-02 family): the four parse/structural failure sites must
    /// be annotated retriable so the retry layers engage instead of killing
    /// the run at zero retries. Messages stay byte-identical —
    /// `durable_model_error_message` maps on them.
    #[test]
    fn parse_and_structural_failures_are_retriable() {
        let no_choices =
            OpenAIModelClient::parse_invoke_response(&serde_json::json!({})).unwrap_err();
        assert_eq!(no_choices.params()["retriable"], serde_json::json!(true));
        assert_eq!(no_choices.message(), "No choices in LLM response");

        let no_message = OpenAIModelClient::parse_invoke_response(&serde_json::json!({
            "choices": [{}]
        }))
        .unwrap_err();
        assert_eq!(no_message.params()["retriable"], serde_json::json!(true));
        assert_eq!(no_message.message(), "No message in LLM response choice");
    }

    /// W4-B / A0003 C2 guard: the retry-loop rewrites (Retry-After pass-through
    /// and the rate-limit-cap terminal error) keep their explicit flags so the
    /// default flip cannot change their meaning.
    #[test]
    fn retry_loop_rewrites_keep_explicit_retriable_flags() {
        let rate_limited = provider_http_error(reqwest::StatusCode::TOO_MANY_REQUESTS);
        let with_header = with_retry_after_param(rate_limited, 30);
        assert_eq!(with_header.params()["retriable"], serde_json::json!(true));
        assert_eq!(with_header.params()["retry_after"], serde_json::json!(30));

        let too_long = rate_limit_window_too_long(
            provider_http_error(reqwest::StatusCode::TOO_MANY_REQUESTS),
            300,
        );
        assert_eq!(too_long.params()["retriable"], serde_json::json!(false));
        assert_eq!(too_long.params()["retry_after"], serde_json::json!(300));
    }

    /// C4 (W5 v1-R1-04): the struct default (3, i.e. never configured) maps to
    /// the batch-pinned effective default 10; explicit values pass through.
    #[test]
    fn effective_max_retries_defaults_to_ten() {
        assert_eq!(effective_max_retries(3), 10);
        assert_eq!(effective_max_retries(5), 5);
        assert_eq!(effective_max_retries(0), 0);
    }

    /// C4/W5-1 curve: exponential 0.5s<<n capped at 8s.
    #[test]
    fn transport_backoff_caps_at_eight_seconds() {
        assert_eq!(transport_backoff_ms(1), 500);
        assert_eq!(transport_backoff_ms(2), 1000);
        assert_eq!(transport_backoff_ms(3), 2000);
        assert_eq!(transport_backoff_ms(5), 8000);
        assert_eq!(transport_backoff_ms(9), 8000);
    }

    /// C6-A1 (W5 v2-R1-05): Retry-After parses in both wire forms.
    #[test]
    fn retry_after_header_parses_seconds_and_http_date() {
        let mut headers = reqwest::header::HeaderMap::new();
        headers.insert("Retry-After", reqwest::header::HeaderValue::from_static("37"));
        assert_eq!(parse_retry_after_header(&headers), Some(37));

        let mut headers = reqwest::header::HeaderMap::new();
        headers.insert(
            "Retry-After",
            reqwest::header::HeaderValue::from_static("Wed, 21 Oct 2099 07:28:00 GMT"),
        );
        let secs = parse_retry_after_header(&headers).expect("http-date parses");
        assert!(secs > 0);

        let mut headers = reqwest::header::HeaderMap::new();
        headers.insert(
            "Retry-After",
            reqwest::header::HeaderValue::from_static("not-a-date"),
        );
        assert_eq!(parse_retry_after_header(&headers), None);
        assert_eq!(parse_retry_after_header(&reqwest::header::HeaderMap::new()), None);
    }

    /// C6-B (W5 v2-R1-05): headerless 429 fallback walks 30/60/120s (held) with
    /// jitter, capped by its own dedicated budget.
    #[test]
    fn rate_limit_fallback_walks_long_backoffs() {
        assert_eq!(RATE_LIMIT_FALLBACK_MAX, 5);
        let first = rate_limit_fallback_backoff_ms(1);
        assert!((30_000..31_000).contains(&first), "first={first}");
        let second = rate_limit_fallback_backoff_ms(2);
        assert!((60_000..61_000).contains(&second), "second={second}");
        for index in 3..=RATE_LIMIT_FALLBACK_MAX {
            let wait = rate_limit_fallback_backoff_ms(index);
            assert!((120_000..121_000).contains(&wait), "wait={wait}");
        }
    }

    /// C6-A2 (W5 v2-R1-05): a window beyond the cap terminates early —
    /// non-retriable, with the window carried in params and the message.
    #[test]
    fn rate_limit_window_too_long_terminates_non_retriable() {
        let error = provider_http_error(reqwest::StatusCode::TOO_MANY_REQUESTS);
        let terminated = rate_limit_window_too_long(error, 300);
        assert_eq!(terminated.params()["retriable"], serde_json::json!(false));
        assert_eq!(terminated.params()["retry_after"], serde_json::json!(300));
        assert_eq!(terminated.params()["http_status"], serde_json::json!(429));
        assert!(terminated.message().contains("rate limit window too long"));
    }
}
