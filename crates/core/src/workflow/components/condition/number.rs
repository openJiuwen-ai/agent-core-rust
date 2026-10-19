//! Number conditions — Rust port of
//! `openjiuwen/core/workflow/components/condition/number.py` (v0.1.19).
//!
//! Both classes answer "is the loop index still below the limit?": they read
//! the current index from the session (`state().get(INDEX)`) and compare it
//! against a limit that either comes from their **inputs** (the schema-declared
//! reference, [`NumberCondition`]) or from their **constructor** (the
//! session-resolved value the loop component hands over,
//! [`NumberConditionInSession`]).
//!
//! # Divergences from Python
//!
//! - `current_idx < limit_num` raises `TypeError` when either side is not a
//!   number (a missing index reads as `None`). The Rust trait returns a
//!   `Result`, so that failure surfaces as
//!   [`condition_error`](super::condition::condition_error) carrying Python's
//!   own `'<' not supported between instances of …` text.
//! - `NumberConditionInSession._limit` is an `i64`, not `Option<int>`:
//!   `invoke`'s `limit_num is None` guard (`number.py:30`) is unreachable in
//!   v0.1.19 — `loop_comp.py:184` rejects a `None` `loop_number` before the
//!   condition is ever built. `i64` makes the case unrepresentable instead of
//!   carrying dead code (contrast [`super::array::ArrayConditionInSession`],
//!   whose checks *are* reachable).

use std::sync::Arc;

use serde_json::{json, Value};

use crate::common::constants::INDEX;
use crate::common::exception::BaseError;
use crate::session::internal::BaseSession;

use crate::workflow::components::condition::condition::{condition_error, CondResult, Condition};
use crate::workflow::components::condition::python_values::{as_int_exact, type_name, Num};

/// Python `NumberCondition` (`number.py:11`) — the limit arrives through
/// `input_schema` (a `${...}` reference or a literal), so `invoke` compares
/// against whatever `state().get_inputs(limit)` resolved to.
#[derive(Clone, Debug, PartialEq)]
pub struct NumberCondition {
    limit: Value,
}

impl NumberCondition {
    /// `NumberCondition(limit)` — `limit` is a string reference (`"${input.limit}"`)
    /// or a number.
    pub fn new(limit: Value) -> Self {
        Self { limit }
    }

    /// The configured limit (`self._limit`).
    pub fn limit(&self) -> &Value {
        &self.limit
    }
}

impl Condition for NumberCondition {
    fn input_schema(&self) -> Option<&Value> {
        Some(&self.limit)
    }

    fn invoke(
        &self,
        inputs: &Value,
        session: &Arc<dyn BaseSession>,
    ) -> Result<CondResult, BaseError> {
        let current_idx = session.state().get(&json!(INDEX)).unwrap_or(Value::Null);
        Ok(CondResult::Bool(less_than(&current_idx, inputs)?))
    }
}

/// Python `NumberConditionInSession` (`number.py:22`) — the loop component
/// resolves `loop_number` once and hands the value over, so `input_schema`
/// stays `None` (Python calls `super().__init__()`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NumberConditionInSession {
    limit: i64,
}

impl NumberConditionInSession {
    /// `NumberConditionInSession(limit)` (`number.py:23`).
    pub fn new(limit: i64) -> Self {
        Self { limit }
    }

    /// The resolved loop limit (`self._limit`).
    pub fn limit(&self) -> i64 {
        self.limit
    }
}

impl Condition for NumberConditionInSession {
    fn invoke(
        &self,
        _inputs: &Value,
        session: &Arc<dyn BaseSession>,
    ) -> Result<CondResult, BaseError> {
        let current_idx = session.state().get(&json!(INDEX)).unwrap_or(Value::Null);
        Ok(CondResult::Bool(less_than(
            &current_idx,
            &Value::from(self.limit),
        )?))
    }
}

