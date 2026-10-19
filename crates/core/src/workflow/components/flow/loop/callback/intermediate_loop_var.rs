//! Intermediate-loop-variable callback — Rust port of
//! `openjiuwen/core/workflow/components/flow/loop/callback/intermediate_loop_var.py`
//! (v0.1.19, 34 lines).
//!
//! [`IntermediateLoopVarCallback`] seeds the loop's *intermediate variables* —
//! the values the loop body writes and later rounds read back — into the node
//! state at the first cycle, and publishes them as the node's outputs so
//! `${loop.<var>}` resolves inside the body.
//!
//! # Mapping
//!
//! | Python (`intermediate_loop_var.py`) | Rust |
//! |---|---|
//! | `__init__` (11-14) | [`IntermediateLoopVarCallback::new`] / [`IntermediateLoopVarCallback::with_root`] |
//! | `first_in_loop` (16-25) | [`IntermediateLoopVarCallback::first_in_loop`] |
//! | `out_loop` / `start_round` / `end_round` (27-34) | the trait defaults (`Ok(None)`) |
//!
//! # Divergences from Python
//!
//! - **The truthiness gate is an object-non-empty test.** Python's
//!   `if local_vars:` (`intermediate_loop_var.py:20`) is generic truthiness
//!   before `state().update(local_vars)`, which needs a mapping; `get_inputs`
//!   returns a dict or `None` for every reachable schema, so "non-empty
//!   object" is the whole reachable domain. A truthy non-mapping (a bare list
//!   or a non-zero number survived from a malformed `get_inputs`) would
//!   `TypeError` upstream and is skipped here.
//! - **The state commit is unconditional** (line 22) — inside the same
//!   `if local_vars:` guard, which the port keeps verbatim.

use std::sync::Arc;

use serde_json::{Map, Value};

use crate::common::exception::BaseError;
use crate::session::internal::BaseSession;
use crate::session::state_traits::State;

use super::loop_callback::LoopCallback;

/// Python `IntermediateLoopVarCallback` (`intermediate_loop_var.py:10`).
pub struct IntermediateLoopVarCallback {
    /// Python `intermediate_loop_var` — the `{name: "${ref}"}` schema resolved
    /// through `state().get_inputs` at the first cycle.
    intermediate_loop_var: Value,
    /// Python `intermediate_loop_var_root` — when non-empty, the resolved
    /// variables are nested under this key for the outputs (line 24).
    intermediate_loop_var_root: String,
}

impl IntermediateLoopVarCallback {
    /// `IntermediateLoopVarCallback(intermediate_loop_var)` (`intermediate_loop_var.py:11-14`,
    /// `root=""`).
    pub fn new(intermediate_loop_var: Value) -> Self {
        Self {
            intermediate_loop_var,
            intermediate_loop_var_root: String::new(),
        }
    }

    /// `IntermediateLoopVarCallback(intermediate_loop_var, intermediate_loop_var_root)`
    /// — Python's default is the empty string, i.e. no nesting.
    pub fn with_root(mut self, root: &str) -> Self {
        self.intermediate_loop_var_root = root.to_string();
        self
    }

    /// The declared variable schema (Python `intermediate_loop_var`).
    pub fn intermediate_loop_var(&self) -> &Value {
        &self.intermediate_loop_var
    }

    /// The output-nesting root (Python `intermediate_loop_var_root`).
    pub fn intermediate_loop_var_root(&self) -> &str {
        &self.intermediate_loop_var_root
    }
}

