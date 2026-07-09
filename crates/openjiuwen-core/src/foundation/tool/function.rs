use async_trait::async_trait;
use std::sync::Arc;

use crate::common::exception::{BaseError, StatusCode};
use crate::foundation::tool::base::{Tool, ToolCard};

type SyncHandler = Arc<dyn Fn(serde_json::Value) -> Result<serde_json::Value, BaseError> + Send + Sync>;
type AsyncHandler = Arc<dyn Fn(serde_json::Value) -> tokio::task::JoinHandle<Result<serde_json::Value, BaseError>> + Send + Sync>;

/// A simple function-based tool that wraps a sync or async function.
pub struct LocalFunction {
    card: ToolCard,
    handler: SyncHandler,
}

impl LocalFunction {
    /// Create a LocalFunction from a synchronous handler.
    pub fn new(
        card: ToolCard,
        handler: impl Fn(serde_json::Value) -> Result<serde_json::Value, BaseError> + Send + Sync + 'static,
    ) -> Self {
        Self {
            card,
            handler: Arc::new(handler),
        }
    }
}

#[async_trait]
impl Tool for LocalFunction {
    fn card(&self) -> &ToolCard {
        &self.card
    }

    async fn invoke(&self, inputs: serde_json::Value) -> Result<serde_json::Value, BaseError> {
        (self.handler)(inputs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::exception::{StatusCode, build_error};

    #[tokio::test]
    async fn local_function_invoke() {
        let card = ToolCard::new("echo", "echo", "returns input");
        let func = LocalFunction::new(card, |inputs| Ok(inputs));

        let result = func.invoke(serde_json::json!({"msg": "hello"})).await;
        assert!(result.is_ok());
        assert_eq!(result.unwrap()["msg"], "hello");
    }

    #[tokio::test]
    async fn local_function_invoke_error() {
        let card = ToolCard::new("fail", "fail", "always fails");
        let func = LocalFunction::new(card, |_inputs| {
            Err(build_error(StatusCode::ToolExecutionError, "intentional fail"))
        });

        let result = func.invoke(serde_json::json!({})).await;
        assert!(result.is_err());
    }
}
