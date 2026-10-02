//! Output callback — Rust port of
//! `openjiuwen/core/workflow/components/flow/loop/callback/output.py`
//! (v0.1.19, 64 lines).
//!
//! [`OutputCallback`] is the loop's result collector: `first_in_loop` seeds
//! the per-round result list, `end_round` appends one entry per completed
//! round, and `out_loop` reshapes the accumulated list into the loop node's
//! declared `output_schema`.
//!
//! # Mapping
//!
//! | Python (`output.py`) | Rust |
//! |---|---|
//! | `__init__` (11-15) | [`OutputCallback::new`] |
//! | `first_in_loop` (17-20) | [`OutputCallback::first_in_loop`] |
//! | `_generate_output` (22-47) | [`OutputCallback::generate_output`] |
//! | `out_loop` (49-51) | [`OutputCallback::out_loop`] |
//! | `start_round` (53-54) | the trait default (`Ok(None)`) |
//! | `end_round` (56-64) | [`OutputCallback::end_round`] |
//!
//! # Divergences from Python
//!
//! - **`_result_root` is not ported.** `__init__` stores it
//!   (`output.py:12/14`) and nothing ever reads it — the round accumulator is
//!   `_round_result_root`. A Rust field would be constructed and never read,
//!   so the parameter is dropped rather than carried as dead state. The
//!   `result_root=` keyword has no caller in the Python tree either
//!   (`loop_comp.py:201` and the `test_workflow.py` cases all pass
//!   `outputs_format` only).
//! - **`_generate_output` is total.** Python's `data = data.get(key)`
//!   (`output.py:38/45`) walks a value it assumes to be a dict; a non-dict
//!   raises `AttributeError` (caught by `AdvancedLoopComponent._atomic_invoke`
//!   and re-raised as `COMPONENT_LOOP_CONDITION_EXECUTION_ERROR`). Rust
//!   returns JSON `null` for a missing key or a non-object step. Unreachable
//!   in practice: `root` only ever indexes into the dict produced by
//!   `state().get_inputs(outputs_format)` (`output.py:62`), so every step is
//!   an object lookup.
//! - **A non-list round accumulator reads as empty.** `out_loop`
//!   (`output.py:50-51`) hands `state().get(round_result_root)` straight to
//!   `_generate_output`; `None` (the key was never seeded — only reachable if
//!   `out_loop` runs before `first_in_loop`) would `TypeError` on
//!   `len(results)`. Rust treats a missing or non-array value as the empty
//!   list.
//! - **`end_round`'s `ValueError` becomes a `condition_error`.** Python raises
//!   a bare `ValueError("error results in round process")` (`output.py:59`);
//!   the same C29 convention as every other raw Python exception in this port
//!   (`condition.rs:53`) carries it as a
//!   `WorkflowInnerOrchestrationError` + `reason`, which the advanced loop
//!   component re-wraps into `COMPONENT_LOOP_CONDITION_EXECUTION_ERROR` at the
//!   boundary Python wraps it at (`loop_comp.py:392-400`).

use std::sync::Arc;

use serde_json::{json, Map, Value};

use crate::common::exception::BaseError;
use crate::session::internal::BaseSession;
use crate::session::state_traits::State;
use crate::session::utils::{extract_origin_key, is_ref_path, NESTED_PATH_SPLIT};
use crate::workflow::components::condition::condition_error;

use super::loop_callback::LoopCallback;

/// Python `OutputCallback` (`output.py:10`).
pub struct OutputCallback {
    /// Python `_outputs_format` — the loop node's `output_schema`, whose leaf
    /// values are either `${…}` reference paths or literals.
    outputs_format: Value,
    /// Python `_round_result_root` — the state key holding the per-round list
    /// (`output.py:15`; `round_result_root or "round"`).
    round_result_root: String,
}

impl OutputCallback {
    /// `OutputCallback(outputs_format)` (`output.py:11-15`). The
    /// `round_result_root=` keyword maps to [`OutputCallback::with_round_result_root`].
    pub fn new(outputs_format: Value) -> Self {
        Self {
            outputs_format,
            round_result_root: "round".to_string(),
        }
    }

    /// `OutputCallback(outputs_format, round_result_root=…)` — Python's
    /// falsy default (`round_result_root or "round"`): an empty string keeps
    /// `"round"`.
    pub fn with_round_result_root(mut self, round_result_root: &str) -> Self {
        if !round_result_root.is_empty() {
            self.round_result_root = round_result_root.to_string();
        }
        self
    }

    /// The round-accumulator key (Python `_round_result_root`).
    pub fn round_result_root(&self) -> &str {
        &self.round_result_root
    }

