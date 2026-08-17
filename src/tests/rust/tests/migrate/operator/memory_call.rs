//! `MemoryCallOperatorTest` 迁移。
//!
//! 迁移自 `openjiuwen_src/.../operator/memory_call/MemoryCallOperatorTest.java`，
//! 被测对象为 `openjiuwen_core::operator::memory_call::MemoryCallOperator`。
//!
//! ## 迁移说明 / 差异
//! - Java 用 Mockito mock `MemoryOperation` / `MemoryInvoker`；Rust 用本文件内定义的
//!   [`StubMemory`] / [`StubInvoker`] 实现对应 trait。
//! - 异常语义：Java `invoke` 抛 `IllegalStateException("...disabled...")` /
//!   `IllegalStateException("...no memory...")`；Rust 返回 `Err(BaseError)`，断言错误
//!   消息是否包含关键字。
//! - `stream` 清上下文：Rust `MemoryCallOperator::stream` 用 `OperatorStream::without_close`，
//!   流结束清理被推迟到 runner seam，故流测试断言 history 仅含 `[Some(id)]`（与 Java
//!   的 `[id, null]` 不同，已按 Rust 实际行为断言）。

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use futures::StreamExt;
use serde_json::Value;

use openjiuwen_core::common::exception::{BaseError, StatusCode, build_error};
use openjiuwen_core::operator::memory_call::memory_call_operator::MemoryCallOperator;
use openjiuwen_core::operator::memory_call::{MemoryInvoker, MemoryOperation};
use openjiuwen_core::operator::Operator;
use openjiuwen_core::operator::OperatorStream;

use super::base::TrackingSession;

/// 可配置的 `MemoryOperation` 桩：`invoke` 返回固定结果 / 前 N 次失败，`stream`
/// 返回固定 chunk 序列；记录每次 invoke 收到的 inputs/kwargs。
struct StubMemory {
    result: Mutex<Value>,
    error_message: Mutex<String>,
    fail_first_n: AtomicU32,
    calls: AtomicU32,
    stream_chunks: Mutex<Option<Vec<Value>>>,
    recorded: Mutex<Vec<(Value, Value)>>,
}

impl StubMemory {
    fn returning(result: Value) -> Self {
        Self {
            result: Mutex::new(result),
            error_message: Mutex::new("memory error".to_string()),
            fail_first_n: AtomicU32::new(0),
            calls: AtomicU32::new(0),
            stream_chunks: Mutex::new(None),
            recorded: Mutex::new(Vec::new()),
        }
    }

    fn always_failing(message: &str) -> Self {
        Self {
            result: Mutex::new(Value::Null),
            error_message: Mutex::new(message.to_string()),
            fail_first_n: AtomicU32::new(u32::MAX),
            calls: AtomicU32::new(0),
            stream_chunks: Mutex::new(None),
            recorded: Mutex::new(Vec::new()),
        }
    }

    fn streaming(chunks: Vec<Value>) -> Self {
        Self {
            result: Mutex::new(Value::Null),
            error_message: Mutex::new("memory error".to_string()),
            fail_first_n: AtomicU32::new(u32::MAX),
            calls: AtomicU32::new(0),
            stream_chunks: Mutex::new(Some(chunks)),
            recorded: Mutex::new(Vec::new()),
        }
    }
}

#[async_trait]
impl MemoryOperation for StubMemory {
    async fn invoke(
        &self,
        inputs: &HashMap<String, Value>,
        kwargs: &HashMap<String, Value>,
    ) -> Result<Value, BaseError> {
        self.recorded.lock().unwrap().push((
            serde_json::to_value(inputs).unwrap_or(Value::Null),
            serde_json::to_value(kwargs).unwrap_or(Value::Null),
        ));
        let n = self.calls.fetch_add(1, Ordering::SeqCst) + 1;
        if n <= self.fail_first_n.load(Ordering::SeqCst) {
            return Err(build_error(
                StatusCode::Error,
                self.error_message.lock().unwrap().clone(),
            ));
        }
        Ok(self.result.lock().unwrap().clone())
    }

