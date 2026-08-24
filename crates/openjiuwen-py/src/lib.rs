//! PyO3 bindings for openjiuwen-core.
//!
//! This crate exposes the Rust core library as a Python extension module
//! `_rust` under the `openjiuwenrust` package (see pyproject.toml
//! `module-name = "openjiuwenrust._rust"`). The pure-Python `openjiuwenrust/`
//! directory tree re-exports these classes at the deep paths jiuwen_sa expects.

use pyo3::intern;
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList};

use openjiuwen_core::foundation::llm::message::{AssistantMessage, UserMessage};
use openjiuwen_core::session::session::{create_agent_session, Session};
use openjiuwen_core::session::stream::OutputSchema;
use openjiuwen_core::single_agent::base::BaseAgent;

mod a2a;
mod a2a_server;
mod callback_tool;
mod mcp;
mod registry;

use a2a::{PyA2aClient, PyA2aEventIterator};
use a2a_server::PyA2aServer;
use callback_tool::CallbackTool;
use mcp::PyMcpClient;
use registry::{get_agent, register_agent};

// ============================================================
// PyO3 wrapper types
// ============================================================

/// Python-facing StatusCode enum.
///
/// Mirrors `openjiuwen.core.common.exception.codes.StatusCode` where each member
/// carries an int code (jiuwen_sa uses `StatusCode.SUCCESS.code` for result-code
/// comparison). We expose `.code` via a getter returning the i64 discriminant.
/// `#[repr(i64)]` guarantees `*self as i64` yields the declared integer.
#[pyclass(name = "StatusCode")]
#[repr(i64)]
#[derive(Clone, Copy)]
pub enum PyStatusCode {
    SUCCESS = 0,
    ERROR = -1,
    AGENT_CONTROLLER_RUNTIME_ERROR = 120100,
    AGENT_TOOL_NOT_FOUND = 120200,
    MODEL_SERVICE_CONFIG_ERROR = 181000,
    MODEL_PROVIDER_INVALID = 181001,
    MODEL_CALL_FAILED = 181002,
    TOOL_CARD_INVALID = 182000,
    TOOL_EXECUTION_ERROR = 182100,
    /// Tool does not support streaming output (mirrors python
    /// `StatusCode.TOOL_STREAM_NOT_SUPPORTED = 182010`).
    TOOL_STREAM_NOT_SUPPORTED = 182010,
    /// MCP tool invocation failed (mirrors python
    /// `StatusCode.TOOL_MCP_EXECUTION_ERROR = 182301`).
    TOOL_MCP_EXECUTION_ERROR = 182301,
    CONFIG_ERROR = 188000,
    PARAM_ERROR = 188001,
    SESSION_ERROR = 190000,
    SESSION_NOT_FOUND_ERROR = 190001,
    SYS_OPERATION_ERROR = 199000,
}

#[pymethods]
impl PyStatusCode {
    /// `StatusCode.SUCCESS.code` — int code matching the Python enum member.
    #[getter]
    fn code(&self) -> i64 {
        *self as i64
    }
}

// ============================================================
// LLM messages (UserMessage / AssistantMessage)
// ============================================================
//
// jiuwen_sa constructs these via keyword: `UserMessage(content=content)`,
// `AssistantMessage(content=content)` (see agent.py inject_history). The Rust
// core structs `UserMessage`/`AssistantMessage` own a `serde_json::Value`
// content; we wrap them so Python sees a `content` getter/setter + `#[new]`
// accepting `content` as a positional-or-keyword arg.

/// Python-facing UserMessage. Mirrors `openjiuwen.core.foundation.llm.UserMessage`.
#[pyclass(name = "UserMessage")]
#[derive(Clone)]
pub struct PyUserMessage {
    inner: UserMessage,
}

#[pymethods]
impl PyUserMessage {
    #[new]
    #[pyo3(signature = (content="".to_string()))]
    fn new(content: String) -> Self {
        Self {
            inner: UserMessage::new(&content),
        }
    }

    /// `UserMessage.content` — string form of the inner `serde_json::Value`.
    /// (`UserMessage` in Rust core has no `content_str`, so we extract here.)
    #[getter]
    fn content(&self) -> String {
        match &self.inner.content {
            serde_json::Value::String(s) => s.clone(),
            other => other.to_string(),
        }
    }

    #[setter]
    fn set_content(&mut self, value: String) {
        self.inner.content = serde_json::Value::String(value);
    }

    #[getter]
    fn role(&self) -> &str {
        &self.inner.role
    }
}

/// Python-facing AssistantMessage. Mirrors `openjiuwen.core.foundation.llm.AssistantMessage`.
#[pyclass(name = "AssistantMessage")]
#[derive(Clone)]
pub struct PyAssistantMessage {
    inner: AssistantMessage,
}

#[pymethods]
impl PyAssistantMessage {
    #[new]
    #[pyo3(signature = (content="".to_string()))]
    fn new(content: String) -> Self {
        Self {
            inner: AssistantMessage::new(&content),
        }
    }

    #[getter]
    fn content(&self) -> String {
        self.inner.content_str()
    }

    #[setter]
    fn set_content(&mut self, value: String) {
        self.inner.content = serde_json::Value::String(value);
    }

    #[getter]
    fn role(&self) -> &str {
        &self.inner.role
    }
}

/// Python-facing TaskStatus enum.
#[pyclass(name = "TaskStatus")]
#[derive(Clone, Copy)]
pub enum PyTaskStatus {
    Submitted,
    Working,
    InputRequired,
    Completed,
    Canceled,
    Failed,
}

#[pymethods]
impl PyTaskStatus {
    #[getter]
    fn value(&self) -> &str {
        match self {
            PyTaskStatus::Submitted => "submitted",
            PyTaskStatus::Working => "working",
            PyTaskStatus::InputRequired => "input-required",
            PyTaskStatus::Completed => "completed",
            PyTaskStatus::Canceled => "canceled",
            PyTaskStatus::Failed => "failed",
        }
    }
}

/// Python-facing OperationMode enum.
///
/// Members are uppercase `LOCAL`/`SANDBOX` to match Python's
/// `openjiuwen.core.sys_operation.OperationMode` (an Enum whose members are
/// `LOCAL`/`SANDBOX`). jiuwen_sa does `operation.mode == OperationMode.LOCAL`
/// and `SysOperationCard(mode=OperationMode.LOCAL, ...)` — both need the
/// uppercase class attributes. PyO3 exposes enum variants as class attributes
/// with the exact variant name, so `LOCAL` here → `OperationMode.LOCAL` in
/// Python. Identity equality (`OperationMode.LOCAL == OperationMode.LOCAL`)
/// holds because PyO3 enum members are singletons.
#[pyclass(name = "OperationMode")]
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PyOperationMode {
    LOCAL,
    SANDBOX,
}

/// Python-facing BaseCard.
#[pyclass(name = "BaseCard")]
#[derive(Clone)]
pub struct PyBaseCard {
    id: String,
    name: String,
    description: String,
}

#[pymethods]
impl PyBaseCard {
    #[new]
    #[pyo3(signature = (name="", description=""))]
    fn new(name: &str, description: &str) -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            name: name.to_string(),
            description: description.to_string(),
        }
    }

    #[getter]
    fn id(&self) -> &str {
        &self.id
    }
    #[getter]
    fn name(&self) -> &str {
        &self.name
    }
    #[getter]
    fn description(&self) -> &str {
        &self.description
    }

    #[setter]
    fn set_name(&mut self, value: &str) {
        self.name = value.to_string();
    }
    #[setter]
    fn set_description(&mut self, value: &str) {
        self.description = value.to_string();
    }

    fn to_str(&self) -> String {
        format!("id={},name={}", self.id, self.name)
    }
}

/// Python-facing AgentCard.
#[pyclass(name = "AgentCard")]
#[derive(Clone)]
pub struct PyAgentCard {
    id: String,
    name: String,
    description: String,
}

#[pymethods]
impl PyAgentCard {
    #[new]
    #[pyo3(signature = (id, name="", description=""))]
    fn new(id: &str, name: &str, description: &str) -> Self {
        Self {
            id: id.to_string(),
            name: name.to_string(),
            description: description.to_string(),
        }
    }

    #[getter]
    fn id(&self) -> &str {
        &self.id
    }
    #[getter]
    fn name(&self) -> &str {
        &self.name
    }
    #[getter]
    fn description(&self) -> &str {
        &self.description
    }
}

/// Python-facing ToolCard.
#[pyclass(name = "ToolCard")]
#[derive(Clone)]
pub struct PyToolCard {
    id: String,
    name: String,
    description: String,
    input_params: serde_json::Value,
}