    /// Python `_generate_output` (`output.py:22-47`): reshape the accumulated
    /// per-round results through one `outputs_format` node.
    ///
    /// - a dict format recurses per key, extending `root` with that key;
    /// - a `${…}` leaf whose first path segment is this node's own id takes the
    ///   **last** round's value (walking `root` into it), and yields `None`
    ///   when no round has been recorded yet;
    /// - anything else maps `root` into every round's entry and yields the
    ///   list of those values.
    fn generate_output(
        &self,
        session: &Arc<dyn BaseSession>,
        results: &[Value],
        root: &[String],
        output_format: &Value,
    ) -> Option<Value> {
        if let Value::Object(fields) = output_format {
            let mut output = Map::new();
            for (key, value) in fields {
                let mut path = root.to_vec();
                path.push(key.clone());
                let sub = self.generate_output(session, results, &path, value);
                // Python assigns the recursive result as-is, so a `None` leaf
                // stays a null member of the dict (`output.py:28`).
                output.insert(key.clone(), sub.unwrap_or(Value::Null));
            }
            return Some(Value::Object(output));
        }
        if let Value::String(format) = output_format {
            if is_ref_path(format) {
                let ref_str = extract_origin_key(format);
                let path: Vec<&str> = ref_str.split(NESTED_PATH_SPLIT).collect();
                if path.first().copied() == session.node_id() {
                    // `output.py:33-39` — the loop's own output: only the last
                    // round is kept.
                    let last = results.last()?;
                    let mut data = last.clone();
                    for key in root {
                        data = value_get(&data, key);
                    }
                    return Some(data);
                }
            }
        }
        // `output.py:41-47` — the uniform case: one value per round.
        let output: Vec<Value> = results
            .iter()
            .map(|result| {
                let mut data = result.clone();
                for key in root {
                    data = value_get(&data, key);
                }
                data
            })
            .collect();
        Some(Value::Array(output))
    }
}

/// Python's `data.get(key)` on a value the format path assumes is a dict:
/// an object lookup, `null` for a miss. A non-object step has no Python
/// analogue that returns — see the divergence note.
fn value_get(data: &Value, key: &str) -> Value {
    match data {
        Value::Object(map) => map.get(key).cloned().unwrap_or(Value::Null),
        _ => Value::Null,
    }
}

impl LoopCallback for OutputCallback {
    /// Python `first_in_loop` (`output.py:17-20`): seed the round accumulator
    /// with an empty list, so `end_round`'s `isinstance(results, list)` guard
    /// passes.
    fn first_in_loop(&self, session: &Arc<dyn BaseSession>) -> Result<Option<Value>, BaseError> {
        let mut update = Map::new();
        update.insert(self.round_result_root.clone(), json!([]));
        session.state().update(update)?;
        Ok(None)
    }

    /// Python `out_loop` (`output.py:49-51`): reshape the accumulated rounds
    /// through the output format.
    fn out_loop(&self, session: &Arc<dyn BaseSession>) -> Result<Option<Value>, BaseError> {
        let results = session
            .state()
            .get(&json!(self.round_result_root))
            .unwrap_or(Value::Null);
        let rounds: Vec<Value> = results.as_array().cloned().unwrap_or_default();
        Ok(self.generate_output(session, &rounds, &[], &self.outputs_format))
    }

