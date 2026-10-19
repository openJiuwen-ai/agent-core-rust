//! Stable harness assembly inputs.

use crate::runtime::HarnessRailFactory;
use crate::subagents::ModelCallBudget;
use std::sync::Arc;

/// Per-binding extensions. These never widen the execution context's authority.
#[derive(Clone, Default)]
pub struct HarnessBindOptions {
    pub rails: Vec<Arc<dyn HarnessRailFactory>>,
    pub model_budget: Option<ModelCallBudget>,
}

impl HarnessBindOptions {
    pub fn with_rail(mut self, rail: Arc<dyn HarnessRailFactory>) -> Self {
        self.rails.push(rail);
        self
    }

    pub fn with_model_budget(mut self, budget: ModelCallBudget) -> Self {
        self.model_budget = Some(budget);
        self
    }
}
