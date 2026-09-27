//! `models` 公开门面 — LLM 侧外部访问的唯一入口。
//!
//! 原 `openjiuwen_core::foundation::llm::…` / `foundation::prompt::…` 路径收窄为
//! `openjiuwen_core::models::…`（方案见 docs《jiuwen-core-agents门面-方案与计划》§12）。
//! 门面清单即对外 API：未列出的 pub 项从此外部不可达；将来新增消费时在此加一行
//! re-export 即可（零破坏）。
//!
//! `model_call_id_context` 为整模块放行（ThreadLocal set/get/clear，
//! 同第一期 `runtime` 先例），用法：`models::model_call_id_context::set(&id)`。

// —— 消息与分块（llm::message / llm::chunk）——
pub use crate::foundation::llm::chunk::AssistantMessageChunk;
pub use crate::foundation::llm::message::{AssistantMessage, BaseMessage, ToolMessage, UserMessage};
pub use crate::foundation::llm::tool_call::ToolCall;

// —— 模型与配置（llm::model / llm::model_request_config）——
pub use crate::foundation::llm::model::Model;
pub use crate::foundation::llm::model_request_config::{
    ModelClientConfig, ModelRequestConfig, ProviderType,
};

// —— 模型客户端（llm::client；OpenAIModelClient 经 llm 根放行，见下行 custom-model 组）——
pub use crate::foundation::llm::client::BaseModelClient;

// —— 请求日志（model_clients 深路径；src-tauri bbp_demo_logging 消费）——
pub use crate::foundation::llm::model_clients::model_call_id_aware_openai_compatible_model_client::log_before_request_ready;

// —— 输出解析（llm::output_parser / llm::json_output_parser）——
pub use crate::foundation::llm::json_output_parser::JsonOutputParser;
pub use crate::foundation::llm::output_parser::BaseOutputParser;

// —— 合并工具（llm::merge_utils）——
pub use crate::foundation::llm::merge_utils::{merge_maps, merge_parser_content};

// —— 自定义模型注册面（llm 根 re-export）——
pub use crate::foundation::llm::{
    clear_custom_models, register_custom_model, unregister_custom_model, CancelOutcome,
    CustomModelEvent, CustomModelEventSink, CustomModelHandler, CustomModelRequest,
    OpenAIModelClient,
};

// —— 模型调用 ID 上下文（整模块放行，ThreadLocal set/get/clear）——
pub use crate::foundation::llm::model_call_id_context;

// —— prompt（拍板 #1：唯一外部消费项拍平进门面根）——
pub use crate::foundation::prompt::template::PromptTemplate;
