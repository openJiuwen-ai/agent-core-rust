//! 双工会话、宿主扩展和语音接入的公开门面。
//!
//! [SessionEngine](session::SessionEngine) 负责模型轮次、工具回执和提交。
//! [DuplexReActAgent] 在该引擎上提供 Agent 生命周期、流式输出和宿主回调。
//! [voice] 提供语音模型、工具识别与播报端口。

/// 供宿主把 MCP 和 A2A 连接到会话端口，能力随各自协议 feature 启用。
#[cfg(any(feature = "tools-mcp", feature = "a2a_remote"))]
#[path = "duplex_agent/protocol/mod.rs"]
pub mod protocol;

#[path = "duplex_agent/duplex/api/duplexagent/api/session/session_api.rs"]
mod session_api;
#[path = "duplex_agent/duplex/core/duplexagent/sessionloop/mod.rs"]
mod sessionloop;

/// 基于单代会话邮箱的双工引擎，供自定义模型、工具和输出适配器使用。
pub mod session {
    pub use super::session_api::*;
    pub use super::sessionloop::{Agent, Session, SessionEngine, SnapshotRows};
}

#[path = "duplex_agent/duplex/agent/mod.rs"]
mod agent;
/// 端侧模型配置。
#[path = "duplex_agent/duplex/agent/config.rs"]
pub mod react;
/// 语音音频、模型、工具及播报端口。
#[path = "duplex_agent/duplex/voice/mod.rs"]
pub mod voice;
pub use agent::{
    DuplexReActAgent, DuplexStream, Endpoint, SessionObserver, SessionOutput, StreamFrame,
};

/// 将单次输入和观察者绑定到持续会话。
#[path = "duplex_agent/duplex/agent/local_input.rs"]
pub mod turns;
