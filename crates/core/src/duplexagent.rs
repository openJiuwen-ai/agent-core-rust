//! 双工智能体、会话引擎和宿主适配。
//!
//! [`DuplexReActAgent`] 的内置控制器通过 [`session`] 处理输入、工具回执和输出。
//! 协议适配随 MCP 和 A2A 功能启用。[`voice`] 供宿主接入语音模型和播报。
//! 现有调度器、外部执行器和事件处理器继续使用原有控制器接口。

// 会话和协议通过原有门面导出，目录结构跟随 Java 子工程及其包路径。
// 外部宿主仍使用 ability、async_tasks 和各控制器命名空间注册自定义执行器。
/// 按智能体 ID 注册和检索进程内的双工智能体。
pub mod agent_registry;

/// 供宿主把 MCP 和 A2A 连接到会话端口，能力随各自协议 feature 启用。
#[cfg(any(feature = "tools-mcp", feature = "a2a_remote"))]
#[path = "protocol/mod.rs"]
pub mod protocol;

#[path = "duplex/api/duplexagent/api/session/session_api.rs"]
mod session_api;
#[path = "duplex/core/duplexagent/sessionloop/mod.rs"]
mod sessionloop;
mod session_bridge;

/// 基于单代会话邮箱的双工引擎，供自定义模型、工具和输出适配器使用。
pub mod session {
    pub use super::session_api::*;
    pub use super::sessionloop::{Agent, Session, SessionEngine};
}
// —— 偏离：清单文档列在「下沉」，实测 jiuwen-va 测试仍在用（见上）⇒ 保留。 ——
pub mod ability;
pub mod async_tasks;
pub mod base;
pub mod delegation;
pub mod local_async;
pub mod matcher;
pub mod react;
pub mod remote_a2a_stream_bridge;
pub mod scheduler;
pub mod schema;
pub mod stream;
pub mod ua;
/// 语音会话的数据类型、端口与紧凑工具调用解析器。
pub mod voice;

// —— 下沉 5 模块（`ability` 除外，见上） ——
pub(crate) mod duplex_ability_manager;
pub(crate) mod duplex_controller_ua_support;
pub(crate) mod duplex_delegation_rails;
pub(crate) mod duplex_round_context;

// —— 根平铺 6 型的源文件（模块名不再对外） ——
pub(crate) mod duplex_agent_stream;
pub(crate) mod duplex_async_delegation_handoff;
pub(crate) mod duplex_controller;
pub(crate) mod duplex_delegation_session;
pub(crate) mod duplex_gated_tool_keys;
pub(crate) mod duplex_react_agent;

// —— 根平铺 6 型 ——
pub use duplex_agent_stream::DuplexAgentStream;
pub use duplex_async_delegation_handoff::DuplexAsyncDelegationHandoff;
pub use duplex_controller::StreamFrame;
pub use duplex_delegation_session::DuplexDelegationSession;
pub use duplex_gated_tool_keys::DuplexGatedToolKeys;
pub use duplex_react_agent::DuplexReActAgent;
