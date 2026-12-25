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
// —— 二级刀门控（《jiuwen-core-feature切分-方案与计划》§3.2 tools 组 / §4.2 / §4.3）——
// 面（`tool_card` / `tool_info` / `tool_exec_context`）随 `tools-core`，恒在；
// 三个 provider 面各随一刀，关刀即出图：
//   `tools-local` = `function.rs`（`LocalFunction`）
//   `tools-mcp`   = `mcp/**`（+ 下方 mcp 门面项 + `Tool` 的两个 mcp 钩子 + runner 的
//                   MCP 注册面），`rmcp` 亦随本刀 optional
//   `tools-rest`  = `service_api/**`（`RestfulApi` 一族；`Tool::is_restful_api` 这个
//                   bool 开关留在面里，关刀后恒 `false`）
#[cfg(feature = "tools-local")]
pub(crate) mod function;
#[cfg(feature = "tools-mcp")]
pub(crate) mod mcp;
#[cfg(feature = "tools-rest")]
pub(crate) mod service_api;
pub(crate) mod tool_card;
pub(crate) mod tool_exec_context;
pub(crate) mod tool_info;

// —— 公开门面清单（对外 API；原 foundation 时代 tools.rs 门面逐条平移）——

// 工具卡与信息
pub use tool_card::{with_tool_timeout, Tool, ToolCard, ToolSessionChannel, DEFAULT_TOOL_TIMEOUT};
pub use tool_info::{McpToolInfo, ToolInfo};

// 工具执行语境（Tool::invoke_with_context / cancel_with_context 签名面；
// 类型本体 tool_exec_context，react_agent::runtime 原路径 re-export）
pub use tool_exec_context::{
    Cancellation, EventSink, ExecutionBackend, RunIdentity, RuntimeEvent, ToolExecutionContext,
    WorkspaceBinding,
};

// 本地函数（随 `tools-local`）
#[cfg(feature = "tools-local")]
pub use function::LocalFunction;

// MCP（mcp 根 + client/task 深路径拍平；随 `tools-mcp`）
#[cfg(feature = "tools-mcp")]
pub use mcp::{
    create_client, create_client_with_task_view, generate_mcp_tool_id, McpClient, McpServerConfig,
    McpTaskToolHandle, McpTool, McpToolCard, McpToolResult, NO_TIMEOUT,
};
#[cfg(feature = "tools-mcp")]
pub use mcp::client::sdk_mcp_client::set_request_timeout_override_seconds;
#[cfg(feature = "tools-mcp")]
pub use mcp::stdio_client::StdioMcpClient;
#[cfg(feature = "tools-mcp")]
pub use mcp::task::mcp_task_metadata::task_support_from_tool_map;
#[cfg(feature = "tools-mcp")]
pub use mcp::task::mcp_task_support_mode::McpTaskSupportMode;
#[cfg(feature = "tools-mcp")]
pub use mcp::task::mcp_task_tool_cards::{register_task_support, upgrade};
#[cfg(feature = "tools-mcp")]
pub use mcp::task::{McpTaskClient, McpTaskClientCapabilities, McpTaskState};

#[cfg(feature = "tools-mcp")]
pub use mcp::{
    client::{
        jdk_mcp_http_wire::JdkMcpHttpWire,
        mcp_auth_headers_provider::McpAuthHeadersProvider,
        mcp_client_transports::{
            clear_mcp_transport, register_mcp_transport, McpTransportRegistration,
        },
        mcp_dynamic_auth_headers::McpDynamicAuthHeaders,
        mcp_http_wire::{McpHttpResponse, McpHttpWire},
        mcp_list_tools_meta::{with_list_tools_meta, McpListToolsMeta},
        mcp_server_version_check::{probe_mcp_version, McpServerVersionCheck, ProbeSupplier},
        sdk_mcp_client::SdkMcpClient,
        wire_backed_mcp_client_transport::WireBackedMcpClientTransport,
    },
    mcp_client_registry::McpClientRegistry,
};
