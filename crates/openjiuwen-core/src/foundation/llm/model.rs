use async_trait::async_trait;
use futures::Stream;
use std::pin::Pin;
use std::sync::Arc;

use crate::foundation::llm::chunk::AssistantMessageChunk;
use crate::foundation::llm::config::{ModelClientConfig, ModelRequestConfig};
use crate::foundation::llm::message::{AssistantMessage, BaseMessage};
use crate::foundation::llm::tool_call::ToolCall;
use crate::foundation::tool::schema::ToolInfo;
use crate::common::exception::{BaseError, StatusCode, build_error};

use super::client::{BaseModelClient, ModelClientFactory, create_model_client, register_factory};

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

    /// Convenience method with default model name from config.
    pub async fn invoke_default(
        &self,
        messages: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
    ) -> Result<AssistantMessage, BaseError> {
        self.invoke(&self.model_config.model_name, messages, tools).await
    }

    pub fn supports_kv_cache_release(&self) -> bool {
        false
    }

    /// Register a model client factory under its `provider_name`
    /// (mirrors Java `Model.registerFactory`). The step-3 Java epidermis calls
    /// this to plug in provider implementations.
    pub fn register_factory(factory: Arc<dyn ModelClientFactory>) {
        register_factory(factory);
    }
}
