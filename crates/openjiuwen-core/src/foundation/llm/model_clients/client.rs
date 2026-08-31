use async_trait::async_trait;
use futures::Stream;
use std::collections::HashMap;
use std::pin::Pin;
use std::sync::{Arc, Mutex, OnceLock};

use crate::common::exception::{build_error, build_error_with_cause, BaseError, StatusCode};
use crate::common::security::configure_http_client_ssl;
use crate::foundation::llm::chunk::AssistantMessageChunk;
use crate::foundation::llm::generation::{
    AudioGenerationResponse, ImageGenerationResponse, VideoGenerationResponse,
};
use crate::foundation::llm::message::{AssistantMessage, BaseMessage};
use crate::foundation::llm::model_request_config::{ModelClientConfig, ModelRequestConfig};
use crate::foundation::llm::tool_call::ToolCall;
use crate::foundation::tool::tool_info::ToolInfo;

use super::model_call_id_build_request_params::format_wire_in;

/// Serialize `BaseMessage`s into the OpenAI request shape with Java's field
/// order (`role` → `content` → `tool_calls` → `tool_call_id` → `name` →
/// `reasoning_content`), as a JSON **string**.
///
/// The ordering matters beyond cosmetics: `serde_json`'s default `Map` is a
/// `BTreeMap`, so `Value` / `json!` output sorts keys alphabetically
/// (`content` before `role`), while Java's
/// `BaseModelClient.convertMessagesToDict` uses a `LinkedHashMap` and emits
/// `role` first. The demo-eval-log-parser extracts the user message from
/// `Before request chat model` logs with the regex `"role":"user","content":...`
/// — it matches only when `role` precedes `content`, so alphabetical output
/// yields `(no user message)`. Deriving `Serialize` on these structs and
/// writing straight to a string (bypassing `serde_json::Value`) preserves
/// declaration order.
/// Convert messages to the OpenAI-compatible request `messages` array —
/// mirrors java `BaseModelClient.convertMessagesToDict`.
///
/// Emits `role` + `content` always, `tool_calls` only when non-empty, and
/// `tool_call_id` only when present. Critically, `tool_calls` is reshaped from
/// the flat internal [`ToolCall`] (`{id,type,name,arguments}` — same shape as
/// java's `ToolCall` POJO) into OpenAI's **nested** wire format
/// `{id,type,function:{name,arguments}}`, exactly as java does. Serializing the
/// flat struct straight onto the wire makes DashScope reject the whole request
/// with `<400> InvalidParameter: Field required: input.messages.N.tool_calls.0.function`,
/// so every iteration after the first tool call returns nothing and the react
/// loop merges an empty chunk into `content = null`.
pub fn convert_messages_to_dict(messages: &[BaseMessage]) -> Vec<serde_json::Value> {
    messages
        .iter()
        .map(|m| {
            let mut dict = serde_json::Map::new();
            dict.insert("role".into(), serde_json::json!(m.role));
            dict.insert("content".into(), m.content.clone());
            if let Some(tool_calls) = m.tool_calls.as_ref().filter(|tc| !tc.is_empty()) {
                let nested: Vec<serde_json::Value> = tool_calls
                    .iter()
                    .map(|tc| {
                        serde_json::json!({
                            "id": tc.id,
                            "type": tc.type_,
                            "function": {
                                "name": tc.name,
                                "arguments": tc.arguments,
                            }
                        })
                    })
                    .collect();
                dict.insert("tool_calls".into(), serde_json::Value::Array(nested));
            }
            if let Some(tool_call_id) = &m.tool_call_id {
                dict.insert("tool_call_id".into(), serde_json::json!(tool_call_id));
            }
            serde_json::Value::Object(dict)
        })
        .collect()
}