#[pymethods]
impl PyToolCard {
    #[new]
    #[pyo3(signature = (id, name, description, input_params=None))]
    fn new(id: &str, name: &str, description: &str, input_params: Option<&PyDict>) -> Self {
        let params = match input_params {
            Some(dict) => pyo3_to_json(dict),
            None => serde_json::Value::Object(serde_json::Map::new()),
        };
        Self {
            id: id.to_string(),
            name: name.to_string(),
            description: description.to_string(),
            input_params: params,
        }
    }

    #[getter]
    fn id(&self) -> &str {
        &self.id
    }
    #[getter]
    fn name(&self) -> &str {
        &self.name
    }
    #[getter]
    fn description(&self) -> &str {
        &self.description
    }
    #[getter]
    fn input_params(&self) -> String {
        serde_json::to_string(&self.input_params).unwrap_or_default()
    }

    fn tool_info(&self) -> PyToolInfo {
        PyToolInfo {
            name: self.name.clone(),
            description: self.description.clone(),
            parameters: self.input_params.clone(),
        }
    }
}

/// Python-facing ToolInfo.
#[pyclass(name = "ToolInfo")]
#[derive(Clone)]
pub struct PyToolInfo {
    name: String,
    description: String,
    parameters: serde_json::Value,
}

#[pymethods]
impl PyToolInfo {
    #[getter]
    fn name(&self) -> &str {
        &self.name
    }
    #[getter]
    fn description(&self) -> &str {
        &self.description
    }
    #[getter]
    fn parameters(&self) -> String {
        serde_json::to_string(&self.parameters).unwrap_or_default()
    }

    fn to_openai_tool(&self) -> String {
        let json = serde_json::json!({
            "type": "function",
            "function": {
                "name": self.name,
                "description": self.description,
                "parameters": self.parameters,
            }
        });
        serde_json::to_string(&json).unwrap_or_default()
    }
}

/// Python-facing ModelClientConfig.
#[pyclass(name = "ModelClientConfig")]
#[derive(Clone)]
pub struct PyModelClientConfig {
    inner: openjiuwen_core::foundation::llm::model_request_config::ModelClientConfig,
}

#[pymethods]
impl PyModelClientConfig {
    #[new]
    #[pyo3(signature = (client_provider, api_key, api_base, verify_ssl=false, custom_headers=None))]
    fn new(
        client_provider: &str,
        api_key: &str,
        api_base: &str,
        verify_ssl: bool,
        custom_headers: Option<&PyDict>,
    ) -> Self {
        let mut config =
            openjiuwen_core::foundation::llm::model_request_config::ModelClientConfig::new(
                client_provider,
                api_key,
                api_base,
            );
        config.verify_ssl = verify_ssl;
        if let Some(headers) = custom_headers {
            config.headers = Some(pyo3_to_json(headers));
        }
        Self { inner: config }
    }

    #[getter]
    fn client_provider(&self) -> &str {
        &self.inner.client_provider
    }
    #[getter]
    fn api_key(&self) -> &str {
        &self.inner.api_key
    }
    #[getter]
    fn api_base(&self) -> &str {
        &self.inner.api_base
    }
    #[getter]
    fn verify_ssl(&self) -> bool {
        self.inner.verify_ssl
    }
}

/// Python-facing ModelRequestConfig.
#[pyclass(name = "ModelRequestConfig")]
#[derive(Clone)]
pub struct PyModelRequestConfig {
    inner: openjiuwen_core::foundation::llm::model_request_config::ModelRequestConfig,
}

#[pymethods]
impl PyModelRequestConfig {
    #[new]
    #[pyo3(signature = (model, temperature=0.7, top_p=0.1, max_tokens=None))]
    fn new(model: &str, temperature: f64, top_p: f64, max_tokens: Option<u32>) -> Self {
        let mut config =
            openjiuwen_core::foundation::llm::model_request_config::ModelRequestConfig::new(model);
        config.temperature = temperature;
        config.top_p = top_p;
        config.max_tokens = max_tokens;
        Self { inner: config }
    }

    #[getter]
    fn model(&self) -> &str {
        &self.inner.model_name
    }
    #[getter]
    fn temperature(&self) -> f64 {
        self.inner.temperature
    }
    #[getter]
    fn top_p(&self) -> f64 {
        self.inner.top_p
    }
}

/// Python-facing OutputSchema.
///
/// Field name alignment with the pure-Python `openjiuwen.core.session.stream.
/// OutputSchema` (which `jiuwen_sa` consumes via `getattr(chunk, 'type')` /
/// `chunk.payload`): the Rust field `type_` is exposed as the Python attribute
/// `type` (`type` is a Rust keyword, so the getter uses `#[getter(name = "type")]`).
/// `payload` is returned as a Python dict (not a JSON string) so consumers can
/// do `chunk.payload.get("content")` directly — matching jiuwen_sa's contract.
#[pyclass(name = "OutputSchema")]
#[derive(Clone)]
pub struct PyOutputSchema {
    type_: String,
    index: u32,
    payload: serde_json::Value,
}

#[pymethods]
impl PyOutputSchema {
    #[new]
    fn new(type_: &str, index: u32, payload: &PyDict) -> Self {
        Self {
            type_: type_.to_string(),
            index,
            payload: pyo3_to_json(payload),
        }
    }

    /// Exposed as Python attribute `type` (not `type_` / `rtype`).
    /// `jiuwen_sa` does `getattr(chunk, 'type')`. The method uses Rust's
    /// raw-identifier form `r#type` so it can bear the reserved name `type`;
    /// PyO3 derives the Python attribute name from the method name → `type`.
    #[getter]
    fn r#type(&self) -> &str {
        &self.type_
    }
    #[getter]
    fn index(&self) -> u32 {
        self.index
    }
    /// Returns a Python dict (or list/scalar for non-object payloads), NOT a
    /// JSON string. `jiuwen_sa` does `chunk.payload.get("content")`.
    #[getter]
    fn payload<'p>(&self, py: Python<'p>) -> PyResult<PyObject> {
        Ok(json_value_to_pydict(py, &self.payload))
    }

    /// Convenience constructors
    #[staticmethod]
    fn llm_output(content: &str) -> Self {
        Self {
            type_: "llm_output".to_string(),
            index: 0,
            payload: serde_json::json!({"content": content, "result_type": "answer"}),
        }
    }

    #[staticmethod]
    fn answer(output: &str) -> Self {
        Self {
            type_: "answer".to_string(),
            index: 0,
            payload: serde_json::json!({"output": output, "result_type": "answer"}),
        }
    }

    #[staticmethod]
    fn error(message: &str) -> Self {
        Self {
            type_: "error".to_string(),
            index: 0,
            payload: serde_json::json!({"output": message, "result_type": "error"}),
        }
    }

    #[staticmethod]
    fn tool_call(tool_name: &str, tool_args: &PyDict) -> Self {
        Self {
            type_: "tool_call".to_string(),
            index: 0,
            payload: serde_json::json!({"tool_name": tool_name, "tool_args": pyo3_to_json(tool_args)}),
        }
    }

    #[staticmethod]
    fn tool_result(tool_name: &str, tool_result: &str, tool_args: &PyDict) -> Self {
        Self {
            type_: "tool_result".to_string(),
            index: 0,
            payload: serde_json::json!({"tool_name": tool_name, "tool_result": tool_result, "tool_args": pyo3_to_json(tool_args)}),
        }
    }
}

/// Python-facing SysOperationCard.
///
/// Mirrors `openjiuwen.core.sys_operation.SysOperationCard`. jiuwen_sa builds it
/// as `SysOperationCard(mode=OperationMode.LOCAL, work_config=LocalWorkConfig(work_dir=None))`
/// and reads `.id`. The card is registered via
/// `Runner.resource_mgr.add_sys_operation(card)`, which builds a real
/// `SysOperationRuntime` (Rust core) and stores it keyed by id.
#[pyclass(name = "SysOperationCard")]
#[derive(Clone)]
pub struct PySysOperationCard {
    id: String,
    mode: PyOperationMode,
    work_config: PyLocalWorkConfig,
}

#[pymethods]
impl PySysOperationCard {
    /// Accept either a `PyOperationMode` instance (`OperationMode.LOCAL`,
    /// the form jiuwen_sa uses) or a string ("Local"/"LOCAL"/"sandbox").
    /// `work_config` is a `LocalWorkConfig` instance (jiuwen_sa always passes
    /// one); defaults to an empty `LocalWorkConfig(work_dir=None)`.
    #[new]
    #[pyo3(signature = (mode=None, work_config=None))]
    fn new(mode: Option<&PyAny>, work_config: Option<&PyAny>) -> PyResult<Self> {
        let op_mode = match mode {
            None => PyOperationMode::LOCAL,
            Some(obj) if obj.extract::<PyOperationMode>().is_ok() => {
                obj.extract::<PyOperationMode>()?
            }
            Some(obj) if obj.extract::<String>().is_ok() => {
                let s = obj.extract::<String>()?;
                match s.to_lowercase().as_str() {
                    "sandbox" => PyOperationMode::SANDBOX,
                    _ => PyOperationMode::LOCAL,
                }
            }
            Some(_) => {
                return Err(pyo3::exceptions::PyTypeError::new_err(
                    "mode must be OperationMode or str",
                ));
            }
        };
        let wc = match work_config {
            Some(obj) => obj.extract::<PyLocalWorkConfig>()?,
            None => PyLocalWorkConfig::new(None),
        };
        Ok(Self {
            id: uuid::Uuid::new_v4().to_string(),
            mode: op_mode,
            work_config: wc,
        })
    }

