//! A2A client stream lifecycle coordination.
//!
//! The wire client only exposes SSE items. This layer owns the framework
//! lifecycle shared by every host binding: exact releasable-state detection,
//! periodic `tasks/get` fallback, timeout/error recovery, and enrichment of a
//! thin `input_required` event from the remote TaskStore.

use std::sync::Arc;
use std::time::Duration;

use async_stream::stream;
use futures::{future, StreamExt};
use tokio::time::{self, Instant, MissedTickBehavior};

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::duplexagent::remote_a2a_stream_bridge;
use crate::duplexagent::schema::gated_tool_call_keys::GatedToolCallKeys;

use crate::extension::a2a::common::a2a_transformer::{
    extract_task_id, is_input_required_client_event, is_releasable_client_event, is_releasable_task,
};
use crate::extension::a2a::common::a2a_transformer_host_event::to_host_event;
use crate::extension::a2a::event_merger::{client_event_to_map, merge_raw_events};
use crate::extension::a2a::{A2aClient, A2aEvent, A2aEventStream};

/// Java's A2A client checks TaskStore every 500 ms while waiting for SSE.
pub const DEFAULT_GET_TASK_POLL_INTERVAL: Duration = Duration::from_millis(500);

/// Lower bound mirroring Java `MIN_GET_TASK_POLL_INTERVAL_MILLIS = 100`.
pub const MIN_GET_TASK_POLL_INTERVAL: Duration = Duration::from_millis(100);

/// Resolve the GetTask poll interval — mirrors Java
/// `resolveGetTaskPollIntervalMillis` reading the system property
/// `openjiuwen.a2a.get-task-poll-interval-seconds` (fraction seconds, default
/// 0.5, clamped to ≥ 100 ms). Core has no JVM property access, so the
/// non-JVM channel reads the upper-snake env var instead.
pub fn resolve_get_task_poll_interval() -> Duration {
    let millis = std::env::var("OPENJIUWEN_A2A_GET_TASK_POLL_INTERVAL_SECONDS")
        .ok()
        .and_then(|s| s.trim().parse::<f64>().ok())
        .map(|secs| (secs * 1000.0).round() as u64)
        .unwrap_or(500);
    Duration::from_millis(millis.max(MIN_GET_TASK_POLL_INTERVAL.as_millis() as u64))
}

/// Reserved request key carrying the SA tool_call_id for tool-column routing.
///
/// The JVM ability wrapper (`AbilityManager`) adds `_ojw_host_tool_call_id`
/// to the flat host inputs so barge multi-slot forwarding lands on the exact
/// tool-column slot. It is stripped here before the request reaches
/// `build_send_message_request`, so the reserved key never leaks onto the
/// wire as A2A message metadata.
pub const HOST_TOOL_CALL_ID_KEY: &str = "_ojw_host_tool_call_id";

/// Wrap a wire stream with the framework-level A2A client lifecycle.
///
/// The returned stream preserves the existing event shape. A releasable
/// `tasks/get` snapshot is surfaced as `A2aEvent::Task`, so JNI/Python hosts do
/// not need a second recovery protocol or a new public API.
pub async fn send_streaming(
    client: Arc<dyn A2aClient>,
    request: &serde_json::Value,
    timeout_seconds: f32,
) -> Result<A2aEventStream, BaseError> {
    send_streaming_with_poll_interval(
        client,
        request,
        timeout_seconds,
        resolve_get_task_poll_interval(),
    )
    .await
}

#[cfg(test)]
mod poll_interval_tests {
    use super::*;

    #[test]
    fn poll_interval_default_and_clamp() {
        // Default 500ms when env unset; env value in fraction seconds; never
        // below the 100ms floor (mirrors java resolveGetTaskPollIntervalMillis).
        std::env::remove_var("OPENJIUWEN_A2A_GET_TASK_POLL_INTERVAL_SECONDS");
        assert_eq!(resolve_get_task_poll_interval(), Duration::from_millis(500));
        std::env::set_var("OPENJIUWEN_A2A_GET_TASK_POLL_INTERVAL_SECONDS", "0.05");
        assert_eq!(resolve_get_task_poll_interval(), Duration::from_millis(100));
        std::env::set_var("OPENJIUWEN_A2A_GET_TASK_POLL_INTERVAL_SECONDS", "1.25");
        assert_eq!(
            resolve_get_task_poll_interval(),
            Duration::from_millis(1250)
        );
        std::env::remove_var("OPENJIUWEN_A2A_GET_TASK_POLL_INTERVAL_SECONDS");
    }
}

