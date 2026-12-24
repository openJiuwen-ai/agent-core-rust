//! `models` — LLM 侧模块根兼门面（物理实现 `src/models/`，本文件即 `models` 模块根）。
//!
//! 原 `foundation::llm` 已物理并入此处，`foundation::prompt` 拍平为
//! `src/models/prompt_template.rs`（方案见 hupii_docs《jiuwen-core-foundation拆解-方案与计划》）。
//! 可见性分层：子模块一律 `pub(crate)`（crate 内深路径可达），对外只走下方
//! "公开门面清单"；原 llm 根 re-export 清单中门面未收录的条目已随合并裁撤，
//! 仅保留 crate 内实际使用的浅路径别名。外部路径即 `openjiuwen_core::models::…`。
//!
//! `model_call_id_context` 为整模块放行（task 作用域 set/get/clear，存储在
//! `common::llm_task_scope`、随轮 scope 共入），
//! 用法：`models::model_call_id_context::set(&id)`。

// —— 子模块声明（pub(crate)：crate 内深路径可达；对外只走下方门面清单）——
// —— 二级刀门控（《jiuwen-core-feature切分-方案与计划》§3.2 models 组）——
// 面（`model` / `message` / `model_request_config` / …）＝ `models-core`，恒在；
// provider 面各随一刀：`models-{openai,dashscope,inference-affinity,custom}`。
pub(crate) mod base_model_info;
pub(crate) mod chunk;
pub(crate) mod generation;
pub(crate) mod http_observation;
#[cfg(feature = "models-inference-affinity")]
pub(crate) mod inference_affinity_model;
pub(crate) mod json_output_parser;
pub(crate) mod markdown;
pub(crate) mod markdown_output_parser;
pub(crate) mod merge_utils;
pub(crate) mod message;
pub(crate) mod message_chunk;
pub(crate) mod model;
pub(crate) mod model_clients;
pub(crate) mod model_config;
pub(crate) mod model_request_config;
pub(crate) mod output_parser;
pub(crate) mod prompt;
pub(crate) mod prompt_template;
pub(crate) mod tool_call;
pub(crate) mod usage;

// —— 整模块放行（task 作用域 set/get/clear，外部路径 models::model_call_id_context）——
pub mod model_call_id_context;

// —— crate 内浅路径/深别名（原 llm 根 backward-compat 组；仅保留实际使用者）——
// `client` 是 provider 无关的**面**（恒在）；三个 provider 别名各随自己那一刀。
pub(crate) use model_clients::client;
#[cfg(feature = "models-dashscope")]
pub(crate) use model_clients::dash_scope_client;
#[cfg(feature = "models-inference-affinity")]
pub(crate) use model_clients::inference_affinity_client;
#[cfg(feature = "models-openai")]
pub(crate) use model_clients::openai_client;

// —— 公开门面清单（对外 API；原 foundation 时代 models.rs 门面逐条平移）——

// 消息与分块
pub use chunk::AssistantMessageChunk;
pub use message::{AssistantMessage, BaseMessage, ToolMessage, UserMessage};
pub use tool_call::ToolCall;

// 模型与配置
pub use base_model_info::BaseModelInfo;
pub use model::Model;
pub use model_config::ModelConfig;
pub use model_request_config::{
    ModelClientConfig, ModelRequestConfig, ModelTransportOptions, ProviderType,
};

// 模型客户端面（provider 无关，恒在；factory 注册面供 capi 等外部绑定实现宿主
// 模型 provider，get_factory 供绑定层查询）
pub use model_clients::client::{
    get_factory, register_factory, BaseModelClient, ModelClientFactory,
};
// OpenAI 兼容客户端（随 `models-openai`）
#[cfg(feature = "models-openai")]
pub use model_clients::openai_client::OpenAIModelClient;
// custom-model 注册面（宿主回调式接入，随 `models-custom`）
#[cfg(feature = "models-custom")]
pub use model_clients::function_client::{
    clear_custom_models, register_custom_model, unregister_custom_model, CancelOutcome,
    CustomModelEvent, CustomModelEventSink, CustomModelHandler, CustomModelRequest,
};

// 请求日志（model_clients 深路径；src-tauri bbp_demo_logging 消费；随 `models-openai`）
#[cfg(feature = "models-openai")]
pub use model_clients::model_call_id_aware_openai_compatible_model_client::log_before_request_ready;

// 输出解析
pub use json_output_parser::JsonOutputParser;
pub use output_parser::BaseOutputParser;

// 合并工具
pub use merge_utils::{merge_maps, merge_parser_content};

// prompt（拍平进门面根，物理 src/models/prompt_template.rs）
pub use prompt_template::PromptTemplate;
// FFI hosts bind the message-based template (graph prompts, `to_messages`)
// through this alias; the `prompt` module itself stays crate-private.
pub use prompt::PromptTemplate as MessagesPromptTemplate;
