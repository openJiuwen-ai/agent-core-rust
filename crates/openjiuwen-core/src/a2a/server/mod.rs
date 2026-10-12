//! A2A server — mirrors Java `com.openjiuwen.extensions.a2a.server`.

pub mod a2a_agent_card_builder;
pub mod a2a_agent_handler;
pub mod a2a_request_context;
pub mod a2a_task_execution_registry;
/// LF SDK axum listen/serve (`nativeServe`); no Spring/`OpenJiuwenA2aServer` twin.
pub mod lf_axum_server;
pub mod main_event_bus_processor_support;
pub mod openjiuwen_a2a_agent_executor;
pub mod openjiuwen_a2a_request_handler;
pub mod openjiuwen_a2a_server;
pub mod registry;
pub mod runner_a2a_agent_handler;
pub mod server_message_convert_util;
pub mod stream;
pub mod tasks;
pub mod transport;

pub use lf_axum_server::*;
pub use a2a_agent_handler::A2aAgentHandler;
pub use a2a_request_context::A2aRequestContext;

// ===========================================================================
//  server 面对外清单（2026-10-11，C10 门面收窄）
// ===========================================================================
//
// 以下四项原为 `a2a/mod.rs` 根上的 server 别名（`a2a::executor` / `a2a::task_store` /
// `a2a::json_rpc_transport_wrapper` / `a2a::sdk_agent_card_factory`），2026-10-11（C10）
// 归位到本命名空间——`a2a` 自 C09/C10 起拆成 `a2a::client` + `a2a::server` 两个对外
// 命名空间（清单文档 Q6）。**只收实测有外部消费方的那几项**（jni / jiuwen-va）：
// 其余根别名（`stream_mapper` / `stream_settle` / `agent_card_builder` /
// `duplex_agent_handler` / `agent_registry_service` …）零外部消费者 ⇒ 只在
// `a2a/mod.rs` 留 `pub(crate) use`，不在此给对外名。
//
// 本模块的子模块**仍为 `pub mod`**（与 `a2a::client` 同，C09 亦未下沉）——见施工方案
// C09/C10 的措辞：「现有 `a2a::server::…` 不变」；本轮对 `a2a` 的收窄是「拆命名空间
// + `common` 下沉」，不含 client/server 子模块下沉。

pub use openjiuwen_a2a_agent_executor::RustA2aExecutor;
pub use tasks::redis_a2a_task_store::RedisA2aTaskStore;
pub use transport::json_rpc_transport_wrapper;
pub use crate::a2a::common::a2a_sdk_agent_card_factory::build_json_rpc_card_from_json;
