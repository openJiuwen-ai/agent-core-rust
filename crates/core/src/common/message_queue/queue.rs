//! Message queue + subscription base traits + in-memory implementations.
//!
//! Mirrors `com.openjiuwen.core.runner.mq`:
//! - [`MessageQueueBase`] — abstract pub-sub queue trait (java abstract class).
//! - [`SubscriptionBase`] — abstract subscription trait (java abstract class
//!   with no-op default methods).
//! - [`MessageQueueInMemory`] — topic-routed in-memory queue backed by a
//!   tokio mpsc channel + a daemon consumer task (java
//!   `LinkedBlockingQueue<TopicMessage>` + daemon thread
//!   `consumeMessages`).
//! - [`SubscriptionInMemory`] — per-subscription mpsc + consumer task that
//!   invokes the [`AsyncMessageHandler`] and routes the result through the
//!   message's [`TypedMessage`] response channel (java
//!   `LinkedBlockingQueue<QueueMessage>` + `future.whenComplete` routing
//!   to `InvokeQueueMessage`/`StreamQueueMessage`).
//! - [`LocalMessageQueue`] — no-op local stub (mirrors java's no-op class).
//!
//! Java `BlockingQueue.put/poll` → rust `mpsc::Sender::send` /
//! `mpsc::Receiver::recv`; the daemon thread becomes a `tokio::spawn` task.
//! `CompletableFuture` response channels become `tokio::sync::oneshot`.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use serde_json::Value;
use tokio::sync::mpsc;
use tokio::sync::Mutex;
use tokio::task::JoinHandle;

use super::handler::AsyncMessageHandler;
use super::message::TypedMessage;
#[cfg(test)]
use super::message::{HandlerResponse, InvokeQueueMessage, StreamQueueMessage};

/// Default queue capacity (mirrors java default `queueMaxSize = 10000`).
pub const DEFAULT_QUEUE_MAX_SIZE: usize = 10_000;
/// Default consumer poll timeout in millis (mirrors java `timeoutMs = 120_000`).
pub const DEFAULT_TIMEOUT_MS: u64 = 120_000;

/// Abstract message queue supporting pub-sub topics. Mirrors java
/// `MessageQueueBase` (abstract class with `start`/`stop`/`subscribe`/
/// `unsubscribe`/`produceMessage`).
#[async_trait::async_trait]
pub trait MessageQueueBase: Send + Sync {
    async fn start(&self);
    async fn stop(&self);
    async fn subscribe(&self, topic: &str) -> Result<Arc<dyn SubscriptionBase>, String>;
    async fn unsubscribe(&self, topic: &str);
    async fn produce_message(&self, topic: &str, message: TypedMessage);
}

/// Abstract subscription that processes received messages. Mirrors java
/// `SubscriptionBase` (abstract class with no-op default methods). The
/// concrete [`SubscriptionInMemory`] implements `activate`/`deactivate`/
/// `set_message_handler`/`is_active`.
#[async_trait::async_trait]
pub trait SubscriptionBase: Send + Sync {
    async fn set_message_handler(&self, _handler: Arc<dyn AsyncMessageHandler>) {}
    async fn activate(&self) {}
    async fn deactivate(&self) {}
    async fn is_active(&self) -> bool {
        false
    }
}

/// A topic-routed message the queue consumer moves from produce to
/// subscription. Mirrors java's `MessageQueueInMemory.TopicMessage` record.
struct TopicMessage {
    topic: String,
    message: TypedMessage,
}

// =========================================================================
// Shared state (held by both the queue methods and the consumer task)
// =========================================================================

/// State shared between [`MessageQueueInMemory`] and its consumer task. The
/// consumer holds an `Arc<InMemoryQueueShared>` clone so it can look up
/// subscribers per-message without needing an `Arc<MessageQueueInMemory>`.
struct InMemoryQueueShared {
    subscribers: Mutex<HashMap<String, Arc<SubscriptionInMemory>>>,
    running: AtomicBool,
}

