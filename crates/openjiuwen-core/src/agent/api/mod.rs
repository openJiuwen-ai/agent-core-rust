//! Shared agent contracts and compatibility support.
//!
//! Single and Duplex agents consume this module as peers. It must not name
//! either concrete agent implementation. The legacy support types remain here
//! until their interfaces can be split without breaking foreign bindings.

pub mod ability;
pub mod ability_execution_error;
pub mod agent_callback_manager;
pub mod agent_card;
pub mod base;
pub mod interrupt;
pub mod prompt_builder;
pub mod rail;
pub mod rail_writeback;
pub mod react_agent_config;
pub mod skills;

pub use agent_card::AgentCard;
pub use base::BaseAgent;
pub use rail::{AgentCallbackContext, AgentRail, AgentRef};
