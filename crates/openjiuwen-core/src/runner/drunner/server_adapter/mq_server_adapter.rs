//! MQ-based server adapter for distributed-runner requests.
//!
//! Mirrors `com.openjiuwen.core.runner.drunner.server_adapter.MqServerAdapter`
//! + the `AgentAdapter`-supplied `invokeHandler` / `streamHandler` callbacks.
//!
//! ## Rust vs java
//!
//! - Java `Function<Map<String,Object>, Object> invokeHandler` +
//!   `Function<Map<String,Object>, Iterator<Object>> streamHandler` → rust
//!   [`MqServerHandlers`] trait with async `invoke` (returns a body `Value`)
//!   and async `stream` (returns a `Stream` of body `Value`s). The handlers are
//!   `Arc<dyn MqServerHandlers>` held by the adapter.
//! - Java `ExecutorService executor` (cached pool) → rust `tokio::spawn`
//!   per-request worker (each `process_message` runs in its own task).
//! - Java `ScheduledExecutorService scheduler` (timeout cancel) → rust a
//!   `tokio::spawn` + `tokio::time::sleep` per request whose `expire_at` is
//!   set (aborted on completion / adapter stop via `JoinHandle::abort`).
//! - Java `Future<?>` → rust `JoinHandle<()>` ([`MessageTask`]).
//! - Java `ConcurrentHashMap<String, MessageTask>` → rust
//!   `tokio::sync::Mutex<HashMap<String, Arc<MessageTask>>>`. The map holds
//!   `Arc<MessageTask>` so the timeout task can look up + abort by id without
//!   moving the entry out.
//! - `Runner.runAgent` / `runAgentStreaming` are async in rust, so
//!   `process_message` is `async` and runs in a spawned task (the java worker
//!   thread becomes a tokio task).

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use futures::Stream;
use serde_json::Value;
use tokio::sync::Mutex;
use tokio::task::JoinHandle;

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::runner::drunner::distributed_runner;
use crate::runner::drunner::dmessage_queue::fake::{DmqMessageQueue, DmqSubscription};
use crate::runner::drunner::dmessage_queue::message::{
    DMessageType, DmqMessage, DmqRequestMessage,
};
use crate::runner::drunner::server_adapter::message_task::MessageTask;
use crate::runner::drunner::server_adapter::mq_message_utils;

/// Handlers the server adapter invokes per request. Mirrors the two java
/// `Function<Map, Object>` / `Function<Map, Iterator<Object>>` callbacks
/// `AgentAdapter` passes to `MqServerAdapter`. `inputs` is the request body
/// deserialized as a `Value::Object`.
#[async_trait::async_trait]
pub trait MqServerHandlers: Send + Sync {
    /// Non-streaming invoke: return the result body.
    async fn invoke(&self, inputs: Value) -> Result<Value, BaseError>;
    /// Streaming invoke: return a stream of body `Value`s (the adapter emits
    /// each as a `buildStreamResponse` chunk, then a `buildFinalResponse`).
    async fn stream(
        &self,
        inputs: Value,
    ) -> Result<Box<dyn Stream<Item = Result<Value, BaseError>> + Send + Unpin>, BaseError>;
}

/// The MQ server adapter. Owns the topic subscription + the running-task map.
pub struct MqServerAdapter {
    adapter_id: String,
    topic: String,
    handlers: Arc<dyn MqServerHandlers>,
    /// Per-request in-flight tasks, keyed by message id. `Arc<MessageTask>`
    /// so the timeout task can abort by id without removing the entry.
    running: Mutex<HashMap<String, Arc<MessageTask>>>,
    active: AtomicBool,
    /// Inner subscription, held while active; released on stop.
    subscription: Mutex<Option<Arc<dyn DmqSubscription>>>,
    /// Timeout-task handles, kept so stop can abort them all (java
    /// `scheduler.shutdownNow()`).
    timeout_tasks: Mutex<Vec<JoinHandle<()>>>,
}

