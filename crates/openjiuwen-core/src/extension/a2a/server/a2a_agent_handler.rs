//! Extension point for executing a local agent behind an A2A server — mirrors
//! Java `com.openjiuwen.extensions.a2a.server.A2aAgentHandler`.
//!
//! Java declares this as an interface implemented by `RunnerA2aAgentHandler`
//! and consumed by `OpenJiuwenA2aAgentExecutor`; rust declares it as a trait
//! so the executor/handler split stays visible even though the rust executor
//! currently drives the registries through `drive_agent` directly.

use std::time::Duration;

use async_trait::async_trait;
use serde_json::Value;
use tokio::sync::mpsc;

use crate::common::exception::BaseError;
use crate::extension::a2a::server::runner_a2a_agent_handler::RunnerA2aAgentHandler;
use crate::extension::a2a::server::{A2AError, A2aRequestContext, StreamResponse};

/// Mirrors Java `A2aAgentHandler`.
///
/// Rust adaptations over the Java signature surface:
/// - `invoke`/`stream` are async (the Java blocking `Runner.runAgent` has no
///   rust twin; the rust path is streaming-only)
/// - `stream` emits A2A wire [`StreamResponse`]s into `tx` instead of
///   returning an `Iterator<Map>` — Java returns raw events and maps them in
///   `OpenJiuwenA2aAgentExecutor.processStreaming`; rust maps directly in the
///   drive loop (`drive_duplex_react_agent`)
/// - `awaitDeferredHandoff(taskId, timeout, unit)` becomes `Duration` +
///   `Option<Value>` instead of `null`
#[async_trait]
pub trait A2aAgentHandler: Send + Sync {
    /// Agent name used to build the published AgentCard.
    fn get_agent_name(&self) -> String;

    /// Agent description used to build the published AgentCard.
    fn get_agent_description(&self) -> String;

    /// Blocking invocation (Java) — rust drives the stream to completion and
    /// returns the terminal payload.
    async fn invoke(&self, inputs: Value, context: &A2aRequestContext) -> Result<Value, BaseError>;

    /// Streaming invocation.
    async fn stream(
        &self,
        inputs: Value,
        context: &A2aRequestContext,
        tx: mpsc::Sender<Result<StreamResponse, A2AError>>,
    ) -> Result<(), BaseError>;

    /// Cancel an in-flight task.
    fn cancel(&self, task_id: &str);

    /// Whether a deferred handoff settle is registered for this A2A task id.
    /// Default mirrors the Java no-op (`return false`).
    fn has_pending_deferred_handoff(&self, a2a_task_id: &str) -> bool {
        let _ = a2a_task_id;
        false
    }

    /// Wait for a deferred handoff settle payload (or timeout / empty).
    /// Default mirrors the Java no-op (`return null`).
    async fn await_deferred_handoff(
        &self,
        a2a_task_id: &str,
        timeout: Duration,
    ) -> Option<Value> {
        let _ = (a2a_task_id, timeout);
        None
    }

    /// Re-arm a pending deferred handoff after publishing mid-flight
    /// `delegation_progress` so a later terminal settle can still arrive.
    /// Default mirrors the Java no-op.
    fn rearm_deferred_handoff(&self, a2a_task_id: &str) {
        let _ = a2a_task_id;
    }

    /// Default handler that dispatches through the duplex registry drive —
    /// mirrors Java `A2aAgentHandler.runner(agentId)`.
    fn runner(agent_id: impl Into<String>) -> RunnerA2aAgentHandler {
        RunnerA2aAgentHandler::new(agent_id)
    }
}
