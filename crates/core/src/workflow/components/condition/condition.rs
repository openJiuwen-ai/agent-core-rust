//! Condition base class — Rust port of
//! `openjiuwen/core/workflow/components/condition/condition.py` (v0.1.19).
//!
//! A `Condition` is a **synchronous** predicate evaluated against a session:
//! the branch router calls it and uses Python truthiness on the result. It is
//! the one place in the package where evaluation is not a coroutine
//! (`condition.py:16-31`).
//!
//! # Divergences from Python
//!
//! - `Condition(AtomicNode)` is not expressed as a Rust supertrait.
//!   [`AtomicNode`](crate::graph::executable::AtomicNode) is the *graph's*
//!   atomic-node protocol; a blanket `impl<T: Condition + ?Sized> AtomicNode
//!   for T` cannot coexist with a `Condition: AtomicNode` supertrait bound
//!   (the impl would have to prove the bound it is defining). [`Condition::call`]
//!   therefore inlines the two side effects `AtomicNode.atomic_invoke` adds
//!   around `_atomic_invoke` — the session check (structural in Rust: the
//!   session is an `Arc`, never `None`) and `state().commit_cmp()`.
//! - Python's `Condition.invoke` may return a **tuple** `(value, outputs)`;
//!   `_atomic_invoke` writes `outputs` into the state and continues with
//!   `value`. Rust encodes that with [`CondResult`] (`condition.py:22-25`).
//! - `condition.py:22` reads inputs only when `_input_schema is not None`;
//!   Rust keeps the same gate via [`Condition::input_schema`] returning
//!   `Option<&Value>` (the schema is a JSON value — a string ref, a dict of
//!   refs, or a whole array table).
//! - `trace_info` returns `Any` upstream (`""` for the base class, the
//!   function name for [`FuncCondition`], a `{"bool_expression", "inputs"}`
//!   object for `ExpressionCondition`). Rust returns a `Value`: the two
//!   string forms become JSON strings, so a tracer can forward it verbatim.
//! - [`FuncCondition`] carries an explicit `name`:
//!   `Callable.__name__` has no Rust twin for a closure or an `Arc<dyn Fn>`
//!   (`condition.py:40`). An unnamed condition reports `""`, which is what the
//!   base `trace_info` returns.

use std::sync::Arc;

use serde_json::{json, Value};

use crate::common::exception::{build_error_with_kv, BaseError, StatusCode};
use crate::session::internal::BaseSession;


/// Map a Python exception the condition classes let escape — a bare
/// `ValueError` from a loop-array check or a `TypeError` from an unorderable
/// index — onto the framework's error type.
///
/// Python v0.1.19 raises `ValueError`/`TypeError` at these sites and never
/// catches them, so they surface as generic execution failures. The
/// dedicated `ARRAY_CONDITION_ERROR` / `NUMBER_CONDITION_ERROR` status codes
/// are declared upstream but **no code path raises them**, so using them here
/// would change the rendered message for no reason; the Python text is
/// carried verbatim as `reason` instead.
pub fn condition_error(reason: impl Into<String>) -> BaseError {
    build_error_with_kv(
        StatusCode::WorkflowInnerOrchestrationError,
        "",
        &[("reason", json!(reason.into()))],
    )
}

/// A condition's result (`condition.py:22-25`): a plain value, or a value
/// paired with the outputs `_atomic_invoke` is to write into the session.
///
/// Python distinguishes the two shapes with `isinstance(result, tuple)`; Rust
/// makes the shape explicit. The value half is `bool` because every ported
/// condition answers a yes/no question — the one site that could widen it
/// (`ExpressionCondition`, whose evaluation yields a JSON value) folds the
/// value through Python truthiness at its own boundary (see `expression.rs`).
#[derive(Clone, Debug, PartialEq)]
pub enum CondResult {
    /// `return True` / `return False`.
    Bool(bool),
    /// `return True, {"key": value}` — `_atomic_invoke` writes the second
    /// element into the session and returns the first.
    WithOutputs(bool, Value),
}

impl CondResult {
    /// The value half (`result[0]` for the tuple form).
    pub fn value(&self) -> bool {
        match self {
            CondResult::Bool(v) => *v,
            CondResult::WithOutputs(v, _) => *v,
        }
    }