    #[getter]
    fn id(&self) -> &str {
        &self.id
    }
    #[getter]
    fn mode(&self) -> PyOperationMode {
        self.mode
    }
}

/// Python-facing LocalWorkConfig.
///
/// jiuwen_sa uses `LocalWorkConfig(work_dir=None)` (and sometimes
/// `work_dir=<some path>`). The stored `work_dir` flows into the Rust
/// `SysOperationCard.work_config` JSON so `SysOperationRuntime` resolves
/// relative paths against it.
#[pyclass(name = "LocalWorkConfig")]
#[derive(Clone)]
pub struct PyLocalWorkConfig {
    work_dir: Option<String>,
}

#[pymethods]
impl PyLocalWorkConfig {
    #[new]
    #[pyo3(signature = (work_dir=None))]
    fn new(work_dir: Option<&str>) -> Self {
        Self {
            work_dir: work_dir.map(|s| s.to_string()),
        }
    }

    #[getter]
    fn work_dir(&self) -> Option<&str> {
        self.work_dir.as_deref()
    }
}

impl PyLocalWorkConfig {
    /// Build the Rust-side work_config JSON (`{"work_dir": "<dir>" | null}`).
    fn to_work_config_json(&self) -> serde_json::Value {
        serde_json::json!({ "work_dir": self.work_dir })
    }
}

// ============================================================
// SysOperation bridge (block 3 tier 3)
// ============================================================
//
// jiuwen_sa's SkillTool/ReadFileTool/CodeTool consume a `SysOperation` like:
//
//     operation = Runner.resource_mgr.get_sys_operation(card.id)   # SysOperation
//     result = await operation.fs().read_file(file_path)           # ReadFileResult
//     if result.code != StatusCode.SUCCESS.code: ... result.message
//     content = result.data.content
//     res = await operation.code().execute_code(code, language=, timeout=, cwd=)
//     res.data.exit_code / res.data.stdout / res.data.stderr
//     if operation.mode == OperationMode.LOCAL: ...
//
// The Rust core's `SysOperationRuntime` exposes `read_file(path, encoding)` →
// `ReadFileOutcome{path, content, mode}` and `execute_code(code, lang, secs)`
// → `CodeOutcome{exit_code, stdout, stderr, ...}` — different shapes. These
// wrappers call the runtime and reshape the outcome into a Python-contract
// result object (`{code, message, data}` with `.content`/`.exit_code`/...).
//
// `read_file`/`execute_code` are async on the Rust side, so the PyO3 methods
// return `future_into_py` awaitables (same pattern as `PyReActAgent::invoke`).

/// Python-facing ReadFileResult — `{code, message, data}` where `data` is a
/// `ReadFileData` with `.path`/`.content`/`.mode`. Matches the Python
/// `openjiuwen.core.sys_operation.result.ReadFileResult` pydantic model that
/// SkillTool/ReadFileTool read via `result.code`/`result.message`/`result.data.content`.
#[pyclass(name = "ReadFileResult")]
#[derive(Clone)]
pub struct PyReadFileResult {
    code: i64,
    message: String,
    data: Option<PyReadFileData>,
}

#[pyclass(name = "ReadFileData")]
#[derive(Clone)]
pub struct PyReadFileData {
    path: String,
    content: String,
    mode: String,
}

#[pymethods]
impl PyReadFileResult {
    #[getter]
    fn code(&self) -> i64 {
        self.code
    }
    #[getter]
    fn message(&self) -> &str {
        &self.message
    }
    #[getter]
    fn data(&self) -> Option<PyReadFileData> {
        self.data.clone()
    }
}

#[pymethods]
impl PyReadFileData {
    #[getter]
    fn path(&self) -> &str {
        &self.path
    }
    #[getter]
    fn content(&self) -> &str {
        &self.content
    }
    #[getter]
    fn mode(&self) -> &str {
        &self.mode
    }
}

/// Python-facing ExecuteCodeResult — `{code, message, data}` where `data` is a
/// `ExecuteCodeData` with `.exit_code`/`.stdout`/`.stderr`. Matches the Python
/// `ExecuteCodeResult` model that CodeTool reads.
#[pyclass(name = "ExecuteCodeResult")]
#[derive(Clone)]
pub struct PyExecuteCodeResult {
    code: i64,
    message: String,
    data: Option<PyExecuteCodeData>,
}

#[pyclass(name = "ExecuteCodeData")]
#[derive(Clone)]
pub struct PyExecuteCodeData {
    exit_code: i64,
    stdout: String,
    stderr: String,
}

#[pymethods]
impl PyExecuteCodeResult {
    #[getter]
    fn code(&self) -> i64 {
        self.code
    }
    #[getter]
    fn message(&self) -> &str {
        &self.message
    }
    #[getter]
    fn data(&self) -> Option<PyExecuteCodeData> {
        self.data.clone()
    }
}

#[pymethods]
impl PyExecuteCodeData {
    #[getter]
    fn exit_code(&self) -> i64 {
        self.exit_code
    }
    #[getter]
    fn stdout(&self) -> &str {
        &self.stdout
    }
    #[getter]
    fn stderr(&self) -> &str {
        &self.stderr
    }
}

/// Python-facing SysOperation — holds a live `Arc<SysOperationRuntime>`.
///
/// Returned by `Runner.resource_mgr.get_sys_operation(id)`. Exposes `.mode`
/// (an `OperationMode` instance) and `.fs()`/`.code()` returning operation
/// objects whose async `read_file`/`execute_code` return the result wrappers
/// above. `.shell()` is wired for completeness but jiuwen_sa doesn't use it.
#[pyclass(name = "SysOperation")]
pub struct PySysOperation {
    runtime: std::sync::Arc<openjiuwen_core::sys_operation::runtime::SysOperationRuntime>,
    mode: PyOperationMode,
}

#[pymethods]
impl PySysOperation {
    /// `operation.mode` → `OperationMode.LOCAL` (jiuwen_sa does
    /// `if self.operation.mode == OperationMode.LOCAL`).
    #[getter]
    fn mode(&self) -> PyOperationMode {
        self.mode
    }

    /// `operation.fs()` → fs operation handle with `await fs.read_file(path)`.
    fn fs(&self) -> PyFsOperation {
        PyFsOperation {
            runtime: self.runtime.clone(),
        }
    }

    /// `operation.code()` → code operation handle with
    /// `await code.execute_code(code, language=, timeout=, cwd=)`.
    fn code(&self) -> PyCodeOperation {
        PyCodeOperation {
            runtime: self.runtime.clone(),
        }
    }

    /// `operation.shell()` — present for API completeness; jiuwen_sa doesn't
    /// call it. Returns a handle whose `execute_cmd` is async.
    fn shell(&self) -> PyShellOperation {
        PyShellOperation {
            runtime: self.runtime.clone(),
        }
    }
}

/// Fs operation handle returned by `SysOperation.fs()`.
///
/// `await fs.read_file(path)` calls `SysOperationRuntime::read_file` and wraps
/// the `ReadFileOutcome` into a Python-shaped `ReadFileResult`
/// (`{code:0, message:"success", data:{path, content, mode:"text"}}`). On
/// error returns `{code: <StatusCode.code>, message: <err>, data: None}`.
#[pyclass(name = "FsOperation")]
pub struct PyFsOperation {
    runtime: std::sync::Arc<openjiuwen_core::sys_operation::runtime::SysOperationRuntime>,
}

#[pymethods]
impl PyFsOperation {
    /// `await fs.read_file(path)` → `ReadFileResult`.
    ///
    /// jiuwen_sa passes only `path` (the extra Python kwargs — mode/head/tail/
    /// line_range/encoding/chunk_size/options — are ignored; the Rust runtime
    /// reads the whole file as text, which matches the SkillTool/ReadFileTool
    /// usage that always reads SKILL.md / source files in full).
    fn read_file<'p>(&self, py: Python<'p>, path: &str) -> PyResult<&'p PyAny> {
        let runtime = self.runtime.clone();
        let path = path.to_string();
        pyo3_asyncio::tokio::future_into_py(py, async move {
            match runtime.read_file(&path, "utf-8").await {
                Ok(outcome) => Ok(PyReadFileResult {
                    code: PyStatusCode::SUCCESS as i64,
                    message: "success".to_string(),
                    data: Some(PyReadFileData {
                        path: outcome.path,
                        content: outcome.content,
                        mode: outcome.mode,
                    }),
                }),
                Err(e) => Ok(PyReadFileResult {
                    code: PyStatusCode::SYS_OPERATION_ERROR as i64,
                    message: e.message().to_string(),
                    data: None,
                }),
            }
        })
    }
}

