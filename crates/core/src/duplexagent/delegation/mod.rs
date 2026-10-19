//! Duplex-agent delegation: in-flight remote tool-call tracking and A2A
//! handoff. Mirrors Java `com.openjiuwen.core.duplexagent.delegation`.
//!
//! Most files here depend on sibling delegation types (`InFlightDelegationLiveStore`,
//! `SupersededHostTaskStore`, `InFlightCompletedToolStore`, ...) plus session
//! state APIs not yet ported; `InFlightDelegation` (pure DTO) is ported first
//! to anchor the batch.

// —— 2026-10-11（C16 门面收窄）：**组内平铺** ——
//
// 子文件一律 `pub(crate)`，对外只走下方 `pub use` 清单（清单文档 §5 ⑩ 的目标项，
// 实测 jni ∪ jiuwen-va 消费面）。crate 内深路径不变；非目标项的原 `pub use` 就地改
// `pub(crate) use`（crate 内旧路径照旧可用）。
// **保留** `remote_a2a_progress_speak_bridge`（support 面子命名空间，不平铺）：其
// `forward` 是 6 参 async 泛名，平铺到 `delegation::` 会撞语义；消费方 jni 本就按模块
// 名导入 ⇒ 保留则零改动。
pub(crate) mod background_delegation_event_publisher;
pub(crate) mod background_delegation_result_publisher;
pub(crate) mod delegation_tool_args_util;
pub(crate) mod in_flight_completed_tool_store;
pub(crate) mod in_flight_delegation;
pub(crate) mod in_flight_delegation_live_store;
pub(crate) mod in_flight_delegation_registry;
pub(crate) mod in_flight_delegation_rail_support;
pub(crate) mod in_flight_delegation_tool_call_filter;
pub(crate) mod in_flight_local_tool_interrupt_rail;
pub(crate) mod in_flight_placeholder_service;
pub(crate) mod interrupted_assistant_xml_closer;
pub(crate) mod pending_remote_delegation;
pub(crate) mod pending_remote_delegation_store;
pub(crate) mod remote_a2a_progress_event_parser;
pub mod remote_a2a_progress_speak_bridge;
pub(crate) mod remote_agent_delegation_rail;
pub(crate) mod remote_delegation_mcp_task_lifecycle_registry;
pub(crate) mod remote_delegation_progress_event_publisher;
pub(crate) mod superseded_host_task_store;

// —— 组内平铺 ——
pub use in_flight_delegation_registry::InFlightDelegationRegistry;
pub use remote_agent_delegation_rail::{set_remote_a2a_cancel_handler, RemoteA2aCancelHandler};
pub use superseded_host_task_store::SupersededHostTaskStore;

// crate 内沿用（非对外项）
pub(crate) use in_flight_completed_tool_store::InFlightCompletedToolStore;
pub(crate) use in_flight_delegation::{InFlightDelegation, InFlightDelegationBuilder};
pub(crate) use in_flight_delegation_live_store::InFlightDelegationLiveStore;
pub(crate) use in_flight_delegation_tool_call_filter::InFlightDelegationToolCallFilter;
pub(crate) use in_flight_placeholder_service::{CommitResult, DanglingCall, InFlightPlaceholderService};
pub(crate) use pending_remote_delegation::{PendingRemoteDelegation, PendingRemoteDelegationBuilder};
pub(crate) use pending_remote_delegation_store::PendingRemoteDelegationStore;
