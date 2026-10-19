//! Loop callback contract — Rust port of
//! `openjiuwen/core/workflow/components/flow/loop/callback/loop_callback.py`
//! (v0.1.19, 50 lines).
//!
//! A [`LoopCallback`] is the loop's per-stage hook surface: the advanced loop
//! component calls it at four points of every turn (`loop_comp.py:421-429`)
//! and the callback writes whatever it wants into the node's state through
//! [`LoopCallback::call`].
//!
//! # Mapping
//!
//! | Python (`loop_callback.py`) | Rust |
//! |---|---|
//! | `FIRST_LOOP` / `START_ROUND` / `END_ROUND` / `OUT_LOOP` (10-13) | [`LoopStage`] |
//! | `LoopCallback` (16) | [`LoopCallback`] |
//! | `__call__` → `atomic_invoke` (17-18) | [`LoopCallback::call`] |
//! | `_atomic_invoke`'s stage dispatch (20-34) | the `match` in [`LoopCallback::call`] |
//! | the 4 `@abstractmethod` hooks (36-50) | the 4 provided trait methods |
//! | `AtomicNode.atomic_invoke`'s `commit_cmp` (atomic_node.py:30) | the trailing `commit_cmp` in [`LoopCallback::call`] |
//!
//! # Divergences from Python
//!
//! - **The hooks return `Result`, Python returns a bare value.** The four
//!   hooks reach the state directly (Python `session.state().update(...)` /
//!   `.commit()`, output.py:19/22/63, intermediate_loop_var.py:21-24), and
//!   Rust's state writes are fallible (`update` returns `Result`). Python's
//!   a write that fails surfaces as a raised exception at the same point, so
//!   the `Result` is the same control flow — only typed.
//! - **`end_round`'s `loop_times` is `i64`, Python's is `int | None`.** The
//!   only caller passes `index + 1` (`loop_comp.py:425`); a direct caller
//!   passing `None` would hit `len(results) >= None` in `OutputCallback`
//!   (`output.py:60`) — a `TypeError` upstream, unrepresentable here.
//! - **The stage dispatch is total.** Python's chain ends in `else:
//!   out_loop(...)` (`loop_callback.py:30-31`), so an unknown stage string
//!   routes to `out_loop`; [`LoopStage`] has exactly the four variants.
//! - **`_validate_session_and_state`'s isinstance halves disappear**
//!   (atomic_node.py:13-22): the session is a non-null `Arc<dyn BaseSession>`
//!   by type, and "is a `CommitState`" has no Rust counterpart — the
//!   commit-shaped writes are the `State` trait's default no-ops for states
//!   that are not workflow states (see `session/state_traits.rs`), the same
//!   "not this kind of state → skip" choice the graph's own
//!   `validate_session` made (`graph/executable.rs:288`).

use std::sync::Arc;

use serde_json::Value;

use crate::common::exception::BaseError;
use crate::session::internal::BaseSession;
use crate::session::state_traits::State;

/// The four loop stages (Python `FIRST_LOOP` / `START_ROUND` / `END_ROUND` /
/// `OUT_LOOP`, `loop_callback.py:10-13`) — the values the advanced loop
/// component passes to [`LoopCallback::call`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoopStage {
    /// `FIRST_LOOP` — the first cycle only (`finish_index < 0`).
    FirstLoop,
    /// `START_ROUND` — emitted for every cycle whose condition held.
    StartRound,
    /// `END_ROUND` — emitted for every cycle that closed a round, with
    /// `loop_times = index + 1`.
    EndRound,
    /// `OUT_LOOP` — emitted for every cycle whose condition failed (the loop
    /// is about to leave).
    OutLoop,
}

impl LoopStage {
    /// The Python string constant (what `_atomic_invoke` compares against).
    pub fn as_str(&self) -> &'static str {
        match self {
            LoopStage::FirstLoop => "first_in_loop",
            LoopStage::StartRound => "start_round",
            LoopStage::EndRound => "end_round",
            LoopStage::OutLoop => "out_loop",
        }
    }
}