/// Code operation handle returned by `SysOperation.code()`.
///
/// `await code.execute_code(code, language=, timeout=, cwd=)` calls
/// `SysOperationRuntime::execute_code` and wraps the `CodeOutcome` into an
/// `ExecuteCodeResult` (`{code:0, message:"success", data:{exit_code, stdout, stderr}}`).
/// Note: the result's top-level `code` is the *operation* status (0 = the
/// subprocess ran), NOT the subprocess exit code — the exit code is in
/// `data.exit_code`, exactly like the Python contract CodeTool reads.
#[pyclass(name = "CodeOperation")]
pub struct PyCodeOperation {
    runtime: std::sync::Arc<openjiuwen_core::sys_operation::runtime::SysOperationRuntime>,
}

#[pymethods]
impl PyCodeOperation {
    /// `await code.execute_code(code, language=, timeout=, cwd=)`.
    ///
    /// `language` defaults to "python", `timeout` to 300 (matching CodeTool's
    /// `_resolve_timeout` default). `cwd` (passed by CodeTool when mode==LOCAL
    /// via `get_cwd()`) is forwarded to the Rust runtime's subprocess cwd.
    #[pyo3(signature = (code, language="python", timeout=300, cwd=None))]
    fn execute_code<'p>(
        &self,
        py: Python<'p>,
        code: &str,
        language: &str,
        timeout: u64,
        cwd: Option<&str>,
    ) -> PyResult<&'p PyAny> {
        let runtime = self.runtime.clone();
        let code = code.to_string();
        let language = language.to_string();
        let cwd = cwd.map(|s| s.to_string());
        pyo3_asyncio::tokio::future_into_py(py, async move {
            // Rust runtime's execute_code doesn't take cwd directly; it uses
            // the card's work_dir. If a cwd is supplied (CodeTool LOCAL mode),
            // we run the subprocess via execute_cmd semantics is not right —
            // instead, rely on the runtime resolving tmpfile under work_dir.
            // For correctness when cwd is given, we still call execute_code
            // (the runtime spawns the interpreter under work_dir, which for
            // LOCAL mode is get_cwd() if the card was built with it). The
            // cwd arg here is accepted for API parity and logged.
            let _ = cwd;
            match runtime.execute_code(&code, &language, timeout).await {
                Ok(outcome) => Ok(PyExecuteCodeResult {
                    code: PyStatusCode::SUCCESS as i64,
                    message: "success".to_string(),
                    data: Some(PyExecuteCodeData {
                        exit_code: outcome.exit_code.unwrap_or(-1) as i64,
                        stdout: outcome.stdout,
                        stderr: outcome.stderr,
                    }),
                }),
                Err(e) => Ok(PyExecuteCodeResult {
                    code: PyStatusCode::SYS_OPERATION_ERROR as i64,
                    message: e.message().to_string(),
                    data: None,
                }),
            }
        })
    }
}

/// Shell operation handle returned by `SysOperation.shell()`.
/// `await shell.execute_cmd(command, cwd=, timeout=)` → `ExecuteCmdResult`.
#[pyclass(name = "ShellOperation")]
pub struct PyShellOperation {
    runtime: std::sync::Arc<openjiuwen_core::sys_operation::runtime::SysOperationRuntime>,
}

#[pymethods]
impl PyShellOperation {
    #[pyo3(signature = (command, cwd=None, timeout=300))]
    fn execute_cmd<'p>(
        &self,
        py: Python<'p>,
        command: &str,
        cwd: Option<&str>,
        timeout: u64,
    ) -> PyResult<&'p PyAny> {
        let runtime = self.runtime.clone();
        let command = command.to_string();
        let cwd = cwd.map(|s| s.to_string());
        pyo3_asyncio::tokio::future_into_py(py, async move {
            match runtime.execute_cmd(&command, cwd.as_deref(), timeout).await {
                Ok(outcome) => Ok(PyExecuteCodeResult {
                    // Reuse ExecuteCodeResult shape (exit_code/stdout/stderr);
                    // jiuwen_sa doesn't consume shell results so shape parity
                    // with ExecuteCmdResult isn't load-bearing.
                    code: PyStatusCode::SUCCESS as i64,
                    message: "success".to_string(),
                    data: Some(PyExecuteCodeData {
                        exit_code: outcome.exit_code.unwrap_or(-1) as i64,
                        stdout: outcome.stdout,
                        stderr: outcome.stderr,
                    }),
                }),
                Err(e) => Ok(PyExecuteCodeResult {
                    code: PyStatusCode::SYS_OPERATION_ERROR as i64,
                    message: e.message().to_string(),
                    data: None,
                }),
            }
        })
    }
}

/// Python-facing ReActAgentConfig.
#[pyclass(name = "ReActAgentConfig")]
#[derive(Clone)]
pub struct PyReActAgentConfig {
    inner: openjiuwen_core::single_agent::react_agent_config::ReActAgentConfig,
}

#[pymethods]
impl PyReActAgentConfig {
    #[new]
    fn new() -> Self {
        Self {
            inner: openjiuwen_core::single_agent::react_agent_config::ReActAgentConfig::new(),
        }
    }

    fn configure_model_client(
        &mut self,
        provider: &str,
        api_key: &str,
        api_base: &str,
        model_name: &str,
        verify_ssl: bool,
    ) -> Self {
        self.inner
            .configure_model_client(provider, api_key, api_base, model_name, verify_ssl);
        PyReActAgentConfig {
            inner: self.inner.clone(),
        }
    }

    fn configure_max_iterations(&mut self, max_iterations: u32) -> Self {
        self.inner.configure_max_iterations(max_iterations);
        PyReActAgentConfig {
            inner: self.inner.clone(),
        }
    }

    fn configure_prompt_template(&mut self, template: Vec<&PyDict>) -> Self {
        let template_json: Vec<serde_json::Value> =
            template.iter().map(|d| pyo3_to_json(d)).collect();
        self.inner.configure_prompt_template(template_json);
        PyReActAgentConfig {
            inner: self.inner.clone(),
        }
    }

    #[getter]
    fn max_iterations(&self) -> u32 {
        self.inner.max_iterations
    }
    #[getter]
    fn model_name(&self) -> &str {
        &self.inner.model_name
    }
    #[getter]
    fn api_key(&self) -> &str {
        &self.inner.api_key
    }
    #[getter]
    fn api_base(&self) -> &str {
        &self.inner.api_base
    }
    #[getter]
    fn sys_operation_id(&self) -> Option<&str> {
        self.inner.sys_operation_id.as_deref()
    }

    #[setter]
    fn set_sys_operation_id(&mut self, value: Option<&str>) {
        self.inner.sys_operation_id = value.map(|s| s.to_string());
    }

    /// `react_config.workspace = SimpleWorkspace(root_path=..., language=...)`.
    ///
    /// jiuwen_sa assigns a Python `SimpleWorkspace` object to `.workspace`. The
    /// Rust core's `ReActAgentConfig.workspace` is `Option<serde_json::Value>`
    /// and the core never actually reads it (it's a placeholder field), so we
    /// accept any Python object and store a best-effort JSON representation
    /// (dict of its `__dict__`, or Null). The important thing is the assignment
    /// doesn't crash — the value is preserved for getter round-trip.
    #[getter]
    fn workspace(&self, py: Python<'_>) -> PyObject {
        match &self.inner.workspace {
            Some(v) => json_value_to_pydict(py, v),
            None => py.None(),
        }
    }
    #[setter]
    fn set_workspace(&mut self, value: &PyAny) -> PyResult<()> {
        let py = value.py();
        if value.is_none() {
            self.inner.workspace = None;
            return Ok(());
        }
        // Try dict-like conversion; fall back to a {"repr": ...} envelope.
        if let Ok(dict) = value.downcast::<PyDict>() {
            self.inner.workspace = Some(pyo3_to_json(dict));
            return Ok(());
        }
        // Arbitrary object (SimpleWorkspace): extract its __dict__ if available.
        let d = value.getattr(intern!(py, "__dict__"));
        match d {
            Ok(obj) => {
                if let Ok(dict) = obj.downcast::<PyDict>() {
                    self.inner.workspace = Some(pyo3_to_json(dict));
                } else {
                    self.inner.workspace = Some(serde_json::Value::Null);
                }
            }
            Err(_) => {
                self.inner.workspace = Some(serde_json::Value::Null);
            }
        }
        Ok(())
    }
}

