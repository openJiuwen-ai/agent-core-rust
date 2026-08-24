//! Reply-topic subscription + response collector.
//!
//! Mirrors `com.openjiuwen.core.runner.drunner.dmessage_queue.dsubscription`:
//! - [`CancelReason`] / [`CancelEvent`] — cancellation reason enum + event.
//! - [`ResponseCollector`] — collects `DmqResponseMessage`s for one
//!   distributed request; supports TTL expiry, queue-full detection, and
//!   single-result / streaming consumption.
//! - [`ReplyTopicSubscription`] — subscribes to a reply topic on a
//!   [`DmqMessageQueue`], dispatches each `DmqResponseMessage` to the
//!   matching collector by `(sender_id, message_id, request_id)`.
//!
//! ## Rust vs java mapping
//!
//! - Java `BlockingQueue<DmqResponseMessage>` + `CANCEL_SENTINEL` reference
//!   equality → rust `mpsc::Receiver<CollectorItem>` where [`CollectorItem`]
//!   is an enum (`Message` / `Cancel`). A `None`/`Cancel` item wakes a blocked
//!   `recv()` without needing a sentinel object.
//! - Java `ScheduledExecutorService.schedule(...)` TTL → rust a
//!   `tokio::spawn` task that sleeps then enqueues a `Cancel(TtlExpire)` item
//!   (and is aborted on [`ResponseCollector::close`]).
//! - Java `Iterator<Object> stream()` → rust `async fn stream()` returning
//!   a [`futures::Stream`] of `Value` bodies (the collector stays alive to
//!   drive the stream; closing on last-chunk / timeout / error).
//! - Java `CompletableFuture` (handler return ignored) → rust
//!   [`DmqMessageHandler`](super::fake::DmqMessageHandler) (return `()`).

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use futures::stream::Stream;
use serde_json::Value;
use tokio::sync::{mpsc, Mutex};
use tokio::task::JoinHandle;

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::runner::drunner::dmessage_queue::fake::{
    DmqMessageHandler, DmqMessageQueue, DmqSubscription,
};
use crate::runner::drunner::dmessage_queue::message::{DmqMessage, DmqResponseMessage, ResultType};

// =========================================================================
// CancelReason / CancelEvent
// =========================================================================

/// Cancellation reason for [`ResponseCollector`]. Mirrors java
/// `CancelReason` enum.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CancelReason {
    /// Runner/Adapter actively stopped.
    RunnerStopped,
    /// TTL expired.
    TtlExpire,
    /// Queue full.
    QueueFull,
    /// Normal completion, no need to wake up.
    Finish,
}

impl CancelReason {
    /// Mirrors java `CancelReason.getValue()` (`runner_stopped` etc.).
    pub fn as_str(&self) -> &'static str {
        match self {
            CancelReason::RunnerStopped => "runner_stopped",
            CancelReason::TtlExpire => "ttl_expire",
            CancelReason::QueueFull => "queue_full",
            CancelReason::Finish => "finish",
        }
    }
}

impl Default for CancelReason {
    fn default() -> Self {
        CancelReason::RunnerStopped
    }
}

/// Cancel event placed into the collector queue to wake blocked waiters.
/// Mirrors java `CancelEvent`.
#[derive(Debug, Clone)]
pub struct CancelEvent {
    pub reason: CancelReason,
    pub info: Option<String>,
}

impl CancelEvent {
    pub fn new(reason: CancelReason) -> Self {
        Self { reason, info: None }
    }

    pub fn with_info(reason: CancelReason, info: impl Into<String>) -> Self {
        Self {
            reason,
            info: Some(info.into()),
        }
    }
}

impl std::fmt::Display for CancelEvent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.info {
            Some(info) => write!(
                f,
                "CancelEvent{{reason={}, info='{}'}}",
                self.reason.as_str(),
                info
            ),
            None => write!(f, "CancelEvent{{reason={}}}", self.reason.as_str()),
        }
    }
}

