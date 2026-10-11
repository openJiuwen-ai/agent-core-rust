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

// —— 2026-10-11（C08 门面收窄）：11 个子模块全部转 `pub(crate)`；根只保 6 项
//    （`Router` / `Selector` / `DrawableBranchRouter` / `ComponentAbility` /
//    `EdgeSource` / `MAX_RECURSIVE_LIMIT`——恰是 capi / jni 实测消费的那几项）。
//    其余原根平铺条目转 `pub(crate) use`：crate 内路径（`crate::graph::Graph` 等）
//    全部不变，crate 外不再可达。依据 Q11：graph 的 Python 消费面 100% 是同包兄弟，
//    Rust 侧深路径零对外需求。 ——
/// Java-parity 迁移用例（原 `src/tests/rust/tests/migrate/graph/`）。
///
/// 2026-10-11（C08 门面收窄）：11 个子模块转 `pub(crate)`，其中 `pregel` 的
/// `Interrupt` / `GraphInterrupt` 与常量不再对外可达 ⇒ 外部测试 crate 断链，
/// 按既定口径整目录内迁至此（`#[cfg(test)] mod`）。用例逐字保留，仅导入前缀
/// `openjiuwen_core::…` → `crate::…`。
#[cfg(test)]
mod migrate_tests;

pub(crate) mod base;
pub(crate) mod error;
pub(crate) mod executable;
pub(crate) mod graph;
pub(crate) mod hooks;
pub(crate) mod io;
pub(crate) mod pregel;
pub(crate) mod store;
pub(crate) mod stream_actor;
pub(crate) mod stream_topology;
pub(crate) mod vertex;

// —— 对外 6 项 ——
pub use executable::Router;
pub use graph::EdgeSource;
pub use io::ComponentAbility;
pub use pregel::constants::MAX_RECURSIVE_LIMIT;
pub use pregel::router::{DrawableBranchRouter, Selector};

// —— 以下转 `pub(crate) use`（crate 内旧路径不变） ——
pub(crate) use base::Graph;
pub(crate) use error::{GraphError, GraphInterrupt, Interrupt};
// Component contract surface (C14): `Executable` + friends — the vertex/graph
// layers and the migrate crate consume them from here.
pub(crate) use executable::{
    AsyncAtomicNode, AtomicNode, Executable, ExecutableGraph, GraphStream, InputValue,
};
// Execution-surface types (C15; design D1 — placed in graph so the arch gate
// holds; the workflow layer re-exports from here in phase 6).
pub(crate) use io::{CompIOConfig, ExceptionConfig, NodeSpec};
// `GraphState` flattened for the engine's own store surface (C13). The sync
// seam's `GraphStore` / `InMemoryStore` and the retired `GraphStoreState`
// newtype live in `store::checkpoint` as of 2026-10-08 — `graph` no longer
// re-exports them (§3 注记's older "`store → graph` is legal" carve-out is
// retired with them).
pub(crate) use store::GraphState;
pub(crate) use stream_actor::{ActorManager, StreamActorManager};
pub(crate) use stream_topology::StreamTopology;
pub(crate) use vertex::Vertex;
// The user-facing assembler (C20, `graph.py` part 1) + its runnable wrapper
// (C22, `graph.py` part 3 — compile/CompiledGraph).
pub(crate) use graph::{CompiledGraph, PregelGraph};

// ---- PregelConstants (Python `core.graph.pregel.constants`) ----
//
// `MAX_RECURSIVE_LIMIT` 已在上方对外清单（`openjiuwen-capi` 直接读
// `graph::MAX_RECURSIVE_LIMIT`）；其余常量转 crate 内，新代码优先用
// `graph::pregel::constants::*`。`MAX_RECURSIVE_LIMIT` is `usize` here (Python's
// limit is used as a step counter); the capi `as usize` cast remains valid.

pub(crate) use pregel::constants::{
    END, NS, NS_REPLACE_CHAR, NS_SEPARATOR, PARENT_NS, RECURSION_LIMIT, SESSION_ID, START,
    TASK_STATUS_ERROR, TASK_STATUS_INTERRUPT,
};
