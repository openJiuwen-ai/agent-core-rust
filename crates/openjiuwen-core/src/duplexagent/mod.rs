//! Duplex agent module - Rust port of `com.openjiuwen.core.duplexagent`.
//!
//! Sunk from the jni(java) crate so the duplex agent can call MCP tasks
//! directly in the Rust layer (no Java cast / reflection bridge). Mirrors the
//! Java package layout: [`schema`] (data + logic), then base, stream, ua,
//! matcher, coordinator, async, delegation, react, scheduler, and top-level
//! controllers (added in later phases).

pub mod agent_registry;
pub mod ability;
pub mod async_tasks;
pub mod base;
pub mod delegation;
pub mod duplex_ability_manager;
pub mod duplex_agent_stream;
pub mod duplex_async_delegation_handoff;
pub mod duplex_controller;
pub mod duplex_controller_ua_support;
pub mod duplex_delegation_rails;
pub mod duplex_round_context;
pub mod duplex_delegation_session;
pub mod duplex_gated_tool_keys;
pub mod duplex_react_agent;
pub mod matcher;
pub mod react;
pub mod remote_a2a_stream_bridge;
pub mod scheduler;
pub mod schema;
pub mod stream;
pub mod ua;

pub use duplex_ability_manager::DuplexAbilityManager;
pub use duplex_agent_stream::DuplexAgentStream;
pub use duplex_async_delegation_handoff::DuplexAsyncDelegationHandoff;
pub use duplex_controller::DuplexController;
pub use duplex_delegation_rails::{DuplexDelegationRails, WorkerBgHistory};
pub use duplex_delegation_session::DuplexDelegationSession;
pub use duplex_round_context::DuplexRoundContext;
pub use duplex_gated_tool_keys::DuplexGatedToolKeys;
pub use duplex_react_agent::DuplexReActAgent;
pub use schema::SyntheticTaContent;
