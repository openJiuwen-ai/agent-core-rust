//! Workflow component library — Rust port of
//! `openjiuwen/core/workflow/components/` (v0.1.19).
//!
//! # Layout
//!
//! - [`base`] (C26) — `components/base.py`: `ComponentConfig` /
//!   `ComponentState` / `WorkflowComponentMetadata` (+ the `ComponentAbility`
//!   re-export from [`crate::graph::io`]).
//! - [`callback_comp`] (C38.2a) — **Rust-only** (no upstream file): the
//!   [`CallbackComponent`] / [`WorkflowNodeBody`] seam that lets a host
//!   binding outside this crate register its own node body with the engine.
//! - [`component`] (C26) — `components/component.py`: the contract face —
//!   [`ComponentExecutable`] (4 ability methods + the `on_*` wrapping hooks),
//!   [`ComponentComposable`], [`WorkflowComponent`], and the
//!   [`with_callbacks`] decorator (Python's class-definition-time callback
//!   AOP, re-encoded as an injected [`ComponentHooks`] trait — design §9.5).
//! - [`condition`] (C29) — `components/condition/`: the predicate hierarchy
//!   the branch router and the loop component evaluate
//!   ([`Condition`], [`FuncCondition`], [`AlwaysTrue`], [`ArrayCondition`],
//!   [`NumberCondition`], [`ExpressionCondition`]) plus the `pest` grammar that
//!   replaces Python's `ast` pipeline (design D8).
//! - [`flow`] (C30/C31/C32/C33) — `components/flow/`: the control-flow half
//!   (`Start`, the `Branch` / `BranchRouter` / `BranchComponent` trio, the
//!   `End` terminal node, the `loop` package, and the `SubWorkflowComponent`
//!   holder).
//! - [`llm`] (C34) — `components/llm/`: the LLM-backed components
//!   ([`LLMComponent`], [`IntentDetectionComponent`], [`QuestionerComponent`])
//!   plus the `react` package ([`ReActAgentComp`]).
//! - [`resource`] (C35) — `components/resource/`: the RAG / memory
//!   components, whose upstream `retrieval` and `memory` subsystems arrive as
//!   injected traits (the module's own docs carry the rule).
//! - [`tool`] (C36) — `components/tool/`: the `ToolComponent` node that runs an
//!   injected [`Tool`](crate::tools::tool_card::Tool) and maps its result back
//!   into the node's output dialect (C36.1), plus the `http` package's
//!   `HTTPRequestComponent` (C36.2).
//! - C37-C39 — the remaining concrete components, in upstream dependency order
//!   (see the plan table in the handover doc).
//!
//! # Dependency direction
//!
//! `components` → `graph` (the [`crate::graph::base::Graph`] construction
//! seam and the [`Executable`](crate::graph::executable::Executable) surface).
//! Python's `component.py` imports `runner.callback` directly; the structure
//! rules forbid the `workflow` → `runner` edge, so the callback framework
//! arrives as the [`ComponentHooks`] trait — the runner layer adapts it (see
//! `component`'s module docs).

pub mod base;
pub mod callback_comp;
pub mod component;
pub mod condition;
pub mod flow;
pub mod llm;
pub mod resource;
pub mod tool;

pub use base::{ComponentAbility, ComponentConfig, ComponentState, WorkflowComponentMetadata};
// `components/callback_comp` (C38.2a) — **Rust-only**: the host-callback node
// seam the FFI layers register their own nodes through. No Python counterpart,
// so no upstream/`__init__` export line to mirror; it rides at the
// `components` root (and `workflow` root) like any other component.
pub use callback_comp::{CallbackComponent, WorkflowNodeBody};
pub use component::{
    with_callbacks, workflow_events, ComponentComposable, ComponentExecutable, ComponentHooks,
    ComponentIo, ComponentStreamIo, NoComponentHooks, WorkflowComponent,
};
pub use condition::{
    AlwaysTrue, ArrayCondition, ArrayConditionInSession, CondResult, Condition,
    ExpressionCondition, FuncCondition, NumberCondition, NumberConditionInSession,
    DEFAULT_MAX_LOOP_NUMBER,
};
pub use flow::{
    AdvancedLoopComponent, Branch, BranchComponent, BranchCondition, BranchRouter, BranchTarget,
    EmptyExecutable, End, EndConfig, IntermediateLoopVarCallback, LoopBreakComponent, LoopCallback,
    LoopComponent, LoopController, LoopGroup, LoopInput, LoopInputError, LoopSetVariableComponent,
    LoopStage, LoopType, OutputCallback, PostLoopBody, Start, SubWorkflowComponent,
    SubWorkflowStreamState, SUB_WORKFLOW_COMPONENT,
};
// `components/llm` (C34) — Python `workflow/__init__.py:40` (`llm_comp` is
// C34.2, `intent_detection_comp` C34.3, `questioner_comp` C34.4).
// `AcceptLanguage` rides along at the components root (Rust-only: it is a
// public field type of `IntentDetectionCompConfig`, which Python spells as a
// bare `Literal`).
pub use llm::{
    AcceptLanguage, FieldInfo, IntentDetectionCompConfig, IntentDetectionComponent, LLMCompConfig,
    LLMComponent, QuestionerComponent, QuestionerConfig,
};
// `components/resource` (C35) — Python `workflow/__init__.py:51-53` re-exports
// the knowledge-retrieval trio at the `workflow` package root (and not the
// memory pair, whose modules load only through the `resource` package); the
// trio rides along here so `workflow.rs` can name it in one hop.
pub use resource::knowledge_retrieval_comp::{
    ComponentKBConfig, KnowledgeRetrievalCompConfig, KnowledgeRetrievalComponent,
    KnowledgeRetrievalExecutable, KnowledgeRetrievalInput, KnowledgeRetrievalOutput,
};
pub use resource::retrieval_backend::{
    DistanceMetric, EmbeddingConfig, KnowledgeBaseConfig, KnowledgeBaseHandle,
    KnowledgeBaseIndexType, KnowledgeBaseRequest, KnowledgeRetrievalBackend,
    MultiKBRetrievalResult, RetrievalConfig, StoreType, VectorStoreConfig,
};
// `components/tool` (C36.1) — Python `workflow/__init__.py:55` re-exports the
// pair at the `workflow` package root; the I/O models ride along here so
// `workflow.rs` can name the pair in one hop (the resource-block arrangement).
pub use tool::{
    ToolComponent, ToolComponentConfig, ToolComponentInput, ToolComponentOutput, ToolExecutable,
};
// `components/tool/http` (C36.2) — Python `workflow/__init__.py:56-67` lifts the
// twelve names to the package root; they ride along here for the same one-hop
// reason as the `tool_comp` pair above.
pub use tool::{
    HTTPRequestComponent, HttpAdvancedOptionsConfig, HttpAuthConfig, HttpAuthType,
    HttpComponentConfig, HttpContentType, HttpRateLimitConfig, HttpRequestBodyConfig,
    HttpRequestParamConfig, HttpResponseFormat, HttpResponseHandlingConfig, HttpRetryConfig,
};
