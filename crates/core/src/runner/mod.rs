//! 进程执行入口与生命周期门面 —— Java `com.openjiuwen.core.runner.Runner`
//! 的 Rust 对应层。分层规则：本模块只被 FFI（jni/napi/py/capi）与示例/
//! 集成测试消费；crate 内生产代码（react_agent / duplexagent /
//! models / tools / …）读工具/模型/agent 走
//! [`crate::global_resource_registry`]，读会话走 `session`，**不回指本模块**
//! （cfg(test) 除外）。子模块均 pub(crate)，对外仅平铺
//! [`Runner`] / [`AgentRef`] / [`ResourceMgr`]；`duplex_team` 例外——FFI
//! 宿主需要构造 duplex team agent（P2），故公开为 `pub mod`。

pub(crate) mod agent_team_bridge;
pub(crate) mod callback;
// FFI hosts (PyO3/JNI/NAPI) bind the callback framework through this facade;
// the module stays crate-private so its internals are not a stable surface.
pub use callback::CallbackFramework;
// P2: duplex agent adapters. runner is the only layer allowed to name both
// `duplexagent` and `multi_agent` (arch gates forbid both directions).
// Public: FFI hosts pre-build the async agent and wrap it in a sync factory.
#[cfg(all(feature = "duplex_core", feature = "multi_agent"))]
pub mod duplex_team;
// P4: duplex turn ledger (concurrent turns, output policy, TURN_* events).
// 门控只随 `duplex_core`：唯一 crate 内消费方是
// `duplexagent/react/reactloop/react_force_finish_support.rs`（随 `duplex_core`
// 编），本文件零 `multi_agent` 依赖。原 `all(duplex_agent, multi_agent)` 会让
// 单开 `duplex_agent` / `a2a_server` 两把刀 E0432（README §3 刀矩阵口径），
// 2026-11-02 收窄。
#[cfg(feature = "duplex_core")]
pub mod duplex_turns;
// Shared supersede/placeholder hook (single-agent + team) and the single-agent
// turn executor. Both only need `duplex_core`; the team re-exports the hook.
#[cfg(feature = "duplex_core")]
pub mod duplex_turn_support;
#[cfg(feature = "duplex_core")]
pub mod duplex_agent_turns;
/// 语音输入、轮次接管和播报的宿主适配。
#[cfg(feature = "duplex_core")]
pub mod voice;
pub(crate) mod resource;
pub(crate) mod runner;
// —— 2026-10-14（P7b）：**mq 面**随 `runner`（§8-12「MQ 半边与 `dmq` 同侧」）。
//    `server_adapter` 是纯 MQ 服务端桥（`MqServerAdapter` / `MessageTask` /
//    `mq_message_utils` / `AgentAdapter`），其唯一依赖面是
//    `remote_agent_access::dmq`（同刀门控）⇒ 两处同开同关。实测**零消费方**
//    （crate 内 `runner/server_adapter::` 无外部引用，四桥 FFI 亦零命名），
//    故整块出图无连带。L0–L2/full 四档皆含 `runner`，设备档零影响；
//    本 cfg 的作用是让「关 `runner`」的档位自洽（P0 起的刀矩阵要求单刀可编）。
#[cfg(feature = "runner")]
pub(crate) mod server_adapter;

pub use resource::ResourceMgr;
pub use runner::{AgentRef, Runner};