/// State shared between [`SubscriptionInMemory`] and its consumer task. The
/// consumer reads the live `handler` each iteration (mirrors java's volatile
/// field read).
struct SubscriptionShared {
    active: AtomicBool,
    handler: Mutex<Option<Arc<dyn AsyncMessageHandler>>>,
    tx: Mutex<Option<mpsc::Sender<TypedMessage>>>,
}

// =========================================================================
// MessageQueueInMemory
// =========================================================================

/// In-memory message queue with topic-based routing.
///
/// Mirrors java `MessageQueueInMemory`. The queue is a tokio mpsc channel of
/// `TopicMessage`s; a daemon consumer task polls the channel and routes
/// each message to the matching subscription's `push_message`.
pub struct MessageQueueInMemory {
    queue_max_size: usize,
    shared: Arc<InMemoryQueueShared>,
    tx: Mutex<Option<mpsc::Sender<TopicMessage>>>,
    consumer: Mutex<Option<JoinHandle<()>>>,
}

impl MessageQueueInMemory {
    pub fn new(queue_max_size: usize, _timeout_ms: u64) -> Self {
        Self {
            queue_max_size,
            shared: Arc::new(InMemoryQueueShared {
                subscribers: Mutex::new(HashMap::new()),
                running: AtomicBool::new(false),
            }),
            tx: Mutex::new(None),
            consumer: Mutex::new(None),
        }
    }

    pub fn with_defaults() -> Self {
        Self::new(DEFAULT_QUEUE_MAX_SIZE, DEFAULT_TIMEOUT_MS)
    }
}

#[async_trait::async_trait]
impl MessageQueueBase for MessageQueueInMemory {
    async fn start(&self) {
        // CAS the running flag; if already running, no-op.
        if self.shared.running.swap(true, Ordering::SeqCst) {
            return;
        }
        let (tx, mut rx) = mpsc::channel::<TopicMessage>(self.queue_max_size);
        *self.tx.lock().await = Some(tx);
        // Consumer task: poll the receiver and route each TopicMessage to the
        // matching subscription. Holds an Arc<shared> so it can read the live
        // subscribers map (new subscriptions added after start are visible).
        let shared = self.shared.clone();
        let consumer = tokio::spawn(async move {
            while let Some(tm) = rx.recv().await {
                // Clone the Arc<SubscriptionInMemory> out of the map under a
                // brief lock, then release before the await on push_message.
                let sub = shared.subscribers.lock().await.get(&tm.topic).cloned();
                match sub {
                    Some(sub) => {
                        if sub.is_active().await {
                            sub.push_message(tm.message).await;
                        } else {
                            log::warn!("No active subscriber for topic: {}", tm.topic);
                        }
                    }
                    None => log::warn!("No subscriber for topic: {}", tm.topic),
                }
            }
        });
        *self.consumer.lock().await = Some(consumer);
    }

    async fn stop(&self) {
        if !self.shared.running.swap(false, Ordering::SeqCst) {
            return;
        }
        // Drop the sender → consumer's recv returns None → task ends.
        let _ = self.tx.lock().await.take();
        let handle = self.consumer.lock().await.take();
        if let Some(h) = handle {
            let _ = h.await;
        }
        // Deactivate + clear all subscribers.
        let subs = std::mem::take(&mut *self.shared.subscribers.lock().await);
        for sub in subs.values() {
            sub.deactivate().await;
        }
    }

    async fn subscribe(&self, topic: &str) -> Result<Arc<dyn SubscriptionBase>, String> {
        let mut subs = self.shared.subscribers.lock().await;
        if subs.contains_key(topic) {
            return Err(format!("Topic '{}' is already subscribed.", topic));
        }
        let sub = Arc::new(SubscriptionInMemory::new(
            self.queue_max_size,
            DEFAULT_TIMEOUT_MS,
        ));
        subs.insert(topic.to_string(), sub.clone());
        Ok(sub as Arc<dyn SubscriptionBase>)
    }

    async fn unsubscribe(&self, topic: &str) {
        let sub = self.shared.subscribers.lock().await.remove(topic);
        if let Some(sub) = sub {
            sub.deactivate().await;
        }
    }

