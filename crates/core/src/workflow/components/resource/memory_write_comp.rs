//! `resource/memory_write_comp.py` — `MemoryWriteComponent`.
//!
//! A workflow node that hands a batch of messages to the long-term memory
//! engine for ingestion (and, when `gen_mem` is on, memory generation).
//!
//! # Python → Rust mapping (memory_write_comp.py)
//!
//! | Python | here |
//! |---|---|
//! | `MemoryWriteCompConfig` (33-40) | [`MemoryWriteCompConfig`] |
//! | `MemoryWriteInput` (43-46) | [`MemoryWriteInput`] |
//! | `MemoryWriteOutput` (49-50) | [`MemoryWriteOutput`] |
//! | `MemoryWriteExecutable` (53) | [`MemoryWriteExecutable`] |
//! | `invoke` (60-129) | [`MemoryWriteExecutable::invoke_impl`] |
//! | `_set_session` (131-132) | **dropped** (see divergences) |
//! | `validate_inputs` (134-143) | [`MemoryWriteExecutable::validate_inputs`] |
//! | `MemoryWriteComponent` (146-155) | [`MemoryWriteComponent`] |
//! | `from …memory.long_term_memory import LongTermMemory` (26) | [`super::long_term_memory`] (injected) |
//!
//! # Divergences (documented)
//!
//! 1. **The memory engine is injected, not imported.** See
//!    [`super::long_term_memory`] — the config carries an
//!    `Arc<dyn LongTermMemory>` where upstream holds the `Singleton` engine.
//! 2. **`_session` is dropped.** Upstream stores the node session in
//!    `_set_session` and reads it only inside `workflow_logger.*` calls
//!    (`component_id` / `session_id`); this port has no structured-logger port
//!    (C34.2's convention), so the field, its setter and `UserConfig.is_sensitive()`
//!    have no reader. The `invoke` session parameter is likewise unused.
//! 3. **The wrapped error's message is re-rendered.** Upstream's
//!    `f"Memory write call failed: {e}"` interpolates `str(exception)`;
//!    [`BaseError`] has no `Display`, so the port interpolates
//!    [`BaseError::message`]. The `cause=e` chain has no reachable analogue
//!    (same as `knowledge_retrieval_comp`).
//! 4. **`MemoryWriteOutput` is mirrored but unused** — upstream also never
//!    constructs it: `invoke` returns the dict literal `{"success": True}`
//!    (memory_write_comp.py:113-115, against the declared `-> Output`). The
//!    port builds the same value; the struct is kept because the TSV covers the
//!    module (the `base.py:54` `ComponentState` precedent).
//! 5. **`MemoryWriteComponent(component_config=None)` has no Rust analogue** —
//!    the config is required (upstream's `to_executable()` would fail on
//!    `None.memory`). Same divergence as `KnowledgeRetrievalComponent`.
//! 6. **`timestamp` requires an offset on the wire.** Python's
//!    `Optional[datetime]` accepts a naive value; the port's
//!    `Option<DateTime<Utc>>` cannot (see [`super::long_term_memory`]
//!    divergence 4).
//! 7. **The input model is a closed struct.** Python's `extra="allow"`
//!    (memory_write_comp.py:46) accepts unknown keys and exposes them as
//!    attributes; [`MemoryWriteInput::model_validate`] ignores them.
//! 8. **`messages` reaches the node as JSON.** The port's node currency is
//!    [`Value`], so each element is decoded into [`BaseMessage`]; pydantic
//!    accepted either model instances or dicts, so this is a currency note
//!    rather than a behaviour change.

use std::sync::Arc;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::common::exception::{build_error_with_kv, BaseError, StatusCode};
use crate::graph::executable::Executable;
use crate::models::message::BaseMessage;
use crate::session::node_session_api::NodeSessionApi;
use crate::workflow::components::base::ComponentConfig;
use crate::workflow::components::component::{ComponentComposable, ComponentExecutable};

use super::long_term_memory::{
    AddMessagesRequest, AgentMemoryConfig, LongTermMemory, LONG_TERM_MEMORY_DEFAULT_VALUE,
};

