//! `resource/memory_retrieval_comp.py` — `MemoryRetrievalComponent`.
//!
//! A workflow node that queries the long-term memory engine twice — fragment
//! memories and history summaries — and answers both lists.
//!
//! # Python → Rust mapping (memory_retrieval_comp.py)
//!
//! | Python | here |
//! |---|---|
//! | `MemoryRetrievalCompConfig` (29-34) | [`MemoryRetrievalCompConfig`] |
//! | `MemoryRetrievalInput` (37-40) | [`MemoryRetrievalInput`] |
//! | `MemoryRetrievalOutput` (43-45) | [`MemoryRetrievalOutput`] |
//! | `MemoryRetrievalExecutable` (48) | [`MemoryRetrievalExecutable`] |
//! | `invoke` (55-128) | [`MemoryRetrievalExecutable::invoke_impl`] |
//! | `_set_session` (130-131) | **dropped** (see divergences) |
//! | `validate_inputs` (133-142) | [`MemoryRetrievalExecutable::validate_inputs`] |
//! | `_format_output` (144-149) | [`MemoryRetrievalOutput::model_dump`] |
//! | `MemoryRetrievalComponent` (152-161) | [`MemoryRetrievalComponent`] |
//! | `from …memory.long_term_memory import …` (23) | [`super::long_term_memory`] (injected) |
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
//! 3. **The two searches share one `try`.** Upstream wraps
//!    `search_user_mem` and `search_user_history_summary` in a single
//!    `try`/`except` (memory_retrieval_comp.py:84-111), so a summary failure
//!    answers the same `…_INVOKE_CALL_FAILED` — the port keeps both calls in one
//!    block, which the `?` operator spells directly.
//! 4. **The wrapped error's message is re-rendered.** Upstream's
//!    `f"Memory retrieval call failed: {e}"` interpolates `str(exception)`;
//!    [`BaseError`] has no `Display`, so the port interpolates
//!    [`BaseError::message`]. The `cause=e` chain has no reachable analogue.
//! 5. **`MemoryRetrievalComponent(component_config=None)` has no Rust
//!    analogue** — the config is required (upstream's `to_executable()` would
//!    fail on `None.memory`). Same divergence as `KnowledgeRetrievalComponent`.
//! 6. **The input model is a closed struct.** Python's `extra="allow"`
//!    (memory_retrieval_comp.py:40) accepts unknown keys and exposes them as
//!    attributes; [`MemoryRetrievalInput::model_validate`] ignores them.
//! 7. **`top_k` is `i64`.** Python's `int` is unbounded; the port's field is the
//!    same width as `RetrievalConfig.top_k` and is handed to the engine's `num`
//!    unchanged.

use std::sync::Arc;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::common::exception::{build_error_with_kv, BaseError, StatusCode};
use crate::graph::executable::Executable;
use crate::session::node_session_api::NodeSessionApi;
use crate::workflow::components::base::ComponentConfig;
use crate::workflow::components::component::{ComponentComposable, ComponentExecutable};

use super::long_term_memory::{
    LongTermMemory, MemResult, MemorySearchRequest, LONG_TERM_MEMORY_DEFAULT_VALUE,
};

/// `build_error(COMPONENT_MEMORY_RETRIEVAL_INPUT_PARAM_ERROR, error_msg=…)`.
fn input_param_error(message: &str) -> BaseError {
    build_error_with_kv(
        StatusCode::ComponentMemoryRetrievalInputParamError,
        "",
        &[("error_msg", json!(message))],
    )
}

/// `build_error(COMPONENT_MEMORY_RETRIEVAL_INVOKE_CALL_FAILED, error_msg=…)`.
fn invoke_call_failed(message: &str) -> BaseError {
    build_error_with_kv(
        StatusCode::ComponentMemoryRetrievalInvokeCallFailed,
        "",
        &[("error_msg", json!(message))],
    )
}

// ---- MemoryRetrievalCompConfig (memory_retrieval_comp.py:29-34) ----

/// Python `MemoryRetrievalCompConfig` (memory_retrieval_comp.py:29) — the
/// pydantic dataclass, with the injected engine of divergence 1.
///
/// Not `Serialize`/`Deserialize`/`Debug`: the [`LongTermMemory`] field is a
/// trait object (the same stance as
/// [`KnowledgeRetrievalCompConfig`](super::knowledge_retrieval_comp::KnowledgeRetrievalCompConfig)).
#[derive(Clone)]
pub struct MemoryRetrievalCompConfig {
    /// The inherited `ComponentConfig` half.
    pub base: ComponentConfig,
    /// `memory` — required upstream (no default).
    pub memory: Arc<dyn LongTermMemory>,
    /// `scope_id`, default `LongTermMemory.DEFAULT_VALUE`.
    pub scope_id: String,
    /// `user_id`, default `LongTermMemory.DEFAULT_VALUE`.
    pub user_id: String,
    /// `threshold`, default `0.3`.
    pub threshold: f64,
}

