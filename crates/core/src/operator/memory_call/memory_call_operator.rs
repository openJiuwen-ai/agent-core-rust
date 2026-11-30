//! Memory invocation operator with `enabled` and `retry` tunables.
//!
//! Ported from `com.openjiuwen.core.operator.memory_call.MemoryCallOperator`.

use std::collections::HashMap;

use async_trait::async_trait;
use serde_json::Value;

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::operator::memory_call::{MemoryInvoker, MemoryOperation};
use crate::operator::tunable_spec::TunableSpec;
use crate::operator::Operator;
use crate::operator::OperatorStream;
use crate::session::SessionApi;

/// Memory invocation operator (Java `MemoryCallOperator extends Operator`).
///
/// Holds an optional [`MemoryOperation`] (the memory contract) and/or an
/// optional [`MemoryInvoker`] (a non-standard callback flow). `invoke` tries
/// `memoryInvoker.invoke(inputs)` first, else `memory.invoke(inputs, kwargs)`,
/// retrying up to `max_retries` (clamped to `[0, 5]`). `stream` delegates to
/// `memory.stream(inputs, kwargs)`.
pub struct MemoryCallOperator {
    memory: Option<std::sync::Arc<dyn MemoryOperation>>,
    memory_call_id: String,
    memory_invoker: Option<std::sync::Arc<dyn MemoryInvoker>>,
    enabled: bool,
    max_retries: i32,
}

impl MemoryCallOperator {
    /// Full constructor (Java `MemoryCallOperator(memory, memoryCallId, memoryInvoker)`).
    pub fn new(
        memory: Option<std::sync::Arc<dyn MemoryOperation>>,
        memory_call_id: Option<&str>,
        memory_invoker: Option<std::sync::Arc<dyn MemoryInvoker>>,
    ) -> Self {
        Self {
            memory,
            memory_call_id: memory_call_id.unwrap_or("memory_call").to_string(),
            memory_invoker,
            enabled: true,
            max_retries: 0,
        }
    }

    /// `(memory)` → `this(memory, "memory_call", null)`.
    pub fn with_memory(memory: std::sync::Arc<dyn MemoryOperation>) -> Self {
        Self::new(Some(memory), None, None)
    }

    /// `(memoryInvoker)` → `this(null, "memory_call", memoryInvoker)`.
    pub fn with_invoker(memory_invoker: std::sync::Arc<dyn MemoryInvoker>) -> Self {
        Self::new(None, None, Some(memory_invoker))
    }

    /// No-arg → `this(null, "memory_call", null)`.
    pub fn empty() -> Self {
        Self::new(None, None, None)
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
impl Operator for MemoryCallOperator {
    fn get_operator_id(&self) -> &str {
        &self.memory_call_id
    }

    fn get_tunables(&self) -> HashMap<String, TunableSpec> {
        let mut tunables = HashMap::new();
        tunables.insert(
            "enabled".to_string(),
            TunableSpec::with_constraint(
                "enabled",
                "discrete",
                "enabled",
                serde_json::json!({"type": "bool"}),
            ),
        );
        tunables.insert(
            "max_retries".to_string(),
            TunableSpec::with_constraint(
                "max_retries",
                "discrete",
                "max_retries",
                serde_json::json!({"type": "int", "min": 0, "max": 5}),
            ),
        );
        tunables
    }

    fn set_parameter(&mut self, target: &str, value: Value) {
        if target == "enabled" {
            self.enabled = match &value {
                Value::Bool(b) => *b,
                Value::String(s) => s.parse::<bool>().unwrap_or(false),
                _ => false,
            };
        }
        if target == "max_retries" {
            self.max_retries = Self::clamp_retries(&value);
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
                format!("MemoryCallOperator disabled: {}", self.memory_call_id),
            ));
        }
        self.set_operator_context(session, Some(&self.memory_call_id));
        // Java's try/finally clears the context; Rust uses a guard. `on_close`
        // here just clears the operator context on the way out.
        let result = self.invoke_with_retry(inputs, kwargs).await;
        self.set_operator_context(session, None);
        result
    }

    async fn stream(
        &self,
        inputs: &HashMap<String, Value>,
        session: &dyn SessionApi,
        kwargs: &HashMap<String, Value>,
    ) -> Result<OperatorStream<Value>, BaseError> {
        let memory = self.memory.as_ref().ok_or_else(|| {
            build_error(
                StatusCode::Error,
                "memory stream not implemented (Rust sink mirrors java UnsupportedOperationException)",
            )
        })?;
        self.set_operator_context(session, Some(&self.memory_call_id));
        // On the error path, clear context manually before returning. On the
        // success path, the context must remain set for the lifetime of the
        // returned stream and be cleared when it ends — but `OperatorStream`'s
        // `on_close` requires `F: 'static`, so it cannot borrow `&dyn SessionApi`.
        // Java captures the session reference (GC-safe via `Cleaner`); Rust's
        // equivalent is a runner-level wrapper that owns the session and wraps
        // this stream with its own `on_close` clearing `setOperatorContext(None)`.
        // Here the operator only guarantees the error-path clear; the
        // stream-end clear is deferred to the runner seam (documented).
        let delegate = match memory.stream(inputs, kwargs).await {
            Ok(s) => s,
            Err(e) => {
                self.set_operator_context(session, None);
                return Err(e);
            }
        };
        Ok(OperatorStream::without_close(delegate))
    }
}

