//! `tool/tool_comp.py` — `ToolComponent`.
//!
//! A workflow node that runs a [`Tool`] over its inputs and answers the
//! tool's RESTful-shaped result (`{error_code, error_message, data}`).
//!
//! # Python → Rust mapping (tool_comp.py)
//!
//! | Python | here |
//! |---|---|
//! | `DEFAULT_EXCEPTION_ERROR_CODE = -1` (19) | **not mirrored** — no reader |
//! | `ToolComponentConfig` (22-24) | [`ToolComponentConfig`] |
//! | `ToolComponentInput` (27-28) | [`ToolComponentInput`] |
//! | `ERR_CODE`/`ERR_MESSAGE`/`RESTFUL_DATA` (32-34) | the serde aliases on [`ToolComponentOutput`] |
//! | `ToolComponentOutput` (37-40) | [`ToolComponentOutput`] |
//! | `ToolExecutable` (43-109) | [`ToolExecutable`] |
//! | `_validate_inputs` (50-59) | [`ToolExecutable::validate_inputs`] |
//! | `invoke` (61-81) | [`ToolExecutable::invoke_impl`] |
//! | `set_tool` (83-85) | [`ToolExecutable::with_tool`] |
//! | `_create_output` (87-88) | [`ToolComponentOutput::from_response`] |
//! | `_post_process_tool_result` (90-109) | [`ToolExecutable::post_process_tool_result`] |
//! | `ToolComponent` (112-132) | [`ToolComponent`] |
//! | `to_executable` (122-128) | [`ToolComponent::executable`] + the [`ComponentComposable`] impl |
//! | `bind_tool` (130-132) | [`ToolComponent::bind_tool`] |
//! | `Runner.resource_mgr.get_tool(tool_id=…)` (119-120) | **not taken** (divergence 1) |
//!
//! # Divergences (documented)
//!
//! 1. **The tool arrives by injection, not from the resource manager.** The
//!    component holds an `Arc<dyn Tool>` supplied through
//!    [`ToolComponent::bind_tool`]; upstream's `Runner.resource_mgr.get_tool(
//!    tool_id=tool_id)` lookup is not taken. This is the recorded 2026-10-03
//!    plan for C36 (`jiuwen-core-graph-workflow-rust化-交接文档.md` §「下一个
//!    commit」, which names `bind_tool` as the provided path) and it is the same
//!    「显式注入」 arrangement the structure rules §3 describe for `tool_comp`.
//!    `tool_id` is still mirrored — it is a field of the upstream dataclass and
//!    the TSV covers the module — but nothing resolves it.
//! 2. **The `COMPONENT_TOOL_INIT_FAILED` guard moves to `add_component`.**
//!    Upstream raises it from `to_executable` (tool_comp.py:122-128), which
//!    [`ComponentComposable::to_executable`] cannot do — the Rust method is
//!    infallible (`Arc<dyn Executable>`) because the graph-facing conversion has
//!    no error channel. The overriding [`ToolComponent::add_component`] runs the
//!    same guard instead, which is the identical observable point: upstream's
//!    `add_component` is the base default whose only step is
//!    `self.to_executable()`, and the engine reaches the node through
//!    `component.add_component(...)` (`workflow/engine.rs:1080`). The
//!    `ComponentComposable::to_executable` impl therefore adds no guard of its
//!    own; a caller that reaches it directly gets an executable whose `invoke`
//!    raises upstream's `ToolExecutable`-level
//!    `COMPONENT_TOOL_EXECUTION_ERROR` ("tool is not initialized").
//! 3. **The non-`BaseError` arm of `except Exception` is unreachable.**
//!    Upstream's `invoke` catches `Exception` and, for anything that is not a
//!    `BaseError`, renders `TOOL_EXECUTION_ERROR` from the tool card + `str(e)`
//!    (tool_comp.py:72-79). The port's [`Tool::invoke`] returns
//!    `Result<Value, BaseError>`, so a failure is always a `BaseError` and only
//!    that arm is ported. `DEFAULT_EXCEPTION_ERROR_CODE` (-1), which nothing in
//!    the file reads, goes with it.
//! 4. **`skip_inputs_validate` / `skip_none_value` have no channel.** Upstream
//!    calls `self._tool.invoke(tool_inputs, skip_inputs_validate=False,
//!    skip_none_value=True)` (tool_comp.py:70). The port's [`Tool::invoke`]
//!    takes only the inputs — the flags are per-call arguments of Python's
//!    `Tool.invoke` with no Rust counterpart. The ported `RestfulApi::invoke`
//!    applies `format_with_schema` (which is `skip_validate=false`, matching the
//!    first flag) but does not drop null-valued keys (`skip_none_value=true`
//!    upstream), so an input key whose value is JSON `null` reaches the request
//!    here where upstream drops it. Observable only for tools that map their
//!    inputs positionally.
//! 5. **`_post_process_tool_result`'s `isinstance` is a trait probe.**
//!    `isinstance(self._tool, RestfulApi)` (tool_comp.py:92) becomes
//!    [`Tool::is_restful_api`], a `bool` probe rather than a type accessor:
//!    `RestfulApi` lives in the crate-private `tools::service_api` subtree and
//!    cannot be lent out of a public trait method. The probe answers exactly the
//!    question the branch asks.
//! 6. **`ToolComponentInput` is a pass-through struct.** Upstream's model
//!    declares no fields and sets `extra='allow'`, so `model_validate` →
//!    `model_dump` is the identity on the input mapping. The port keeps the
//!    round-trip (`fields` in, object out) so the validation *failure* — a
//!    non-mapping input — still reports through
//!    `COMPONENT_TOOL_INPUT_PARAM_ERROR`, which is the only thing the model does
//!    here.
//! 7. **`model_dump()` emits field names, not aliases.** Python's
//!    `ToolComponentOutput(**response).model_dump()` (tool_comp.py:88) reads the
//!    response through the `errCode` / `errMessage` / `data` aliases but dumps
//!    by *field* name, so the node's output keys are `error_code` /
//!    `error_message` / `data`. The port spells that as serde `alias`es (read
//!    side) on fields named after the Python fields (write side) —
//!    `test_tool_comp.py:114` asserts `res.get('error_code')`, i.e. the field
//!    name.