impl MemoryRetrievalCompConfig {
    /// The Python dataclass's defaults, with `memory` supplied.
    pub fn new(memory: Arc<dyn LongTermMemory>) -> Self {
        Self {
            base: ComponentConfig::default(),
            memory,
            scope_id: LONG_TERM_MEMORY_DEFAULT_VALUE.to_string(),
            user_id: LONG_TERM_MEMORY_DEFAULT_VALUE.to_string(),
            threshold: 0.3,
        }
    }
}

// ---- MemoryRetrievalInput / MemoryRetrievalOutput (37-45) ----

/// Python `MemoryRetrievalInput` (memory_retrieval_comp.py:37): `query`, an
/// optional `top_k`, and `extra="allow"` (divergence 6).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryRetrievalInput {
    /// `query` — required upstream.
    pub query: String,
    /// `top_k`, default `5`.
    #[serde(default = "default_top_k")]
    pub top_k: i64,
}

fn default_top_k() -> i64 {
    5
}

impl MemoryRetrievalInput {
    /// Python `MemoryRetrievalInput.model_validate(inputs)`; the `Err` text is
    /// `ExceptionUtils.format_validation_error`'s `"{loc}: {msg}"` shape.
    pub fn model_validate(value: &Value) -> Result<Self, String> {
        let Value::Object(map) = value else {
            return Err(
                ": Input should be a valid dictionary or instance of MemoryRetrievalInput"
                    .to_string(),
            );
        };
        let Some(raw_query) = map.get("query") else {
            return Err("query: Field required".to_string());
        };
        let Some(query) = raw_query.as_str() else {
            return Err("query: Input should be a valid string".to_string());
        };
        let top_k = match map.get("top_k") {
            None | Some(Value::Null) => default_top_k(),
            Some(value) => value
                .as_i64()
                .ok_or_else(|| "top_k: Input should be a valid integer".to_string())?,
        };
        Ok(Self {
            query: query.to_string(),
            top_k,
        })
    }
}

/// Python `MemoryRetrievalOutput` (memory_retrieval_comp.py:43).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MemoryRetrievalOutput {
    /// `fragment_memory_results`, default `[]`.
    #[serde(default)]
    pub fragment_memory_results: Vec<MemResult>,
    /// `summary_results`, default `[]`.
    #[serde(default)]
    pub summary_results: Vec<MemResult>,
}

impl MemoryRetrievalOutput {
    /// Python `output.model_dump()` (memory_retrieval_comp.py:149).
    pub fn model_dump(&self) -> Value {
        let mut map = Map::new();
        map.insert(
            "fragment_memory_results".to_string(),
            json!(self.fragment_memory_results),
        );
        map.insert("summary_results".to_string(), json!(self.summary_results));
        Value::Object(map)
    }
}

// ---- MemoryRetrievalExecutable (memory_retrieval_comp.py:48-149) ----

/// Python `MemoryRetrievalExecutable` (memory_retrieval_comp.py:48).
///
/// Stateless: upstream's `self._memory` is `component_config.memory` copied out
/// (memory_retrieval_comp.py:52) and `self._session` is logging-only
/// (divergence 2), so neither needs a field.
pub struct MemoryRetrievalExecutable {
    /// Python `self._config`.
    config: MemoryRetrievalCompConfig,
}

impl MemoryRetrievalExecutable {
    /// Python `__init__` (memory_retrieval_comp.py:49-53).
    pub fn new(config: MemoryRetrievalCompConfig) -> Self {
        Self { config }
    }

    /// Python's `_config` attribute.
    pub fn config(&self) -> &MemoryRetrievalCompConfig {
        &self.config
    }

    /// Python `validate_inputs` (memory_retrieval_comp.py:133-142).
    pub fn validate_inputs(inputs: &Value) -> Result<MemoryRetrievalInput, BaseError> {
        MemoryRetrievalInput::model_validate(inputs).map_err(|message| input_param_error(&message))
    }