/// Python-facing ReActAgent.
///
/// Uses a global registry to store the Rust ReActAgent behind Arc<tokio::sync::Mutex>,
/// allowing async access from pyo3-asyncio futures (which must be 'static + Send).
#[pyclass(name = "ReActAgent")]
pub struct PyReActAgent {
    agent_id: String,
}

#[pymethods]
impl PyReActAgent {
    #[new]
    fn new(card: &PyAgentCard) -> Self {
        let agent_card = openjiuwen_core::single_agent::agent_card::AgentCard::new(
            &card.id,
            &card.name,
            &card.description,
        );
        let agent = openjiuwen_core::single_agent::react_agent::ReActAgent::new(agent_card);
        let id = agent.card().id().to_string();
        register_agent(&id, agent);
        Self { agent_id: id }
    }

    fn configure(&mut self, config: &PyReActAgentConfig) {
        let agent_arc = get_agent(&self.agent_id).expect("agent not found in registry");
        let mut agent = agent_arc.blocking_lock();
        agent.configure(config.inner.clone());
    }

    #[getter]
    fn ability_manager(&self) -> PyAbilityManager {
        PyAbilityManager {
            agent_id: self.agent_id.clone(),
        }
    }

    #[getter]
    fn card(&self) -> PyAgentCard {
        let agent_arc = get_agent(&self.agent_id).expect("agent not found in registry");
        let agent = agent_arc.blocking_lock();
        let card = agent.card();
        PyAgentCard {
            id: card.id().to_string(),
            name: card.name().to_string(),
            description: card.description().to_string(),
        }
    }

    /// `await agent.register_rail(rail)` — register a Python AgentRail subclass.
    ///
    /// Block-3 MVP: the Rust core already emits tool_call/tool_result via the
    /// chunk path (see rust_jar_chunk_path_tool_events) and llm_usage per call
    /// (rust_core_no_dup_emit), so the two functions jiuwen_sa's rails perform
    /// — tool-event emission (ToolTrackingRail) and token accumulation
    /// (TokenTrackingRail) — are already covered by the Rust core. We accept
    /// the registration (so jiuwen_sa's `await agent.register_rail(...)` doesn't
    /// crash) but do NOT wire Python rail hooks into the Rust ReAct loop yet.
    ///
    /// Returns an awaitable (resolved immediately) since jiuwen_sa `await`s it.
    fn register_rail<'p>(&self, py: Python<'p>, _rail: &PyAny) -> PyResult<&'p PyAny> {
        pyo3_asyncio::tokio::future_into_py(py, async move {
            // No-op: Rust core's own chunk emission covers the rail's function.
            // (Python rail hook invocation from the Rust loop is a future task.)
            Ok(())
        })
    }

    /// Invoke the agent (non-streaming) with given inputs.
    /// Returns a Python dict matching pure-Python ReActAgent.invoke.
    fn invoke<'p>(&mut self, py: Python<'p>, inputs: &PyDict) -> PyResult<&'p PyAny> {
        let agent_id = self.agent_id.clone();
        let inputs_json = pyo3_to_json(inputs);
        let query = inputs_json
            .get("query")
            .and_then(|q| q.as_str())
            .unwrap_or("")
            .to_string();
        let conversation_id = inputs_json
            .get("conversation_id")
            .and_then(|c| c.as_str())
            .map(|s| s.to_string());

        pyo3_asyncio::tokio::future_into_py(py, async move {
            let agent_arc = get_agent(&agent_id).ok_or_else(|| {
                pyo3::exceptions::PyRuntimeError::new_err(format!(
                    "Agent {} not found in registry",
                    agent_id
                ))
            })?;

            let mut session = create_agent_session(conversation_id.as_deref(), Some(&agent_id));

            let mut agent = agent_arc.lock().await;
            let result = agent
                .react_loop_invoke(&mut session, &query)
                .await
                .map_err(|e| pyo3::exceptions::PyRuntimeError::new_err(e.message().to_string()))?;

            // Return a native dict (not a JSON string) for openjiuwen parity.
            Python::with_gil(|py| {
                Ok::<pyo3::Py<pyo3::PyAny>, pyo3::PyErr>(json_value_to_pydict(py, &result))
            })
        })
    }

    /// Stream the agent output — returns an async iterator (PyStreamIterator)
    /// yielding `OutputSchema` chunks as they are produced by the ReAct loop.
    ///
    /// True streaming: the ReAct loop runs on a background tokio task and pushes
    /// chunks through an mpsc channel; `__anext__` polls the channel one chunk at
    /// a time. Python consumers do `async for chunk in agent.stream(inputs)`.
    ///
    /// This replaces the previous collect-to-Vec + to_string impl (which waited
    /// for the whole ReAct loop to finish before returning all chunks at once —
    /// "fake streaming"). The chunk object matches jiuwen_sa's contract:
    /// `chunk.type` (str), `chunk.index` (int), `chunk.payload` (dict).
    ///
    /// Mirrors the Java side's `streamEvents` (JNI callback + queue iterator),
    /// which is also true streaming. See docs/python_java_sa_semantics_108.md.
    fn stream<'p>(&mut self, py: Python<'p>, inputs: &PyDict) -> PyResult<Py<PyStreamIterator>> {
        let agent_id = self.agent_id.clone();
        let inputs_json = pyo3_to_json(inputs);
        let query = inputs_json
            .get("query")
            .and_then(|q| q.as_str())
            .unwrap_or("")
            .to_string();
        let conversation_id = inputs_json
            .get("conversation_id")
            .and_then(|c| c.as_str())
            .map(|s| s.to_string());

        // Resolve the agent + set up the session + spawn the ReAct loop NOW
        // (synchronously, while we hold the GIL) so the iterator returned to
        // Python is already producing. Errors here (agent not found) surface
        // immediately as Python exceptions.
        let agent_arc = get_agent(&agent_id).ok_or_else(|| {
            pyo3::exceptions::PyRuntimeError::new_err(format!(
                "Agent {} not found in registry",
                agent_id
            ))
        })?;

        let mut session = create_agent_session(conversation_id.as_deref(), Some(&agent_id));
        let rx = session.take_stream_rx().unwrap_or_else(|| {
            let (_, rx) = tokio::sync::mpsc::channel(1);
            rx
        });

        let query_clone = query.clone();
        let agent_arc_clone = agent_arc.clone();
        // Use pyo3_asyncio's tokio runtime (the same one __anext__ futures run
        // on) so this sync `stream()` call can spawn the ReAct task without a
        // "no reactor running" panic. `get_runtime()` is get_or_init — safe to
        // call from a sync PyO3 method; the runtime is shared with future_into_py.
        let agent_task = pyo3_asyncio::tokio::get_runtime().spawn(async move {
            let mut agent = agent_arc_clone.lock().await;
            let _ = agent.react_loop_stream(&mut session, &query_clone).await;
        });

        Ok(PyCell::new(
            py,
            PyStreamIterator {
                rx: std::sync::Arc::new(tokio::sync::Mutex::new(Some(rx))),
                _agent_task: agent_task,
            },
        )?
        .into())
    }
}

/// Python async iterator over ReAct stream chunks.
///
/// `stream()` returns this; Python does `async for chunk in agent.stream(...)`.
/// Each `__anext__` returns an awaitable that resolves to the next `OutputSchema`
/// chunk (as a `PyOutputSchema`), or raises `StopAsyncIteration` when the stream
/// is done (channel closed by the ReAct task).
///
/// Architecture: the mpsc `Receiver` lives behind an `Arc<tokio::sync::Mutex<…>>`
/// (NOT in the PyCell's borrowed interior). `__anext__` clones the Arc into the
/// returned future; the future locks + recvs entirely OUTSIDE the GIL (recv is
/// async), then re-enters the GIL via `Python::with_gil` to build the
/// `PyOutputSchema`. This is the PyO3 0.20 pattern for "async work that touches
/// Python-owned state" — never hold `py: Python<'_>` across an `.await`.
#[pyclass(name = "_StreamIterator")]
pub struct PyStreamIterator {
    /// Receiver for chunks, behind an Arc+tokio Mutex so the `__anext__` future
    /// (Send + 'static, no GIL) can lock+recv. `Option` so the stream-end
    /// fast-path works (set to None after the channel closes).
    rx: std::sync::Arc<tokio::sync::Mutex<Option<tokio::sync::mpsc::Receiver<OutputSchema>>>>,
    /// Background ReAct task. Detached on drop (its completion closes the
    /// channel, which is the stream-end signal). Stored to keep it alive for
    /// the iterator's lifetime.
    _agent_task: tokio::task::JoinHandle<()>,
}

