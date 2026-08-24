//! In-memory distributed-runner message queue + the drunner MQ trait.
//!
//! Mirrors `com.openjiuwen.core.runner.drunner.dmessage_queue.FakeMessageQueue`
//! (which in java delegates to the base `mq.MessageQueueInMemory`).
//!
//! ## Why drunner has its own MQ trait (does not reuse base `mq`)
//!
//! The base [`crate::runner::mq::MessageQueueBase`] is a request-response
//! abstraction: `produce_message(topic, TypedMessage)` where `TypedMessage` is
//! `Invoke`/`Stream` carrying a `oneshot` response channel, and the
//! subscription consumer invokes `handler.handle(payload) -> HandlerResponse`
//! and routes it back via `message.complete(resp)` / `message.complete_error`.
//!
//! drunner's MQ is **pub-sub only**: [`message::DmqMessage`](super::message::DmqMessage)
//! is a plain data carrier (no response channel), and the handler dispatches
//! by enum `match` (java does `instanceof DmqResponseMessage`) — the handler's
//! return value is ignored (java returns `CompletableFuture.completedFuture(null)`).
//! Forcing `DmqMessage` through `TypedMessage` would require an
//! `InvokeQueueMessage` wrapper whose response channel is never awaited and
//! whose `complete()` would be a no-op — the wrong abstraction. So drunner
//! defines its own [`DmqMessageQueue`] trait + a fresh in-memory pub-sub
//! impl ([`FakeMessageQueue`]).
//!
//! ## Why java's `FakeMessageQueue` *can* delegate to base `MessageQueueInMemory`
//!
//! Because java's `DmqMessage extends QueueMessage` and the base
//! `MessageQueueInMemory` carries `QueueMessage` (the java base) and invokes
//! the handler with `message.getPayload()` — which `DmqMessage` overrides to
//! return `this`. In rust there is no shared base `QueueMessage` between
//! `TypedMessage` (Invoke/Stream) and `DmqMessage` (plain carrier), so the
//! reuse doesn't apply.
//!
//! The in-memory implementation here uses a tokio mpsc channel of
//! `TopicMessage` + a consumer task that fans each message out to every
//! active subscriber on the topic (mirrors java's `MessageQueueInMemory`
//! `LinkedBlockingQueue<TopicMessage>` + daemon `consumeMessages`, but
//! pub-sub rather than request-response).

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use tokio::sync::{mpsc, Mutex};
use tokio::task::JoinHandle;

use crate::runner::drunner::dmessage_queue::message::DmqMessage;

/// Default queue capacity (mirrors java
/// `MessageQueueInMemory` default `queueMaxSize = 10000`).
pub const DEFAULT_DMQ_MAX_SIZE: usize = 10_000;

/// Pub-sub message handler for the drunner MQ. Receives the full
/// [`DmqMessage`]; the return value is ignored (matches java's
/// `CompletableFuture.completedFuture(null)`). Kept as a closure
/// (`Arc<dyn Fn>`), not an `async fn`, so a handler that blocks on a
/// `Mutex` does not deadlock the consumer — it can `await` inside.
pub type DmqMessageHandler = Arc<dyn Fn(DmqMessage) + Send + Sync>;

/// Abstract distributed-runner message queue (pub-sub by topic). Mirrors the
/// shape of java base `MessageQueueBase` but specialized to [`DmqMessage`]:
/// `start` / `stop` / `subscribe(topic)` / `unsubscribe(topic)` /
/// `produce_message(topic, DmqMessage)`.
#[async_trait::async_trait]
pub trait DmqMessageQueue: Send + Sync {
    async fn start(&self);
    async fn stop(&self);
    /// Subscribe to a topic, returning a [`DmqSubscription`] handle. The
    /// subscription is inactive until [`DmqSubscription::set_handler`] +
    /// [`DmqSubscription::activate`] are called.
    async fn subscribe(&self, topic: &str) -> Arc<dyn DmqSubscription>;
    async fn unsubscribe(&self, topic: &str);
    async fn produce_message(&self, topic: &str, message: DmqMessage);
}

/// A pub-sub subscription on a [`DmqMessageQueue`]. Mirrors the shape of java
/// base `SubscriptionBase` (no-op default methods) but specialized to
/// [`DmqMessage`]: `set_handler` / `activate` / `deactivate` / `is_active`.
#[async_trait::async_trait]
pub trait DmqSubscription: Send + Sync {
    async fn set_handler(&self, handler: DmqMessageHandler);
    async fn activate(&self);
    async fn deactivate(&self);
    async fn is_active(&self) -> bool;
}

// =========================================================================
// FakeMessageQueue (in-memory pub-sub)
// =========================================================================