/// `build_error(COMPONENT_MEMORY_WRITE_INPUT_PARAM_ERROR, error_msg=…)`.
fn input_param_error(message: &str) -> BaseError {
    build_error_with_kv(
        StatusCode::ComponentMemoryWriteInputParamError,
        "",
        &[("error_msg", json!(message))],
    )
}

/// `build_error(COMPONENT_MEMORY_WRITE_INVOKE_CALL_FAILED, error_msg=…)`.
fn invoke_call_failed(message: &str) -> BaseError {
    build_error_with_kv(
        StatusCode::ComponentMemoryWriteInvokeCallFailed,
        "",
        &[("error_msg", json!(message))],
    )
}

// ---- MemoryWriteCompConfig (memory_write_comp.py:33-40) ----

/// Python `MemoryWriteCompConfig` (memory_write_comp.py:33) — the pydantic
/// dataclass, with the injected engine of divergence 1.
///
/// Not `Serialize`/`Deserialize`/`Debug`: the [`LongTermMemory`] field is a
/// trait object (the same stance as
/// [`KnowledgeRetrievalCompConfig`](super::knowledge_retrieval_comp::KnowledgeRetrievalCompConfig)).
#[derive(Clone)]
pub struct MemoryWriteCompConfig {
    /// The inherited `ComponentConfig` half.
    pub base: ComponentConfig,
    /// `memory` — required upstream (no default).
    pub memory: Arc<dyn LongTermMemory>,
    /// `scope_id`, default `LongTermMemory.DEFAULT_VALUE`.
    pub scope_id: String,
    /// `user_id`, default `LongTermMemory.DEFAULT_VALUE`.
    pub user_id: String,
    /// `session_id`, default `LongTermMemory.DEFAULT_VALUE`.
    pub session_id: String,
    /// `agent_config`, default `AgentMemoryConfig()`.
    pub agent_config: AgentMemoryConfig,
    /// `gen_mem`, default `True`.
    pub gen_mem: bool,
    /// `gen_mem_with_history_msg_num`, default `2`.
    pub gen_mem_with_history_msg_num: i64,
}

impl MemoryWriteCompConfig {
    /// The Python dataclass's defaults, with `memory` supplied (Rust struct
    /// literals carry no field defaults, and the one required field has no
    /// `Default` to fall back on).
    pub fn new(memory: Arc<dyn LongTermMemory>) -> Self {
        Self {
            base: ComponentConfig::default(),
            memory,
            scope_id: LONG_TERM_MEMORY_DEFAULT_VALUE.to_string(),
            user_id: LONG_TERM_MEMORY_DEFAULT_VALUE.to_string(),
            session_id: LONG_TERM_MEMORY_DEFAULT_VALUE.to_string(),
            agent_config: AgentMemoryConfig::default(),
            gen_mem: true,
            gen_mem_with_history_msg_num: 2,
        }
    }
}

// ---- MemoryWriteInput / MemoryWriteOutput (43-50) ----

/// Python `MemoryWriteInput` (memory_write_comp.py:43): `messages`, an optional
/// `timestamp`, and `extra="allow"` (divergence 7).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MemoryWriteInput {
    /// `messages` — required upstream.
    pub messages: Vec<BaseMessage>,
    /// `timestamp`, default `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timestamp: Option<DateTime<Utc>>,
}

impl MemoryWriteInput {
    /// Python `MemoryWriteInput.model_validate(inputs)`; the `Err` text is
    /// `ExceptionUtils.format_validation_error`'s `"{loc}: {msg}"` shape.
    pub fn model_validate(value: &Value) -> Result<Self, String> {
        let Value::Object(map) = value else {
            return Err(
                ": Input should be a valid dictionary or instance of MemoryWriteInput".to_string(),
            );
        };
        let Some(raw_messages) = map.get("messages") else {
            return Err("messages: Field required".to_string());
        };
        let Some(array) = raw_messages.as_array() else {
            return Err("messages: Input should be a valid list".to_string());
        };
        let mut messages = Vec::with_capacity(array.len());
        for (index, raw) in array.iter().enumerate() {
            let message: BaseMessage = serde_json::from_value(raw.clone())
                .map_err(|error| format!("messages.{index}: {error}"))?;
            messages.push(message);
        }
        let timestamp = match map.get("timestamp") {
            None | Some(Value::Null) => None,
            Some(Value::String(text)) => Some(
                text.parse::<DateTime<Utc>>()
                    .map_err(|_| "timestamp: Input should be a valid datetime".to_string())?,
            ),
            Some(_) => return Err("timestamp: Input should be a valid datetime".to_string()),
        };
        Ok(Self {
            messages,
            timestamp,
        })
    }
}