    async fn produce_message(&self, topic: &str, message: TypedMessage) {
        let tx = self.tx.lock().await.clone();
        if let Some(tx) = tx {
            let _ = tx
                .send(TopicMessage {
                    topic: topic.to_string(),
                    message,
                })
                .await;
        }
    }
}

// =========================================================================
// SubscriptionInMemory
// =========================================================================

/// In-memory subscription using an mpsc channel + consumer task. Mirrors
/// java `SubscriptionInMemory`: `push_message` assigns a UUID if the id is
/// empty (rust uses `uuid::Uuid::new_v4()`), enqueues to the channel; the
/// consumer task polls, invokes the [`AsyncMessageHandler`], and routes the
/// result through the [`TypedMessage`] response channel.
pub struct SubscriptionInMemory {
    queue_max_size: usize,
    shared: Arc<SubscriptionShared>,
    consumer: Mutex<Option<JoinHandle<()>>>,
}

impl SubscriptionInMemory {
    pub fn new(queue_max_size: usize, _timeout_ms: u64) -> Self {
        Self {
            queue_max_size,
            shared: Arc::new(SubscriptionShared {
                active: AtomicBool::new(false),
                handler: Mutex::new(None),
                tx: Mutex::new(None),
            }),
            consumer: Mutex::new(None),
        }
    }

    pub fn with_defaults() -> Self {
        Self::new(DEFAULT_QUEUE_MAX_SIZE, DEFAULT_TIMEOUT_MS)
    }

    /// Push a message onto the subscription's queue (assigns a UUID if the
    /// message id is empty). Mirrors java `pushMessage`.
    pub async fn push_message(&self, mut message: TypedMessage) {
        {
            let base = message.base_mut();
            if base.message_id().is_empty() {
                base.set_message_id(uuid::Uuid::new_v4().to_string());
            }
        }
        let tx = self.shared.tx.lock().await.clone();
        if let Some(tx) = tx {
            let _ = tx.send(message).await;
        }
    }
}

#[async_trait::async_trait]
impl SubscriptionBase for SubscriptionInMemory {
    async fn set_message_handler(&self, handler: Arc<dyn AsyncMessageHandler>) {
        *self.shared.handler.lock().await = Some(handler);
    }

    async fn activate(&self) {
        if self.shared.active.swap(true, Ordering::SeqCst) {
            return;
        }
        let (tx, mut rx) = mpsc::channel::<TypedMessage>(self.queue_max_size);
        *self.shared.tx.lock().await = Some(tx);
        // Consumer task: poll, hand each message to the handler, route the
        // response. Reads the live handler each iteration (mirrors java
        // volatile field read).
        //
        // The handler runs in its own task rather than being awaited inline: a
        // handler may re-enter this very subscription (an agent invoked from
        // the P2P topic sends another message onto the same topic - there is
        // one topic per session, not per agent). Awaiting it inline would
        // block the consume loop, so that nested message could never be
        // dequeued and the inner call would never get its response. Mirrors
        // python `message_queue_inmemory.py:100-118` (`start_background_task(
        // _run())`, whose comment says exactly this:
        // "Use create_task to prevent deadlock when the handler calls send()
        // internally").
        let shared = self.shared.clone();
        let consumer = tokio::spawn(async move {
            while let Some(mut message) = rx.recv().await {
                let payload = message.base().payload().clone();
                let handler = shared.handler.lock().await.clone();
                let Some(handler) = handler else {
                    continue;
                };
                tokio::spawn(async move {
                    match handler.handle(payload).await {
                        Ok(resp) => message.complete(resp),
                        Err(e) => {
                            {
                                let base = message.base_mut();
                                base.set_error_code(-1);
                                base.set_error_msg(e.message().to_string());
                            }
                            message.complete_error(e.message());
                        }
                    }
                });
            }
        });
        *self.consumer.lock().await = Some(consumer);
    }

    async fn deactivate(&self) {
        if !self.shared.active.swap(false, Ordering::SeqCst) {
            return;
        }
        let _ = self.shared.tx.lock().await.take();
        let handle = self.consumer.lock().await.take();
        if let Some(h) = handle {
            let _ = h.await;
        }
    }

