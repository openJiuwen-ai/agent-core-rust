//! Loop components — Rust port of
//! `openjiuwen/core/workflow/components/flow/loop/` (v0.1.19).
//!
//! The package is two Python modules plus a callback sub-package:
//!
//! - [`loop_comp`] — `loop_comp.py`: the ten types the loop package defines.
//!   C32.1 landed the leaf half ([`LoopType`] / [`LoopInput`] /
//!   [`EmptyExecutable`] / [`PostLoopBody`] / [`LoopController`] /
//!   [`LoopBreakComponent`] / [`LoopSetVariableComponent`]); C32.2 adds the
//!   orchestration half ([`LoopGroup`] / [`LoopComponent`] /
//!   [`AdvancedLoopComponent`] + the five module constants).
//! - [`callback`] — `loop/callback/`: the three `LoopCallback`
//!   implementations the advanced loop component drives per stage.
//!
//! `LoopGroup` is the only node in the whole port with
//! `loop_start_nodes`/`loop_end_nodes` (`loop_comp.py:113-118`), which is why
//! `BaseWorkflow::auto_complete_abilities` needs the `LoopNodes` seam
//! (`loop_comp.py:150`).
//!
//! The sub-package split is 1:1 with the Python files (same names) so the
//! alignment table in `docs/align/graph_workflow_pairs.tsv` maps row for row.

pub mod callback;
pub mod loop_comp;

pub use callback::{IntermediateLoopVarCallback, LoopCallback, LoopStage, OutputCallback};
pub use loop_comp::{
    AdvancedLoopComponent, EmptyExecutable, LoopBreakComponent, LoopComponent, LoopController,
    LoopGroup, LoopInput, LoopInputError, LoopSetVariableComponent, LoopType, PostLoopBody,
    BODY_NODE_ID, BROKEN, CONDITION_NODE_ID, FINISHED_STREAM_NODES, FIRST_IN_LOOP,
    POST_BODY_NODE_ID,
};