// =========================================================================
// ResponseCollector
// =========================================================================

/// An item in the collector's internal queue: a response message or a cancel
/// signal (replaces java's `CANCEL_SENTINEL` reference-equality trick).
#[derive(Debug)]
enum CollectorItem {
    Message(DmqResponseMessage),
    Cancel(CancelReason),
}

/// Maximum queued responses per collector (mirrors java
/// `ResponseCollector.MAX_QUEUE_SIZE = 10_000`).
pub const MAX_COLLECTOR_QUEUE_SIZE: usize = 10_000;

/// Default TTL in seconds (mirrors java `ttlSeconds != null ? : 30.0`).
pub const DEFAULT_COLLECTOR_TTL_SECS: f64 = 30.0;

/// Collects `DmqResponseMessage`s for one distributed request. Mirrors java
/// `ResponseCollector`. Supports cancellation, TTL expiry, queue-full
/// detection, single-result + streaming consumption.
///
/// The TTL timer is a `tokio::spawn` task that sleeps then enqueues a
/// `Cancel(TtlExpire)` item (java uses a shared `ScheduledExecutorService`).
/// `close()` aborts the timer (java `expireTask.cancel(false)`).
pub struct ResponseCollector {
    message_id: String,
    receiver_id: String,
    request_id: Option<String>,
    ttl_seconds: f64,
    /// `tokio::mpsc` bounded channel (java `LinkedBlockingQueue`).
    tx: mpsc::Sender<CollectorItem>,
    /// Held in an async mutex + `Option` so `stream()` can take ownership of
    /// the receiver (a collector is consumed once).
    rx: tokio::sync::Mutex<Option<mpsc::Receiver<CollectorItem>>>,
    cancelled: AtomicBool,
    expired: AtomicBool,
    /// Cancel reason captured at close time (java `volatile CancelReason`).
    /// `std::sync::Mutex` so [`Self::close`] can stay synchronous (java
    /// `close()` is sync; called from sync + async contexts alike).
    cancel_reason: std::sync::Mutex<CancelReason>,
    /// TTL timer task handle (java `ScheduledFuture expireTask`).
    expire_task: std::sync::Mutex<Option<JoinHandle<()>>>,
}

