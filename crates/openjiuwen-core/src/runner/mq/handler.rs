//! Async message handler trait.
//!
//! Mirrors java `com.openjiuwen.core.runner.mq.AsyncMessageHandler<T, R>` —
//! a `@FunctionalInterface` whose `handle(message)` returns a
//! `CompletableFuture<R>`. In rust the handler is an async-trait method
//! returning `Result<Value, BaseError>`; the `Value`-typed return unifies
//! the invoke (single value) and stream (a `Value` that the subscription
//! may interpret as a stream source) response shapes — the concrete message
//! type at the subscription site decides how to route the result.

use crate::common::exception::BaseError;
use crate::runner::mq::message::HandlerResponse;
use serde_json::Value;

/// Asynchronous message handler.
///
/// Mirrors java `AsyncMessageHandler<T, R>` where `T = Object` (rust
/// `Value`) and `R = Object` (rust [`HandlerResponse`] — either a single
/// `Value` or a stream). The handler is object-safe so a subscription can
/// hold `Arc<dyn AsyncMessageHandler>`.
#[async_trait::async_trait]
pub trait AsyncMessageHandler: Send + Sync {
    /// Process a message asynchronously. Returns the response (value or
    /// stream) or an error; the subscription routes the result to the
    /// message's response channel.
    async fn handle(&self, payload: Value) -> Result<HandlerResponse, BaseError>;
}

/// Convenience blanket impl for sync closures `Fn(Value) -> Result<Value, BaseError>`
/// (covers the common invoke-handler shape). The closure returns a single
/// value, wrapped as [`HandlerResponse::Value`].
#[async_trait::async_trait]
impl<F> AsyncMessageHandler for F
where
    F: Fn(Value) -> Result<Value, BaseError> + Send + Sync,
{
    async fn handle(&self, payload: Value) -> Result<HandlerResponse, BaseError> {
        (self)(payload).map(HandlerResponse::Value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn closure_handler_returns_value() {
        let h = |payload: Value| -> Result<Value, BaseError> {
            Ok(payload)
        };
        let r = h.handle(Value::from(42)).await.unwrap();
        match r {
            HandlerResponse::Value(v) => assert_eq!(v, Value::from(42)),
            _ => panic!("expected value"),
        }
    }

    #[tokio::test]
    async fn custom_handler_struct() {
        struct Doubler;
        #[async_trait::async_trait]
        impl AsyncMessageHandler for Doubler {
            async fn handle(&self, payload: Value) -> Result<HandlerResponse, BaseError> {
                let n = payload.as_i64().unwrap_or(0) * 2;
                Ok(HandlerResponse::Value(Value::from(n)))
            }
        }
        let h = Doubler;
        let r = h.handle(Value::from(5)).await.unwrap();
        match r {
            HandlerResponse::Value(v) => assert_eq!(v, Value::from(10)),
            _ => panic!("expected value"),
        }
        // Object-safe: holds as Arc<dyn AsyncMessageHandler>.
        let _boxed: Arc<dyn AsyncMessageHandler> = std::sync::Arc::new(Doubler);
    }

    use std::sync::Arc;
}
