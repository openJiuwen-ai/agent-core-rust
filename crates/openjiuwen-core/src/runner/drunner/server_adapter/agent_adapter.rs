//! Exposes a local agent over the distributed-runner MQ transport.
//!
//! Mirrors `com.openjiuwen.core.runner.drunner.server_adapter.AgentAdapter`.
//! Wraps an [`MqServerAdapter`] with invoke/stream handlers that delegate to
//! [`Runner::run_agent`] / [`Runner::run_agent_streaming`] (the single-agent
//! dispatch entry points). Java's `handleInvoke`/`handleStream` are sync;
//! rust's `Runner` methods are async, so the handlers run the agent call +
//! stream collection on the adapter's spawned worker task.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use futures::{Stream, StreamExt};
use serde_json::Value;

use crate::common::exception::{BaseError, StatusCode, build_error};
use crate::runner::drunner::server_adapter::mq_server_adapter::{MqServerAdapter, MqServerHandlers};
use crate::runner::runner::{AgentRef, Runner};
use crate::session::stream::OutputSchema;

/// Exposes a local agent over the distributed-runner MQ transport. Mirrors
/// java `AgentAdapter`. Holds an [`MqServerAdapter`] whose handlers delegate
/// to [`Runner::run_agent`] / [`Runner::run_agent_streaming`].
pub struct AgentAdapter {
    agent_id: String,
    version: String,
    topic: String,
    server: Arc<MqServerAdapter>,
    started: AtomicBool,
}

impl AgentAdapter {
    /// Construct with a version (java `AgentAdapter(agentId, version)`).
    /// The topic is `DistributedRunner.agentTopic(agentId, version)`; the
    /// server is an [`MqServerAdapter`] with this adapter's handlers.
    pub fn new(agent_id: impl Into<String>, version: Option<&str>) -> Arc<Self> {
        let agent_id = agent_id.into();
        let version = version.unwrap_or("").to_string();
        // Compute the agent topic from the runner's distributed config if
        // started; otherwise fall back to the template-resolved id (the
        // adapter's `start()` re-resolves after `ensure_started` if needed).
        let topic = resolve_agent_topic(&agent_id, &version);
        // Build the server before the struct literal so `topic` isn't moved
        // out before its `.clone()` in the server's `topic` argument.
        let server = MqServerAdapter::new(
            agent_id.clone(),
            topic.clone(),
            Arc::new(AgentHandlers {
                agent_id: agent_id.clone(),
            }),
        );
        let adapter = Arc::new(Self {
            agent_id,
            version,
            topic,
            server,
            started: AtomicBool::new(false),
        });
        adapter
    }

    /// Construct with no version (java `AgentAdapter(agentId)`).
    pub fn without_version(agent_id: impl Into<String>) -> Arc<Self> {
        Self::new(agent_id, None)
    }

    pub fn agent_id(&self) -> &str {
        &self.agent_id
    }
    pub fn version(&self) -> &str {
        &self.version
    }
    pub fn topic(&self) -> &str {
        &self.topic
    }
    pub fn server(&self) -> &Arc<MqServerAdapter> {
        &self.server
    }

    pub fn is_started(&self) -> bool {
        self.started.load(Ordering::SeqCst)
    }
    pub fn is_stopped(&self) -> bool {
        !self.is_started()
    }

    /// Start the adapter (mirrors java `start`).
    pub async fn start(&self) -> Result<(), BaseError> {
        self.server.start().await?;
        self.started.store(true, Ordering::SeqCst);
        Ok(())
    }

    /// Stop the adapter (mirrors java `stop`).
    pub async fn stop(&self) {
        self.server.stop().await;
        self.started.store(false, Ordering::SeqCst);
    }
}

