//! Message-queue subsystem (mirrors `com.openjiuwen.core.runner.mq`).
//!
//! Public surface:
//! - Message types: [`QueueMessage`], [`InvokeQueueMessage`],
//!   [`StreamQueueMessage`], [`TypedMessage`], [`HandlerResponse`],
//!   [`StreamResponse`].
//! - Handler: [`AsyncMessageHandler`] trait (+ blanket impl for sync
//!   `Fn(Value) -> Result<Value, BaseError>` closures).
//! - Queue: [`MessageQueueBase`] trait + [`MessageQueueInMemory`] impl +
//!   [`LocalMessageQueue`] no-op.
//! - Subscription: [`SubscriptionBase`] trait + [`SubscriptionInMemory`]
//!   impl.

pub mod handler;
pub mod message;
pub mod queue;

pub use handler::AsyncMessageHandler;
pub use message::{
    HandlerResponse, InvokeQueueMessage, QueueMessage, StreamQueueMessage, StreamResponse,
    TypedMessage,
};
pub use queue::{
    LocalMessageQueue, MessageQueueBase, MessageQueueInMemory, SubscriptionBase,
    SubscriptionInMemory, DEFAULT_QUEUE_MAX_SIZE, DEFAULT_TIMEOUT_MS,
};
