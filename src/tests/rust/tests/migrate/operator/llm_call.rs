//! `LLMCallOperatorTest` 迁移。
//!
//! 迁移自 `openjiuwen_src/.../operator/llm_call/LLMCallOperatorTest.java`，
//! 被测对象为 `openjiuwen_core::operator::llm_call::LLMCallOperator`。
//!
//! ## 迁移说明 / 差异
//! - Java 用 Mockito mock `Model` 并 stub `invoke/stream`；Rust 用 [`FakeLlmClient`]
//!   + `Model::with_client`（见 [`super::base`]）。
//! - 占位符：Java 用 `{{query}}`（双花括号），Rust `PromptTemplate` 用 `{query}`
//!   单花括号，运行时都替换 `query`，字面值不同但行为一致，故测试用 `{query}`。
//! - `stream` 清上下文：Java `OperatorStream.close()` 在流结束时清 `currentOperatorId`；
//!   Rust `LLMCallOperator::stream` 用 `OperatorStream::without_close`，流结束的上下文
//!   清理被推迟到 runner seam（源码注释说明），故流测试断言 history 仅含 `[Some(id)]`，
//!   与 Java 的 `[id, null]` 不同（已按 Rust 实际行为断言）。
//! - `invoke` 返回 `Value`（`Operator` trait 边界），通过 `result["content"]` 断言。

use std::collections::HashMap;

use futures::StreamExt;
use serde_json::{Value, json};

use openjiuwen_core::foundation::llm::chunk::AssistantMessageChunk;
use openjiuwen_core::foundation::llm::message::AssistantMessage;
use openjiuwen_core::operator::llm_call::LLMCallOperator;
use openjiuwen_core::operator::Operator;

use super::base::{FakeLlmClient, TrackingSession, make_fake_model};

/// 构造一个内容为 `s` 的 chunk（等价 Java `AssistantMessageChunk.builder().content(s).build()`）。
fn chunk(s: &str) -> AssistantMessageChunk {
    AssistantMessageChunk {
        content: Some(s.to_string()),
        ..AssistantMessageChunk::empty()
    }
}

#[cfg(test)]
mod llm_call_operator_tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn operator_id_and_tunables() {
        // Java 构造 5 种 freeze 组合，断言 operator id 与 tunables。
        let llm = make_fake_model(Box::new(FakeLlmClient::returning(AssistantMessage::new("x"))));
        let default_ = LLMCallOperator::new("gpt-4", llm.clone(), "sys", "{query}", false, false, Some("llm_call"), None);
        let custom = LLMCallOperator::new("gpt-4", llm.clone(), "sys", "{query}", false, true, Some("custom_id"), None);
        let frozen_system = LLMCallOperator::new("gpt-4", llm.clone(), "sys", "{query}", true, false, Some("llm_call"), None);
        let frozen_user = LLMCallOperator::new("gpt-4", llm.clone(), "sys", "{query}", false, true, Some("llm_call"), None);
        let both_frozen = LLMCallOperator::new("gpt-4", llm.clone(), "sys", "{query}", true, true, Some("llm_call"), None);

        assert_eq!(default_.get_operator_id(), "llm_call");
        assert_eq!(custom.get_operator_id(), "custom_id");

        let tunables = default_.get_tunables();
        assert!(tunables.contains_key("system_prompt"));
        assert!(tunables.contains_key("user_prompt"));
        assert_eq!(tunables.get("system_prompt").unwrap().kind, "prompt");
        assert_eq!(tunables.get("user_prompt").unwrap().kind, "prompt");

