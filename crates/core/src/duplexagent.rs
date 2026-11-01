//! Duplex agent module - Rust port of `com.openjiuwen.core.duplexagent`.
//!
//! Sunk from the jni(java) crate so the duplex agent can call MCP tasks
//! directly in the Rust layer (no Java cast / reflection bridge). Mirrors the
//! Java package layout: [`schema`] (data + logic), then base, stream, ua,
//! matcher, coordinator, async, delegation, react, scheduler, and top-level
//! controllers (added in later phases).

// ===========================================================================
//  对外面（2026-10-11，C14/C15/C16 三段收窄；本文件由 C14a 从
//  `duplexagent/mod.rs` 纯 `git mv` 而来）
// ===========================================================================
//
// 形态（清单文档 §5 ⑩，Q10b 定 + Q14 第四轮按 jiuwen-va 重推）：
// **保留 11 个命名空间 + 根平铺 6 型 + 下沉 5 模块**。
//
// | 类别 | 名字 | 说明 |
// |---|---|---|
// | 目录组（9，组内平铺） | `schema` / `stream` / `scheduler` / `delegation` / `matcher` / `react` / `async_tasks` / `base` / `ua` | 各组 `mod.rs` 以 `pub use` 外露目标项，子文件 `pub(crate)` |
// | 单文件命名空间（2，整模块保留） | `agent_registry`（5 注册/查询函数，C06 三拆后只余 duplex 半边）、`remote_a2a_stream_bridge`（6 进程级桥函数） | 已是成组的对外面 |
// | 根平铺 6 型 | `DuplexReActAgent` / `StreamFrame` / `DuplexDelegationSession` / `DuplexAgentStream` / `DuplexAsyncDelegationHandoff` / `DuplexGatedToolKeys` | 源文件转 `pub(crate) mod`，模块名不再对外；后三型由 Q14 第四轮从「下沉」上移（jiuwen-va 在用） |
// | 下沉 5 模块 | `ability`* / `duplex_ability_manager` / `duplex_controller_ua_support` / `duplex_delegation_rails` / `duplex_round_context` | 零外部消费（`ability` 见下） |
//
// **`ability` 保留 `pub mod`（对清单文档 §5 ⑩「下沉 5 模块」的唯一偏离，硬约束）**：
// jiuwen-va 的 `src-tauri/src/bbp_navigation_lifecycle.rs:181`（`#[cfg(test)] mod
// tests`）在用 `duplexagent::ability::duplex_mcp_tool_adapter::{invoke_tool_direct,
// DuplexMcpToolAdapter}`。清单文档 §3.2 ⑧ 的 jiuwen-va 扫描漏了这个文件 ⇒ 该模块
// 仍有活消费方，下沉会打断 jiuwen-va 编译（用户硬约束：jiuwen-va 必须能编译通过）。
// 同一漏扫还带出 `async_tasks::tool::async_mcp_tool::AsyncTaskKwargs`（同文件
// `:182`），落点在 C15 的 `async_tasks` 组。
//
// 保留的「support 面」子命名空间（五条，**不平铺**）见各组 `mod.rs` 注记：
// `schema::{deferred_a2a_handoff_settle, react_round_context}` /
// `stream::agent_stream_session_support` / `delegation::remote_a2a_progress_speak_bridge`
// / `react::cockpit_xml_aligner`。

// —— C06 三拆：注册表随所存类型归属——ReAct 半边迁 `react_agent::agent_registry`、
//    controller 半边迁 `controller_agent::agent_registry`；本模块只留 duplex 5 函数。
//    既有外部路径 `duplexagent::agent_registry::{…}` 不变。 ——
pub mod agent_registry;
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