async fn send_streaming_with_poll_interval(
    client: Arc<dyn A2aClient>,
    request: &serde_json::Value,
    timeout_seconds: f32,
    poll_interval: Duration,
) -> Result<A2aEventStream, BaseError> {
    // Strip the JVM host tool_call_id routing key before the request is sent;
    // it is not A2A wire metadata and must never reach the remote server.
    let host_tool_call_id = request
        .as_object()
        .and_then(|obj| obj.get(HOST_TOOL_CALL_ID_KEY))
        .and_then(serde_json::Value::as_str)
        .map(str::to_string);
    let wire_request = match request.as_object() {
        Some(obj) if host_tool_call_id.is_some() => {
            let mut stripped = obj.clone();
            stripped.remove(HOST_TOOL_CALL_ID_KEY);
            serde_json::Value::Object(stripped)
        }
        _ => request.clone(),
    };
    let source = client
        .send_streaming(&wire_request, timeout_seconds)
        .await?;
    let deadline = timeout_duration(timeout_seconds).map(|duration| Instant::now() + duration);
    let get_task_timeout = timeout_seconds;

    let coordinated = stream! {
        let mut source = source;
        let mut task_id: Option<String> = None;
        let mut observed_events = Vec::new();
        let mut source_ended = false;
        let mut poll = time::interval_at(Instant::now() + poll_interval, poll_interval);
        poll.set_missed_tick_behavior(MissedTickBehavior::Skip);

        loop {
            tokio::select! {
                item = source.next(), if !source_ended => {
                    match item {
                        Some(Ok(event)) => {
                            if let Some(id) = extract_task_id(&event) {
                                task_id = Some(id);
                            }
                            let input_required = is_input_required_client_event(&event);
                            let releasable = is_releasable_client_event(&event);
                            observed_events.push(client_event_to_map(&event));
                            yield Ok(event);
                            if releasable {
                                if input_required && needs_input_required_enrichment(&observed_events) {
                                    if let Some(task) = fetch_releasable_task(
                                        client.as_ref(),
                                        task_id.as_deref(),
                                        get_task_timeout,
                                    ).await {
                                        yield Ok(A2aEvent::Task { task });
                                    }
                                }
                                break;
                            }
                        }
                        Some(Err(error)) => {
                            if let Some(task) = fetch_releasable_task(
                                client.as_ref(),
                                task_id.as_deref(),
                                get_task_timeout,
                            ).await {
                                yield Ok(A2aEvent::Task { task });
                                break;
                            }
                            yield Err(error);
                            break;
                        }
                        None => source_ended = true,
                    }
                }
                _ = poll.tick(), if task_id.is_some() => {
                    if let Some(task) = fetch_releasable_task(
                        client.as_ref(),
                        task_id.as_deref(),
                        get_task_timeout,
                    ).await {
                        yield Ok(A2aEvent::Task { task });
                        break;
                    }
                }
                _ = wait_for_deadline(deadline) => {
                    if let Some(task) = fetch_releasable_task(
                        client.as_ref(),
                        task_id.as_deref(),
                        get_task_timeout,
                    ).await {
                        yield Ok(A2aEvent::Task { task });
                        break;
                    }
                    yield Err(build_error(
                        StatusCode::RemoteAgentExecutionTimeout,
                        format!("A2A stream timed out after {timeout_seconds}s"),
                    ));
                    break;
                }
            }
        }
    };

    // Forward each event to the SA tool column on the rust side (the JVM
    // A2ATransformer / JniRemoteToolColumn round-trip is gone). The JVM host
    // tool_call_id (when present) routes to the exact barge slot, so
    // overlapping barge turns keep their own column; an absent call id falls
    // back to the unique-slot resolution.
    let forwarded = stream! {
        let mut pinned = Box::pin(coordinated);
        while let Some(item) = pinned.next().await {
            forward_to_tool_column(&item, host_tool_call_id.as_deref());
            yield item;
        }
    };
    Ok(Box::pin(forwarded))
}

/// Convert one wire event into a host-shaped tool-column event and forward it.
/// `host_tool_call_id` (the stripped JVM routing key) pins the exact slot when
/// overlapping barge turns are active; `None` falls back to unique-slot
/// resolution inside the bridge.
fn forward_to_tool_column(item: &Result<A2aEvent, BaseError>, host_tool_call_id: Option<&str>) {
    let Ok(event) = item else {
        return;
    };
    let wire = match event {
        A2aEvent::Task { task } => serde_json::json!({ "task": task }),
        A2aEvent::Message { message } => serde_json::json!({ "message": message }),
        A2aEvent::StatusUpdate { event } => serde_json::json!({ "status_update": event }),
        A2aEvent::ArtifactUpdate { event } => serde_json::json!({ "artifact_update": event }),
    };
    if let Some(host) = to_host_event(&wire) {
        remote_a2a_stream_bridge::forward_host_event_for_call(&host, "", host_tool_call_id);
    }
}