/// Python `MemoryWriteOutput` (memory_write_comp.py:49) — mirrored, though
/// `invoke` returns the dict literal (divergence 4).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryWriteOutput {
    /// `success`, default `True`.
    #[serde(default = "default_success")]
    pub success: bool,
}

fn default_success() -> bool {
    true
}

impl Default for MemoryWriteOutput {
    /// The field default (`success=True`). Spelled out rather than derived:
    /// `#[derive(Default)]` would answer `false` and ignore `default_success`
    /// (the `AgentMemoryConfig` arrangement).
    fn default() -> Self {
        Self { success: true }
    }
}

impl MemoryWriteOutput {
    /// The dict `invoke` returns (memory_write_comp.py:113-115).
    pub fn model_dump(&self) -> Value {
        json!({ "success": self.success })
    }
}

// ---- MemoryWriteExecutable (memory_write_comp.py:53-143) ----

/// Python `MemoryWriteExecutable` (memory_write_comp.py:53).
///
/// Stateless: upstream's `self._memory` is `component_config.memory` copied out
/// (memory_write_comp.py:57) and `self._session` is logging-only (divergence
/// 2), so neither needs a field.
pub struct MemoryWriteExecutable {
    /// Python `self._config`.
    config: MemoryWriteCompConfig,
}

impl MemoryWriteExecutable {
    /// Python `__init__` (memory_write_comp.py:54-58).
    pub fn new(config: MemoryWriteCompConfig) -> Self {
        Self { config }
    }

    /// Python's `_config` attribute.
    pub fn config(&self) -> &MemoryWriteCompConfig {
        &self.config
    }

    /// Python `validate_inputs` (memory_write_comp.py:134-143).
    pub fn validate_inputs(inputs: &Value) -> Result<MemoryWriteInput, BaseError> {
        MemoryWriteInput::model_validate(inputs).map_err(|message| input_param_error(&message))
    }

    /// Python `invoke` (memory_write_comp.py:60-129) — batch in, batch out.
    async fn invoke_impl(&self, inputs: Value) -> Result<Value, BaseError> {
        let write_input = Self::validate_inputs(&inputs)?;
        let messages = write_input.messages;
        if messages.is_empty() {
            return Err(input_param_error("Messages list cannot be empty"));
        }

        self.config
            .memory
            .add_messages(AddMessagesRequest {
                messages: &messages,
                agent_config: &self.config.agent_config,
                user_id: &self.config.user_id,
                scope_id: &self.config.scope_id,
                session_id: &self.config.session_id,
                timestamp: write_input.timestamp,
                gen_mem: self.config.gen_mem,
                gen_mem_with_history_msg_num: self.config.gen_mem_with_history_msg_num,
            })
            .await
            .map_err(|error| {
                invoke_call_failed(&format!("Memory write call failed: {}", error.message()))
            })?;

        Ok(MemoryWriteOutput { success: true }.model_dump())
    }
}

#[async_trait]
impl ComponentExecutable for MemoryWriteExecutable {
    /// Python `invoke` (memory_write_comp.py:60-129).
    async fn invoke(
        &self,
        inputs: Value,
        _session: NodeSessionApi,
        _ctx: Option<&Value>,
    ) -> Result<Value, BaseError> {
        self.invoke_impl(inputs).await
    }

    /// Python's base `component_type` resolves to `""`; this port's convention
    /// is the component class name (the sibling components do the same).
    fn component_type(&self) -> &str {
        "MemoryWriteComponent"
    }

    /// Python `type(executable).__name__` (vertex.py:88).
    fn class_name(&self) -> &str {
        "MemoryWriteExecutable"
    }
}

// ---- MemoryWriteComponent (memory_write_comp.py:146-155) ----

/// Python `MemoryWriteComponent` (memory_write_comp.py:146).
pub struct MemoryWriteComponent {
    /// `self._config`.
    config: MemoryWriteCompConfig,
}

