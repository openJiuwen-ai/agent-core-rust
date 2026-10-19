use async_trait::async_trait;
use std::sync::Arc;

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::common::utils::format_with_schema;
use crate::tools::tool_card::{Tool, ToolCard};

type SyncHandler =
    Arc<dyn Fn(serde_json::Value) -> Result<serde_json::Value, BaseError> + Send + Sync>;
/// Context-aware handler taking (inputs, kwargs) — mirrors Java
/// `LocalFunction.ContextFunction` (BiFunction<Map, Map, Object>). The
/// `kwargs` map carries per-call overrides (timeout / skip_none_value /
/// skip_inputs_validate / raise_for_status / session ...).
type SyncContextHandler = Arc<
    dyn Fn(serde_json::Value, serde_json::Value) -> Result<serde_json::Value, BaseError>
        + Send
        + Sync,
>;

/// A simple function-based tool that wraps a sync or async function.
///
/// Mirrors Java `com.openjiuwen.core.foundation.tool.function.LocalFunction`:
/// - `new(card, func)` — single-arg handler (Java `Function<Map, Object>`).
/// - `new_with_context(card, contextFunc)` — two-arg handler `(inputs, kwargs)`
///   (Java `ContextFunction` BiFunction). Used when a tool needs per-call
///   kwargs (timeout, session binding, skip flags).
///
/// `invoke` formats `inputs` against `card.input_params` via
/// `SchemaUtils.format_with_schema` (skipped when input_params is empty/absent,
/// matching Java's guard). `invoke_as_stream` does type dispatch: if the
/// handler returns a JSON array, each element becomes one stream chunk;
/// otherwise the tool is not a streaming function and returns
/// `ToolStreamNotSupported` (mirrors Java `stream()` throwing).
pub struct LocalFunction {
    card: ToolCard,
    handler: LocalFunctionHandler,
}

enum LocalFunctionHandler {
    /// Single-arg handler — Java `Function<Map, Object>`.
    Simple(SyncHandler),
    /// Context-aware handler — Java `ContextFunction` BiFunction.
    Context(SyncContextHandler),
}

impl LocalFunction {
    /// Create a LocalFunction from a synchronous single-arg handler.
    pub fn new(
        card: ToolCard,
        handler: impl Fn(serde_json::Value) -> Result<serde_json::Value, BaseError>
            + Send
            + Sync
            + 'static,
    ) -> Self {
        Self {
            card,
            handler: LocalFunctionHandler::Simple(Arc::new(handler)),
        }
    }

    /// Create a LocalFunction from a context-aware handler taking
    /// `(inputs, kwargs)`. Mirrors Java
    /// `LocalFunction(ToolCard card, ContextFunction contextFunc)`.
    pub fn new_with_context(
        card: ToolCard,
        context_handler: impl Fn(serde_json::Value, serde_json::Value) -> Result<serde_json::Value, BaseError>
            + Send
            + Sync
            + 'static,
    ) -> Self {
        Self {
            card,
            handler: LocalFunctionHandler::Context(Arc::new(context_handler)),
        }
    }

    /// Format inputs against the card's input_params schema, when non-empty.
    /// Mirrors Java `LocalFunction.validateInputs`.
    fn validate_inputs(&self, inputs: serde_json::Value) -> Result<serde_json::Value, BaseError> {
        let params = &self.card.input_params;
        if !params.is_null() && params.is_object() {
            let map = params.as_object().unwrap();
            if !map.is_empty() {
                return format_with_schema(&inputs, params);
            }
        }
        Ok(inputs)
    }

    /// Run the synchronous handler on the blocking pool so the async wrapper
    /// can enforce a timeout. Falls back to inline execution when no Tokio
    /// runtime is available (non-Tokio tests/hosts).
    async fn run_handler(
        &self,
        validated: serde_json::Value,
    ) -> Result<serde_json::Value, BaseError> {
        match &self.handler {
            LocalFunctionHandler::Simple(h) => {
                let h = Arc::clone(h);
                match tokio::runtime::Handle::try_current() {
                    Ok(handle) => handle
                        .spawn_blocking(move || h(validated))
                        .await
                        .map_err(|e| {
                            build_error(
                                StatusCode::ToolExecutionError,
                                format!("LocalFunction handler join failed: {e}"),
                            )
                        })?,
                    Err(_) => h(validated),
                }
            }
            LocalFunctionHandler::Context(h) => {
                let h = Arc::clone(h);
                match tokio::runtime::Handle::try_current() {
                    Ok(handle) => handle
                        .spawn_blocking(move || h(validated, serde_json::Value::Null))
                        .await
                        .map_err(|e| {
                            build_error(
                                StatusCode::ToolExecutionError,
                                format!("LocalFunction handler join failed: {e}"),
                            )
                        })?,
                    Err(_) => h(validated, serde_json::Value::Null),
                }
            }
        }
    }
}

