//! Duplex-agent schema: pure-data records, enums, key constants, and the
//! process-wide registries / context holders the delegation & react layers
//! build on. Mirrors `com.openjiuwen.core.duplexagent.schema`.

// —— 2026-10-11（C14 门面收窄）：**组内平铺** ——
//
// 子文件一律 `pub(crate)`，对外只走下方 `pub use` 清单（清单文档 §5 ⑩ 的 schema
// 目标项，实测 jni ∪ jiuwen-va 消费面）。crate 内深路径
// （`crate::duplexagent::schema::<file>::…`）不变。jni / jiuwen-va 侧改指平铺名。
//
// **保留两个「support 面」子命名空间（不平铺）**：`deferred_a2a_handoff_settle` /
// `react_round_context` —— 平铺后函数名过泛，且消费方本就按「模块别名」导入
// （`deferred_a2a_handoff_settle`、`react_round_context as rrc`）⇒ 保留则相关导入零改动。
//
// 落点注记（E0365，承 C01）：`crate::common` 的四个 key 子模块已 `pub(crate)`，故
// 这里只能以 `pub(crate) use <模块>` 引入（具名模块 `pub use` 会 E0365），其**项**
// 由下方平铺清单外露。
pub(crate) mod async_delegation_bridge;
pub(crate) mod async_delegation_bridge_registry;
pub(crate) mod background_completion_policy_resolver;
pub(crate) mod background_completion_query_formatter;
pub(crate) mod background_completion_query_formatter_source;
pub(crate) mod background_delegation_completion_payload;
pub(crate) mod background_delegation_handoff;
pub(crate) mod barge_gated_cancel_hook;
pub mod deferred_a2a_handoff_settle;
pub(crate) mod gated_cancel_side;
pub(crate) mod gated_tool_barge_cancel_support;
pub(crate) mod gated_tool_call;
// `crate::common::gated_tool_call_keys` 已转 `pub(crate)` ⇒ 具名模块 re-export 须同改
// `pub(crate) use`（否则 E0365）；项级 `pub use` 在下方平铺清单里。
pub(crate) use crate::common::gated_tool_call_keys;
pub(crate) mod gated_tool_call_registry;
pub(crate) mod gated_tool_call_status;
pub(crate) mod gated_tool_cancel_ta_formatter;
pub(crate) use crate::common::in_flight_delegation_keys;
pub(crate) mod in_flight_synthetic_ta_formatter;
pub(crate) use crate::common::message_metadata_keys;
pub(crate) mod message_stamper;
pub(crate) use crate::common::pending_remote_delegation_keys;
pub(crate) mod pending_remote_view;
pub(crate) mod progress_query_formatter_resolver;
pub(crate) mod progress_query_formatter_source;
pub mod react_round_context;
pub(crate) mod remote_delegation_progress_payload;
pub(crate) mod remote_delegation_progress_query_formatter;
pub(crate) use crate::common::result_type_keys;
pub(crate) mod synthetic_ta_content;

// —— 组内平铺 ——
pub use background_completion_query_formatter::{
    BackgroundCompletionQueryFormatter, DefaultBackgroundCompletionQueryFormatter,
};
pub use background_delegation_completion_payload::BackgroundDelegationCompletionPayload;
pub use gated_cancel_side::GatedCancelSide;
pub use gated_tool_barge_cancel_support::{CancelTaFormatter, GatedBargeCancelHandler};
pub use gated_tool_call::GatedToolCall;
pub use gated_tool_call_keys::GatedToolCallKeys;
pub use gated_tool_call_registry::default_registry;
pub use in_flight_delegation_keys::InFlightDelegationKeys;
pub use in_flight_synthetic_ta_formatter::{
    DefaultInFlightPlaceholderFormatter, InFlightPlaceholderFormatter,
};
pub use remote_delegation_progress_payload::RemoteDelegationProgressPayload;
pub use remote_delegation_progress_query_formatter::RemoteDelegationProgressQueryFormatter;
pub use synthetic_ta_content::{InFlightPlaceholderContent, SyntheticTaContent};