/// Python's `current_idx < limit_num`, reported the way Python reports it when
/// the pair is not orderable (`TypeError: '<' not supported …`).
fn less_than(left: &Value, right: &Value) -> Result<bool, BaseError> {
    // Fast path: both sides integral (the only shape the loop ever produces).
    if let (Some(a), Some(b)) = (as_int_exact(left), as_int_exact(right)) {
        return Ok(a < b);
    }
    match (Num::from_value(left), Num::from_value(right)) {
        (Some(x), Some(y)) => Ok(x.as_f64() < y.as_f64()),
        _ => Err(condition_error(format!(
            "'<' not supported between instances of '{}' and '{}'",
            type_name(left),
            type_name(right)
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workflow::components::condition::testing::mock_session;

    #[test]
    fn number_condition_initialization() {
        // test_condition.py:164 test_number_condition_initialization.
        let cond = NumberCondition::new(json!(5));
        assert_eq!(cond.limit(), &json!(5));
        assert_eq!(cond.input_schema(), Some(&json!(5)));

        let cond = NumberCondition::new(json!("${input.limit}"));
        assert_eq!(cond.limit(), &json!("${input.limit}"));
    }

    #[test]
    fn number_condition_invoke_within_and_beyond_limit() {
        // test_condition.py:172 / :187 — the index comes from the session, the
        // limit from the call.
        let (session, state) = mock_session();
        let cond = NumberCondition::new(json!("${input.limit}"));
        state.set_get_return(json!(2));
        assert_eq!(
            cond.invoke(&json!(5), &session).expect("within limit"),
            CondResult::Bool(true) // 2 < 5
        );
        state.set_get_return(json!(5));
        assert_eq!(
            cond.invoke(&json!(5), &session).expect("beyond limit"),
            CondResult::Bool(false) // 5 < 5
        );
    }

    #[test]
    fn number_condition_reads_the_index_key_and_nothing_else() {
        // `session.state().get(INDEX)` (number.py:17).
        let (session, state) = mock_session();
        NumberCondition::new(json!(1))
            .invoke(&json!(1), &session)
            .expect("invoke");
        assert_eq!(state.get_calls(), vec![json!(INDEX)]);
        // No input schema is resolved directly: `invoke` takes the limit as an
        // argument (the base class resolved it through `get_inputs`).
        assert!(state.get_inputs_calls().is_empty());
    }

    #[test]
    fn number_condition_called_through_the_base_class_pulls_its_limit_from_inputs() {
        // `Condition.__call__` → `_atomic_invoke` → `get_inputs("{input.limit}")`
        // → `invoke(inputs)`, then `commit_cmp`.
        let (session, state) = mock_session();
        state.set_inputs_return(json!(5));
        state.set_get_return(json!(2));
        let cond = NumberCondition::new(json!("${input.limit}"));
        assert!(cond.call(session).expect("call"));
        assert_eq!(state.get_inputs_calls(), vec![json!("${input.limit}")]);
        assert_eq!(state.commit_cmp_calls(), 1);
    }

    #[test]
    fn number_condition_in_session_uses_its_own_limit_and_no_schema() {
        // number.py:22-33 — no `input_schema`, limit from the constructor.
        let (session, state) = mock_session();
        let cond = NumberConditionInSession::new(3);
        assert_eq!(cond.limit(), 3);
        assert_eq!(cond.input_schema(), None);
        state.set_get_return(json!(2));
        assert_eq!(
            cond.invoke(&json!({}), &session).expect("invoke"),
            CondResult::Bool(true)
        );
        state.set_get_return(json!(3));
        assert_eq!(
            cond.invoke(&json!({}), &session).expect("invoke"),
            CondResult::Bool(false)
        );
    }

    #[test]
    fn unorderable_index_reports_python_type_error_text() {
        // A missing index reads as `None`; `None < 5` is a Python TypeError.
        let (session, state) = mock_session();
        state.set_get_return(Value::Null);
        let err = NumberCondition::new(json!(5))
            .invoke(&json!(5), &session)
            .expect_err("TypeError");
        assert!(
            err.message().contains(
                "'<' not supported between instances of 'NoneType' and 'int'"
            ),
            "was: {}",
            err.message()
        );
    }
}