/// Python `LoopCallback` (`loop_callback.py:16`) — [`AtomicNode`]-derived
/// upstream (`class LoopCallback(AtomicNode)`), so its `__call__` validates
/// the session, runs the stage hook and commits the component state.
///
/// Rust expresses the `AtomicNode` half as the provided [`call`](Self::call):
/// the graph's [`AtomicNode`](crate::graph::executable::AtomicNode) trait is
/// keyed on a `kwargs` payload and a `Value` result, neither of which fits a
/// hook that takes a stage + an optional round count — the same two side
/// effects are inlined here instead (the precedent is
/// `condition.rs:120-131`, where `Condition::call` inlines the same pair).
pub trait LoopCallback: Send + Sync {
    /// Python `first_in_loop` (`loop_callback.py:37`) — the first cycle
    /// (`finish_index < 0`). `Some` = write to the node's outputs.
    fn first_in_loop(&self, _session: &Arc<dyn BaseSession>) -> Result<Option<Value>, BaseError> {
        Ok(None)
    }

    /// Python `out_loop` (`loop_callback.py:41`) — the exit cycle, called for
    /// every callback once the condition has failed.
    fn out_loop(&self, _session: &Arc<dyn BaseSession>) -> Result<Option<Value>, BaseError> {
        Ok(None)
    }

    /// Python `start_round` (`loop_callback.py:45`) — every cycle the loop
    /// continues.
    fn start_round(&self, _session: &Arc<dyn BaseSession>) -> Result<Option<Value>, BaseError> {
        Ok(None)
    }

    /// Python `end_round(session, loop_times)` (`loop_callback.py:49`) —
    /// every cycle that closed a round; `loop_times` is `index + 1`.
    fn end_round(
        &self,
        _session: &Arc<dyn BaseSession>,
        _loop_times: i64,
    ) -> Result<Option<Value>, BaseError> {
        Ok(None)
    }