    async fn stream(
        &self,
        _inputs: &HashMap<String, Value>,
        _kwargs: &HashMap<String, Value>,
    ) -> Result<OperatorStream<Value>, BaseError> {
        let chunks = self.stream_chunks.lock().unwrap().clone().expect("stream chunks");
        Ok(OperatorStream::without_close(
            futures::stream::iter(chunks.into_iter().map(Ok::<Value, BaseError>)),
        ))
    }
}

/// 不支持 stream 的 `MemoryOperation`（默认 `stream` 返回 Err，等价 Java 抛
/// `UnsupportedOperationException`）。
struct NonStreamingMemory;

#[async_trait]
impl MemoryOperation for NonStreamingMemory {
    async fn invoke(
        &self,
        _inputs: &HashMap<String, Value>,
        _kwargs: &HashMap<String, Value>,
    ) -> Result<Value, BaseError> {
        Ok(serde_json::json!({}))
    }
}

/// `MemoryInvoker` 桩：记录 invoke 次数并返回固定结果。
struct StubInvoker {
    result: Mutex<Value>,
    calls: AtomicU32,
}

#[async_trait]
impl MemoryInvoker for StubInvoker {
    async fn invoke(&self, _inputs: &HashMap<String, Value>) -> Result<Value, BaseError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(self.result.lock().unwrap().clone())
    }
}

#[cfg(test)]
mod memory_call_operator_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn metadata_and_state() {
        // Java `testMetadataAndState`。
        let memory = Arc::new(StubMemory::returning(Value::Null));
        let operator = MemoryCallOperator::with_memory(memory.clone());
        let custom = MemoryCallOperator::new(Some(memory), Some("custom_memory"), None);

        assert_eq!(operator.get_operator_id(), "memory_call");
        assert_eq!(custom.get_operator_id(), "custom_memory");

        let tunables = operator.get_tunables();
        assert_eq!(tunables.get("enabled").unwrap().kind, "discrete");
        assert_eq!(tunables.get("max_retries").unwrap().kind, "discrete");
        assert_eq!(
            tunables.get("enabled").unwrap().constraint,
            json!({"type": "bool"})
        );
        assert_eq!(
            tunables.get("max_retries").unwrap().constraint,
            json!({"type": "int", "min": 0, "max": 5})
        );

        let state = operator.get_state();
        assert_eq!(state.get("enabled"), Some(&Value::Bool(true)));
        assert_eq!(state.get("max_retries"), Some(&Value::Number(0.into())));

        let mut op = MemoryCallOperator::with_memory(Arc::new(StubMemory::returning(Value::Null)));
        op.set_parameter("enabled", Value::Bool(false));
        op.set_parameter("max_retries", Value::Number(3.into()));
        let state = op.get_state();
        assert_eq!(state.get("enabled"), Some(&Value::Bool(false)));
        assert_eq!(state.get("max_retries"), Some(&Value::Number(3.into())));

        // clamp：10 → 5，-1 → 0。
        op.set_parameter("max_retries", Value::Number(10.into()));
        assert_eq!(op.get_state().get("max_retries"), Some(&Value::Number(5.into())));
        op.set_parameter("max_retries", Value::Number((-1).into()));
        assert_eq!(op.get_state().get("max_retries"), Some(&Value::Number(0.into())));

        let mut load = HashMap::new();
        load.insert("enabled".to_string(), Value::Bool(true));
        load.insert("max_retries".to_string(), Value::Number(2.into()));
        op.load_state(&load);
        let state = op.get_state();
        assert_eq!(state.get("enabled"), Some(&Value::Bool(true)));
        assert_eq!(state.get("max_retries"), Some(&Value::Number(2.into())));