    /// Python `_format_output` (memory_retrieval_comp.py:144-149).
    fn format_output(results: Vec<MemResult>, summary_results: Vec<MemResult>) -> Value {
        MemoryRetrievalOutput {
            fragment_memory_results: results,
            summary_results,
        }
        .model_dump()
    }

    /// Python `invoke` (memory_retrieval_comp.py:55-128) — batch in, batch out.
    async fn invoke_impl(&self, inputs: Value) -> Result<Value, BaseError> {
        let retrieval_input = Self::validate_inputs(&inputs)?;
        let query = retrieval_input.query;
        if query.trim().is_empty() {
            return Err(input_param_error("Query must be a non-empty string"));
        }

        // One `try` for both searches (divergence 3).
        let results = self
            .config
            .memory
            .search_user_mem(MemorySearchRequest {
                query: &query,
                num: retrieval_input.top_k,
                user_id: &self.config.user_id,
                scope_id: &self.config.scope_id,
                threshold: self.config.threshold,
            })
            .await
            .map_err(|error| self.retrieval_call_failed(&error))?;
        let summary_results = self
            .config
            .memory
            .search_user_history_summary(MemorySearchRequest {
                query: &query,
                num: retrieval_input.top_k,
                user_id: &self.config.user_id,
                scope_id: &self.config.scope_id,
                threshold: self.config.threshold,
            })
            .await
            .map_err(|error| self.retrieval_call_failed(&error))?;

        Ok(Self::format_output(results, summary_results))
    }

    /// `f"Memory retrieval call failed: {e}"` (memory_retrieval_comp.py:109).
    fn retrieval_call_failed(&self, error: &BaseError) -> BaseError {
        invoke_call_failed(&format!(
            "Memory retrieval call failed: {}",
            error.message()
        ))
    }
}

#[async_trait]
impl ComponentExecutable for MemoryRetrievalExecutable {
    /// Python `invoke` (memory_retrieval_comp.py:55-128).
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
        "MemoryRetrievalComponent"
    }

    /// Python `type(executable).__name__` (vertex.py:88).
    fn class_name(&self) -> &str {
        "MemoryRetrievalExecutable"
    }
}

// ---- MemoryRetrievalComponent (memory_retrieval_comp.py:152-161) ----

/// Python `MemoryRetrievalComponent` (memory_retrieval_comp.py:152).
pub struct MemoryRetrievalComponent {
    /// `self._config`.
    config: MemoryRetrievalCompConfig,
}

impl MemoryRetrievalComponent {
    /// Python `__init__` (memory_retrieval_comp.py:153-155); the
    /// `component_config=None` default has no Rust analogue (divergence 5).
    pub fn new(config: MemoryRetrievalCompConfig) -> Self {
        Self { config }
    }

    /// Python's `_config` attribute.
    pub fn config(&self) -> &MemoryRetrievalCompConfig {
        &self.config
    }

    /// Python `to_executable` (memory_retrieval_comp.py:160-161) — a fresh
    /// executable per call, as upstream.
    pub fn executable(&self) -> Arc<MemoryRetrievalExecutable> {
        Arc::new(MemoryRetrievalExecutable::new(self.config.clone()))
    }
}

impl ComponentComposable for MemoryRetrievalComponent {
    /// Python `to_executable` (memory_retrieval_comp.py:160-161).
    fn to_executable(&self) -> Arc<dyn Executable> {
        self.executable()
    }

    // `add_component` is upstream's explicit override with a body identical to
    // the `ComponentComposable` default (memory_retrieval_comp.py:157-158 vs
    // component.py:235-248), so the trait default stands in for it.
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use crate::graph::graph::PregelGraph;
    use crate::session::internal::NodeSession;
    use crate::workflow::components::condition::testing::mock_session;
    use crate::workflow::components::resource::long_term_memory::{MemInfo, MemoryType};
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

    /// `MemResult(mem_info=MemInfo(…), score=…)`
    /// (test_workflow_with_memory.py:75-82).
    fn mem_result(mem_id: &str, content: &str, type_: MemoryType, score: f64) -> MemResult {
        MemResult {
            mem_info: Some(MemInfo {
                mem_id: mem_id.to_string(),
                content: content.to_string(),
                type_,
                timestamp: None,
            }),
            score,
        }
    }

    fn executable(memory: &Arc<MockLongTermMemory>) -> Arc<MemoryRetrievalExecutable> {
        MemoryRetrievalComponent::new(MemoryRetrievalCompConfig::new(memory.clone())).executable()
    }

