//! Streaming A2A remote-agent facade.
//!
//! Mirrors Java `com.openjiuwen.core.runner.drunner.remoteclient.StreamingRemoteAgent`.

use std::collections::HashMap;
use std::sync::Arc;

use futures::SinkExt;

use crate::common::exception::{build_error, build_error_with_kv, BaseError, StatusCode};

use super::{
    A2aCapableRemoteAgent, ProtocolEnum, RemoteClient, RemoteInvokeResult, RemoteStreamFrame,
};

/// A streaming A2A remote-agent facade.
///
/// Mirrors Java `StreamingRemoteAgent`: holds a [`RemoteClient`], drives
/// `invoke` / `invokeStreaming` / `cancelRemoteTask` / `stop` against it, and
/// translates timeouts / cancellations into [`BaseError`] (mirrors Java
/// `translateRuntime` / `timeoutError` / `cancelledError`).
///
/// The concrete `RemoteClient` is supplied by the host: the JNI bridge wraps
/// the Java `A2ARemoteClient` (which owns the `agentCardResolver`-based
/// dynamic url discovery + the `JniA2aClient` native path) as a
/// `RemoteClient` impl and passes it in, so this struct is agnostic of how
/// the endpoint url is discovered. The `streaming_enabled` flag mirrors
/// Java's `kwargs["streaming"]` resolution.
pub struct StreamingRemoteAgent {
    agent_id: String,
    streaming_enabled: bool,
    client: Arc<dyn RemoteClient>,
}

impl StreamingRemoteAgent {
    /// Build a streaming remote agent over an existing `RemoteClient`.
    pub fn new(agent_id: String, streaming_enabled: bool, client: Arc<dyn RemoteClient>) -> Self {
        Self {
            agent_id,
            streaming_enabled,
            client,
        }
    }

    /// The underlying client (for hosts that need to drive lifecycle directly).
    pub fn client(&self) -> &Arc<dyn RemoteClient> {
        &self.client
    }
}

#[async_trait::async_trait]
impl A2aCapableRemoteAgent for StreamingRemoteAgent {
    fn agent_id(&self) -> &str {
        &self.agent_id
    }

    fn is_streaming_enabled(&self) -> bool {
        self.streaming_enabled
    }

    async fn invoke(
        &self,
        inputs: HashMap<String, serde_json::Value>,
    ) -> Result<RemoteInvokeResult, BaseError> {
        self.client
            .start()
            .await
            .map_err(|e| translate_remote_runtime(&self.agent_id, e, None))?;
        self.client
            .invoke(inputs, 0.0)
            .await
            .map_err(|e| translate_remote_runtime(&self.agent_id, e, None))
    }

    async fn invoke_streaming(
        &self,
        inputs: HashMap<String, serde_json::Value>,
        mut sink: futures::channel::mpsc::Sender<RemoteStreamFrame>,
    ) -> Result<RemoteInvokeResult, BaseError> {
        self.client
            .start()
            .await
            .map_err(|e| translate_remote_runtime(&self.agent_id, e, None))?;
        let frames = self
            .client
            .stream(inputs, 0.0)
            .await
            .map_err(|e| translate_remote_runtime(&self.agent_id, e, None))?;

        // Push each frame to the sink (the JNI bridge forwards it to the Java
        // `Consumer<Map<String,Object>>` analogue). Track the last non-empty
        // payload as the final result, mirroring Java's `invokeStreaming` which
        // returns the merged final result map.
        let mut final_result: RemoteInvokeResult = HashMap::new();
        for frame in frames {
            if let Some(payload) = &frame.payload {
                if let Some(obj) = payload.as_object() {
                    if !obj.is_empty() {
                        final_result = obj.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
                    }
                } else if !payload.is_null() {
                    // Non-object payload: wrap as {"output": payload}.
                    final_result.clear();
                    final_result.insert("output".to_string(), payload.clone());
                }
            }
            if sink.send(frame).await.is_err() {
                // Receiver dropped (e.g. Java consumer short-circuited): stop pushing.
                break;
            }
        }
        Ok(final_result)
    }

    async fn cancel_remote_task(&self, task_id: &str) -> Result<(), BaseError> {
        self.client
            .start()
            .await
            .map_err(|e| translate_remote_runtime(&self.agent_id, e, None))?;
        self.client
            .cancel_task(task_id)
            .await
            .map_err(|e| translate_remote_runtime(&self.agent_id, e, None))?;
        Ok(())
    }

    async fn stop(&self) -> Result<(), BaseError> {
        self.client.stop().await
    }
}

