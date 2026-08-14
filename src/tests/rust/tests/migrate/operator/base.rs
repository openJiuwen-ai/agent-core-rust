//! `operator` 基础支持与 `OperatorBaseTest` / `OperatorTestSupport` 迁移。
//!
//! 迁移自 Java：
//! - `OperatorTestSupport.java` → [`TrackingSession`]（等价 Java `TrackingSession`，
//!   记录每次 `set_current_operator_id` 调用）+ 共享 fake LLM client
//!   [`FakeLlmClient`]（等价 Java `mock(Model.class)`）。
//! - `OperatorBaseTest.java` → TunableSpec 构造 + Operator 抽象契约
//!   （默认 `stream` 返回错误，等价 Java `UnsupportedOperationException`）。
//!
//! ## 迁移说明 / 差异
//! - Java `Operator` 是抽象类，`stream` 抛 `UnsupportedOperationException`；
//!   Rust `Operator` 是 trait，默认 `stream` 返回 `Err(BaseError)`。断言改为 `is_err()`。
//! - Java 通过反射检查抽象方法；Rust 无反射，改为实现一个 `ConcreteOperator` 并通过
//!   trait 边界验证默认行为（trait 对象安全 + 默认 `stream` 报错）。
//! - `TunableSpec`：Java record 的 `constraint()` 可为 `null`；Rust 用 `Value::Null` 表示。
//! - Java 用 Mockito mock `Model`；Rust `Model` 是具体 struct（包装 `BaseModelClient`），
//!   测试用 `Model::with_client` 注入 [`FakeLlmClient`]（`Model::with_client` 为 `#[cfg(test)]`）。

use std::collections::HashMap;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use futures::Stream;
use serde_json::Value;

use openjiuwen_core::common::exception::{BaseError, StatusCode, build_error};
use openjiuwen_core::foundation::llm::chunk::AssistantMessageChunk;
use openjiuwen_core::foundation::llm::client::BaseModelClient;
use openjiuwen_core::foundation::llm::message::{AssistantMessage, BaseMessage};
use openjiuwen_core::foundation::llm::model::Model;
use openjiuwen_core::foundation::llm::model_request_config::{ModelClientConfig, ModelRequestConfig};
use openjiuwen_core::foundation::tool::tool_info::ToolInfo;
use openjiuwen_core::session::SessionApi;

/// Java `OperatorTestSupport.TrackingSession` 的等价实现。
///
/// 记录每次 `set_current_operator_id` 调用（操作符 id 历史），用于断言操作符上下文
/// 的设置与清理（Java 的 `operatorHistory` / `currentOperatorId`）。
pub struct TrackingSession {
    state: Mutex<HashMap<String, Value>>,
    operator_history: Mutex<Vec<Option<String>>>,
    current_operator_id: Mutex<Option<String>>,
}

impl TrackingSession {
    pub fn new() -> Self {
        Self {
            state: Mutex::new(HashMap::new()),
            operator_history: Mutex::new(Vec::new()),
            current_operator_id: Mutex::new(None),
        }
    }

    /// 等价 Java `getOperatorHistory()`。
    pub fn operator_history(&self) -> Vec<Option<String>> {
        self.operator_history.lock().unwrap().clone()
    }

    /// 等价 Java `getCurrentOperatorId()`。
    pub fn current_operator_id(&self) -> Option<String> {
        self.current_operator_id.lock().unwrap().clone()
    }
}

impl SessionApi for TrackingSession {
    fn get_session_id(&self) -> &str {
        "test-session"
    }

    fn get_state(&self, key: &str) -> Option<Value> {
        self.state.lock().unwrap().get(key).cloned()
    }

    fn update_state(&self, state: &HashMap<String, Value>) -> Result<(), BaseError> {
        self.state.lock().unwrap().extend(state.clone());
        Ok(())
    }

    fn set_current_operator_id(&self, operator_id: Option<&str>) {
        self.operator_history
            .lock()
            .unwrap()
            .push(operator_id.map(|s| s.to_string()));
        *self.current_operator_id.lock().unwrap() = operator_id.map(|s| s.to_string());
    }

    fn get_current_operator_id(&self) -> Option<String> {
        self.current_operator_id.lock().unwrap().clone()
    }
}

/// 共享 fake LLM client（等价 Java `mock(Model.class)` + `when(invoke/stream)`）。
///
/// - `invoke` 返回固定的 [`AssistantMessage`]（或指定错误），并记录每次收到的
///   `messages` / `tools`；
/// - `stream` 返回固定 chunk 序列。
#[derive(Clone)]
pub struct FakeLlmClient {
    pub invoke_result: Arc<Mutex<Option<AssistantMessage>>>,
    pub invoke_error: Arc<Mutex<Option<String>>>,
    pub recorded_invokes: Arc<Mutex<Vec<Vec<BaseMessage>>>>,
    pub recorded_tools: Arc<Mutex<Vec<Option<Vec<ToolInfo>>>>>,
    pub stream_chunks: Arc<Mutex<Vec<AssistantMessageChunk>>>,
}

impl FakeLlmClient {
    pub fn returning(result: AssistantMessage) -> Self {
        Self {
            invoke_result: Arc::new(Mutex::new(Some(result))),
            invoke_error: Arc::new(Mutex::new(None)),
            recorded_invokes: Arc::new(Mutex::new(Vec::new())),
            recorded_tools: Arc::new(Mutex::new(Vec::new())),
            stream_chunks: Arc::new(Mutex::new(Vec::new())),
        }
    }

