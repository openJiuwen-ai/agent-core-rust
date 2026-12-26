//! 进程执行入口与生命周期门面 —— Java `com.openjiuwen.core.runner.Runner`
//! 的 Rust 对应层。分层规则：本模块只被 FFI（jni/napi/py/capi）与示例/
//! 集成测试消费；crate 内生产代码（react_agent / duplexagent /
//! models / tools / …）读工具/模型/agent 走
//! [`crate::global_resource_registry`]，读会话走 `session`，**不回指本模块**
//! 对外通过 Runner、AgentRef 和 ResourceMgr 使用。

pub(crate) mod agent_team_bridge;
pub(crate) mod callback;
// FFI hosts (PyO3/JNI/NAPI) bind the callback framework through this facade;
// the module stays crate-private so its internals are not a stable surface.
pub use callback::CallbackFramework;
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