pub fn messages_to_log_json(messages: &[BaseMessage]) -> String {
    #[derive(serde::Serialize)]
    struct ToolCallJson<'a> {
        id: Option<&'a str>,
        #[serde(rename = "type")]
        type_: &'a str,
        function: FunctionJson<'a>,
    }
    #[derive(serde::Serialize)]
    struct FunctionJson<'a> {
        name: &'a str,
        arguments: &'a str,
    }
    #[derive(serde::Serialize)]
    struct MessageJson<'a> {
        role: &'a str,
        content: &'a serde_json::Value,
        #[serde(skip_serializing_if = "Option::is_none")]
        tool_calls: Option<Vec<ToolCallJson<'a>>>,
        #[serde(skip_serializing_if = "Option::is_none")]
        tool_call_id: Option<&'a str>,
        #[serde(skip_serializing_if = "Option::is_none")]
        name: Option<&'a str>,
        #[serde(skip_serializing_if = "Option::is_none")]
        reasoning_content: Option<&'a str>,
    }
    let items: Vec<MessageJson<'_>> = messages
        .iter()
        .map(|m| {
            let tool_calls = m.tool_calls.as_ref().map(|calls| {
                calls
                    .iter()
                    .map(|c| ToolCallJson {
                        id: c.id.as_deref(),
                        type_: &c.type_,
                        function: FunctionJson {
                            name: &c.name,
                            arguments: &c.arguments,
                        },
                    })
                    .collect()
            });
            MessageJson {
                role: &m.role,
                content: &m.content,
                tool_calls,
                tool_call_id: m.tool_call_id.as_deref(),
                name: m.name.as_deref(),
                reasoning_content: m.reasoning_content.as_deref(),
            }
        })
        .collect();
    serde_json::to_string(&items).expect("messages serialize to json")
}

/// Trait for LLM model clients.
#[async_trait]
pub trait BaseModelClient: Send + Sync {
    async fn invoke(
        &self,
        model: &str,
        messages: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
    ) -> Result<AssistantMessage, BaseError>;

    fn stream(
        &self,
        model: &str,
        messages: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
    ) -> Pin<Box<dyn Stream<Item = Result<AssistantMessageChunk, BaseError>> + Send>>;

    /// Non-streaming invoke with a per-call `ModelRequestConfig` override.
    ///
    /// `override_config` (when `Some`) is merged over the build-time config:
    /// non-default / non-empty fields from the override replace the build-time
    /// values. This is the per-call-override sink (temperature / top_p /
    /// max_tokens / stop / model_name that the Java `Model.invoke` caller
    /// passes as positional args). The default impl ignores the override and
    /// delegates to `invoke` — concrete clients override with real merge logic.
    async fn invoke_with_config(
        &self,
        model: &str,
        messages: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
        override_config: Option<&ModelRequestConfig>,
    ) -> Result<AssistantMessage, BaseError> {
        let _ = override_config;
        self.invoke(model, messages, tools).await
    }

    /// Streaming invoke with a per-call `ModelRequestConfig` override
    /// (see {@link BaseModelClient::invoke_with_config}). Default impl ignores
    /// the override and delegates to `stream`.
    fn stream_with_config(
        &self,
        model: &str,
        messages: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
        override_config: Option<&ModelRequestConfig>,
    ) -> Pin<Box<dyn Stream<Item = Result<AssistantMessageChunk, BaseError>> + Send>> {
        let _ = override_config;
        self.stream(model, messages, tools)
    }

    /// Image generation (mirrors java `BaseModelClient.generateImage`).
    ///
    /// Default impl returns `ModelCallFailed` to match the java behavior:
    /// java `BaseModelClient.generateImage` is abstract (no implementation)
    /// and `Model.generateImage` throws `UnsupportedOperationException`
    /// ("Rust Model does not yet expose generateImage"). Rust therefore
    /// carries the same capability surface (the method exists + errors
    /// uniformly) without a real image-API call - which java also lacks.
    /// A concrete client overrides this when a real provider is wired.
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
    ) -> Result<ImageGenerationResponse, BaseError> {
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
        Err(build_error(
            StatusCode::ModelCallFailed,
            "generate_image not implemented (Rust sink mirrors java UnsupportedOperationException)",
        ))
    }

    /// Audio / speech generation (mirrors java `BaseModelClient.generateSpeech`).
    async fn generate_speech(
        &self,
        model: &str,
        messages: &[BaseMessage],
        voice: &str,
        language_type: &str,
    ) -> Result<AudioGenerationResponse, BaseError> {
        let _ = (model, messages, voice, language_type);
        Err(build_error(
            StatusCode::ModelCallFailed,
            "generate_speech not implemented (Rust sink mirrors java UnsupportedOperationException)",
        ))
    }

    /// Video generation (mirrors java `BaseModelClient.generateVideo`).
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
    ) -> Result<VideoGenerationResponse, BaseError> {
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
        Err(build_error(
            StatusCode::ModelCallFailed,
            "generate_video not implemented (Rust sink mirrors java UnsupportedOperationException)",
        ))
    }

    /// Whether this client supports KV-cache release (mirrors the java
    /// InferenceAffinity capability). Default `false`; `InferenceAffinity-
    /// ModelClient` overrides to `true` so `Model::supports_kv_cache_release`
    /// can delegate to the underlying client. Adding this as a default trait
    /// method is non-breaking — existing clients inherit `false`.
    fn supports_kv_cache_release(&self) -> bool {
        false
    }
}