use std::sync::Arc;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::common::exception::{build_error_with_kv, BaseError, StatusCode};
use crate::graph::executable::Executable;
use crate::session::node_session_api::NodeSessionApi;
use crate::tools::Tool;
use crate::workflow::components::base::ComponentConfig;
use crate::workflow::components::component::{ComponentComposable, ComponentExecutable};

/// Python `ERR_CODE` (tool_comp.py:32).
const ERR_CODE: &str = "errCode";
/// Python `ERR_MESSAGE` (tool_comp.py:33).
const ERR_MESSAGE: &str = "errMessage";
/// Python `RESTFUL_DATA` (tool_comp.py:34).
const RESTFUL_DATA: &str = "data";

/// `build_error(COMPONENT_TOOL_INPUT_PARAM_ERROR, error_msg=…)`.
fn input_param_error(message: &str) -> BaseError {
    build_error_with_kv(
        StatusCode::ComponentToolInputParamError,
        "",
        &[("error_msg", json!(message))],
    )
}

/// `build_error(COMPONENT_TOOL_EXECUTION_ERROR, error_msg=…)`.
fn execution_error(message: &str) -> BaseError {
    build_error_with_kv(
        StatusCode::ComponentToolExecutionError,
        "",
        &[("error_msg", json!(message))],
    )
}

/// `build_error(COMPONENT_TOOL_INIT_FAILED, error_msg=…)`.
fn init_failed(message: &str) -> BaseError {
    build_error_with_kv(
        StatusCode::ComponentToolInitFailed,
        "",
        &[("error_msg", json!(message))],
    )
}

// ---- ToolComponentConfig (tool_comp.py:22-24) ----

/// Python `ToolComponentConfig` (tool_comp.py:22) — the dataclass extending
/// `ComponentConfig`; the inheritance becomes the `base` field (see
/// `components/base.rs`).
///
/// `tool_id` is mirrored but not resolved (divergence 1).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ToolComponentConfig {
    /// The inherited `ComponentConfig` half (`metadata`).
    #[serde(flatten)]
    pub base: ComponentConfig,
    /// `tool_id`, default `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_id: Option<String>,
}

// ---- ToolComponentInput (tool_comp.py:27-28) ----

/// Python `ToolComponentInput` (tool_comp.py:27) — a model with **no declared
/// fields** and `extra='allow'` (divergence 6).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ToolComponentInput {
    /// The `extra='allow'` bag: every key the caller supplied, unchanged.
    #[serde(flatten)]
    pub fields: Map<String, Value>,
}