fn needs_input_required_enrichment(events: &[serde_json::Value]) -> bool {
    let merged = merge_raw_events(events);
    let Some(result) = merged.as_object() else {
        return false;
    };
    result
        .get("result_type")
        .and_then(serde_json::Value::as_str)
        .is_some_and(|kind| kind.eq_ignore_ascii_case("input_required"))
        && !GatedToolCallKeys::is_gated_result(result)
}

async fn fetch_releasable_task(
    client: &dyn A2aClient,
    task_id: Option<&str>,
    timeout_seconds: f32,
) -> Option<serde_json::Value> {
    let task_id = task_id?.trim();
    if task_id.is_empty() {
        return None;
    }
    match client.get_task(task_id, timeout_seconds).await {
        Ok(task) if is_releasable_task(&task) => Some(task),
        Ok(_) => None,
        Err(error) => {
            log::debug!(
                "A2A tasks/get fallback missed for task {task_id}: {}",
                error.message()
            );
            None
        }
    }
}

fn timeout_duration(timeout_seconds: f32) -> Option<Duration> {
    (timeout_seconds > 0.0).then(|| Duration::from_secs_f32(timeout_seconds))
}

async fn wait_for_deadline(deadline: Option<Instant>) {
    match deadline {
        Some(deadline) => time::sleep_until(deadline).await,
        None => future::pending().await,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use async_trait::async_trait;
    use futures::{stream, StreamExt};
    use serde_json::{json, Value};
    use tokio::sync::Mutex;

    use super::*;

    struct MockClient {
        stream: Mutex<Option<A2aEventStream>>,
        tasks: Mutex<VecDeque<Value>>,
        get_task_calls: AtomicUsize,
        requests: Mutex<Vec<Value>>,
    }

    impl MockClient {
        fn new(stream: A2aEventStream, tasks: Vec<Value>) -> Self {
            Self {
                stream: Mutex::new(Some(stream)),
                tasks: Mutex::new(tasks.into()),
                get_task_calls: AtomicUsize::new(0),
                requests: Mutex::new(Vec::new()),
            }
        }
    }

    #[async_trait]
    impl A2aClient for MockClient {
        async fn send_streaming(
            &self,
            request: &Value,
            _timeout: f32,
        ) -> Result<A2aEventStream, BaseError> {
            self.requests.lock().await.push(request.clone());
            Ok(self
                .stream
                .lock()
                .await
                .take()
                .expect("stream already taken"))
        }

        async fn send_message(&self, _request: &Value, _timeout: f32) -> Result<String, BaseError> {
            unreachable!()
        }

        async fn get_task(&self, _task_id: &str, _timeout: f32) -> Result<Value, BaseError> {
            self.get_task_calls.fetch_add(1, Ordering::SeqCst);
            Ok(self
                .tasks
                .lock()
                .await
                .pop_front()
                .unwrap_or_else(|| task("TASK_STATE_WORKING")))
        }

        async fn cancel_task(&self, _task_id: &str, _timeout: f32) -> Result<Value, BaseError> {
            unreachable!()
        }

        async fn destroy(&self) -> Result<(), BaseError> {
            Ok(())
        }

        fn endpoint(&self) -> &str {
            "mock://a2a"
        }
    }

    fn event_stream(events: Vec<Result<A2aEvent, BaseError>>) -> A2aEventStream {
        Box::pin(stream::iter(events))
    }

    fn pending_stream() -> A2aEventStream {
        Box::pin(stream::pending())
    }

    fn status_event(state: &str) -> A2aEvent {
        A2aEvent::StatusUpdate {
            event: json!({
                "taskId": "task-1",
                "status": {"state": state}
            }),
        }
    }

    fn task(state: &str) -> Value {
        json!({"id": "task-1", "status": {"state": state}})
    }

    #[tokio::test]
    async fn input_required_releases_and_enriches_from_task_store() {
        let client = Arc::new(MockClient::new(
            event_stream(vec![Ok(status_event("TASK_STATE_INPUT_REQUIRED"))]),
            vec![json!({
                "id": "task-1",
                "status": {"state": "TASK_STATE_INPUT_REQUIRED"},
                "metadata": {"gate_kind": "tool_call_gated"}
            })],
        ));

        let mut stream = send_streaming_with_poll_interval(
            client.clone(),
            &json!({}),
            1.0,
            Duration::from_millis(10),
        )
        .await
        .unwrap();

        assert!(matches!(
            stream.next().await,
            Some(Ok(A2aEvent::StatusUpdate { .. }))
        ));
        let enriched = stream.next().await.unwrap().unwrap();
        assert!(matches!(enriched, A2aEvent::Task { .. }));
        assert!(stream.next().await.is_none());
        assert_eq!(client.get_task_calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn gated_input_required_does_not_issue_redundant_get_task() {
        let client = Arc::new(MockClient::new(
            event_stream(vec![Ok(A2aEvent::StatusUpdate {
                event: json!({
                    "taskId": "task-1",
                    "status": {
                        "state": "TASK_STATE_INPUT_REQUIRED",
                        "message": {
                            "parts": [{"text": "【tool_call_gated】waiting"}],
                            "metadata": {"gate_kind": "tool_call_gated"}
                        }
                    }
                }),
            })]),
            vec![],
        ));

        let stream = send_streaming_with_poll_interval(
            client.clone(),
            &json!({}),
            1.0,
            Duration::from_millis(10),
        )
        .await
        .unwrap();
        let events: Vec<_> = stream.collect::<Vec<_>>().await;

        assert_eq!(events.len(), 1);
        assert_eq!(client.get_task_calls.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn host_tool_call_id_is_stripped_before_wire_request() {
        let client = Arc::new(MockClient::new(
            event_stream(vec![Ok(status_event("TASK_STATE_COMPLETED"))]),
            vec![],
        ));

        let stream = send_streaming_with_poll_interval(
            client.clone(),
            &json!({
                "query": "去陆家嘴",
                "_ojw_host_tool_call_id": "call_123"
            }),
            1.0,
            Duration::from_secs(1),
        )
        .await
        .unwrap();
        let events: Vec<_> = stream.collect::<Vec<_>>().await;
        assert_eq!(events.len(), 1);

        let requests = client.requests.lock().await;
        assert_eq!(requests.len(), 1);
        let wire = requests[0].as_object().unwrap();
        assert_eq!(wire.get("query"), Some(&json!("去陆家嘴")));
        assert!(
            !wire.contains_key(HOST_TOOL_CALL_ID_KEY),
            "reserved routing key must never reach the wire request"
        );
    }

    #[tokio::test]
    async fn similarly_named_state_does_not_release_heuristically() {
        let client = Arc::new(MockClient::new(
            event_stream(vec![
                Ok(status_event("TASK_STATE_INPUT_PROCESSING")),
                Ok(status_event("TASK_STATE_COMPLETED")),
            ]),
            vec![],
        ));

        let stream =
            send_streaming_with_poll_interval(client, &json!({}), 1.0, Duration::from_secs(1))
                .await
                .unwrap();
        let events: Vec<_> = stream.collect::<Vec<_>>().await;

        assert_eq!(events.len(), 2);
    }

    #[tokio::test]
    async fn periodic_get_task_releases_when_sse_loses_terminal_event() {
        let source = stream! {
            yield Ok(status_event("TASK_STATE_WORKING"));
            future::pending::<()>().await;
        };
        let client = Arc::new(MockClient::new(
            Box::pin(source),
            vec![task("TASK_STATE_COMPLETED")],
        ));

        let stream = send_streaming_with_poll_interval(
            client.clone(),
            &json!({}),
            1.0,
            Duration::from_millis(10),
        )
        .await
        .unwrap();
        let events: Vec<_> = stream.collect::<Vec<_>>().await;

        assert_eq!(events.len(), 2);
        assert!(matches!(&events[1], Ok(A2aEvent::Task { task }) if is_releasable_task(task)));
        assert_eq!(client.get_task_calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn stream_error_recovers_from_releasable_task() {
        let error = build_error(StatusCode::ToolExecutionError, "stream failed");
        let client = Arc::new(MockClient::new(
            event_stream(vec![Ok(status_event("TASK_STATE_WORKING")), Err(error)]),
            vec![task("TASK_STATE_COMPLETED")],
        ));

        let stream =
            send_streaming_with_poll_interval(client, &json!({}), 1.0, Duration::from_secs(1))
                .await
                .unwrap();
        let events: Vec<_> = stream.collect::<Vec<_>>().await;

        assert_eq!(events.len(), 2);
        assert!(matches!(&events[1], Ok(A2aEvent::Task { .. })));
    }

    #[tokio::test]
    async fn overall_timeout_is_reported_when_task_is_not_releasable() {
        let client = Arc::new(MockClient::new(pending_stream(), vec![]));
        let mut stream =
            send_streaming_with_poll_interval(client, &json!({}), 0.01, Duration::from_secs(1))
                .await
                .unwrap();

        let error = stream.next().await.unwrap().unwrap_err();
        assert_eq!(error.status(), StatusCode::RemoteAgentExecutionTimeout);
    }
}