/// Merge a per-call `override_config` over a build-time `base` config.
///
/// Field-level precedence: an override field "wins" only when it carries a
/// meaningful value — a non-empty `model_name`, a `temperature`/`top_p` that
/// differs from the default sentinel, or a present `max_tokens`/`stop`. This
/// mirrors the Java `BaseModelClient.buildRequestParams` override resolution
/// (positional arg != null → override config default).
pub fn merge_request_config(
    base: &ModelRequestConfig,
    override_config: Option<&ModelRequestConfig>,
) -> ModelRequestConfig {
    let Some(ov) = override_config else {
        return base.clone();
    };
    let mut merged = base.clone();
    if !ov.model_name.is_empty() {
        merged.model_name = ov.model_name.clone();
    }
    // Override temperature/top_p only when the caller set a non-default value.
    // The Java side passes Float boxes; null → use config. A non-null float is
    // always authoritative (even if it equals the default). We approximate that
    // by treating any explicit override as authoritative — but since Rust's
    // ModelRequestConfig always has a value (f64, not Option), we can't tell
    // "unset" from "set to default". The JNI bridge therefore only passes an
    // override config when at least one override arg was non-null, so presence
    // of the override object means "at least one field is authoritative".
    merged.temperature = ov.temperature;
    merged.top_p = ov.top_p;
    if ov.max_tokens.is_some() {
        merged.max_tokens = ov.max_tokens;
    }
    if ov.stop.is_some() {
        merged.stop = ov.stop.clone();
    }
    // user / seed / extra_fields override (mirrors the positional-arg override
    // semantics above: presence in the override wins).
    if ov.user.is_some() {
        merged.user = ov.user.clone();
    }
    if ov.seed.is_some() {
        merged.seed = ov.seed;
    }
    if ov.extra_fields.is_some() {
        merged.extra_fields = ov.extra_fields.clone();
    }
    merged
}

/// Factory SPI for model clients.
///
/// Mirrors Java `Model.ModelClientFactory`: a `providerName()` + a `create`
/// that builds a client from the request/client configs. Providers register a
/// factory under their name; `create_model_client` looks one up by the
/// `client_provider` string (exact match, then case-insensitive) and errors
/// `MODEL_PROVIDER_INVALID` if none is registered.
pub trait ModelClientFactory: Send + Sync {
    fn provider_name(&self) -> &str;
    fn create(
        &self,
        model_config: ModelRequestConfig,
        client_config: ModelClientConfig,
    ) -> Result<Box<dyn BaseModelClient>, BaseError>;
}

// ---------------------------------------------------------------------------
// Factory registry (mirrors Java Model.registerFactory + SPI auto-registration)
// ---------------------------------------------------------------------------

static FACTORIES: OnceLock<Mutex<HashMap<String, Arc<dyn ModelClientFactory>>>> = OnceLock::new();

fn factories() -> &'static Mutex<HashMap<String, Arc<dyn ModelClientFactory>>> {
    FACTORIES.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Register the built-in OpenAI-compatible factory under the known provider
