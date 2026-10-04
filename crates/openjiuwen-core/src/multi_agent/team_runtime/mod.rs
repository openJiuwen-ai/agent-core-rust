//! `team_runtime` - the agent-team message plane (envelope / bus / router).
//!
//! Port of Python `openjiuwen.core.multi_agent.team_runtime`. The Python
//! package's `__init__.py:44-50` `__all__` lists six names; the table below maps
//! each one and records where it lands:
//!
//! | Python (`team_runtime.__all__`) | Rust | 状态 |
//! |---|---|---|
//! | `MessageEnvelope` | [`MessageEnvelope`] | M08 ✅ |
//! | `MessageBus` / `MessageBusConfig` | `message_bus`（M11） | 待 |
//! | `TeamRuntime` / `RuntimeConfig` | `team_runtime`（M12） | 待 |
//! | `CommunicableAgent` | `communicable_agent`（M13） | 待 |
//!
//! One name the Python package defines but does **not** re-export:
//! `MessageRouter` lives in `team_runtime/message_router.py` and is imported
//! from that submodule directly (the tests do the same), so Rust keeps it a
//! plain submodule too (M10) rather than lifting it into the facade.
//!
//! 层位：第 4 层（随 `multi_agent`）；不得回指 `crate::runner`、不得横向连
//! `duplexagent`，由 `tests/arch_multi_agent_layers.rs` 的断言 1 把守。

pub mod envelope;

pub use envelope::MessageEnvelope;