impl ToolComponentInput {
    /// Python `ToolComponentInput(**inputs)`; the `Err` text is
    /// `ExceptionUtils.format_validation_error`'s `"{loc}: {msg}"` shape.
    ///
    /// With no declared fields and `extra='allow'`, the only way pydantic
    /// rejects the call is a non-mapping argument.
    pub fn model_validate(value: &Value) -> Result<Self, String> {
        match value {
            Value::Object(fields) => Ok(Self {
                fields: fields.clone(),
            }),
            _ => Err(
                ": Input should be a valid dictionary or instance of ToolComponentInput"
                    .to_string(),
            ),
        }
    }

    /// Python `model_dump()` (tool_comp.py:53) — the identity on the input bag.
    pub fn model_dump(&self) -> Value {
        Value::Object(self.fields.clone())
    }
}

// ---- ToolComponentOutput (tool_comp.py:37-40) ----

/// Python `ToolComponentOutput` (tool_comp.py:37).
///
/// The response is read through the `errCode` / `errMessage` / `data` aliases
/// and written by field name (divergence 7).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolComponentOutput {
    /// `error_code`, default `0` (alias `errCode`).
    #[serde(alias = "errCode", default)]
    pub error_code: i64,
    /// `error_message`, default `""` (alias `errMessage`).
    #[serde(alias = "errMessage", default)]
    pub error_message: String,
    /// `data`, default `""`.
    #[serde(default = "default_data")]
    pub data: Value,
}

fn default_data() -> Value {
    Value::String(String::new())
}

impl Default for ToolComponentOutput {
    /// `ToolComponentOutput()`'s field defaults: `0` / `""` / `""`. Spelled out
    /// because `#[derive(Default)]` would answer `Value::Null` for `data`.
    fn default() -> Self {
        Self {
            error_code: 0,
            error_message: String::new(),
            data: default_data(),
        }
    }
}

impl ToolComponentOutput {
    /// Python `_create_output` (tool_comp.py:87-88):
    /// `ToolComponentOutput(**response).model_dump()`.
    ///
    /// `response` is one of the shapes
    /// [`ToolExecutable::post_process_tool_result`] builds — the `errCode`
    /// aliases, with `data` present only on the tool-result paths — or the
    /// two-key error mapping `invoke` builds. Reading it through
    /// [`serde_json::from_value`] is the port's `**response` splat; a
    /// non-object or an unreadable field cannot arise from those two builders,
    /// so the fallback keeps the field defaults rather than inventing an error
    /// upstream has no code for.
    pub fn from_response(response: &Value) -> Self {
        serde_json::from_value(response.clone()).unwrap_or_default()
    }

    /// Python `model_dump()` (tool_comp.py:88) — field names, not aliases.
    pub fn model_dump(&self) -> Value {
        let mut map = Map::new();
        map.insert("error_code".to_string(), json!(self.error_code));
        map.insert("error_message".to_string(), json!(self.error_message));
        map.insert("data".to_string(), self.data.clone());
        Value::Object(map)
    }
}

// ---- ToolExecutable (tool_comp.py:43-109) ----

/// Python `ToolExecutable` (tool_comp.py:43).
pub struct ToolExecutable {
    /// Python `self._config`.
    config: ToolComponentConfig,
    /// Python `self._tool` — the injected tool (`None` until bound).
    tool: Option<Arc<dyn Tool>>,
}

impl ToolExecutable {
    /// Python `__init__` (tool_comp.py:45-48): `self._tool` starts `None`.
    pub fn new(config: ToolComponentConfig) -> Self {
        Self { config, tool: None }
    }

    /// Python `set_tool` (tool_comp.py:83-85) — builder form, as upstream
    /// returns `self`.
    pub fn with_tool(mut self, tool: Arc<dyn Tool>) -> Self {
        self.tool = Some(tool);
        self
    }

    /// Python `set_tool` (tool_comp.py:83-85), in place; the same shape as
    /// [`ToolComponent::bind_tool`].
    pub fn set_tool(&mut self, tool: Arc<dyn Tool>) {
        self.tool = Some(tool);
    }

    /// Python's `self._tool`.
    pub fn tool(&self) -> Option<&Arc<dyn Tool>> {
        self.tool.as_ref()
    }

