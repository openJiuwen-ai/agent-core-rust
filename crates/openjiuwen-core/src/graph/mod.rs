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
//! - [`base`] — the `Graph` construction contract (`Graph` ABC, `base.py:39`;
//!   C26 — pulled forward from the graph-root phase for
//!   `workflow::components::ComponentComposable::add_component`).
//! - [`executable`] — component contract (`Executable` + `ExecutableGraph` +
//!   atomic nodes, `executable.py`/`base.py`/`atomic_node.py`).
//! - [`graph`] — the user-facing graph assembler (`PregelGraph`, `graph.py`).
//! - [`io`] — execution-surface config types (`ComponentAbility`/`NodeSpec`;
//!   Python keeps them under `workflow/`, the arch gate moves them here).
//! - [`pregel`] — BSP execution engine (`pregel/`).
//! - [`store`] — graph state persistence (`store/`).
//! - [`stream_actor`] — inter-node streaming (`stream_actor/`).
//! - [`stream_topology`] — the workflow spec's streaming surface as a trait
//!   (keeps the arch gate: the manager reads the spec without referencing
//!   `crate::workflow`).
//! - [`vertex`] — per-node execution wrapper (`vertex.py`).
//!
//! # Dependency rule
//!
//! `graph` MUST NOT depend on `crate::workflow` (enforced by
//! `tests/arch_graph_independence.rs`). The shared execution-surface types
//! (`ComponentAbility` / `CompIOConfig`) live here in [`io`], not in `workflow`.

pub mod base;
pub mod error;
pub mod executable;
pub mod graph;
pub mod hooks;
pub mod io;
pub mod pregel;
pub mod store;
pub mod stream_actor;
pub mod stream_topology;
pub mod vertex;

pub use base::Graph;
pub use error::{GraphError, GraphInterrupt, Interrupt};
// Component contract surface (C14): `Executable` + friends are re-exported at
// the `graph::` root — the vertex/graph layers and the migrate crate consume
// them from there.
pub use executable::{
    AsyncAtomicNode, AtomicNode, Executable, ExecutableGraph, GraphStream, InputValue, Router,
};
// Execution-surface types (C15; design D1 — placed in graph so the arch gate
// holds; the workflow layer re-exports from here in phase 6).
pub use io::{CompIOConfig, ComponentAbility, ExceptionConfig, NodeSpec};
// `GraphState` flattened for the engine's own store surface (C13). The sync
// seam's `GraphStore` / `InMemoryStore` and the retired `GraphStoreState`
// newtype live in `store::checkpoint` as of 2026-10-08 — `graph` no longer
// re-exports them (§3 注记's older "`store → graph` is legal" carve-out is
// retired with them).
pub use store::GraphState;
pub use stream_actor::{ActorManager, StreamActorManager};
pub use stream_topology::StreamTopology;
pub use vertex::Vertex;
// The user-facing assembler (C20, `graph.py` part 1) + its runnable wrapper
// (C22, `graph.py` part 3 — compile/CompiledGraph).
pub use graph::{CompiledGraph, EdgeSource, PregelGraph};

// ---- PregelConstants (Python `core.graph.pregel.constants`) ----
//
// Re-exported at the `graph::` root for backward compatibility: `openjiuwen-capi`
// reads `graph::MAX_RECURSIVE_LIMIT` directly. New code should prefer
// `graph::pregel::constants::*`. `MAX_RECURSIVE_LIMIT` is `usize` here (Python's
// limit is used as a step counter); the capi `as usize` cast remains valid.

pub use pregel::constants::{
    END, MAX_RECURSIVE_LIMIT, NS, NS_REPLACE_CHAR, NS_SEPARATOR, PARENT_NS, RECURSION_LIMIT,
    SESSION_ID, START, TASK_STATUS_ERROR, TASK_STATUS_INTERRUPT,
};