        assert!(!frozen_system.get_tunables().contains_key("system_prompt"));
        assert!(frozen_system.get_tunables().contains_key("user_prompt"));
        assert!(frozen_user.get_tunables().contains_key("system_prompt"));
        assert!(!frozen_user.get_tunables().contains_key("user_prompt"));
        assert!(both_frozen.get_tunables().is_empty());
    }

    #[test]
    fn update_system_prompt() {
        // Java `updateSystemPrompt` 直接更新 system prompt。
        let llm = make_fake_model(Box::new(FakeLlmClient::returning(AssistantMessage::new("x"))));
        let mut operator =
            LLMCallOperator::new("gpt-4", llm, "original", "{query}", false, false, Some("llm_call"), None);
        operator.update_system_prompt("Updated system prompt");
        assert_eq!(operator.get_system_prompt().content(), "Updated system prompt");
    }

    #[test]
    fn prompts_state_freeze_and_callback() {
        // Java `testPromptsStateFreezeAndCallback`：setParameter / getState / loadState /
        // freeze / 回调触发。
        let cb_targets: Arc<std::sync::Mutex<Vec<String>>> = Arc::new(std::sync::Mutex::new(Vec::new()));
        let cb = cb_targets.clone();
        let callback: Arc<dyn Fn(String, Value) + Send + Sync> = Arc::new(move |target, _v| {
            cb.lock().unwrap().push(target);
        });

        let llm = make_fake_model(Box::new(FakeLlmClient::returning(AssistantMessage::new("x"))));
        let mut operator = LLMCallOperator::new(
            "gpt-4",
            llm,
            "You are a helpful assistant.",
            "Answer: {query}",
            false,
            false,
            Some("llm_call"),
            Some(callback),
        );

        operator.set_parameter("system_prompt", Value::String("New system prompt".into()));
        operator.set_parameter("user_prompt", Value::String("New: {query}".into()));
        assert_eq!(operator.get_system_prompt().content(), "New system prompt");
        assert_eq!(operator.get_user_prompt().content(), "New: {query}");
        assert_eq!(
            cb_targets.lock().unwrap().clone(),
            vec!["system_prompt".to_string(), "user_prompt".to_string()]
        );

        let state = operator.get_state();
        assert_eq!(state.get("system_prompt"), Some(&Value::String("New system prompt".into())));
        assert_eq!(state.get("user_prompt"), Some(&Value::String("New: {query}".into())));

        let mut load = HashMap::new();
        load.insert("system_prompt".to_string(), Value::String("Loaded system".into()));
        load.insert("user_prompt".to_string(), Value::String("Loaded: {query}".into()));
        operator.load_state(&load);
        assert_eq!(operator.get_system_prompt().content(), "Loaded system");
        assert_eq!(operator.get_user_prompt().content(), "Loaded: {query}");

        operator.update_user_prompt("");
        assert_eq!(operator.get_user_prompt().content(), "");

        let mut partial = HashMap::new();
        partial.insert("system_prompt".to_string(), Value::String("Partial load".into()));
        operator.load_state(&partial);
        assert_eq!(operator.get_system_prompt().content(), "Partial load");
        assert_eq!(operator.get_user_prompt().content(), "");

        operator.set_freeze_system_prompt(true);
        operator.set_freeze_user_prompt(true);
        assert!(operator.get_freeze_system_prompt());
        assert!(operator.get_freeze_user_prompt());

        operator.set_parameter("system_prompt", Value::String("ignored".into()));
        operator.set_parameter("user_prompt", Value::String("ignored".into()));
        assert_eq!(operator.get_system_prompt().content(), "Partial load");
        assert_eq!(operator.get_user_prompt().content(), "");
    }

    #[tokio::test]
    async fn invoke_formats_prompt_and_clears_context() {
        // Java `testInvokeBasicAndHistory`。
        let client = FakeLlmClient::returning(AssistantMessage::new("Hello!"));
        let llm = make_fake_model(Box::new(client.clone()));
        let operator = LLMCallOperator::new(
            "gpt-4",
            llm,
            "You are a helpful assistant.",
            "Answer: {query}",
            false,
            false,
            Some("llm_call"),
            None,
        );
        let session = TrackingSession::new();

        let mut inputs = HashMap::new();
        inputs.insert("query".to_string(), Value::String("new question".into()));
        let mut kwargs = HashMap::new();
        kwargs.insert(
            "history".to_string(),
            Value::Array(vec![json!({"role": "user", "content": "past"})]),
        );

        let result = operator.invoke(&inputs, &session, &kwargs).await.unwrap();
        assert_eq!(result["content"], "Hello!");

        // 同步 invoke 会设置并清理操作符上下文。
        assert_eq!(session.operator_history(), vec![Some("llm_call".into()), None]);
        assert_eq!(session.current_operator_id(), None);

        let recorded = client.recorded_invokes.lock().unwrap().clone();
        assert_eq!(recorded.len(), 1);
        let msgs = &recorded[0];
        assert_eq!(msgs.len(), 3);
        assert_eq!(msgs[0].role, "system");
        assert_eq!(msgs[0].content_str(), "You are a helpful assistant.");
        assert_eq!(msgs[1].content_str(), "past");
        assert_eq!(msgs[2].content_str(), "Answer: new question");
    }

    #[tokio::test]
    async fn invoke_forwards_tools_and_passthrough_messages() {
        // Java `testInvokeWithToolsAndPassthroughMessages`。
        let client = FakeLlmClient::returning(AssistantMessage::new("response"));
        let llm = make_fake_model(Box::new(client.clone()));
        let operator =
            LLMCallOperator::new("gpt-4", llm, "sys", "{query}", false, false, Some("llm_call"), None);

        let mut inputs = HashMap::new();
        inputs.insert(
            "messages".to_string(),
            Value::Array(vec![
                json!({"role": "user", "content": "context"}),
                json!({"role": "assistant", "content": "answer"}),
            ]),
        );
        let mut kwargs = HashMap::new();
        kwargs.insert(
            "tools".to_string(),
            Value::Array(vec![json!({"name": "get_weather", "description": "Get weather"})]),
        );

        let _ = operator
            .invoke(&inputs, &TrackingSession::new(), &kwargs)
            .await
            .unwrap();

        let recorded = client.recorded_invokes.lock().unwrap().clone();
        let msgs = &recorded[0];
        assert_eq!(msgs.len(), 3);
        assert_eq!(msgs[0].content_str(), "sys");
        assert_eq!(msgs[1].content_str(), "context");
        assert_eq!(msgs[2].content_str(), "answer");

        let tools = client.recorded_tools.lock().unwrap().clone();
        let tools = tools[0].as_ref().expect("tools forwarded");
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0].name, "get_weather");
        assert_eq!(tools[0].description, "Get weather");
    }

    #[tokio::test]
    async fn stream_yields_chunks() {
        // Java `testStreamBasicAndCleanup`：断言流内容；上下文清理按 Rust 实际行为
        // （流结束清理被推迟到 runner seam，故 history 仅含 `[Some(id)]`）。
        let client = FakeLlmClient::streaming(vec![chunk("Hel"), chunk("lo!")]);
        let llm = make_fake_model(Box::new(client));
        let operator =
            LLMCallOperator::new("test", llm, "sys", "{query}", false, false, Some("llm_call"), None);
        let session = TrackingSession::new();

        let mut inputs = HashMap::new();
        inputs.insert("query".to_string(), Value::String("hi".into()));

        let mut stream = operator.stream(&inputs, &session, &HashMap::new()).await.unwrap();
        let mut chunks = Vec::new();
        while let Some(item) = stream.next().await {
            chunks.push(item.unwrap());
        }
        assert_eq!(chunks.len(), 2);
        assert_eq!(chunks[0]["content"], "Hel");
        assert_eq!(chunks[1]["content"], "lo!");
        assert_eq!(session.operator_history(), vec![Some("llm_call".into())]);
    }
}