impl ResponseCollector {
    /// Construct a new collector. Schedules the TTL expiry task.
    pub fn new(
        message_id: impl Into<String>,
        receiver_id: impl Into<String>,
        request_id: Option<String>,
        ttl_seconds: Option<f64>,
    ) -> Arc<Self> {
        let message_id = message_id.into();
        let receiver_id = receiver_id.into();
        let ttl_seconds = ttl_seconds.unwrap_or(DEFAULT_COLLECTOR_TTL_SECS);

        let (tx, rx) = mpsc::channel::<CollectorItem>(MAX_COLLECTOR_QUEUE_SIZE);
        let collector = Arc::new(Self {
            message_id,
            receiver_id,
            request_id,
            ttl_seconds,
            tx,
            rx: tokio::sync::Mutex::new(Some(rx)),
            cancelled: AtomicBool::new(false),
            expired: AtomicBool::new(false),
            cancel_reason: std::sync::Mutex::new(CancelReason::RunnerStopped),
            expire_task: std::sync::Mutex::new(None),
        });

        // Schedule TTL expiry (java: `TTL_SCHEDULER.schedule(...)`).
        let ttl_ms = (collector.ttl_seconds * 1000.0) as u64;
        let weak_tx = collector.tx.clone();
        let message_id_for_log = collector.message_id.clone();
        let ttl = collector.ttl_seconds;
        let handle = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(ttl_ms)).await;
            // Wake blocked waiters with a TTL cancel item. The collector's
            // `expired` flag + cancel reason are set by the receiver on wake
            // (or by `close` if it races ahead).
            let _ = weak_tx
                .send(CollectorItem::Cancel(CancelReason::TtlExpire))
                .await;
            log::warn!(
                "[Collector:{}] expired after {:.1}s",
                message_id_for_log,
                ttl
            );
        });
        *collector.expire_task.lock().expect("expire_task poisoned") = Some(handle);

        collector
    }

    pub fn message_id(&self) -> &str {
        &self.message_id
    }
    pub fn receiver_id(&self) -> &str {
        &self.receiver_id
    }
    pub fn request_id(&self) -> Option<&str> {
        self.request_id.as_deref()
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    pub fn is_expired(&self) -> bool {
        self.expired.load(Ordering::SeqCst)
    }

    /// Active = not cancelled and not expired.
    pub fn is_active(&self) -> bool {
        !self.is_cancelled() && !self.is_expired()
    }

    /// Receive a response from the reply topic. Mirrors java `putMessage`.
    pub async fn put_message(&self, message: DmqResponseMessage) {
        if !self.is_active() {
            log::warn!("[Collector:{}] inactive, discard message", self.message_id);
            return;
        }
        // `try_send` = non-blocking offer (java `queue.offer`); full -> close.
        match self.tx.try_send(CollectorItem::Message(message)) {
            Ok(()) => {}
            Err(mpsc::error::TrySendError::Full(_)) => {
                log::warn!(
                    "[Collector:{}] queue full({}), auto-cancelled",
                    self.message_id,
                    MAX_COLLECTOR_QUEUE_SIZE
                );
                self.close_with_reason(CancelReason::QueueFull);
            }
            Err(mpsc::error::TrySendError::Closed(_)) => {
                // Collector closed concurrently; drop the message.
            }
        }
    }

    /// Wait for a single result and return its body. Mirrors java `result`.
    ///
    /// Errors:
    /// - `CancellationException` if cancelled before send →
    ///   [`BaseError`] with [`StatusCode::Error`] + "was cancelled".
    /// - `TimeoutException` if expired / poll times out →
    ///   [`BaseError`] with [`StatusCode::RemoteAgentExecutionTimeout`].
    /// - `IllegalStateException` if remote returned an error →
    ///   [`BaseError`] with [`StatusCode::RemoteAgentExecutionError`].
    pub async fn result(&self, timeout_seconds: Option<f64>) -> Result<Value, BaseError> {
        let effective_timeout = timeout_seconds.unwrap_or(self.ttl_seconds);

        if self.is_cancelled() {
            return Err(build_error(
                StatusCode::Error,
                format!(
                    "Collector({}) was cancelled before request send",
                    self.message_id
                ),
            ));
        }
        if self.is_expired() {
            return Err(build_error(
                StatusCode::RemoteAgentExecutionTimeout,
                format!("Collector({}) expired", self.message_id),
            ));
        }

        let message = match self.poll(effective_timeout).await? {
            Some(m) => m,
            None => {
                self.expired.store(true, Ordering::SeqCst);
                return Err(build_error(
                    StatusCode::RemoteAgentExecutionTimeout,
                    format!("Collector({}) timeout waiting for result", self.message_id),
                ));
            }
        };
        self.check_message(&message)?;
        let body = message.body().cloned().unwrap_or(Value::Null);
        self.close_with_reason(CancelReason::Finish);
        Ok(body)
    }

    /// Stream results as a [`futures::Stream`] of bodies. Mirrors java
    /// `stream(Double): Iterator<Object>`. The stream ends on last-chunk,
    /// timeout, or error; `close(Finish)` is called on each terminal path.
    ///
    /// Implementation: takes ownership of the internal receiver, spawns a task
    /// that polls it with the timeout and pushes `Result<Value, BaseError>`
    /// items onto a caller-facing channel, and returns a
    /// [`tokio_stream::wrappers::ReceiverStream`] over it. (A collector is
    /// consumed once, matching java's single-iterator contract.)
    pub async fn stream(
        self: Arc<Self>,
        timeout_seconds: Option<f64>,
    ) -> impl Stream<Item = Result<Value, BaseError>> + Send + 'static {
        let effective_timeout = timeout_seconds.unwrap_or(self.ttl_seconds);
        let rx = self
            .rx
            .lock()
            .await
            .take()
            .expect("collector receiver already taken (stream called twice)");
        let this = self.clone();
        let (out_tx, out_rx) = mpsc::channel::<Result<Value, BaseError>>(MAX_COLLECTOR_QUEUE_SIZE);
        tokio::spawn(async move {
            let mut rx = rx;
            loop {
                match tokio::time::timeout(Duration::from_secs_f64(effective_timeout), rx.recv())
                    .await
                {
                    Err(_) => {
                        // Timeout on recv.
                        this.expired.store(true, Ordering::SeqCst);
                        this.close_with_reason(CancelReason::Finish);
                        let _ = out_tx
                            .send(Err(build_error(
                                StatusCode::RemoteAgentExecutionTimeout,
                                format!("Collector({}) stream timeout", this.message_id),
                            )))
                            .await;
                        return;
                    }
                    Ok(None) => {
                        // Channel closed (collector closed).
                        this.close_with_reason(CancelReason::Finish);
                        return;
                    }
                    Ok(Some(CollectorItem::Cancel(reason))) => {
                        this.close_with_reason(CancelReason::Finish);
                        let err = match reason {
                            CancelReason::TtlExpire => build_error(
                                StatusCode::RemoteAgentExecutionTimeout,
                                format!("Collector({}) stream timeout", this.message_id),
                            ),
                            _ => build_error(
                                StatusCode::Error,
                                format!("Collector({}) stream cancelled", this.message_id),
                            ),
                        };
                        let _ = out_tx.send(Err(err)).await;
                        return;
                    }
                    Ok(Some(CollectorItem::Message(message))) => {
                        match this.check_message(&message) {
                            Ok(()) => {
                                if message.is_last_chunk() {
                                    // java `ResponseCollector.stream`: on
                                    // `isLastChunk()` it sets `done=true`,
                                    // closes with FINISH, and returns WITHOUT
                                    // enqueuing the body — the final (empty)
                                    // chunk is just the end-of-stream sentinel.
                                    this.close_with_reason(CancelReason::Finish);
                                    return;
                                }
                                let body = message.body().cloned().unwrap_or(Value::Null);
                                if out_tx.send(Ok(body)).await.is_err() {
                                    // Consumer dropped the stream.
                                    this.close_with_reason(CancelReason::Finish);
                                    return;
                                }
                            }
                            Err(e) => {
                                this.close_with_reason(CancelReason::Finish);
                                let _ = out_tx.send(Err(e)).await;
                                return;
                            }
                        }
                    }
                }
            }
        });
        tokio_stream::wrappers::ReceiverStream::new(out_rx)
    }

    /// Check a polled message for cancel / error signals. Mirrors java
    /// `checkMessage`.
    pub fn check_message(&self, message: &DmqResponseMessage) -> Result<(), BaseError> {
        if message.result_type == ResultType::Error {
            return Err(build_error(
                StatusCode::RemoteAgentExecutionError,
                format!(
                    "Remote error {}: {}",
                    message.error_code(),
                    message.error_msg()
                ),
            ));
        }
        Ok(())
    }

    /// Close with `RunnerStopped` (java `close()` default). Java overloads
    /// `close()` and `close(CancelReason)`; rust does not allow overloading by
    /// arity, so the no-arg form is named explicitly and delegates to
    /// [`Self::close_with_reason`].
    pub fn close(&self) {
        self.close_with_reason(CancelReason::RunnerStopped);
    }

    /// Active cancellation (queue full, system shutdown, normal finish).
    /// Mirrors java `close(CancelReason)`. Idempotent.
    pub fn close_with_reason(&self, reason: CancelReason) {
        if self.cancelled.load(Ordering::SeqCst) {
            return;
        }
        self.cancelled.store(true, Ordering::SeqCst);
        if let Ok(mut guard) = self.cancel_reason.lock() {
            *guard = reason;
        }

        // Abort the TTL timer (java `expireTask.cancel(false)`).
        if let Ok(mut guard) = self.expire_task.lock() {
            if let Some(handle) = guard.take() {
                handle.abort();
            }
        }

        if reason != CancelReason::Finish {
            // Wake blocked waiters (java `wakeWaiters(reason)`).
            let _ = self.tx.try_send(CollectorItem::Cancel(reason));
            log::info!(
                "[Collector:{}] cancelled by close({})",
                self.message_id,
                reason.as_str()
            );
        } else {
            log::info!("[Collector:{}] isClosed (finished)", self.message_id);
        }
    }

    /// Poll the queue for one message within `timeout_seconds`. Mirrors java
    /// `poll(double)`. Returns `None` on timeout. Borrows the receiver under
    /// the async mutex (the collector is not consumed by `result`, only by
    /// `stream`).
    async fn poll(&self, timeout_seconds: f64) -> Result<Option<DmqResponseMessage>, BaseError> {
        let mut guard = self.rx.lock().await;
        let rx = match guard.as_mut() {
            Some(rx) => rx,
            None => {
                // Receiver taken by a concurrent `stream()` call.
                return Ok(None);
            }
        };
        match tokio::time::timeout(Duration::from_secs_f64(timeout_seconds), rx.recv()).await {
            Err(_) => Ok(None),
            Ok(None) => Ok(None),
            Ok(Some(CollectorItem::Message(m))) => Ok(Some(m)),
            Ok(Some(CollectorItem::Cancel(reason))) => {
                // A cancel sentinel woke us; translate to timeout/cancel.
                match reason {
                    CancelReason::TtlExpire => Err(build_error(
                        StatusCode::RemoteAgentExecutionTimeout,
                        format!("Collector({}) timeout", self.message_id),
                    )),
                    CancelReason::QueueFull => Err(build_error(
                        StatusCode::Error,
                        format!("Collector({}) queue full", self.message_id),
                    )),
                    _ => Err(build_error(
                        StatusCode::Error,
                        format!("Collector({}) was cancelled", self.message_id),
                    )),
                }
            }
        }
    }
}

