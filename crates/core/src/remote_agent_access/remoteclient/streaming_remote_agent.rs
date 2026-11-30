//! Streaming A2A remote-agent facade.
//!
//! Mirrors Java `com.openjiuwen.core.runner.drunner.remoteclient.StreamingRemoteAgent`.

use std::collections::HashMap;
use std::sync::Arc;

use futures::SinkExt;

use crate::common::exception::{build_error, build_error_with_kv, BaseError, StatusCode};
use crate::common::pending_remote_delegation_keys::PendingRemoteDelegationKeys;
use crate::a2a::{spec_mapper, transformer};

use super::{
    A2aCapableRemoteAgent, ProtocolEnum, RemoteClient, RemoteInvokeResult, RemoteStreamFrame,
};

/// A transport resolved for one invoke: the client plus the resolved service
/// base url (injected into the merged result as `remote_base_url`).
pub struct ResolvedTransport {
    pub client: Arc<dyn RemoteClient>,
    pub base_url: Option<String>,
}

/// Host-injected per-invoke transport resolver. Mirrors Java
/// `A2ARemoteClient`'s per-invoke `agentCardResolver` discovery (the endpoint
/// can change between calls — e.g. cluster sticky-url resume): the host
/// resolves the current endpoint + base url and builds the pure-Rust A2A
/// client. Returning `Ok(None)` means "no resolvable url" (Java
/// `hasResolvableUrl == false` → empty merge).
///
/// The closure runs inside the invoke future on the calling thread — the JNI
/// host's resolver reads thread-local Java session state, so it must not be
/// driven from a spawned task.
pub type A2aTransportProvider =
    Arc<dyn Fn() -> Result<Option<ResolvedTransport>, BaseError> + Send + Sync>;

/// A streaming A2A remote-agent facade.
///
/// Mirrors Java `StreamingRemoteAgent`: drives `invoke` / `invokeStreaming` /
/// `cancelRemoteTask` / `stop` against a [`RemoteClient`], and translates
/// client errors into [`BaseError`] carrying the `agent_id` (mirrors Java
/// `translateRuntime`).
///
/// Transport: pure Rust. When constructed with a [`A2aTransportProvider`] the
/// facade resolves a fresh transport per invoke (dynamic endpoint discovery);
/// otherwise it uses the fixed [`RemoteClient`] supplied at construction. The
/// JNI bridge supplies the provider — it resolves the per-invoke jsonRpc url
/// from the Java `agentCardResolver` (one data round-trip per invoke, no
/// Java client object on the hot path) and builds the pure-Rust
/// `A2aRemoteClient`. `invokeStreaming` pushes host-transformed frames
/// (mirrors Java `A2ATransformer.fromA2aResponse`) to the sink and returns
/// the merged result (mirrors Java `A2aEventResultMerger.merge` + `task_id` /
/// `remote_base_url` injection). The `streaming_enabled` flag mirrors Java's
/// `kwargs["streaming"]` resolution. Cancellation mirrors Java's
/// prefer-Java-then-native order: the Java facade's `cancelRemoteTask` calls
/// its client first and falls back to the native bridge (`nativeCancel` →
/// this facade) only on failure.
pub struct StreamingRemoteAgent {
    agent_id: String,
    streaming_enabled: bool,
    /// Static transport: used when no provider is configured. `None` for
    /// provider-only agents (the JNI bridge — the per-invoke transport is
    /// resolved entirely by the provider).
    client: Option<Arc<dyn RemoteClient>>,
    transport_provider: Option<A2aTransportProvider>,
}

impl StreamingRemoteAgent {
    /// Build a streaming remote agent over an existing `RemoteClient`.
    pub fn new(agent_id: String, streaming_enabled: bool, client: Arc<dyn RemoteClient>) -> Self {
        Self {
            agent_id,
            streaming_enabled,
            client: Some(client),
            transport_provider: None,
        }
    }

    /// Build a streaming remote agent whose transport is resolved per invoke by
    /// `provider`. No static client: `invoke`/`invoke_streaming`/
    /// `cancel_remote_task` always go through the provider (Java's per-invoke
    /// `agentCardResolver` discovery).
    pub fn new_with_transport_provider(
        agent_id: String,
        streaming_enabled: bool,
        transport_provider: A2aTransportProvider,
    ) -> Self {
        Self {
            agent_id,
            streaming_enabled,
            client: None,
            transport_provider: Some(transport_provider),
        }
    }