impl MemoryWriteComponent {
    /// Python `__init__` (memory_write_comp.py:147-149); the
    /// `component_config=None` default has no Rust analogue (divergence 5).
    pub fn new(config: MemoryWriteCompConfig) -> Self {
        Self { config }
    }

    /// Python's `_config` attribute.
    pub fn config(&self) -> &MemoryWriteCompConfig {
        &self.config
    }

    /// Python `to_executable` (memory_write_comp.py:154-155) — a fresh
    /// executable per call, as upstream.
    pub fn executable(&self) -> Arc<MemoryWriteExecutable> {
        Arc::new(MemoryWriteExecutable::new(self.config.clone()))
    }
}

impl ComponentComposable for MemoryWriteComponent {
    /// Python `to_executable` (memory_write_comp.py:154-155).
    fn to_executable(&self) -> Arc<dyn Executable> {
        self.executable()
    }

    // `add_component` is upstream's explicit override with a body identical to
    // the `ComponentComposable` default (memory_write_comp.py:151-152 vs
    // component.py:235-248), so the trait default stands in for it.
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use crate::graph::graph::PregelGraph;
    use crate::session::internal::NodeSession;
    use crate::workflow::components::condition::testing::mock_session;
    use crate::workflow::components::resource::testing::MockLongTermMemory;

    use super::*;

    /// `Session(NodeSession(WorkflowSession(), "test_component"))`
    /// (test_workflow_with_memory.py:77).
    fn fake_session() -> NodeSessionApi {
        let (session, _state) = mock_session();
        NodeSessionApi::new(
            NodeSession::new(session, "test_component", None, false),
            false,
        )
    }

    /// The Python tests' `UserMessage(content="Hello")` /
    /// `AssistantMessage(...)`, as the node currency reaches the component
    /// (divergence 8).
    fn message(role: &str, content: &str) -> Value {
        json!({"role": role, "content": content})
    }

    fn executable(memory: &Arc<MockLongTermMemory>) -> Arc<MemoryWriteExecutable> {
        MemoryWriteComponent::new(MemoryWriteCompConfig::new(memory.clone())).executable()
    }

    async fn invoke(executable: &MemoryWriteExecutable, inputs: Value) -> Result<Value, BaseError> {
        executable.invoke(inputs, fake_session(), None).await
    }

    // ---- TestMemoryWriteComponent (test_workflow_with_memory.py:80-201) ----

    /// `test_memory_write_success` (84-113).
    #[tokio::test]
    async fn memory_write_success() {
        let memory = Arc::new(MockLongTermMemory::default());
        let mut config = MemoryWriteCompConfig::new(memory.clone());
        config.scope_id = "test_scope".to_string();
        config.user_id = "test_user".to_string();
        config.session_id = "test_session".to_string();
        config.gen_mem = true;
        let executable = MemoryWriteComponent::new(config).executable();

        let output = invoke(
            &executable,
            json!({"messages": [message("user", "Hello"), message("assistant", "Hi there!")]}),
        )
        .await
        .expect("write succeeds");

        assert_eq!(output, json!({"success": true}));
        assert!(memory.add_messages_called());
    }

    /// `test_memory_write_with_timestamp` (116-137): the timestamp is passed
    /// through untouched.
    #[tokio::test]
    async fn memory_write_with_timestamp() {
        let memory = Arc::new(MockLongTermMemory::default());
        let executable = executable(&memory);

        let timestamp = Utc::now();
        let output = invoke(
            &executable,
            json!({
                "messages": [message("user", "Test message")],
                "timestamp": timestamp.to_rfc3339(),
            }),
        )
        .await
        .expect("write succeeds");

        assert_eq!(output, json!({"success": true}));
        assert_eq!(
            memory.add_messages_kwargs().expect("recorded").timestamp,
            Some(timestamp)
        );
    }

    /// `test_memory_write_empty_messages_error` (140-161).
    #[tokio::test]
    async fn memory_write_empty_messages_error() {
        let executable = executable(&Arc::new(MockLongTermMemory::default()));

        let error = invoke(&executable, json!({"messages": []}))
            .await
            .expect_err("empty messages");

        assert_eq!(
            error.code(),
            StatusCode::ComponentMemoryWriteInputParamError.code()
        );
        assert!(
            error.message().contains("Messages list cannot be empty"),
            "unexpected message: {}",
            error.message()
        );
    }

