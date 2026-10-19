//! Tool invocation operator; tunables cover tool descriptions only.
//!
//! Ported from `com.openjiuwen.core.operator.tool_call.ToolCallOperator`.
//!
//! ## Java → Rust mapping notes
//!
//! Java `tool.invoke(Map inputs, Map kwargs)` → Rust `Tool::invoke(Value)` (the
//! rust `Tool` trait takes a single opaque `Value`). The operator passes a
//! serialized view of `(inputs, kwargs)` as the tool's input `Value`. Java
//! `tool.stream(Map, Map)` → Rust `Tool::invoke_as_stream(Value) -> Vec<Result<Value>>`;
//! the operator flattens that into an `OperatorStream<Value>` (single-shot stream
//! yielding each result chunk).

use std::collections::HashMap;
use std::sync::Arc;

use async_trait::async_trait;
use serde_json::Value;

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::tools::Tool;
use crate::operator::tool_call::{ToolExecutor, ToolRegistry};
use crate::operator::tunable_spec::TunableSpec;
use crate::operator::Operator;
use crate::operator::OperatorStream;
use crate::session::SessionApi;

/// Tool invocation operator (Java `ToolCallOperator extends Operator`).
///
/// Holds an optional [`Tool`] + an optional [`ToolExecutor`] (router-mode
/// batch executor) + an optional [`ToolRegistry`]. `invoke` is:
/// - **router mode** — if `inputs["tool_calls"]` is a list and a `tool_executor`
///   is set, batch-execute each call with retry (Java parity);
/// - **direct mode** — otherwise call `tool.invoke(inputs)` with retry.
pub struct ToolCallOperator {
    tool: Option<Arc<dyn Tool>>,
    tool_call_id: String,
    tool_executor: Option<Arc<dyn ToolExecutor>>,
    tool_registry: Option<Arc<dyn ToolRegistry>>,
    enabled: bool,
    max_retries: i32,
}

impl ToolCallOperator {
    /// Full constructor (Java `ToolCallOperator(tool, toolCallId, toolExecutor, toolRegistry)`).
    pub fn new(
        tool: Option<Arc<dyn Tool>>,
        tool_call_id: Option<&str>,
        tool_executor: Option<Arc<dyn ToolExecutor>>,
        tool_registry: Option<Arc<dyn ToolRegistry>>,
    ) -> Self {
        Self {
            tool,
            tool_call_id: tool_call_id.unwrap_or("tool_call").to_string(),
            tool_executor,
            tool_registry,
            enabled: true,
            max_retries: 0,
        }
    }

    /// `(tool)` → `this(tool, "tool_call", null, null)`.
    pub fn with_tool(tool: Arc<dyn Tool>) -> Self {
        Self::new(Some(tool), None, None, None)
    }

    /// `(toolExecutor)` → `this(null, "tool_call", toolExecutor, null)`.
    pub fn with_executor(tool_executor: Arc<dyn ToolExecutor>) -> Self {
        Self::new(None, None, Some(tool_executor), None)
    }

    /// `(tool, toolRegistry)` → `this(tool, "tool_call", null, toolRegistry)`.
    pub fn with_tool_and_registry(
        tool: Arc<dyn Tool>,
        tool_registry: Arc<dyn ToolRegistry>,
    ) -> Self {
        Self::new(Some(tool), None, None, Some(tool_registry))
    }

    /// No-arg → `this(null, "tool_call", null, null)`.
    pub fn empty() -> Self {
        Self::new(None, None, None, None)
    }

    /// Java `clampRetries(Object)` — `max(0, min(5, value))`.
    fn clamp_retries(value: &Value) -> i32 {
        let n = match value {
            Value::Number(n) => n.as_i64().map(|i| i as i32).unwrap_or(0),
            Value::String(s) => s.parse::<i32>().unwrap_or(0),
            Value::Bool(b) => *b as i32,
            _ => 0,
        };
        n.clamp(0, 5)
    }
}

#[async_trait]
impl Operator for ToolCallOperator {
    fn get_operator_id(&self) -> &str {
        &self.tool_call_id
    }