impl MemoryCallOperator {
    /// Retry loop (Java `for (attempt = 0; attempt <= maxRetries; attempt++)`).
    /// Java catches `Exception` and retries; Rust matches on `Err`.
    async fn invoke_with_retry(
        &self,
        inputs: &HashMap<String, Value>,
        kwargs: &HashMap<String, Value>,
    ) -> Result<Value, BaseError> {
        let mut last_error: Option<BaseError> = None;
        for attempt in 0..=self.max_retries {
            if let Some(invoker) = &self.memory_invoker {
                return invoker.invoke(inputs).await;
            }
            match &self.memory {
                Some(memory) => match memory.invoke(inputs, kwargs).await {
                    Ok(v) => return Ok(v),
                    Err(e) => {
                        // `BaseError` is not `Clone`; on the final attempt we
                        // return the error directly, otherwise stash it for the
                        // post-loop fallback (the loop continues to retry).
                        if attempt >= self.max_retries {
                            return Err(e);
                        }
                        last_error = Some(e);
                    }
                },
                None => {
                    return Err(build_error(
                        StatusCode::Error,
                        "MemoryCallOperator has no memory configured",
                    ));
                }
            }
        }
        Err(last_error.unwrap_or_else(|| {
            build_error(StatusCode::Error, "memory invoke failed without exception")
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::Arc;

    /// Stub session — implements the 3 required `SessionApi` methods as no-ops.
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

    /// Memory that fails N times then succeeds — verifies the retry loop.
    struct FlakyMemory {
        fail_until: AtomicU32,
        calls: AtomicU32,
    }
    #[async_trait]
    impl MemoryOperation for FlakyMemory {
        async fn invoke(
            &self,
            _inputs: &HashMap<String, Value>,
            _kwargs: &HashMap<String, Value>,
        ) -> Result<Value, BaseError> {
            let n = self.calls.fetch_add(1, Ordering::SeqCst) + 1;
            if n <= self.fail_until.load(Ordering::SeqCst) {
                Err(build_error(StatusCode::Error, "flaky fail"))
            } else {
                Ok(Value::String("ok".into()))
            }
        }
    }

    #[tokio::test]
    async fn disabled_operator_errors() {
        let mut op = MemoryCallOperator::empty();
        op.set_parameter("enabled", Value::Bool(false));
        let inputs = HashMap::new();
        let session = StubSession;
        let res = op.invoke(&inputs, &session, &HashMap::new()).await;
        assert!(res.is_err());
        let err = res.unwrap_err();
        assert!(err.message().to_string().contains("disabled"));
    }

    #[tokio::test]
    async fn retry_succeeds_within_max() {
        // fail the first 2 attempts, succeed on 3rd; max_retries=2 (3 attempts total).
        let memory = FlakyMemory {
            fail_until: AtomicU32::new(2),
            calls: AtomicU32::new(0),
        };
        let mut op = MemoryCallOperator::with_memory(Arc::new(memory));
        op.set_parameter("max_retries", Value::Number(2.into()));
        let inputs = HashMap::new();
        let session = StubSession;
        let res = op.invoke(&inputs, &session, &HashMap::new()).await;
        assert!(res.is_ok(), "should succeed on 3rd attempt");
        assert_eq!(res.unwrap(), Value::String("ok".into()));
    }

    #[tokio::test]
    async fn retry_exhausts_then_errors() {
        // always fails; max_retries=1 (2 attempts total) → Err.
        let memory = FlakyMemory {
            fail_until: AtomicU32::new(u32::MAX),
            calls: AtomicU32::new(0),
        };
        let mut op = MemoryCallOperator::with_memory(Arc::new(memory));
        op.set_parameter("max_retries", Value::Number(1.into()));
        let inputs = HashMap::new();
        let session = StubSession;
        let res = op.invoke(&inputs, &session, &HashMap::new()).await;
        assert!(res.is_err());
        assert!(res
            .unwrap_err()
            .message()
            .to_string()
            .contains("flaky fail"));
    }

    #[test]
    fn clamp_retries_bounds() {
        // Java `Math.max(0, Math.min(5, value))` parity.
        assert_eq!(
            MemoryCallOperator::clamp_retries(&Value::Number((-3).into())),
            0
        );
        assert_eq!(
            MemoryCallOperator::clamp_retries(&Value::Number(99.into())),
            5
        );
        assert_eq!(
            MemoryCallOperator::clamp_retries(&Value::Number(3.into())),
            3
        );
        // String coercion (Java `Integer.parseInt(String.valueOf(value))`).
        assert_eq!(
            MemoryCallOperator::clamp_retries(&Value::String("4".into())),
            4
        );
        assert_eq!(
            MemoryCallOperator::clamp_retries(&Value::String("not-a-number".into())),
            0
        );
    }

    #[test]
    fn tunables_advertises_enabled_and_max_retries() {
        let op = MemoryCallOperator::empty();
        let tunables = op.get_tunables();
        assert!(tunables.contains_key("enabled"));
        assert!(tunables.contains_key("max_retries"));
        let max_retries = tunables.get("max_retries").unwrap();
        assert_eq!(
            max_retries.constraint,
            serde_json::json!({"type": "int", "min": 0, "max": 5})
        );
    }

    #[test]
    fn state_round_trip() {
        let mut op = MemoryCallOperator::empty();
        op.set_parameter("max_retries", Value::Number(3.into()));
        op.set_parameter("enabled", Value::Bool(false));
        let state = op.get_state();
        assert_eq!(state.get("enabled"), Some(&Value::Bool(false)));
        assert_eq!(state.get("max_retries"), Some(&Value::Number(3.into())));

        // Load into a fresh operator.
        let mut op2 = MemoryCallOperator::empty();
        op2.load_state(&state);
        let state2 = op2.get_state();
        assert_eq!(state2.get("enabled"), Some(&Value::Bool(false)));
        assert_eq!(state2.get("max_retries"), Some(&Value::Number(3.into())));
    }
}