// =========================================================================
// ReplyTopicSubscription
// =========================================================================

/// Unique key identifying a collector by remote ID, message ID, and optional
/// request ID. Mirrors java `ReplyTopicSubscription.CollectorKey` record.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CollectorKey {
    pub remote_id: String,
    pub message_id: String,
    pub request_id: Option<String>,
}

impl CollectorKey {
    pub fn new(
        remote_id: impl Into<String>,
        message_id: impl Into<String>,
        request_id: Option<String>,
    ) -> Self {
        Self {
            remote_id: remote_id.into(),
            message_id: message_id.into(),
            request_id,
        }
    }
}

/// Listens on a reply topic and dispatches responses to collectors. Mirrors
/// java `ReplyTopicSubscription`.
pub struct ReplyTopicSubscription {
    mq: Arc<dyn DmqMessageQueue>,
    topic: String,
    collectors: Mutex<HashMap<CollectorKey, Arc<ResponseCollector>>>,
    active: AtomicBool,
    /// Held to keep the inner subscription alive; deactivated on
    /// [`Self::deactivate`].
    subscription: Mutex<Option<Arc<dyn DmqSubscription>>>,
}

impl ReplyTopicSubscription {
    pub fn new(mq: Arc<dyn DmqMessageQueue>, topic: impl Into<String>) -> Arc<Self> {
        Arc::new(Self {
            mq,
            topic: topic.into(),
            collectors: Mutex::new(HashMap::new()),
            active: AtomicBool::new(false),
            subscription: Mutex::new(None),
        })
    }