    /// Python's `_config` attribute.
    pub fn config(&self) -> &ToolComponentConfig {
        &self.config
    }

    /// Python `_validate_inputs` (tool_comp.py:50-59).
    pub fn validate_inputs(inputs: &Value) -> Result<ToolComponentInput, BaseError> {
        ToolComponentInput::model_validate(inputs).map_err(|message| input_param_error(&message))
    }

    /// Python `_post_process_tool_result` (tool_comp.py:90-109).
    ///
    /// The `isinstance(self._tool, RestfulApi)` branch is
    /// [`Tool::is_restful_api`] (divergence 5); when no tool is bound the
    /// `isinstance` is `False` upstream too (Python's `None` is not a
    /// `RestfulApi`), so the generic branch stands.
    pub fn post_process_tool_result(&self, tool_result: &Value) -> Value {
        let mut result = Map::new();
        if self.tool.as_ref().is_some_and(|tool| tool.is_restful_api()) {
            result.insert(
                RESTFUL_DATA.to_string(),
                tool_result
                    .get(RESTFUL_DATA)
                    .cloned()
                    .unwrap_or_else(default_data),
            );
            // `int(code)` guarded by `except (ValueError, TypeError)`.
            let code = match tool_result.get("code") {
                Some(Value::Number(number)) => number.as_i64().unwrap_or(-1),
                Some(Value::String(text)) => text.trim().parse::<i64>().unwrap_or(-1),
                _ => -1,
            };
            result.insert(
                ERR_CODE.to_string(),
                json!(if (200..300).contains(&code) {
                    StatusCode::Success.code()
                } else {
                    StatusCode::ToolExecutionError.code()
                }),
            );
            result.insert(
                ERR_MESSAGE.to_string(),
                Value::String(
                    tool_result
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                ),
            );
            return Value::Object(result);
        }

        // The generic branch: a `{code, data, message}` dict passes through
        // verbatim; anything else becomes the `data` payload.
        let is_full_restful = tool_result.as_object().is_some_and(|object| {
            ["code", RESTFUL_DATA, "message"]
                .iter()
                .all(|key| object.contains_key(*key))
        });
        if is_full_restful {
            result.insert(
                RESTFUL_DATA.to_string(),
                tool_result
                    .get(RESTFUL_DATA)
                    .cloned()
                    .unwrap_or_else(default_data),
            );
            result.insert(
                ERR_CODE.to_string(),
                tool_result
                    .get("code")
                    .cloned()
                    .unwrap_or_else(|| json!(StatusCode::ToolExecutionError.code())),
            );
            result.insert(
                ERR_MESSAGE.to_string(),
                Value::String(
                    tool_result
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                ),
            );
            return Value::Object(result);
        }
        result.insert(RESTFUL_DATA.to_string(), tool_result.clone());
        Value::Object(result)
    }

    /// Python `invoke` (tool_comp.py:61-81) — batch in, batch out.
    async fn invoke_impl(&self, inputs: Value) -> Result<Value, BaseError> {
        let Some(tool) = self.tool.as_ref() else {
            return Err(execution_error("tool is not initialized"));
        };
        let validated = Self::validate_inputs(&inputs)?.model_dump();

        // Python's `except Exception` (tool_comp.py:72-80) is the `Err` arm: the
        // non-`BaseError` half is unreachable here (divergence 3).
        let response = match tool.invoke(validated).await {
            Ok(tool_result) => self.post_process_tool_result(&tool_result),
            Err(error) => {
                let mut map = Map::new();
                map.insert(
                    ERR_MESSAGE.to_string(),
                    Value::String(error.message().to_string()),
                );
                map.insert(ERR_CODE.to_string(), json!(error.code()));
                Value::Object(map)
            }
        };

        Ok(ToolComponentOutput::from_response(&response).model_dump())
    }
}

#[async_trait]
impl ComponentExecutable for ToolExecutable {
    /// Python `invoke` (tool_comp.py:61-81).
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
        "ToolComponent"
    }

    /// Python `type(executable).__name__` (vertex.py:88).
    fn class_name(&self) -> &str {
        "ToolExecutable"
    }
}

// ---- ToolComponent (tool_comp.py:112-132) ----

/// Python `ToolComponent` (tool_comp.py:112).
pub struct ToolComponent {
    /// Python `self._config`.
    config: ToolComponentConfig,
    /// Python `self._tool` — injected through [`Self::bind_tool`]
    /// (divergence 1).
    tool: Option<Arc<dyn Tool>>,
}