impl MqServerAdapter {
    pub fn new(
        adapter_id: impl Into<String>,
        topic: impl Into<String>,
        handlers: Arc<dyn MqServerHandlers>,
    ) -> Arc<Self> {
        Arc::new(Self {
            adapter_id: adapter_id.into(),
            topic: topic.into(),
            handlers,
            running: Mutex::new(HashMap::new()),
            active: AtomicBool::new(false),
            subscription: Mutex::new(None),
            timeout_tasks: Mutex::new(Vec::new()),
        })
    }

    pub fn topic(&self) -> &str {
        &self.topic
    }

    pub fn adapter_id(&self) -> &str {
        &self.adapter_id
    }

    pub fn is_started(&self) -> bool {
        self.active.load(Ordering::SeqCst)
    }

    /// Start: ensure the runner is up, subscribe to the adapter's topic, and
    /// install the dispatch handler. Mirrors java `start`.
    pub async fn start(self: &Arc<Self>) -> Result<(), BaseError> {
        if self.active.swap(true, Ordering::SeqCst) {
            return Ok(());
        }
        distributed_runner::ensure_started().await;
        let mq = distributed_runner::message_queue().await.ok_or_else(|| {
            build_error(
                StatusCode::MessageQueueInitiationError,
                format!(
                    "agent_id={}, reason=DistributedRunner not started",
                    self.adapter_id
                ),
            )
        })?;
        let sub = mq.subscribe(&self.topic).await;
        let this = self.clone();
        sub.set_handler(Arc::new(move |message: DmqMessage| {
            if let DmqMessage::Request(request) = message {
                let this = this.clone();
                tokio::spawn(async move {
                    this.handle_message(request).await;
                });
            }
            // java: `return CompletableFuture.completedFuture(null);`
        }))
        .await;
        sub.activate().await;
        *self.subscription.lock().await = Some(sub);
        log::info!("[{}] Adapter started on {}", self.adapter_id, self.topic);
        Ok(())
    }

    /// Stop: deactivate the subscription, cancel all running tasks, abort all
    /// timeout tasks. Mirrors java `stop`.
    pub async fn stop(&self) {
        log::info!("[{}] Stopping adapter...", self.adapter_id);
        if !self.active.swap(false, Ordering::SeqCst) {
            return;
        }
        let sub = self.subscription.lock().await.take();
        if let Some(sub) = sub {
            sub.deactivate().await;
            if let Some(mq) = distributed_runner::message_queue().await {
                mq.unsubscribe(&self.topic).await;
            }
        }
        // Cancel all running tasks with inner-cancel writeback (java:
        // `cancelTask(id, true)` for each).
        let entries: Vec<(String, Arc<MessageTask>)> = self.running.lock().await.drain().collect();
        for (id, task) in &entries {
            task.abort();
            self.send_cancel_error_response(task, CancelCause::AdapterStop)
                .await;
            log::info!(
                "[{}] Sent cancellation error response for task {}",
                self.adapter_id,
                id
            );
        }
        // Abort outstanding timeout tasks.
        let timeout_tasks = std::mem::take(&mut *self.timeout_tasks.lock().await);
        for handle in timeout_tasks {
            handle.abort();
        }
        log::info!("[{}] Adapter stopped", self.adapter_id);
    }

    /// Dispatch a request. Mirrors java `handleMessage`.
    async fn handle_message(self: Arc<Self>, message: DmqRequestMessage) {
        let msg_id = message.message_id().to_string();
        log::info!(
            "[{}] Received message {}, type={:?}",
            self.adapter_id,
            msg_id,
            message.r#type
        );

        // Discard expired messages (java: `expireAt < now`).
        if let Some(expire_at) = message.expire_at {
            // rust can't read the wall clock; treat the expire_at as a TTL
            // offset (the request was built with `expire_at = timeout`, so
            // a non-positive remaining TTL means expired). 0 or negative means
            // expired / immediate.
            if expire_at <= 0.0 {
                log::warn!("[{}] Ignoring expired message {}", self.adapter_id, msg_id);
                return;
            }
        }

        // Passive cancellation via STOP message.
        if message.r#type == DMessageType::Stop {
            self.cancel_task(&msg_id, false).await;
            return;
        }

