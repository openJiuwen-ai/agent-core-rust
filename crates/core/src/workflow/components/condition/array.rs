//! Array conditions — Rust port of
//! `openjiuwen/core/workflow/components/condition/array.py` (v0.1.19).
//!
//! Both classes drive a loop over one or more arrays: at index `i` they emit
//! `{key: array[key][i]}` into the session and stay true while every array
//! still has an element at `i`. The difference is where the arrays come from —
//! [`ArrayCondition`] reads them through its `input_schema` (references), while
//! [`ArrayConditionInSession`] holds the resolved arrays and validates them at
//! construction.
//!
//! # Divergences from Python
//!
//! - `DEFAULT_MAX_LOOP_NUMBER` (`array.py:10`) caps the effective length: an
//!   input of ten thousand rows still loops at most a thousand times. Kept as
//!   [`DEFAULT_MAX_LOOP_NUMBER`].
//! - Python raises bare `ValueError`s here (uncaught upstream, so they surface
//!   as generic execution failures) and a `TypeError` from `len()`/indexing.
//!   The Rust trait returns `Result`, so every one of those becomes
//!   [`condition_error`](super::condition::condition_error) carrying the
//!   Python message text verbatim.
//! - Key iteration order is Python insertion order, and `serde_json::Map` is
//!   `IndexMap`-backed here (the workspace enables `serde_json`'s
//!   `preserve_order`), so the two agree. It could only be observable when
//!   *several* arrays run dry at the same index — the early `False` is the
//!   same either way, and the emitted update map is compared as a dict.

use std::sync::Arc;

use serde_json::{json, Map, Value};

use crate::common::constants::INDEX;
use crate::common::exception::BaseError;
use crate::session::internal::BaseSession;

use crate::workflow::components::condition::condition::{condition_error, CondResult, Condition};
use crate::workflow::components::condition::python_values::{as_int_exact, type_name};

/// `DEFAULT_MAX_LOOP_NUMBER` (`array.py:10`): the loop ceiling that applies
/// even when the arrays are longer.
pub const DEFAULT_MAX_LOOP_NUMBER: i64 = 1000;

/// Python `ArrayCondition` (`array.py:13`) — arrays arrive through
/// `input_schema`, so every `invoke` resolves them from the session inputs.
#[derive(Clone, Debug, PartialEq)]
pub struct ArrayCondition {
    arrays: Value,
}

impl ArrayCondition {
    /// `ArrayCondition(arrays)` — a JSON object of `key → "${reference}"`.
    pub fn new(arrays: Value) -> Self {
        Self { arrays }
    }

    /// The configured array table (`self._arrays`).
    pub fn arrays(&self) -> &Value {
        &self.arrays
    }
}

impl Condition for ArrayCondition {
    fn input_schema(&self) -> Option<&Value> {
        Some(&self.arrays)
    }

    fn invoke(
        &self,
        inputs: &Value,
        session: &Arc<dyn BaseSession>,
    ) -> Result<CondResult, BaseError> {
        let current_idx = current_index(
            &session
                .state()
                .get(&json!(INDEX))
                .unwrap_or(Value::Null),
        )?;
        let keys = self.arrays.as_object().ok_or_else(|| {
            condition_error(format!(
                "loop arrays must be an object, got {}",
                type_name(&self.arrays)
            ))
        })?;

        let mut min_length = DEFAULT_MAX_LOOP_NUMBER;
        let mut updates = Map::new();
        for (key, _info) in keys {
            // `arr = inputs.get(key, [])` (`array.py:23`).
            let empty = Value::Array(Vec::new());
            let arr = inputs.get(key.as_str()).unwrap_or(&empty);
            let arr = arr.as_array().ok_or_else(|| {
                condition_error(format!(
                    "loop array '{}' must be a list, got {}",
                    key,
                    type_name(arr)
                ))
            })?;
            min_length = min_length.min(arr.len() as i64);
            if current_idx >= min_length {
                return Ok(CondResult::Bool(false));
            }
            let item = arr
                .get(usize::try_from(current_idx).unwrap_or(usize::MAX))
                .ok_or_else(|| {
                    condition_error(format!("Array loop error in '{key}': index out of range"))
                })?;
            updates.insert(key.clone(), item.clone());
        }
        session.state().update(updates.clone())?;
        // Python returns `updates.copy()` as the IO updates (`array.py:29-30`);
        // the frame is what `_atomic_invoke` writes with `set_outputs`.
        Ok(CondResult::WithOutputs(true, Value::Object(updates)))
    }
}

