//! A2A-capable remote-agent facade trait.
//!
//! Mirrors Java `com.openjiuwen.core.runner.drunner.remoteclient.A2aCapableRemoteAgent`.
//!
//! Current layering: orchestration AND transport live in Rust
//! ([`super::StreamingRemoteAgent`] over the pure-Rust [`super::A2aRemoteClient`]);
//! the JNI bridge keeps Java to a thin data pipe — per-invoke endpoint
//! resolution (`agentCardResolver` reads thread-local Java session state) + the
//! transport config template. Agent discovery stays on the Java registry side;
//! the JNI host mirrors each constructed facade into
//! [`super::remote_agent_registry`] so the direct-dispatch path
//! (`Ability::Agent` → `remote_a2a_tool_executor`) can drive it from rust
//! core. Sinking `ResourceMgr` remote-agent registration into Rust is a later
//! cut.

use std::collections::HashMap;

use crate::common::exception::BaseError;

use super::{RemoteInvokeResult, RemoteStreamFrame};

/// Capability trait for agents that can be driven over A2A.
///
/// Mirrors Java `A2aCapableRemoteAgent`: getAgentId / isStreamingEnabled /
/// invoke(inputs, timeoutSeconds) / invokeStreaming(inputs, Consumer) /
/// cancelRemoteTask(taskId) / stop. Java's static `streaming(...)` factory has
/// no Rust analogue inside the trait — the host (JNI bridge) constructs
/// [`super::StreamingRemoteAgent`] over a wrapped client, mirroring the factory.
///
/// The streaming variant uses a channel sender as the `Consumer` analogue.
/// Default implementation: [`super::StreamingRemoteAgent`].
#[async_trait::async_trait]
pub trait A2aCapableRemoteAgent: Send + Sync {
    fn agent_id(&self) -> &str;

    fn is_streaming_enabled(&self) -> bool;

    /// Invoke the remote agent. `timeout_seconds` mirrors Java
    /// `invoke(Map, Double timeoutSeconds)`; `0.0` (Java `null`) selects the
    /// client's default timeout.
    async fn invoke(
        &self,
        inputs: HashMap<String, serde_json::Value>,
        timeout_seconds: f64,
    ) -> Result<RemoteInvokeResult, BaseError>;

    /// Stream frames to `sink` until done/error. Returns the final result map.
    async fn invoke_streaming(
        &self,
        inputs: HashMap<String, serde_json::Value>,
        sink: futures::channel::mpsc::Sender<RemoteStreamFrame>,
    ) -> Result<RemoteInvokeResult, BaseError>;

    /// Cancel a remote task by id. Mirrors Java
    /// `A2aCapableRemoteAgent.cancelRemoteTask(String taskId)` returning a
    /// boolean: `Ok(true)` when the cancellation was accepted, `Ok(false)` for
    /// a blank/unknown task id.
    async fn cancel_remote_task(&self, task_id: &str) -> Result<bool, BaseError>;
    async fn stop(&self) -> Result<(), BaseError>;
}
