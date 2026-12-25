//! LLM provider clients — mirrors Java
//! `com.openjiuwen.core.foundation.llm.model_clients` package.
//!
//! Each provider keeps its own request-body assembly (differences: request
//! sanitization / cache keys), plus the shared `ModelCallIdBuildRequestParams`
//! helper (framework `Before request ...` + `[LLM-WIRE-IN]` log tags). The
//! `BaseModelClient` trait / config merge / message conversion stay in
//! [`client`] so concrete clients reuse them per provider.
//!
//! **二级刀（《jiuwen-core-feature切分-方案与计划》§3.2 models 组）**：面
//! （`client` / `model_call_id_build_request_params` / 注册器）恒在（`models-core`），
//! 每个 provider 各自随一刀出图；`openai_client` 是原 `client.rs` 的 OpenAI 半边
//! 物理拆出后的新家（随 `models-openai`）。`models-dashscope` 与 `models-openai`
//! 之间是**组内单向边**：DashScope 多模态的 chat 半边委托 `OpenAIModelClient`。

// —— 面（models-core，恒在）——
pub mod client;
pub mod http_retry_observation;
#[path = "../../foundation/foundation/llm/model_clients/model_call_id_build_request_params.rs"]
pub mod model_call_id_build_request_params;
pub mod model_call_id_observability_registrar;
// 跨 .so 双 tokio 桥：把客户端调用钉扎回归属运行时（memory AAR 场景使用）。
pub mod runtime_pinned;

// —— provider 面：各随一刀 ——
#[cfg(feature = "models-openai")]
#[path = "../../foundation/foundation/llm/model_clients/model_call_id_aware_open_ai_compatible_model_client.rs"]
pub mod model_call_id_aware_openai_compatible_model_client;
#[cfg(feature = "models-openai")]
pub mod openai_client;
#[cfg(feature = "models-dashscope")]
pub mod dash_scope_client;
#[cfg(feature = "models-dashscope")]
pub mod model_call_id_aware_dash_scope_model_client;
#[cfg(feature = "models-inference-affinity")]
pub mod inference_affinity_client;
#[cfg(feature = "models-inference-affinity")]
pub mod model_call_id_aware_inference_affinity_model_client;
#[cfg(feature = "models-custom")]
pub mod function_client;

#[cfg(feature = "models-custom")]
#[path = "../../foundation/foundation/llm/model_clients/model_invoke.rs"]
pub(crate) mod model_invoke;

#[cfg(feature = "models-custom")]
#[path = "../../foundation/foundation/llm/model_clients/model_stream.rs"]
pub(crate) mod model_stream;

#[cfg(feature = "models-custom")]
#[path = "../../foundation/foundation/llm/model_clients/model_image_generation.rs"]
pub(crate) mod model_image_generation;

#[cfg(feature = "models-custom")]
#[path = "../../foundation/foundation/llm/model_clients/model_speech_generation.rs"]
pub(crate) mod model_speech_generation;

#[cfg(feature = "models-custom")]
#[path = "../../foundation/foundation/llm/model_clients/model_video_generation.rs"]
pub(crate) mod model_video_generation;

#[cfg(feature = "models-custom")]
#[path = "../../foundation/foundation/llm/model_clients/framework_model_client.rs"]
pub(crate) mod framework_model_client;

#[cfg(feature = "models-openai")]
#[path = "../../foundation/foundation/llm/model_clients/chat_completions_sse_iterator.rs"]
pub(crate) mod chat_completions_sse_iterator;

#[cfg(feature = "models-openai")]
#[path = "../../foundation/foundation/llm/model_clients/chat_completions_streaming_support.rs"]
pub(crate) mod chat_completions_streaming_support;

#[cfg(feature = "models-openai")]
#[path = "../../foundation/foundation/llm/model_clients/engine_streaming_chunk_iterator.rs"]
pub(crate) mod engine_streaming_chunk_iterator;