    /// Subscribe to the topic + install the dispatch handler. Mirrors java
    /// `activate`. The handler matches each `DmqResponseMessage` to a
    /// registered collector by `(sender_id, message_id, request_id)` and
    /// forwards it; non-response messages are ignored (java
    /// `instanceof DmqResponseMessage`).
    pub async fn activate(self: &Arc<Self>) {
        let sub = self.mq.subscribe(&self.topic).await;
        let this = self.clone();
        let handler: DmqMessageHandler = Arc::new(move |message: DmqMessage| {
            if let DmqMessage::Response(response) = message {
                let this = this.clone();
                // Dispatch in a non-blocking task so the MQ consumer is never
                // stalled by collector locking / TTL bookkeeping.
                tokio::spawn(async move {
                    this.on_message(response).await;
                });
            }
            // java: `return CompletableFuture.completedFuture(null);`
        });
        sub.set_handler(handler).await;
        sub.activate().await;
        *self.subscription.lock().await = Some(sub);
        self.active.store(true, Ordering::SeqCst);
        log::info!("[ReplyTopicSubscription] activated topic={}", self.topic);
    }

    /// Whether this subscription is currently active.
    pub fn is_active(&self) -> bool {
        self.active.load(Ordering::SeqCst)
    }

    pub fn topic(&self) -> &str {
        &self.topic
    }