    /// Resolve the per-invoke transport. `None` = no resolvable endpoint.
    fn resolve_transport(&self) -> Result<Option<ResolvedTransport>, BaseError> {
        match &self.transport_provider {
            Some(provider) => provider().map_err(|e| translate_remote_runtime(&self.agent_id, e, None)),
            None => Ok(self
                .client
                .as_ref()
                .map(|client| ResolvedTransport {
                    client: client.clone(),
                    base_url: None,
                })),
        }
    }
}

/// Merge zero events — mirrors Java `A2aEventResultMerger.merge(List.of())`,
/// the `hasResolvableUrl == false` result.
fn merge_empty() -> RemoteInvokeResult {
    match transformer::merge_raw_events(&[]) {
        serde_json::Value::Object(obj) => obj.into_iter().collect(),
        _ => HashMap::new(),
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
        timeout_seconds: f64,
    ) -> Result<RemoteInvokeResult, BaseError> {
        let Some(transport) = self.resolve_transport()? else {
            // No resolvable endpoint: mirror Java `hasResolvableUrl == false →
            // A2aEventResultMerger.merge(List.of())`.
            return Ok(merge_empty());
        };
        transport
            .client
            .start()
            .await
            .map_err(|e| translate_remote_runtime(&self.agent_id, e, None))?;
        transport
            .client
            .invoke(inputs, timeout_seconds)
            .await
            // Java `invoke` catches `TimeoutException` with the invoke's own
            // timeout — the kv carries `String.valueOf(timeoutSeconds)`.
            .map_err(|e| translate_remote_runtime(&self.agent_id, e, Some(timeout_seconds)))
    }

    async fn invoke_streaming(
        &self,
        inputs: HashMap<String, serde_json::Value>,
        mut sink: futures::channel::mpsc::Sender<RemoteStreamFrame>,
    ) -> Result<RemoteInvokeResult, BaseError> {
        let Some(transport) = self.resolve_transport()? else {
            // No resolvable endpoint: mirror Java `hasResolvableUrl == false →
            // A2aEventResultMerger.merge(List.of())` (no frames emitted).
            return Ok(merge_empty());
        };
        transport
            .client
            .start()
            .await
            .map_err(|e| translate_remote_runtime(&self.agent_id, e, None))?;
        let frames = transport
            .client
            .stream(inputs, 0.0)
            .await
            .map_err(|e| translate_remote_runtime(&self.agent_id, e, None))?;

        // Per frame: host-transform the raw event (mirrors Java
        // `A2ATransformer.fromA2aResponse`) and push it to the sink (the JNI
        // bridge forwards it to the Java `Consumer<Map<String,Object>>`
        // analogue). Collect the raw events for the final merge (mirrors Java
        // `A2aEventResultMerger.merge` over the raw wire events).
        let mut raw_events: Vec<serde_json::Value> = Vec::new();
        let mut last_task_id: Option<String> = None;
        for frame in frames {
            if let Some(raw) = &frame.payload {
                raw_events.push(raw.clone());
                if let Some(t) = spec_mapper::extract_task_id_from_map(raw) {
                    last_task_id = Some(t);
                }
                let host = transformer::from_a2a_response(raw);
                if sink
                    .send(RemoteStreamFrame {
                        payload: Some(host),
                        done: frame.done,
                        error: frame.error,
                    })
                    .await
                    .is_err()
                {
                    // Receiver dropped (e.g. Java consumer short-circuited): stop pushing.
                    break;
                }
            } else if sink.send(frame).await.is_err() {
                break;
            }
        }
        let merged = transformer::merge_raw_events(&raw_events);
        let mut final_result: RemoteInvokeResult = match merged {
            serde_json::Value::Object(obj) => obj.into_iter().collect(),
            serde_json::Value::Null => HashMap::new(),
            other => {
                // Non-object merged payload: wrap as {"output": payload}.
                let mut m = HashMap::new();
                m.insert("output".to_string(), other);
                m
            }
        };
        // Mirrors Java: inject the tracked task id when the merge did not carry
        // one, and always stamp the resolved service base url.
        if final_result
            .get("task_id")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().is_empty())
            .unwrap_or(true)
        {
            if let Some(t) = last_task_id {
                final_result.insert("task_id".to_string(), serde_json::Value::String(t));
            }
        }
        final_result.insert(
            PendingRemoteDelegationKeys::REMOTE_BASE_URL.to_string(),
            transport
                .base_url
                .map(serde_json::Value::String)
                .unwrap_or(serde_json::Value::Null),
        );
        // Photo attachments (remote camera results): structured data parts
        // lifted into the invoke result + output hint for the caller planner.
        super::photo_attachment::apply_photo_attachments(&mut final_result, &raw_events);
        Ok(final_result)
    }

    async fn cancel_remote_task(&self, task_id: &str) -> Result<bool, BaseError> {
        // Mirrors Java `cancelRemoteTask`: a null/blank task id short-circuits
        // to false before touching the client.
        if task_id.trim().is_empty() {
            return Ok(false);
        }
        let Some(transport) = self.resolve_transport()? else {
            // Mirrors Java `cancelTask`: unresolvable endpoint → false.
            return Ok(false);
        };
        transport
            .client
            .start()
            .await
            .map_err(|e| translate_remote_runtime(&self.agent_id, e, None))?;
        transport
            .client
            .cancel_task(task_id)
            .await
            .map_err(|e| translate_remote_runtime(&self.agent_id, e, None))
    }

    async fn stop(&self) -> Result<(), BaseError> {
        // Mirrors Java `stop()`: best-effort — client stop failures are
        // swallowed (Java wraps `a2aClient.stop()` in try/ignored). With a
        // per-invoke transport provider there is nothing persistent to stop.
        if let Some(client) = &self.client {
            let _ = client.stop().await;
        }
        Ok(())
    }
}

