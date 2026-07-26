//! Legacy task planner contract. Mirrors Java
//! `com.openjiuwen.core.controller.legacy.reasoner.Planner`.
//!
//! Java's `plan` returns `Task` (nullable). Rust returns `Option<Task>` to
//! model the null case (`AgentReasoner::plan` returns `None` when no planner
//! is wired).

use std::sync::Arc;

use async_trait::async_trait;

use crate::controller::legacy::intent_detection_controller::Intent;
use crate::controller::legacy::task::Task;
use crate::session::agent_session::AgentSessionApi;

/// Legacy task planner contract. Mirrors Java `Planner`.
#[async_trait]
pub trait Planner: Send + Sync {
    /// Plan a task for the given intent. Mirrors Java `plan(Intent, Session)`.
    async fn plan(&self, intent: &Intent, session: Arc<AgentSessionApi>) -> Option<Task>;
}
