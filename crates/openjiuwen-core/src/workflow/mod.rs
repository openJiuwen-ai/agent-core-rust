//! Workflow layer — Rust native port of `openjiuwen.core.workflow`.
//!
//! # Origin
//!
//! Initially this module held only the *POJO / marker surface* the session/runner
//! layer referenced, while the engine stayed on the Java side. That was recorded
//! in `core-rust-sink` as R-2/R-3, but the scope of that requirement was narrower
//! than it reads: it covered the **JNI-side Java tree's two POJO classes**
//! (`WorkflowCard` 201 lines + `WorkflowChunk` 15 lines), not the engine.
//! See `openspec/changes/archive/2026-09-07-core-rust-sink/specs/core-rust-sink/spec.md`.
//!
//! This module is now being grown into the full workflow layer (see
//! `openspec/changes/<date>-graph-workflow-rust-native/`). The upstream source of
//! truth is the **Python** implementation (`openjiuwen/core/workflow`, v0.1.19);
//! the Java port (`com.openjiuwen.core.workflow`, v0.1.12) is a *lossy* downstream
//! copy — it dropped `max_retries`/`timeout` from `NodeSpec`, the
//! `stream_source_groups` field, and multi-interrupt — so Java is used for
//! cross-checking only.
//!
//! # Layout (phase 6)
//!
//! - [`base`] — `workflow/base.py` (C23): `WorkflowCard`, chunk/state
//!   vocabulary, `WorkflowOutput`, `generate_workflow_key`.
//! - [`config`] — `workflow/workflow_config.py` (C23): typed `WorkflowSpec`
//!   (replaces the Java-opaque `Value`-map skeleton) + `WorkflowConfig`; the
//!   node-execution types (`CompIOConfig`/`ExceptionConfig`/`NodeSpec`)
//!   re-export from [`crate::graph::io`].
//! - [`engine`] (C24/C25) — `_workflow.py`'s topology/ability machinery.
//! - `workflow.rs` — `workflow.py`'s `Workflow` facade (C27/C28).
//! - [`components`] (C26, C29-C36) — the component library: the
//!   `ComponentExecutable`/`ComponentComposable`/`WorkflowComponent` contract
//!   + `with_callbacks` hooks seam now; the concrete components from C29.
//!   C38.2a adds the **Rust-only** [`CallbackComponent`] / [`WorkflowNodeBody`]
//!   pair — the seam the FFI layers (whose node bodies stay on the host side)
//!   register their own nodes through, since no crate outside this one can
//!   implement the component traits.
//! - [`visualization`] (C37) — the `Drawable` shadow graph. Re-homed from
//!   Python's `graph/visualization/` (it imports `core.workflow`); nothing is
//!   re-exported at the package root, exactly as upstream's empty
//!   `visualization/__init__.py`.
//!
//! # Dependency rule
//!
//! `workflow` sits on top of `graph` (one-way, `L4 → L3`). The former
//! reverse-shaped edge — the `WorkflowChunk: StreamSchema` bound, which made
//! `session` name this module — is gone as of 2026-10-08: the trait is now
//! **defined in [`crate::session::stream`]** and merely re-exported from
//! [`base`], so the upstream `core.workflow.WorkflowChunk extends
//! core.session.stream.StreamSchema` relationship survives (and is in fact
//! expressed as a plain `workflow → session` down-edge). Executing-surface types
//! (`ComponentAbility` / `CompIOConfig`) live in [`crate::graph::io`], not here.

// —— 2026-10-11（C04 门面收窄）：六个子模块转 `pub(crate)`，对外只走下方根平铺清单；
//    crate 内深路径（`crate::workflow::components::…` 等，组件互引大量使用）不变 ——
pub(crate) mod base;
pub(crate) mod components;
pub(crate) mod config;
pub(crate) mod engine;
pub(crate) mod visualization;
pub(crate) mod workflow;

// 测试专用子模块（不参与发布构建）：
// - `test_fixtures`：`mock_nodes.py` 组件夹具与会话载体的**共享**落点——凡是
//   被两个以上用例族共用的都放这里（`workflow.rs` 已不再需要夹具，但本文件
//   保持为共享落点，避免下次搬迁又要把夹具拆两半）。
// - `parity_tests`：`test_workflow.py` / `test_workflow_with_interrupt.py` 等
//   **逐用例 1:1 对位**的 e2e（规则见该文件模块文档与方案 §6.1）。
//   facade 自身的单元测试仍留在 `workflow.rs`。
#[cfg(test)]
pub(crate) mod parity_tests;
#[cfg(test)]
pub(crate) mod test_fixtures;

