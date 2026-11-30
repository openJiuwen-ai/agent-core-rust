//! Interaction-layer interrupt carriers (`Interrupt` / `GraphInterrupt`).
//!
//! Sunk here from `graph::error` (2026-10-08) so that the **session side** —
//! which produces and consumes these values — owns their definition, and
//! `session → graph` stays free of them. The graph engine re-exports both
//! (`graph::error::GraphInterrupt`, `graph::GraphInterrupt`), so every existing
//! graph / workflow path is unchanged.
//!
//! Both types are zero-dependency value types (only `serde_json::Value`), which
//! is what makes the sink a pure move:
//!
//! - [`Interrupt`] mirrors Python `Interrupt(value)` — a thin wrapper.
//! - [`GraphInterrupt`] mirrors Python `GraphInterrupt(value)` — the
//!   interaction-layer signal that `session::node_session_api` returns and the
//!   graph engine catches at the node boundary, converting it into
//!   `GraphError::Interrupt(vec![..])`.
//!
//! The *engine-side* expressions of an interrupt (`GraphError::Interrupt`,
//! `InterruptCause`) stay in [`crate::graph::error`]: those name the engine's
//! control flow, and reaching down to these session-side values from there is an
//! ordinary `L3 → L2` edge.

use std::fmt;

use serde_json::Value;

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

/// Interaction-layer interrupt signal (Python `GraphInterrupt`).
///
/// Unlike the engine's [`crate::graph::GraphError`], this is the *session-side*
/// carrier: the interaction layer produces it, and the graph engine catches it
/// and converts it into `GraphError::Interrupt`. It keeps an optional payload
/// because Python allows `GraphInterrupt()` with no value.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interrupt_display_and_accessors() {
        let i = Interrupt::new(serde_json::json!({ "kind": "input" }));
        assert_eq!(i.value(), &serde_json::json!({ "kind": "input" }));
        assert_eq!(i.to_string(), r#"Interrupt{value={"kind":"input"}}"#);
        assert_eq!(i.clone().into_value(), serde_json::json!({ "kind": "input" }));
    }

    #[test]
    fn graph_interrupt_optional_value() {
        assert_eq!(GraphInterrupt::new().to_string(), "GraphInterrupt");
        assert!(GraphInterrupt::new().value().is_none());

        let g = GraphInterrupt::with_value(Interrupt::new(serde_json::json!(1)));
        assert_eq!(g.to_string(), r#"Interrupt{value=1}"#);
        assert_eq!(g.value().unwrap().value(), &serde_json::json!(1));
        assert_eq!(GraphInterrupt::default(), GraphInterrupt::new());
    }
}