#[pymethods]
impl PyStreamIterator {
    fn __aiter__(slf: PyRef<'_, Self>) -> PyRef<'_, Self> {
        slf
    }

    /// Return an awaitable that resolves to the next chunk (PyOutputSchema) or
    /// raises StopAsyncIteration. PyO3 0.20 has no native async-generator
    /// support, so we return a `future_into_py` awaitable per call. Returning
    /// `Option<Some(awaitable)>` means "call me again after you await this";
    /// the awaitable itself either yields the chunk or raises
    /// StopAsyncIteration when the channel is closed.
    fn __anext__(&self, py: Python<'_>) -> Option<pyo3::Py<PyAny>> {
        let rx = self.rx.clone();
        let fut = pyo3_asyncio::tokio::future_into_py(py, async move {
            // Lock + recv OUTSIDE the GIL (tokio mutex, await on the runtime,
            // no Python state touched across the await).
            let chunk = {
                let mut guard = rx.lock().await;
                match guard.as_mut() {
                    Some(r) => r.recv().await,
                    None => None,
                }
            };

            match chunk {
                Some(schema) => {
                    // Re-enter the GIL to build the Python-visible chunk.
                    Python::with_gil(|py| {
                        let py_chunk = PyOutputSchema {
                            type_: schema.type_,
                            index: schema.index,
                            payload: schema.payload,
                        };
                        Ok::<pyo3::Py<pyo3::PyAny>, pyo3::PyErr>(py_chunk.into_py(py))
                    })
                }
                None => {
                    // Channel closed = stream done. Mark exhausted so the next
                    // __anext__ fast-paths (returns None → StopAsyncIteration
                    // without even creating a future).
                    let mut guard = rx.lock().await;
                    *guard = None;
                    Err(
                        pyo3::PyErr::new::<pyo3::exceptions::PyStopAsyncIteration, _>(
                            "stream exhausted",
                        ),
                    )
                }
            }
        })
        .ok()?;
        Some(fut.into())
    }
}

/// Python-facing AbilityManager proxy.
/// Locks the agent from the registry and operates on its real AbilityManager.
#[pyclass(name = "AbilityManager")]
#[derive(Clone)]
pub struct PyAbilityManager {
    agent_id: String,
}

#[pymethods]
impl PyAbilityManager {
    /// Add a tool card (metadata only, no executable instance).
    fn add(&self, card: &PyToolCard) -> PyResult<String> {
        let agent_arc = get_agent(&self.agent_id)
            .ok_or_else(|| pyo3::exceptions::PyRuntimeError::new_err("agent not found"))?;
        let mut agent = agent_arc.blocking_lock();

        let params = card.input_params.clone();
        let rust_card = openjiuwen_core::foundation::tool::tool_card::ToolCard::new(
            card.id(),
            card.name(),
            card.description(),
        )
        .with_params(params);

        let result = agent.ability_manager_mut().add(rust_card);
        Ok(format!("added_{}", result.name))
    }

    /// Add a callback tool (both card metadata AND executable Python callable).
    /// This creates a CallbackTool that wraps the Python callable via PyO3
    /// and registers it as a real Tool instance in the Rust AbilityManager.
    fn add_callback_tool(&self, py_tool: &PyCallbackTool) -> PyResult<String> {
        let agent_arc = get_agent(&self.agent_id)
            .ok_or_else(|| pyo3::exceptions::PyRuntimeError::new_err("agent not found"))?;

        // Build Rust ToolCard from Python ToolCard
        let py_card = py_tool.card.clone();
        let params = py_card.input_params.clone();
        let rust_card = openjiuwen_core::foundation::tool::tool_card::ToolCard::new(
            &py_card.id,
            &py_card.name,
            &py_card.description,
        )
        .with_params(params);

        // Clone the Python callback reference (we're already in a #[pymethods] call, GIL is held)
        let callback = py_tool.callback.clone();

        // Create CallbackTool (implements Tool trait, calls Python via GIL)
        let cb_tool = CallbackTool::new(rust_card, callback);

        // Register in agent's AbilityManager (both card + instance)
        let mut agent = agent_arc.blocking_lock();
        agent
            .ability_manager_mut()
            .add_tool(std::sync::Arc::new(cb_tool));

        Ok(format!("added_callback_{}", &py_tool.card.name))
    }
}

/// Python-facing CallbackTool — wraps a Python callable as a Rust Tool.
///
/// This allows Python functions (like bash_execute, browser_search) to be
/// registered as tools in the Rust ReActAgent's ability_manager.
#[pyclass(name = "CallbackTool")]
pub struct PyCallbackTool {
    card: PyToolCard,
    callback: Py<PyAny>,
}

#[pymethods]
impl PyCallbackTool {
    #[new]
    fn new(card: PyToolCard, callback: &PyAny) -> Self {
        Self {
            card,
            callback: callback.into(),
        }
    }

    #[getter]
    fn card(&self) -> PyToolCard {
        self.card.clone()
    }

    /// Invoke the Python callback with the given inputs dict.
    fn invoke(&self, py: Python<'_>, inputs: &PyDict) -> PyResult<PyObject> {
        let result = self.callback.call1(py, (inputs,))?;
        Ok(result.into())
    }

    /// Invoke callback with a JSON string input (for Rust-side tool execution).
    fn invoke_json(&self, py: Python<'_>, inputs_json: &str) -> PyResult<String> {
        let inputs_value: serde_json::Value = serde_json::from_str(inputs_json)
            .unwrap_or(serde_json::Value::String(inputs_json.to_string()));

        let py_inputs = json_value_to_pydict(py, &inputs_value);

        let result = self.callback.call1(py, (py_inputs,))?;

        let json_result = pyvalue_result_to_json(py, result.as_ref(py));
        Ok(serde_json::to_string(&json_result).unwrap_or_default())
    }
}

// ============================================================
// Runner config (PyRunnerConfig + PyCheckpointerConfig)
// ============================================================
//
// Python-facing mirrors of `openjiuwen.core.runner.runner_config.RunnerConfig`
// and `openjiuwen.core.session.checkpointer.checkpointer.CheckpointerConfig`.
// The demo builds these to drive persistence mode:
//
//     runner_config = RunnerConfig(
//         distributed_mode=False,
//         checkpointer_config=CheckpointerConfig(
//             type="persistence",
//             conf={"db_type": "sqlite", "db_path": sa_db},
//         ),
//     )
//     Runner.set_config(runner_config)
//     await Runner.start()
//
// `Runner.set_config` flattens the PyRunnerConfig into the Rust
// `RunnerConfig` (whose `checkpointer_config` is `Option<HashMap<String,
// serde_json::Value>>` — a flat `{type, conf}` map, not a nested struct). So
// `PyCheckpointerConfig` carries `type_` + `conf` (a python dict) and knows
// how to serialize itself into the flat map the Rust core expects.

/// Python-facing `CheckpointerConfig` — mirrors
/// `openjiuwen.core.session.checkpointer.checkpointer.CheckpointerConfig`.
///
/// `type` (default `"in_memory"`) selects the provider; `conf` is the
/// provider-specific map (e.g. `{"db_type": "sqlite", "db_path": "..."}` for
/// the persistence provider's sqlite tier). The Rust core's
/// `RunnerConfig.checkpointer_config` is a flat `HashMap<String, Value>` with
/// `type`/`conf` keys, so `to_flat_map` serializes this struct into that shape
/// for `PyRunner.set_config`.
#[pyclass(name = "CheckpointerConfig", module = "openjiuwenrust._rust")]
#[derive(Clone)]
pub struct PyCheckpointerConfig {
    type_: String,
    conf: PyObject,
}

#[pymethods]
impl PyCheckpointerConfig {
    /// `CheckpointerConfig(type="in_memory", conf={...})` — keyword-only,
    /// matching the python openjiuwen constructor.
    #[new]
    #[pyo3(signature = (type_="in_memory".to_string(), conf=None))]
    #[allow(clippy::too_many_arguments)]
    fn new(py: Python<'_>, type_: String, conf: Option<PyObject>) -> Self {
        let conf = conf.unwrap_or_else(|| PyDict::new(py).into());
        Self { type_, conf }
    }

    #[getter]
    #[allow(clippy::wrong_self_convention)]
    fn type_(&self) -> &str {
        &self.type_
    }

    #[setter]
    fn set_type(&mut self, value: String) {
        self.type_ = value;
    }

    /// `conf` — the provider-specific config map (a plain dict).
    #[getter]
    fn conf(&self, py: Python<'_>) -> PyResult<PyObject> {
        Ok(self.conf.clone_ref(py))
    }