    fn get_tunables(&self) -> HashMap<String, TunableSpec> {
        if self.tool_registry.is_none() {
            return HashMap::new();
        }
        let mut tunables = HashMap::new();
        tunables.insert(
            "tool_description".to_string(),
            TunableSpec::with_constraint(
                "tool_description",
                "text",
                "tool_description",
                serde_json::json!({"type": "dict"}),
            ),
        );
        tunables
    }

    fn set_parameter(&mut self, target: &str, value: Value) {
        if target != "tool_description" || self.tool_registry.is_none() {
            return;
        }
        let Some(registry) = &self.tool_registry else {
            return;
        };
        // Java routes each `(key, value)` entry of the descriptions map into
        // `toolRegistry.setToolDescription(key, value)`.
        if let Value::Object(descriptions) = value {
            for (key, val) in descriptions {
                if key.is_empty() {
                    continue;
                }
                let desc = match val {
                    Value::String(s) => s.clone(),
                    other => other.to_string(),
                };
                registry.set_tool_description(key.as_str(), &desc);
            }
        }
    }

    fn get_state(&self) -> HashMap<String, Value> {
        let mut state = HashMap::new();
        state.insert("enabled".to_string(), Value::Bool(self.enabled));
        state.insert(
            "max_retries".to_string(),
            Value::Number(self.max_retries.into()),
        );
        state
    }

    fn load_state(&mut self, state: &HashMap<String, Value>) {
        if let Some(enabled) = state.get("enabled") {
            self.enabled = match enabled {
                Value::Bool(b) => *b,
                Value::String(s) => s.parse::<bool>().unwrap_or(false),
                _ => false,
            };
        }
        if let Some(retries) = state.get("max_retries") {
            self.max_retries = Self::clamp_retries(retries);
        }
    }

    async fn invoke(
        &self,
        inputs: &HashMap<String, Value>,
        session: &dyn SessionApi,
        kwargs: &HashMap<String, Value>,
    ) -> Result<Value, BaseError> {
        if !self.enabled {
            return Err(build_error(
                StatusCode::Error,
                format!("ToolCallOperator disabled: {}", self.tool_call_id),
            ));
        }
        self.set_operator_context(session, Some(&self.tool_call_id));
        let result = self.invoke_with_retry(inputs, kwargs, session).await;
        self.set_operator_context(session, None);
        result
    }

    async fn stream(
        &self,
        inputs: &HashMap<String, Value>,
        session: &dyn SessionApi,
        _kwargs: &HashMap<String, Value>,
    ) -> Result<OperatorStream<Value>, BaseError> {
        let tool = self.tool.as_ref().ok_or_else(|| {
            build_error(
                StatusCode::Error,
                "tool stream not implemented (Rust sink mirrors java UnsupportedOperationException)",
            )
        })?;
        self.set_operator_context(session, Some(&self.tool_call_id));
        // Rust `Tool::invoke_as_stream` returns `Vec<Result<Value>>` synchronously
        // (after awaiting the invoke). Java `tool.stream(inputs, kwargs)` returns
        // an `Iterator`; we flatten the vec into a single-shot stream.
        let input_value = serde_json::to_value(inputs).unwrap_or(Value::Null);
        let chunks = tool.invoke_as_stream(input_value).await;
        Ok(OperatorStream::without_close(futures::stream::iter(chunks)))
    }
}

