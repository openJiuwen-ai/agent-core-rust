//! Tool-call sub-package (Java `com.openjiuwen.core.operator.tool_call`).
//!
//! Minimal SPI for tool invocation used by [`ToolCallOperator`]:
//! - [`ToolExecutor`] — router-mode executor for tool-call batches.
//! - [`ToolRegistry`] — minimal tool-registry contract (tool descriptions).

pub mod tool_call_operator;
pub mod tool_execution_result;

pub use tool_call_operator::ToolCallOperator;
pub use tool_execution_result::ToolExecutionResult;

use std::collections::HashMap;
use std::sync::Arc;

use async_trait::async_trait;
use serde_json::Value;

use crate::common::exception::BaseError;
use crate::foundation::tool::Tool;
use crate::session::SessionApi;

/// Router-mode executor for tool-call batches (Java
/// `com.openjiuwen.core.operator.tool_call.ToolExecutor`, `@FunctionalInterface`).
///
/// Java `execute(Object toolCall, Session session)` → Rust `async fn execute`,
/// with the tool-call carried as an opaque `Value` (Java `Object`).
#[async_trait]
pub trait ToolExecutor: Send + Sync {
    /// Execute a single tool call, returning the result + emitted tool message.
    async fn execute(
        &self,
        tool_call: Value,
        session: &dyn SessionApi,
    ) -> Result<ToolExecutionResult, BaseError>;
}

/// Minimal tool-registry contract (Java
/// `com.openjiuwen.core.operator.tool_call.ToolRegistry`).
///
/// Java returns `Map<String, Tool>` / `List<Map<String,Object>>`; Rust uses
/// `HashMap<String, Arc<dyn Tool>>` / `Vec<Value>` for the same shape.
pub trait ToolRegistry: Send + Sync {
    /// Tool definitions (Java default `List.of()`).
    fn get_tool_defs(&self) -> Vec<Value> {
        Vec::new()
    }

    /// Registered tools keyed by name (Java default `Map.of()`).
    fn get_tools(&self) -> HashMap<String, Arc<dyn Tool>> {
        HashMap::new()
    }

    /// Update a tool's description (Java `setToolDescription(toolName, description)`).
    fn set_tool_description(&self, _tool_name: &str, _description: &str) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Compile-time check: `Arc<dyn ToolExecutor>` / `Arc<dyn ToolRegistry>`
    /// are holdable (the shapes `ToolCallOperator` stores).
    #[test]
    fn tool_spi_traits_object_safe() {
        struct NoopExecutor;
        #[async_trait]
        impl ToolExecutor for NoopExecutor {
            async fn execute(
                &self,
                _tool_call: Value,
                _session: &dyn SessionApi,
            ) -> Result<ToolExecutionResult, BaseError> {
                Ok(ToolExecutionResult {
                    result: Value::Null,
                    tool_message: crate::foundation::llm::message::ToolMessage::new("id", ""),
                })
            }
        }
        let _: Arc<dyn ToolExecutor> = Arc::new(NoopExecutor);

        struct NoopRegistry;
        impl ToolRegistry for NoopRegistry {}
        let _: Arc<dyn ToolRegistry> = Arc::new(NoopRegistry);
    }
}