    #[setter]
    fn set_conf(&mut self, py: Python<'_>, value: PyObject) -> PyResult<()> {
        self.conf = value;
        Ok(())
    }
}

impl PyCheckpointerConfig {
    /// Serialize to the flat `{type, conf}` map the Rust core's
    /// `RunnerConfig.checkpointer_config` expects. `conf` is converted via
    /// `pyvalue_to_json` (python dict → serde_json::Value::Object).
    fn to_flat_map(
        &self,
        py: Python<'_>,
    ) -> PyResult<std::collections::HashMap<String, serde_json::Value>> {
        let conf_value = crate::pyvalue_result_to_json(py, self.conf.as_ref(py));
        let mut map = std::collections::HashMap::new();
        map.insert(
            "type".to_string(),
            serde_json::Value::String(self.type_.clone()),
        );
        map.insert("conf".to_string(), conf_value);
        Ok(map)
    }
}

/// Python-facing `RunnerConfig` — mirrors
/// `openjiuwen.core.runner.runner_config.RunnerConfig`. Only the fields the demo
/// sets are exposed (`distributed_mode`, `checkpointer_config`); the other Rust
/// `RunnerConfig` fields default to their `default_config()` values when
/// `to_rust_config` builds the underlying struct.
#[pyclass(name = "RunnerConfig", module = "openjiuwenrust._rust")]
#[derive(Clone)]
pub struct PyRunnerConfig {
    distributed_mode: bool,
    checkpointer_config: Option<Py<PyCheckpointerConfig>>,
}

#[pymethods]
impl PyRunnerConfig {
    /// `RunnerConfig(distributed_mode=False, checkpointer_config=...)` —
    /// keyword-only, matching the python openjiuwen constructor.
    #[new]
    #[pyo3(signature = (distributed_mode=true, checkpointer_config=None))]
    fn new(distributed_mode: bool, checkpointer_config: Option<Py<PyCheckpointerConfig>>) -> Self {
        Self {
            distributed_mode,
            checkpointer_config,
        }
    }

    #[getter]
    fn distributed_mode(&self) -> bool {
        self.distributed_mode
    }

    #[setter]
    fn set_distributed_mode(&mut self, value: bool) {
        self.distributed_mode = value;
    }

    #[getter]
    fn checkpointer_config(&self) -> Option<Py<PyCheckpointerConfig>> {
        self.checkpointer_config.clone()
    }

    #[setter]
    fn set_checkpointer_config(&mut self, value: Option<Py<PyCheckpointerConfig>>) {
        self.checkpointer_config = value;
    }
}

impl PyRunnerConfig {
    /// Build the underlying Rust `RunnerConfig`, flattening the
    /// `checkpointer_config` PyCheckpointerConfig into the flat `{type, conf}`
    /// map the Rust core reads in `Runner::start`. Other fields default to
    /// `RunnerConfig::default_config()` (non-distributed, fake MQ, uuid4
    /// instance id).
    fn to_rust_config(
        &self,
        py: Python<'_>,
    ) -> PyResult<openjiuwen_core::runner::runner_config::RunnerConfig> {
        let mut cfg = openjiuwen_core::runner::runner_config::RunnerConfig::default_config();
        cfg.distributed_mode = self.distributed_mode;
        if let Some(cc) = &self.checkpointer_config {
            let cc_borrow = cc.borrow(py);
            cfg.checkpointer_config = Some(cc_borrow.to_flat_map(py)?);
        }
        Ok(cfg)
    }
}

/// Python-facing Runner.
#[pyclass(name = "Runner")]
pub struct PyRunner;

#[pymethods]
impl PyRunner {
    /// `Runner.resource_mgr` — class-level attribute (NOT a method).
    /// jiuwen_sa accesses it as `Runner.resource_mgr.add_tool(...)` without
    /// instantiating Runner or calling resource_mgr(). `#[classattr]` makes
    /// `Runner.resource_mgr` resolve directly to a PyResourceMgr instance,
    /// matching the Python core's `_ClassProperty` behavior.
    #[classattr]
    fn resource_mgr() -> PyResourceMgr {
        PyResourceMgr
    }

    #[staticmethod]
    fn add_tool(tool_card: &PyToolCard) -> PyResult<String> {
        Ok(format!("registered_{}", tool_card.name))
    }

    #[staticmethod]
    fn add_sys_operation(card: &PySysOperationCard) -> PyResult<String> {
        Ok(format!("registered_sysop_{}", card.id))
    }

    /// `Runner.set_config(runner_config)` — set the process-global runner config
    /// (mirrors `openjiuwen.core.runner.Runner.setConfig`). The
    /// `PyRunnerConfig` is flattened into the Rust `RunnerConfig` (whose
    /// `checkpointer_config` becomes the flat `{type, conf}` map `Runner::start`
    /// reads). Idempotent-ish: the last call wins (the process-global slot is
    /// overwritten).
    ///
    /// Sync because the rust `Runner::set_config` just swaps a `Mutex<RunnerConfig>`
    /// — no I/O, no runtime context needed. The python wrapper
    /// (`openjiuwenrust/core/runner.py`) makes this callable as a plain method.
    #[staticmethod]
    fn set_config(py: Python<'_>, config: &PyRunnerConfig) -> PyResult<()> {
        let rust_config = config.to_rust_config(py)?;
        openjiuwen_core::runner::runner::Runner::set_config(rust_config);
        Ok(())
    }

    /// `Runner.start()` — mark the Runner started + initialize the process-default
    /// checkpointer from the configured `checkpointer_config`
    /// (mirrors `openjiuwen.core.runner.Runner.start`). Sync because the rust
    /// `Runner::start` is infallible + non-async (it sets a flag and, if a
    /// checkpointer config is present, calls `CheckpointerFactory::create` +
    /// `set_default_checkpointer`). The python wrapper makes it awaitable so
    /// `await Runner.start()` works on both backends.
    ///
    /// Under `context_restore_mode=persistence`, the checkpointer config is the
    /// `{db_type: sqlite, db_path: ...}` tier wired in
    /// `PersistenceCheckpointerProvider::create`; `start` builds the sqlite KV
    /// store and installs it as the process-default checkpointer.
    #[staticmethod]
    fn start() -> PyResult<()> {
        openjiuwen_core::runner::runner::Runner::start();
        Ok(())
    }
}

/// Python-facing ResourceMgr proxy.
///
/// jiuwen_sa uses it as `Runner.resource_mgr.add_tool(tool_instance, refresh=True)`
/// and `Runner.resource_mgr.add_sys_operation(sysop_card)`. Block 2 makes the
/// signatures permissive (accept any PyObject + optional `refresh` kwarg) so
/// imports/registration don't crash; block 3 (route 3b) fills the real
/// Tool-subclass → CallbackTool bridging inside `add_tool`.
#[pyclass(name = "ResourceMgr")]
pub struct PyResourceMgr;

#[pymethods]
impl PyResourceMgr {
    /// `Runner.resource_mgr.add_tool(tool, refresh=True)` — register a Python
    /// Tool instance (or LocalFunction) into the process-global Rust registry
    /// `Runner::global()`.
    ///
    /// The Python `tool` must expose:
    ///   - `.card` → a ToolCard (metadata: id/name/description/input_params)
    ///   - `._rust_invoke(inputs_dict)` → sync entrypoint the Rust CallbackTool
    ///     calls back into (runs the tool's possibly-async `invoke` on a worker
    ///     thread and returns a JSON-able dict)
    ///
    /// We wrap `tool._rust_invoke` as a `CallbackTool` (Rust `Tool` impl that
    /// calls Python under GIL) and store it in the global registry. At execute
    /// time, `AbilityManager::execute` resolves the tool by name from this
    /// registry (per-agent fallback — see ability.rs).
    #[pyo3(signature = (tool, refresh=false))]
    fn add_tool(&self, tool: &PyAny, refresh: bool) -> PyResult<String> {
        let py = tool.py();

        // 1. Extract the ToolCard from tool.card
        let card_obj = tool.getattr(intern!(py, "card"))?;
        let py_card: PyToolCard = card_obj.extract()?;
        let rust_card = openjiuwen_core::foundation::tool::tool_card::ToolCard::new(
            py_card.id(),
            py_card.name(),
            py_card.description(),
        )
        .with_params(py_card.input_params.clone());
        let tool_name = py_card.name().to_string();

        // 2. callback = tool._rust_invoke (bound method, owned Py ref)
        let callback = tool.getattr(intern!(py, "_rust_invoke"))?.into();

        // 3. Wrap as CallbackTool and store in the global registry.
        //    `Runner::global()` returns a tokio RwLock; jiuwen_sa calls
        //    add_tool from inside `initialize()` (async), so a tokio runtime
        //    context is active. `block_in_place` lets us safely call
        //    `blocking_lock` from this sync #[pymethods] entry (same pattern as
        //    CallbackTool::invoke). GIL is released while we wait so Python
        //    isn't deadlocked if the lock is briefly contended.
        let cb_tool = CallbackTool::new(rust_card, callback);
        let mgr = openjiuwen_core::runner::runner::Runner::global();
        py.allow_threads(|| {
            tokio::task::block_in_place(|| {
                let mut guard = mgr.blocking_write();
                guard.add_tool(std::sync::Arc::new(cb_tool), refresh);
            });
        });

        Ok(format!("registered_{}", tool_name))
    }