/// Python `ArrayConditionInSession` (`array.py:33`) — the resolved arrays are
/// held by the condition and validated once, in the constructor.
#[derive(Clone, Debug, PartialEq)]
pub struct ArrayConditionInSession {
    arrays: Map<String, Value>,
    min_length: i64,
}

impl ArrayConditionInSession {
    /// `ArrayConditionInSession(arrays)` (`array.py:34`): `_check_arrays`
    /// validates every entry and precomputes the loop ceiling.
    pub fn new(arrays: Map<String, Value>) -> Result<Self, BaseError> {
        let min_length = check_arrays(&arrays)?;
        Ok(Self {
            arrays,
            min_length,
        })
    }

    /// The resolved arrays (`self._arrays`).
    pub fn arrays(&self) -> &Map<String, Value> {
        &self.arrays
    }

    /// The precomputed loop ceiling (`self._min_length`).
    pub fn min_length(&self) -> i64 {
        self.min_length
    }
}

impl Condition for ArrayConditionInSession {
    fn invoke(
        &self,
        _inputs: &Value,
        session: &Arc<dyn BaseSession>,
    ) -> Result<CondResult, BaseError> {
        let current_idx = current_index(
            &session
                .state()
                .get(&json!(INDEX))
                .unwrap_or(Value::Null),
        )?;
        if current_idx >= self.min_length {
            return Ok(CondResult::Bool(false));
        }

        let mut updates = Map::new();
        for (key, array) in &self.arrays {
            let arr = array.as_array().ok_or_else(|| {
                condition_error(format!(
                    "Expected list/tuple for '{}' in loop_array, got {}",
                    key,
                    type_name(array)
                ))
            })?;
            let item = arr
                .get(usize::try_from(current_idx).unwrap_or(usize::MAX))
                .ok_or_else(|| {
                    // `raise ValueError(f"Array loop error in '{key}': ...")`
                    // (`array.py:53` — the placeholder is literal upstream).
                    condition_error(format!("Array loop error in '{key}': <error_details>"))
                })?;
            updates.insert(key.clone(), item.clone());
        }
        session.state().update(updates.clone())?;
        Ok(CondResult::WithOutputs(true, Value::Object(updates)))
    }
}

/// `_check_arrays` (`array.py:58`): reject `None` and non-sequence entries,
/// and take the shortest length as the loop ceiling.
fn check_arrays(arrays: &Map<String, Value>) -> Result<i64, BaseError> {
    let mut min_length = DEFAULT_MAX_LOOP_NUMBER;
    for (key, array) in arrays {
        if array.is_null() {
            return Err(condition_error(format!(
                "Value for key '{key}' in loop_array cannot be None"
            )));
        }
        let arr = array.as_array().ok_or_else(|| {
            condition_error(format!(
                "Expected list/tuple for '{key}' in loop_array, got {}",
                type_name(array)
            ))
        })?;
        min_length = min_length.min(arr.len() as i64);
    }
    Ok(min_length)
}

