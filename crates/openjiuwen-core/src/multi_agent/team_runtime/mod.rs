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

pub mod communicable_agent;
pub mod envelope;
pub mod message_bus;
pub mod message_router;
pub mod subscription_manager;
pub mod team_runtime;

pub use communicable_agent::CommunicableAgent;
pub use envelope::MessageEnvelope;
pub use message_bus::{MessageBus, MessageBusConfig};
pub use team_runtime::{RuntimeConfig, TeamRuntime};
