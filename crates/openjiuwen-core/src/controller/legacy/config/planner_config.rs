//! Config of the Planner component. Mirrors Java
//! `com.openjiuwen.core.controller.legacy.config.PlannerConfig` - an empty
//! marker config (placeholder for future planner configuration).

/// Empty placeholder planner config (Java class body is empty).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PlannerConfig;

impl PlannerConfig {
    pub fn new() -> Self {
        Self
    }
}
