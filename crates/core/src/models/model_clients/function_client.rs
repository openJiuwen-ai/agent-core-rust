//! Callback-based custom model integration.
//!
//! This module is transport-neutral: callers normalize their local SDK, RPC
//! service, ArkTS function, or other model implementation into
//! [`CustomModelHandler`]. [`FunctionModelClient`] then bridges callback events
//! into the framework's existing `BaseModelClient` Future/Stream surface.

use async_trait::async_trait;
use futures::{Stream, StreamExt};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use uuid::Uuid;

use crate::common::exception::{build_error, build_error_with_params, BaseError, StatusCode};
use crate::models::chunk::AssistantMessageChunk;
use crate::models::message::{AssistantMessage, BaseMessage};
use crate::models::model_request_config::{ModelClientConfig, ModelRequestConfig};
use crate::tools::tool_info::ToolInfo;

use super::client::{merge_request_config, register_factory, BaseModelClient, ModelClientFactory};

pub const CUSTOM_MODEL_PROVIDER: &str = "Custom";

/// Framework-normalized request handed to a user-supplied model handler.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CustomModelRequest {
    /// Framework-generated correlation id. Adapters may map it to a native id.
    pub call_id: String,
    pub model: String,
    pub messages: Vec<BaseMessage>,
    pub tools: Option<Vec<ToolInfo>>,
    pub config: ModelRequestConfig,
    pub stream: bool,
    pub timeout_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<serde_json::Value>,
}

/// Events emitted after a custom request has been accepted.
pub enum CustomModelEvent {
    Chunk(AssistantMessageChunk),
    Completed { finish_reason: Option<String> },
    Failed(BaseError),
    Cancelled { reason: Option<String> },
}

pub type CustomModelEventSink = Arc<dyn Fn(CustomModelEvent) + Send + Sync + 'static>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CancelOutcome {
    Accepted,
    AlreadyFinished,
    NotFound,
    Unsupported,
}

/// Low-boilerplate extension SPI for callback-based custom model runtimes.
pub trait CustomModelHandler: Send + Sync + 'static {
    /// `Ok` means accepted: the handler must subsequently emit exactly one
    /// terminal event. `Err` means rejected and no event may be emitted.
    fn submit(
        &self,
        request: CustomModelRequest,
        sink: CustomModelEventSink,
    ) -> Result<(), BaseError>;

    fn cancel(&self, _call_id: &str) -> Result<CancelOutcome, BaseError> {
        Ok(CancelOutcome::Unsupported)
    }
}

static CUSTOM_HANDLERS: OnceLock<Mutex<HashMap<String, Arc<dyn CustomModelHandler>>>> =
    OnceLock::new();

fn handlers() -> &'static Mutex<HashMap<String, Arc<dyn CustomModelHandler>>> {
    CUSTOM_HANDLERS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Register a named handler. Duplicate ids are rejected rather than replaced.
pub fn register_custom_model(
    client_id: impl Into<String>,
    handler: Arc<dyn CustomModelHandler>,
) -> Result<(), BaseError> {
    let client_id = client_id.into();
    if client_id.trim().is_empty() {
        return Err(build_error(
            StatusCode::ModelClientConfigInvalid,
            "custom model client_id must not be blank",
        ));
    }
    let mut map = handlers()
        .lock()
        .expect("custom model registry lock poisoned");
    if map.contains_key(&client_id) {
        return Err(build_error(
            StatusCode::ModelClientConfigInvalid,
            format!("custom model handler already registered: {client_id}"),
        ));
    }
    map.insert(client_id, handler);
    drop(map);
    register_factory(Arc::new(FunctionModelClientFactory));
    Ok(())
}

pub fn unregister_custom_model(client_id: &str) -> bool {
    handlers()
        .lock()
        .expect("custom model registry lock poisoned")
        .remove(client_id)
        .is_some()
}

/// Clear all custom handlers. Intended for binding-environment teardown.
pub fn clear_custom_models() -> usize {
    let mut map = handlers()
        .lock()
        .expect("custom model registry lock poisoned");
    let count = map.len();
    map.clear();
    count
}

fn get_handler(client_id: &str) -> Option<Arc<dyn CustomModelHandler>> {
    handlers()
        .lock()
        .expect("custom model registry lock poisoned")
        .get(client_id)
        .cloned()
}

pub struct FunctionModelClient {
    model_config: ModelRequestConfig,
    client_config: ModelClientConfig,
    handler: Arc<dyn CustomModelHandler>,
}