    /// The outputs half, when the tuple form was used.
    pub fn outputs(&self) -> Option<&Value> {
        match self {
            CondResult::Bool(_) => None,
            CondResult::WithOutputs(_, outputs) => Some(outputs),
        }
    }
}

/// Python `Condition` (`condition.py:10`) — the predicate base class.
///
/// Implementors provide [`invoke`](Condition::invoke) (the sync body) and
/// [`trace_info`](Condition::trace_info); the framework calls them through
/// [`call`](Condition::call), which mirrors `Condition.__call__`.
pub trait Condition: Send + Sync {
    /// Python `self._input_schema` (`condition.py:12`). `Some` = the schema
    /// handed to `state().get_inputs(...)` before `invoke`; `None` = `invoke`
    /// receives `{}`.
    fn input_schema(&self) -> Option<&Value> {
        None
    }

    /// Python `Condition.invoke` (`condition.py:28`) — synchronous by design,
    /// so it returns a `Result` rather than a future.
    fn invoke(&self, inputs: &Value, session: &Arc<dyn BaseSession>) -> Result<CondResult, BaseError>;

    /// Python `trace_info` (`condition.py:31`). The default is the base
    /// class's empty string.
    fn trace_info(&self, _session: Option<&dyn BaseSession>) -> Value {
        json!("")
    }

    /// Python `Condition.__call__` (`condition.py:16`) →
    /// `AtomicNode.atomic_invoke(session=session)`: validate the session, run
    /// `_atomic_invoke`, commit the component state.
    ///
    /// `_atomic_invoke` (`condition.py:18-26`): read the inputs through
    /// [`input_schema`](Condition::input_schema), run [`invoke`](Condition::invoke),
    /// and — for the tuple form — write the outputs into the state first.
    fn call(&self, session: Arc<dyn BaseSession>) -> Result<bool, BaseError> {
        let inputs = match self.input_schema() {
            Some(schema) => session.state().get_inputs(schema).unwrap_or(Value::Null),
            None => json!({}),
        };
        let result = self.invoke(&inputs, &session)?;
        if let Some(outputs) = result.outputs() {
            session.state().set_outputs(outputs.clone());
        }
        session.state().commit_cmp();
        Ok(result.value())
    }
}

// ---- FuncCondition / AlwaysTrue (condition.py:35-51) ----

/// Python `FuncCondition` (`condition.py:35`) — wraps a zero-argument callable.
///
/// `name` stands in for `Callable.__name__` (see the module doc); pass it with
/// [`FuncCondition::named`] when the trace label matters.
#[derive(Clone)]
pub struct FuncCondition {
    name: String,
    func: Arc<dyn Fn() -> bool + Send + Sync>,
}

impl FuncCondition {
    /// `FuncCondition(func)` — unnamed (the trace label is `""`).
    pub fn new(func: Arc<dyn Fn() -> bool + Send + Sync>) -> Self {
        Self {
            name: String::new(),
            func,
        }
    }

    /// `FuncCondition(func)` with an explicit `__name__` equivalent.
    pub fn named(name: impl Into<String>, func: Arc<dyn Fn() -> bool + Send + Sync>) -> Self {
        Self {
            name: name.into(),
            func,
        }
    }
}

impl Condition for FuncCondition {
    fn invoke(
        &self,
        _inputs: &Value,
        _session: &Arc<dyn BaseSession>,
    ) -> Result<CondResult, BaseError> {
        Ok(CondResult::Bool((self.func)()))
    }

    fn trace_info(&self, _session: Option<&dyn BaseSession>) -> Value {
        json!(self.name)
    }
}

/// Python `AlwaysTrue` (`condition.py:47`) — the identity-true predicate used
/// as a loop's default continuation condition.
#[derive(Clone, Copy, Debug, Default)]
pub struct AlwaysTrue;

impl Condition for AlwaysTrue {
    fn invoke(
        &self,
        _inputs: &Value,
        _session: &Arc<dyn BaseSession>,
    ) -> Result<CondResult, BaseError> {
        Ok(CondResult::Bool(true))
    }

    fn trace_info(&self, _session: Option<&dyn BaseSession>) -> Value {
        json!("True")
    }
}

