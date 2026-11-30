use async_trait::async_trait;
use futures::Stream;
use std::pin::Pin;
use std::sync::Arc;

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::models::chunk::AssistantMessageChunk;
use crate::models::generation::{
    AudioGenerationResponse, ImageGenerationResponse, VideoGenerationResponse,
};
use crate::models::message::{AssistantMessage, BaseMessage};
use crate::models::model_request_config::{ModelClientConfig, ModelRequestConfig};
use crate::models::tool_call::ToolCall;
use crate::tools::tool_info::ToolInfo;

use super::client::{create_model_client, register_factory, BaseModelClient, ModelClientFactory};

/// Unified LLM invocation entry point.
///
/// Responsibilities:
/// 1. Create ModelClient based on configuration
/// 2. Delegate to ModelClient for actual LLM calls
/// 3. Provide invoke (batch) and stream interfaces
pub struct Model {
    model_config: ModelRequestConfig,
    model_client_config: ModelClientConfig,
    client: Box<dyn BaseModelClient>,
}

impl Model {
    pub fn new(
        model_client_config: ModelClientConfig,
        model_config: Option<ModelRequestConfig>,
    ) -> Result<Self, BaseError> {
        let model_config = model_config.unwrap_or_default();
        let client = create_model_client(&model_client_config, &model_config)?;
        Ok(Self {
            model_config,
            model_client_config,
            client,
        })
    }

    pub(crate) fn enable_runtime_diagnostics(&mut self) {
        self.client.enable_runtime_diagnostics();
    }

    /// Inject a pre-built client (bypasses `create_model_client`). Used by
    /// tests inside this crate and by the external test crate
    /// (`tests/e2e/tests/migrate`) to stub the model invoke without a
    /// live HTTP endpoint (duplex live-layer: `ReactLoop::invoke_plan_model_only`
    /// and matcher / scheduler paths).
    pub fn with_client(
        client: Box<dyn BaseModelClient>,
        model_client_config: ModelClientConfig,
        model_config: Option<ModelRequestConfig>,
    ) -> Self {
        Self {
            model_config: model_config.unwrap_or_default(),
            model_client_config,
            client,
        }
    }

    /// 以 `f` 变换底层客户端（配置保持不变）。
    ///
    /// 跨 .so 双 tokio 桥用它把客户端替换为 [`RuntimePinnedModelClient`]：
    /// 变换发生在引擎创建侧（归属运行时上下文内），之后该 Model 被任意
    /// runtime poll 都不会触发 tokio thread-local 上下文缺失 panic。
    pub fn map_client(
        self,
        transform: impl FnOnce(Box<dyn BaseModelClient>) -> Box<dyn BaseModelClient>,
    ) -> Self {
        let Self {
            model_config,
            model_client_config,
            client,
        } = self;
        Self {
            model_config,
            model_client_config,
            client: transform(client),
        }
    }

    /// 把底层客户端钉扎到**当前线程所处的 tokio 运行时**（见
    /// [`super::model_clients::runtime_pinned`] 的模块文档）。
    ///
    /// 必须在归属运行时上下文内调用（典型即引擎创建时的 `block_on` 中），
    /// 否则返回配置错误，绝不静默使用空句柄。
    pub fn pin_client_to_current_runtime(self) -> Result<Self, BaseError> {
        let Self {
            model_config,
            model_client_config,
            client,
        } = self;
        let pinned = super::model_clients::runtime_pinned::RuntimePinnedModelClient::new(client)?;
        Ok(Self {
            model_config,
            model_client_config,
            client: Box::new(pinned),
        })
    }

    /// Non-streaming LLM invocation.
    pub async fn invoke(
        &self,
        model: &str,
        messages: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
    ) -> Result<AssistantMessage, BaseError> {
        self.client.invoke(model, messages, tools).await
    }

    /// Streaming LLM invocation.
    pub fn stream(
        &self,
        model: &str,
        messages: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
    ) -> Pin<Box<dyn Stream<Item = Result<AssistantMessageChunk, BaseError>> + Send>> {
        self.client.stream(model, messages, tools)
    }

    /// Non-streaming invoke with a per-call `ModelRequestConfig` override.
    ///
    /// The override is merged over the build-time config (see {@link
    /// BaseModelClient::invoke_with_config}); this is the sink for the Java
    /// `Model.invoke` per-call args (temperature / top_p / max_tokens / stop /
    /// model_name). `None` → use the build-time config (same as {@link invoke}).
    pub async fn invoke_with_config(
        &self,
        model: &str,
        messages: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
        override_config: Option<&ModelRequestConfig>,
    ) -> Result<AssistantMessage, BaseError> {
        self.client
            .invoke_with_config(model, messages, tools, override_config)
            .await
    }

    /// Streaming invoke with a per-call `ModelRequestConfig` override
    /// (see {@link Model::invoke_with_config}).
    pub fn stream_with_config(
        &self,
        model: &str,
        messages: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
        override_config: Option<&ModelRequestConfig>,
    ) -> Pin<Box<dyn Stream<Item = Result<AssistantMessageChunk, BaseError>> + Send>> {
        self.client
            .stream_with_config(model, messages, tools, override_config)
    }

    /// Generate an image from a text prompt (mirrors Java
    /// `BaseModelClient.generateImage`). Delegates to the underlying client;
    /// the default trait impl returns `ModelCallFailed` until a provider wires
    /// a real image endpoint.
    pub async fn generate_image(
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
        self.client
            .generate_image(
                model,
                messages,
                size,
                negative_prompt,
                n,
                prompt_extend,
                watermark,
                seed,
            )
            .await
    }

    /// Generate speech audio from text (mirrors Java
    /// `BaseModelClient.generateSpeech`).
    pub async fn generate_speech(
        &self,
        model: &str,
        messages: &[BaseMessage],
        voice: &str,
        language_type: &str,
    ) -> Result<AudioGenerationResponse, BaseError> {
        self.client
            .generate_speech(model, messages, voice, language_type)
            .await
    }

    /// Generate video from a text prompt (mirrors Java
    /// `BaseModelClient.generateVideo`).
    pub async fn generate_video(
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
        self.client
            .generate_video(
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
            )
            .await
    }

    /// Convenience method with default model name from config.
    pub async fn invoke_default(
        &self,
        messages: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
    ) -> Result<AssistantMessage, BaseError> {
        self.invoke(&self.model_config.model_name, messages, tools)
            .await
    }

    /// The configured model name (mirrors Java `ModelRequestConfig.modelName`).
    /// Exposed so the JNI bridge can fall back to it when the caller omits a
    /// model-name override (Java `Model.invoke` passes `null` for "use config").
    pub fn request_config(&self) -> &ModelRequestConfig {
        &self.model_config
    }

    pub fn model_name(&self) -> &str {
        &self.model_config.model_name
    }

    /// Whether the underlying client supports KV-cache release. Delegates to
    /// the client's `supports_kv_cache_release` trait method (default `false`;
    /// `InferenceAffinityModelClient` overrides to `true`). Mirrors the java
    /// `Model.supportsKvCacheRelease` capability check.
    pub fn supports_kv_cache_release(&self) -> bool {
        self.client.supports_kv_cache_release()
    }

    /// Register a model client factory under its `provider_name`
    /// (mirrors Java `Model.registerFactory`). The step-3 Java epidermis calls
    /// this to plug in provider implementations.
    pub fn register_factory(factory: Arc<dyn ModelClientFactory>) {
        register_factory(factory);
    }
}