impl FunctionModelClient {
    pub fn new(
        model_config: ModelRequestConfig,
        client_config: ModelClientConfig,
        handler: Arc<dyn CustomModelHandler>,
    ) -> Self {
        Self {
            model_config,
            client_config,
            handler,
        }
    }

    fn event_stream(
        &self,
        model: &str,
        messages: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
        override_config: Option<&ModelRequestConfig>,
        stream: bool,
    ) -> impl Stream<Item = Result<AssistantMessageChunk, BaseError>> + Send + 'static {
        let request = CustomModelRequest {
            call_id: Uuid::new_v4().to_string(),
            model: model.to_string(),
            messages: messages.to_vec(),
            tools: tools.map(ToOwned::to_owned),
            config: merge_request_config(&self.model_config, override_config),
            stream,
            timeout_ms: if self.client_config.timeout > 0.0 {
                Some((self.client_config.timeout * 1000.0) as u64)
            } else {
                None
            },
            metadata: None,
        };
        let call_id = request.call_id.clone();
        let handler = self.handler.clone();

        async_stream::stream! {
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
            let terminal = Arc::new(AtomicBool::new(false));
            let sink_terminal = terminal.clone();
            let sink: CustomModelEventSink = Arc::new(move |event| {
                let is_terminal = !matches!(event, CustomModelEvent::Chunk(_));
                if is_terminal {
                    if sink_terminal.swap(true, Ordering::AcqRel) {
                        log::warn!("custom model emitted a duplicate terminal event");
                        return;
                    }
                } else if sink_terminal.load(Ordering::Acquire) {
                    log::warn!("custom model emitted a chunk after its terminal event");
                    return;
                }
                let _ = tx.send(event);
            });

            let guard = CallGuard {
                call_id,
                handler: handler.clone(),
                terminal: terminal.clone(),
            };
            if let Err(error) = handler.submit(request, sink) {
                terminal.store(true, Ordering::Release);
                yield Err(error);
                return;
            }

            while let Some(event) = rx.recv().await {
                match event {
                    CustomModelEvent::Chunk(chunk) => yield Ok(chunk),
                    CustomModelEvent::Completed { finish_reason } => {
                        if finish_reason.is_some() {
                            let mut final_chunk = AssistantMessageChunk::empty();
                            final_chunk.finish_reason = finish_reason;
                            yield Ok(final_chunk);
                        }
                        break;
                    }
                    CustomModelEvent::Failed(error) => {
                        yield Err(error);
                        break;
                    }
                    CustomModelEvent::Cancelled { reason } => {
                        // Cancellation is terminal by caller intent: retrying
                        // the same call would contradict the cancel request.
                        yield Err(build_error_with_params(
                            StatusCode::ModelCallFailed,
                            reason.unwrap_or_else(|| "custom model call cancelled".to_string()),
                            std::collections::HashMap::from([(
                                "retriable".to_string(),
                                serde_json::json!(false),
                            )]),
                        ));
                        break;
                    }
                }
            }
            drop(guard);
        }
    }
}

struct CallGuard {
    call_id: String,
    handler: Arc<dyn CustomModelHandler>,
    terminal: Arc<AtomicBool>,
}

impl Drop for CallGuard {
    fn drop(&mut self) {
        if !self.terminal.load(Ordering::Acquire) {
            let _ = self.handler.cancel(&self.call_id);
        }
    }
}

#[async_trait]
impl BaseModelClient for FunctionModelClient {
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
        let mut stream =
            Box::pin(self.event_stream(model, messages, tools, override_config, false));
        let mut merged = AssistantMessageChunk::empty();
        while let Some(item) = stream.next().await {
            merged.add(&item?);
        }
        Ok(AssistantMessage {
            role: merged.role.unwrap_or_else(|| "assistant".to_string()),
            content: serde_json::Value::String(merged.content.unwrap_or_default()),
            tool_calls: merged.tool_calls,
            usage_metadata: merged.usage_metadata,
            finish_reason: merged.finish_reason,
            reasoning_content: merged.reasoning_content,
            prompt_token_ids: merged.prompt_token_ids,
            completion_token_ids: merged.completion_token_ids,
            logprobs: merged.logprobs,
            name: merged.name,
            metadata: merged.metadata,
            parser_content: merged.parser_content,
        })
    }

    fn stream_with_config(
        &self,
        model: &str,
        messages: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
        override_config: Option<&ModelRequestConfig>,
    ) -> Pin<Box<dyn Stream<Item = Result<AssistantMessageChunk, BaseError>> + Send>> {
        super::client::with_stream_timeouts(
            self.event_stream(model, messages, tools, override_config, true),
            &self.client_config,
        )
    }
}

struct FunctionModelClientFactory;