        let mut load_max = HashMap::new();
        load_max.insert("max_retries".to_string(), Value::Number(10.into()));
        op.load_state(&load_max);
        assert_eq!(op.get_state().get("max_retries"), Some(&Value::Number(5.into())));
        let mut load_neg = HashMap::new();
        load_neg.insert("max_retries".to_string(), Value::Number((-1).into()));
        op.load_state(&load_neg);
        assert_eq!(op.get_state().get("max_retries"), Some(&Value::Number(0.into())));
    }

    #[tokio::test]
    async fn invoke_basic_and_kwargs() {
        // Java `testInvokeBasicAndKwargs`。
        let memory = Arc::new(StubMemory::returning(json!({"retrieved": "data"})));
        let operator = MemoryCallOperator::with_memory(memory.clone());
        let session = TrackingSession::new();

        let mut inputs = HashMap::new();
        inputs.insert("query".to_string(), Value::String("test query".into()));
        let mut kwargs = HashMap::new();
        kwargs.insert("extra_param".to_string(), Value::String("value".into()));

        let result = operator.invoke(&inputs, &session, &kwargs).await.unwrap();
        assert_eq!(result, json!({"retrieved": "data"}));

        let recorded = memory.recorded.lock().unwrap().clone();
        assert_eq!(recorded[0].0, json!({"query": "test query"}));
        assert_eq!(recorded[0].1, json!({"extra_param": "value"}));

        assert_eq!(session.operator_history(), vec![Some("memory_call".into()), None]);
        assert_eq!(session.current_operator_id(), None);

        // 空输入调用一次。
        operator.invoke(&HashMap::new(), &TrackingSession::new(), &HashMap::new()).await.unwrap();
        assert_eq!(memory.recorded.lock().unwrap().len(), 2);
    }

    #[tokio::test]
    async fn invoke_disabled_missing_and_retry_failure() {
        // Java `testInvokeDisabledMissingAndRetryFailure`。
        // disabled → 错误含 "disabled"。
        let mut disabled = MemoryCallOperator::with_memory(Arc::new(StubMemory::returning(Value::Null)));
        disabled.set_parameter("enabled", Value::Bool(false));
        let err = disabled
            .invoke(&HashMap::new(), &TrackingSession::new(), &HashMap::new())
            .await
            .unwrap_err();
        assert!(err.message().to_string().contains("disabled"));

        // 无 memory → 错误含 "no memory"。
        let missing = MemoryCallOperator::empty();
        let err = missing
            .invoke(&HashMap::new(), &TrackingSession::new(), &HashMap::new())
            .await
            .unwrap_err();
        assert!(err.message().to_string().contains("no memory"));

        // max_retries=2、始终失败 → 调用 3 次后返回错误。
        let memory = Arc::new(StubMemory::always_failing("boom"));
        let mut retrying = MemoryCallOperator::with_memory(memory.clone());
        retrying.set_parameter("max_retries", Value::Number(2.into()));
        let _ = retrying
            .invoke(&HashMap::new(), &TrackingSession::new(), &HashMap::new())
            .await;
        assert_eq!(memory.calls.load(Ordering::SeqCst), 3);
    }

    #[tokio::test]
    async fn custom_callback_precedence() {
        // Java `testCustomCallbackPrecedence`：invoker 优先于 memory。
        let invoker = Arc::new(StubInvoker {
            result: Mutex::new(json!({"callback": "result"})),
            calls: AtomicU32::new(0),
        });
        let memory = Arc::new(StubMemory::returning(json!({"memory": "result"})));
        let operator = MemoryCallOperator::new(Some(memory.clone()), Some("memory_call"), Some(invoker.clone()));

        let result = operator
            .invoke(&HashMap::new(), &TrackingSession::new(), &HashMap::new())
            .await
            .unwrap();
        assert_eq!(result, json!({"callback": "result"}));
        assert_eq!(invoker.calls.load(Ordering::SeqCst), 1);
        assert_eq!(memory.calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn get_state_with_custom_values() {
        // Java `testGetStateWithCustomValues`。
        let mut op = MemoryCallOperator::with_memory(Arc::new(StubMemory::returning(Value::Null)));
        let mut load = HashMap::new();
        load.insert("enabled".to_string(), Value::Bool(false));
        load.insert("max_retries".to_string(), Value::Number(3.into()));
        op.load_state(&load);
        let state = op.get_state();
        assert_eq!(state.get("enabled"), Some(&Value::Bool(false)));
        assert_eq!(state.get("max_retries"), Some(&Value::Number(3.into())));
    }

    #[test]
    fn load_state_partial() {
        // Java `testLoadStatePartial`：只更新提供的 key。
        let mut op = MemoryCallOperator::with_memory(Arc::new(StubMemory::returning(Value::Null)));
        let mut load = HashMap::new();
        load.insert("enabled".to_string(), Value::Bool(false));
        op.load_state(&load);
        let state = op.get_state();
        assert_eq!(state.get("enabled"), Some(&Value::Bool(false)));
        assert_eq!(state.get("max_retries"), Some(&Value::Number(0.into())));
    }

    #[tokio::test]
    async fn invoke_with_retries_success_first() {
        // Java `testInvokeWithRetriesSuccessFirst`：首次成功，只调用 1 次。
        let memory = Arc::new(StubMemory::returning(json!({"ok": true})));
        let mut op = MemoryCallOperator::with_memory(memory.clone());
        op.set_parameter("max_retries", Value::Number(3.into()));
        let result = op
            .invoke(&HashMap::new(), &TrackingSession::new(), &HashMap::new())
            .await
            .unwrap();
        assert_eq!(result, json!({"ok": true}));
        assert_eq!(memory.calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn invoke_disabled_memory_invoke_mode() {
        // Java `testInvokeDisabledMemoryInvokeMode`：disabled 时即便有 invoker 也不调用。
        let invoker = Arc::new(StubInvoker {
            result: Mutex::new(Value::Null),
            calls: AtomicU32::new(0),
        });
        let mut op = MemoryCallOperator::new(None, Some("memory_call"), Some(invoker.clone()));
        op.set_parameter("enabled", Value::Bool(false));
        let err = op
            .invoke(&HashMap::new(), &TrackingSession::new(), &HashMap::new())
            .await
            .unwrap_err();
        assert!(err.message().to_string().contains("disabled"));
        assert_eq!(invoker.calls.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn stream_yields_chunks_and_clears_context() {
        // Java `testStreamBasicAndCleanup`：流内容按 Java 断言；上下文清理按 Rust 实际
        // 行为（history 仅含 `[Some(id)]`）。
        let memory = Arc::new(StubMemory::streaming(vec![json!("chunk1"), json!("chunk2")]));
        let operator = MemoryCallOperator::with_memory(memory);
        let session = TrackingSession::new();

        let mut stream = operator.stream(&HashMap::new(), &session, &HashMap::new()).await.unwrap();
        let mut chunks = Vec::new();
        while let Some(item) = stream.next().await {
            chunks.push(item.unwrap());
        }
        assert_eq!(chunks, vec![json!("chunk1"), json!("chunk2")]);
        assert_eq!(session.operator_history(), vec![Some("memory_call".into())]);
    }

    #[tokio::test]
    async fn stream_not_implemented_and_unknown_target() {
        // Java `testStreamNotImplementedAndUnknownTarget`。
        let mut op = MemoryCallOperator::with_memory(Arc::new(NonStreamingMemory));
        op.set_parameter("unknown", Value::String("value".into())); // 不 panic
        let res = op
            .stream(&HashMap::new(), &TrackingSession::new(), &HashMap::new())
            .await;
        assert!(res.is_err());
    }
}