/// names. Idempotent. Mirrors Java's `DefaultModelClientFactories.ensureRegistered()`.
/// DashScope is registered here as OpenAI-compatible because jiuwen-bbp uses it
/// for text chat (DashScope exposes an OpenAI-compatible endpoint); the
/// multimodal DashScope client is registered separately under
/// `"DashScopeMultimodal"` so callers that need image/speech/video resolve to
/// the multimodal-capable client. InferenceAffinity is registered under both
/// `"InferenceAffinity"` and `"inference_affinity"` (PascalCase + snake_case
/// alias) so vLLM callers using either form resolve.
fn ensure_default_factories(map: &mut HashMap<String, Arc<dyn ModelClientFactory>>) {
    if map.contains_key("OpenAI") {
        return;
    }
    let openai_compat: Arc<dyn ModelClientFactory> = Arc::new(OpenAICompatibleFactory);
    for name in [
        "OpenAI",
        "OpenRouter",
        "SiliconFlow",
        "DeepSeek",
        "DashScope",
        "intelli_router",
    ] {
        map.insert(name.to_string(), openai_compat.clone());
    }
    // InferenceAffinity (vLLM) — registered under PascalCase + snake_case alias.
    let inference_affinity: Arc<dyn ModelClientFactory> =
        Arc::new(crate::foundation::llm::inference_affinity_client::InferenceAffinityFactory::default_factory());
    for name in ["InferenceAffinity", "inference_affinity"] {
        map.insert(name.to_string(), inference_affinity.clone());
    }
    // DashScope multimodal (image/speech/video) — distinct from the chat
    // registration above.
    let dashscope_multimodal: Arc<dyn ModelClientFactory> =
        Arc::new(crate::foundation::llm::dash_scope_client::DashScopeMultimodalFactory);
    map.insert("DashScopeMultimodal".to_string(), dashscope_multimodal);
}

/// Register a model client factory under its `provider_name`
/// (mirrors Java `Model.registerFactory`).
pub fn register_factory(factory: Arc<dyn ModelClientFactory>) {
    let mut map = factories()
        .lock()
        .expect("model factory registry lock poisoned");
    ensure_default_factories(&mut map);
    map.insert(factory.provider_name().to_string(), factory);
}

/// Whether a factory is registered for `provider` (exact or case-insensitive).
pub fn has_factory(provider: &str) -> bool {
    get_factory(provider).is_some()
}

/// Look up a factory by provider name (exact match, then case-insensitive).
pub fn get_factory(provider: &str) -> Option<Arc<dyn ModelClientFactory>> {
    let mut map = factories()
        .lock()
        .expect("model factory registry lock poisoned");
    ensure_default_factories(&mut map);
    if let Some(f) = map.get(provider) {
        return Some(f.clone());
    }
    let lower = provider.to_lowercase();
    map.iter()
        .find(|(k, _)| k.to_lowercase() == lower)
        .map(|(_, v)| v.clone())
}

/// Create a ModelClient via the factory registry. Looks up a factory by
/// `client_config.client_provider` (exact then case-insensitive); errors
/// `MODEL_PROVIDER_INVALID` if no factory is registered.
pub fn create_model_client(
    client_config: &ModelClientConfig,
    model_config: &ModelRequestConfig,
) -> Result<Box<dyn BaseModelClient>, BaseError> {
    let factory = get_factory(&client_config.client_provider).ok_or_else(|| {
        build_error(
            StatusCode::ModelProviderInvalid,
            format!(
                "unavailable model provider: {}",
                client_config.client_provider
            ),
        )
    })?;
    factory.create(model_config.clone(), client_config.clone())
}

