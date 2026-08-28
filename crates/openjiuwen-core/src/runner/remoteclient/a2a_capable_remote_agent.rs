//! A2A-capable remote-agent facade trait.
//!
//! Mirrors Java `com.openjiuwen.core.runner.drunner.remoteclient.A2aCapableRemoteAgent`.

use std::collections::HashMap;

use crate::common::exception::BaseError;

use super::{RemoteInvokeResult, RemoteStreamFrame};

/// Capability trait for agents that can be driven over A2A.
///
/// Mirrors Java `A2aCapableRemoteAgent`: getAgentId / isStreamingEnabled /
/// invoke / invokeStreaming(inputs, Consumer) / cancelRemoteTask / stop.
///
/// The streaming variant uses a channel sender as the `Consumer` analogue.
/// Default implementation: [`super::StreamingRemoteAgent`].
#[async_trait::async_trait]
pub trait A2aCapableRemoteAgent: Send + Sync {
    fn agent_id(&self) -> &str;

    fn is_streaming_enabled(&self) -> bool;

    async fn invoke(
        &self,
        inputs: HashMap<String, serde_json::Value>,
    ) -> Result<RemoteInvokeResult, BaseError>;

    /// Stream frames to `sink` until done/error. Returns the final result map.
    async fn invoke_streaming(
        &self,
        inputs: HashMap<String, serde_json::Value>,
        sink: futures::channel::mpsc::Sender<RemoteStreamFrame>,
    ) -> Result<RemoteInvokeResult, BaseError>;

    /// Cancel a remote task by id. Mirrors Java
    /// `A2aCapableRemoteAgent.cancelRemoteTask(String taskId)`.
    async fn cancel_remote_task(&self, task_id: &str) -> Result<(), BaseError>;
    async fn stop(&self) -> Result<(), BaseError>;
}
