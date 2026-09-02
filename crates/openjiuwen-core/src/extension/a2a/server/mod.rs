//! A2A server — mirrors Java `com.openjiuwen.extensions.a2a.server`.

pub mod a2a_agent_card_builder;
pub mod a2a_agent_executor;
pub mod a2a_agent_handler;
pub mod a2a_request_context;
pub mod a2a_task_execution_registry;
pub mod a2a_task_store;
pub mod agent_registry;
/// JSON-RPC method-table dispatch (SDK `JSONRPCHandler` capability, not a gold `.java`).
pub mod json_rpc_dispatch;
/// LF SDK axum listen/serve (`nativeServe`); no Spring/`OpenJiuwenA2aServer` twin.
pub mod lf_axum_server;
pub mod main_event_bus_processor_support;
pub mod openjiuwen_a2a_request_handler;
pub mod openjiuwen_a2a_server;
pub mod runner_a2a_agent_handler;
pub mod server_message_convert_util;
pub mod stream;

pub use lf_axum_server::*;
pub use a2a_agent_handler::A2aAgentHandler;
pub use a2a_request_context::A2aRequestContext;
