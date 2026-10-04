//! 进程执行入口与生命周期门面 —— Java `com.openjiuwen.core.runner.Runner`
//! 的 Rust 对应层。分层规则：本模块只被 FFI（jni/napi/py/capi）与示例/
//! 集成测试消费；crate 内生产代码（single_agent / duplexagent /
//! models / tools / …）读工具/模型/agent 走
//! [`crate::global_resource_registry`]，读会话走 `session`，**不回指本模块**
//! （cfg(test) 除外）。子模块均 pub(crate)，对外仅平铺
//! [`Runner`] / [`AgentRef`] / [`ResourceMgr`]。

pub(crate) mod agent_team_bridge;
pub(crate) mod callback;
pub(crate) mod mq;
pub(crate) mod resource;
pub(crate) mod runner;
pub(crate) mod server_adapter;

pub use resource::ResourceMgr;
pub use runner::{AgentRef, Runner};
