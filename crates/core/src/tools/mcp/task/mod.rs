//! 通过 [`super::McpClient::send_custom_request`] 执行 MCP Tasks RPC。
//! `tools/call` 可立即给出结果或创建任务，后者使用 `tasks/get`、`tasks/update`
//! 和 `tasks/result` 获取状态、补充输入和读取结果。

pub mod mcp_elicit_support;
pub mod mcp_sdk_rpc_support;
pub mod mcp_task_client;
#[path = "../../../protocol/mcp/foundation/tool/mcp/task/mcp_task_client_capabilities.rs"]
pub mod mcp_task_client_capabilities;
#[path = "../../../protocol/mcp/foundation/tool/mcp/task/mcp_task_json_rpc.rs"]
pub mod mcp_task_json_rpc;
#[path = "../../../protocol/mcp/foundation/tool/mcp/task/mcp_task_metadata.rs"]
pub mod mcp_task_metadata;
#[path = "../../../protocol/mcp/foundation/tool/mcp/task/mcp_task_rpc_steps.rs"]
pub mod mcp_task_rpc_steps;
#[path = "../../../protocol/mcp/foundation/tool/mcp/task/mcp_task_state.rs"]
pub mod mcp_task_state;
#[path = "../../../protocol/mcp/foundation/tool/mcp/task/mcp_task_status.rs"]
pub mod mcp_task_status;
#[path = "../../../protocol/mcp/foundation/tool/mcp/task/mcp_task_status_messages.rs"]
pub mod mcp_task_status_messages;
#[path = "../../../protocol/mcp/foundation/tool/mcp/task/mcp_task_support_mode.rs"]
pub mod mcp_task_support_mode;
#[path = "../../../protocol/mcp/foundation/tool/mcp/task/mcp_task_tool_card.rs"]
pub mod mcp_task_tool_card;
#[path = "../../../protocol/mcp/foundation/tool/mcp/task/mcp_task_tool_cards.rs"]
pub mod mcp_task_tool_cards;

pub use mcp_elicit_support::{ElicitAction, ElicitFormRequest, ElicitResult};
pub use mcp_task_client::McpTaskClient;
pub use mcp_task_client_capabilities::McpTaskClientCapabilities;
pub use mcp_task_json_rpc::InputRequestEntry;
pub use mcp_task_state::McpTaskState;
pub use mcp_task_status::McpTaskStatus;
pub use mcp_task_status_messages::McpTaskStatusMessages;
pub use mcp_task_support_mode::McpTaskSupportMode;
pub use mcp_task_tool_card::McpTaskToolCard;
pub use mcp_task_tool_cards::{register_task_support, upgrade};

/// Default lifetime of a newly submitted MCP task, matching McpTaskRpcSteps.
pub const DEFAULT_TASK_TTL_MS: u64 = 90_000;
#[path = "../../../protocol/mcp/foundation/tool/mcp/task/mcp_custom_request_client.rs"]
pub mod mcp_custom_request_client;