    pub fn failing(message: &str) -> Self {
        Self {
            invoke_result: Arc::new(Mutex::new(None)),
            invoke_error: Arc::new(Mutex::new(Some(message.to_string()))),
            recorded_invokes: Arc::new(Mutex::new(Vec::new())),
            recorded_tools: Arc::new(Mutex::new(Vec::new())),
            stream_chunks: Arc::new(Mutex::new(Vec::new())),
        }
    }

    pub fn streaming(chunks: Vec<AssistantMessageChunk>) -> Self {
        Self {
            invoke_result: Arc::new(Mutex::new(None)),
            invoke_error: Arc::new(Mutex::new(None)),
            recorded_invokes: Arc::new(Mutex::new(Vec::new())),
            recorded_tools: Arc::new(Mutex::new(Vec::new())),
            stream_chunks: Arc::new(Mutex::new(chunks)),
        }
    }
}

#[async_trait]
impl BaseModelClient for FakeLlmClient {
    async fn invoke(
        &self,
        _model: &str,
        messages: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
    ) -> Result<AssistantMessage, BaseError> {
        self.recorded_invokes
            .lock()
            .unwrap()
            .push(messages.to_vec());
        self.recorded_tools.lock().unwrap().push(tools.map(|t| t.to_vec()));
        if let Some(err) = self.invoke_error.lock().unwrap().clone() {
            return Err(build_error(StatusCode::Error, err));
        }
        Ok(self
            .invoke_result
            .lock()
            .unwrap()
            .as_ref()
            .expect("FakeLlmClient invoke result not set")
            .clone())
    }

    fn stream(
        &self,
        _model: &str,
        _messages: &[BaseMessage],
        _tools: Option<&[ToolInfo]>,
    ) -> Pin<Box<dyn Stream<Item = Result<AssistantMessageChunk, BaseError>> + Send>> {
        let chunks = self.stream_chunks.lock().unwrap().clone();
        Box::pin(
            futures::stream::iter(chunks.into_iter().map(Ok::<AssistantMessageChunk, BaseError>)),
        )
    }
}

/// 用 fake client 构造一个 `Arc<Model>`（`Model::with_client`，仅测试可用；等价 Java
/// `mock(Model.class)`）。
pub fn make_fake_model(client: Box<dyn BaseModelClient>) -> Arc<Model> {
    let cc = ModelClientConfig::new("OpenAI", "key", "https://test/v1");
    let mc = ModelRequestConfig::new("gpt-4");
    Arc::new(Model::with_client(client, cc, Some(mc)))
}

#[cfg(test)]
mod tunable_spec_tests {
    use super::*;
    use openjiuwen_core::operator::TunableSpec;
    use serde_json::json;

    #[test]
    fn initializes_with_all_params() {
        // Java `TunableSpec("temperature", "continuous", "model.temperature", Map.of(...))`.
        let spec = TunableSpec::with_constraint(
            "temperature",
            "continuous",
            "model.temperature",
            json!({"min": 0.0, "max": 1.0}),
        );
        assert_eq!(spec.name, "temperature");
        assert_eq!(spec.kind, "continuous");
        assert_eq!(spec.path, "model.temperature");
        assert_eq!(spec.constraint, json!({"min": 0.0, "max": 1.0}));
    }

    #[test]
    fn initializes_with_minimal_params() {
        // Java `TunableSpec("prompt", "prompt", "prompt")` → constraint = null.
        let spec = TunableSpec::new("prompt", "prompt", "prompt");
        assert_eq!(spec.name, "prompt");
        assert_eq!(spec.kind, "prompt");
        assert_eq!(spec.path, "prompt");
        assert_eq!(spec.constraint, Value::Null);
    }
}

#[cfg(test)]
mod operator_contract_tests {
    use super::*;
    use openjiuwen_core::operator::{Operator, OperatorStream, TunableSpec};

    /// 等价 Java `ConcreteOperator extends Operator`（仅实现必需抽象方法）。
    struct ConcreteOperator;

    #[async_trait]
    impl Operator for ConcreteOperator {
        fn get_operator_id(&self) -> &str {
            "test_operator"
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
            Ok(Value::String("result".into()))
        }
    }

    #[tokio::test]
    async fn default_stream_returns_unsupported() {
        // Rust `Operator::stream` 默认实现返回 Err（等价 Java 抽象类默认
        // `stream` 抛 `UnsupportedOperationException("stream not implemented")`）。
        let op = ConcreteOperator;
        let inputs = HashMap::new();
        let session = TrackingSession::new();
        let res: Result<OperatorStream<Value>, BaseError> =
            op.stream(&inputs, &session, &HashMap::new()).await;
        assert!(res.is_err());
    }

    #[test]
    fn set_operator_context_tracks_and_clears() {
        // `setOperatorContext(Session, id)` / `setOperatorContext(Session, null)` 的默认
        // 语义：设置 / 清理 session 上的 current_operator_id。
        let op = ConcreteOperator;
        let session = TrackingSession::new();
        op.set_operator_context(&session, Some("test_operator"));
        assert_eq!(session.current_operator_id(), Some("test_operator".to_string()));
        op.set_operator_context(&session, None);
        assert_eq!(session.current_operator_id(), None);
        assert_eq!(
            session.operator_history(),
            vec![Some("test_operator".to_string()), None]
        );
    }
}