/// Human-readable kind name for a serde_json::Value (for error messages).
fn value_kind(v: &serde_json::Value) -> &'static str {
    match v {
        serde_json::Value::Null => "null",
        serde_json::Value::Bool(_) => "bool",
        serde_json::Value::Number(_) => "number",
        serde_json::Value::String(_) => "string",
        serde_json::Value::Array(_) => "array",
        serde_json::Value::Object(_) => "object",
    }
}

#[async_trait]
impl Tool for LocalFunction {
    fn card(&self) -> &ToolCard {
        &self.card
    }

    async fn invoke_inner(&self, inputs: serde_json::Value) -> Result<serde_json::Value, BaseError> {
        let validated = self.validate_inputs(inputs)?;
        self.run_handler(validated).await
    }

    /// Streaming dispatch — mirrors Java `LocalFunction.stream`:
    /// - array result -> one chunk per element
    /// - non-array result -> `ToolStreamNotSupported` (the handler is not a
    ///   streaming function)
    async fn invoke_as_stream_inner(
        &self,
        inputs: serde_json::Value,
    ) -> Vec<Result<serde_json::Value, BaseError>> {
        let validated = match self.validate_inputs(inputs) {
            Ok(v) => v,
            Err(e) => return vec![Err(e)],
        };
        let result = self.run_handler(validated).await;
        match result {
            Ok(serde_json::Value::Array(items)) => items.into_iter().map(Ok).collect(),
            Ok(other) => vec![Err(build_error(
                StatusCode::ToolStreamNotSupported,
                format!(
                    "func returned non-array result, not a streaming function: {} (value_kind={})",
                    self.card.name(),
                    value_kind(&other)
                ),
            ))],
            Err(e) => vec![Err(e)],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::exception::{build_error, StatusCode};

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
            Err(build_error(
                StatusCode::ToolExecutionError,
                "intentional fail",
            ))
        });

        let result = func.invoke(serde_json::json!({})).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn local_function_context_handler_receives_inputs() {
        // Context variant: handler returns kwargs echoed alongside inputs.
        let card = ToolCard::new("ctx", "ctx", "context func");
        let func = LocalFunction::new_with_context(card, |inputs, _kwargs| Ok(inputs));
        let r = func.invoke(serde_json::json!({"x": 1})).await.unwrap();
        assert_eq!(r["x"], 1);
    }

    #[tokio::test]
    async fn local_function_invoke_validates_against_schema() {
        // input_params non-empty -> validate_inputs runs format_with_schema.
        // A schema requiring a "name" field, with the input missing it, yields
        // a validation error (format_with_schema enforces required keys).
        let card = ToolCard::new("v", "v", "validated").with_params(serde_json::json!({
            "type": "object",
            "properties": {"name": {"type": "string"}},
            "required": ["name"]
        }));
        let func = LocalFunction::new(card, |inputs| Ok(inputs));
        // Missing required "name" -> validation should reject.
        let r = func.invoke(serde_json::json!({"other": 1})).await;
        assert!(
            r.is_err(),
            "required-field violation must surface a validation error"
        );
    }

    #[tokio::test]
    async fn local_function_invoke_skips_validate_when_no_schema() {
        // Empty input_params -> no validation, inputs pass through.
        let card = ToolCard::new("p", "p", "passthrough");
        let func = LocalFunction::new(card, |inputs| Ok(inputs));
        let r = func
            .invoke(serde_json::json!({"anything": 1}))
            .await
            .unwrap();
        assert_eq!(r["anything"], 1);
    }

    #[tokio::test]
    async fn local_function_stream_dispatches_array() {
        // Array result -> one chunk per element.
        let card = ToolCard::new("s", "s", "streaming");
        let func = LocalFunction::new(card, |_inputs| {
            Ok(serde_json::json!([{"i": 1}, {"i": 2}, {"i": 3}]))
        });
        let chunks = func.invoke_as_stream(serde_json::json!({})).await;
        assert_eq!(chunks.len(), 3);
        for (i, c) in chunks.iter().enumerate() {
            assert!(c.is_ok());
            assert_eq!(c.as_ref().unwrap()["i"], (i as i64) + 1);
        }
    }

    #[tokio::test]
    async fn local_function_stream_rejects_non_array() {
        // Non-array result -> ToolStreamNotSupported.
        let card = ToolCard::new("ns", "ns", "not streaming");
        let func = LocalFunction::new(card, |_inputs| Ok(serde_json::json!("scalar")));
        let chunks = func.invoke_as_stream(serde_json::json!({})).await;
        assert_eq!(chunks.len(), 1);
        assert!(chunks[0].is_err());
        assert_eq!(
            chunks[0].as_ref().err().unwrap().status(),
            StatusCode::ToolStreamNotSupported
        );
    }
}
