//! Stable harness runtime facade.

pub use openjiuwen_core::single_agent::runtime::react::{
    ReactAgentFactory, ReactRuntime, ReactRuntimeConfig,
};
pub use openjiuwen_core::single_agent::runtime::*;

use crate::schema::HarnessBindOptions;
use openjiuwen_core::single_agent::react_agent::ReActAgent;
use std::sync::Arc;

pub mod react;

/// Installs one run-local callback/rail on a freshly created native agent.
pub trait HarnessRailFactory: Send + Sync {
    fn install(&self, context: &ToolExecutionContext, agent: &mut ReActAgent) -> Result<()>;
}

/// Binds an immutable execution context to an independently driven runtime.
pub trait HarnessRuntimeFactory: Send + Sync {
    fn bind(
        &self,
        context: ToolExecutionContext,
        options: HarnessBindOptions,
    ) -> Result<Arc<dyn AgentRuntime>>;
}
