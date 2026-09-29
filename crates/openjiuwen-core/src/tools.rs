//! `tools` 公开门面 — 工具侧外部访问的唯一入口。
//!
//! 原 `openjiuwen_core::foundation::tool::…` 路径收窄为 `openjiuwen_core::tools::…`
//! （方案见 docs《jiuwen-core-agents门面-方案与计划》§12）。门面清单即对外 API。
//!
//! 收缩决策：`service_api` 子树（RestfulApi / RestfulApiCard / ApiParam* / parser 7 件）
//! **不暴露** —— 唯一外部消费是 migrate 测试，已随本方案移除；crate 内部单测保留覆盖。
//! `mcp::task` 与 `mcp::client` 深路径有生产消费（jni / harness），按拍平决策上根。

// —— 工具卡与信息（tool::tool_card / tool::tool_info）——
pub use crate::foundation::tool::tool_card::{Tool, ToolCard};
pub use crate::foundation::tool::tool_info::{McpToolInfo, ToolInfo};

// —— 本地函数（tool::function）——
pub use crate::foundation::tool::function::LocalFunction;

// —— MCP（tool::mcp 根 + client/task 深路径拍平）——
pub use crate::foundation::tool::mcp::{
    create_client, create_client_with_task_view, generate_mcp_tool_id, McpClient, McpServerConfig,
    McpTool, McpToolCard, McpToolResult, NO_TIMEOUT,
};
pub use crate::foundation::tool::mcp::client::sdk_mcp_client::set_request_timeout_override_seconds;
pub use crate::foundation::tool::mcp::stdio_client::StdioMcpClient;
pub use crate::foundation::tool::mcp::task::mcp_task_metadata::task_support_from_tool_map;
pub use crate::foundation::tool::mcp::task::mcp_task_support_mode::McpTaskSupportMode;
pub use crate::foundation::tool::mcp::task::mcp_task_tool_cards::{register_task_support, upgrade};
pub use crate::foundation::tool::mcp::task::{McpTaskClient, McpTaskClientCapabilities, McpTaskState};
