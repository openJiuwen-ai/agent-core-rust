//! `team_runtime` - the agent-team message plane (envelope / bus / router).
//!
//! Port of Python `openjiuwen.core.multi_agent.team_runtime`. The Python
//! package's `__init__.py:44-50` `__all__` lists six names; the table below maps
//! each one and records where it lands:
//!
//! | Python (`team_runtime.__all__`) | Rust | 状态 |
//! |---|---|---|
//! | `MessageEnvelope` | [`MessageEnvelope`] | M08 ✅ |
//! | `MessageBus` / `MessageBusConfig` | [`MessageBus`] / [`MessageBusConfig`] | M11 ✅ |
//! | `TeamRuntime` / `RuntimeConfig` | [`TeamRuntime`] / [`RuntimeConfig`] | M12 ✅ |
//! | `CommunicableAgent` | [`CommunicableAgent`] | M13 ✅ |
//!
//! Two names the Python package defines but does **not** re-export:
//! `MessageRouter` (M10) and [`SubscriptionManager`] (M09) live in their own
//! submodules and are imported from there directly - the tests and the bus do
//! the same - so Rust keeps them plain submodules too rather than lifting them
//! into the facade.
//!
//! 层位：第 4 层（随 `multi_agent`）；不得回指 `crate::runner`、不得横向连
//! `duplexagent`，由 `tests/arch_multi_agent_layers.rs` 的断言 1 把守。

// —— 2026-10-11（C13 门面收窄）：组内六个子模块转 `pub(crate)`，组内平铺 ——
//    对外只走下方 `pub use` 清单（清单文档 §3.2 ⑨ 表的 Python 消费项
//    `openjiuwen.core.multi_agent.team_runtime.*`）。crate 内深路径不变。 ——
pub(crate) mod communicable_agent;
pub(crate) mod envelope;
pub(crate) mod message_bus;
pub(crate) mod message_router;
pub(crate) mod subscription_manager;
pub(crate) mod team_runtime;

pub use communicable_agent::CommunicableAgent;
pub use envelope::MessageEnvelope;
pub use message_bus::{MessageBus, MessageBusConfig};
pub use message_router::MessageRouter;
pub use subscription_manager::SubscriptionManager;
pub use team_runtime::{RuntimeConfig, TeamRuntime};
