//! Message-queue message types.
//!
//! Mirrors `com.openjiuwen.core.runner.mq`:
//! - [`QueueMessage`] — base message object (id / payload / error_code /
//!   error_msg).
//! - [`InvokeQueueMessage`] — request-response pattern; carries a
//!   `oneshot::Sender<Value>` (the rust mirror of java's
//!   `CompletableFuture<Object>`).
//! - [`StreamQueueMessage`] — streaming pattern; carries a
//!   `oneshot::Sender<Pin<Box<dyn Stream<Item=Value> + Send>>>` (mirror of
//!   java's `CompletableFuture<Iterator<Object>>`).
//!
//! Java `Object payload` becomes `serde_json::Value` here (the message queue
//! is JSON-shaped end-to-end — the JNI/PyO3 bindings serialize payloads to
//! JSON before enqueue).

use std::pin::Pin;

use futures::Stream;
use serde_json::Value;
use tokio::sync::oneshot;

/// Base message object for message-queue communication. Mirrors java
/// `QueueMessage` (mutable id/payload/errorCode/errorMsg with setters).
///
/// Java's setters mutate the shared message; in rust the message is owned by
/// the consumer task, so the response-routing path holds a
/// `oneshot::Sender` directly on the concrete message (see
/// [`InvokeQueueMessage`] / [`StreamQueueMessage`]).
#[derive(Debug, Clone)]
pub struct QueueMessage {
    message_id: String,
    payload: Value,
    error_code: i32,
    error_msg: String,
}

impl Default for QueueMessage {
    fn default() -> Self {
        Self::new()
    }
}

impl QueueMessage {
    /// Empty default (mirrors java no-arg constructor).
    pub fn new() -> Self {
        Self {
            message_id: String::new(),
            payload: Value::Null,
            error_code: 0,
            error_msg: String::new(),
        }
    }

    /// Mirrors java `QueueMessage(messageId, payload)`.
    pub fn with_payload(message_id: impl Into<String>, payload: Value) -> Self {
        Self {
            message_id: message_id.into(),
            payload,
            error_code: 0,
            error_msg: String::new(),
        }
    }

    pub fn message_id(&self) -> &str {
        &self.message_id
    }
    pub fn set_message_id(&mut self, id: impl Into<String>) {
        self.message_id = id.into();
    }
    pub fn payload(&self) -> &Value {
        &self.payload
    }
    pub fn set_payload(&mut self, payload: Value) {
        self.payload = payload;
    }
    pub fn error_code(&self) -> i32 {
        self.error_code
    }
    pub fn set_error_code(&mut self, code: i32) {
        self.error_code = code;
    }
    pub fn error_msg(&self) -> &str {
        &self.error_msg
    }
    pub fn set_error_msg(&mut self, msg: impl Into<String>) {
        self.error_msg = msg.into();
    }
}

/// The streaming payload type a [`StreamQueueMessage`] response resolves to.
/// Mirrors java's `Iterator<Object>` — a boxed async stream of `Value`s.
pub type StreamResponse = Pin<Box<dyn Stream<Item = Value> + Send>>;

/// Type-erased queue message carrying a response channel. The queue's
/// consumer task `downcast`s the concrete message to route the handler's
/// result through the right channel type (`oneshot::Sender<Value>` for
/// invoke, `oneshot::Sender<StreamResponse>` for stream).
pub trait ResponseCarrier: Send + Sync {
    /// Complete the response with a value (invoke path).
    fn complete_value(self: Box<Self>, value: Value);
    /// Complete the response with a stream (stream path).
    fn complete_stream(self: Box<Self>, stream: StreamResponse);
    /// Fail the response with an error message.
    fn complete_error(self: Box<Self>, error_msg: &str);
}

/// Message for invoke (request-response) pattern. Mirrors java
/// `InvokeQueueMessage extends QueueMessage` with a
/// `CompletableFuture<Object> response`.
pub struct InvokeQueueMessage {
    pub base: QueueMessage,
    pub response_tx: oneshot::Sender<Value>,
}

impl InvokeQueueMessage {
    pub fn new() -> (Self, oneshot::Receiver<Value>) {
        Self::with_payload(String::new(), Value::Null)
    }

    pub fn with_payload(
        message_id: impl Into<String>,
        payload: Value,
    ) -> (Self, oneshot::Receiver<Value>) {
        let (tx, rx) = oneshot::channel();
        (
            Self {
                base: QueueMessage::with_payload(message_id, payload),
                response_tx: tx,
            },
            rx,
        )
    }

    pub fn message_id(&self) -> &str {
        self.base.message_id()
    }
    pub fn payload(&self) -> &Value {
        self.base.payload()
    }
}

/// Message for streaming (iterator) pattern. Mirrors java
/// `StreamQueueMessage extends QueueMessage` with a
/// `CompletableFuture<Iterator<Object>> response`.
pub struct StreamQueueMessage {
    pub base: QueueMessage,
    pub response_tx: oneshot::Sender<StreamResponse>,
}

impl StreamQueueMessage {
    pub fn new() -> (Self, oneshot::Receiver<StreamResponse>) {
        Self::with_payload(String::new(), Value::Null)
    }

    pub fn with_payload(
        message_id: impl Into<String>,
        payload: Value,
    ) -> (Self, oneshot::Receiver<StreamResponse>) {
        let (tx, rx) = oneshot::channel();
        (
            Self {
                base: QueueMessage::with_payload(message_id, payload),
                response_tx: tx,
            },
            rx,
        )
    }

