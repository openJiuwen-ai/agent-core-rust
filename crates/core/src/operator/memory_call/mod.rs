//! Memory-call sub-package (Java `com.openjiuwen.core.operator.memory_call`).
//!
//! Minimal SPI for memory invocation used by [`MemoryCallOperator`]:
//! - [`MemoryOperation`] — the memory contract (`invoke` / optional `stream`).
//! - [`MemoryInvoker`] — a callback hook for non-standard invocation flows.

pub mod memory_call_operator;

pub use memory_call_operator::MemoryCallOperator;

use std::collections::HashMap;

use async_trait::async_trait;
use serde_json::Value;

use crate::common::exception::BaseError;
use crate::operator::OperatorStream;

/// Minimal memory contract required by `MemoryCallOperator` (Java
/// `com.openjiuwen.core.operator.memory_call.MemoryOperation`).
#[async_trait]
pub trait MemoryOperation: Send + Sync {
    /// Invoke the memory operation (Java `invoke(inputs, kwargs)`).
    async fn invoke(
        &self,
        inputs: &HashMap<String, Value>,
        kwargs: &HashMap<String, Value>,
    ) -> Result<Value, BaseError>;

    /// Whether this memory operation supports streaming (Java default: `false`).
    fn supports_stream(&self) -> bool {
        false
    }

    /// Streaming invocation (Java default: throws `UnsupportedOperationException`).
    async fn stream(
        &self,
        _inputs: &HashMap<String, Value>,
        _kwargs: &HashMap<String, Value>,
    ) -> Result<OperatorStream<Value>, BaseError> {
        Err(crate::common::exception::build_error(
            crate::common::exception::StatusCode::Error,
            "memory stream not implemented (Rust sink mirrors java UnsupportedOperationException)",
        ))
    }
}

/// Callback hook for non-standard memory invocation flows (Java
/// `com.openjiuwen.core.operator.memory_call.MemoryInvoker`, `@FunctionalInterface`).
///
/// Java's single method `Object invoke(Map inputs) throws Exception` becomes an
/// `async_trait` with one method.
#[async_trait]
pub trait MemoryInvoker: Send + Sync {
    /// Invoke the memory flow (Java `invoke(inputs)`).
    async fn invoke(&self, inputs: &HashMap<String, Value>) -> Result<Value, BaseError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Compile-time check: `Arc<dyn MemoryOperation>` / `Arc<dyn MemoryInvoker>`
    /// are holdable (the shapes `MemoryCallOperator` will store).
    #[test]
    fn memory_spi_traits_object_safe() {
        struct NoopMemory;
        #[async_trait]
        impl MemoryOperation for NoopMemory {
            async fn invoke(
                &self,
                _inputs: &HashMap<String, Value>,
                _kwargs: &HashMap<String, Value>,
            ) -> Result<Value, BaseError> {
                Ok(Value::Null)
            }
        }
        let _: std::sync::Arc<dyn MemoryOperation> = std::sync::Arc::new(NoopMemory);

        struct NoopInvoker;
        #[async_trait]
        impl MemoryInvoker for NoopInvoker {
            async fn invoke(&self, _inputs: &HashMap<String, Value>) -> Result<Value, BaseError> {
                Ok(Value::Null)
            }
        }
        let _: std::sync::Arc<dyn MemoryInvoker> = std::sync::Arc::new(NoopInvoker);
    }
}