    /// `test_memory_write_missing_messages_error` (163-178).
    #[test]
    fn memory_write_missing_messages_error() {
        let error = MemoryWriteExecutable::validate_inputs(&json!({})).expect_err("missing field");
        assert_eq!(
            error.code(),
            StatusCode::ComponentMemoryWriteInputParamError.code()
        );
    }

    /// `test_memory_write_invoke_call_failed` (179-201).
    #[tokio::test]
    async fn memory_write_invoke_call_failed() {
        let memory = Arc::new(MockLongTermMemory::default());
        memory.fail_add_messages("DB connection failed");
        let executable = executable(&memory);

        let error = invoke(&executable, json!({"messages": [message("user", "Test")]}))
            .await
            .expect_err("engine failure");

        assert_eq!(
            error.code(),
            StatusCode::ComponentMemoryWriteInvokeCallFailed.code()
        );
        assert!(
            error.message().contains("Memory write call failed"),
            "unexpected message: {}",
            error.message()
        );
    }

    // ---- coverage the Python suite leaves to the reader ----

    /// The `MemoryWriteCompConfig` field defaults (memory_write_comp.py:35-40).
    #[test]
    fn config_defaults_match_the_pydantic_fields() {
        let config = MemoryWriteCompConfig::new(Arc::new(MockLongTermMemory::default()));
        assert_eq!(config.scope_id, LONG_TERM_MEMORY_DEFAULT_VALUE);
        assert_eq!(config.user_id, LONG_TERM_MEMORY_DEFAULT_VALUE);
        assert_eq!(config.session_id, LONG_TERM_MEMORY_DEFAULT_VALUE);
        assert_eq!(config.agent_config, AgentMemoryConfig::default());
        assert!(config.gen_mem);
        assert_eq!(config.gen_mem_with_history_msg_num, 2);
    }

    /// The whole command block reaches the engine (memory_write_comp.py:89-98),
    /// including the `agent_config` / `gen_mem` half the Python test never
    /// inspects.
    #[tokio::test]
    async fn the_engine_receives_the_whole_command() {
        let memory = Arc::new(MockLongTermMemory::default());
        let executable = executable(&memory);
        invoke(&executable, json!({"messages": [message("user", "hi")]}))
            .await
            .expect("write succeeds");
        let recorded = memory.add_messages_kwargs().expect("recorded");
        assert_eq!(recorded.messages.len(), 1);
        assert_eq!(recorded.messages[0].role, "user");
        assert_eq!(recorded.messages[0].content, json!("hi"));
        assert_eq!(recorded.user_id, LONG_TERM_MEMORY_DEFAULT_VALUE);
        assert_eq!(recorded.agent_config, AgentMemoryConfig::default());
        assert!(recorded.gen_mem);
        assert_eq!(recorded.gen_mem_with_history_msg_num, 2);
    }

    /// `MemoryWriteOutput` (memory_write_comp.py:49-50) and the dict `invoke`
    /// actually returns (113-115) — the `success` default is `True`.
    #[test]
    fn output_is_the_success_dict() {
        assert_eq!(
            MemoryWriteOutput::default().model_dump(),
            json!({"success": true})
        );
        assert_eq!(
            serde_json::from_value::<MemoryWriteOutput>(json!({})).expect("defaults"),
            MemoryWriteOutput { success: true }
        );
    }

    /// `to_executable` (memory_write_comp.py:154-155) hands out a fresh
    /// executable, and `add_component` registers the node.
    #[test]
    fn component_wiring() {
        let component = MemoryWriteComponent::new(MemoryWriteCompConfig::new(Arc::new(
            MockLongTermMemory::default(),
        )));
        let first = component.executable();
        let second = component.executable();
        assert!(!Arc::ptr_eq(&first, &second));

        let mut graph = PregelGraph::new();
        component
            .add_component(&mut graph, "memory_write", false)
            .expect("add component");
        assert!(graph.get_nodes().contains_key("memory_write"));

        let as_executable: Arc<dyn Executable> = component.to_executable();
        assert_eq!(as_executable.class_name(), "MemoryWriteExecutable");
        assert_eq!(as_executable.component_type(), "MemoryWriteComponent");
    }
}