impl LoopCallback for IntermediateLoopVarCallback {
    /// Python `first_in_loop` (`intermediate_loop_var.py:16-25`): resolve the
    /// declared variables, write them straight into the node state (so the
    /// body's `${loop.<var>}` / `${<root>.<var>}` references see them), then
    /// publish them as the node's outputs.
    fn first_in_loop(&self, session: &Arc<dyn BaseSession>) -> Result<Option<Value>, BaseError> {
        let local_vars = session.state().get_inputs(&self.intermediate_loop_var);
        if let Some(Value::Object(vars)) = &local_vars {
            if !vars.is_empty() {
                session.state().update(vars.clone())?;
                session.state().commit();
            }
        }
        if !self.intermediate_loop_var_root.is_empty() {
            let mut nested = Map::new();
            nested.insert(
                self.intermediate_loop_var_root.clone(),
                local_vars.unwrap_or(Value::Null),
            );
            return Ok(Some(Value::Object(nested)));
        }
        Ok(local_vars)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::workflow::components::condition::testing::mock_session;

    #[test]
    fn first_in_loop_writes_and_commits_resolved_variables() {
        // `intermediate_loop_var.py:17-25`: `get_inputs` resolves the schema,
        // the non-empty result is merged into state and committed, and the
        // same dict is returned as the node's outputs.
        let (session, state) = mock_session();
        state.set_inputs_return(json!({"user_num": -3}));
        let callback = IntermediateLoopVarCallback::new(json!({"user_num": "${start.input_num}"}));
        let output = callback.first_in_loop(&session).expect("first in loop");
        assert_eq!(
            state.get_inputs_calls(),
            vec![json!({"user_num": "${start.input_num}"})]
        );
        assert_eq!(
            state.update_calls(),
            vec![serde_json::from_value::<Map<String, Value>>(json!({"user_num": -3})).expect("map")]
        );
        assert_eq!(output, Some(json!({"user_num": -3})));
    }

    #[test]
    fn first_in_loop_skips_the_write_for_an_empty_resolution() {
        // `if local_vars:` is falsy for `{}` — no update, no commit; the
        // (empty) value still flows out as the outputs.
        let (session, state) = mock_session();
        state.set_inputs_return(json!({}));
        let callback = IntermediateLoopVarCallback::new(json!({"user_num": "${start.input_num}"}));
        let output = callback.first_in_loop(&session).expect("first in loop");
        assert!(state.update_calls().is_empty());
        assert_eq!(output, Some(json!({})));
    }

    #[test]
    fn first_in_loop_nests_under_the_root_when_set() {
        // `intermediate_loop_var.py:23-24` — `{"l": {"user_num": …}}`, which is
        // what `test_workflow.py`'s `IntermediateLoopVarCallback({...},
        // "intermediate_loop_var")` relies on.
        let (session, state) = mock_session();
        state.set_inputs_return(json!({"user_var": 7}));
        let callback =
            IntermediateLoopVarCallback::new(json!({"user_var": "${s.a}"}))
                .with_root("intermediate_loop_var");
        assert_eq!(
            callback.first_in_loop(&session).expect("first in loop"),
            Some(json!({"intermediate_loop_var": {"user_var": 7}}))
        );
        assert_eq!(callback.intermediate_loop_var_root(), "intermediate_loop_var");
        assert_eq!(
            callback.intermediate_loop_var(),
            &json!({"user_var": "${s.a}"})
        );
    }

    #[test]
    fn first_in_loop_nests_a_null_resolution_as_null() {
        // Python wraps `local_vars` whatever it is, including `None` — the
        // result is a non-None dict, so `set_outputs` still fires.
        let (session, state) = mock_session();
        state.set_inputs_return(Value::Null);
        let callback = IntermediateLoopVarCallback::new(json!({"v": "${x}"})).with_root("iv");
        assert_eq!(
            callback.first_in_loop(&session).expect("first in loop"),
            Some(json!({"iv": null}))
        );
        assert!(state.update_calls().is_empty());
    }

    #[test]
    fn the_other_stages_are_the_trait_defaults() {
        // `intermediate_loop_var.py:27-34` — `out_loop`, `start_round` and
        // `end_round` all return None.
        use super::super::loop_callback::LoopStage;
        let (session, state) = mock_session();
        let callback = IntermediateLoopVarCallback::new(json!({}));
        for stage in [LoopStage::OutLoop, LoopStage::StartRound, LoopStage::EndRound] {
            callback
                .call(stage, session.clone(), Some(1))
                .expect("default stage");
        }
        assert!(state.set_outputs_calls().is_empty());
        assert_eq!(state.commit_cmp_calls(), 3);
    }
}
