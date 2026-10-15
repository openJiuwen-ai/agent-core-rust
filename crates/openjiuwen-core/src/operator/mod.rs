//! Atomic execution and optimization units (Java `com.openjiuwen.core.operator`).
//!
//! The `Operator` framework is the package's central abstraction: an operator
//! is a tunable, stateful atomic unit (LLM call / memory call / tool call) that
//! the agent/runner layer orchestrates. Operators expose:
//! - an identity (`get_operator_id`)
//! - a tunable-parameter description (`get_tunables`) + apply hook (`set_parameter`)
//! - a state snapshot/restore pair (`get_state` / `load_state`) for optimization passes
//! - an execution entry (`invoke` / `stream`)
//!
//! ## Java → Rust mapping notes
//!
//! Java's `Operator` is an abstract class with synchronous `invoke`/`stream`
//! that throw `Exception`. The underlying `Model::invoke`/`Model::stream` are
//! **async** in Rust, so the Rust `Operator` trait is `#[async_trait]` —
//! `invoke`/`stream` are `async fn` returning `Result<_, BaseError>`.
//!
//! `setOperatorContext(Session, String)` (Java `protected`) is a default trait
//! method here that delegates to `SessionApi::set_current_operator_id` (already
//! sunk on the session layer — `SessionApi` default no-op, `AgentSession`
//! overrides with a real field).
//!
//! Sub-packages mirror Java exactly: [`llm_call`], [`memory_call`], [`tool_call`],
//! [`legacy::llm_call`].

pub mod legacy;
pub mod llm_call;
pub mod memory_call;
pub mod operator_stream;
pub mod tool_call;
pub mod tunable_spec;

pub use operator_stream::{OperatorStream, ValueStream};
pub use tool_call::ToolExecutionResult;
pub use tunable_spec::TunableSpec;

/// Java-parity 迁移用例（原 `src/tests/rust/tests/migrate/operator/`）。
///
/// 2026-10-11（C05 门面收窄）：本模块整模块转 `pub(crate)`、对外零项，外部测试
/// crate 不再可达 ⇒ 按既定口径（`src/tests/rust` 不纳入消费面，相关用例挪进对应
/// 模块内部）整目录内迁至此。用例内容与原文件一一对应，导入路径改
/// `openjiuwen_core::…` → `crate::…`，其余逐字未动。
#[cfg(test)]
mod migrate_tests;

use std::collections::HashMap;

use async_trait::async_trait;
use serde_json::Value;

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::session::SessionApi;

/// Base trait for atomic execution and optimization units (Java `Operator`).
///
/// Java `Operator` is an abstract class; the Rust trait carries the same six
/// required abstract members plus two default convenience methods. All
/// execution methods are `async` (the underlying `Model`/`Tool` are async in
/// Rust); `throws Exception` becomes `Result<_, BaseError>`.
#[async_trait]
pub trait Operator: Send + Sync {
    /// Unique operator id within a trajectory (Java `getOperatorId`).
    fn get_operator_id(&self) -> &str;

    /// Describe tunable parameters (Java `getTunables`).
    fn get_tunables(&self) -> HashMap<String, TunableSpec>;

    /// Apply a new parameter value (Java `setParameter`).
    fn set_parameter(&mut self, target: &str, value: Value);

    /// Snapshot current state (Java `getState`).
    fn get_state(&self) -> HashMap<String, Value>;

    /// Restore state from snapshot (Java `loadState`).
    fn load_state(&mut self, state: &HashMap<String, Value>);

    /// Execute one operator step (Java `invoke(inputs, session, kwargs)`).
    async fn invoke(
        &self,
        inputs: &HashMap<String, Value>,
        session: &dyn SessionApi,
        kwargs: &HashMap<String, Value>,
    ) -> Result<Value, BaseError>;