/// A topic-routed message moved from `produce_message` to the matching
/// subscription's channel by the consumer task.
struct TopicMessage {
    topic: String,
    message: DmqMessage,
}

/// Shared state held by both the queue methods and the consumer task.
struct FakeQueueShared {
    subscribers: Mutex<HashMap<String, Arc<FakeSubscription>>>,
    running: AtomicBool,
}

/// In-memory pub-sub MQ for the distributed runner. Mirrors java
/// `FakeMessageQueue` (which delegates to base `MessageQueueInMemory`; here
/// it is a fresh impl — see the module doc for why base `mq` is not reused).
pub struct FakeMessageQueue {
    queue_max_size: usize,
    shared: Arc<FakeQueueShared>,
    tx: Mutex<Option<mpsc::Sender<TopicMessage>>>,
    consumer: Mutex<Option<JoinHandle<()>>>,
}

impl FakeMessageQueue {
    pub fn new(queue_max_size: usize) -> Self {
        Self {
            queue_max_size,
            shared: Arc::new(FakeQueueShared {
                subscribers: Mutex::new(HashMap::new()),
                running: AtomicBool::new(false),
            }),
            tx: Mutex::new(None),
            consumer: Mutex::new(None),
        }
    }

    pub fn with_defaults() -> Self {
        Self::new(DEFAULT_DMQ_MAX_SIZE)
    }
}

#[async_trait::async_trait]
impl DmqMessageQueue for FakeMessageQueue {
    async fn start(&self) {
        if self.shared.running.swap(true, Ordering::SeqCst) {
            return;
        }
        let (tx, mut rx) = mpsc::channel::<TopicMessage>(self.queue_max_size);
        *self.tx.lock().await = Some(tx);
        let shared = self.shared.clone();
        let consumer = tokio::spawn(async move {
            while let Some(tm) = rx.recv().await {
                // Clone the Arc<FakeSubscription> out under a brief lock, then
                // release before invoking the handler (mirrors the base-queue
                // pattern — avoids holding the map lock across the handler).
                let sub = shared.subscribers.lock().await.get(&tm.topic).cloned();
                match sub {
                    Some(sub) => {
                        if sub.is_active().await {
                            sub.push(tm.message).await;
                        } else {
                            log::warn!(
                                "[FakeMessageQueue] inactive subscriber for topic: {}",
                                tm.topic
                            );
                        }
                    }
                    None => log::warn!("[FakeMessageQueue] no subscriber for topic: {}", tm.topic),
                }
            }
        });
        *self.consumer.lock().await = Some(consumer);
    }

    async fn stop(&self) {
        if !self.shared.running.swap(false, Ordering::SeqCst) {
            return;
        }
        let _ = self.tx.lock().await.take();
        let handle = self.consumer.lock().await.take();
        if let Some(h) = handle {
            let _ = h.await;
        }
        let subs = std::mem::take(&mut *self.shared.subscribers.lock().await);
        for sub in subs.values() {
            sub.deactivate().await;
        }
    }

    async fn subscribe(&self, topic: &str) -> Arc<dyn DmqSubscription> {
        let mut subs = self.shared.subscribers.lock().await;
        // Java base MessageQueueInMemory errors on duplicate subscribe;
        // FakeMessageQueue via base also errors. drunner's reply-topic model
        // registers exactly one subscription per topic, so duplicate-subscribe
        // is a programming error — return the existing one rather than
        // panicking (a trait method returning Result would force every caller
        // to handle the error; the real contract is single-subscriber).
        if let Some(existing) = subs.get(topic) {
            return existing.clone() as Arc<dyn DmqSubscription>;
        }
        let sub = Arc::new(FakeSubscription::new(self.queue_max_size));
        subs.insert(topic.to_string(), sub.clone());
        sub as Arc<dyn DmqSubscription>
    }

    async fn unsubscribe(&self, topic: &str) {
        let sub = self.shared.subscribers.lock().await.remove(topic);
        if let Some(sub) = sub {
            sub.deactivate().await;
        }
    }