/// Translate a `RemoteClient` runtime error mirroring Java's
/// `StreamingRemoteAgent.translateRuntime`: an existing `BaseError` passes
/// through unchanged (Java rethrows it as-is). The one exception is a timeout:
/// Java's client throws a raw `TimeoutException` and the facade wraps it via
/// `timeoutError` → `REMOTE_AGENT_EXECUTION_TIMEOUT` + kv
/// `{agent_id, timeout: String.valueOf(timeoutSeconds)}`; the rust client
/// already encodes the status, so the facade re-attaches the same kv to reach
/// the identical net shape. Cancellation has no rust analogue
/// (`CancellationException` cannot cross the client seam) — cancel errors stay
/// as the client encoded them.
fn translate_remote_runtime(agent_id: &str, error: BaseError, timeout: Option<f64>) -> BaseError {
    if error.status() == StatusCode::RemoteAgentExecutionTimeout {
        return build_error_with_kv(
            StatusCode::RemoteAgentExecutionTimeout,
            error.message(),
            &[
                ("agent_id", serde_json::Value::String(agent_id.to_string())),
                (
                    "timeout",
                    serde_json::Value::String(
                        timeout
                            .map(|t| serde_json::to_string(&t).unwrap_or_else(|_| "null".into()))
                            .unwrap_or_else(|| "null".to_string()),
                    ),
                ),
            ],
        );
    }
    error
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
        last_invoke_timeout: std::sync::Mutex<f64>,
    }

    impl MockRemoteClient {
        fn new(frames: Vec<RemoteStreamFrame>, invoke_result: RemoteInvokeResult) -> Self {
            Self {
                started: AtomicBool::new(false),
                stopped: AtomicBool::new(false),
                cancel_calls: AtomicU8::new(0),
                frames,
                invoke_result,
                last_invoke_timeout: std::sync::Mutex::new(0.0),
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
            timeout: f64,
        ) -> Result<RemoteInvokeResult, BaseError> {
            *self.last_invoke_timeout.lock().unwrap() = timeout;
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
        let res = agent.invoke(HashMap::new(), 0.0).await.unwrap();
        assert_eq!(res.get("output").and_then(|v| v.as_str()), Some("hello"));
        assert!(client.started.load(Ordering::SeqCst));
    }

    #[tokio::test]
    async fn streaming_remote_agent_invoke_forwards_timeout_to_client() {
        // Mirrors Java `invoke(inputs, timeoutSeconds)`: the facade must thread
        // the timeout to the client instead of hardcoding the default.
        let client = Arc::new(MockRemoteClient::new(vec![], HashMap::new()));
        let agent = StreamingRemoteAgent::new("a1b".to_string(), true, client.clone());
        agent.invoke(HashMap::new(), 7.5).await.unwrap();
        assert_eq!(*client.last_invoke_timeout.lock().unwrap(), 7.5);
    }

    #[tokio::test]
    async fn streaming_remote_agent_invoke_streaming_transforms_frames_and_injects_merge_meta() {
        // Raw wire events: the sink must receive host-transformed maps (mirrors
        // Java `A2ATransformer.fromA2aResponse`), and the returned result must
        // carry the injected task_id + remote_base_url (mirrors Java
        // `A2aEventResultMerger.merge` + task_id/REMOTE_BASE_URL injection).
        let raw1 = serde_json::json!({
            "task": {"id": "task-9", "contextId": "c1", "status": {"state": "TASK_STATE_WORKING"}}
        });
        let raw2 = serde_json::json!({
            "status_update": {"taskId": "task-9", "contextId": "c1",
                "status": {"state": "TASK_STATE_COMPLETED"}}
        });
        let frame1 = RemoteStreamFrame {
            payload: Some(raw1.clone()),
            done: Some(false),
            error: None,
        };
        let frame2 = RemoteStreamFrame {
            payload: Some(raw2.clone()),
            done: Some(true),
            error: None,
        };
        let client = Arc::new(MockRemoteClient::new(vec![frame1, frame2], HashMap::new()));
        let provider: super::A2aTransportProvider = Arc::new({
            let client = client.clone();
            move || {
                Ok(Some(super::ResolvedTransport {
                    client: client.clone(),
                    base_url: Some("http://127.0.0.1:8083".to_string()),
                }))
            }
        });
        let agent =
            StreamingRemoteAgent::new_with_transport_provider("a2".to_string(), true, provider);
        let (tx, mut rx) = futures::channel::mpsc::channel::<RemoteStreamFrame>(8);
        let result = agent.invoke_streaming(HashMap::new(), tx).await.unwrap();
        assert_eq!(
            result.get("task_id").and_then(|v| v.as_str()),
            Some("task-9")
        );
        assert_eq!(
            result.get("remote_base_url").and_then(|v| v.as_str()),
            Some("http://127.0.0.1:8083")
        );
        let mut received = Vec::new();
        while let Ok(Some(f)) = rx.try_next() {
            received.push(f);
        }
        assert_eq!(received.len(), 2);
        // Frames are host-transformed (not raw).
        assert_eq!(
            received[0].payload,
            Some(super::transformer::from_a2a_response(&raw1))
        );
        assert_eq!(
            received[1].payload,
            Some(super::transformer::from_a2a_response(&raw2))
        );
        assert_eq!(received[1].done, Some(true));
    }

    #[tokio::test]
    async fn streaming_remote_agent_no_resolvable_endpoint_returns_merge_of_nothing() {
        // Provider returns None = Java `hasResolvableUrl == false`:
        // merge(List.of()) result (a "completed" agent result — not an empty
        // map), no frames, no transport touched.
        let provider: super::A2aTransportProvider = Arc::new(move || Ok(None));
        let agent =
            StreamingRemoteAgent::new_with_transport_provider("a2b".to_string(), true, provider);
        let (tx, mut rx) = futures::channel::mpsc::channel::<RemoteStreamFrame>(8);
        let result = agent.invoke_streaming(HashMap::new(), tx).await.unwrap();
        assert_eq!(result, merge_empty());
        assert!(rx.try_next().unwrap().is_none());
    }

    #[tokio::test]
    async fn streaming_remote_agent_cancel_delegates_to_client() {
        let client = Arc::new(MockRemoteClient::new(vec![], HashMap::new()));
        let agent = StreamingRemoteAgent::new("a3".to_string(), true, client.clone());
        // Mirrors Java's boolean return: true when the client accepts.
        assert!(agent.cancel_remote_task("task-99").await.unwrap());
        assert_eq!(client.cancel_calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn streaming_remote_agent_cancel_blank_task_id_short_circuits_false() {
        // Mirrors Java `cancelRemoteTask`: null/blank -> false without touching
        // the client.
        let client = Arc::new(MockRemoteClient::new(vec![], HashMap::new()));
        let agent = StreamingRemoteAgent::new("a3b".to_string(), true, client.clone());
        assert!(!agent.cancel_remote_task("   ").await.unwrap());
        assert_eq!(client.cancel_calls.load(Ordering::SeqCst), 0);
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
        let err = agent.invoke(HashMap::new(), 0.0).await.unwrap_err();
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
