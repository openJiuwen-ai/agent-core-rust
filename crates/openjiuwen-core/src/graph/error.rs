//! Graph engine control-flow error model.
//!
//! Ported from Python `openjiuwen.core.graph.pregel.base` (`Interrupt` /
//! `GraphInterrupt`) plus the engine's own error unification.
//!
//! # Python → Rust mapping
//!
//! Python uses **exceptions as control flow** in three shapes that Rust cannot
//! keep apart with a single type:
//!
//! | Python | Shape | Rust |
//! |---|---|---|
//! | `Interrupt(value)` | value wrapper | [`Interrupt`] |
//! | `GraphInterrupt(value)` | `BaseException` carrier; `.value` is `Interrupt \| tuple[Interrupt, ...]` | [`GraphInterrupt`] (interaction-layer signal) **and** [`GraphError::Interrupt`] (engine error) |
//! | `RecursionError` | engine guard | [`GraphError::RecursionLimit`] |
//! | `asyncio.CancelledError` | cancellation | [`GraphError::Cancelled`] |
//! | anything else | propagated | [`GraphError::Execution`] |
//!
//! ## Why two interrupt types
//!
//! - [`GraphInterrupt`] is the **interaction-layer signal** (session side): it is
//!   raised and carried by `session::interaction`, `session::node_session_api`,
//!   and `session::tracer` to mean "this node asked for input". It mirrors
//!   Python's exception type 1:1 and is kept type-distinct so those layers can
//!   `match` without downcasting.
//! - [`GraphError::Interrupt`] is the **engine's** error variant. It carries
//!   `Vec<Interrupt>` — matching Python's `Interrupt | tuple[Interrupt, ...]`,
//!   i.e. **multiple** concurrent interrupts. The Java port collapsed this to a
//!   single `Interrupt`, losing information when two nodes in one super-step both
//!   interrupt; the `Vec` is deliberate.
//!
//! The engine converts a caught [`GraphInterrupt`] into
//! `GraphError::Interrupt(vec![..])` at the node boundary (see
//! [`GraphError::from_interrupt`]).
//!
//! ## Recovering a signal that was flattened into a `BaseError`
//!
//! The component layer's ability methods return `Result<_, BaseError>` (the C14
//! signature — see `workflow::components`), so an interrupt raised *inside* an
//! ability cannot be named by its return type. Two carriers therefore ride an
//! error's `source()` chain, and [`From<BaseError> for GraphError`] walks it to
//! lift the signal back onto [`GraphError::Interrupt`]:
//!
//! | Carrier | Producer | Shape |
//! |---|---|---|
//! | [`GraphInterrupt`] | `NodeSessionApi::interact` / `user_latest_input` | single value (Python's `GraphInterrupt.value`) |
//! | [`InterruptCause`] | [`GraphError::into_base_error`] | the full `Vec<Interrupt>` of one super-step |
//!
//! This is what makes a component's `session.interact` suspend the graph
//! instead of degrading into an execution error.

use std::fmt;

use serde_json::Value;

use crate::common::exception::BaseError;

// ---- Interrupt (value wrapper) ----

/// Thin wrapper around an arbitrary interrupt value (Python `Interrupt`).
#[derive(Debug, Clone, PartialEq)]
pub struct Interrupt(pub Value);

impl Interrupt {
    pub fn new(value: Value) -> Self {
        Self(value)
    }
    pub fn value(&self) -> &Value {
        &self.0
    }
    pub fn into_value(self) -> Value {
        self.0
    }
}

impl fmt::Display for Interrupt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Interrupt{{value={}}}", self.0)
    }
}

// ---- GraphInterrupt (interaction-layer signal) ----

/// Interaction-layer interrupt signal (Python `GraphInterrupt`).
///
/// Unlike the engine's [`GraphError`], this is the *session-side* carrier: the
/// interaction layer produces it, and the graph engine catches it and converts
/// it into [`GraphError::Interrupt`]. It keeps an optional payload because Python
/// allows `GraphInterrupt()` with no value.
#[derive(Debug, Clone, PartialEq)]
pub struct GraphInterrupt {
    value: Option<Interrupt>,
}

impl GraphInterrupt {
    pub fn new() -> Self {
        Self { value: None }
    }
    pub fn with_value(value: Interrupt) -> Self {
        Self { value: Some(value) }
    }
    /// The carried interrupt, if any (Python `GraphInterrupt.value`).
    pub fn value(&self) -> Option<&Interrupt> {
        self.value.as_ref()
    }
    pub fn into_value(self) -> Option<Interrupt> {
        self.value
    }
}