    /// Register a collector for a (messageId, remoteId, requestId). Mirrors
    /// java `registerCollector`. Errors if inactive or at max concurrency.
    pub async fn register_collector(
        self: &Arc<Self>,
        message_id: &str,
        remote_id: &str,
        request_id: Option<String>,
        ttl_seconds: Option<f64>,
        max_concurrency: usize,
    ) -> Result<Arc<ResponseCollector>, BaseError> {
        if !self.is_active() {
            return Err(build_error(
                StatusCode::Error,
                "ReplyTopicSubscription was cancelled",
            ));
        }
        let mut collectors = self.collectors.lock().await;
        if collectors.len() >= max_concurrency {
            return Err(build_error(
                StatusCode::Error,
                format!(
                    "[ReplyTopicSubscription] Too many collectors ({})",
                    max_concurrency
                ),
            ));
        }
        let key = CollectorKey::new(
            remote_id,
            message_id,
            normalize_request_id(request_id.clone()),
        );
        if collectors.contains_key(&key) {
            return Err(build_error(
                StatusCode::Error,
                format!("Collector already exists for {:?}", key),
            ));
        }
        let collector = ResponseCollector::new(message_id, remote_id, request_id, ttl_seconds);
        collectors.insert(key.clone(), collector.clone());
        log::info!("[ReplyTopicSubscription] register collector for {:?}", key);
        Ok(collector)
    }

    /// Unregister collectors matching the given ids. If all three are `None`,
    /// close + clear every collector (java `unregisterCollector(null, null, null)`).
    pub async fn unregister_collector(
        self: &Arc<Self>,
        message_id: Option<&str>,
        remote_id: Option<&str>,
        request_id: Option<&str>,
    ) {
        let mut collectors = self.collectors.lock().await;
        if message_id.is_none() && remote_id.is_none() && request_id.is_none() {
            for c in collectors.values() {
                c.close_with_reason(CancelReason::RunnerStopped);
            }
            collectors.clear();
            return;
        }
        let keys: Vec<CollectorKey> = collectors
            .keys()
            .filter(|k| {
                let m = message_id.map_or(true, |m| m == k.message_id);
                let r = remote_id.map_or(true, |r| r == k.remote_id);
                let req = request_id.map_or(true, |r| k.request_id.as_deref() == Some(r));
                m && r && req
            })
            .cloned()
            .collect();
        for key in keys {
            if let Some(c) = collectors.remove(&key) {
                c.close_with_reason(CancelReason::RunnerStopped);
            }
        }
    }

