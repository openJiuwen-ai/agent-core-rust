pub mod base_model_info;
pub mod chunk;
pub mod generation;
pub mod inference_affinity_model;
pub mod json_output_parser;
pub mod markdown;
pub mod markdown_output_parser;
pub mod merge_utils;
pub mod message;
pub mod message_chunk;
pub mod model;
pub mod model_call_id_context;
pub mod model_config;
pub mod model_request_config;
pub mod output_parser;
pub mod tool_call;
pub mod usage;

/// Provider clients + build-request-params helpers — mirrors Java
/// `foundation.llm.model_clients` package.
pub mod model_clients;

// Backward-compat re-exports so existing `llm::client` /
// `llm::inference_affinity_client` / `llm::dash_scope_client` paths keep
// resolving to the moved modules.
pub use model_clients::{client, dash_scope_client, inference_affinity_client};

pub use chunk::AssistantMessageChunk;
pub use model_clients::client::{BaseModelClient, ModelClientFactory, OpenAIModelClient};
pub use model_clients::function_client::{
    clear_custom_models, register_custom_model, unregister_custom_model, CancelOutcome,
    CustomModelEvent, CustomModelEventSink, CustomModelHandler, CustomModelRequest,
    FunctionModelClient, CUSTOM_MODEL_PROVIDER,
};
pub use generation::{
    AudioGenerationResponse, GenerationResponse, ImageGenerationResponse, VideoGenerationResponse,
};
pub use message::{AssistantMessage, BaseMessage, SystemMessage, ToolMessage, UserMessage};
pub use model::Model;
pub use model_request_config::{ModelClientConfig, ModelRequestConfig, ProviderType};
pub use tool_call::ToolCall;
pub use usage::UsageMetadata;

// Request F (core-rust-sink 1.9) — full llm capability sink:
pub use base_model_info::BaseModelInfo;
pub use model_clients::dash_scope_client::{DashScopeModelClient, DashScopeMultimodalFactory, DASHSCOPE_VOICES};
pub use model_clients::inference_affinity_client::{InferenceAffinityFactory, InferenceAffinityModelClient};
pub use inference_affinity_model::InferenceAffinityModel;
pub use json_output_parser::JsonOutputParser;
pub use markdown::{MarkdownContent, MarkdownElement, MarkdownElementType};
pub use markdown_output_parser::MarkdownOutputParser;
pub use merge_utils::{merge_maps, merge_parser_content};
pub use message_chunk::{BaseMessageChunk, ToolMessageChunk};
pub use model_config::ModelConfig as ProviderModelConfig;