impl ModelClientFactory for FunctionModelClientFactory {
    fn provider_name(&self) -> &str {
        CUSTOM_MODEL_PROVIDER
    }

    fn create(
        &self,
        model_config: ModelRequestConfig,
        client_config: ModelClientConfig,
    ) -> Result<Box<dyn BaseModelClient>, BaseError> {
        let handler = get_handler(&client_config.client_id).ok_or_else(|| {
            build_error(
                StatusCode::ModelClientConfigInvalid,
                format!(
                    "custom model handler not found for client_id: {}",
                    client_config.client_id
                ),
            )
        })?;
        Ok(Box::new(FunctionModelClient::new(
            model_config,
            client_config,
            handler,
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::ModelTransportOptions;

    struct FixedHandler;

    impl CustomModelHandler for FixedHandler {
        fn submit(
            &self,
            _request: CustomModelRequest,
            sink: CustomModelEventSink,
        ) -> Result<(), BaseError> {
            sink(CustomModelEvent::Chunk(AssistantMessageChunk {
                content: Some("fixed reply".to_string()),
                ..AssistantMessageChunk::empty()
            }));
            sink(CustomModelEvent::Completed {
                finish_reason: Some("stop".to_string()),
            });
            Ok(())
        }
    }

    #[tokio::test]
    async fn invoke_aggregates_callback_events() {
        let client = FunctionModelClient::new(
            ModelRequestConfig::new("fixed"),
            ModelClientConfig::new(CUSTOM_MODEL_PROVIDER, "", ""),
            Arc::new(FixedHandler),
        );
        let answer = client.invoke("fixed", &[], None).await.unwrap();
        assert_eq!(answer.content, serde_json::json!("fixed reply"));
        assert_eq!(answer.finish_reason.as_deref(), Some("stop"));
    }

    #[tokio::test]
    async fn stream_forwards_callback_chunks() {
        let client = FunctionModelClient::new(
            ModelRequestConfig::new("fixed"),
            ModelClientConfig::new(CUSTOM_MODEL_PROVIDER, "", ""),
            Arc::new(FixedHandler),
        );
        let chunks: Vec<_> = client.stream("fixed", &[], None).collect().await;
        assert_eq!(chunks.len(), 2);
        assert_eq!(
            chunks[0].as_ref().unwrap().content.as_deref(),
            Some("fixed reply")
        );
        assert_eq!(
            chunks[1].as_ref().unwrap().finish_reason.as_deref(),
            Some("stop")
        );
    }

    #[tokio::test]
    async fn timeout_cancels_the_custom_handler_before_reporting_the_error() {
        #[derive(Default)]
        struct PendingHandler(Mutex<Option<CustomModelEventSink>>);

        impl CustomModelHandler for PendingHandler {
            fn submit(
                &self,
                _: CustomModelRequest,
                sink: CustomModelEventSink,
            ) -> Result<(), BaseError> {
                *self.0.lock().unwrap() = Some(sink);
                Ok(())
            }

            fn cancel(&self, _: &str) -> Result<CancelOutcome, BaseError> {
                self.0.lock().unwrap().take();
                Ok(CancelOutcome::Accepted)
            }
        }

        let handler = Arc::new(PendingHandler::default());
        let config = ModelClientConfig::new(CUSTOM_MODEL_PROVIDER, "", "").with_transport_options(
            ModelTransportOptions {
                stream_first_chunk_timeout: Some(0.01),
                ..Default::default()
            },
        );
        let client =
            FunctionModelClient::new(ModelRequestConfig::new("pending"), config, handler.clone());
        let mut stream = client.stream("pending", &[], None);
        let error = tokio::time::timeout(std::time::Duration::from_secs(2), stream.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap_err();
        assert_eq!(error.status(), StatusCode::ModelCallFailed);
        assert!(handler.0.lock().unwrap().is_none());
        assert!(stream.next().await.is_none());
    }

    #[tokio::test]
    async fn registered_handler_uses_existing_model_factory_path() {
        let client_id = format!("fixed-{}", Uuid::new_v4());
        register_custom_model(&client_id, Arc::new(FixedHandler)).unwrap();
        let mut client_config = ModelClientConfig::new(CUSTOM_MODEL_PROVIDER, "", "");
        client_config.client_id = client_id.clone();

        let model =
            crate::models::Model::new(client_config, Some(ModelRequestConfig::new("fixed")))
                .unwrap();
        let answer = model.invoke("fixed", &[], None).await.unwrap();

        assert_eq!(answer.content, serde_json::json!("fixed reply"));
        assert!(unregister_custom_model(&client_id));
    }
}
