//! Duplex-agent delegation: in-flight remote tool-call tracking and A2A
//! handoff. Mirrors Java `com.openjiuwen.core.duplexagent.delegation`.
//!
//! Most files here depend on sibling delegation types (`InFlightDelegationLiveStore`,
//! `SupersededHostTaskStore`, `InFlightCompletedToolStore`, ...) plus session
//! state APIs not yet ported; `InFlightDelegation` (pure DTO) is ported first
//! to anchor the batch.

pub mod in_flight_completed_tool_store;
pub mod in_flight_delegation;
pub mod in_flight_delegation_live_store;
pub mod interrupted_assistant_xml_closer;
pub mod pending_remote_delegation;
pub mod remote_delegation_mcp_task_lifecycle_registry;

pub use in_flight_completed_tool_store::InFlightCompletedToolStore;
pub use in_flight_delegation::{InFlightDelegation, InFlightDelegationBuilder};
pub use in_flight_delegation_live_store::InFlightDelegationLiveStore;
pub use pending_remote_delegation::{PendingRemoteDelegation, PendingRemoteDelegationBuilder};
