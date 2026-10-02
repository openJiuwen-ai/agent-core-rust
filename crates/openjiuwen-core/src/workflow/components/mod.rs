//! Workflow component library — Rust port of
//! `openjiuwen/core/workflow/components/` (v0.1.19).
//!
//! # Layout
//!
//! - [`base`] (C26) — `components/base.py`: `ComponentConfig` /
//!   `ComponentState` / `WorkflowComponentMetadata` (+ the `ComponentAbility`
//!   re-export from [`crate::graph::io`]).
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
//! - C34-C36 — the remaining concrete components (`llm` / `intent_detection` /
//!   `resource` / `tool` …), in upstream dependency order (see the plan table
//!   in the handover doc).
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
pub mod component;
pub mod condition;
pub mod flow;
pub mod llm;

pub use base::{ComponentAbility, ComponentConfig, ComponentState, WorkflowComponentMetadata};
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