impl ToolComponent {
    /// Python `__init__` (tool_comp.py:114-120), minus the resource-manager
    /// lookup (divergence 1): the tool is bound with [`Self::bind_tool`].
    pub fn new(config: ToolComponentConfig) -> Self {
        Self { config, tool: None }
    }

    /// Python's `_config` attribute.
    pub fn config(&self) -> &ToolComponentConfig {
        &self.config
    }

    /// Python's `_tool` attribute.
    pub fn tool(&self) -> Option<&Arc<dyn Tool>> {
        self.tool.as_ref()
    }

    /// Python `bind_tool` (tool_comp.py:130-132) — builder form, as upstream
    /// returns `self`.
    pub fn bind_tool(mut self, tool: Arc<dyn Tool>) -> Self {
        self.tool = Some(tool);
        self
    }

    /// Python `bind_tool` (tool_comp.py:130-132), in place.
    pub fn set_tool(&mut self, tool: Arc<dyn Tool>) {
        self.tool = Some(tool);
    }

    /// Python `to_executable` (tool_comp.py:122-128) — the fallible body,
    /// including its `COMPONENT_TOOL_INIT_FAILED` guard.
    ///
    /// The [`ComponentComposable`] method of the same name is infallible and so
    /// cannot carry the guard; this inherent seam has the guard, and
    /// [`Self::add_component`] calls *this* (divergence 2).
    pub fn executable(&self) -> Result<Arc<ToolExecutable>, BaseError> {
        let Some(tool) = self.tool.clone() else {
            return Err(init_failed("tool component not bind a valid tool"));
        };
        Ok(Arc::new(
            ToolExecutable::new(self.config.clone()).with_tool(tool),
        ))
    }

    /// Python `to_executable` (tool_comp.py:122-128) and its caller, the base
    /// `add_component` (`component.py:235-248`), fused: the guard runs here so
    /// it fires at the same point upstream — graph construction — since
    /// [`ComponentComposable::to_executable`] has no error channel
    /// (divergence 2).
    pub fn add_component(
        &self,
        graph: &mut dyn crate::graph::base::Graph,
        node_id: &str,
        wait_for_all: bool,
    ) -> Result<(), BaseError> {
        let executable: Arc<dyn Executable> = self.executable()?;
        graph
            .add_node(node_id, executable, wait_for_all)
            .map(|_| ())
    }
}

