//! Graph-interrupt control-flow signal.
//!
//! Ported from `com.openjiuwen.core.graph.pregel.{Interrupt, GraphInterrupt}`.
//! `GraphInterrupt extends Exception` (checked) in Java, raised by the
//! interaction layer to suspend graph execution (see `session::interaction`).
//! Rust has no checked exceptions, so callers return `Err(GraphInterrupt)`
//! directly — no `GraphInterruptRuntimeWrapper` is needed (the wrapper existed
//! only to smuggle a checked exception past Java's control flow).

use std::fmt;

use serde_json::Value;

// ---- Interrupt / GraphInterrupt ----

/// Thin wrapper around an arbitrary value (Java `Interrupt(Object)`).
#[derive(Debug, Clone)]
pub struct Interrupt(pub Value);

impl Interrupt {
    pub fn new(value: Value) -> Self {
        Self(value)
    }
    pub fn value(&self) -> &Value {
        &self.0
    }
}

impl fmt::Display for Interrupt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Interrupt{{value={}}}", self.0)
    }
}

/// Graph-interrupt error (Java `GraphInterrupt extends Exception`, checked).
/// Wraps an optional `Interrupt` value; raised by the interaction layer to
/// suspend graph execution (see `session::interaction`).
#[derive(Debug, Clone)]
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
    pub fn value(&self) -> Option<&Interrupt> {
        self.value.as_ref()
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
    use serde_json::json;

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
}