    /// Convenience overload without kwargs. Mirrors Java
    /// `invoke(inputs, session)` → `invoke(inputs, session, emptyMap())`.
    async fn invoke_simple(
        &self,
        inputs: &HashMap<String, Value>,
        session: &dyn SessionApi,
    ) -> Result<Value, BaseError> {
        self.invoke(inputs, session, &HashMap::new()).await
    }

    /// Optional streaming execution (Java `stream(inputs, session, kwargs)`).
    /// Default throws `UnsupportedOperationException` — mirrors Java.
    async fn stream(
        &self,
        _inputs: &HashMap<String, Value>,
        _session: &dyn SessionApi,
        _kwargs: &HashMap<String, Value>,
    ) -> Result<OperatorStream<Value>, BaseError> {
        Err(build_error(
            StatusCode::Error,
            "stream not implemented (Rust sink mirrors java UnsupportedOperationException)",
        ))
    }

    /// Convenience overload without kwargs (Java `stream(inputs, session)`).
    async fn stream_simple(
        &self,
        inputs: &HashMap<String, Value>,
        session: &dyn SessionApi,
    ) -> Result<OperatorStream<Value>, BaseError> {
        self.stream(inputs, session, &HashMap::new()).await
    }

    /// Tie operator lifecycle into the session (Java `setOperatorContext`,
    /// `protected`). Default impl sets/clears `current_operator_id` on the
    /// session; concrete operators call this around `invoke`/`stream`.
    fn set_operator_context(&self, session: &dyn SessionApi, operator_id: Option<&str>) {
        session.set_current_operator_id(operator_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Compile-time check: the trait is object-safe and an `Arc<dyn Operator>`
    /// is holdable (the shape runner/agent will hold).
    #[test]
    fn operator_trait_object_safe() {
        struct NoopOperator;
        #[async_trait]
        impl Operator for NoopOperator {
            fn get_operator_id(&self) -> &str {
                "noop"
            }
            fn get_tunables(&self) -> HashMap<String, TunableSpec> {
                HashMap::new()
            }
            fn set_parameter(&mut self, _t: &str, _v: Value) {}
            fn get_state(&self) -> HashMap<String, Value> {
                HashMap::new()
            }
            fn load_state(&mut self, _s: &HashMap<String, Value>) {}
            async fn invoke(
                &self,
                _inputs: &HashMap<String, Value>,
                _session: &dyn SessionApi,
                _kwargs: &HashMap<String, Value>,
            ) -> Result<Value, BaseError> {
                Ok(Value::Null)
            }
        }
        let _: std::sync::Arc<dyn Operator> = std::sync::Arc::new(NoopOperator);
    }

    #[tokio::test]
    async fn default_stream_returns_unsupported() {
        struct NoopOperator;
        #[async_trait]
        impl Operator for NoopOperator {
            fn get_operator_id(&self) -> &str {
                "noop"
            }
            fn get_tunables(&self) -> HashMap<String, TunableSpec> {
                HashMap::new()
            }
            fn set_parameter(&mut self, _t: &str, _v: Value) {}
            fn get_state(&self) -> HashMap<String, Value> {
                HashMap::new()
            }
            fn load_state(&mut self, _s: &HashMap<String, Value>) {}
            async fn invoke(
                &self,
                _inputs: &HashMap<String, Value>,
                _session: &dyn SessionApi,
                _kwargs: &HashMap<String, Value>,
            ) -> Result<Value, BaseError> {
                Ok(Value::Null)
            }
        }
        let op = NoopOperator;
        let inputs = HashMap::new();
        // Minimal session stub — `SessionApi` has 3 required methods (session id /
        // state read / state update); implement them as no-ops. The 3 default
        // methods (write_stream / set/get_current_operator_id) stay as defaults.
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
        let session = StubSession;
        let res = op.stream(&inputs, &session, &HashMap::new()).await;
        assert!(
            res.is_err(),
            "default stream must error (UnsupportedOperation)"
        );
    }
}