    async fn is_active(&self) -> bool {
        self.shared.active.load(Ordering::SeqCst)
    }
}

// =========================================================================
// LocalMessageQueue (no-op stub)
// =========================================================================

/// No-op local message queue stub. Mirrors java `LocalMessageQueue` whose
/// `start`/`stop` are no-ops returning `true`.
#[derive(Debug, Clone, Copy)]
pub struct LocalMessageQueue;

impl LocalMessageQueue {
    pub fn new() -> Self {
        Self
    }
    pub fn start(&self) -> bool {
        true
    }
    pub fn stop(&self) -> bool {
        true
    }
}

impl Default for LocalMessageQueue {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::exception::BaseError;
    use futures::StreamExt;
    use std::time::Duration;

    #[test]
    fn local_message_queue_noop() {
        let mq = LocalMessageQueue::new();
        assert!(mq.start());
        assert!(mq.stop());
    }

    #[tokio::test]
    async fn subscribe_twice_errors() {
        let mq = MessageQueueInMemory::with_defaults();
        mq.start().await;
        let _ = mq.subscribe("topic").await.unwrap();
        match mq.subscribe("topic").await {
            Err(msg) => assert!(msg.contains("already subscribed")),
            Ok(_) => panic!("second subscribe should have errored"),
        }
    }

    #[tokio::test]
    async fn produce_routes_to_subscriber() {
        let mq = MessageQueueInMemory::with_defaults();
        mq.start().await;
        let sub = mq.subscribe("topic").await.unwrap();
        sub.set_message_handler(Arc::new(|p: Value| Ok::<Value, BaseError>(p)))
            .await;
        sub.activate().await;

        let (m, rx) = InvokeQueueMessage::with_payload("id", Value::from(42));
        mq.produce_message("topic", TypedMessage::Invoke(Box::new(m)))
            .await;
        let v = tokio::time::timeout(Duration::from_secs(2), rx)
            .await
            .expect("timed out")
            .expect("channel closed");
        assert_eq!(v, Value::from(42));
    }

    #[tokio::test]
    async fn push_message_assigns_uuid_when_empty() {
        // Exercises the empty-id uuid-assignment path in push_message via the
        // consumer routing the echoed payload back.
        let sub = SubscriptionInMemory::with_defaults();
        sub.set_message_handler(Arc::new(|p: Value| Ok::<Value, BaseError>(p)))
            .await;
        sub.activate().await;
        let (m, rx) = InvokeQueueMessage::with_payload("", Value::from("p"));
        sub.push_message(TypedMessage::Invoke(Box::new(m))).await;
        let v = tokio::time::timeout(Duration::from_secs(2), rx)
            .await
            .expect("timed out")
            .expect("channel closed");
        assert_eq!(v, Value::from("p"));
    }

    #[tokio::test]
    async fn stream_handler_routes_to_stream_message() {
        let mq = MessageQueueInMemory::with_defaults();
        mq.start().await;
        let sub = mq.subscribe("stream-topic").await.unwrap();
        struct StreamHdl;
        #[async_trait::async_trait]
        impl AsyncMessageHandler for StreamHdl {
            async fn handle(&self, _payload: Value) -> Result<HandlerResponse, BaseError> {
                let s = futures::stream::iter(vec![Value::from(1), Value::from(2)]);
                Ok(HandlerResponse::Stream(Box::pin(s)))
            }
        }
        sub.set_message_handler(Arc::new(StreamHdl)).await;
        sub.activate().await;
        let (m, rx) = StreamQueueMessage::new();
        mq.produce_message("stream-topic", TypedMessage::Stream(Box::new(m)))
            .await;
        let stream = tokio::time::timeout(Duration::from_secs(2), rx)
            .await
            .expect("timed out")
            .expect("channel closed");
        let collected: Vec<Value> = stream.collect().await;
        assert_eq!(collected, vec![Value::from(1), Value::from(2)]);
    }

