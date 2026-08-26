//! Duplex-agent delegation: in-flight remote tool-call tracking and A2A
//! handoff. Mirrors Java `com.openjiuwen.core.duplexagent.delegation`.
//!
//! Most files here depend on sibling delegation types (`InFlightDelegationLiveStore`,
//! `SupersededHostTaskStore`, `InFlightCompletedToolStore`, ...) plus session
//! state APIs not yet ported; `InFlightDelegation` (pure DTO) is ported first
//! to anchor the batch.

pub mod background_delegation_event_publisher;
pub mod background_delegation_result_publisher;
pub mod barge_jvm_mirror;
pub mod delegation_tool_args_util;
pub mod in_flight_completed_tool_store;
pub mod in_flight_delegation;
pub mod in_flight_delegation_live_store;
pub mod in_flight_delegation_registry;
pub mod in_flight_delegation_rail_support;
pub mod in_flight_delegation_tool_call_filter;
pub mod in_flight_local_tool_interrupt_rail;
pub mod in_flight_placeholder_service;
pub mod interrupted_assistant_xml_closer;
pub mod pending_remote_delegation;
pub mod pending_remote_delegation_store;
pub mod remote_agent_delegation_rail;
pub mod remote_a2a_progress_event_parser;
pub mod remote_a2a_progress_speak_bridge;
pub mod remote_delegation_mcp_task_lifecycle_registry;
pub mod remote_delegation_progress_event_publisher;
pub mod superseded_host_task_store;

pub use barge_jvm_mirror::{
    mirror_placeholder_committed, mirror_rail, set_placeholder_mirror, set_rail_mirror,
    PlaceholderMirrorFn, RailMirrorFn,
};
pub use in_flight_completed_tool_store::InFlightCompletedToolStore;
pub use in_flight_delegation::{InFlightDelegation, InFlightDelegationBuilder};
pub use in_flight_delegation_live_store::InFlightDelegationLiveStore;
pub use in_flight_delegation_registry::InFlightDelegationRegistry;
pub use in_flight_delegation_tool_call_filter::InFlightDelegationToolCallFilter;
pub use in_flight_placeholder_service::{
    CommitResult, DanglingCall, InFlightPlaceholderService, JvmPlaceholderMirror,
};
pub use pending_remote_delegation::{PendingRemoteDelegation, PendingRemoteDelegationBuilder};
pub use pending_remote_delegation_store::PendingRemoteDelegationStore;
pub use superseded_host_task_store::SupersededHostTaskStore;
