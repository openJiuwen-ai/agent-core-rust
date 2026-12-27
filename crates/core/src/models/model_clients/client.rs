//! 模型客户端**面**（provider 无关部分）——镜像 Java
//! `com.openjiuwen.core.foundation.llm.model_clients` 的共享层。
//!
//! **物理拆自原 `client.rs`（《jiuwen-core-feature切分-方案与计划》§3.2 models 组
//! 前置重构）**：本文件只留**面**——`BaseModelClient` / `ModelClientFactory` 两个 trait、
//! 消息转换（`convert_messages_to_dict` / `messages_to_log_json`）、配置合并
//! （`merge_request_config`）与**工厂注册表**（`register_factory` / `has_factory` /
//! `get_factory` / `create_model_client`）——即 `models-core`（隐式恒开）。
//! 具体 provider 各自出图：OpenAI 兼容客户端见 [`super::openai_client`]（随
//! `models-openai`），DashScope 多模态 / InferenceAffinity / 宿主回调式 Custom 各自
//! 有独立文件。
use async_trait::async_trait;
use futures::Stream;
use std::collections::HashMap;
use std::pin::Pin;
use std::sync::{Arc, Mutex, OnceLock};

use crate::common::exception::{build_error, build_error_with_params, BaseError, StatusCode};
use crate::models::chunk::AssistantMessageChunk;
use crate::models::generation::{
    AudioGenerationResponse, ImageGenerationResponse, VideoGenerationResponse,
};
use crate::models::message::{AssistantMessage, BaseMessage};
use crate::models::model_request_config::{ModelClientConfig, ModelRequestConfig};
use crate::tools::tool_info::ToolInfo;

// Tests only — production request paths emit the wire tag from the aware layer
// (see `model_call_id_aware_openai_compatible_model_client`).
#[cfg(test)]
use super::model_call_id_build_request_params::format_wire_in;

/// Serialize `BaseMessage`s into the OpenAI request shape with Java's field
/// order (`role` → `content` → `tool_calls` → `tool_call_id` → `name` →
/// `reasoning_content`), as a JSON **string**.
///
/// The ordering matters beyond cosmetics: the
/// `BaseModelClient.convertMessagesToDict` reference uses a `LinkedHashMap` and
/// emits `role` first, and the demo-eval-log-parser extracts the user message
/// from `Before request chat model` logs with the regex
/// `"role":"user","content":...` — it matches only when `role` precedes
/// `content`. `serde_json::Map` is `IndexMap`-backed workspace-wide
/// (`preserve_order`), so `Value` / `json!` would keep insertion order too;
/// deriving `Serialize` on these structs and writing straight to a string
/// (bypassing `serde_json::Value`) is kept because it pins the field order at
/// the type level, independent of that feature.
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

/// 保留 Java 日志的字段顺序，仅在序列化日志时隐藏凭据。
pub fn messages_to_log_json(messages: &[BaseMessage]) -> String {
    use crate::common::logging::ojw_log_support::redact_value;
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
        arguments: serde_json::Value,
    }
    #[derive(serde::Serialize)]
    struct MessageJson<'a> {
        role: &'a str,
        content: serde_json::Value,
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
                            arguments: {
                                let mut args = serde_json::Value::String(c.arguments.clone());
                                redact_value(&mut args);
                                args
                            },
                        },
                    })
                    .collect()
            });
            let mut content = m.content.clone();
            redact_value(&mut content);
            MessageJson {
                role: &m.role,
                content,
                tool_calls,
                tool_call_id: m.tool_call_id.as_deref(),
                name: m.name.as_deref(),
                reasoning_content: m.reasoning_content.as_deref(),
            }
        })
        .collect();
    serde_json::to_string(&items).expect("messages serialize to json")
}