impl ToolCallOperator {
    /// Retry + router logic (Java `invoke` body). The `session` is threaded
    /// through so the router-mode `ToolExecutor::execute(tool_call, session)`
    /// receives the real session (Java parity — Java forwards its `session`
    /// arg straight through).
    async fn invoke_with_retry(
        &self,
        inputs: &HashMap<String, Value>,
        kwargs: &HashMap<String, Value>,
        session: &dyn SessionApi,
    ) -> Result<Value, BaseError> {
        // ---- router mode: inputs["tool_calls"] list + tool_executor ----
        if let Some(tool_executor) = &self.tool_executor {
            if let Some(Value::Array(tool_calls)) = inputs.get("tool_calls") {
                let mut results = Vec::with_capacity(tool_calls.len());
                for tool_call in tool_calls {
                    let mut last: Option<crate::operator::ToolExecutionResult> = None;
                    for attempt in 0..=self.max_retries {
                        // `execute` is async; on error, Java retries.
                        match tool_executor.execute(tool_call.clone(), session).await {
                            Ok(r) => {
                                // Check the result before stashing (the stash
                                // moves `r`); a non-null payload short-circuits
                                // the retry loop (java parity).
                                let non_null = !r.result.is_null();
                                last = Some(r);
                                if non_null {
                                    break;
                                }
                            }
                            Err(e) => {
                                // A timeout is terminal: retrying would
                                // multiply the tool timeout by max_retries.
                                if e.status() == StatusCode::ToolExecutionTimeout {
                                    return Err(e);
                                }
                                last = None;
                                if attempt >= self.max_retries {
                                    return Err(e);
                                }
                            }
                        }
                    }
                    if let Some(r) = last {
                        results.push(serde_json::to_value(&r).unwrap_or(Value::Null));
                    }
                }
                return Ok(Value::Array(results));
            }
        }

        // ---- direct mode: tool.invoke with retry ----
        let tool = self.tool.as_ref().ok_or_else(|| {
            build_error(StatusCode::Error, "ToolCallOperator has no tool configured")
        })?;
        // The rust `Tool::invoke` takes a single `Value`; serialize a
        // (inputs, kwargs) view mirroring what java would pass through.
        let input_value = serde_json::json!({ "inputs": inputs, "kwargs": kwargs });
        let mut last_error: Option<BaseError> = None;
        for attempt in 0..=self.max_retries {
            match tool.invoke(input_value.clone()).await {
                Ok(v) => return Ok(v),
                Err(e) => {
                    // A timeout is terminal: retrying would multiply the
                    // tool timeout by max_retries.
                    if e.status() == StatusCode::ToolExecutionTimeout {
                        return Err(e);
                    }
                    // `BaseError` is not `Clone`; on the final attempt we return
                    // the error directly, otherwise stash it for the post-loop
                    // fallback (the loop continues to retry).
                    if attempt >= self.max_retries {
                        return Err(e);
                    }
                    last_error = Some(e);
                }
            }
        }
        Err(last_error.unwrap_or_else(|| {
            build_error(StatusCode::Error, "tool invoke failed without exception")
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::ToolCard;
    use std::sync::atomic::{AtomicU32, Ordering};

    struct StubSession;
    impl SessionApi for StubSession {
        fn get_session_id(&self) -> &str {
            "stub"
        }
        fn get_state(&self, _key: &str) -> Option<Value> {
            None
        }
        fn update_state(&self, _state: &HashMap<String, Value>) -> Result<(), BaseError> {
            Ok(())
        }
    }

    /// Tool that fails N times then succeeds.
    struct FlakyTool {
        card: ToolCard,
        fail_until: AtomicU32,
        calls: AtomicU32,
    }
    #[async_trait]
    impl Tool for FlakyTool {
        fn card(&self) -> &ToolCard {
            &self.card
        }
        async fn invoke_inner(&self, _inputs: Value) -> Result<Value, BaseError> {
            let n = self.calls.fetch_add(1, Ordering::SeqCst) + 1;
            if n <= self.fail_until.load(Ordering::SeqCst) {
                Err(build_error(StatusCode::Error, "flaky tool"))
            } else {
                Ok(Value::String("ok".into()))
            }
        }
    }

    /// Tool that always returns a timeout error; the operator must not retry it.
    struct TimeoutTool {
        card: ToolCard,
        calls: AtomicU32,
    }
    #[async_trait]
    impl Tool for TimeoutTool {
        fn card(&self) -> &ToolCard {
            &self.card
        }
        async fn invoke_inner(&self, _inputs: Value) -> Result<Value, BaseError> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            Err(build_error(StatusCode::ToolExecutionTimeout, "timed out"))
        }
    }

    #[tokio::test]
    async fn direct_mode_does_not_retry_timeouts() {
        let tool = Arc::new(TimeoutTool {
            card: ToolCard::new("t1", "timeout", ""),
            calls: AtomicU32::new(0),
        });
        let mut op = ToolCallOperator::with_tool(tool.clone());
        let mut state = HashMap::new();
        state.insert("max_retries".to_string(), Value::Number(3.into()));
        op.load_state(&state);
        let res = op
            .invoke(&HashMap::new(), &StubSession, &HashMap::new())
            .await;
        assert_eq!(
            res.unwrap_err().status(),
            StatusCode::ToolExecutionTimeout
        );
        assert_eq!(
            tool.calls.load(Ordering::SeqCst),
            1,
            "a timeout must not be retried"
        );
    }

    #[tokio::test]
    async fn disabled_operator_errors() {
        // Java `setParameter` only routes `tool_description` (it ignores
        // `enabled`/`max_retries`); `enabled` is set via `loadState` — mirroring
        // the java round-trip via `getState`/`loadState`.
        let mut op = ToolCallOperator::empty();
        let mut state = HashMap::new();
        state.insert("enabled".to_string(), Value::Bool(false));
        op.load_state(&state);
        let inputs = HashMap::new();
        let session = StubSession;
        let res = op.invoke(&inputs, &session, &HashMap::new()).await;
        assert!(res.is_err());
        assert!(res.unwrap_err().message().to_string().contains("disabled"));
    }

    #[tokio::test]
    async fn direct_mode_retry_succeeds() {
        // `max_retries` is set via `loadState` (java `setParameter` ignores it).
        let tool = FlakyTool {
            card: ToolCard::new("t1", "flaky", ""),
            fail_until: AtomicU32::new(1),
            calls: AtomicU32::new(0),
        };
        let mut op = ToolCallOperator::with_tool(Arc::new(tool));
        let mut state = HashMap::new();
        state.insert("max_retries".to_string(), Value::Number(1.into()));
        op.load_state(&state);
        let inputs = HashMap::new();
        let session = StubSession;
        let res = op.invoke(&inputs, &session, &HashMap::new()).await;
        assert!(res.is_ok(), "should succeed on 2nd attempt");
        assert_eq!(res.unwrap(), Value::String("ok".into()));
    }

    #[tokio::test]
    async fn direct_mode_no_tool_errors() {
        let op = ToolCallOperator::empty();
        let inputs = HashMap::new();
        let session = StubSession;
        let res = op.invoke(&inputs, &session, &HashMap::new()).await;
        assert!(res.is_err());
        assert!(res
            .unwrap_err()
            .message()
            .to_string()
            .contains("no tool configured"));
    }

    #[test]
    fn tunables_empty_without_registry() {
        let op = ToolCallOperator::empty();
        assert!(op.get_tunables().is_empty());
    }

    #[test]
    fn clamp_retries_bounds() {
        assert_eq!(
            ToolCallOperator::clamp_retries(&Value::Number((-5).into())),
            0
        );
        assert_eq!(
            ToolCallOperator::clamp_retries(&Value::Number(42.into())),
            5
        );
        assert_eq!(ToolCallOperator::clamp_retries(&Value::Number(2.into())), 2);
    }

    #[test]
    fn state_round_trip() {
        // Java `setParameter` ignores `enabled`/`max_retries` (only routes
        // `tool_description`); state is set via `loadState`. Seed the state,
        // snapshot via `get_state`, then restore into a fresh operator.
        let mut state = HashMap::new();
        state.insert("max_retries".to_string(), Value::Number(3.into()));
        state.insert("enabled".to_string(), Value::Bool(false));
        let mut op = ToolCallOperator::empty();
        op.load_state(&state);
        let snapshot = op.get_state();
        assert_eq!(snapshot.get("enabled"), Some(&Value::Bool(false)));
        assert_eq!(snapshot.get("max_retries"), Some(&Value::Number(3.into())));

        let mut op2 = ToolCallOperator::empty();
        op2.load_state(&snapshot);
        assert_eq!(op2.get_state().get("enabled"), Some(&Value::Bool(false)));
        assert_eq!(
            op2.get_state().get("max_retries"),
            Some(&Value::Number(3.into()))
        );
    }
}
