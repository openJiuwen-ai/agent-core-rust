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
}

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
    fn from(e: BaseError) -> Self {
        GraphError::Execution(e)
    }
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
}
