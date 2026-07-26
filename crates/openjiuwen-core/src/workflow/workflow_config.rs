//! Opaque workflow config (Java `com.openjiuwen.core.workflow.WorkflowConfig`).
//!
//! Holds a `WorkflowSpec` and the max sub-workflow nesting depth (clamped to
//! `[0, 10]`, default 5). The session/runner layer holds this opaquely; the
//! engine that consumes it stays Java.

use serde_json::Value;

use crate::workflow::workflow_spec::WorkflowSpec;

/// Opaque workflow config (Java `WorkflowConfig`). Holds a `WorkflowSpec` and
/// the max sub-workflow nesting depth (clamped to `[0, 10]`, default 5).
#[derive(Debug, Clone)]
pub struct WorkflowConfig {
    card: Option<Value>,
    spec: WorkflowSpec,
    workflow_max_nesting_depth: i32,
}

impl Default for WorkflowConfig {
    fn default() -> Self {
        Self {
            card: None,
            spec: WorkflowSpec::new(),
            workflow_max_nesting_depth: 5,
        }
    }
}

impl WorkflowConfig {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn with_card(card: Value) -> Self {
        Self {
            card: Some(card),
            ..Self::default()
        }
    }
    pub fn card(&self) -> Option<&Value> {
        self.card.as_ref()
    }
    pub fn set_card(&mut self, card: Value) {
        self.card = Some(card);
    }
    pub fn spec(&self) -> &WorkflowSpec {
        &self.spec
    }
    pub fn spec_mut(&mut self) -> &mut WorkflowSpec {
        &mut self.spec
    }
    pub fn set_spec(&mut self, spec: WorkflowSpec) {
        self.spec = spec;
    }
    pub fn workflow_max_nesting_depth(&self) -> i32 {
        self.workflow_max_nesting_depth
    }
    /// Clamp to `[0, 10]` (Java parity).
    pub fn set_workflow_max_nesting_depth(&mut self, depth: i32) {
        self.workflow_max_nesting_depth = depth.clamp(0, 10);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workflow_config_clamps_nesting_depth() {
        let mut cfg = WorkflowConfig::new();
        assert_eq!(cfg.workflow_max_nesting_depth(), 5);
        cfg.set_workflow_max_nesting_depth(-1);
        assert_eq!(cfg.workflow_max_nesting_depth(), 0);
        cfg.set_workflow_max_nesting_depth(99);
        assert_eq!(cfg.workflow_max_nesting_depth(), 10);
        cfg.set_workflow_max_nesting_depth(7);
        assert_eq!(cfg.workflow_max_nesting_depth(), 7);
    }
}
