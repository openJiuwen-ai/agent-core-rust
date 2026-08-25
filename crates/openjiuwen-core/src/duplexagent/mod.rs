//! Duplex agent module - Rust port of `com.openjiuwen.core.duplexagent`.
//!
//! Sunk from the jni(java) crate so the duplex agent can call MCP tasks
//! directly in the Rust layer (no Java cast / reflection bridge). Mirrors the
//! Java package layout: [`schema`] (data + logic), then base, stream, ua,
//! matcher, coordinator, async, delegation, react, scheduler, and top-level
//! controllers (added in later phases).

pub mod async_tasks;
pub mod base;
pub mod ability;
pub mod delegation;
pub mod duplex_ability_manager;
pub mod duplex_controller;
pub mod duplex_controller_ua_support;
pub mod duplex_gated_tool_keys;
pub mod matcher;
pub mod react;
pub mod scheduler;
pub mod schema;
pub mod stream;
pub mod ua;

pub use duplex_ability_manager::DuplexAbilityManager;
pub use duplex_controller::DuplexController;
pub use duplex_gated_tool_keys::DuplexGatedToolKeys;
pub use schema::SyntheticTaContent;