impl Default for GraphInterrupt {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Display for GraphInterrupt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.value {
            Some(v) => write!(f, "{v}"),
            None => write!(f, "GraphInterrupt"),
        }
    }
}

impl std::error::Error for GraphInterrupt {}

// ---- GraphError (engine control-flow error) ----

/// The graph engine's unified control-flow error.
///
/// Replaces Python's mix of exceptions-as-control-flow (`GraphInterrupt`,
/// `RecursionError`, `CancelledError`) with one `Result`-friendly enum. The
/// engine never panics for these — callers `match` on the variant.
#[derive(Debug)]
pub enum GraphError {
    /// One or more concurrent interrupts.
    ///
    /// Python: `GraphInterrupt.value` is `Interrupt | tuple[Interrupt, ...]`.
    /// Java collapsed it to a single `Interrupt` — which cannot express
    /// concurrent interrupts; this `Vec` restores the upstream shape.
    Interrupt(Vec<Interrupt>),
    /// Cooperative cancellation (Python `asyncio.CancelledError`).
    Cancelled,
    /// Super-step budget exhausted (Python `RecursionError`).
    RecursionLimit { current: usize, max: usize },
    /// Any other failure (Python: a propagated non-control-flow exception).
    Execution(BaseError),
}

impl GraphError {
    /// Build an interrupt error from a single interaction-layer signal
    /// (the node-boundary conversion path).
    pub fn from_interrupt(gi: GraphInterrupt) -> Self {
        match gi.into_value() {
            Some(v) => GraphError::Interrupt(vec![v]),
            // A valueless GraphInterrupt still counts as an interrupt; Python
            // carries `None` through `TASK_STATUS_INTERRUPT`.
            None => GraphError::Interrupt(vec![Interrupt::new(Value::Null)]),
        }
    }

    /// Whether this error is a control-flow interrupt (not a real failure).
    pub fn is_interrupt(&self) -> bool {
        matches!(self, GraphError::Interrupt(_))
    }

    /// Carry this error across a `Result<_, BaseError>` boundary so it can be
    /// re-raised from a component ability (Python's `except GraphInterrupt:
    /// raise` re-raises the *same* exception object).
    ///
    /// The round trip is closed by [`From<BaseError> for GraphError`]: the
    /// `Interrupt` variant rides as the error's **source** in an
    /// [`InterruptCause`], exactly as `NodeSessionApi::interact` rides a
    /// [`GraphInterrupt`]. `Execution` unwraps to its own `BaseError` (the
    /// ability signature is where Python's `except BaseError: raise` lands);
    /// the remaining control-flow variants have no Python twin on this path and
    /// render as a plain error, so a caller that needs them keeps matching on
    /// the `GraphError` instead (see `LoopComponent::invoke`).
    pub fn into_base_error(self) -> BaseError {
        match self {
            GraphError::Execution(inner) => inner,
            GraphError::Interrupt(values) => {
                let message = format!("GraphInterrupt({} value(s))", values.len());
                crate::common::exception::build_error_with_cause(
                    crate::common::exception::StatusCode::CompSessionInteractError,
                    message,
                    InterruptCause(values),
                )
            }
            other => crate::common::exception::build_error(
                crate::common::exception::StatusCode::Error,
                other.to_string(),
            ),
        }
    }
}

/// Source-carried interrupt for a `GraphError` → `BaseError` → `GraphError`
/// round trip (see [`GraphError::into_base_error`]).
///
/// Holds the full `Vec` — unlike [`GraphInterrupt`], which mirrors Python's
/// single-valued `GraphInterrupt.value` — so a super-step that interrupted two
/// nodes in parallel survives an ability boundary that can only carry a
/// `BaseError`.
#[derive(Debug, Clone, PartialEq)]
pub struct InterruptCause(pub Vec<Interrupt>);

impl fmt::Display for InterruptCause {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "GraphInterrupt({} value(s))", self.0.len())
    }
}

impl std::error::Error for InterruptCause {}

impl fmt::Display for GraphError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GraphError::Interrupt(vs) => {
                write!(f, "GraphInterrupt({} value(s))", vs.len())
            }
            GraphError::Cancelled => write!(f, "Cancelled"),
            GraphError::RecursionLimit { current, max } => {
                write!(f, "Recursion limit of {max} reached at step {current}")
            }
            GraphError::Execution(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for GraphError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            GraphError::Execution(e) => Some(e),
            _ => None,
        }
    }
}

