//! `LegacyLLMCallTest` 迁移（`LegacyLLMCallReactiveTest` 跳过）。
//!
//! 迁移自 `openjiuwen_src/.../operator/legacy/llm_call/LegacyLLMCallTest.java`，
//! 被测对象为 `openjiuwen_core::operator::legacy::llm_call::LLMCall`。
//!
//! ## 迁移说明 / 差异
//! - Java 用 `mock(Model.class)` + `ArgumentCaptor` 校验消息；Rust 用 [`FakeLlmClient`]
//!   记录收到的 messages（见 [`super::base`]）。
//! - 占位符 `{{query}}` → Rust `{query}`（行为一致，见 [`super::llm_call`]）。
//! - Java `LegacyStream.close()` 同步调用 `optimizerCallback.onComplete(...)`；Rust
//!   `LLMCall::stream` 的 `on_close` 通过 `tokio::spawn` 异步 fire-and-forget 运行回调
//!   （`on_complete` 是 async，且 on_close 无法直接 `.await`），无法确定性断言异步累积
//!   结果，故 `streamAggregatesChunksForOptimizerCallback` 用例跳过（见下方说明）。
//!
//! ## 跳过项
//! - `LegacyLLMCallReactiveTest`（`invokeMonoDelegatesToInvoke` /
//!   `invokeMonoPropagatesExceptionUnwrapped` / `streamFluxEmitsAllChunksInOrder` /
//!   `streamFluxCancellationStopsIteration`）：依赖 Reactor `StepVerifier` 与 Flux 取消
//!   语义（cancel 后立即停止迭代），Rust 无对应 run-time 取消保证；Rust 的
//!   `invoke_async`/`stream_async` 是薄委托（直接 await 同步 `invoke`/`stream`），
//!   其行为已由同步测试覆盖，故宏观对照后跳过。
//! - `LegacyLLMCallTest.streamAggregatesChunksForOptimizerCallback`：Rust 流结束回调经
//!   `tokio::spawn` 异步 fire-and-forget 运行，无法确定性断言回调累积的 "Hello"。

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use serde_json::Value;

use openjiuwen_core::common::exception::BaseError;
use openjiuwen_core::foundation::llm::message::{AssistantMessage, BaseMessage};
use openjiuwen_core::operator::legacy::llm_call::llm_call::LLMCall;
use openjiuwen_core::operator::legacy::llm_call::LegacyOptimizerCallback;

use super::base::{FakeLlmClient, TrackingSession, make_fake_model};

/// `LegacyOptimizerCallback` 桩：记录传入的 response。
struct RecordingCallback {
    sink: Arc<Mutex<Option<Value>>>,
}

#[async_trait]
impl LegacyOptimizerCallback for RecordingCallback {
    async fn on_complete(
        &self,
        _llm_call_id: &str,
        _inputs: &HashMap<String, Value>,
        response: Value,
        _session: &dyn openjiuwen_core::session::SessionApi,
    ) -> Result<(), BaseError> {
        *self.sink.lock().unwrap() = Some(response);
        Ok(())
    }
}

#[cfg(test)]
mod legacy_llm_call_tests {
    use super::*;

    #[tokio::test]
    async fn invoke_calls_optimizer_callback_without_operator_context() {
        // Java `invokeCallsOptimizerCallbackWithoutOperatorContext`。
        let client = FakeLlmClient::returning(AssistantMessage::new("legacy-response"));
        let llm = make_fake_model(Box::new(client.clone()));
        let sink: Arc<Mutex<Option<Value>>> = Arc::new(Mutex::new(None));
        let mut legacy = LLMCall::with_prompts("gpt-4", llm, "sys", "{query}");
        legacy.set_optimizer_callback(Arc::new(RecordingCallback { sink: sink.clone() }));

        let session = TrackingSession::new();
        let mut inputs = HashMap::new();
        inputs.insert("query".to_string(), Value::String("hello".into()));
        let history = vec![BaseMessage {
            role: "user".to_string(),
            content: Value::String("history".into()),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        }];

        let result = legacy.invoke(&inputs, &session, Some(&history), None).await.unwrap();
        assert_eq!(result.content_str(), "legacy-response");
        // 回调收到与返回相同的 AssistantMessage（序列化为 Value）。
        assert_eq!(
            sink.lock().unwrap().clone(),
            Some(serde_json::to_value(&result).unwrap())
        );
        // legacy LLMCall 不是 Operator，不设置操作符上下文。
        assert!(session.operator_history().is_empty());
        assert_eq!(session.current_operator_id(), None);

        // 传给底层模型的消息：system + history + user。
        let recorded = client.recorded_invokes.lock().unwrap().clone();
        let msgs = &recorded[0];
        assert_eq!(msgs.len(), 3);
        assert_eq!(msgs[0].content_str(), "sys");
        assert_eq!(msgs[1].content_str(), "history");
        assert_eq!(msgs[2].content_str(), "hello");
    }
}