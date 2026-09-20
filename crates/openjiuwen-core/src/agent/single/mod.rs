//! Single-agent implementations. Shared types are re-exported for compatibility.

pub use crate::agent::api::ability;
pub use crate::agent::api::ability_execution_error;
pub use crate::agent::api::agent_callback_manager;
pub use crate::agent::api::agent_card;
pub use crate::agent::api::base;
pub mod controller_agent;
pub use crate::agent::api::interrupt;
pub mod legacy;
pub use crate::agent::api::prompt_builder;
pub use crate::agent::api::rail;
pub use crate::agent::api::rail_writeback;
pub mod react_agent;
pub mod runtime;
pub use crate::agent::api::react_agent_config;
pub use crate::agent::api::skills;