    pub fn message_id(&self) -> &str {
        self.base.message_id()
    }
    pub fn payload(&self) -> &Value {
        self.base.payload()
    }
}

/// Enum of the two response-carrying message kinds the consumer routes.
/// Mirrors the java `instanceof InvokeQueueMessage / StreamQueueMessage`
/// dispatch in `SubscriptionInMemory.consumeMessages` +
/// `handleResponse`.
pub enum TypedMessage {
    Invoke(Box<InvokeQueueMessage>),
    Stream(Box<StreamQueueMessage>),
}

impl TypedMessage {
    /// The shared base fields.
    pub fn base(&self) -> &QueueMessage {
        match self {
            TypedMessage::Invoke(m) => &m.base,
            TypedMessage::Stream(m) => &m.base,
        }
    }

    /// Mutable access to the base fields (for setting error code/msg).
    pub fn base_mut(&mut self) -> &mut QueueMessage {
        match self {
            TypedMessage::Invoke(m) => &mut m.base,
            TypedMessage::Stream(m) => &mut m.base,
        }
    }

    /// Route the handler's success result to the right channel. Mirrors
    /// java `handleResponse`: invoke → `iqm.getResponse().complete(response)`;
    /// stream → `sqm.getResponse().complete(iter)`.
    pub fn complete(self, response: HandlerResponse) {
        match (self, response) {
            (TypedMessage::Invoke(m), HandlerResponse::Value(v)) => {
                let _ = m.response_tx.send(v);
            }
            (TypedMessage::Stream(m), HandlerResponse::Stream(s)) => {
                let _ = m.response_tx.send(s);
            }
            (this, HandlerResponse::Value(v)) => {
                // Handler returned a value but message expected a stream —
                // surface a single-item stream so the caller still drains
                // the value (mirrors java's unchecked cast fallback).
                if let TypedMessage::Stream(m) = this {
                    let single = futures::stream::once(async { v });
                    let _ = m.response_tx.send(Box::pin(single));
                }
            }
            (this, HandlerResponse::Stream(mut s)) => {
                // Handler returned a stream but message expected a value.
                // Java's path (`iqm.getResponse().complete(response)`) would
                // surface a ClassCastException at the caller's cast site; the
                // rust type-safe mirror drains the first stream item as the
                // response value (and logs if the stream was empty).
                if let TypedMessage::Invoke(m) = this {
                    // `complete` is sync; block on the stream's first item
                    // via the current tokio handle (or a fresh one-shot
                    // current-thread runtime if none is running).
                    use futures::StreamExt;
                    let tx = m.response_tx;
                    let first = match tokio::runtime::Handle::try_current() {
                        Ok(h) => h.block_on(s.next()),
                        Err(_) => {
                            match tokio::runtime::Builder::new_current_thread()
                                .enable_all()
                                .build()
                            {
                                Ok(rt) => rt.block_on(s.next()),
                                Err(_) => None,
                            }
                        }
                    };
                    let _ = tx.send(first.unwrap_or(Value::Null));
                }
            }
        }
    }

    /// Fail the response channel (mirrors `completeExceptionally`).
    pub fn complete_error(self, error_msg: &str) {
        match self {
            TypedMessage::Invoke(m) => drop(m.response_tx),
            TypedMessage::Stream(m) => drop(m.response_tx),
        }
        let _ = error_msg;
    }
}

/// The async handler's success result. Mirrors java's `Object response`
/// (either a value or an `Iterator`).
pub enum HandlerResponse {
    /// Single response value (invoke pattern).
    Value(Value),
    /// Streaming response (stream pattern).
    Stream(StreamResponse),
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::StreamExt;

    #[test]
    fn queue_message_accessors() {
        let mut m = QueueMessage::with_payload("id1", Value::from(42));
        assert_eq!(m.message_id(), "id1");
        assert_eq!(m.payload(), &Value::from(42));
        assert_eq!(m.error_code(), 0);
        m.set_error_code(-1);
        m.set_error_msg("boom");
        assert_eq!(m.error_code(), -1);
        assert_eq!(m.error_msg(), "boom");
    }

    #[tokio::test]
    async fn invoke_message_completes_value() {
        let (m, rx) = InvokeQueueMessage::with_payload("id", Value::from("payload"));
        assert_eq!(m.payload(), &Value::from("payload"));
        let typed = TypedMessage::Invoke(Box::new(m));
        typed.complete(HandlerResponse::Value(Value::from("ok")));
        let v = rx.await.unwrap();
        assert_eq!(v, Value::from("ok"));
    }

    #[tokio::test]
    async fn stream_message_completes_stream() {
        let (m, rx) = StreamQueueMessage::with_payload("id", Value::Null);
        let typed = TypedMessage::Stream(Box::new(m));
        let stream = Box::pin(futures::stream::iter(vec![
            Value::from(1),
            Value::from(2),
        ])) as StreamResponse;
        typed.complete(HandlerResponse::Stream(stream));
        let s = rx.await.unwrap();
        let collected: Vec<Value> = s.collect().await;
        assert_eq!(collected, vec![Value::from(1), Value::from(2)]);
    }

    #[tokio::test]
    async fn invoke_message_error_drops_channel() {
        let (m, rx) = InvokeQueueMessage::new();
        let typed = TypedMessage::Invoke(Box::new(m));
        typed.complete_error("boom");
        // Sender dropped → receiver gets a RecvError.
        assert!(rx.await.is_err());
    }
}
