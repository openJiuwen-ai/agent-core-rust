//! Graph engine — Rust native port of `openjiuwen.core.graph`.
//!
//! # Origin
//!
//! Initially this module held only the *interface surface* the session/runner
//! layer referenced (`core.graph.pregel` + `core.graph.store` +
//! `core.graph.stream_actor`), while the engine itself stayed on the Java side.
//! That was recorded in `core-rust-sink` as R-2/R-3, but the scope of that
//! requirement was narrower than it reads: it covered the **JNI-side Java tree's
//! two POJO classes** (`WorkflowCard` + `WorkflowChunk`), not the engine.
//! See `openspec/changes/archive/2026-09-07-core-rust-sink/specs/core-rust-sink/spec.md`.
//!
//! This module is now being grown into the full engine (see
//! `openspec/changes/<date>-graph-workflow-rust-native/`). The upstream source of
//! truth is the **Python** implementation (`openjiuwen/core/graph`, v0.1.19);
//! the Java port (`com.openjiuwen.core.graph`, v0.1.12) is a *lossy* downstream
//! copy — it dropped CNF barrier groups, `_resolve_barrier_groups`, vertex
//! retry/timeout, and multi-interrupt — so Java is used for cross-checking only.
//!
//! # Layout
//!
//! Sub-modules mirror the upstream sub-packages:
//! - [`pregel`] — BSP execution engine (`pregel/`).
//! - [`store`] — graph state persistence (`store/`).
//! - [`stream_actor`] — inter-node streaming (`stream_actor/`).
//!
//! # Dependency rule
//!
//! `graph` MUST NOT depend on `crate::workflow` (enforced by
//! `tests/arch_graph_independence.rs`). The shared execution-surface types
//! (`ComponentAbility` / `CompIOConfig`) live here in [`io`], not in `workflow`.

pub mod pregel;
pub mod store;
pub mod stream_actor;

pub use pregel::{GraphInterrupt, Interrupt};
pub use store::{GraphStore, GraphStoreState, InMemoryStore};
pub use stream_actor::ActorManager;

// ---- PregelConstants (Java `core.graph.pregel.PregelConstants`) ----

pub const START: &str = "__start__";
pub const END: &str = "__end__";
pub const MAX_RECURSIVE_LIMIT: i32 = 10000;
pub const TASK_STATUS_INTERRUPT: &str = "__interrupt__";
pub const TASK_STATUS_ERROR: &str = "__error__";
pub const NS_SEPARATOR: &str = ":";
pub const NS_REPLACE_CHAR: &str = "#";
pub const NS: &str = "ns";
pub const PARENT_NS: &str = "parent_ns";
pub const SESSION_ID: &str = "session_id";
pub const RECURSION_LIMIT: &str = "recursion_limit";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pregel_constants() {
        assert_eq!(TASK_STATUS_INTERRUPT, "__interrupt__");
        assert_eq!(TASK_STATUS_ERROR, "__error__");
        assert_eq!(START, "__start__");
        assert_eq!(END, "__end__");
        assert_eq!(MAX_RECURSIVE_LIMIT, 10000);
    }
}