pub use base::{
    generate_workflow_key, WorkflowCard, WorkflowChunkType, WorkflowExecutionState, WorkflowOutput,
    WORKFLOW_DRAWABLE,
};
pub use components::{
    with_callbacks, CallbackComponent, ComponentAbility, ComponentComposable, ComponentConfig,
    ComponentExecutable, ComponentHooks, ComponentState, NoComponentHooks, WorkflowComponent,
    WorkflowComponentMetadata, WorkflowNodeBody,
};
// Python `workflow/__init__.py` exports exactly these six conditions — the two
// `…InSession` classes are reached through their module, as upstream.
pub use components::{
    AlwaysTrue, ArrayCondition, Condition, ExpressionCondition, FuncCondition, NumberCondition,
};
// `components/flow` (C30/C31) — Python `workflow/__init__.py:35-37,70,115-116`
// exports the flow classes (`Start`, the branch trio, and `End`/`EndConfig`) at
// the package root.
pub use components::{
    Branch, BranchComponent, BranchCondition, BranchRouter, BranchTarget, End, EndConfig, Start,
};
// `components/llm` (C34) — Python `workflow/__init__.py:40,103-105` exports the
// LLM pair at the package root (`_LLM_RELATED_COMPONENTS`); C34.3 adds the
// intent pair, C34.4 the questioner trio (Python
// `workflow/__init__.py:41-44` imports `QuestionerComponent` /
// `QuestionerConfig` / `FieldInfo` — `FieldInfo` at `:108-110`).
pub use components::{
    FieldInfo, IntentDetectionCompConfig, IntentDetectionComponent, LLMCompConfig, LLMComponent,
    QuestionerComponent, QuestionerConfig,
};
// `components/resource` (C35) — Python `workflow/__init__.py:51-53` exports the
// knowledge-retrieval trio at the package root. The memory pair
// (`memory_write_comp` / `memory_retrieval_comp`) is *not* re-exported upstream
// (it is reached through the `resource` package's own modules) and so is not
// re-exported here — import the modules for those.
pub use components::{
    ComponentKBConfig, KnowledgeRetrievalCompConfig, KnowledgeRetrievalComponent,
};
// `components/tool` (C36) — Python `workflow/__init__.py:55` exports the pair
// at the package root and `:56-67` the twelve `tool/http` names. `HTTPRequestComponent`
// (C36.2) rides along; the Rust-only names of that package (`HttpHeaders`, the
// four `Literal` enums, the typed request/response structs) are reached through
// `components::tool::http` — upstream has no root-level name for them.
pub use components::{
    HTTPRequestComponent, HttpAdvancedOptionsConfig, HttpAuthConfig, HttpAuthType,
    HttpComponentConfig, HttpContentType, HttpRateLimitConfig, HttpRequestBodyConfig,
    HttpRequestParamConfig, HttpResponseFormat, HttpResponseHandlingConfig, HttpRetryConfig,
};
pub use components::{ToolComponent, ToolComponentConfig};
pub use config::{CompIOConfig, ExceptionConfig, NodeSpec, WorkflowConfig, WorkflowSpec};
pub use engine::{
    auto_complete_abilities, build_edge_topology, complete_stream_source_groups,
    validate_comp_ability, validate_comp_id, validate_edge, validate_edge_nodes, validate_schemas,
    AddWorkflowCompArgs, BarrierGroupResolver, BaseWorkflow, ConnectionType, EdgeTopology,
    IdentityResolver, LoopNodes, NoLoopNodes,
};
pub use workflow::Workflow;

/// Marker for the workflow-chunk union (Python
/// `WorkflowChunk = Union[OutputSchema, CustomSchema, TraceSchema]`).
/// `OutputSchema` / `TraceSchema` / `CustomSchema` (in `session::stream`) impl it.
/// Defined in [`crate::session::stream`] since 2026-10-08 (previously declared
/// in [`base`]); this path is unchanged.
pub use base::WorkflowChunk;

// —— 2026-10-11（C04 门面收窄）：`visualization` 降 `pub(crate)`；jni 唯一消费的
//    `ExpandSubgraph` 补到根（上游 `visualization/__init__.py` 为空包根，此处是本仓
//    为 jni 的 `WorkflowExecutionState` / `WORKFLOW_DRAWABLE` 相邻用法开的例外）——
pub use visualization::mermaid::ExpandSubgraph;