impl From<BaseError> for GraphError {
    /// `BaseError` → `GraphError`, restoring a **flattened interrupt**.
    ///
    /// Python keeps `GraphInterrupt` on a *separate* exception hierarchy from
    /// `BaseError`, so `except GraphInterrupt: raise` (vertex.py:206-212) sees
    /// the raw signal. Rust's `ComponentExecutable` ability methods return
    /// `Result<_, BaseError>` (the C14 signature), so `NodeSessionApi::interact`
    /// rides the interrupt as that error's **source**
    /// (`From<&NodeSessionInteractError> for BaseError`, node_session_api.rs:101);
    /// this conversion walks the source chain and lifts it back onto the
    /// engine's typed interrupt channel — the "node boundary" conversion the
    /// module doc describes.
    ///
    /// Without this, a component that asks for user input stops at the ability
    /// boundary as its own `COMP_SESSION_INTERACT_ERROR` instead of suspending
    /// the graph (the C14 gap that `loop_comp.rs` / `questioner_comp.rs`
    /// documented).
    fn from(e: BaseError) -> Self {
        if let Some(err) = source_interrupt(&e) {
            return err;
        }
        GraphError::Execution(e)
    }
}

/// Walk an error's `source()` chain for an interrupt flattened into it (see
/// [`From<BaseError> for GraphError`]), returning the engine error it stands
/// for. Two carriers exist: [`GraphInterrupt`], which
/// `NodeSessionApi::interact` / `user_latest_input` ride as the source, and
/// [`InterruptCause`], which [`GraphError::into_base_error`] uses for a
/// re-raise from inside a component ability. Every other
/// `build_error_with_cause` call site carries a non-interrupt cause, so the walk
/// returns `None` and the error stays an `Execution`.
fn source_interrupt(err: &(dyn std::error::Error + 'static)) -> Option<GraphError> {
    let mut current = err.source();
    while let Some(source) = current {
        if let Some(gi) = source.downcast_ref::<GraphInterrupt>() {
            return Some(GraphError::from_interrupt(gi.clone()));
        }
        if let Some(cause) = source.downcast_ref::<InterruptCause>() {
            return Some(GraphError::Interrupt(cause.0.clone()));
        }
        current = source.source();
    }
    None
}

impl From<GraphInterrupt> for GraphError {
    fn from(gi: GraphInterrupt) -> Self {
        GraphError::from_interrupt(gi)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::exception::{build_error, StatusCode};
    use serde_json::json;

    #[test]
    fn interrupt_display_and_value() {
        let i = Interrupt::new(json!({"step": 3}));
        assert_eq!(i.value()["step"], json!(3));
        assert!(format!("{i}").contains("Interrupt"));
        assert_eq!(i.into_value(), json!({"step": 3}));
    }

    #[test]
    fn graph_interrupt_display_and_value() {
        let gi = GraphInterrupt::new();
        assert!(gi.value().is_none());
        assert_eq!(format!("{gi}"), "GraphInterrupt");

        let gi2 = GraphInterrupt::with_value(Interrupt::new(json!({"step": 3})));
        let v = gi2.value().expect("value present");
        assert_eq!(v.value()["step"], json!(3));
        assert!(format!("{gi2}").contains("Interrupt"));
    }

    #[test]
    fn graph_error_interrupt_carries_multiple() {
        // Python `tuple[Interrupt, ...]` — the engine must be able to carry more
        // than one interrupt (Java lost this).
        let err = GraphError::Interrupt(vec![
            Interrupt::new(json!({"a": 1})),
            Interrupt::new(json!({"b": 2})),
        ]);
        match err {
            GraphError::Interrupt(vs) => {
                assert_eq!(vs.len(), 2);
                assert_eq!(vs[0].value()["a"], json!(1));
                assert_eq!(vs[1].value()["b"], json!(2));
            }
            _ => panic!("expected Interrupt"),
        }
    }

    #[test]
    fn from_interrupt_preserves_value_and_none() {
        let with_val = GraphError::from_interrupt(GraphInterrupt::with_value(Interrupt::new(json!(7))));
        match with_val {
            GraphError::Interrupt(vs) => assert_eq!(vs, vec![Interrupt::new(json!(7))]),
            _ => panic!("expected Interrupt"),
        }

        // valueless still counts as an interrupt (payload null, Python parity)
        let empty = GraphError::from_interrupt(GraphInterrupt::new());
        match empty {
            GraphError::Interrupt(vs) => {
                assert_eq!(vs.len(), 1);
                assert_eq!(vs[0].value(), &Value::Null);
            }
            _ => panic!("expected Interrupt"),
        }
    }

    #[test]
    fn is_interrupt_only_for_interrupt_variant() {
        assert!(GraphError::Interrupt(vec![]).is_interrupt());
        assert!(!GraphError::Cancelled.is_interrupt());
        assert!(!GraphError::RecursionLimit { current: 1, max: 1 }.is_interrupt());
        assert!(!GraphError::from(build_error(StatusCode::Error, "boom")).is_interrupt());
    }

    #[test]
    fn recursion_limit_display_matches_python_message() {
        let e = GraphError::RecursionLimit { current: 3, max: 10 };
        assert_eq!(
            format!("{e}"),
            "Recursion limit of 10 reached at step 3"
        );
    }

    #[test]
    fn execution_wraps_base_error_as_source() {
        let be = build_error(StatusCode::GraphVertexExecutionError, "vertex failed");
        let e = GraphError::from(be);
        match &e {
            GraphError::Execution(inner) => assert!(inner.message().contains("vertex failed")),
            _ => panic!("expected Execution"),
        }
        assert!(std::error::Error::source(&e).is_some());
    }

    #[test]
    fn from_base_error_lifts_a_flattened_interrupt() {
        // The shape `From<&NodeSessionInteractError> for BaseError` produces for
        // `NodeSessionInteractError::Interrupt` (node_session_api.rs:101) — the
        // `GraphInterrupt` rides as the cause of a `COMP_SESSION_INTERACT_ERROR`.
        let gi = GraphInterrupt::with_value(Interrupt::new(json!({
            "type": "interaction",
            "index": 0,
            "payload": {"node_id": "a", "value": "Please enter"},
        })));
        let be = crate::common::exception::build_error_with_cause(
            StatusCode::CompSessionInteractError,
            gi.to_string(),
            gi,
        );
        match GraphError::from(be) {
            GraphError::Interrupt(vs) => {
                assert_eq!(vs.len(), 1);
                assert_eq!(vs[0].value()["payload"]["node_id"], json!("a"));
            }
            other => panic!("expected Interrupt, got {other:?}"),
        }
    }

    #[test]
    fn from_base_error_lifts_a_valueless_flattened_interrupt() {
        // `user_latest_input` with nothing queued raises a valueless
        // `GraphInterrupt`; Python still carries it as `TASK_STATUS_INTERRUPT`.
        let be = crate::common::exception::build_error_with_cause(
            StatusCode::CompSessionInteractError,
            "no input",
            GraphInterrupt::new(),
        );
        match GraphError::from(be) {
            GraphError::Interrupt(vs) => {
                assert_eq!(vs, vec![Interrupt::new(Value::Null)]);
            }
            other => panic!("expected Interrupt, got {other:?}"),
        }
    }

    #[test]
    fn interrupt_round_trips_through_the_base_error_carrier() {
        // Python's `except GraphInterrupt: raise` re-raises the same exception
        // through a component ability; the Rust ability signature is
        // `Result<_, BaseError>`, so `into_base_error` carries it and
        // `GraphError::from` lifts it back out — both values of a two-node
        // super-step included.
        let original = GraphError::Interrupt(vec![
            Interrupt::new(json!({"node": "a"})),
            Interrupt::new(json!({"node": "b"})),
        ]);
        match GraphError::from(original.into_base_error()) {
            GraphError::Interrupt(vs) => {
                assert_eq!(vs.len(), 2);
                assert_eq!(vs[0].value()["node"], json!("a"));
                assert_eq!(vs[1].value()["node"], json!("b"));
            }
            other => panic!("expected Interrupt, got {other:?}"),
        }
    }

    #[test]
    fn execution_round_trips_through_the_base_error_carrier_unwrapped() {
        // The carrier is only for control flow: an `Execution` hands back the
        // original `BaseError` untouched (Python's `except BaseError: raise`).
        let be = build_error(StatusCode::Error, "component failed");
        let back = GraphError::Execution(be).into_base_error();
        assert_eq!(back.status(), StatusCode::Error);
        assert_eq!(back.message(), "component failed");
    }

    #[test]
    fn from_base_error_keeps_a_non_interrupt_cause_as_execution() {
        // The other `build_error_with_cause` call sites (security, model
        // clients, duplex agent) carry plain `io::Error`-style causes; the walk
        // must leave them alone.
        let be = crate::common::exception::build_error_with_cause(
            StatusCode::Error,
            "wrapper",
            std::io::Error::new(std::io::ErrorKind::Other, "inner"),
        );
        match GraphError::from(be) {
            GraphError::Execution(inner) => assert_eq!(inner.message(), "wrapper"),
            other => panic!("expected Execution, got {other:?}"),
        }
    }
}