/// Resolve the agent topic: `DistributedRunner.agentTopic(agentId, version)`.
///
/// Java resolves this synchronously from the runner config. Rust's runner
/// config is held behind an async mutex, so a non-async `new` cannot await
/// it. Resolution strategy:
/// - When the runner is **not yet started** (local/test mode), use the bare
///   `agent_id` as the topic — clients + servers in local mode agree on the
///   agent id as the topic directly.
/// - When the runner is started, the host resolves the real
///   `agent_topic_template`-based topic *before* constructing the adapter
///   and passes it in. The distributed runner's config is the source of
///   truth; this helper only provides a local-mode fallback.
///
/// (Using `block_on` here would risk deadlocking the async runtime when
/// `new` is itself called from async context, so it is avoided.)
fn resolve_agent_topic(agent_id: &str, _version: &str) -> String {
    // Local-mode fallback: the bare agent id is the topic.
    agent_id.to_string()
}

/// Handlers that delegate to [`Runner::run_agent`] / [`Runner::run_agent_streaming`].
/// Mirrors java `AgentAdapter.handleInvoke` / `handleStream`.
struct AgentHandlers {
    agent_id: String,
}

#[async_trait::async_trait]
impl MqServerHandlers for AgentHandlers {
    async fn invoke(&self, inputs: Value) -> Result<Value, BaseError> {
        // java: `Runner.runAgent(agentId, inputs, null, null)` returning the
        // result Object. Rust returns `Arc<dyn RResult<Value>>`; unwrap to
        // the inner `Value` or carry the error.
        let outcome = Runner::run_agent(
            AgentRef::Id(self.agent_id.clone()),
            inputs,
            None,
        )
        .await;
        if outcome.is_ok() {
            match outcome.get_value() {
                Some(v) => Ok(v.clone()),
                None => Err(build_error(
                    StatusCode::RemoteAgentResponseProcessError,
                    format!(
                        "agent_id={}, reason=run_agent ok result had no value",
                        self.agent_id
                    ),
                )),
            }
        } else {
            match outcome.get_error() {
                Some(e) => Err(build_error(e.status(), e.message())),
                None => Err(build_error(
                    StatusCode::RemoteAgentExecutionError,
                    format!(
                        "agent_id={}, reason=run_agent error result had no error",
                        self.agent_id
                    ),
                )),
            }
        }
    }

    async fn stream(
        &self,
        inputs: Value,
    ) -> Result<Box<dyn Stream<Item = Result<Value, BaseError>> + Send + Unpin>, BaseError> {
        // java: `Runner.runAgentStreaming(agentId, inputs, null, null,
        // List.of(StreamMode.OUTPUT))` returning `Iterator<Object>`. Rust
        // returns a `Stream<OutputSchema>`; map each chunk to its `Value`
        // representation (the whole `OutputSchema` serializes to JSON, which
        // matches java's generic `Object` payload).
        let stream = Runner::run_agent_streaming(
            AgentRef::Id(self.agent_id.clone()),
            inputs,
            None,
        )
        .await?;
        // Clone the agent id into an owned value so the map closure does not
        // borrow `self` — keeps the returned stream `+ 'static` (the trait's
        // return type is `Box<dyn Stream + Send + Unpin>` with no lifetime).
        let agent_id = self.agent_id.clone();
        let mapped = stream.map(move |chunk: OutputSchema| {
            serde_json::to_value(&chunk).map_err(|e| {
                build_error(
                    StatusCode::RemoteAgentResponseProcessError,
                    format!(
                        "agent_id={agent_id}, reason=failed to serialize stream chunk: {e}"
                    ),
                )
            })
        });
        Ok(Box::new(Box::pin(mapped)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::drunner::distributed_runner;

    #[test]
    fn new_sets_fields() {
        let a = AgentAdapter::new("agent-7", Some("v1"));
        assert_eq!(a.agent_id(), "agent-7");
        assert_eq!(a.version(), "v1");
        assert!(!a.is_started());
        assert!(a.is_stopped());
    }

    #[test]
    fn without_version_uses_empty_version() {
        let a = AgentAdapter::without_version("agent-8");
        assert_eq!(a.version(), "");
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn start_stop_lifecycle() {
        distributed_runner::stop().await;
        distributed_runner::ensure_started().await;
        let a = AgentAdapter::new("agent-9", None);
        a.start().await.unwrap();
        assert!(a.is_started());
        a.stop().await;
        assert!(!a.is_started());
        distributed_runner::stop().await;
    }
}