    /// Python `end_round` (`output.py:56-64`): append this round's resolved
    /// inputs to the accumulator — but only once per round index (`len(results)
    /// >= loop_times` means this round was already recorded, e.g. after a
    /// checkpoint resume).
    fn end_round(
        &self,
        session: &Arc<dyn BaseSession>,
        loop_times: i64,
    ) -> Result<Option<Value>, BaseError> {
        let stored = session.state().get(&json!(self.round_result_root));
        let mut rounds = match stored {
            Some(Value::Array(rounds)) => rounds,
            _ => return Err(condition_error("error results in round process")),
        };
        if rounds.len() as i64 >= loop_times {
            return Ok(None);
        }
        rounds.push(
            session
                .state()
                .get_inputs(&self.outputs_format)
                .unwrap_or(Value::Null),
        );
        let mut update = Map::new();
        update.insert(self.round_result_root.clone(), Value::Array(rounds));
        session.state().update(update)?;
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workflow::components::condition::testing::{mock_session, mock_session_with_node};

    use super::super::loop_callback::LoopStage;

    /// `output.py:22-47` — the three arms of `_generate_output`.
    #[test]
    fn generate_output_maps_root_into_every_round() {
        let (session, state) = mock_session();
        state.set_get_return(json!([]));
        let callback = OutputCallback::new(json!({"a": "${n.result}"}));
        let results = vec![json!({"a": 1}), json!({"a": 2})];
        // `path[0] != session.node_id()` (the mock answers `None`), so the
        // list arm runs and maps `root = ["a"]` into each round.
        assert_eq!(
            callback.generate_output(&session, &results, &[], &json!({"a": "${n.result}"})),
            Some(json!({"a": [1, 2]}))
        );
    }

    #[test]
    fn generate_output_takes_the_last_round_for_the_own_node_prefix() {
        // `output.py:33-39` — `path[0] == session.node_id()` keeps only the
        // last round's value, walking `root` into it.
        let (session, _state) = mock_session_with_node("loop");
        let callback = OutputCallback::new(json!({"x": "${loop.result}"}));
        let results = vec![json!({"x": 1}), json!({"x": 2})];
        assert_eq!(
            callback.generate_output(&session, &results, &[], &json!({"x": "${loop.result}"})),
            Some(json!({"x": 2}))
        );
    }

    #[test]
    fn generate_output_of_the_own_node_prefix_is_none_without_rounds() {
        // `output.py:34-35` — `if len(results) == 0: return None`.
        let (session, _state) = mock_session_with_node("loop");
        let callback = OutputCallback::new(json!("${loop.result}"));
        assert_eq!(
            callback.generate_output(&session, &[], &[], &json!("${loop.result}")),
            None
        );
    }

    #[test]
    fn first_in_loop_seeds_an_empty_round_list() {
        // `output.py:17-20`, root default `"round"` (`output.py:15`).
        let (session, state) = mock_session();
        let callback = OutputCallback::new(json!({}));
        callback.first_in_loop(&session).expect("first in loop");
        assert_eq!(
            state.update_calls(),
            vec![serde_json::from_value::<Map<String, Value>>(json!({"round": []})).expect("map")]
        );
        assert_eq!(callback.round_result_root(), "round");
    }

    #[test]
    fn first_in_loop_honours_a_non_empty_round_root_override() {
        let (session, state) = mock_session();
        let callback = OutputCallback::new(json!({})).with_round_result_root("r");
        assert_eq!(callback.round_result_root(), "r");
        callback.first_in_loop(&session).expect("first in loop");
        assert_eq!(
            state.update_calls(),
            vec![serde_json::from_value::<Map<String, Value>>(json!({"r": []})).expect("map")]
        );
        // Python's falsy test keeps the default for an empty string.
        assert_eq!(
            OutputCallback::new(json!({}))
                .with_round_result_root("")
                .round_result_root(),
            "round"
        );
    }

    #[test]
    fn end_round_appends_one_entry_per_round_and_skips_recorded_rounds() {
        // `output.py:56-64`.
        let (session, state) = mock_session();
        state.set_get_return(json!([{"a": 1}]));
        state.set_inputs_return(json!({"a": 2}));
        let callback = OutputCallback::new(json!({"a": "${n.result}"}));
        // loop_times 2: `len(results) == 1 < 2` -> append.
        callback.end_round(&session, 2).expect("end round");
        let updates = state.update_calls();
        assert_eq!(updates.len(), 1);
        assert_eq!(updates[0].get("round"), Some(&json!([{"a": 1}, {"a": 2}])));
        assert_eq!(state.get_inputs_calls(), vec![json!({"a": "${n.result}"})]);
        // loop_times 1: `len(results) == 1 >= 1` -> no append.
        callback.end_round(&session, 1).expect("end round");
        assert_eq!(state.update_calls().len(), 1);
    }

    #[test]
    fn end_round_rejects_a_non_list_accumulator() {
        // `output.py:58-59` — `if not isinstance(results, list): raise
        // ValueError("error results in round process")`, carried as the C29
        // raw-exception form.
        let (session, state) = mock_session();
        state.set_get_return(Value::Null);
        let callback = OutputCallback::new(json!({}));
        let err = callback.end_round(&session, 1).expect_err("not a list");
        assert_eq!(
            err.status(),
            crate::common::exception::StatusCode::WorkflowInnerOrchestrationError
        );
        assert!(err.to_string().contains("error results in round process"));
        assert!(state.update_calls().is_empty());
    }

    #[test]
    fn out_loop_reshapes_the_accumulated_rounds() {
        // `output.py:49-51`.
        let (session, state) = mock_session();
        state.set_get_return(json!([{"a": 1}, {"a": 2}, {"a": 3}]));
        let callback = OutputCallback::new(json!({"a": "${n.result}"}));
        let out = callback.out_loop(&session).expect("out loop");
        assert_eq!(out, Some(json!({"a": [1, 2, 3]})));
    }

    #[test]
    fn out_loop_of_a_missing_accumulator_is_the_empty_list() {
        // Divergence: Python would `TypeError` on `len(None)`, Rust reads the
        // missing accumulator as empty.
        let (session, state) = mock_session();
        state.set_get_return(Value::Null);
        let callback = OutputCallback::new(json!({"a": "${n.result}"}));
        assert_eq!(
            callback.out_loop(&session).expect("out loop"),
            Some(json!({"a": []}))
        );
    }

    #[test]
    fn start_round_is_the_trait_default() {
        // `output.py:53-54` — `return None`, no state touch.
        let (session, state) = mock_session();
        let callback = OutputCallback::new(json!({}));
        callback
            .call(LoopStage::StartRound, session, None)
            .expect("start round");
        assert!(state.set_outputs_calls().is_empty());
        assert!(state.update_calls().is_empty());
        assert_eq!(state.commit_cmp_calls(), 1);
    }
}