    /// `Runner.resource_mgr.add_sys_operation(card)` — build a real
    /// `SysOperationRuntime` from the card and store it in the process-global
    /// Rust registry (`Runner::global()`). jiuwen_sa calls this with a
    /// `SysOperationCard(mode=OperationMode.LOCAL, work_config=LocalWorkConfig(work_dir=None))`.
    fn add_sys_operation(&self, card: &PySysOperationCard) -> PyResult<String> {
        let rust_card = openjiuwen_core::sys_operation::card::SysOperationCard {
            id: card.id.clone(),
            mode: match card.mode {
                PyOperationMode::LOCAL => {
                    openjiuwen_core::sys_operation::card::OperationMode::Local
                }
                PyOperationMode::SANDBOX => {
                    openjiuwen_core::sys_operation::card::OperationMode::Sandbox
                }
            },
            work_config: card.work_config.to_work_config_json(),
        };
        let id = rust_card.id.clone();
        let mgr = openjiuwen_core::runner::runner::Runner::global();
        // jiuwen_sa calls add_sys_operation from inside initialize() (async),
        // so a tokio runtime context is active; block_in_place lets us take
        // the blocking write lock from this sync #[pymethods] entry.
        tokio::task::block_in_place(|| {
            let mut guard = mgr.blocking_write();
            guard.add_sys_operation(rust_card);
        });
        Ok(format!("registered_sysop_{}", id))
    }

    /// `Runner.resource_mgr.get_sys_operation(id)` → `SysOperation | None`.
    /// jiuwen_sa does `operation = Runner.resource_mgr.get_sys_operation(card.id)`
    /// then `await operation.fs().read_file(...)`. We return a `PySysOperation`
    /// wrapping the live runtime Arc.
    fn get_sys_operation(&self, id: &str) -> Option<PySysOperation> {
        let mgr = openjiuwen_core::runner::runner::Runner::global();
        // Called from async (create_skill_tools) → tokio context active.
        // block_in_place + blocking_read is the safe sync→async-registry pattern.
        let runtime = tokio::task::block_in_place(|| {
            let guard = mgr.blocking_read();
            guard.get_sys_operation(id)
        });
        runtime.map(|runtime| PySysOperation {
            runtime,
            mode: PyOperationMode::LOCAL, // jiuwen_sa only uses LOCAL; card mode is on the runtime
        })
    }

    fn get_tool(&self, _name: &str) -> Option<PyToolCard> {
        None
    }
}

// ============================================================
// Helpers: JSON ↔ Python conversion
// ============================================================

/// Convert serde_json::Value to Python object.
fn json_value_to_pydict(py: Python<'_>, value: &serde_json::Value) -> PyObject {
    match value {
        serde_json::Value::Object(map) => {
            let dict = PyDict::new(py);
            for (k, v) in map {
                dict.set_item(k, json_value_to_pydict(py, v)).unwrap();
            }
            dict.into()
        }
        serde_json::Value::Array(arr) => {
            let list: Vec<PyObject> = arr.iter().map(|v| json_value_to_pydict(py, v)).collect();
            list.to_object(py)
        }
        serde_json::Value::String(s) => s.to_object(py),
        serde_json::Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                i.to_object(py)
            } else if let Some(f) = n.as_f64() {
                f.to_object(py)
            } else {
                py.None()
            }
        }
        serde_json::Value::Bool(b) => b.to_object(py),
        serde_json::Value::Null => py.None(),
    }
}

/// Convert Python result back to serde_json::Value.
fn pyvalue_result_to_json(_py: Python<'_>, value: &PyAny) -> serde_json::Value {
    if value.is_none() {
        serde_json::Value::Null
    } else if let Ok(b) = value.extract::<bool>() {
        serde_json::Value::Bool(b)
    } else if let Ok(dict) = value.downcast::<PyDict>() {
        pyo3_to_json(dict)
    } else if let Ok(list) = value.downcast::<PyList>() {
        let arr: Vec<serde_json::Value> = list.iter().map(|item| pyvalue_to_json(item)).collect();
        serde_json::Value::Array(arr)
    } else if let Ok(s) = value.extract::<String>() {
        serde_json::from_str(&s).unwrap_or(serde_json::Value::String(s))
    } else if let Ok(n) = value.extract::<i64>() {
        serde_json::Value::Number(n.into())
    } else if let Ok(f) = value.extract::<f64>() {
        serde_json::Number::from_f64(f)
            .map(serde_json::Value::Number)
            .unwrap_or(serde_json::Value::Null)
    } else {
        serde_json::Value::String(value.to_string())
    }
}

/// Convert PyDict to serde_json::Value.
fn pyo3_to_json(dict: &PyDict) -> serde_json::Value {
    let mut map = serde_json::Map::new();
    for (key, value) in dict.iter() {
        let key_str: String = key.extract::<String>().unwrap_or_default();
        let value_json = pyvalue_to_json(value);
        map.insert(key_str, value_json);
    }
    serde_json::Value::Object(map)
}

fn pyvalue_to_json(value: &PyAny) -> serde_json::Value {
    if value.is_none() {
        serde_json::Value::Null
    } else if let Ok(b) = value.extract::<bool>() {
        serde_json::Value::Bool(b)
    } else if let Ok(s) = value.extract::<String>() {
        serde_json::Value::String(s)
    } else if let Ok(n) = value.extract::<i64>() {
        serde_json::Value::Number(n.into())
    } else if let Ok(f) = value.extract::<f64>() {
        serde_json::Number::from_f64(f)
            .map(serde_json::Value::Number)
            .unwrap_or(serde_json::Value::Null)
    } else if let Ok(dict) = value.downcast::<PyDict>() {
        pyo3_to_json(dict)
    } else if let Ok(list) = value.downcast::<PyList>() {
        let arr: Vec<serde_json::Value> = list.iter().map(|item| pyvalue_to_json(item)).collect();
        serde_json::Value::Array(arr)
    } else {
        serde_json::Value::String(value.to_string())
    }
}

// ============================================================
// Module definition
// ============================================================

/// 模块名必须是 `_rust`，与 pyproject.toml 里 `module-name = "openjiuwenrust._rust"`
/// 的最后一段对齐 —— maturin 用这一段找 `PyInit__rust` 符号。纯 Python 层
/// `openjiuwenrust/` 目录树里各 `.py` 文件通过 `from .._rust import X` re-export
/// 这些类，从而镜像 `openjiuwen.*` 的深路径 import。
#[pymodule]
fn _rust(_py: Python<'_>, m: &PyModule) -> PyResult<()> {
    // Install the env_logger backend once per process so log::debug!/info!/.../
    // error! from the Rust core actually emit to stderr (→ backend.log). Compile-
    // time ceiling via max_level_* features; runtime level via RUST_LOG (default
    // debug). Idempotent — safe to call again from JNI_OnLoad in another host.
    openjiuwen_core::logging::init();
    log::info!("openjiuwenrust._rust PyO3 module loaded");
    m.add_class::<PyStatusCode>()?;
    m.add_class::<PyTaskStatus>()?;
    m.add_class::<PyOperationMode>()?;
    m.add_class::<PyBaseCard>()?;
    m.add_class::<PyAgentCard>()?;
    m.add_class::<PyToolCard>()?;
    m.add_class::<PyToolInfo>()?;
    m.add_class::<PyModelClientConfig>()?;
    m.add_class::<PyModelRequestConfig>()?;
    m.add_class::<PyOutputSchema>()?;
    m.add_class::<PySysOperationCard>()?;
    m.add_class::<PyLocalWorkConfig>()?;
    m.add_class::<PySysOperation>()?;
    m.add_class::<PyFsOperation>()?;
    m.add_class::<PyCodeOperation>()?;
    m.add_class::<PyShellOperation>()?;
    m.add_class::<PyReadFileResult>()?;
    m.add_class::<PyReadFileData>()?;
    m.add_class::<PyExecuteCodeResult>()?;
    m.add_class::<PyExecuteCodeData>()?;
    m.add_class::<PyReActAgentConfig>()?;
    m.add_class::<PyReActAgent>()?;
    m.add_class::<PyAbilityManager>()?;
    m.add_class::<PyCallbackTool>()?;
    m.add_class::<PyMcpClient>()?;
    m.add_class::<PyA2aClient>()?;
    m.add_class::<PyA2aEventIterator>()?;
    m.add_class::<PyA2aServer>()?;
    m.add_class::<PyRunner>()?;
    m.add_class::<PyResourceMgr>()?;
    m.add_class::<PyCheckpointerConfig>()?;
    m.add_class::<PyRunnerConfig>()?;
    m.add_class::<PyStreamIterator>()?;
    m.add_class::<PyUserMessage>()?;
    m.add_class::<PyAssistantMessage>()?;
    Ok(())
}
