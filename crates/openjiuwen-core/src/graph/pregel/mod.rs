//! Pregel BSP execution engine.
//!
//! Ported from Python `openjiuwen.core.graph.pregel` (v0.1.19). The sub-module
//! split follows the upstream package layout:
//!
//! - [`constants`] — sentinel names, status keys, namespace keys.
//! - [`config`] — `PregelConfig` (Python's `PregelConfig` + `InnerPregelConfig`).
//!
//! ## Migration notes
//!
//! `Interrupt` / `GraphInterrupt` currently live here (moved verbatim from the
//! former `graph/pregel.rs`). They will be folded into `graph::GraphError::Interrupt(Vec<Interrupt>)`
//! when [`crate::graph::error`] lands — the Python source carries
//! `Interrupt | tuple[Interrupt, ...]`, i.e. **multiple** interrupts, which the
//! Java port collapsed to one. The `Vec` shape is deliberate.
//!
//! The remaining sub-modules (channels / router / builder / task / engine) land
//! in subsequent commits; see the porting design doc §11.7.

pub mod config;
pub mod constants;

use std::fmt;

use serde_json::Value;

// ---- Interrupt / GraphInterrupt (temporary home; see module docs) ----

/// Thin wrapper around an arbitrary value (Python `Interrupt`).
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

/// Graph-interrupt error (Python `GraphInterrupt`, a `BaseException` subclass).
///
/// Raised by the interaction layer to suspend graph execution. Rust has no
/// checked exceptions, so callers return `Err(..)` directly — the Java
/// `GraphInterruptRuntimeWrapper` (which existed only to smuggle a checked
/// exception past Java's control flow) has no counterpart here.
///
/// Retained as a standalone type until `graph::GraphError` lands; it will then
/// become `GraphError::Interrupt`.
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