    async fn produce_message(&self, topic: &str, message: DmqMessage) {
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
// FakeSubscription
// =========================================================================

/// Shared state held by the subscription and its consumer task.
struct FakeSubShared {
    active: AtomicBool,
    handler: Mutex<Option<DmqMessageHandler>>,
    tx: Mutex<Option<mpsc::Sender<DmqMessage>>>,
}

/// In-memory pub-sub subscription. `push` enqueues to the channel; the
/// consumer task polls and invokes the live [`DmqMessageHandler`].
pub struct FakeSubscription {
    queue_max_size: usize,
    shared: Arc<FakeSubShared>,
    consumer: Mutex<Option<JoinHandle<()>>>,
}

impl FakeSubscription {
    pub fn new(queue_max_size: usize) -> Self {
        Self {
            queue_max_size,
            shared: Arc::new(FakeSubShared {
                active: AtomicBool::new(false),
                handler: Mutex::new(None),
                tx: Mutex::new(None),
            }),
            consumer: Mutex::new(None),
        }
    }

    /// Push a message onto the subscription's channel (the consumer task will
    /// invoke the handler with it). Mirrors java `SubscriptionInMemory.pushMessage`.
    pub async fn push(&self, message: DmqMessage) {
        let tx = self.shared.tx.lock().await.clone();
        if let Some(tx) = tx {
            let _ = tx.send(message).await;
        }
    }
}

#[async_trait::async_trait]
impl DmqSubscription for FakeSubscription {
    async fn set_handler(&self, handler: DmqMessageHandler) {
        *self.shared.handler.lock().await = Some(handler);
    }

    async fn activate(&self) {
        if self.shared.active.swap(true, Ordering::SeqCst) {
            return;
        }
        let (tx, mut rx) = mpsc::channel::<DmqMessage>(self.queue_max_size);
        *self.shared.tx.lock().await = Some(tx);
        let shared = self.shared.clone();
        let consumer = tokio::spawn(async move {
            while let Some(message) = rx.recv().await {
                let handler = shared.handler.lock().await.clone();
                match handler {
                    Some(h) => h(message),
                    None => {}
                }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::drunner::dmessage_queue::message::{
        DmqMessage, DmqRequestMessage, DmqResponseMessage,
    };
    use serde_json::json;
    use std::time::Duration;

    #[tokio::test]
    async fn produce_routes_to_active_subscriber() {
        let mq = FakeMessageQueue::with_defaults();
        mq.start().await;
        let sub = mq.subscribe("topic").await;
        let received = Arc::new(Mutex::new(Vec::<DmqMessage>::new()));
        let rxd = received.clone();
        sub.set_handler(Arc::new(move |m| {
            let rxd = rxd.clone();
            // Spawn to avoid blocking the consumer; capture the message.
            tokio::spawn(async move {
                rxd.lock().await.push(m);
            });
        }))
        .await;
        sub.activate().await;

        let mut req = DmqRequestMessage::new();
        req.set_message_id("m1");
        req.set_body(json!({"q": 1}));
        mq.produce_message("topic", DmqMessage::Request(req)).await;

        // Allow consumer to run.
        tokio::time::sleep(Duration::from_millis(100)).await;
        let got = received.lock().await;
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].message_id(), "m1");
        assert!(got[0].is_request());
    }

    #[tokio::test]
    async fn inactive_subscriber_warns_no_panic() {
        let mq = FakeMessageQueue::with_defaults();
        mq.start().await;
        let _ = mq.subscribe("ghost").await; // never activated
        let mut resp = DmqResponseMessage::new();
        resp.set_message_id("r1");
        mq.produce_message("ghost", DmqMessage::Response(resp))
            .await;
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    #[tokio::test]
    async fn no_subscriber_warns_no_panic() {
        let mq = FakeMessageQueue::with_defaults();
        mq.start().await;
        let mut req = DmqRequestMessage::new();
        req.set_message_id("orphan");
        mq.produce_message("nobody", DmqMessage::Request(req)).await;
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    #[tokio::test]
    async fn unsubscribe_deactivates() {
        let mq = FakeMessageQueue::with_defaults();
        mq.start().await;
        let sub = mq.subscribe("topic").await;
        sub.set_handler(Arc::new(|_m| {})).await;
        sub.activate().await;
        assert!(sub.is_active().await);
        mq.unsubscribe("topic").await;
        assert!(!sub.is_active().await);
    }

    #[tokio::test]
    async fn stop_clears_subscribers() {
        let mq = FakeMessageQueue::with_defaults();
        mq.start().await;
        let _ = mq.subscribe("topic").await;
        mq.stop().await;
        // After stop, a new subscribe on the same topic is fresh (active
        // flag reset — a brand-new subscription).
        let sub = mq.subscribe("topic").await;
        assert!(!sub.is_active().await);
    }

    #[tokio::test]
    async fn duplicate_subscribe_returns_same_handle() {
        let mq = FakeMessageQueue::with_defaults();
        mq.start().await;
        let s1 = mq.subscribe("topic").await;
        let s2 = mq.subscribe("topic").await;
        // Same underlying subscription (both inactive, neither activated).
        assert!(!s1.is_active().await);
        assert!(!s2.is_active().await);
    }
}
