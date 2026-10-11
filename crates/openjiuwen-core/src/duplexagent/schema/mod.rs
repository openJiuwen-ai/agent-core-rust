//! Duplex-agent schema: pure-data records, enums, key constants, and the
//! process-wide registries / context holders the delegation & react layers
//! build on. Mirrors `com.openjiuwen.core.duplexagent.schema`.

pub mod async_delegation_bridge;
pub mod async_delegation_bridge_registry;
pub mod background_completion_policy_resolver;
pub mod background_completion_query_formatter;
pub mod background_completion_query_formatter_source;
pub mod background_delegation_completion_payload;
pub mod background_delegation_handoff;
pub mod barge_gated_cancel_hook;
pub mod deferred_a2a_handoff_settle;
pub mod gated_cancel_side;
pub mod gated_tool_barge_cancel_support;
pub mod gated_tool_call;
// —— 2026-10-11（C01）：`crate::common::gated_tool_call_keys` 已转 `pub(crate)`
//    ⇒ 具名模块 re-export 须同改 `pub(crate) use`（否则 E0365）；项级 `pub use`
//    在下方，`GatedToolCallKeys` 仍从 `duplexagent::schema` 外露。
pub(crate) use crate::common::gated_tool_call_keys;
pub mod gated_tool_call_registry;
pub mod gated_tool_call_status;
pub mod gated_tool_cancel_ta_formatter;
pub(crate) use crate::common::in_flight_delegation_keys;
pub mod in_flight_synthetic_ta_formatter;
pub(crate) use crate::common::message_metadata_keys;
pub mod message_stamper;
pub(crate) use crate::common::pending_remote_delegation_keys;
pub mod pending_remote_view;
pub mod progress_query_formatter_resolver;
pub mod progress_query_formatter_source;
pub mod react_round_context;
pub mod remote_delegation_progress_payload;
pub mod remote_delegation_progress_query_formatter;
pub(crate) use crate::common::result_type_keys;
pub mod synthetic_ta_content;

pub use gated_tool_call_keys::GatedToolCallKeys;
pub use in_flight_delegation_keys::InFlightDelegationKeys;
pub use in_flight_synthetic_ta_formatter::{
    InFlightPlaceholderFormatter, InFlightSyntheticTaFormatter,
};
pub use synthetic_ta_content::{InFlightPlaceholderContent, SyntheticTaContent};