/// Capability stubs mirror java `UnsupportedOperationException`: the method
/// exists but no provider can serve it, so retrying the same model call can
/// never succeed. Explicitly non-retriable under the W4-B default flip.
fn not_implemented(operation: &str) -> BaseError {
    build_error_with_params(
        StatusCode::ModelCallFailed,
        format!(
            "{} not implemented (Rust sink mirrors java UnsupportedOperationException)",
            operation
        ),
        HashMap::from([("retriable".to_string(), serde_json::json!(false))]),
    )
}

/// Trait for LLM model clients.
#[async_trait]
pub trait BaseModelClient: Send + Sync {
    /// Optional durable-runtime diagnostics. Existing client implementations require no changes.
    fn enable_runtime_diagnostics(&mut self) {}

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
        Err(not_implemented("generate_image"))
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
        Err(not_implemented("generate_speech"))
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
        Err(not_implemented("generate_video"))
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

// Built-in factory registration (incl. the call-id-aware variants) now lives
// in `model_call_id_observability_registrar` — mirrors Java's
// `ModelCallIdObservabilityRegistrar` + `DefaultModelClientFactories` pair.

/// Register a model client factory under its `provider_name`
/// (mirrors Java `Model.registerFactory`).
pub fn register_factory(factory: Arc<dyn ModelClientFactory>) {
    let mut map = factories()
        .lock()
        .expect("model factory registry lock poisoned");
    super::model_call_id_observability_registrar::ensure_default_factories(&mut map);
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
    super::model_call_id_observability_registrar::ensure_default_factories(&mut map);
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

#[cfg(test)]
mod tests {
    use super::*;

    /// W4-B / A0003 C2 guard: capability stubs stay terminal after the
    /// `ModelCallFailed` default flip, and their messages stay byte-identical.
    #[test]
    fn capability_stub_errors_are_explicitly_non_retriable() {
        for operation in ["generate_image", "generate_speech", "generate_video"] {
            let error = not_implemented(operation);
            assert_eq!(error.status(), StatusCode::ModelCallFailed);
            assert_eq!(error.params()["retriable"], serde_json::json!(false));
            assert_eq!(
                error.message(),
                format!(
                    "{operation} not implemented (Rust sink mirrors java UnsupportedOperationException)"
                )
            );
        }
    }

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
        // `content` (LinkedHashMap insertion order), which the demo log
        // parser's `"role":"user","content":...` regex depends on. The derive
        // pins that order at the type level rather than relying on
        // `serde_json::Map`'s insertion order.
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
    fn logs_hide_structured_secrets_without_modifying_call_or_content() {
        let msg = BaseMessage {
            role: "assistant".into(),
            content: serde_json::json!([{"data":"{\"api_key\":\"private-value\"}"}]),
            name: None,
            tool_call_id: None,
            tool_calls: Some(vec![crate::models::ToolCall::new(
                "c",
                "tool",
                r#"{"Authorization":"private-header","label":"ok"}"#,
            )]),
            reasoning_content: None,
            metadata: None,
        };
        let text = messages_to_log_json(std::slice::from_ref(&msg));
        assert!(!text.contains("private-"));
        let logged: serde_json::Value = serde_json::from_str(&text).unwrap();
        let args: serde_json::Value = serde_json::from_str(
            logged[0]["tool_calls"][0]["function"]["arguments"]
                .as_str()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(
            args,
            serde_json::json!({"Authorization":"***","label":"ok"})
        );
        assert!(msg.content.to_string().contains("private-value"));
        assert!(msg.tool_calls.unwrap()[0]
            .arguments
            .contains("private-header"));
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
        assert!(line.contains(r#"tools=[{"type":"function","function":{"name":"poi_search"}}]"#));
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
        let line = format_wire_in(false, "bg_model", "OpenAI", "mid-bg", "task-bg", "[]", "[]");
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
    #[cfg(feature = "models-openai")]
    fn register_factory_overrides_default() {
        use crate::models::openai_client::OpenAICompatibleFactory;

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
}