        // Duplicate message — cancel old, replace (java: "isReplace").
        {
            let mut running = self.running.lock().await;
            if let Some(old) = running.remove(&msg_id) {
                log::warn!(
                    "[{}] Duplicate msg_id {}, replacing old task",
                    self.adapter_id,
                    msg_id
                );
                old.abort();
            }
        }

        // Start execution task (java: `executor.submit(() -> processMessage(message))`).
        let this = self.clone();
        let message_for_task = message.clone();
        let handle = tokio::spawn(async move {
            this.process_message(message_for_task).await;
        });
        let task = Arc::new(MessageTask::new(message.clone(), handle));
        self.running
            .lock()
            .await
            .insert(msg_id.clone(), task.clone());

        // Schedule timeout cancellation (java: `scheduler.schedule(timeoutCancel, delay)`).
        if let Some(expire_at) = message.expire_at {
            if expire_at > 0.0 {
                let this = self.clone();
                let msg_id_for_timeout = msg_id.clone();
                let delay_ms = (expire_at * 1000.0) as u64;
                let timeout_handle = tokio::spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_millis(delay_ms)).await;
                    this.timeout_cancel(&msg_id_for_timeout).await;
                });
                self.timeout_tasks.lock().await.push(timeout_handle);
            }
        }
        log::info!("[{}] Submitted task message_id={}", self.adapter_id, msg_id);
    }

    /// Execute a request: parse payload, dispatch to the handlers, produce
    /// response(s). Mirrors java `processMessage`.
    async fn process_message(&self, message: DmqRequestMessage) {
        let msg_id = message.message_id().to_string();
        let payload = message
            .body()
            .cloned()
            .unwrap_or_else(|| Value::Object(serde_json::Map::new()));

        let result = if message.enable_stream {
            self.run_stream(&message, payload).await
        } else {
            self.run_invoke(&message, payload).await
        };

        match result {
            Ok(()) => {}
            Err(e) => {
                log::error!(
                    "[{}] Task {} error: {}",
                    self.adapter_id,
                    msg_id,
                    e.message()
                );
                self.send_error_response(&message, &e).await;
            }
        }

        // Remove from the running map (java: `finally { runningTasks.remove(msgId) }`).
        self.running.lock().await.remove(&msg_id);
    }

    /// Non-streaming invoke: call the handler, send a batch response.
    async fn run_invoke(
        &self,
        message: &DmqRequestMessage,
        payload: Value,
    ) -> Result<(), BaseError> {
        let result = self.handlers.invoke(payload).await?;
        self.produce_response(
            message,
            mq_message_utils::build_batch_response(message, &self.adapter_id, result),
        )
        .await
    }

    /// Streaming invoke: pull each chunk from the handler's stream, send a
    /// stream response per chunk, then a final response.
    async fn run_stream(
        &self,
        message: &DmqRequestMessage,
        payload: Value,
    ) -> Result<(), BaseError> {
        use futures::StreamExt;
        let mut stream = self.handlers.stream(payload).await?;
        let mut seq: i32 = 0;
        while let Some(item) = stream.next().await {
            let chunk = item?;
            self.produce_response(
                message,
                mq_message_utils::build_stream_response(
                    message,
                    &self.adapter_id,
                    chunk,
                    seq,
                    false,
                ),
            )
            .await?;
            seq += 1;
        }
        self.produce_response(
            message,
            mq_message_utils::build_final_response(message, &self.adapter_id, seq),
        )
        .await
    }

    /// Produce a response onto the request's reply topic. Best-effort (java
    /// swallows failures with a log line).
    async fn produce_response(
        &self,
        message: &DmqRequestMessage,
        response: crate::runner::drunner::dmessage_queue::message::DmqResponseMessage,
    ) -> Result<(), BaseError> {
        let reply_topic = message.reply_topic.clone();
        let Some(mq) = distributed_runner::message_queue().await else {
            return Err(build_error(
                StatusCode::MessageQueueInitiationError,
                format!(
                    "agent_id={}, reason=DistributedRunner not started",
                    self.adapter_id
                ),
            ));
        };
        let _ = mq
            .produce_message(&reply_topic, DmqMessage::Response(response))
            .await;
        Ok(())
    }

    /// Send an error response for a failed task. Mirrors the catch branch of
    /// `processMessage`.
    async fn send_error_response(&self, message: &DmqRequestMessage, error: &BaseError) {
        let response = mq_message_utils::build_error_response(message, &self.adapter_id, error);
        let _ = self.produce_response(message, response).await;
    }

    /// Send a cancel-error response for an in-flight task being aborted by
    /// the adapter. Mirrors java `cancelTask(id, innerCancel=true)`.
    async fn send_cancel_error_response(&self, task: &MessageTask, cause: CancelCause) {
        let message = task.message();
        let err = build_error(
            StatusCode::MessageQueueMessageProcessExecutionError,
            format!("{} ({})", cause.reason(), self.adapter_id),
        );
        let response = mq_message_utils::build_error_response(message, &self.adapter_id, &err);
        let _ = self.produce_response(message, response).await;
    }

    /// Timeout cancellation (java: `timeoutCancel`). Abort the task if still
    /// running; no inner-cancel writeback (timeout does not send a cancel
    /// error — the collector's own TTL handles the client side).
    async fn timeout_cancel(self: Arc<Self>, msg_id: &str) {
        let task = self.running.lock().await.get(msg_id).cloned();
        if let Some(task) = task {
            if !task.is_finished() {
                log::warn!(
                    "[{}] Task {} expired and will be cancelled",
                    self.adapter_id,
                    msg_id
                );
                task.abort();
            }
        }
    }

    /// Cancel a running task by id (java: `cancelTask`). `inner_cancel` true
    /// sends an error response back to the client (adapter-stop case); false
    /// (passive STOP from client) does not.
    async fn cancel_task(&self, msg_id: &str, inner_cancel: bool) {
        let task = self.running.lock().await.remove(msg_id);
        match task {
            Some(task) => {
                log::info!("[{}] Cancelling task {}", self.adapter_id, msg_id);
                task.abort();
                if inner_cancel {
                    self.send_cancel_error_response(&task, CancelCause::AdapterStop)
                        .await;
                    log::info!(
                        "[{}] Sent cancellation error response for task {}",
                        self.adapter_id,
                        msg_id
                    );
                }
            }
            None => {
                log::info!(
                    "[{}] No task found for msg_id {} during cancellation",
                    self.adapter_id,
                    msg_id
                );
            }
        }
    }
}