/// Translate a `RemoteClient` runtime error into a `BaseError` mirroring Java's
/// `StreamingRemoteAgent.translateRuntime`: attach the `agent_id` param so the
/// error context survives across the boundary.
fn translate_remote_runtime(agent_id: &str, error: BaseError, _timeout: Option<f64>) -> BaseError {
    let status = error.status();
    let message = error.message().to_string();
    build_error_with_kv(
        status,
        message,
        &[("agent_id", serde_json::Value::String(agent_id.to_string()))],
    )
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

    use futures::StreamExt;

    use super::*;

    /// A mock `RemoteClient` that records lifecycle + returns canned frames.
    struct MockRemoteClient {
        started: AtomicBool,
        stopped: AtomicBool,
        cancel_calls: AtomicU8,
        frames: Vec<RemoteStreamFrame>,
        invoke_result: RemoteInvokeResult,
    }

    impl MockRemoteClient {
        fn new(frames: Vec<RemoteStreamFrame>, invoke_result: RemoteInvokeResult) -> Self {
            Self {
                started: AtomicBool::new(false),
                stopped: AtomicBool::new(false),
                cancel_calls: AtomicU8::new(0),
                frames,
                invoke_result,
            }
        }
    }

    #[async_trait::async_trait]
    impl RemoteClient for MockRemoteClient {
        fn protocol(&self) -> ProtocolEnum {
            ProtocolEnum::A2a
        }
        async fn start(&self) -> Result<(), BaseError> {
            self.started.store(true, Ordering::SeqCst);
            Ok(())
        }
        async fn stop(&self) -> Result<(), BaseError> {
            self.stopped.store(true, Ordering::SeqCst);
            Ok(())
        }
        fn is_started(&self) -> bool {
            self.started.load(Ordering::SeqCst)
        }
        fn is_stopped(&self) -> bool {
            self.stopped.load(Ordering::SeqCst)
        }
        async fn invoke(
            &self,
            _inputs: HashMap<String, serde_json::Value>,
            _timeout: f64,
        ) -> Result<RemoteInvokeResult, BaseError> {
            Ok(self.invoke_result.clone())
        }
        async fn stream(
            &self,
            _inputs: HashMap<String, serde_json::Value>,
            _timeout: f64,
        ) -> Result<Vec<RemoteStreamFrame>, BaseError> {
            Ok(self.frames.clone())
        }
        async fn cancel_task(&self, _task_id: &str) -> Result<bool, BaseError> {
            self.cancel_calls.fetch_add(1, Ordering::SeqCst);
            Ok(true)
        }
    }

    #[tokio::test]
    async fn streaming_remote_agent_invoke_starts_client_and_returns_result() {
        let mut expected = HashMap::new();
        expected.insert("output".to_string(), serde_json::json!("hello"));
        let client = Arc::new(MockRemoteClient::new(vec![], expected.clone()));
        let agent = StreamingRemoteAgent::new("a1".to_string(), true, client.clone());
        let res = agent.invoke(HashMap::new()).await.unwrap();
        assert_eq!(res.get("output").and_then(|v| v.as_str()), Some("hello"));
        assert!(client.started.load(Ordering::SeqCst));
    }

    #[tokio::test]
    async fn streaming_remote_agent_invoke_streaming_pushes_frames_and_merges_final() {
        let frame1 = RemoteStreamFrame {
            payload: Some(serde_json::json!({"output": "chunk1"})),
            done: Some(false),
            error: None,
        };
        let frame2 = RemoteStreamFrame {
            payload: Some(serde_json::json!({"output": "final", "result_type": "answer"})),
            done: Some(true),
            error: None,
        };
        let client = Arc::new(MockRemoteClient::new(vec![frame1, frame2], HashMap::new()));
        let agent = StreamingRemoteAgent::new("a2".to_string(), true, client.clone());
        let (tx, mut rx) = futures::channel::mpsc::channel::<RemoteStreamFrame>(8);
        let result = agent.invoke_streaming(HashMap::new(), tx).await.unwrap();
        assert_eq!(result.get("output").and_then(|v| v.as_str()), Some("final"));
        assert_eq!(
            result.get("result_type").and_then(|v| v.as_str()),
            Some("answer")
        );
        let mut received = Vec::new();
        while let Ok(Some(f)) = rx.try_next() {
            received.push(f);
        }
        assert_eq!(received.len(), 2);
        assert_eq!(received[1].done, Some(true));
    }

    #[tokio::test]
    async fn streaming_remote_agent_cancel_delegates_to_client() {
        let client = Arc::new(MockRemoteClient::new(vec![], HashMap::new()));
        let agent = StreamingRemoteAgent::new("a3".to_string(), true, client.clone());
        agent.cancel_remote_task("task-99").await.unwrap();
        assert_eq!(client.cancel_calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn streaming_remote_agent_stop_stops_client() {
        let client = Arc::new(MockRemoteClient::new(vec![], HashMap::new()));
        let agent = StreamingRemoteAgent::new("a4".to_string(), true, client.clone());
        agent.stop().await.unwrap();
        assert!(client.stopped.load(Ordering::SeqCst));
    }

    #[tokio::test]
    async fn streaming_remote_agent_invoke_error_wraps_with_agent_id() {
        struct ErrorClient;
        #[async_trait::async_trait]
        impl RemoteClient for ErrorClient {
            fn protocol(&self) -> ProtocolEnum {
                ProtocolEnum::A2a
            }
            async fn start(&self) -> Result<(), BaseError> {
                Ok(())
            }
            async fn stop(&self) -> Result<(), BaseError> {
                Ok(())
            }
            fn is_started(&self) -> bool {
                true
            }
            fn is_stopped(&self) -> bool {
                false
            }
            async fn invoke(
                &self,
                _inputs: HashMap<String, serde_json::Value>,
                _timeout: f64,
            ) -> Result<RemoteInvokeResult, BaseError> {
                Err(build_error(
                    StatusCode::RemoteAgentExecutionTimeout,
                    "timed out",
                ))
            }
            async fn stream(
                &self,
                _inputs: HashMap<String, serde_json::Value>,
                _timeout: f64,
            ) -> Result<Vec<RemoteStreamFrame>, BaseError> {
                Ok(vec![])
            }
        }
        let agent = StreamingRemoteAgent::new("err-agent".to_string(), true, Arc::new(ErrorClient));
        let err = agent.invoke(HashMap::new()).await.unwrap_err();
        assert_eq!(err.status(), StatusCode::RemoteAgentExecutionTimeout);
        let map = err.to_map();
        let serialized = serde_json::to_string(&map).unwrap_or_default();
        assert!(
            serialized.contains("err-agent"),
            "agent_id missing: {serialized}"
        );
        assert_eq!(
            err.params().get("agent_id").and_then(|v| v.as_str()),
            Some("err-agent")
        );
    }
}