/// The loop index as an `i64`; a missing index reads as `None`, which Python's
/// `>=`/`<` comparisons reject with a `TypeError`.
fn current_index(value: &Value) -> Result<i64, BaseError> {
    as_int_exact(value).and_then(|i| i64::try_from(i).ok()).ok_or_else(|| {
        condition_error(format!(
            "'>=' not supported between instances of '{}' and 'int'",
            type_name(value)
        ))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workflow::components::condition::testing::mock_session;

    #[test]
    fn array_condition_initialization() {
        // test_condition.py:139 test_array_condition_initialization.
        let arrays = json!({"item": [1, 2, 3]});
        let cond = ArrayCondition::new(arrays.clone());
        assert_eq!(cond.arrays(), &arrays);
        assert_eq!(cond.input_schema(), Some(&arrays));
    }

    #[test]
    fn array_condition_invoke_within_limit() {
        // test_condition.py:146 test_array_condition_invoke_within_limit.
        let (session, state) = mock_session();
        state.set_get_return(json!(0)); // current index 0
        let inputs = json!({"item": [1, 2, 3], "another_item": ["a", "b", "c"]});
        let cond = ArrayCondition::new(json!({
            "item": "${input.item}",
            "another_item": "${input.another_item}",
        }));

        let result = cond.invoke(&inputs, &session).expect("invoke");
        assert_eq!(result.value(), true);
        assert_eq!(
            result.outputs(),
            Some(&json!({"item": 1, "another_item": "a"}))
        );
        assert_eq!(
            state.update_calls(),
            vec![
                json!({"item": 1, "another_item": "a"})
                    .as_object()
                    .expect("object")
                    .clone()
            ]
        );
    }

    #[test]
    fn array_condition_invoke_beyond_limit() {
        // test_condition.py:159 test_array_condition_invoke_beyond_limit.
        let (session, state) = mock_session();
        state.set_get_return(json!(3)); // index 3, past the end of a 3-element array
        let cond = ArrayCondition::new(json!({"item": "${input.item}"}));
        let result = cond
            .invoke(&json!({"item": [1, 2, 3]}), &session)
            .expect("invoke");
        assert_eq!(result, CondResult::Bool(false));
        // The dry array is detected before anything is written.
        assert!(state.update_calls().is_empty());
    }

    #[test]
    fn array_condition_through_the_base_class_writes_its_updates() {
        // `_atomic_invoke` takes the tuple's second element to `set_outputs`
        // (`condition.py:22-24`), then commits.
        let (session, state) = mock_session();
        state.set_inputs_return(json!({"item": [7, 8]}));
        state.set_get_return(json!(0));
        let cond = ArrayCondition::new(json!({"item": "${input.item}"}));
        assert!(cond.call(session).expect("call"));
        assert_eq!(state.set_outputs_calls(), vec![json!({"item": 7})]);
        assert_eq!(state.commit_cmp_calls(), 1);
    }

    #[test]
    fn array_condition_stops_at_the_default_loop_ceiling() {
        // DEFAULT_MAX_LOOP_NUMBER (`array.py:20`): a 1001-element array stops
        // at index 1000 even though it still has an element.
        let (session, state) = mock_session();
        let long = Value::Array((0..DEFAULT_MAX_LOOP_NUMBER + 1).map(Value::from).collect());
        state.set_get_return(json!(DEFAULT_MAX_LOOP_NUMBER));
        let cond = ArrayCondition::new(json!({"item": "${input.item}"}));
        let result = cond.invoke(&json!({"item": long}), &session).expect("invoke");
        assert_eq!(result, CondResult::Bool(false));
    }

    #[test]
    fn array_condition_in_session_precomputes_and_checks_arrays() {
        // array.py:58 `_check_arrays`.
        let cond = ArrayConditionInSession::new(
            json!({"item": [1, 2, 3], "other": ["a", "b"]})
                .as_object()
                .expect("object")
                .clone(),
        )
        .expect("valid arrays");
        assert_eq!(cond.min_length(), 2);
        assert_eq!(cond.input_schema(), None);

        let err = ArrayConditionInSession::new(
            json!({"item": null}).as_object().expect("object").clone(),
        )
        .expect_err("None entry");
        assert!(
            err.message()
                .contains("Value for key 'item' in loop_array cannot be None"),
            "was: {}",
            err.message()
        );

        let err = ArrayConditionInSession::new(
            json!({"item": 5}).as_object().expect("object").clone(),
        )
        .expect_err("non-sequence entry");
        assert!(
            err.message()
                .contains("Expected list/tuple for 'item' in loop_array, got int"),
            "was: {}",
            err.message()
        );
    }

    #[test]
    fn array_condition_in_session_walks_every_array() {
        // array.py:39-56.
        let (session, state) = mock_session();
        let cond = ArrayConditionInSession::new(
            json!({"item": [1, 2], "other": ["a", "b"]})
                .as_object()
                .expect("object")
                .clone(),
        )
        .expect("arrays");
        state.set_get_return(json!(1));
        let result = cond.invoke(&json!({}), &session).expect("invoke");
        assert_eq!(
            result.outputs(),
            Some(&json!({"item": 2, "other": "b"}))
        );

        // Past the shortest array.
        state.set_get_return(json!(2));
        assert_eq!(
            cond.invoke(&json!({}), &session).expect("invoke"),
            CondResult::Bool(false)
        );
    }
}