/// Why a cancel-error response is being sent (used in the message text).
#[derive(Clone, Copy)]
enum CancelCause {
    AdapterStop,
}

impl CancelCause {
    fn reason(self) -> &'static str {
        match self {
            CancelCause::AdapterStop => "Task cancelled by adapter stop",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::drunner::distributed_runner;
    use crate::runner::drunner::dmessage_queue::fake::FakeMessageQueue;
    use crate::runner::drunner::dmessage_queue::message::DmqRequestMessage;
    use serde_json::json;
    use std::time::Duration;
    use tokio::sync::Mutex as TokioMutex;

    /// A handler that returns a canned body for invoke + a single chunk for
    /// stream. Records the inputs it received.
    struct EchoHandler {
        invocations: Arc<TokioMutex<Vec<Value>>>,
    }

    #[async_trait::async_trait]
    impl MqServerHandlers for EchoHandler {
        async fn invoke(&self, inputs: Value) -> Result<Value, BaseError> {
            self.invocations.lock().await.push(inputs.clone());
            Ok(json!({"echo": inputs}))
        }
        async fn stream(
            &self,
            inputs: Value,
        ) -> Result<Box<dyn Stream<Item = Result<Value, BaseError>> + Send + Unpin>, BaseError>
        {
            // Two chunks then end.
            let a = inputs.clone();
            let b = inputs.clone();
            let s = futures::stream::iter(vec![Ok(a), Ok(b)]);
            Ok(Box::new(s))
        }
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn invoke_sends_batch_response_to_reply_topic() {
        distributed_runner::stop().await;
        distributed_runner::ensure_started().await;
        let mq = distributed_runner::message_queue().await.expect("mq");

        // Subscribe a reply collector on the reply topic to capture the
        // response the adapter produces.
        let reply_sub = distributed_runner::reply_subscription().await.expect("rs");
        let reply_topic = reply_sub.topic().to_string();

        let invocations = Arc::new(TokioMutex::new(Vec::new()));
        let handlers: Arc<dyn MqServerHandlers> = Arc::new(EchoHandler {
            invocations: invocations.clone(),
        });
        let adapter = MqServerAdapter::new("agent-x", "agent-x", handlers);
        adapter.start().await.unwrap();

        // Register a collector, then produce a request onto the agent topic.
        let collector = reply_sub
            .register_collector("msg-x", "agent-x", None, Some(5.0), 10_000)
            .await
            .unwrap();
        let mut req = DmqRequestMessage::new();
        req.set_message_id("msg-x");
        req.sender_id = reply_topic.clone();
        req.receiver_id = "agent-x".into();
        req.reply_topic = reply_topic.clone();
        req.set_body(json!({"q": "hi"}));
        req.enable_stream = false;
        req.expire_at = Some(10.0);
        mq.produce_message("agent-x", DmqMessage::Request(req))
            .await;

        let body = tokio::time::timeout(Duration::from_secs(5), collector.result(Some(5.0)))
            .await
            .expect("timed out")
            .expect("result errored");
        assert_eq!(body, json!({"echo": {"q": "hi"}}));
        let calls = invocations.lock().await;
        assert_eq!(calls.len(), 1);

        adapter.stop().await;
        distributed_runner::stop().await;
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn stream_sends_chunks_then_final() {
        distributed_runner::stop().await;
        distributed_runner::ensure_started().await;
        let mq = distributed_runner::message_queue().await.expect("mq");
        let reply_sub = distributed_runner::reply_subscription().await.expect("rs");
        let reply_topic = reply_sub.topic().to_string();

        let handlers: Arc<dyn MqServerHandlers> = Arc::new(EchoHandler {
            invocations: Arc::new(TokioMutex::new(Vec::new())),
        });
        let adapter = MqServerAdapter::new("agent-s", "agent-s", handlers);
        adapter.start().await.unwrap();

        // Use the reply subscription's collector to pull the streamed bodies.
        let collector = reply_sub
            .register_collector("msg-s", "agent-s", None, Some(5.0), 10_000)
            .await
            .unwrap();
        let mut req = DmqRequestMessage::new();
        req.set_message_id("msg-s");
        req.sender_id = reply_topic.clone();
        req.receiver_id = "agent-s".into();
        req.reply_topic = reply_topic.clone();
        req.set_body(json!({"q": "stream"}));
        req.enable_stream = true;
        req.expire_at = Some(10.0);
        mq.produce_message("agent-s", DmqMessage::Request(req))
            .await;

        // Drain the stream and collect bodies (last_chunk ends it).
        let stream = collector.stream(Some(5.0)).await;
        use futures::StreamExt;
        let collected: Vec<Result<Value, BaseError>> =
            tokio::time::timeout(Duration::from_secs(5), stream.collect())
                .await
                .expect("stream timed out");
        let bodies: Vec<Value> = collected.into_iter().map(|r| r.unwrap()).collect();
        // Two chunks from the handler (it yields the inputs twice).
        assert_eq!(bodies.len(), 2);
        assert_eq!(bodies[0], json!({"q": "stream"}));
        assert_eq!(bodies[1], json!({"q": "stream"}));

        adapter.stop().await;
        distributed_runner::stop().await;
    }
}