    async fn invoke(
        executable: &MemoryRetrievalExecutable,
        inputs: Value,
    ) -> Result<Value, BaseError> {
        executable.invoke(inputs, fake_session(), None).await
    }

    // ---- TestMemoryRetrievalComponent (test_workflow_with_memory.py:235-417) ----

    /// `test_memory_retrieval_success` (243-279).
    #[tokio::test]
    async fn memory_retrieval_success() {
        let memory = Arc::new(MockLongTermMemory::default());
        memory.set_search_user_mem_result(vec![mem_result(
            "mem_1",
            "Test memory",
            MemoryType::UserProfile,
            0.85,
        )]);
        memory.set_search_user_history_summary_result(vec![mem_result(
            "summary_1",
            "Test summary",
            MemoryType::Summary,
            0.8,
        )]);
        let mut config = MemoryRetrievalCompConfig::new(memory);
        config.scope_id = "test_scope".to_string();
        config.user_id = "test_user".to_string();
        let executable = MemoryRetrievalComponent::new(config).executable();

        let result = invoke(
            &executable,
            json!({"query": "What is my name?", "top_k": 5}),
        )
        .await
        .expect("retrieval succeeds");

        assert_eq!(
            result["fragment_memory_results"][0]["mem_info"]["mem_id"],
            json!("mem_1")
        );
        assert_eq!(result["fragment_memory_results"][0]["score"], json!(0.85));
        assert_eq!(
            result["fragment_memory_results"].as_array().unwrap().len(),
            1
        );
        assert_eq!(
            result["summary_results"][0]["mem_info"]["mem_id"],
            json!("summary_1")
        );
        assert_eq!(result["summary_results"][0]["score"], json!(0.8));
        assert_eq!(result["summary_results"].as_array().unwrap().len(), 1);
    }

    /// `test_memory_retrieval_multiple_results` (281-323): several hits, and the
    /// config's `top_k`/`threshold` reach both searches.
    #[tokio::test]
    async fn memory_retrieval_multiple_results() {
        let memory = Arc::new(MockLongTermMemory::default());
        memory.set_search_user_mem_result(vec![
            mem_result("mem_1", "Memory 1", MemoryType::UserProfile, 0.9),
            mem_result("mem_2", "Memory 2", MemoryType::UserProfile, 0.7),
        ]);
        memory.set_search_user_history_summary_result(vec![mem_result(
            "summary_1",
            "Summary 1",
            MemoryType::Summary,
            0.88,
        )]);
        let mut config = MemoryRetrievalCompConfig::new(memory.clone());
        config.threshold = 0.5;
        let executable = MemoryRetrievalComponent::new(config).executable();

        let result = invoke(&executable, json!({"query": "test query", "top_k": 10}))
            .await
            .expect("retrieval succeeds");

        assert_eq!(
            result["fragment_memory_results"].as_array().unwrap().len(),
            2
        );
        assert_eq!(result["summary_results"].as_array().unwrap().len(), 1);
        assert!(memory.search_user_mem_called());
        assert!(memory.search_user_history_summary_called());
        let search = memory.search_user_mem_kwargs().expect("recorded");
        assert_eq!(search.num, 10);
        assert_eq!(search.threshold, 0.5);
        assert_eq!(search.query, "test query");
    }

    /// `test_memory_retrieval_empty_results` (325-346).
    #[tokio::test]
    async fn memory_retrieval_empty_results() {
        let executable = executable(&Arc::new(MockLongTermMemory::default()));

        let result = invoke(&executable, json!({"query": "nonexistent query"}))
            .await
            .expect("retrieval succeeds");

        assert_eq!(result["fragment_memory_results"], json!([]));
        assert_eq!(result["summary_results"], json!([]));
    }

    /// `test_memory_retrieval_empty_query_error` (348-370).
    #[tokio::test]
    async fn memory_retrieval_empty_query_error() {
        let memory = Arc::new(MockLongTermMemory::default());
        let executable = executable(&memory);

        let error = invoke(&executable, json!({"query": "   "}))
            .await
            .expect_err("blank query");

        assert_eq!(
            error.code(),
            StatusCode::ComponentMemoryRetrievalInputParamError.code()
        );
        assert!(
            error.message().contains("Query must be a non-empty string"),
            "unexpected message: {}",
            error.message()
        );
        // Neither search ran.
        assert!(!memory.search_user_mem_called());
        assert!(!memory.search_user_history_summary_called());
    }