    #[tokio::test]
    async fn no_subscriber_for_topic_warns() {
        let mq = MessageQueueInMemory::with_defaults();
        mq.start().await;
        let (m, _rx) = InvokeQueueMessage::with_payload("id", Value::from(1));
        // No subscriber registered; produce should not panic.
        mq.produce_message("ghost", TypedMessage::Invoke(Box::new(m)))
            .await;
        // Give the consumer a moment to log.
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    #[tokio::test]
    async fn unsubscribe_deactivates_subscription() {
        let mq = MessageQueueInMemory::with_defaults();
        mq.start().await;
        let sub = mq.subscribe("topic").await.unwrap();
        sub.set_message_handler(Arc::new(|p: Value| Ok::<Value, BaseError>(p)))
            .await;
        sub.activate().await;
        assert!(sub.is_active().await);
        mq.unsubscribe("topic").await;
        assert!(!sub.is_active().await);
    }

    #[tokio::test]
    async fn stop_clears_subscribers() {
        let mq = MessageQueueInMemory::with_defaults();
        mq.start().await;
        let _ = mq.subscribe("topic").await.unwrap();
        mq.stop().await;
        // After stop, the subscribers map is empty; a new subscribe on the
        // same topic succeeds (no "already subscribed" error).
        let _ = mq.subscribe("topic").await.unwrap();
    }

    #[tokio::test]
    async fn handler_may_reenter_its_own_subscription() {
        // A handler that produces another message onto the topic it is being
        // invoked from must not deadlock: the consume loop has to keep
        // draining while the handler runs (see the comment in `activate`).
        // Both messages are produced before either is consumed, so the
        // sub-request necessarily arrives while the first handler is live.
        let mq = MessageQueueInMemory::with_defaults();
        mq.start().await;
        let sub = mq.subscribe("t").await.unwrap();

        struct Reenter {
            mq: Arc<MessageQueueInMemory>,
        }
        #[async_trait::async_trait]
        impl AsyncMessageHandler for Reenter {
            async fn handle(&self, payload: Value) -> Result<HandlerResponse, BaseError> {
                if payload == Value::from("outer") {
                    let (inner, inner_rx) =
                        InvokeQueueMessage::with_payload("inner", Value::from("inner"));
                    self.mq
                        .produce_message("t", TypedMessage::Invoke(Box::new(inner)))
                        .await;
                    let response = inner_rx.await.expect("nested response");
                    return Ok(HandlerResponse::Value(response));
                }
                Ok(HandlerResponse::Value(Value::from("nested-done")))
            }
        }

        let echo_mq = Arc::new(mq);
        sub.set_message_handler(Arc::new(Reenter {
            mq: echo_mq.clone(),
        }))
        .await;
        sub.activate().await;

        let (outer, outer_rx) = InvokeQueueMessage::with_payload("outer", Value::from("outer"));
        echo_mq
            .produce_message("t", TypedMessage::Invoke(Box::new(outer)))
            .await;
        let response = tokio::time::timeout(Duration::from_secs(5), outer_rx)
            .await
            .expect("nested produce deadlocked")
            .expect("channel closed");
        assert_eq!(response, Value::from("nested-done"));
    }

    #[tokio::test]
    async fn handler_error_completes_error() {
        let mq = MessageQueueInMemory::with_defaults();
        mq.start().await;
        let sub = mq.subscribe("err-topic").await.unwrap();
        struct ErrHdl;
        #[async_trait::async_trait]
        impl AsyncMessageHandler for ErrHdl {
            async fn handle(&self, _payload: Value) -> Result<HandlerResponse, BaseError> {
                Err(crate::common::exception::build_error(
                    crate::common::exception::StatusCode::Error,
                    "boom",
                ))
            }
        }
        sub.set_message_handler(Arc::new(ErrHdl)).await;
        sub.activate().await;
        let (m, rx) = InvokeQueueMessage::with_payload("id", Value::Null);
        mq.produce_message("err-topic", TypedMessage::Invoke(Box::new(m)))
            .await;
        // Error path drops the sender → receiver gets RecvError.
        let res = tokio::time::timeout(Duration::from_secs(2), rx).await;
        assert!(res.is_ok(), "timeout");
        assert!(res.unwrap().is_err());
    }
}