impl ComponentComposable for ToolComponent {
    /// Python `to_executable` (tool_comp.py:122-128), guard-free: the trait
    /// method cannot fail, and the guard lives in [`ToolComponent::executable`]
    /// / [`ToolComponent::add_component`] (divergence 2).
    fn to_executable(&self) -> Arc<dyn Executable> {
        match self.tool.clone() {
            Some(tool) => Arc::new(ToolExecutable::new(self.config.clone()).with_tool(tool)),
            None => Arc::new(ToolExecutable::new(self.config.clone())),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use crate::graph::graph::PregelGraph;
    use crate::graph::EdgeSource;
    use crate::session::internal::NodeSession;
    use crate::tools::tool_card::ToolCard;
    use crate::workflow::base::WorkflowCard;
    use crate::workflow::components::condition::testing::mock_session;
    use crate::workflow::components::flow::{End, Start};
    use crate::workflow::engine::AddWorkflowCompArgs;
    use crate::workflow::Workflow;

    use super::*;

    /// A [`Tool`] double standing in for the two `isinstance` outcomes and for
    /// a scripted success / failure. Python's `test_tool_comp.py` uses a real
    /// `RestfulApi` (its HTTP call patched out) and a `@tool`-decorated local
    /// function; both arrive here as one double because the component only sees
    /// `Tool`.
    #[derive(Default)]
    struct FakeTool {
        restful: bool,
        result: Mutex<Option<Result<Value, BaseError>>>,
        seen: Mutex<Option<Value>>,
    }

    impl FakeTool {
        fn restful() -> Arc<Self> {
            Arc::new(Self {
                restful: true,
                ..Self::default()
            })
        }

        fn plain() -> Arc<Self> {
            Arc::new(Self::default())
        }

        fn answering(self: &Arc<Self>, result: Result<Value, BaseError>) {
            *self.result.lock().expect("lock") = Some(result);
        }

        fn seen(&self) -> Option<Value> {
            self.seen.lock().expect("lock").clone()
        }
    }

    #[async_trait]
    impl Tool for FakeTool {
        fn card(&self) -> &ToolCard {
            // The timeout wrapper reads the card for the tool name/timeout.
            static CARD: std::sync::OnceLock<ToolCard> = std::sync::OnceLock::new();
            CARD.get_or_init(|| ToolCard::new("fake-tool", "fake", "fake tool"))
        }

        async fn invoke_inner(&self, inputs: Value) -> Result<Value, BaseError> {
            *self.seen.lock().expect("lock") = Some(inputs);
            match self.result.lock().expect("lock").take() {
                Some(result) => result,
                None => Ok(json!({})),
            }
        }

        fn is_restful_api(&self) -> bool {
            self.restful
        }
    }

    /// `Session(NodeSession(WorkflowSession(), "test"))`
    /// (test_tool_comp.py:24).
    fn fake_session() -> NodeSessionApi {
        let (session, _state) = mock_session();
        NodeSessionApi::new(NodeSession::new(session, "test", None, false), false)
    }

    /// `mock_tool_input` (test_tool_comp.py:34-37).
    fn mock_tool_input() -> Value {
        json!({"location": "Beijing", "date": 15})
    }

    fn executable(tool: Arc<dyn Tool>) -> ToolExecutable {
        ToolExecutable::new(ToolComponentConfig::default()).with_tool(tool)
    }

    async fn invoke(executable: &ToolExecutable, inputs: Value) -> Result<Value, BaseError> {
        executable.invoke(inputs, fake_session(), None).await
    }

    // ---- test_tool_comp.py::test_tool_comp_invoke (89-114) ----

    /// `test_tool_comp_invoke` (test_tool_comp.py:89-114): a `RestfulApi`
    /// answering `{code: 200, data: {}, message: 'success', …}` yields
    /// `error_code == 0`.
    #[tokio::test]
    async fn tool_comp_invoke() {
        let tool = FakeTool::restful();
        tool.answering(Ok(json!({
            "code": 200,
            "data": {},
            "url": "http://127.0.0.1:8000",
            "headers": {},
            "reason": "OK",
            "message": "success"
        })));
        let executable = executable(tool.clone());

        let output = invoke(&executable, mock_tool_input())
            .await
            .expect("invoke succeeds");

        assert_eq!(output["error_code"], json!(0));
        assert_eq!(output["error_message"], json!("success"));
        assert_eq!(output["data"], json!({}));
        // The validated inputs reach the tool unchanged (`extra='allow'`).
        assert_eq!(tool.seen(), Some(mock_tool_input()));
    }

    // ---- TestToolComponent (test_tool_comp.py:139-287) ----

    /// `test_invoke_workflow_with_start_tool_end` (142-169): a local function
    /// (`@tool`) answering `dict(res=..., info=...)` — the **non**-`RestfulApi`
    /// branch, where the whole result becomes `data`.
    #[tokio::test]
    async fn invoke_workflow_with_start_tool_end() {
        let tool = FakeTool::plain();
        tool.answering(Ok(json!({"res": "你好", "info": 789})));
        let executable = executable(tool);

        let output = invoke(&executable, json!({"a": "你好", "b": 789}))
            .await
            .expect("invoke succeeds");

        assert_eq!(output["error_code"], json!(0));
        assert_eq!(output["error_message"], json!(""));
        assert_eq!(output["data"], json!({"res": "你好", "info": 789}));
    }

    /// `test_invoke_workflow_with_start_tool_end_with_compatible_interface`
    /// (171-195) and `…_with_restful_api` (197-287): the two entry points —
    /// `bind_tool` (the port's only one, divergence 1) and the `RestfulApi`
    /// dialect — plus the workflow-level wiring both share.
    #[tokio::test]
    async fn start_tool_end_workflow() {
        let tool = FakeTool::restful();
        tool.answering(Ok(json!({
            "code": 200,
            "data": {"city": "Hangzhou", "country": "CN", "weather": "rainy"},
            "message": "success"
        })));
        let component = ToolComponent::new(ToolComponentConfig::default()).bind_tool(tool);

        let (session, _state) = mock_session();
        let mut flow = Workflow::new(WorkflowCard::default());
        flow.set_start_comp(
            "s",
            &Start::default(),
            Some(json!({"query": "${query}", "name": "${name}"})),
            None,
            None,
        )
        .expect("start");
        // `${tool.data}` is the component's output key (divergence 7).
        let end = End::new(Some(json!({"responseTemplate": "{{output}}"}))).expect("end");
        flow.set_end_comp(
            "e",
            &end,
            Some(json!({"output": "${tool.data}"})),
            None,
            None,
            None,
            None,
            None,
        )
        .expect("end comp");
        flow.add_workflow_comp(
            "tool",
            &component,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"a": "${s.query}", "b": "${s.name}"})),
                ..Default::default()
            },
        )
        .expect("add comp");
        flow.add_connection(EdgeSource::Single("s".into()), "tool")
            .expect("s -> tool");
        flow.add_connection(EdgeSource::Single("tool".into()), "e")
            .expect("tool -> e");

        let output = flow
            .invoke(json!({"query": "hangzhou", "name": "x"}), session, None)
            .await
            .expect("workflow runs");

        let response = output.result["response"].as_str().unwrap_or_default();
        assert!(
            response.contains("Hangzhou"),
            "unexpected response: {response}"
        );
        assert!(
            response.contains("rainy"),
            "unexpected response: {response}"
        );
        assert_eq!(
            output.state,
            crate::workflow::base::WorkflowExecutionState::Completed
        );
    }

    // ---- coverage the Python suite leaves to the reader ----

    /// `ToolExecutable.invoke`'s own guard (tool_comp.py:62-66).
    #[tokio::test]
    async fn unbound_executable_raises_execution_error() {
        let executable = ToolExecutable::new(ToolComponentConfig::default());

        let error = invoke(&executable, json!({"a": 1}))
            .await
            .expect_err("unbound");

        assert_eq!(error.code(), StatusCode::ComponentToolExecutionError.code());
        assert!(
            error.message().contains("tool is not initialized"),
            "unexpected message: {}",
            error.message()
        );
    }

    /// `ToolComponent.to_executable`'s guard (tool_comp.py:123-127), fired at
    /// `add_component` (divergence 2).
    #[test]
    fn unbound_component_raises_init_failed_at_add_component() {
        let component = ToolComponent::new(ToolComponentConfig::default());
        let mut graph = PregelGraph::new();

        let error = component
            .add_component(&mut graph, "tool", false)
            .expect_err("unbound");

        assert_eq!(error.code(), StatusCode::ComponentToolInitFailed.code());
        assert!(
            error
                .message()
                .contains("tool component not bind a valid tool"),
            "unexpected message: {}",
            error.message()
        );
        assert!(graph.get_nodes().is_empty());
    }

    /// The bound path registers the node, and `bind_tool`/`set_tool` agree.
    #[test]
    fn component_wiring() {
        let tool = FakeTool::plain();
        let component = ToolComponent::new(ToolComponentConfig::default()).bind_tool(tool.clone());
        assert!(component.tool().is_some());

        let mut graph = PregelGraph::new();
        component
            .add_component(&mut graph, "tool", false)
            .expect("add component");
        assert!(graph.get_nodes().contains_key("tool"));

        let mut in_place = ToolComponent::new(ToolComponentConfig::default());
        in_place.set_tool(tool);
        assert!(in_place.tool().is_some());

        // The `ComponentComposable` half is guard-free but still carries the
        // bound tool through.
        let as_executable: Arc<dyn Executable> = component.to_executable();
        assert_eq!(as_executable.class_name(), "ToolExecutable");
        assert_eq!(as_executable.component_type(), "ToolComponent");
    }

    /// `_post_process_tool_result`'s two branches (tool_comp.py:90-109).
    #[test]
    fn post_process_covers_both_branches() {
        let restful = executable(FakeTool::restful());
        // The `RestfulApi` branch: `code` is coerced and remapped.
        let processed = restful.post_process_tool_result(&json!({
            "code": "404", "data": {"x": 1}, "message": "not found"
        }));
        assert_eq!(
            processed[ERR_CODE],
            json!(StatusCode::ToolExecutionError.code())
        );
        assert_eq!(processed[RESTFUL_DATA], json!({"x": 1}));
        assert_eq!(processed[ERR_MESSAGE], json!("not found"));
        // 2xx → SUCCESS; an unparseable code → -1 → not in 2xx.
        let processed = restful.post_process_tool_result(&json!({"code": 204}));
        assert_eq!(processed[ERR_CODE], json!(StatusCode::Success.code()));
        assert_eq!(processed[RESTFUL_DATA], json!(""));
        assert_eq!(processed[ERR_MESSAGE], json!(""));
        let processed = restful.post_process_tool_result(&json!({"code": "abc"}));
        assert_eq!(
            processed[ERR_CODE],
            json!(StatusCode::ToolExecutionError.code())
        );

        let plain = executable(FakeTool::plain());
        // A full RESTful dict passes through verbatim — `code` is *not*
        // remapped on this branch.
        let processed = plain.post_process_tool_result(&json!({
            "code": 7, "data": "d", "message": "m"
        }));
        assert_eq!(processed[ERR_CODE], json!(7));
        assert_eq!(processed[RESTFUL_DATA], json!("d"));
        assert_eq!(processed[ERR_MESSAGE], json!("m"));
        // Anything else is the whole payload.
        let processed = plain.post_process_tool_result(&json!({"res": 1}));
        assert_eq!(processed[RESTFUL_DATA], json!({"res": 1}));
        assert_eq!(processed.get(ERR_CODE), None);
    }

    /// A tool failure becomes the two-key error mapping, which
    /// `_create_output` then defaults `data` on (tool_comp.py:80-81, 87-88).
    #[tokio::test]
    async fn tool_failure_becomes_the_error_mapping() {
        let tool = FakeTool::plain();
        tool.answering(Err(crate::common::exception::build_error(
            StatusCode::ToolExecutionError,
            "boom",
        )));
        let executable = executable(tool);

        let output = invoke(&executable, json!({"a": 1}))
            .await
            .expect("the failure is answered, not raised");

        assert_eq!(
            output["error_code"],
            json!(StatusCode::ToolExecutionError.code())
        );
        assert_eq!(output["error_message"], json!("boom"));
        assert_eq!(output["data"], json!(""));
    }

    /// `_validate_inputs` rejects a non-mapping (tool_comp.py:50-59).
    #[test]
    fn validate_inputs_rejects_a_non_mapping() {
        let error = ToolExecutable::validate_inputs(&json!([1, 2])).expect_err("non-mapping");
        assert_eq!(
            error.code(),
            StatusCode::ComponentToolInputParamError.code()
        );
        assert_eq!(
            ToolExecutable::validate_inputs(&json!({"a": 1}))
                .expect("valid")
                .model_dump(),
            json!({"a": 1})
        );
    }

    /// `ToolComponentOutput`'s alias-in / field-name-out shape (divergence 7)
    /// and its field defaults (tool_comp.py:38-40).
    #[test]
    fn output_aliases_in_and_field_names_out() {
        assert_eq!(
            ToolComponentOutput::from_response(&json!({"errCode": 5, "errMessage": "m"}))
                .model_dump(),
            json!({"error_code": 5, "error_message": "m", "data": ""})
        );
        assert_eq!(
            ToolComponentOutput::default().model_dump(),
            json!({"error_code": 0, "error_message": "", "data": ""})
        );
        assert_eq!(
            ToolComponentOutput::from_response(&json!({})).model_dump(),
            json!({"error_code": 0, "error_message": "", "data": ""})
        );
    }

    /// `ToolComponentConfig`'s `tool_id` default and wire shape
    /// (tool_comp.py:22-24).
    #[test]
    fn config_matches_the_dataclass_fields() {
        let config = ToolComponentConfig::default();
        assert_eq!(config.tool_id, None);
        assert_eq!(config.base, ComponentConfig::default());
        // `metadata` flattens to the top level, as the dataclass inheritance
        // does.
        assert_eq!(serde_json::to_value(&config).expect("ser"), json!({}));
        let config = ToolComponentConfig {
            tool_id: Some("test_local_function".to_string()),
            ..ToolComponentConfig::default()
        };
        assert_eq!(
            serde_json::to_value(&config).expect("ser"),
            json!({"tool_id": "test_local_function"})
        );
    }

    /// `ToolComponentInput`'s pass-through (divergence 6).
    #[test]
    fn input_is_a_pass_through() {
        assert_eq!(
            ToolComponentInput::model_validate(&json!({"a": 1, "b": [2]}))
                .expect("valid")
                .model_dump(),
            json!({"a": 1, "b": [2]})
        );
        assert!(ToolComponentInput::model_validate(&json!("nope")).is_err());
    }
}