    /// `test_memory_retrieval_missing_query_error` (372-386).
    #[test]
    fn memory_retrieval_missing_query_error() {
        let error =
            MemoryRetrievalExecutable::validate_inputs(&json!({})).expect_err("missing query");
        assert_eq!(
            error.code(),
            StatusCode::ComponentMemoryRetrievalInputParamError.code()
        );
    }

    /// `test_memory_retrieval_invoke_call_failed` (388-417).
    #[tokio::test]
    async fn memory_retrieval_invoke_call_failed() {
        let memory = Arc::new(MockLongTermMemory::default());
        memory.fail_search_user_mem("Search failed");
        let executable = executable(&memory);

        let error = invoke(&executable, json!({"query": "test query"}))
            .await
            .expect_err("search failure");

        assert_eq!(
            error.code(),
            StatusCode::ComponentMemoryRetrievalInvokeCallFailed.code()
        );
        assert!(
            error.message().contains("Memory retrieval call failed"),
            "unexpected message: {}",
            error.message()
        );
        // The summary search never ran (divergence 3: one block, and the first
        // failure short-circuits).
        assert!(!memory.search_user_history_summary_called());
    }

    // ---- coverage the Python suite leaves to the reader ----

    /// The `MemoryRetrievalCompConfig` field defaults
    /// (memory_retrieval_comp.py:32-34).
    #[test]
    fn config_defaults_match_the_pydantic_fields() {
        let config = MemoryRetrievalCompConfig::new(Arc::new(MockLongTermMemory::default()));
        assert_eq!(config.scope_id, LONG_TERM_MEMORY_DEFAULT_VALUE);
        assert_eq!(config.user_id, LONG_TERM_MEMORY_DEFAULT_VALUE);
        assert_eq!(config.threshold, 0.3);
    }

    /// `MemoryRetrievalInput`'s `top_k` default (memory_retrieval_comp.py:39)
    /// reaches the engine's `num`.
    #[tokio::test]
    async fn the_input_top_k_default_reaches_the_engine() {
        let memory = Arc::new(MockLongTermMemory::default());
        let executable = executable(&memory);
        invoke(&executable, json!({"query": "q"}))
            .await
            .expect("retrieval succeeds");
        assert_eq!(memory.search_user_mem_kwargs().expect("recorded").num, 5);
    }

    /// `MemoryRetrievalInput` also accepts an explicit `top_k`, and rejects a
    /// non-integer one the way `format_validation_error` would spell it.
    #[test]
    fn input_validation() {
        let input = MemoryRetrievalInput::model_validate(&json!({"query": "q", "top_k": 10}))
            .expect("valid");
        assert_eq!(input.top_k, 10);
        let input = MemoryRetrievalInput::model_validate(&json!({"query": "q", "extra": 1}))
            .expect("valid");
        assert_eq!(input.top_k, 5);
        assert_eq!(
            MemoryRetrievalInput::model_validate(&json!({"top_k": 1})),
            Err("query: Field required".to_string())
        );
        assert_eq!(
            MemoryRetrievalInput::model_validate(&json!({"query": 7})),
            Err("query: Input should be a valid string".to_string())
        );
        assert_eq!(
            MemoryRetrievalInput::model_validate(&json!({"query": "q", "top_k": "many"})),
            Err("top_k: Input should be a valid integer".to_string())
        );
    }

    /// `MemoryRetrievalOutput`'s empty shape (memory_retrieval_comp.py:43-45).
    #[test]
    fn output_defaults() {
        assert_eq!(
            MemoryRetrievalOutput::default().model_dump(),
            json!({"fragment_memory_results": [], "summary_results": []})
        );
    }

    /// `to_executable` (memory_retrieval_comp.py:160-161) hands out a fresh
    /// executable, and `add_component` registers the node.
    #[test]
    fn component_wiring() {
        let component = MemoryRetrievalComponent::new(MemoryRetrievalCompConfig::new(Arc::new(
            MockLongTermMemory::default(),
        )));
        let first = component.executable();
        let second = component.executable();
        assert!(!Arc::ptr_eq(&first, &second));

        let mut graph = PregelGraph::new();
        component
            .add_component(&mut graph, "memory_retrieval", false)
            .expect("add component");
        assert!(graph.get_nodes().contains_key("memory_retrieval"));

        let as_executable: Arc<dyn Executable> = component.to_executable();
        assert_eq!(as_executable.class_name(), "MemoryRetrievalExecutable");
        assert_eq!(as_executable.component_type(), "MemoryRetrievalComponent");
    }
}