    /// Dispatch a response to its matching collector. Mirrors java
    /// `onMessage(DmqResponseMessage)`.
    async fn on_message(self: Arc<Self>, message: DmqResponseMessage) {
        let key = CollectorKey::new(
            message.sender_id.clone(),
            message.message_id().to_string(),
            normalize_request_id(Some(message.request_id.clone())),
        );
        let collectors = self.collectors.lock().await;
        match collectors.get(&key) {
            Some(collector) => {
                collector.put_message(message).await;
            }
            None => {
                log::info!(
                    "[ReplyTopicSubscription] No collector for {:?}, discard message",
                    key
                );
            }
        }
    }

    /// Deactivate + clear. Mirrors java `deactivate`.
    pub async fn deactivate(&self) {
        self.active.store(false, Ordering::SeqCst);
        let sub = self.subscription.lock().await.take();
        if let Some(sub) = sub {
            sub.deactivate().await;
            self.mq.unsubscribe(&self.topic).await;
        }
        let mut collectors = self.collectors.lock().await;
        for c in collectors.values() {
            c.close_with_reason(CancelReason::RunnerStopped);
        }
        collectors.clear();
        log::info!("[ReplyTopicSubscription] Stopped");
    }
}

/// Normalize a request id: `None` / empty / blank -> `None` (java
/// `normalizeRequestId`).
fn normalize_request_id(request_id: Option<String>) -> Option<String> {
    request_id.and_then(|s| {
        let trimmed = s.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    })
}

