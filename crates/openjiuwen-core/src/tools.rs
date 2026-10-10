//! `tools` 公开门面兼模块根（物理实现 `src/tools/`）。
//!
//! 原 `foundation::tool` 已物理并入此处（方案见
//! hupii_docs《jiuwen-core-foundation拆解-方案与计划》）。子模块 `pub(crate)`，
//! 对外只走下方清单；外部路径即 `openjiuwen_core::tools::…`。
//!
//! 收缩决策：`service_api` 子树（RestfulApi / RestfulApiCard / ApiParam* / parser 7 件）
//! **不暴露** —— 唯一外部消费是 migrate 测试，已随门面方案移除；crate 内部单测保留覆盖。
//! `mcp::task` 与 `mcp::client` 深路径有生产消费（jni / harness），按拍平决策上根。

// —— 子模块声明（pub(crate)：crate 内深路径可达；对外只走下方清单）——
pub(crate) mod function;
pub(crate) mod mcp;
pub(crate) mod service_api;
pub(crate) mod tool_card;
pub(crate) mod tool_exec_context;
pub(crate) mod tool_info;

// —— 公开门面清单（对外 API；原 foundation 时代 tools.rs 门面逐条平移）——

// 工具卡与信息
pub use tool_card::{Tool, ToolCard, ToolSessionChannel};
pub use tool_info::{McpToolInfo, ToolInfo};

// 工具执行语境（Tool::invoke_with_context / cancel_with_context 签名面；
// 类型本体 tool_exec_context，single_agent::runtime 原路径 re-export）
pub use tool_exec_context::{
    Cancellation, EventSink, ExecutionBackend, RunIdentity, RuntimeEvent, ToolExecutionContext,
    WorkspaceBinding,
};

// 本地函数
pub use function::LocalFunction;

// MCP（mcp 根 + client/task 深路径拍平）
pub use mcp::{
    create_client, create_client_with_task_view, generate_mcp_tool_id, McpClient, McpServerConfig,
    McpTaskToolHandle, McpTool, McpToolCard, McpToolResult, NO_TIMEOUT,
};
pub use mcp::client::sdk_mcp_client::set_request_timeout_override_seconds;
pub use mcp::stdio_client::StdioMcpClient;
pub use mcp::task::mcp_task_metadata::task_support_from_tool_map;
pub use mcp::task::mcp_task_support_mode::McpTaskSupportMode;
pub use mcp::task::mcp_task_tool_cards::{register_task_support, upgrade};
pub use mcp::task::{McpTaskClient, McpTaskClientCapabilities, McpTaskState};
