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
//! - C32-C33 — `loop/**` (`LoopComponent`), `workflow_comp.py`
//!   (`SubWorkflowComponent`).
//!
//! The sub-package split is 1:1 with the Python files (same names) so the
//! alignment table in `docs/align/graph_workflow_pairs.tsv` maps row for row.

pub mod branch_comp;
pub mod branch_router;
pub mod end_comp;
pub mod start_comp;

pub use branch_comp::BranchComponent;
pub use branch_router::{Branch, BranchCondition, BranchRouter, BranchTarget};
pub use end_comp::{End, EndConfig};
pub use start_comp::Start;