// =========================================================================
// Tests
// =========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::drunner::dmessage_queue::fake::FakeMessageQueue;
    use crate::runner::drunner::dmessage_queue::message::{DmqResponseMessage, ResultType};
    use futures::StreamExt;
    use serde_json::json;
    use std::time::Duration;

    fn resp(
        message_id: &str,
        sender_id: &str,
        request_id: Option<&str>,
        body: Value,
        last: bool,
    ) -> DmqResponseMessage {
        let mut m = DmqResponseMessage::new();
        m.set_message_id(message_id);
        m.sender_id = sender_id.to_string();
        if let Some(r) = request_id {
            m.request_id = r.to_string();
        }
        m.set_body(body);
        m.last_chunk = last;
        m
    }

    #[test]
    fn cancel_reason_as_str_matches_java() {
        assert_eq!(CancelReason::RunnerStopped.as_str(), "runner_stopped");
        assert_eq!(CancelReason::TtlExpire.as_str(), "ttl_expire");
        assert_eq!(CancelReason::QueueFull.as_str(), "queue_full");
        assert_eq!(CancelReason::Finish.as_str(), "finish");
    }

    #[test]
    fn cancel_event_display() {
        let e = CancelEvent::new(CancelReason::TtlExpire);
        assert!(format!("{e}").contains("ttl_expire"));
        let e2 = CancelEvent::with_info(CancelReason::QueueFull, "detail");
        assert!(format!("{e2}").contains("detail"));
    }

    #[tokio::test]
    async fn result_returns_body_then_finishes() {
        let collector = ResponseCollector::new("m1", "r1", None, Some(5.0));
        collector
            .put_message(resp("m1", "r1", None, json!({"v": 1}), true))
            .await;
        let body = collector.result(Some(2.0)).await.unwrap();
        assert_eq!(body, json!({"v": 1}));
        // close(Finish) called -> cancelled.
        assert!(collector.is_cancelled());
    }

    #[tokio::test]
    async fn result_times_out_when_no_message() {
        let collector = ResponseCollector::new("m2", "r2", None, Some(5.0));
        let err = collector.result(Some(0.05)).await.unwrap_err();
        assert_eq!(err.status(), StatusCode::RemoteAgentExecutionTimeout);
        assert!(collector.is_expired());
    }

    #[tokio::test]
    async fn result_propagates_remote_error() {
        let collector = ResponseCollector::new("m3", "r3", None, Some(5.0));
        let mut m = resp("m3", "r3", None, Value::Null, true);
        m.result_type = ResultType::Error;
        m.set_error_code(42);
        m.set_error_msg("boom");
        collector.put_message(m).await;
        let err = collector.result(Some(2.0)).await.unwrap_err();
        assert_eq!(err.status(), StatusCode::RemoteAgentExecutionError);
        assert!(err.message().contains("boom"));
    }

    #[tokio::test]
    async fn stream_emits_chunks_until_last() {
        let collector = ResponseCollector::new("m4", "r4", Some("req1".into()), Some(5.0));
        // Produce three chunks; last has last_chunk=true. Mirrors java
        // `ResponseCollector`: the iterator yields chunk bodies UNTIL the
        // last-chunk sentinel, whose body is NOT emitted (java `hasNext()`
        // returns false on `isLastChunk()` without enqueuing the body).
        for i in 0..3 {
            let last = i == 2;
            collector
                .put_message(resp("m4", "r4", Some("req1"), json!({"i": i}), last))
                .await;
        }
        let stream = collector.stream(Some(2.0)).await;
        let collected: Vec<Result<Value, BaseError>> = stream.collect().await;
        assert_eq!(collected.len(), 2);
        for (i, item) in collected.iter().enumerate() {
            let v = item.as_ref().unwrap();
            assert_eq!(v, &json!({"i": i}));
        }
    }

    #[tokio::test]
    async fn reply_subscription_dispatches_to_collector() {
        let mq = Arc::new(FakeMessageQueue::with_defaults());
        mq.start().await;
        let rts = ReplyTopicSubscription::new(mq.clone(), "reply");
        rts.activate().await;
        assert!(rts.is_active());

        let collector = rts
            .register_collector("msg-1", "agent-1", Some("req-1".into()), Some(5.0), 100)
            .await
            .unwrap();

        // Produce a matching response onto the reply topic.
        let m = resp(
            "msg-1",
            "agent-1",
            Some("req-1"),
            json!({"answer": 42}),
            true,
        );
        mq.produce_message("reply", DmqMessage::Response(m)).await;

        let body = tokio::time::timeout(Duration::from_secs(2), collector.result(Some(5.0)))
            .await
            .expect("timed out")
            .unwrap();
        assert_eq!(body, json!({"answer": 42}));

        rts.deactivate().await;
        assert!(!rts.is_active());
    }

    #[tokio::test]
    async fn reply_subscription_no_collector_discards() {
        let mq = Arc::new(FakeMessageQueue::with_defaults());
        mq.start().await;
        let rts = ReplyTopicSubscription::new(mq.clone(), "reply2");
        rts.activate().await;

        // A response with no registered collector -> discarded, no panic.
        let m = resp("orphan", "ghost", None, json!({}), true);
        mq.produce_message("reply2", DmqMessage::Response(m)).await;
        tokio::time::sleep(Duration::from_millis(100)).await;
        rts.deactivate().await;
    }

    #[tokio::test]
    async fn register_collector_rejects_when_inactive() {
        let mq = Arc::new(FakeMessageQueue::with_defaults());
        mq.start().await;
        let rts = ReplyTopicSubscription::new(mq.clone(), "reply3");
        // Never activated.
        let res = rts.register_collector("m", "a", None, Some(5.0), 100).await;
        assert!(res.is_err());
        mq.stop().await;
    }

    #[tokio::test]
    async fn unregister_all_clears_collectors() {
        let mq = Arc::new(FakeMessageQueue::with_defaults());
        mq.start().await;
        let rts = ReplyTopicSubscription::new(mq.clone(), "reply4");
        rts.activate().await;
        let c1 = rts
            .register_collector("m1", "a", None, Some(5.0), 100)
            .await
            .unwrap();
        let c2 = rts
            .register_collector("m2", "a", None, Some(5.0), 100)
            .await
            .unwrap();
        rts.unregister_collector(None, None, None).await;
        assert!(c1.is_cancelled());
        assert!(c2.is_cancelled());
        // After clearing, can re-register the same key.
        let _ = rts
            .register_collector("m1", "a", None, Some(5.0), 100)
            .await
            .unwrap();
        rts.deactivate().await;
    }
}
