//! Loop callbacks — Rust port of
//! `openjiuwen/core/workflow/components/flow/loop/callback/` (v0.1.19).
//!
//! The three Python modules, 1:1:
//!
//! - [`loop_callback`] — `loop_callback.py`: [`LoopCallback`] (the four-stage
//!   hook contract) and [`LoopStage`] (the four `*_LOOP` / `*_ROUND` string
//!   constants).
//! - [`output`] — `output.py`: [`OutputCallback`], the round accumulator that
//!   reshapes the loop's per-round results through the declared
//!   `output_schema`.
//! - [`intermediate_loop_var`] — `intermediate_loop_var.py`:
//!   [`IntermediateLoopVarCallback`], which seeds the loop's intermediate
//!   variables at the first cycle.
//!
//! `LoopGroup`'s `_drawable`/`LoopComponent` wiring that drives these lives in
//! `loop_comp.rs` (`AdvancedLoopComponent._condition_invoke`,
//! `loop_comp.py:421-429`).

pub mod intermediate_loop_var;
pub mod loop_callback;
pub mod output;

pub use intermediate_loop_var::IntermediateLoopVarCallback;
pub use loop_callback::{LoopCallback, LoopStage};
pub use output::OutputCallback;