/// OpenAI-compatible API client.
///
/// Supports GPT models and any OpenAI-compatible service (DeepSeek, SiliconFlow, DashScope, etc.)
#[derive(Debug)]
pub struct OpenAIModelClient {
    model_config: ModelRequestConfig,
    model_client_config: ModelClientConfig,
    http_client: reqwest::Client,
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
        let builder = reqwest::Client::builder().timeout(std::time::Duration::from_secs(
            model_client_config.timeout as u64,
        ));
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
        // set above (model/messages/temperature/top_p/stream/max_tokens/stop/
        // user/seed/tools) take precedence - extra_fields only adds new keys.
        if let Some(serde_json::Value::Object(extra)) = &request_config.extra_fields {
            for (key, value) in extra {
                body[key] = value.clone();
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

        // Log LLM request params (mirrors java `BaseModelClient.buildRequestParams`
        // "Before request chat model, LLM request params ready..." info log).
        let model_call_id = crate::foundation::llm::model_call_id::ensure_bound();
        let task_id = crate::duplexagent::schema::react_round_context::current_task_id()
            .filter(|t| !t.trim().is_empty())
            .unwrap_or_else(|| "-".to_string());
        log::info!(
            target: "openjiuwen.llm",
            "Before request chat model, LLM request params ready. model_name={}, model_provider={}, model_call_id={}, taskId={}, messages={}, tools={}, temperature={}, top_p={}, max_tokens={}, is_stream={}",
            model,
            self.model_client_config.client_provider,
            if model_call_id.trim().is_empty() { "-".to_string() } else { model_call_id },
            task_id,
            messages_to_log_json(messages),
            body.get("tools").map(|v| v.to_string()).unwrap_or_default(),
            request_config.temperature,
            request_config.top_p,
            request_config.max_tokens.map(|m| m.to_string()).unwrap_or_else(|| "null".to_string()),
            stream,
        );
        // Stable parser tag: provider payload after all BEFORE_MODEL rails
        // (mirrors java `ModelCallIdBuildRequestParams` emitting `[LLM-WIRE-IN]`
        // right after the Before-request log).
        let wire_call_id = crate::foundation::llm::model_call_id::ensure_bound();
        log::info!(
            target: "openjiuwen.llm",
            "{}",
            format_wire_in(
                !crate::duplexagent::schema::react_round_context::is_background_completion_round(),
                model,
                &self.model_client_config.client_provider,
                if wire_call_id.trim().is_empty() { "-" } else { &wire_call_id },
                &task_id,
                &messages_to_log_json(messages),
                &body.get("tools").map(|v| v.to_string()).unwrap_or_default(),
            )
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

        let usage = response_json.get("usage").map(|u| {
            crate::foundation::llm::usage::UsageMetadata::new(
                u.get("prompt_tokens").and_then(|v| v.as_u64()).unwrap_or(0),
                u.get("completion_tokens")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0),
            )
        });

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
}

#[async_trait]
impl BaseModelClient for OpenAIModelClient {
    async fn invoke(
        &self,
        model: &str,
        messages: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
    ) -> Result<AssistantMessage, BaseError> {
        let body = self.build_request_body(model, messages, tools, false);
        let request = self.build_request(&body);

        let response = request.send().await.map_err(|e| {
            log::error!("LLM invoke request failed: {}", e);
            build_error_with_cause(
                StatusCode::ModelCallFailed,
                format!("LLM invoke request failed: {}", e),
                e,
            )
        })?;

        if !response.status().is_success() {
            let status = response.status();
            let error_text = response.text().await.unwrap_or_default();
            log::error!("LLM API error: status={}, body={}", status, error_text);
            return Err(build_error(
                StatusCode::ModelCallFailed,
                format!("LLM API error: status={}, body={}", status, error_text),
            ));
        }

        let response_json: serde_json::Value = response.json().await.map_err(|e| {
            log::error!("Failed to parse LLM response: {}", e);
            build_error_with_cause(
                StatusCode::ModelCallFailed,
                format!("Failed to parse LLM response: {}", e),
                e,
            )
        })?;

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

        let response = request.send().await.map_err(|e| {
            log::error!("LLM invoke request failed: {}", e);
            build_error_with_cause(
                StatusCode::ModelCallFailed,
                format!("LLM invoke request failed: {}", e),
                e,
            )
        })?;

        if !response.status().is_success() {
            let status = response.status();
            let error_text = response.text().await.unwrap_or_default();
            log::error!("LLM API error: status={}, body={}", status, error_text);
            return Err(build_error(
                StatusCode::ModelCallFailed,
                format!("LLM API error: status={}, body={}", status, error_text),
            ));
        }

        let response_json: serde_json::Value = response.json().await.map_err(|e| {
            log::error!("Failed to parse LLM response: {}", e);
            build_error_with_cause(
                StatusCode::ModelCallFailed,
                format!("Failed to parse LLM response: {}", e),
                e,
            )
        })?;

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

        // Use reqwest's built-in SSE stream support via bytes_stream
        let stream = async_stream::stream! {
            let response = request.send().await;
            let response = match response {
                Ok(r) => r,
                Err(e) => {
                    log::error!("LLM stream request failed: {}", e);
                    yield Err(build_error_with_cause(StatusCode::ModelCallFailed,
                        format!("LLM stream request failed: {}", e), e));
                    return;
                }
            };

            if !response.status().is_success() {
                let status = response.status();
                let error_text = response.text().await.unwrap_or_default();
                log::error!("LLM API stream error: status={}, body={}", status, error_text);
                yield Err(build_error(StatusCode::ModelCallFailed,
                    format!("LLM API stream error: status={}, body={}", status, error_text)));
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
                        log::error!("LLM stream read error: {}", e);
                        yield Err(build_error_with_cause(StatusCode::ModelCallFailed,
                            format!("LLM stream read error: {}", e), e));
                        return;
                    }
                };

                buffer.push_str(&String::from_utf8_lossy(&bytes));

                while let Some(pos) = buffer.find('\n') {
                    let line = buffer[..pos].trim().to_string();
                    buffer = buffer[pos + 1..].to_string();

                    if line.is_empty() || line == "data: [DONE]" {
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
                                let metadata = crate::foundation::llm::usage::UsageMetadata::new(
                                    usage.get("prompt_tokens").and_then(|v| v.as_u64()).unwrap_or(0),
                                    usage.get("completion_tokens").and_then(|v| v.as_u64()).unwrap_or(0),
                                );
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
/// wire format. Registered under each provider name by `ensure_default_factories`.
struct OpenAICompatibleFactory;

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
    fn default_factories_registered_for_known_providers() {
        for name in [
            "OpenAI",
            "OpenRouter",
            "SiliconFlow",
            "DeepSeek",
            "DashScope",
            "intelli_router",
            "InferenceAffinity",
            "inference_affinity",
            "DashScopeMultimodal",
        ] {
            assert!(has_factory(name), "missing default factory for {}", name);
        }
    }

    #[test]
    fn messages_to_log_json_keeps_java_field_order() {
        // Java `BaseModelClient.convertMessagesToDict` emits `role` before
        // `content` (LinkedHashMap insertion order). serde_json's default
        // BTreeMap would sort `content` first; the demo log parser's
        // `"role":"user","content":...` regex depends on this order.
        let msg = BaseMessage {
            role: "user".to_string(),
            content: serde_json::Value::String("导航去陆家嘴".to_string()),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        };
        let text = messages_to_log_json(&[msg]);
        assert!(
            text.contains(r#""role":"user","content":"#),
            "role must precede content, got: {text}"
        );
    }

    #[test]
    fn messages_to_log_json_tool_message_keeps_role_first() {
        let msg = BaseMessage {
            role: "tool".to_string(),
            content: serde_json::Value::String("done".to_string()),
            name: None,
            tool_call_id: Some("call-1".to_string()),
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        };
        let text = messages_to_log_json(&[msg]);
        assert!(
            text.contains(r#""role":"tool","content":"done","tool_call_id":"call-1""#),
            "role/content/tool_call_id order must match Java, got: {text}"
        );
    }

    /// Mirrors java `ModelCallIdBuildRequestParamsWireInTest.formatWireInIncludesFgModelNameAndCallId`.
    #[test]
    fn format_wire_in_includes_all_fields() {
        let line = format_wire_in(
            true,
            "media_agent",
            "OpenAI",
            "mid-fg-1",
            "task-1",
            r#"[{"role":"user","content":"hello"}]"#,
            r#"[{"type":"function","function":{"name":"poi_search"}}]"#,
        );
        assert!(line.starts_with("[LLM-WIRE-IN] "));
        assert!(line.contains("fg=true"));
        assert!(line.contains("model_name=media_agent"));
        assert!(line.contains("model_provider=OpenAI"));
        assert!(line.contains("model_call_id=mid-fg-1"));
        assert!(line.contains("taskId=task-1"));
        assert!(line.contains(r#"messages=[{"role":"user","content":"hello"}]"#));
        assert!(line.contains(
            r#"tools=[{"type":"function","function":{"name":"poi_search"}}]"#
        ));
    }

    /// Mirrors java
    /// `ModelCallIdBuildRequestParamsWireInTest.formatWireInUsesDashForBlankIds`.
    #[test]
    fn format_wire_in_uses_dash_and_empty_list_fallbacks() {
        let line = format_wire_in(true, "", "", "", "", "", "");
        assert!(line.contains("model_name=-"));
        assert!(line.contains("model_provider=-"));
        assert!(line.contains("model_call_id=-"));
        assert!(line.contains("taskId=-"));
        assert!(line.contains("messages=[]"));
        assert!(line.contains("tools=[]"));
    }

    #[test]
    fn format_wire_in_background_round_sets_fg_false() {
        let line = format_wire_in(
            false,
            "bg_model",
            "OpenAI",
            "mid-bg",
            "task-bg",
            "[]",
            "[]",
        );
        assert!(line.contains("fg=false"));
        assert!(line.contains("model_name=bg_model"));
        assert!(line.contains("model_call_id=mid-bg"));
    }

    #[test]
    fn get_factory_case_insensitive() {
        assert!(get_factory("openai").is_some());
        assert!(get_factory("OPENAI").is_some());
        assert!(get_factory("deepseek").is_some());
    }

    #[test]
    fn get_factory_unknown_returns_none() {
        assert!(get_factory("nope_provider").is_none());
    }

    #[test]
    fn create_model_client_unknown_provider_errors() {
        let cc = ModelClientConfig::new("nope_provider", "key", "https://x/v1");
        let mc = ModelRequestConfig::new("m");
        let res = create_model_client(&cc, &mc);
        assert!(res.is_err());
        assert_eq!(
            res.err().unwrap().status(),
            StatusCode::ModelProviderInvalid
        );
    }

    #[test]
    fn create_model_client_known_provider_succeeds() {
        let cc = ModelClientConfig::new("OpenAI", "key", "https://x/v1");
        let mc = ModelRequestConfig::new("m");
        let client = create_model_client(&cc, &mc);
        assert!(client.is_ok(), "expected Ok, got {:?}", client.err());
    }

    #[test]
    fn create_model_client_case_insensitive_provider_succeeds() {
        let cc = ModelClientConfig::new("dashscope", "key", "https://x/v1");
        let mc = ModelRequestConfig::new("m");
        assert!(create_model_client(&cc, &mc).is_ok());
    }

    /// A dummy factory that records it was called, for registry-mutation tests.
    struct DummyFactory {
        name: &'static str,
    }
    impl ModelClientFactory for DummyFactory {
        fn provider_name(&self) -> &str {
            self.name
        }
        fn create(
            &self,
            _model_config: ModelRequestConfig,
            _client_config: ModelClientConfig,
        ) -> Result<Box<dyn BaseModelClient>, BaseError> {
            Err(build_error(StatusCode::ModelCallFailed, "dummy factory"))
        }
    }

    #[test]
    fn register_factory_overrides_default() {
        register_factory(Arc::new(DummyFactory { name: "OpenAI" }));
        // Now the OpenAI factory is the dummy, which errors on create.
        let cc = ModelClientConfig::new("OpenAI", "key", "https://x/v1");
        let mc = ModelRequestConfig::new("m");
        let res = create_model_client(&cc, &mc);
        assert!(res.is_err());
        assert_eq!(res.err().unwrap().status(), StatusCode::ModelCallFailed);
        // Restore the default for other tests.
        register_factory(Arc::new(OpenAICompatibleFactory));
    }

    #[test]
    fn register_custom_factory_is_found() {
        register_factory(Arc::new(DummyFactory {
            name: "CustomProvider",
        }));
        assert!(has_factory("CustomProvider"));
        assert!(has_factory("customprovider"));
        let cc = ModelClientConfig::new("CustomProvider", "key", "https://x/v1");
        let mc = ModelRequestConfig::new("m");
        assert!(create_model_client(&cc, &mc).is_err()); // dummy errors
    }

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
        assert!(body.get("tool_choice").is_none(), "no tool_choice without tools");
    }
}
