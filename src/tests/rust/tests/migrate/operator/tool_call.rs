//! `ToolCallOperatorTest` 迁移。
//!
//! 迁移自 `openjiuwen_src/.../operator/tool_call/ToolCallOperatorTest.java`，
//! 被测对象为 `openjiuwen_core::operator::tool_call::ToolCallOperator`。
//!
//! ## 迁移说明 / 差异
//! - Java 用 Mockito mock `ToolRegistry` / `ToolExecutor`；Rust 用本文件内的
//!   [`StubRegistry`] / [`StubExecutor`] 实现对应 trait。
//! - Java `TestTool`（继承 `Tool`）→ Rust [`StubTool`]（实现 `Tool` trait）。Rust
//!   `Tool::invoke` 接收单个 `Value`；操作符在 direct 模式把 `(inputs, kwargs)` 序列化为
//!   `{"inputs":...,"kwargs":...}` 传入，故断言 `recorded[0]["inputs"]` / `["kwargs"]`。
//! - "no tool" 错误：Java `IllegalStateException("...no tool...")` = Rust
//!   `Err("ToolCallOperator has no tool configured")`，断言含 "no tool"。
//! - `stream` 清上下文：Rust `ToolCallOperator::stream` 用 `OperatorStream::without_close`，
//!   流结束清理被推迟到 runner seam，故流测试断言 history 仅含 `[Some(id)]`。

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use futures::StreamExt;
use serde_json::{Value, json};

use openjiuwen_core::common::exception::{BaseError, StatusCode, build_error};
use openjiuwen_core::foundation::llm::message::ToolMessage;
use openjiuwen_core::foundation::tool::tool_card::{Tool, ToolCard};
use openjiuwen_core::operator::Operator;
use openjiuwen_core::operator::tool_call::tool_call_operator::ToolCallOperator;
use openjiuwen_core::operator::tool_call::tool_execution_result::ToolExecutionResult;
use openjiuwen_core::operator::tool_call::{ToolExecutor, ToolRegistry};

use super::base::TrackingSession;

/// 可配置的 `Tool` 桩：`invoke` 返回固定结果，`invoke_as_stream` 返回固定 chunk /
/// 指定错误；记录每次 invoke 收到的输入。
struct StubTool {
    card: ToolCard,
    invoke_result: Mutex<Value>,
    stream_values: Mutex<Vec<Value>>,
    stream_error: Mutex<Option<String>>,
    recorded_inputs: Mutex<Vec<Value>>,
}

impl StubTool {
    fn new() -> Self {
        Self {
            card: ToolCard::new("tool-id", "test-tool", "test tool"),
            invoke_result: Mutex::new(json!({"result": "success"})),
            stream_values: Mutex::new(Vec::new()),
            stream_error: Mutex::new(None),
            recorded_inputs: Mutex::new(Vec::new()),
        }
    }
}

#[async_trait]
impl Tool for StubTool {
    fn card(&self) -> &ToolCard {
        &self.card
    }

    async fn invoke(&self, inputs: Value) -> Result<Value, BaseError> {
        self.recorded_inputs.lock().unwrap().push(inputs.clone());
        Ok(self.invoke_result.lock().unwrap().clone())
    }

    async fn invoke_as_stream(&self, _inputs: Value) -> Vec<Result<Value, BaseError>> {
        if let Some(e) = self.stream_error.lock().unwrap().clone() {
            return vec![Err(build_error(StatusCode::Error, e))];
        }
        self.stream_values
            .lock()
            .unwrap()
            .clone()
            .into_iter()
            .map(Ok::<Value, BaseError>)
            .collect()
    }
}

/// `ToolRegistry` 桩：记录 `set_tool_description` 调用。
struct StubRegistry {
    descriptions: Mutex<Vec<(String, String)>>,
}

impl ToolRegistry for StubRegistry {
    fn set_tool_description(&self, tool_name: &str, description: &str) {
        self.descriptions
            .lock()
            .unwrap()
            .push((tool_name.to_string(), description.to_string()));
    }
}

/// `ToolExecutor` 桩：router 模式执行，按 tool_call 的 name 返回结果。
struct StubExecutor {
    executions: AtomicU32,
}

#[async_trait]
impl ToolExecutor for StubExecutor {
    async fn execute(
        &self,
        tool_call: Value,
        _session: &dyn openjiuwen_core::session::SessionApi,
    ) -> Result<ToolExecutionResult, BaseError> {
        self.executions.fetch_add(1, Ordering::SeqCst);
        let name = tool_call["name"].as_str().unwrap_or("").to_string();
        Ok(ToolExecutionResult {
            result: json!({"result": format!("executed {}", name)}),
            tool_message: ToolMessage::new("call-1", ""),
        })
    }
}

#[cfg(test)]
mod tool_call_operator_tests {
    use super::*;

    #[test]
    fn operator_id_and_tunables() {
        // Java `testOperatorIdAndTunables`。
        let tool: Arc<dyn Tool> = Arc::new(StubTool::new());
        let operator = ToolCallOperator::with_tool(tool.clone());
        let custom = ToolCallOperator::new(Some(tool.clone()), Some("custom_tool"), None, None);
        assert_eq!(operator.get_operator_id(), "tool_call");
        assert_eq!(custom.get_operator_id(), "custom_tool");
        // 无 registry → 无 tool_description tunable。
        assert!(!operator.get_tunables().contains_key("tool_description"));

        let registry: Arc<dyn ToolRegistry> = Arc::new(StubRegistry {
            descriptions: Mutex::new(Vec::new()),
        });
        let with_registry = ToolCallOperator::new(Some(tool), Some("tool_call"), None, Some(registry));
        let tunables = with_registry.get_tunables();
        assert!(tunables.contains_key("tool_description"));
        assert_eq!(tunables.get("tool_description").unwrap().kind, "text");
    }

