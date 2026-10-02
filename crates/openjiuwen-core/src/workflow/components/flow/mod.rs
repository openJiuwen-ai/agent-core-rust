//! Flow components — Rust port of
//! `openjiuwen/core/workflow/components/flow/` (v0.1.19).
//!
//! The flow package is the control-flow half of the component library: the
//! entry node, the branch/selector pair, the exit node and the sub-workflow
//! holder. C30 lands the first two groups; the rest follow in their own
//! commits.
//!
//! - [`start_comp`] (C30) — `start_comp.py`: [`Start`], the pass-through entry
//!   node.
//! - [`branch_router`] (C30) — `branch_router.py`: [`Branch`] (one conditional
//!   edge, with the three-way condition dispatch) + [`BranchRouter`] (the async
//!   selector the graph consults, and the source of the branch-target set).
//! - [`branch_comp`] (C30) — `branch_comp.py`: [`BranchComponent`], the
//!   workflow-facing wrapper — branch validation, router registration, and the
//!   `register_branch_targets` call the Python `hasattr` probe guarded.
//! - [`end_comp`] (C31) — `end_comp.py`: [`End`] + [`EndConfig`], the terminal
//!   node — template rendering ([`TemplateProcessor`] /
//!   [`TemplateBatchProcessor`]), batch and streaming abilities, and the
//!   [`End::set_mix`] rendezvous.
//! - [`r#loop`] (C32) — `loop/`: the loop package. C32.1 lands the leaf half
//!   ([`LoopType`] / [`LoopInput`], [`EmptyExecutable`], [`PostLoopBody`], the
//!   [`LoopBreakComponent`] break channel, [`LoopSetVariableComponent`]) plus
//!   the [`callback`](r#loop::callback) trio; C32.2 lands [`LoopGroup`] /
//!   [`LoopComponent`] / [`AdvancedLoopComponent`]. (The module keeps Python's
//!   directory name verbatim, hence the raw identifier.)
//! - [`workflow_comp`] (C33) — `workflow_comp.py`: [`SubWorkflowComponent`] +
//!   [`SubWorkflowStreamState`] — a workflow that runs as one node of another.
//!
//! The sub-package split is 1:1 with the Python files (same names) so the
//! alignment table in `docs/align/graph_workflow_pairs.tsv` maps row for row.

pub mod branch_comp;
pub mod branch_router;
pub mod end_comp;
pub mod r#loop;
pub mod start_comp;
pub mod workflow_comp;

pub use branch_comp::BranchComponent;
pub use branch_router::{Branch, BranchCondition, BranchRouter, BranchTarget};
pub use end_comp::{End, EndConfig};
pub use r#loop::{
    AdvancedLoopComponent, EmptyExecutable, IntermediateLoopVarCallback, LoopBreakComponent,
    LoopCallback, LoopComponent, LoopController, LoopGroup, LoopInput, LoopInputError,
    LoopSetVariableComponent, LoopStage, LoopType, OutputCallback, PostLoopBody,
};
pub use start_comp::Start;
pub use workflow_comp::{SubWorkflowComponent, SubWorkflowStreamState, SUB_WORKFLOW_COMPONENT};