#[cfg(test)]
mod tests {
    // Test doubles shared with the sibling condition modules live in
    // `super::testing` (see `mod.rs`); imported here for the base-class cases.
    use super::*;
    use crate::workflow::components::condition::testing::{mock_session, RecordingState};

    /// `TestConditionImpl` (`test_condition.py:44`): an implementation that
    /// ignores its inputs and always returns true — its only job is to let the
    /// base-class machinery be observed.
    struct TestConditionImpl {
        schema: Option<Value>,
        tuple_result: bool,
    }

    impl Condition for TestConditionImpl {
        fn input_schema(&self) -> Option<&Value> {
            self.schema.as_ref()
        }

        fn invoke(
            &self,
            _inputs: &Value,
            _session: &Arc<dyn BaseSession>,
        ) -> Result<CondResult, BaseError> {
            if self.tuple_result {
                Ok(CondResult::WithOutputs(true, json!({"output_key": "output_value"})))
            } else {
                Ok(CondResult::Bool(true))
            }
        }
    }

    #[test]
    fn condition_base_class() {
        // test_condition.py:39 test_condition_base_class.
        let (session, state) = mock_session();
        let condition = TestConditionImpl {
            schema: Some(json!("test_input_schema")),
            tuple_result: false,
        };
        assert!(condition.call(session.clone()).expect("call"));
        assert_eq!(state.get_inputs_calls(), vec![json!("test_input_schema")]);

        // No schema -> `get_inputs` is never consulted (`condition.py:21`).
        let (session2, state2) = mock_session();
        let condition = TestConditionImpl {
            schema: None,
            tuple_result: false,
        };
        assert!(condition.call(session2).expect("call"));
        assert!(state2.get_inputs_calls().is_empty());
    }

    #[test]
    fn condition_with_tuple_result() {
        // test_condition.py:62 test_condition_with_tuple_result.
        let (session, state) = mock_session();
        let condition = TestConditionImpl {
            schema: Some(json!("test_input_schema")),
            tuple_result: true,
        };
        assert!(condition.call(session).expect("call"));
        assert_eq!(state.set_outputs_calls(), vec![json!({"output_key": "output_value"})]);
    }

    #[test]
    fn call_commits_the_component_state() {
        // `AtomicNode.atomic_invoke` (atomic_node.py:25) after `_atomic_invoke`.
        let (session, state) = mock_session();
        AlwaysTrue.call(session).expect("call");
        assert_eq!(state.commit_cmp_calls(), 1);
        // `_atomic_invoke` never commits by itself.
        assert!(state.set_outputs_calls().is_empty());
    }

    #[test]
    fn func_condition_invoke_and_trace_info() {
        // test_condition.py:79 / :93.
        let (session, _state) = mock_session();
        let cond = FuncCondition::named("test_func", Arc::new(|| true));
        assert_eq!(
            cond.invoke(&json!({}), &session).expect("invoke"),
            CondResult::Bool(true)
        );
        assert_eq!(cond.trace_info(None), json!("test_func"));

        // An unnamed condition reports the base class's empty label.
        let unnamed = FuncCondition::new(Arc::new(|| false));
        assert_eq!(unnamed.trace_info(None), json!(""));
        assert_eq!(
            unnamed.invoke(&json!({}), &session).expect("invoke"),
            CondResult::Bool(false)
        );
    }

    #[test]
    fn always_true_invoke() {
        // test_condition.py:108 test_always_true_invoke.
        let (session, _state) = mock_session();
        let cond = AlwaysTrue;
        assert_eq!(
            cond.invoke(&json!({}), &session).expect("invoke"),
            CondResult::Bool(true)
        );
        assert_eq!(
            cond.invoke(&json!({"key": "value"}), &session).expect("invoke"),
            CondResult::Bool(true)
        );
        assert_eq!(cond.trace_info(None), json!("True"));
    }

    #[test]
    fn recording_double_reports_what_it_was_asked_for() {
        // Guards the test double itself: the assertions above are only
        // meaningful while `RecordingState` records.
        let (session, state) = mock_session();
        let _ = session.state().get_inputs(&json!("s"));
        assert_eq!(state.get_inputs_calls(), vec![json!("s")]);
    }
}
