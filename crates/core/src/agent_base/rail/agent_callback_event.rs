//! 回调事件枚举（`AgentCallbackEvent`）。

use serde::{Deserialize, Serialize};

// ---------------------------------------------------------------------------
// Callback events
// ---------------------------------------------------------------------------

/// Agent callback event types for lifecycle hooks.
///
/// Mirrors Java `AgentCallbackEvent`. The two `TaskIteration` variants here
/// are present in the existing rust enum (kept for forward compat with the
/// runner/task-scheduler loop) but have NO base hook method on `AgentRail`
/// (Java has only 8 hooks) — firing them is a no-op on the trait.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AgentCallbackEvent {
    BeforeInvoke,
    AfterInvoke,
    BeforeModelCall,
    AfterModelCall,
    OnModelException,
    BeforeToolCall,
    AfterToolCall,
    OnToolException,
    /// Extra (no `AgentRail` hook): before a task-iteration step.
    BeforeTaskIteration,
    /// Extra (no `AgentRail` hook): after a task-iteration step.
    AfterTaskIteration,
    /// The invocation result is final, after all result-overriding callbacks.
    InvokeCompleted,
}
