//! Server adapter — mirrors
//! `com.openjiuwen.core.runner.drunner.server_adapter`.
//!
//! Exposes local agents over the MQ bus so remote processes can invoke them.
//!
//! - [`mq_message_utils`] — `build_stream_response` / `build_final_response`
//!   / `build_batch_response` / `build_error_response` (static helpers).
//! - [`message_task`] — `MessageTask` (request + in-flight worker handle).
//! - [`mq_server_adapter`] — `MqServerAdapter` (subscribes to an agent
//!   topic, dispatches each `DmqRequestMessage` to a spawned worker, sends
//!   response chunks) + the `MqServerHandlers` trait.
//! - [`agent_adapter`] — `AgentAdapter` (wraps `MqServerAdapter` with
//!   handlers that delegate to `Runner::run_agent` /
//!   `Runner::run_agent_streaming`).

pub mod agent_adapter;
pub mod message_task;
pub mod mq_message_utils;
pub mod mq_server_adapter;

pub use agent_adapter::AgentAdapter;
pub use message_task::MessageTask;
pub use mq_server_adapter::{MqServerAdapter, MqServerHandlers};