    /// Python `__call__` → `AtomicNode.atomic_invoke`
    /// (`loop_callback.py:17-34` + `atomic_node.py:26-31`): dispatch on the
    /// stage, write the hook's non-`None` output into the node's outputs, then
    /// commit the component state.
    fn call(
        &self,
        stage: LoopStage,
        session: Arc<dyn BaseSession>,
        loop_times: Option<i64>,
    ) -> Result<(), BaseError> {
        let output = match stage {
            LoopStage::FirstLoop => self.first_in_loop(&session)?,
            LoopStage::StartRound => self.start_round(&session)?,
            LoopStage::EndRound => self.end_round(&session, loop_times.unwrap_or(0))?,
            LoopStage::OutLoop => self.out_loop(&session)?,
        };
        // Python `if output is not None: session.state().set_outputs(output)`
        // (loop_callback.py:32-33).
        if let Some(output) = output {
            session.state().set_outputs(output);
        }
        // Python `session.state().commit_cmp()` (atomic_node.py:30).
        session.state().commit_cmp();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use serde_json::json;

    use super::*;
    use crate::common::exception::build_error;
    use crate::workflow::components::condition::testing::{mock_session, RecordingState};

    /// Records the stage it was called at and returns a scripted output, so
    /// the dispatch + the `set_outputs`/`commit_cmp` pair are both
    /// observable.
    struct RecordingCallback {
        calls: Mutex<Vec<(LoopStage, Option<i64>)>>,
        output: Option<Value>,
    }

    impl RecordingCallback {
        fn new(output: Option<Value>) -> Self {
            Self {
                calls: Mutex::new(Vec::new()),
                output,
            }
        }

        fn record(&self, stage: LoopStage, loop_times: Option<i64>) -> Option<Value> {
            self.calls.lock().expect("calls lock").push((stage, loop_times));
            self.output.clone()
        }

        fn calls(&self) -> Vec<(LoopStage, Option<i64>)> {
            self.calls.lock().expect("calls lock").clone()
        }
    }

    impl LoopCallback for RecordingCallback {
        fn first_in_loop(&self, _s: &Arc<dyn BaseSession>) -> Result<Option<Value>, BaseError> {
            Ok(self.record(LoopStage::FirstLoop, None))
        }
        fn out_loop(&self, _s: &Arc<dyn BaseSession>) -> Result<Option<Value>, BaseError> {
            Ok(self.record(LoopStage::OutLoop, None))
        }
        fn start_round(&self, _s: &Arc<dyn BaseSession>) -> Result<Option<Value>, BaseError> {
            Ok(self.record(LoopStage::StartRound, None))
        }
        fn end_round(
            &self,
            _s: &Arc<dyn BaseSession>,
            loop_times: i64,
        ) -> Result<Option<Value>, BaseError> {
            Ok(self.record(LoopStage::EndRound, Some(loop_times)))
        }
    }

    fn assert_stage(stage: LoopStage) {
        // `loop_callback.py:24-31`: each stage routes to its own hook, and the
        // hook's non-None output lands in the state's outputs before the
        // component-state commit (`atomic_node.py:30`).
        let (session, state) = mock_session();
        let callback = RecordingCallback::new(Some(json!({"stage": stage.as_str()})));
        callback
            .call(stage, session, Some(7))
            .expect("callback call");
        // Only `end_round` reads `loop_times` (`loop_comp.py:425`); the other
        // three are called without it (`loop_comp.py:423/427/429`).
        let expected_times = if stage == LoopStage::EndRound {
            Some(7)
        } else {
            None
        };
        assert_eq!(callback.calls(), vec![(stage, expected_times)]);
        assert_eq!(
            state.set_outputs_calls(),
            vec![json!({"stage": stage.as_str()})]
        );
        assert_eq!(state.commit_cmp_calls(), 1);
    }

    #[test]
    fn dispatch_routes_each_stage_to_its_hook() {
        for stage in [
            LoopStage::FirstLoop,
            LoopStage::StartRound,
            LoopStage::EndRound,
            LoopStage::OutLoop,
        ] {
            assert_stage(stage);
        }
    }

    #[test]
    fn none_output_skips_set_outputs_but_still_commits() {
        // `loop_callback.py:32` — `if output is not None`; `commit_cmp` is
        // unconditional (`atomic_node.py:30`).
        let (session, state) = mock_session();
        let callback = RecordingCallback::new(None);
        callback
            .call(LoopStage::StartRound, session, None)
            .expect("callback call");
        assert_eq!(callback.calls(), vec![(LoopStage::StartRound, None)]);
        assert!(state.set_outputs_calls().is_empty());
        assert_eq!(state.commit_cmp_calls(), 1);
    }

    #[test]
    fn end_round_receives_loop_times_and_others_default_to_zero() {
        // `loop_comp.py:423-429`: FIRST_LOOP/START_ROUND/OUT_LOOP are called
        // with `loop_times=None`; END_ROUND gets `index + 1`. The `None` only
        // reaches the hooks that ignore it.
        let (session, _state) = mock_session();
        let callback = RecordingCallback::new(None);
        callback
            .call(LoopStage::EndRound, session.clone(), Some(4))
            .expect("end round");
        callback
            .call(LoopStage::OutLoop, session, None)
            .expect("out loop");
        assert_eq!(
            callback.calls(),
            vec![(LoopStage::EndRound, Some(4)), (LoopStage::OutLoop, None)]
        );
    }

    #[test]
    fn stage_strings_match_python_constants() {
        assert_eq!(LoopStage::FirstLoop.as_str(), "first_in_loop");
        assert_eq!(LoopStage::StartRound.as_str(), "start_round");
        assert_eq!(LoopStage::EndRound.as_str(), "end_round");
        assert_eq!(LoopStage::OutLoop.as_str(), "out_loop");
    }

    /// A callback whose hook fails must short-circuit before the state write —
    /// Python raises out of `_atomic_invoke` and never reaches the `set_outputs`
    /// line (`loop_callback.py:25-31`).
    #[test]
    fn failing_hook_propagates_without_writing_state() {
        struct Failing;

        impl LoopCallback for Failing {
            fn out_loop(&self, _s: &Arc<dyn BaseSession>) -> Result<Option<Value>, BaseError> {
                Err(build_error(
                    crate::common::exception::StatusCode::ComponentLoopConditionExecutionError,
                    "",
                ))
            }
        }

        let (session, state): (Arc<dyn BaseSession>, Arc<RecordingState>) = mock_session();
        let err = Failing
            .call(LoopStage::OutLoop, session, None)
            .expect_err("hook error");
        assert_eq!(
            err.status(),
            crate::common::exception::StatusCode::ComponentLoopConditionExecutionError
        );
        assert!(state.set_outputs_calls().is_empty());
        assert_eq!(state.commit_cmp_calls(), 0);
    }
}