    #[test]
    fn set_parameter_updates_registry_and_ignores_invalid() {
        // Java `testSetParameter`。
        let registry = Arc::new(StubRegistry {
            descriptions: Mutex::new(Vec::new()),
        });
        let mut operator = ToolCallOperator::new(
            Some(Arc::new(StubTool::new())),
            Some("tool_call"),
            None,
            Some(registry.clone()),
        );

        operator.set_parameter(
            "tool_description",
            json!({"tool1": "Updated description 1", "tool2": "Updated description 2"}),
        );
        assert_eq!(
            registry.descriptions.lock().unwrap().clone(),
            vec![
                ("tool1".to_string(), "Updated description 1".to_string()),
                ("tool2".to_string(), "Updated description 2".to_string()),
            ]
        );

        // 未知 target 与非法输入不产生新的 registry 调用。
        operator.set_parameter("unknown", Value::String("value".into()));
        operator.set_parameter("tool_description", Value::String("not a dict".into()));
        assert_eq!(registry.descriptions.lock().unwrap().len(), 2);

        // 无 registry → 不 panic。
        let mut no_registry = ToolCallOperator::with_tool(Arc::new(StubTool::new()));
        no_registry.set_parameter("tool_description", json!({"tool1": "desc"}));
    }

    #[tokio::test]
    async fn invoke_direct_mode_and_kwargs() {
        // Java `testInvokeBasicAndKwargs`。
        let tool = Arc::new(StubTool::new());
        let operator = ToolCallOperator::with_tool(tool.clone());
        let session = TrackingSession::new();

        let mut inputs = HashMap::new();
        inputs.insert("param".to_string(), Value::String("value".into()));
        let mut kwargs = HashMap::new();
        kwargs.insert("extra_arg".to_string(), Value::String("test".into()));

        let result = operator.invoke(&inputs, &session, &kwargs).await.unwrap();
        assert_eq!(result, json!({"result": "success"}));

        let recorded = tool.recorded_inputs.lock().unwrap().clone();
        assert_eq!(recorded[0]["inputs"]["param"], "value");
        assert_eq!(recorded[0]["kwargs"]["extra_arg"], "test");

        assert_eq!(session.operator_history(), vec![Some("tool_call".into()), None]);
        assert_eq!(session.current_operator_id(), None);
    }

    #[tokio::test]
    async fn invoke_missing_tool_and_router_mode() {
        // Java `testInvokeMissingToolAndRouterMode`。
        // 无 tool → 错误含 "no tool"。
        let missing = ToolCallOperator::empty();
        let err = missing
            .invoke(&HashMap::new(), &TrackingSession::new(), &HashMap::new())
            .await
            .unwrap_err();
        assert!(err.message().to_string().contains("no tool"));

        // router 模式：批量执行 tool_calls。
        let executor = Arc::new(StubExecutor {
            executions: AtomicU32::new(0),
        });
        let router = ToolCallOperator::with_executor(executor.clone());
        let mut inputs = HashMap::new();
        inputs.insert(
            "tool_calls".to_string(),
            Value::Array(vec![
                json!({"name": "func1", "args": {}}),
                json!({"name": "func2", "args": {}}),
            ]),
        );
        let result = router
            .invoke(&inputs, &TrackingSession::new(), &HashMap::new())
            .await
            .unwrap();
        let arr = result.as_array().expect("router returns array");
        assert_eq!(arr.len(), 2);
        // StubExecutor 的 tool 输出本身是 `{"result": "executed funcX"}`，router 再包一层
        // `{"result": <tool 输出>}`，故需两级索引取到字符串。
        assert_eq!(arr[0]["result"]["result"], "executed func1");
        assert_eq!(arr[1]["result"]["result"], "executed func2");
        assert_eq!(executor.executions.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn stream_yields_chunks_and_clears_context() {
        // Java `testStreamBasicAndCleanup`：流内容按 Java 断言；上下文清理按 Rust 实际
        // 行为（history 仅含 `[Some(id)]`）。
        let mut tool = StubTool::new();
        tool.stream_values = Mutex::new(vec![json!("chunk1"), json!("chunk2")]);
        let operator = ToolCallOperator::with_tool(Arc::new(tool));
        let session = TrackingSession::new();

        let mut stream = operator.stream(&HashMap::new(), &session, &HashMap::new()).await.unwrap();
        let mut chunks = Vec::new();
        while let Some(item) = stream.next().await {
            chunks.push(item.unwrap());
        }
        assert_eq!(chunks, vec![json!("chunk1"), json!("chunk2")]);
        assert_eq!(session.operator_history(), vec![Some("tool_call".into())]);
    }

    #[tokio::test]
    async fn stream_not_implemented() {
        // Java `testStreamNotImplemented`：tool 抛 "tool stream not implemented"。
        let mut tool = StubTool::new();
        tool.stream_error = Mutex::new(Some("tool stream not implemented".to_string()));
        let operator = ToolCallOperator::with_tool(Arc::new(tool));

        let mut stream = operator
            .stream(&HashMap::new(), &TrackingSession::new(), &HashMap::new())
            .await
            .unwrap();
        let first = stream.next().await;
        assert!(first.is_some_and(|r| r.is_err()));
    }
}