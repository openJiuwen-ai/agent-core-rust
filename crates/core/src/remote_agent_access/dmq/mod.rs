//! Distributed message queue abstraction — mirrors
//! `com.openjiuwen.core.runner.drunner.dmessage_queue`.
//!
//! Distinct from the base MQ in [`crate::common::message_queue`]: that module is a
//! request-response abstraction (`MessageQueueBase` + `TypedMessage` Invoke /
//! Stream with oneshot response channels). This module is pub-sub —
//! [`message::DmqMessage`] is a plain data carrier, handlers dispatch via
//! enum `match` (java does `instanceof`), and responses are routed back via a
//! reply-topic rather than a response channel. So the two abstractions are
//! kept separate: drunner has its own message types + handler shape, and
//! [`fake::FakeMessageQueue`] uses a fresh tokio mpsc pub-sub (the base
//! [`MessageQueueInMemory`](crate::common::message_queue::MessageQueueInMemory) is too coupled to Invoke /
//! Stream response routing to reuse here).
//!
//! Sub-modules:
//! - [`message`] — `DmqMessage` / `DmqRequestMessage` / `DmqResponseMessage` /
//!   `DMessageType` / `ResultType`.
//! - [`serializer`] — `MessageSerializer` (serde replaces Jackson).
//! - [`factory`] — `MessageQueueFactory` (Pulsar via trait provider registry,
//!   not reflection).
//! - [`fake`] — `FakeMessageQueue` in-memory pub-sub for tests / local mode +
//!   the drunner MQ trait `DmqMessageQueue` / `DmqSubscription`.
//! - `dsubscription` — `ReplyTopicSubscription` / `ResponseCollector` /
//!   `CancelEvent` / `CancelReason`.

pub mod bus;
pub mod dsubscription;
pub mod factory;
pub mod fake;
pub mod message;
pub mod serializer;
