//! Graph-layer interface surface sunk to Rust (Java `com.openjiuwen.core.graph`).
//!
//! Minimal Rust realization of the graph types the session/runner layer
//! references (Java `core.graph.pregel` + `core.graph.store` +
//! `core.graph.stream_actor`). The session/runner layer depends only on the
//! *interfaces* of these - the engines that consume them stay Java (core-rust-sink
//! R-2/R-3: graph engine remains a Java thin-shell). Only the trait / POJO /
//! constant surface session/runner touches is sunk here.
//!
//! Sub-modules mirror Java sub-packages:
//! - [`pregel`] - `Interrupt` / `GraphInterrupt` (Java `core.graph.pregel`).
//! - [`store`] - `GraphStore` / `GraphStoreState` / `InMemoryStore`
//!   (Java `core.graph.store`).
//! - [`stream_actor`] - `ActorManager` (Java `core.graph.stream_actor`).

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
