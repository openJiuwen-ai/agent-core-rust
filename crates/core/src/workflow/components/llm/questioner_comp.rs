//! Questioner component — Rust port of
//! `openjiuwen/core/workflow/components/llm/questioner_comp.py`
//! (v0.1.19, 888 lines).
//!
//! The questioner is the workflow's *信息收集* component: it asks the user for
//! the configured fields, suspends the graph at `session.interact`, and — on
//! resume — extracts the missing values from the new input with one LLM call
//! per round, up to `max_response` rounds.
//!
//! # Mapping
//!
//! | Python (questioner_comp.py) | Rust |
//! |---|---|
//! | constants `START_STR`/`END_STR`/`USER_INTERACT_STR`/`SUB_PLACEHOLDER_PATTERN`/`CONTINUE_ASK_STATEMENT_*`/`QUESTIONER_STATE_KEY` (27-36) | same-named `const`s |
//! | `QUESTIONER_SYSTEM_TEMPLATE_*` / `QUESTIONER_USER_TEMPLATE_*` (38-88) | same-named `const`s, byte-exact |
//! | `questioner_default_template` (91-101) | [`questioner_default_template`] |
//! | `ExecutionStatus` (104-107) | [`ExecutionStatus`] |
//! | `QuestionerEvent` (110-113) | [`QuestionerEvent`] |
//! | `ResponseType` (116-117) | [`ResponseType`] |
//! | `FieldInfo` + its `Literal` type (120-126) | [`FieldInfo`] + [`FieldType`] |
//! | `QuestionerConfig` (129-143) | [`QuestionerConfig`] |
//! | `QuestionerDefaultConfig` (146-152) | [`QuestionerDefaultConfig`] |
//! | `QuestionerInput` (155-157) | [`QuestionerInput`] + [`QuestionerQuery`] |
//! | `OutputCache` (160-163) | [`OutputCache`] |
//! | `QuestionerOutput` (166-169) | [`QuestionerOutput`] |
//! | `QuestionerState` + `QuestionerStartState`/`InteractState`/`EndState` (172-251) | [`QuestionerState`] (one struct, status-driven `handle_event`) |
//! | `QuestionerUtils` (254-377) | free functions ([`format_template`], [`format_continue_ask_question`], [`format_questioner_output`], [`validate_inputs`], [`is_valid_value`], [`validate_and_convert_type`]) |
//! | `QuestionerDirectReplyHandler` (380-741) | [`QuestionerDirectReplyHandler`] |
//! | `QuestionerExecutable` (744-878) | [`QuestionerExecutable`] |
//! | `QuestionerComponent` (881-888) | [`QuestionerComponent`] |
//!
//! Python `workflow/__init__.py:41-44,108-110` exports exactly
//! `QuestionerComponent` / `QuestionerConfig` / `FieldInfo` at the package
//! root; the other types are reached through this module, as upstream.
//!
//! # Divergences from the Python source
//!
//! - **Interaction reaches the graph as an interrupt; the resume is the gap.**
//!   The handler calls `session.interact` through [`NodeSessionApi::interact`],
//!   whose `Interrupt` variant is rendered to a `BaseError`
//!   (`node_session_api.rs:79-110`, the `GraphInterrupt` kept as `cause`); the
//!   `ComponentExecutable` boundary calls `GraphError::from`, which walks that
//!   cause chain and lifts the signal back onto `GraphError::Interrupt`
//!   (`graph/error.rs`), so the component suspends the graph exactly as
//!   Python's `except GraphInterrupt: raise` does. What is still missing is the
//!   **resume** half: `InMemoryCheckpointer::pre_workflow_execute` does not yet
//!   route an `InteractiveInput` back into the node's interaction queue (Java
//!   `processInteractiveInputs`), so the workflow-level `INPUT_REQUIRED` flow
//!   does not round-trip and the interaction e2e tests
//!   (`test_questioner_comp.py`: repeat-ask, state-reset-on-second-invocation,
//!   `test_loop_with_questioner`) are not ported yet. The state machine,
//!   extraction, continue-ask and type-conversion logic they exercise is
//!   covered by unit tests here, and [`QuestionerExecutable`]'s interact call
//!   site is covered by one test asserting the `COMP_SESSION_INTERACT_ERROR`
//!   code.
//! - **`context` is an opaque `Option<&Value>`** (as in every C29+ component):
//!   `_get_latest_chat_history`'s `context.get_context_window(...)` branch is
//!   unreachable, so the history is always the fallback `[UserMessage(query)]`
//!   and `_write_*_message_to_context` are no-ops over an opaque context.
//!   `test_workflow.py:1771-1812` (`test_questioner_writes_to_context`) has no
//!   analogue.
//! - **One state struct instead of four classes**: upstream dispatches on the
//!   `QuestionerState` subclass, and the subclass ≡ `ExecutionStatus` invariant
//!   holds by construction (`from_state` always stamps the class's status), so
//!   [`QuestionerState::handle_event`] dispatches on `status` and reproduces
//!   all nine transition entries (see `handle_event`'s table). A base
//!   `QuestionerState` (status `START`) is the only upstream shape that is not
//!   a subclass, and its base-class `handle_event` agrees with the `START` row.
//! - **Config validation runs one step earlier**: upstream validates in
//!   `QuestionerExecutable.__init__`, so `QuestionerComponent.to_executable()`
//!   is where a bad config raises. [`QuestionerComponent::new`] validates
//!   eagerly and returns `Result` (the `LoopComponent::new` precedent, C32.2);
//!   the free [`validate_config`] carries the same three checks for callers
//!   holding a bare executable.
//! - **`cause=` is dropped** (the `build_error_with_cause` seam is only used by
//!   the session layer), and the `ComponentQuestioner*` error builders all go
//!   through `build_error_with_kv(status, "", [("error_msg", …)])`.
//! - **`QuestionerExecutable::_state` has no reader upstream** (written by
//!   `invoke` and by the uncalled `_handle_questioner_direct_reply`), so the
//!   port keeps only the session round-trip; `_state` itself is not a field.
//!   Relatedly, `QuestionerState.user_response` is never *assigned* in the
//!   live path (questioner_comp.py:457/466 write the `OutputCache`, not the
//!   state), so it always serializes as `""`; the field is kept as upstream.
//! - **Dead upstream members are not ported**: `TEMPLATE_NAME` (no reader),
//!   `WORKFLOW_CHAT_HISTORY` (no reader in this file),
//!   `_handle_questioner_direct_reply` (no caller — `_safe` is the live one),
//!   `COMPONENT_QUESTIONER_STATE_INIT_FAILED` (no producer; the status code
//!   itself still exists in `common/exception.rs`). `QuestionerState.is_fresh_state`
//!   is ported but unused (no reader upstream either; kept for parity).
//! - **`json.loads(..., strict=False)`** tolerates raw control characters
//!   inside strings; `serde_json` does not, so such a response lands in the
//!   "JSON parse failed → `{}`" branch instead of parsing.
//! - **`int(str)` / `float(str)`**: Python accepts `"+25"`, `"1_000"` and
//!   surrounding whitespace; the port trims and uses Rust's `str::parse`, which
//!   accepts `"+25"` but not `"1_000"` (an underscore literal is Python-only).
//! - **Key order**: `serde_json::Map` is `IndexMap`-backed (the workspace
//!   enables `serde_json`'s `preserve_order`), so every produced dict keeps
//!   insertion order exactly as Python's `dict` does.
//! - **Persisted state shape**: `QuestionerState.serialize()` is JSON, so
//!   `status` is the string `"start"`/`"user_interact"`/`"end"` (upstream's
//!   `model_dump()` keeps the `Enum` member). [`QuestionerState::deserialize`]
//!   accepts the string form (and ignores an unknown status, where pydantic
//!   would raise a `ValidationError`).
//! - **`QuestionerComponent::to_executable()` memoizes** its executable (as in
//!   `llm_comp.rs` / `intent_detection_comp.rs`), so the lazily created model
//!   survives across `to_executable()` calls where upstream builds a fresh
//!   `QuestionerExecutable` each time.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use tokio::sync::OnceCell;

use crate::common::exception::{build_error_with_kv, BaseError, StatusCode};
use crate::common::user_config;
use crate::graph::executable::Executable;
use crate::models::message::BaseMessage;
use crate::models::model::Model;
use crate::models::model_request_config::{ModelClientConfig, ModelRequestConfig};
use crate::models::prompt::PromptTemplate;
use crate::session::node_session_api::NodeSessionApi;
use crate::workflow::components::base::ComponentConfig;
use crate::workflow::components::component::{ComponentComposable, ComponentExecutable};
use crate::workflow::components::llm::intent_detection_comp::AcceptLanguage;
use crate::workflow::components::llm::llm_comp::{
    py_truthy, python_json_dumps, python_repr, python_str,
};

// ---- module constants (questioner_comp.py:27-36) ----

/// `START_STR` (questioner_comp.py:27).
const START_STR: &str = "start";
/// `END_STR` (questioner_comp.py:28).
const END_STR: &str = "end";
/// `USER_INTERACT_STR` (questioner_comp.py:29).
const USER_INTERACT_STR: &str = "user_interact";
/// `SUB_PLACEHOLDER_PATTERN` (questioner_comp.py:31) — `{{name}}` placeholders.
const SUB_PLACEHOLDER_PATTERN: &str = r"\{\{([^}]*)\}\}";
/// `CONTINUE_ASK_STATEMENT_ZH` (questioner_comp.py:32).
const CONTINUE_ASK_STATEMENT_ZH: &str = "请您提供{non_extracted_key_fields_names}相关的信息";
/// `CONTINUE_ASK_STATEMENT_EN` (questioner_comp.py:33).
const CONTINUE_ASK_STATEMENT_EN: &str =
    "Please provide information related to: {non_extracted_key_fields_names}";
/// `QUESTIONER_STATE_KEY` (questioner_comp.py:35) — the comp-state key the
/// executable round-trips through the session.
const QUESTIONER_STATE_KEY: &str = "questioner_state";

// ---- prompt templates (questioner_comp.py:38-88) ----

/// `QUESTIONER_SYSTEM_TEMPLATE_ZH` (questioner_comp.py:38) — 信息收集系统提示词
const QUESTIONER_SYSTEM_TEMPLATE_ZH: &str = r#"你是一个信息收集助手，你需要根据指定的参数收集用户的信息，然后提交到系统。
请注意：不要使用任何工具、不用理会问题的具体含义，并保证你的输出仅有 JSON 格式的结果数据。
请严格遵循如下规则：
  1. 让我们一步一步思考。
  2. 用户输入中没有提及的参数提取为 null，并直接向询问用户没有明确提供的参数。
  3. 通过用户提供的对话历史以及当前输入中提取 {{required_name}}，不要追问任何其他信息。
  4. 参数收集完成后，将收集到的信息通过 JSON 的方式展示给用户。

## Specified Parameters
{{required_params_list}}

## Constraints
{{extra_info}}

## Examples
{{example}}
"#;

/// `QUESTIONER_USER_TEMPLATE_ZH` (questioner_comp.py:53) — 对话历史模板（中文）
const QUESTIONER_USER_TEMPLATE_ZH: &str = r#"对话历史
{{dialogue_history}}

请充分考虑以上对话历史及用户输入，正确提取最符合约束要求的 JSON 格式参数。
"#;

/// `QUESTIONER_SYSTEM_TEMPLATE_EN` (questioner_comp.py:62) — the same, `en`
const QUESTIONER_SYSTEM_TEMPLATE_EN: &str = r#"You are an information collection assistant. You need to collect user information based on the specified parameters and submit it to the system.
Please note: Do not use any tools, do not consider the specific meaning of the questions, and ensure your output contains only JSON-formatted result data.
Strictly follow these rules:
  1. Let's think step by step.
  2. Parameters not mentioned in user input should be extracted as null, and directly ask the user for parameters not explicitly provided.
  3. Extract {{required_name}} from the conversation history and current user input. Do not ask for any other information.
  4. After parameter collection is complete, display the collected information in JSON format.

## Specified Parameters
{{required_params_list}}

## Constraints
{{extra_info}}

## Examples
{{example}}
"#;

/// `QUESTIONER_USER_TEMPLATE_EN` (questioner_comp.py:77) — the same, `en`
const QUESTIONER_USER_TEMPLATE_EN: &str = r#"Conversation History
{{dialogue_history}}

Please fully consider the above conversation history and user input, and correctly extract the JSON-formatted parameters that best meet the constraints.
"#;

/// Python `questioner_default_template(accept_language)` (questioner_comp.py:91-101):
/// the system + user prompt pair for the language.
pub fn questioner_default_template(language: AcceptLanguage) -> Vec<BaseMessage> {
    match language {
        AcceptLanguage::En => vec![
            system_message(QUESTIONER_SYSTEM_TEMPLATE_EN),
            user_message(QUESTIONER_USER_TEMPLATE_EN),
        ],
        AcceptLanguage::Zh => vec![
            system_message(QUESTIONER_SYSTEM_TEMPLATE_ZH),
            user_message(QUESTIONER_USER_TEMPLATE_ZH),
        ],
    }
}

/// `SystemMessage(content=…)` as a [`BaseMessage`].
fn system_message(content: &str) -> BaseMessage {
    base_message("system", Value::String(content.to_string()))
}

/// `UserMessage(content=…)` as a [`BaseMessage`].
fn user_message(content: &str) -> BaseMessage {
    base_message("user", Value::String(content.to_string()))
}

/// `UserMessage(role="user", content=<any>)` — the port of the explicit-role
/// construction `_get_latest_chat_history` uses (`content` may be a list).
fn user_message_with_content(content: Value) -> BaseMessage {
    base_message("user", content)
}

/// The `BaseMessage` shape `models/prompt.rs` builds from (only `role` and
/// `content` are ever set by this file).
fn base_message(role: &str, content: Value) -> BaseMessage {
    BaseMessage {
        role: role.to_string(),
        content,
        name: None,
        tool_call_id: None,
        tool_calls: None,
        reasoning_content: None,
        metadata: None,
    }
}

// ---- error builders (the `build_error(COMPONENT_QUESTIONER_*, error_msg=…)` family) ----

/// `build_error(COMPONENT_QUESTIONER_INPUT_PARAM_ERROR, error_msg=…)`
/// (questioner_comp.py:313-318).
fn questioner_input_param_error(message: &str) -> BaseError {
    build_error_with_kv(
        StatusCode::ComponentQuestionerInputParamError,
        "",
        &[("error_msg", json!(message))],
    )
}

/// `build_error(COMPONENT_QUESTIONER_CONFIG_ERROR, error_msg=…)`
/// (questioner_comp.py:770-796).
fn questioner_config_error(message: &str) -> BaseError {
    build_error_with_kv(
        StatusCode::ComponentQuestionerConfigError,
        "",
        &[("error_msg", json!(message))],
    )
}

/// `build_error(COMPONENT_QUESTIONER_INPUT_INVALID, error_msg=…)`
/// (questioner_comp.py:451-454, 485-488).
fn questioner_input_invalid(message: &str) -> BaseError {
    build_error_with_kv(
        StatusCode::ComponentQuestionerInputInvalid,
        "",
        &[("error_msg", json!(message))],
    )
}

/// `build_error(COMPONENT_QUESTIONER_RUNTIME_ERROR, error_msg=…)`
/// (questioner_comp.py:696-699).
fn questioner_runtime_error(message: &str) -> BaseError {
    build_error_with_kv(
        StatusCode::ComponentQuestionerRuntimeError,
        "",
        &[("error_msg", json!(message))],
    )
}

/// `build_error(COMPONENT_QUESTIONER_INVOKE_CALL_FAILED, error_msg=…)`
/// (questioner_comp.py:573-577, 798-804, 813-818).
fn questioner_invoke_call_failed(message: &str) -> BaseError {
    build_error_with_kv(
        StatusCode::ComponentQuestionerInvokeCallFailed,
        "",
        &[("error_msg", json!(message))],
    )
}

/// `build_error(COMPONENT_QUESTIONER_EXECUTION_PROCESS_ERROR, error_msg=…)`
/// (questioner_comp.py:604-607).
fn questioner_execution_process_error(message: &str) -> BaseError {
    build_error_with_kv(
        StatusCode::ComponentQuestionerExecutionProcessError,
        "",
        &[("error_msg", json!(message))],
    )
}

// ---- enums (questioner_comp.py:104-117) ----

/// Python `ExecutionStatus(Enum)` (questioner_comp.py:104-107) — the value is
/// the raw string (`start` / `user_interact` / `end`; `snake_case` is what
/// renders `UserInteract` as `user_interact`, not `lowercase`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExecutionStatus {
    /// `START = "start"`.
    #[default]
    Start,
    /// `USER_INTERACT = "user_interact"` — the graph is suspended on input.
    UserInteract,
    /// `END = "end"`.
    End,
}

impl ExecutionStatus {
    /// `"start"` / `"user_interact"` / `"end"`.
    pub fn as_str(&self) -> &'static str {
        match self {
            ExecutionStatus::Start => START_STR,
            ExecutionStatus::UserInteract => USER_INTERACT_STR,
            ExecutionStatus::End => END_STR,
        }
    }

    /// The lenient read used by [`QuestionerState::deserialize`]: pydantic
    /// accepts only the three literal strings (an unknown one raises
    /// `ValidationError`); here an unknown value falls back to the caller's
    /// default and the remaining fields are kept (module divergences).
    fn from_value(value: &Value) -> Option<Self> {
        match value {
            Value::String(text) => match text.as_str() {
                START_STR => Some(ExecutionStatus::Start),
                USER_INTERACT_STR => Some(ExecutionStatus::UserInteract),
                END_STR => Some(ExecutionStatus::End),
                _ => None,
            },
            _ => None,
        }
    }
}

/// Python `QuestionerEvent(Enum)` (questioner_comp.py:110-113) — same three
/// strings, a distinct type upstream.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuestionerEvent {
    /// `START_EVENT = "start"`.
    StartEvent,
    /// `END_EVENT = "end"`.
    EndEvent,
    /// `USER_INTERACT_EVENT = "user_interact"`.
    UserInteractEvent,
}

impl QuestionerEvent {
    /// `"start"` / `"end"` / `"user_interact"`.
    pub fn as_str(&self) -> &'static str {
        match self {
            QuestionerEvent::StartEvent => START_STR,
            QuestionerEvent::EndEvent => END_STR,
            QuestionerEvent::UserInteractEvent => USER_INTERACT_STR,
        }
    }

    /// Python `QuestionerEvent(state.status.value)` (questioner_comp.py:179) —
    /// the event whose string is the status's string.
    pub fn from_status(status: ExecutionStatus) -> Self {
        match status {
            ExecutionStatus::Start => QuestionerEvent::StartEvent,
            ExecutionStatus::UserInteract => QuestionerEvent::UserInteractEvent,
            ExecutionStatus::End => QuestionerEvent::EndEvent,
        }
    }
}

/// Python `ResponseType(Enum)` (questioner_comp.py:116-117) — one member.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResponseType {
    /// `ReplyDirectly = "reply_directly"`.
    #[default]
    ReplyDirectly,
}

impl ResponseType {
    /// Every member's value, in declaration order — Python
    /// `[member.value for member in ResponseType]` (questioner_comp.py:789).
    pub const ALL: [ResponseType; 1] = [ResponseType::ReplyDirectly];

    /// `"reply_directly"`.
    pub fn as_str(&self) -> &'static str {
        match self {
            ResponseType::ReplyDirectly => "reply_directly",
        }
    }
}

/// Python's `Literal["string", "integer", "number", "boolean"]`
/// (questioner_comp.py:122) — an open string upstream (the `else` arm of
/// `validate_and_convert_type` treats anything else as a string). The closed
/// Rust enum makes the unknown arm unrepresentable.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FieldType {
    /// `"string"` — the upstream default.
    #[default]
    String,
    /// `"integer"`.
    Integer,
    /// `"number"`.
    Number,
    /// `"boolean"`.
    Boolean,
}

impl FieldType {
    /// `"string"` / `"integer"` / `"number"` / `"boolean"`.
    pub fn as_str(&self) -> &'static str {
        match self {
            FieldType::String => "string",
            FieldType::Integer => "integer",
            FieldType::Number => "number",
            FieldType::Boolean => "boolean",
        }
    }
}

// ---- FieldInfo (questioner_comp.py:120-126) ----

/// Python `FieldInfo(BaseModel)` (questioner_comp.py:120) — one collected
/// field. `field_name`/`description` are required upstream (no defaults).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FieldInfo {
    /// `field_name` — the output key and the `field_type` lookup key.
    pub field_name: String,
    /// `description` — the prompt's parameter line, and the display name when
    /// `cn_field_name` is empty.
    pub description: String,
    /// `type: Literal[...] = "string"` — `field_type` in Rust (`type` is a
    /// keyword); the serde name stays `type`.
    #[serde(rename = "type", default)]
    pub field_type: FieldType,
    /// `cn_field_name = ""` — the trimmed continue-ask display name.
    #[serde(default)]
    pub cn_field_name: String,
    /// `required = False` — whether the continue-ask loop waits for it.
    #[serde(default)]
    pub required: bool,
    /// `default_value: Any = ""` — merged into the output when truthy and not
    /// yet extracted.
    #[serde(default = "empty_string_value")]
    pub default_value: Value,
}

/// `Any = Field(default="")` / `Union[str, dict] = Field(default="")`.
fn empty_string_value() -> Value {
    Value::String(String::new())
}

impl FieldInfo {
    /// `FieldInfo(field_name=…, description=…)` — the two required fields.
    pub fn new(field_name: &str, description: &str) -> Self {
        Self {
            field_name: field_name.to_string(),
            description: description.to_string(),
            field_type: FieldType::default(),
            cn_field_name: String::new(),
            required: false,
            default_value: empty_string_value(),
        }
    }

    /// `type=` (the Rust-unfriendly pydantic field name).
    pub fn with_type(mut self, field_type: FieldType) -> Self {
        self.field_type = field_type;
        self
    }

    /// `cn_field_name=`.
    pub fn with_cn_field_name(mut self, cn_field_name: &str) -> Self {
        self.cn_field_name = cn_field_name.to_string();
        self
    }

    /// `required=`.
    pub fn with_required(mut self, required: bool) -> Self {
        self.required = required;
        self
    }

    /// `default_value=`.
    pub fn with_default_value(mut self, default_value: Value) -> Self {
        self.default_value = default_value;
        self
    }
}

// ---- QuestionerConfig / QuestionerDefaultConfig (questioner_comp.py:129-152) ----

/// Python `QuestionerConfig(ComponentConfig)` (questioner_comp.py:129) — the
/// dataclass's `ComponentConfig` inheritance as composition (the
/// `IntentDetectionCompConfig` shape).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct QuestionerConfig {
    /// Python's `ComponentConfig` base fields.
    #[serde(flatten)]
    pub base: ComponentConfig,
    /// `model_id` — the resource-manager lookup key, when set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_id: Option<String>,
    /// `model_client_config`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_client_config: Option<ModelClientConfig>,
    /// `model_config`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_config: Option<ModelRequestConfig>,
    /// `response_type = ResponseType.ReplyDirectly.value` — a bare `str`
    /// upstream, validated at construction.
    #[serde(default = "default_response_type")]
    pub response_type: String,
    /// `question_content = ""` — a static question (skips extraction).
    #[serde(default)]
    pub question_content: String,
    /// `extract_fields_from_response = True`.
    #[serde(default = "default_true")]
    pub extract_fields_from_response: bool,
    /// `field_names = []`.
    #[serde(default)]
    pub field_names: Vec<FieldInfo>,
    /// `max_response = 3`.
    #[serde(default = "default_max_response")]
    pub max_response: i64,
    /// `with_chat_history = False`.
    #[serde(default)]
    pub with_chat_history: bool,
    /// `chat_history_max_rounds = 5`.
    #[serde(default = "default_chat_history_max_rounds")]
    pub chat_history_max_rounds: i64,
    /// `extra_prompt_for_fields_extraction = ""` — the `{{extra_info}}` slot.
    #[serde(default)]
    pub extra_prompt_for_fields_extraction: String,
    /// `example_content = ""` — the `{{example}}` slot (a string here, unlike
    /// the intent component's list).
    #[serde(default)]
    pub example_content: String,
    /// `accept_language = 'zh'`.
    #[serde(default)]
    pub accept_language: AcceptLanguage,
}

/// `ResponseType.ReplyDirectly.value`.
fn default_response_type() -> String {
    ResponseType::ReplyDirectly.as_str().to_string()
}

/// `bool = field(default=True)`.
fn default_true() -> bool {
    true
}

/// `max_response: int = field(default=3)`.
fn default_max_response() -> i64 {
    3
}

/// `chat_history_max_rounds: int = field(default=5)`.
fn default_chat_history_max_rounds() -> i64 {
    5
}

impl Default for QuestionerConfig {
    /// The dataclass field defaults.
    fn default() -> Self {
        Self {
            base: ComponentConfig::default(),
            model_id: None,
            model_client_config: None,
            model_config: None,
            response_type: default_response_type(),
            question_content: String::new(),
            extract_fields_from_response: default_true(),
            field_names: Vec::new(),
            max_response: default_max_response(),
            with_chat_history: false,
            chat_history_max_rounds: default_chat_history_max_rounds(),
            extra_prompt_for_fields_extraction: String::new(),
            example_content: String::new(),
            accept_language: AcceptLanguage::default(),
        }
    }
}

/// Python `QuestionerDefaultConfig` (questioner_comp.py:146) — the language's
/// prompt pair, wrapped into the [`PromptTemplate`] the executable formats.
#[derive(Clone, Debug)]
pub struct QuestionerDefaultConfig {
    /// `prompt_template` — `questioner_default_template(accept_language)`.
    pub prompt_template: Vec<BaseMessage>,
}

impl Default for QuestionerDefaultConfig {
    /// `QuestionerDefaultConfig()` — `default_factory=list`.
    fn default() -> Self {
        Self {
            prompt_template: Vec::new(),
        }
    }
}

impl QuestionerDefaultConfig {
    /// `QuestionerDefaultConfig.from_language(accept_language)`
    /// (questioner_comp.py:149-151).
    pub fn from_language(language: AcceptLanguage) -> Self {
        Self {
            prompt_template: questioner_default_template(language),
        }
    }
}

// ---- QuestionerInput (questioner_comp.py:155-157) ----

/// Python `Union[str, dict, None]` for `query` (questioner_comp.py:157) — the
/// three accepted shapes, `None` included (`{"query": null}` is valid).
#[derive(Clone, Debug, PartialEq)]
pub enum QuestionerQuery {
    /// `str`.
    Text(String),
    /// `dict`.
    Object(Map<String, Value>),
    /// `None`.
    Null,
}

impl QuestionerQuery {
    /// `questioner_input.query or ""` (questioner_comp.py:418) — the falsy
    /// values are `""`, `None` and `{}`.
    pub fn or_empty(&self) -> Value {
        match self {
            QuestionerQuery::Text(text) if text.is_empty() => empty_string_value(),
            QuestionerQuery::Text(text) => Value::String(text.clone()),
            QuestionerQuery::Object(map) if map.is_empty() => empty_string_value(),
            QuestionerQuery::Object(map) => Value::Object(map.clone()),
            QuestionerQuery::Null => empty_string_value(),
        }
    }
}

/// Python `QuestionerInput(BaseModel)` (questioner_comp.py:155) with
/// `extra='allow'`: `query: Union[str, dict, None] = ""` plus any extra keys
/// (which feed `format_template`'s `{{…}}` slots via
/// `model_dump(exclude={'query'})`).
#[derive(Clone, Debug, PartialEq)]
pub struct QuestionerInput {
    /// `query` — defaulted to `""` when absent.
    pub query: QuestionerQuery,
    /// The `extra='allow'` keys — insertion order, as Python's `dict` keeps.
    pub extra: Map<String, Value>,
}

impl QuestionerInput {
    /// Python `QuestionerInput.model_validate(inputs)`. `Err` carries
    /// `ExceptionUtils.format_validation_error`'s text — pydantic reports both
    /// union arms for a wrong scalar type, on two lines (probed against
    /// pydantic v2.13.4; upstream's `extra='allow'` means no extra key fails).
    pub fn model_validate(value: &Value) -> Result<Self, String> {
        let Value::Object(map) = value else {
            return Err(
                ": Input should be a valid dictionary or instance of QuestionerInput".to_string(),
            );
        };
        let query = match map.get("query") {
            None => QuestionerQuery::Text(String::new()),
            Some(Value::String(text)) => QuestionerQuery::Text(text.clone()),
            Some(Value::Object(object)) => QuestionerQuery::Object(object.clone()),
            Some(Value::Null) => QuestionerQuery::Null,
            Some(_) => {
                return Err(
                    "query.str: Input should be a valid string\nquery.dict[any,any]: Input should be a valid dictionary"
                        .to_string(),
                )
            }
        };
        let extra = map
            .iter()
            .filter(|(key, _)| key.as_str() != "query")
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect();
        Ok(Self { query, extra })
    }

    /// Python `model_dump(exclude={'query'})` (questioner_comp.py:421) — the
    /// `extra='allow'` keys that fill `question_content`'s placeholders.
    pub fn model_dump_without_query(&self) -> Map<String, Value> {
        self.extra.clone()
    }
}

// ---- OutputCache / QuestionerOutput (questioner_comp.py:160-169) ----

/// Python `OutputCache(BaseModel)` (questioner_comp.py:160) — the per-invoke
/// scratch value the utils fill and format.
#[derive(Clone, Debug, PartialEq)]
pub struct OutputCache {
    /// `user_response: Union[str, dict] = ""`.
    pub user_response: Value,
    /// `question: str = ""`.
    pub question: String,
    /// `key_fields: dict = {}` — the extracted/defaulted fields.
    pub key_fields: Map<String, Value>,
}

impl Default for OutputCache {
    /// `OutputCache()` — dataclass defaults.
    fn default() -> Self {
        Self {
            user_response: empty_string_value(),
            question: String::new(),
            key_fields: Map::new(),
        }
    }
}

impl OutputCache {
    /// `OutputCache()` (questioner_comp.py:419).
    pub fn new() -> Self {
        Self::default()
    }

    /// `OutputCache(question=…, user_response=…)` (questioner_comp.py:459).
    pub fn with_question_response(question: &str, user_response: Value) -> Self {
        Self {
            user_response,
            question: question.to_string(),
            key_fields: Map::new(),
        }
    }
}

/// Python `QuestionerOutput(BaseModel)` (questioner_comp.py:166) with
/// `extra='allow'`: the two named fields plus every extracted key.
#[derive(Clone, Debug, PartialEq)]
pub struct QuestionerOutput {
    /// `user_response: Union[str, dict] = ""`.
    pub user_response: Value,
    /// `question: str = ""`.
    pub question: String,
    /// The `extra='allow'` keys (`QuestionerOutput(**key_fields)`).
    pub extra: Map<String, Value>,
}

impl Default for QuestionerOutput {
    /// The two field defaults, no extras.
    fn default() -> Self {
        Self {
            user_response: empty_string_value(),
            question: String::new(),
            extra: Map::new(),
        }
    }
}

impl QuestionerOutput {
    /// Python `model_dump(exclude_defaults=True)`: the named fields only when
    /// they differ from their defaults, plus every extra (questioner_comp.py:293-297,
    /// 347-351).
    pub fn model_dump_exclude_defaults(&self) -> Value {
        let defaults = Self::default();
        let mut map = Map::new();
        if self.user_response != defaults.user_response {
            map.insert("user_response".to_string(), self.user_response.clone());
        }
        if self.question != defaults.question {
            map.insert("question".to_string(), json!(self.question));
        }
        for (key, value) in &self.extra {
            map.insert(key.clone(), value.clone());
        }
        Value::Object(map)
    }
}

// ---- QuestionerState (questioner_comp.py:172-251) ----

/// Python `QuestionerState(BaseModel)` (questioner_comp.py:172) — the
/// serializable state, and (in lieu of the four upstream classes) the state
/// machine itself: `kind ≡ status` holds by construction upstream, so
/// [`Self::handle_event`] dispatches on `status` alone.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct QuestionerState {
    /// `response_num: int = 0` — the number of interact rounds so far.
    #[serde(default)]
    pub response_num: i64,
    /// `user_response: Union[str, dict] = ""` — the latest human feedback.
    #[serde(default = "empty_string_value")]
    pub user_response: Value,
    /// `question: str = ""` — the question the graph suspended on.
    #[serde(default)]
    pub question: String,
    /// `extracted_key_fields: Dict[str, Any] = {}` — everything collected so
    /// far (survives the continue-ask rounds).
    #[serde(default)]
    pub extracted_key_fields: Map<String, Value>,
    /// `status: ExecutionStatus = START`.
    #[serde(default)]
    pub status: ExecutionStatus,
}

impl Default for QuestionerState {
    /// `QuestionerState()` (questioner_comp.py:250, 836) — the fresh state.
    fn default() -> Self {
        Self {
            response_num: 0,
            user_response: empty_string_value(),
            question: String::new(),
            extracted_key_fields: Map::new(),
            status: ExecutionStatus::Start,
        }
    }
}

impl QuestionerState {
    /// `QuestionerState.deserialize(raw_state)` (questioner_comp.py:178-180):
    /// `model_validate` followed by `handle_event(QuestionerEvent(status))`.
    /// The event is the status's own string, so the transition only normalises
    /// the shape (upstream: the subclass matching the deserialized status).
    pub fn deserialize(raw_state: &Value) -> Self {
        let Value::Object(map) = raw_state else {
            return Self::default();
        };
        let status = map
            .get("status")
            .and_then(ExecutionStatus::from_value)
            .unwrap_or_default();
        let state = Self {
            response_num: map.get("response_num").and_then(Value::as_i64).unwrap_or(0),
            user_response: map
                .get("user_response")
                .cloned()
                .unwrap_or_else(empty_string_value),
            question: map
                .get("question")
                .and_then(Value::as_str)
                .map(str::to_string)
                .unwrap_or_default(),
            extracted_key_fields: map
                .get("extracted_key_fields")
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default(),
            status,
        };
        state.handle_event(QuestionerEvent::from_status(status))
    }

    /// `QuestionerState.serialize()` → `model_dump()` (questioner_comp.py:182-183).
    pub fn serialize(&self) -> Value {
        // A struct of `Serialize` fields never fails; `Value::Null` is the
        // unreachable fallback (the `to_value` seam is infallible by shape).
        serde_json::to_value(self).unwrap_or(Value::Null)
    }

    /// The whole transition table (`QuestionerState.handle_event` and the three
    /// subclass overrides, questioner_comp.py:185-232), dispatched on `status`
    /// instead of on the receiver's class:
    ///
    /// | status | `START_EVENT` | `USER_INTERACT_EVENT` | `END_EVENT` |
    /// |---|---|---|---|
    /// | `START` | self | → `USER_INTERACT` | → `END` |
    /// | `USER_INTERACT` | self | self | → `END` |
    /// | `END` | fresh `QuestionerState()` | self | self |
    ///
    /// (`START`'s row is `QuestionerStartState.handle_event`; the `END` row's
    /// `START_EVENT` arm is `QuestionerEndState`'s
    /// `QuestionerState().handle_event(event)`, i.e. a fresh default state.)
    pub fn handle_event(self, event: QuestionerEvent) -> Self {
        match (self.status, event) {
            (ExecutionStatus::Start, QuestionerEvent::UserInteractEvent) => Self {
                status: ExecutionStatus::UserInteract,
                ..self
            },
            (ExecutionStatus::Start, QuestionerEvent::EndEvent) => Self {
                status: ExecutionStatus::End,
                ..self
            },
            (ExecutionStatus::UserInteract, QuestionerEvent::EndEvent) => Self {
                status: ExecutionStatus::End,
                ..self
            },
            (ExecutionStatus::End, QuestionerEvent::StartEvent) => Self::default(),
            // The remaining five entries are all "return self": a `Start`+`START`
            // (the subclass arm), the whole `USER_INTERACT` row bar `END_EVENT`,
            // and `END` + `USER_INTERACT`/`END`.
            (_, _) => self,
        }
    }

    /// `is_undergoing_interaction()` (questioner_comp.py:196-197).
    pub fn is_undergoing_interaction(&self) -> bool {
        self.status == ExecutionStatus::UserInteract
    }

    /// `is_fresh_state()` (questioner_comp.py:199-200) — ported for parity;
    /// upstream has no reader either (`#[allow(dead_code)]`).
    #[allow(dead_code)]
    pub fn is_fresh_state(&self) -> bool {
        self.status == ExecutionStatus::Start && self.response_num == 0
    }
}

// ---- QuestionerUtils (questioner_comp.py:254-377) — free functions ----

/// `r'\{\{([^}]*)\}\}'` (questioner_comp.py:31).
fn sub_placeholder_regex() -> &'static Regex {
    static PATTERN: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    PATTERN.get_or_init(|| Regex::new(SUB_PLACEHOLDER_PATTERN).expect("valid placeholder regex"))
}

/// `str(value)` for a `Value` in a template slot: containers go through
/// Python's `repr` (`{'a': 1}`), scalars through `str` (questioner_comp.py:257,
/// `str(user_fields.get(key))`).
fn python_value_str(value: &Value) -> String {
    match value {
        Value::Array(_) | Value::Object(_) => python_repr(value),
        _ => python_str(value),
    }
}

/// `QuestionerUtils.format_template(template, user_fields)`
/// (questioner_comp.py:256-265): every `{{key}}` becomes `str(user_fields.get(key))`
/// — a missing key renders as `"None"`, *not* left in place (this is
/// `re.sub`, unlike `PromptTemplate::format`). The upstream
/// `except (KeyError, TypeError, AttributeError): return ""` arm is
/// unreachable here (no `__getattr__` on a `Map` lookup).
pub fn format_template(template: &str, user_fields: &Map<String, Value>) -> String {
    sub_placeholder_regex()
        .replace_all(template, |captures: &regex::Captures| {
            let key = captures.get(1).map(|m| m.as_str()).unwrap_or_default();
            match user_fields.get(key) {
                Some(value) => python_value_str(value),
                // `user_fields.get(key)` → `None` → `str(None)`.
                None => "None".to_string(),
            }
        })
        .into_owned()
}

/// `QuestionerUtils.format_continue_ask_question(non_extracted, accept_language)`
/// (questioner_comp.py:267-277): the display names (`cn_field_name or
/// description`) joined by `", "`, then substituted into the language's
/// statement **verbatim** (`str.format` here, not the `{{…}}` regex).
pub fn format_continue_ask_question(
    non_extracted_key_fields: &[FieldInfo],
    accept_language: AcceptLanguage,
) -> String {
    let names: Vec<String> = non_extracted_key_fields
        .iter()
        .map(|param| {
            if param.cn_field_name.is_empty() {
                param.description.clone()
            } else {
                param.cn_field_name.clone()
            }
        })
        .collect();
    let result = names.join(", ");
    let template = match accept_language {
        AcceptLanguage::En => CONTINUE_ASK_STATEMENT_EN,
        AcceptLanguage::Zh => CONTINUE_ASK_STATEMENT_ZH,
    };
    template.replace("{non_extracted_key_fields_names}", &result)
}

/// `QuestionerUtils.format_questioner_output(output_cache)`
/// (questioner_comp.py:279-284): `QuestionerOutput(**key_fields)` — where a
/// `question`/`user_response` *field name* would land on the named field —
/// then the cache's two values overwrite them, then
/// `model_dump(exclude_defaults=True)`.
pub fn format_questioner_output(output_cache: &OutputCache) -> Value {
    let mut output = QuestionerOutput::default();
    for (key, value) in &output_cache.key_fields {
        match key.as_str() {
            "user_response" => output.user_response = value.clone(),
            "question" => {
                output.question = value.as_str().map(str::to_string).unwrap_or_else(|| {
                    // `QuestionerOutput(question=<non-str>)` would raise in
                    // pydantic; the port reads `str()` (the C34.3 precedent).
                    python_value_str(value)
                })
            }
            _ => {
                output.extra.insert(key.clone(), value.clone());
            }
        }
    }
    output.user_response = output_cache.user_response.clone();
    output.question = output_cache.question.clone();
    output.model_dump_exclude_defaults()
}

/// `QuestionerUtils.validate_inputs(inputs)` (questioner_comp.py:306-318) —
/// the pydantic text behind `COMPONENT_QUESTIONER_INPUT_PARAM_ERROR`.
pub fn validate_inputs(inputs: &Value) -> Result<QuestionerInput, BaseError> {
    QuestionerInput::model_validate(inputs).map_err(|error| questioner_input_param_error(&error))
}

/// `QuestionerUtils.is_valid_value(input_value)` (questioner_comp.py:320-328) —
/// `None`, the three empty containers, and the case-insensitive strings
/// `"null"`/`"none"` are rejected; every other type is valid.
pub fn is_valid_value(input_value: &Value) -> bool {
    match input_value {
        Value::Null => false,
        Value::String(text) => {
            if text.is_empty() {
                return false;
            }
            let value = text.trim().to_lowercase();
            value != "null" && value != "none"
        }
        Value::Object(map) => !map.is_empty(),
        Value::Array(items) => !items.is_empty(),
        _ => true,
    }
}

/// `QuestionerUtils.validate_and_convert_type(value, expected_type)`
/// (questioner_comp.py:330-377): `Some(converted)` when the value converts to
/// `expected_type`, `None` when it does not. The upstream `(converted,
/// is_valid)` pair has no `(Some(_), false)` arm — every failure is
/// `(None, false)` and every success `(Some(_), true)` — so it collapses to
/// `Option`.
pub fn validate_and_convert_type(value: &Value, expected_type: FieldType) -> Option<Value> {
    if value.is_null() {
        return None;
    }
    match expected_type {
        // `str(value)` — always succeeds.
        FieldType::String => Some(Value::String(python_value_str(value))),
        FieldType::Integer => match value {
            // `isinstance(value, bool)` is rejected before the int arm.
            Value::Bool(_) => None,
            Value::Number(number) => {
                if let Some(integer) = number.as_i64() {
                    Some(json!(integer))
                } else if let Some(integer) = number.as_u64() {
                    Some(json!(integer))
                } else {
                    let float = number.as_f64()?;
                    // Only whole floats convert (`value == int(value)`).
                    if float.is_finite() && float == float.trunc() {
                        Some(json!(float as i64))
                    } else {
                        None
                    }
                }
            }
            Value::String(text) => text.trim().parse::<i64>().ok().map(|v| json!(v)),
            _ => None,
        },
        FieldType::Number => match value {
            Value::Bool(_) => None,
            Value::Number(number) => number.as_f64().map(|v| json!(v)),
            Value::String(text) => text.trim().parse::<f64>().ok().map(|v| json!(v)),
            _ => None,
        },
        FieldType::Boolean => match value {
            Value::Bool(flag) => Some(json!(flag)),
            Value::String(text) => match text.trim().to_lowercase().as_str() {
                "true" => Some(json!(true)),
                "false" => Some(json!(false)),
                _ => None,
            },
            _ => None,
        },
    }
}

// ---- QuestionerDirectReplyHandler (questioner_comp.py:380-741) ----

/// Python `QuestionerDirectReplyHandler` (questioner_comp.py:380) — the state
/// machine, parameterised by the config/model/prompt the executable installs
/// through the builder chain. One instance per `invoke` (the executable builds
/// it inside `_handle_questioner_direct_reply_safe`).
pub struct QuestionerDirectReplyHandler {
    /// Python `_config = None` until `config(…)`.
    config: Option<QuestionerConfig>,
    /// Python `_model = None` until `model(…)` (and `None` while the LLM is
    /// uninitialised).
    model: Option<Arc<Model>>,
    /// Python `_state = None` until `state(…)`.
    state: Option<QuestionerState>,
    /// Python `_prompt = None` until `prompt(…)`.
    prompt: Option<PromptTemplate>,
    /// Python `_query = ""` — the current user input, or the latest feedback.
    query: Value,
}

impl Default for QuestionerDirectReplyHandler {
    /// `QuestionerDirectReplyHandler.__init__` (questioner_comp.py:381-386).
    fn default() -> Self {
        Self {
            config: None,
            model: None,
            state: None,
            prompt: None,
            query: empty_string_value(),
        }
    }
}

impl QuestionerDirectReplyHandler {
    /// `QuestionerDirectReplyHandler()`.
    pub fn new() -> Self {
        Self::default()
    }

    /// `config(config)` (questioner_comp.py:388-390).
    pub fn config(mut self, config: QuestionerConfig) -> Self {
        self.config = Some(config);
        self
    }

    /// `model(model)` (questioner_comp.py:392-394).
    pub fn model(mut self, model: Option<Arc<Model>>) -> Self {
        self.model = model;
        self
    }

    /// `state(state)` (questioner_comp.py:396-398).
    pub fn state(mut self, state: QuestionerState) -> Self {
        self.state = Some(state);
        self
    }

    /// `prompt(prompt)` (questioner_comp.py:404-406).
    pub fn prompt(mut self, prompt: PromptTemplate) -> Self {
        self.prompt = Some(prompt);
        self
    }

    /// `get_state()` (questioner_comp.py:400-401).
    pub fn get_state(&self) -> QuestionerState {
        self.state.clone().unwrap_or_default()
    }

    /// The `_config` the handler was built with (no accessor upstream; the
    /// builder is the only writer).
    fn config_ref(&self) -> Option<&QuestionerConfig> {
        self.config.as_ref()
    }

    /// `handle(inputs, session, context)` (questioner_comp.py:408-414) — the
    /// status dispatch. (Upstream's trailing `return dict()` is unreachable
    /// here: `ExecutionStatus` is exhaustive.)
    pub async fn handle(
        &mut self,
        inputs: &Value,
        session: &NodeSessionApi,
        ctx: Option<&Value>,
    ) -> Result<Value, BaseError> {
        let status = self.get_state().status;
        match status {
            ExecutionStatus::Start => self.handle_start_state(inputs, session, ctx).await,
            ExecutionStatus::UserInteract => {
                self.handle_user_interact_state(inputs, session, ctx).await
            }
            ExecutionStatus::End => Ok(self.handle_end_state()),
        }
    }

    /// `_handle_start_state(inputs, session, context)`
    /// (questioner_comp.py:416-453).
    async fn handle_start_state(
        &mut self,
        inputs: &Value,
        _session: &NodeSessionApi,
        ctx: Option<&Value>,
    ) -> Result<Value, BaseError> {
        let questioner_input = validate_inputs(inputs)?;
        let mut output = OutputCache::new();
        self.query = questioner_input.query.or_empty();
        self.write_user_message_to_context(&self.query, ctx);
        let chat_history = self.get_latest_chat_history(ctx);

        if self.is_set_question_content() {
            let user_fields = questioner_input.model_dump_without_query();
            let question_content = self
                .config_ref()
                .map(|config| config.question_content.clone())
                .unwrap_or_default();
            output.question = format_template(&question_content, &user_fields);
            self.update_questioner_states_question(&output.question);
            self.apply_event(QuestionerEvent::UserInteractEvent);
            self.write_assistant_message_to_context(&Value::String(output.question.clone()), ctx);
            return Ok(format_questioner_output(&output));
        }

        if self.need_extract_fields() {
            let is_continue_ask = self
                .extract_from_chat_history(&chat_history, &mut output)
                .await?;
            let event = if is_continue_ask {
                QuestionerEvent::UserInteractEvent
            } else {
                QuestionerEvent::EndEvent
            };
            if is_continue_ask {
                self.update_questioner_states_question(&output.question);
                self.write_assistant_message_to_context(
                    &Value::String(output.question.clone()),
                    ctx,
                );
            } else {
                self.write_assistant_message_to_context(
                    &Value::String(python_json_dumps(&Value::Object(output.key_fields.clone()))),
                    ctx,
                );
            }
            self.apply_event(event);
            return Ok(format_questioner_output(&output));
        }

        Err(questioner_input_invalid(
            "question_content is empty and no extractable fields are configured",
        ))
    }

    /// `_handle_user_interact_state(inputs, session, context)`
    /// (questioner_comp.py:455-488).
    async fn handle_user_interact_state(
        &mut self,
        _inputs: &Value,
        session: &NodeSessionApi,
        ctx: Option<&Value>,
    ) -> Result<Value, BaseError> {
        self.get_latest_human_feedback(session)?;
        let state = self.get_state();
        let mut output = OutputCache::with_question_response(&state.question, self.query.clone());
        self.write_user_message_to_context(&self.query, ctx);
        let chat_history = self.get_latest_chat_history(ctx);
        let user_response = chat_history
            .last()
            .map(|message| message.content.clone())
            .unwrap_or_else(empty_string_value);

        if self.is_set_question_content() && !self.need_extract_fields() {
            output.user_response = user_response;
            self.apply_event(QuestionerEvent::EndEvent);
            return Ok(format_questioner_output(&output));
        }

        if self.need_extract_fields() {
            let is_continue_ask = self
                .extract_from_chat_history(&chat_history, &mut output)
                .await?;
            let event = if is_continue_ask {
                QuestionerEvent::UserInteractEvent
            } else {
                QuestionerEvent::EndEvent
            };
            if is_continue_ask {
                self.update_questioner_states_question(&output.question);
                self.write_assistant_message_to_context(
                    &Value::String(output.question.clone()),
                    ctx,
                );
            } else {
                self.write_assistant_message_to_context(
                    &Value::String(python_json_dumps(&Value::Object(output.key_fields.clone()))),
                    ctx,
                );
            }
            self.apply_event(event);
            return Ok(format_questioner_output(&output));
        }

        Err(questioner_input_invalid(
            "question_content is empty and no extractable fields are configured",
        ))
    }

    /// `_handle_end_state(inputs, session, context)` (questioner_comp.py:490-495).
    fn handle_end_state(&self) -> Value {
        let state = self.get_state();
        let mut output = QuestionerOutput::default();
        for (key, value) in &state.extracted_key_fields {
            output.extra.insert(key.clone(), value.clone());
        }
        output.user_response = state.user_response;
        output.question = state.question;
        output.model_dump_exclude_defaults()
    }

    /// `_is_set_question_content()` (questioner_comp.py:497-498) — an empty
    /// `question_content` is unset.
    fn is_set_question_content(&self) -> bool {
        self.config_ref()
            .map(|config| !config.question_content.is_empty())
            .unwrap_or(false)
    }

    /// `_need_extract_fields()` (questioner_comp.py:500-502) — extraction is on
    /// and some configured field is not yet in `extracted_key_fields`.
    fn need_extract_fields(&self) -> bool {
        let state = self.get_state();
        self.config_ref()
            .map(|config| {
                config.extract_fields_from_response
                    && config.field_names.len() > state.extracted_key_fields.len()
            })
            .unwrap_or(false)
    }

    /// The shared body of `_initial_extract_from_chat_history` and
    /// `_repeat_extract_from_chat_history` (questioner_comp.py:504-517 — the
    /// two upstream bodies are identical; the port keeps one function).
    async fn extract_from_chat_history(
        &mut self,
        chat_history: &[BaseMessage],
        output: &mut OutputCache,
    ) -> Result<bool, BaseError> {
        self.invoke_llm_and_parse_result(chat_history, output)
            .await?;
        self.update_param_default_value(output);
        self.update_state_of_key_fields(output.key_fields.clone());
        self.check_if_continue_ask(output)
    }

    /// `_get_latest_chat_history(context)` (questioner_comp.py:519-532) — the
    /// context-window branch is unreachable over an opaque context
    /// (module divergences), so the history is always the fallback user
    /// message. The upstream trailing guard (`result[-1].role in
    /// ["assistant"]`) is kept: an empty result takes the fallback too.
    fn get_latest_chat_history(&self, _ctx: Option<&Value>) -> Vec<BaseMessage> {
        let mut result: Vec<BaseMessage> = Vec::new();
        if result
            .last()
            .map(|message| message.role == "assistant")
            .unwrap_or(true)
        {
            // `content = self._query`; a dict is wrapped in a list so the
            // content stays `Union[str, List[Union[str, Dict]]]`.
            let content = match &self.query {
                Value::Object(_) => Value::Array(vec![self.query.clone()]),
                other => other.clone(),
            };
            result.push(user_message_with_content(content));
        }
        result
    }

    /// `_build_llm_inputs(chat_history)` (questioner_comp.py:534-537).
    fn build_llm_inputs(
        &self,
        chat_history: &[BaseMessage],
    ) -> Result<Vec<BaseMessage>, BaseError> {
        let prompt_template_input = self.create_prompt_template_keywords(chat_history);
        let prompt = self.prompt.clone().unwrap_or_default();
        Ok(prompt
            .format(Some(&Value::Object(prompt_template_input)))?
            .to_messages())
    }

    /// `_create_prompt_template_keywords(chat_history)`
    /// (questioner_comp.py:539-555) — the five `{{…}}` slots.
    fn create_prompt_template_keywords(&self, chat_history: &[BaseMessage]) -> Map<String, Value> {
        let mut params_list: Vec<String> = Vec::new();
        let mut required_name_list: Vec<String> = Vec::new();
        if let Some(config) = self.config_ref() {
            for param in &config.field_names {
                params_list.push(format!("{}: {}", param.field_name, param.description));
                if param.required {
                    required_name_list.push(if param.cn_field_name.is_empty() {
                        param.description.clone()
                    } else {
                        param.cn_field_name.clone()
                    });
                }
            }
        }
        let (required_name_str, dialogue_history_str) = match self
            .config_ref()
            .map(|config| config.accept_language)
            .unwrap_or_default()
        {
            AcceptLanguage::En => (
                format!(
                    "{} ({} required field(s))",
                    required_name_list.join(", "),
                    required_name_list.len()
                ),
                chat_history
                    .iter()
                    .map(|message| {
                        format!("{}: {}", message.role, python_value_str(&message.content))
                    })
                    .collect::<Vec<_>>()
                    .join("\n"),
            ),
            AcceptLanguage::Zh => (
                format!(
                    "{}{}个必要信息",
                    required_name_list.join("、"),
                    required_name_list.len()
                ),
                chat_history
                    .iter()
                    .map(|message| {
                        format!("{}：{}", message.role, python_value_str(&message.content))
                    })
                    .collect::<Vec<_>>()
                    .join("\n"),
            ),
        };
        let mut keywords = Map::new();
        keywords.insert("required_name".to_string(), json!(required_name_str));
        keywords.insert(
            "required_params_list".to_string(),
            json!(params_list.join("\n")),
        );
        keywords.insert(
            "extra_info".to_string(),
            json!(self
                .config_ref()
                .map(|config| config.extra_prompt_for_fields_extraction.clone())
                .unwrap_or_default()),
        );
        keywords.insert(
            "example".to_string(),
            json!(self
                .config_ref()
                .map(|config| config.example_content.clone())
                .unwrap_or_default()),
        );
        keywords.insert("dialogue_history".to_string(), json!(dialogue_history_str));
        keywords
    }

    /// `_invoke_llm_for_extraction(llm_inputs)` (questioner_comp.py:557-614) —
    /// the LLM call plus the fenced-JSON clean-up. A non-dict parse result is
    /// `COMPONENT_QUESTIONER_EXECUTION_PROCESS_ERROR`; a json error returns an
    /// empty dict (the caller then sees "nothing extracted").
    async fn invoke_llm_for_extraction(
        &self,
        llm_inputs: &[BaseMessage],
    ) -> Result<Map<String, Value>, BaseError> {
        log::info!(
            target: "openjiuwen::workflow",
            "Questioner LLM extraction started (component_type_str=QuestionerComponent, has_inputs={}, input_count={}, sensitive_mode={})",
            !llm_inputs.is_empty(),
            llm_inputs.len(),
            user_config::is_sensitive()
        );

        let Some(model) = self.model.as_ref() else {
            // `self._model.invoke` on `None` raises `AttributeError` inside the
            // upstream `try`, i.e. the same error as an invoke failure.
            return Err(questioner_invoke_call_failed(
                "failed to invoke llm for extraction",
            ));
        };
        let answer = match model.invoke_default(llm_inputs, None).await {
            Ok(answer) => answer,
            Err(_) => {
                return Err(questioner_invoke_call_failed(
                    "failed to invoke llm for extraction",
                ))
            }
        };
        let response = answer.content_str();

        log::info!(
            target: "openjiuwen::workflow",
            "Questioner LLM extraction completed (component_type_str=QuestionerComponent, has_response={}, response_length={}, sensitive_mode={})",
            !response.is_empty(),
            response.chars().count(),
            user_config::is_sensitive()
        );

        let cleaned = clean_json_fences(&response);
        let parsed: Value = match serde_json::from_str(&cleaned) {
            Ok(parsed) => parsed,
            Err(_) => {
                log::error!(
                    target: "openjiuwen::workflow",
                    "Questioner JSON parse failed (component_type_str=QuestionerComponent, error=\"Failed to parse JSON from LLM response\")"
                );
                return Ok(Map::new());
            }
        };
        let Value::Object(result) = parsed else {
            return Err(questioner_execution_process_error(
                "failed to parse json from llm response",
            ));
        };
        let result = result
            .into_iter()
            .filter(|(_, value)| is_valid_value(value))
            .collect();
        Ok(self.validate_and_convert_fields(result))
    }

    /// `_validate_and_convert_fields(extracted_result)`
    /// (questioner_comp.py:616-654): each extracted value is converted to its
    /// declared `field_type` (`"string"` for an unknown field name); values
    /// that fail conversion are dropped with a warning (treated as not
    /// extracted). No error path upstream.
    fn validate_and_convert_fields(
        &self,
        extracted_result: Map<String, Value>,
    ) -> Map<String, Value> {
        let field_type_map: HashMap<&str, FieldType> = self
            .config_ref()
            .map(|config| {
                config
                    .field_names
                    .iter()
                    .map(|field| (field.field_name.as_str(), field.field_type))
                    .collect()
            })
            .unwrap_or_default();
        let mut validated_result = Map::new();
        for (field_name, value) in extracted_result {
            let expected_type = field_type_map
                .get(field_name.as_str())
                .copied()
                .unwrap_or_default();
            match validate_and_convert_type(&value, expected_type) {
                Some(converted) => {
                    validated_result.insert(field_name, converted);
                }
                None => {
                    log::warn!(
                        target: "openjiuwen::workflow",
                        "Questioner field validation failed (component_type_str=QuestionerComponent, field_name={}, value={}, expected_type={})",
                        field_name,
                        if user_config::is_sensitive() { "None".to_string() } else { python_value_str(&value) },
                        expected_type.as_str()
                    );
                }
            }
        }
        validated_result
    }

    /// `_filter_non_extracted_key_fields()` (questioner_comp.py:656-662) — the
    /// *required* fields still missing from the state.
    fn filter_non_extracted_key_fields(&self) -> Vec<FieldInfo> {
        let state = self.get_state();
        self.config_ref()
            .map(|config| {
                config
                    .field_names
                    .iter()
                    .filter(|item| {
                        item.required && !state.extracted_key_fields.contains_key(&item.field_name)
                    })
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }

    /// `_update_state_of_key_fields(key_fields)` (questioner_comp.py:664-667) —
    /// only truthy values enter the state.
    fn update_state_of_key_fields(&mut self, key_fields: Map<String, Value>) {
        let mut state = self.get_state();
        for (key, value) in key_fields {
            if py_truthy(&value) {
                state.extracted_key_fields.insert(key, value);
            }
        }
        self.state = Some(state);
    }

    /// `_update_param_default_value(output)` (questioner_comp.py:669-676) — the
    /// truthy defaults of the not-yet-extracted fields, read against the state
    /// *before* this round's extracted fields are merged in (the upstream call
    /// order).
    fn update_param_default_value(&self, output: &mut OutputCache) {
        let state = self.get_state();
        let Some(config) = self.config_ref() else {
            return;
        };
        for param in &config.field_names {
            if py_truthy(&param.default_value)
                && !state.extracted_key_fields.contains_key(&param.field_name)
            {
                output
                    .key_fields
                    .insert(param.field_name.clone(), param.default_value.clone());
            }
        }
    }

    /// `_exceed_max_response()` (questioner_comp.py:681-682).
    fn exceed_max_response(&self) -> bool {
        let state = self.get_state();
        self.config_ref()
            .map(|config| state.response_num >= config.max_response)
            .unwrap_or(false)
    }

    /// `_check_if_continue_ask(output)` (questioner_comp.py:684-702): some
    /// required field is missing → ask again (unless `max_response` is
    /// reached, which is `COMPONENT_QUESTIONER_RUNTIME_ERROR`); otherwise the
    /// state's collected fields are merged into the output.
    fn check_if_continue_ask(&self, output: &mut OutputCache) -> Result<bool, BaseError> {
        let mut is_continue_ask = false;
        let non_extracted_key_fields = self.filter_non_extracted_key_fields();
        if !non_extracted_key_fields.is_empty() {
            if !self.exceed_max_response() {
                output.question = format_continue_ask_question(
                    &non_extracted_key_fields,
                    self.config_ref()
                        .map(|config| config.accept_language)
                        .unwrap_or_default(),
                );
                is_continue_ask = true;
            } else {
                return Err(questioner_runtime_error(
                    " max_response reached before all required fields were extracted",
                ));
            }
        }
        if is_continue_ask {
            output.key_fields.clear();
        } else {
            let state = self.get_state();
            for (key, value) in state.extracted_key_fields {
                output.key_fields.insert(key, value);
            }
        }
        Ok(is_continue_ask)
    }

    /// `_invoke_llm_and_parse_result(chat_history, output)`
    /// (questioner_comp.py:704-710).
    async fn invoke_llm_and_parse_result(
        &mut self,
        chat_history: &[BaseMessage],
        output: &mut OutputCache,
    ) -> Result<(), BaseError> {
        let llm_inputs = self.build_llm_inputs(chat_history)?;
        let extracted_key_fields = self.invoke_llm_for_extraction(&llm_inputs).await?;
        for (key, value) in &extracted_key_fields {
            if py_truthy(value) {
                output.key_fields.insert(key.clone(), value.clone());
            }
        }
        self.update_state_of_key_fields(extracted_key_fields);
        Ok(())
    }

    /// `_get_latest_human_feedback(session)` (questioner_comp.py:712-716): the
    /// per-round `session.interact` calls — one per round so far plus this
    /// round's, so the last queued input wins ("keep the last question, in
    /// case of no feedback"). This is the call the graph cannot suspend on
    /// (module divergences).
    fn get_latest_human_feedback(&mut self, session: &NodeSessionApi) -> Result<(), BaseError> {
        let state = self.get_state();
        for _ in 0..(state.response_num + 1) {
            let question = Value::String(self.get_state().question);
            self.query = session
                .interact(question)
                .map_err(|error| BaseError::from(&error))?;
        }
        self.increment_state_of_response_num();
        Ok(())
    }

    /// `_increment_state_of_response_num()` (questioner_comp.py:678-679).
    fn increment_state_of_response_num(&mut self) {
        let mut state = self.get_state();
        state.response_num += 1;
        self.state = Some(state);
    }

    /// `self._state = self._state.handle_event(event)`
    /// (questioner_comp.py:185-232) — the state machine's single write point.
    fn apply_event(&mut self, event: QuestionerEvent) {
        let state = self.get_state();
        self.state = Some(state.handle_event(event));
    }

    /// `_update_questioner_states_question(question)` (questioner_comp.py:718-719).
    fn update_questioner_states_question(&mut self, question: &str) {
        let mut state = self.get_state();
        state.question = question.to_string();
        self.state = Some(state);
    }

    /// `_write_user_message_to_context(content, context)`
    /// (questioner_comp.py:721-730) — a no-op over the opaque context (module
    /// divergences); upstream's two guards (`context is None`, `not
    /// with_chat_history`) plus the `UserMessage` + `context.add_messages`
    /// write have no `Value`-shaped counterpart.
    fn write_user_message_to_context(&self, _content: &Value, _ctx: Option<&Value>) {}

    /// `_write_assistant_message_to_context(content, context)`
    /// (questioner_comp.py:732-741) — the same no-op.
    fn write_assistant_message_to_context(&self, _content: &Value, _ctx: Option<&Value>) {}
}

/// The two fence patterns of `_invoke_llm_for_extraction`
/// (questioner_comp.py:587-588), applied to the stripped response with
/// `re.IGNORECASE`. Each is a `|` of two alternatives (a leading
/// ```` ```json ```` and a trailing ```` ``` ````).
fn clean_json_fences(response: &str) -> String {
    let backtick = json_fence_backtick_regex();
    let single_quote = json_fence_single_quote_regex();
    let stripped = response.trim();
    single_quote
        .replace_all(&backtick.replace_all(stripped, ""), "")
        .into_owned()
}

/// `r'^\s*```json\s*|\s*```\s*$'` with `re.IGNORECASE`.
fn json_fence_backtick_regex() -> &'static Regex {
    static PATTERN: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    PATTERN.get_or_init(|| {
        Regex::new(r"(?i)^\s*```json\s*|\s*```\s*$").expect("valid json fence regex")
    })
}

/// `r"^\s*'''json\s*|\s*'''\s*$"` with `re.IGNORECASE`.
fn json_fence_single_quote_regex() -> &'static Regex {
    static PATTERN: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    PATTERN.get_or_init(|| {
        Regex::new(r"(?i)^\s*'''json\s*|\s*'''\s*$").expect("valid json fence regex")
    })
}

// ---- config validation (questioner_comp.py:752-796) ----

/// `QuestionerExecutable._validate_max_response_num_config(max_response_num)`
/// (questioner_comp.py:769-775).
pub fn validate_max_response_num_config(max_response_num: i64) -> Result<(), BaseError> {
    if max_response_num <= 0 {
        return Err(questioner_config_error(
            "max response must be greater than 0",
        ));
    }
    Ok(())
}

/// `QuestionerExecutable._validate_extract_key_fields_config(if_extract,
/// extract_key_fields)` (questioner_comp.py:777-787).
pub fn validate_extract_key_fields_config(
    if_extract: bool,
    extract_key_fields: &[FieldInfo],
) -> Result<(), BaseError> {
    if if_extract && extract_key_fields.is_empty() {
        return Err(questioner_config_error(
            "extracted key fields cannot be empty",
        ));
    }
    for item in extract_key_fields {
        if item.field_name.is_empty() {
            return Err(questioner_config_error(
                "extracted key field name cannot be empty",
            ));
        }
    }
    Ok(())
}

/// `QuestionerExecutable._validate_response_type_config(response_type)`
/// (questioner_comp.py:789-795).
pub fn validate_response_type_config(response_type: &str) -> Result<(), BaseError> {
    if !ResponseType::ALL
        .iter()
        .any(|member| member.as_str() == response_type)
    {
        return Err(questioner_config_error(&format!(
            "response type {response_type} is invalid"
        )));
    }
    Ok(())
}

/// `QuestionerExecutable._validate_config(config)` (questioner_comp.py:790-793 /
/// 789-793 as called from `__init__`) — the three checks in order.
///
/// Upstream runs this in `QuestionerExecutable.__init__`, i.e. at
/// `to_executable()`; [`QuestionerComponent::new`] runs it eagerly instead
/// (module divergences).
pub fn validate_config(config: &QuestionerConfig) -> Result<(), BaseError> {
    validate_response_type_config(&config.response_type)?;
    validate_extract_key_fields_config(config.extract_fields_from_response, &config.field_names)?;
    validate_max_response_num_config(config.max_response)
}

// ---- QuestionerExecutable (questioner_comp.py:744-878) ----

/// Python `QuestionerExecutable(ComponentExecutable)` (questioner_comp.py:744) —
/// the node body: session state round-trip, the reply-directed handler, and the
/// interact call when the state is still `USER_INTERACT`.
pub struct QuestionerExecutable {
    /// Python's `_config`.
    config: QuestionerConfig,
    /// Python's `_default_config` (the language's prompt pair).
    default_config: QuestionerDefaultConfig,
    /// Python's `_llm` + `_initialized` as one cell (the `llm_comp.rs`
    /// shape) — the failure is not cached (`_initialized` stays `false`).
    llm: OnceCell<Arc<Model>>,
    /// Python's `_prompt` — `self._default_config.prompt_template` wrapped.
    prompt: PromptTemplate,
    /// Python's `_state` — write-only upstream (module divergences); the
    /// session is the source of truth.
    state: Mutex<QuestionerState>,
}

impl QuestionerExecutable {
    /// Python `__init__` (questioner_comp.py:745-753) minus the config
    /// validation, which moves to [`QuestionerComponent::new`] (module
    /// divergences; [`validate_config`] is the same check for direct callers).
    pub fn new(config: QuestionerConfig) -> Self {
        let default_config = QuestionerDefaultConfig::from_language(config.accept_language);
        let prompt = PromptTemplate::from_messages(default_config.prompt_template.clone());
        Self {
            config,
            default_config,
            llm: OnceCell::new(),
            prompt,
            state: Mutex::new(QuestionerState::default()),
        }
    }

    /// Python's `_config`.
    pub fn config(&self) -> &QuestionerConfig {
        &self.config
    }

    /// Python's `_default_config`.
    pub fn default_config(&self) -> &QuestionerDefaultConfig {
        &self.default_config
    }

    /// Python's `_init_prompt()` (questioner_comp.py:856-857).
    pub fn prompt(&self) -> &PromptTemplate {
        &self.prompt
    }

    /// Python `state(state)` (questioner_comp.py:797-799) — the builder
    /// `QuestionerComponent.to_executable` ends with.
    pub fn state(self, state: QuestionerState) -> Self {
        *self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = state;
        self
    }

    /// Python's `_state` / `handler.get_state()` — the value `invoke` leaves
    /// behind (no reader upstream; exposed for parity and tests).
    pub fn get_state(&self) -> QuestionerState {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// Test seam for Python's
    /// `patch.object(QuestionerExecutable, "_create_llm_instance")`
    /// (`test_questioner_comp.py:44-48`): install the model instance
    /// `_initialize_if_needed` would otherwise create. Ignored when a model is
    /// already installed.
    #[cfg(test)]
    pub(crate) fn inject_model(&self, model: Arc<Model>) {
        let _ = self.llm.set(model);
    }

    /// Python `_load_state_from_session(session)` (questioner_comp.py:755-760):
    /// the session's comp state under [`QUESTIONER_STATE_KEY`], truthy → the
    /// deserialized state, else a fresh `QuestionerState()`.
    fn load_state_from_session(session: &NodeSessionApi) -> QuestionerState {
        let whole = session.get_state(&Value::Null);
        let state_dict = match whole {
            Some(Value::Object(map)) => map.get(QUESTIONER_STATE_KEY).cloned(),
            _ => None,
        };
        match state_dict {
            Some(value) if py_truthy(&value) => QuestionerState::deserialize(&value),
            _ => QuestionerState::default(),
        }
    }

    /// Python `_store_state_to_session(state, session)` (questioner_comp.py:762-764):
    /// `session.update_state({QUESTIONER_STATE_KEY: state.serialize()})`.
    fn store_state_to_session(
        state: &QuestionerState,
        session: &NodeSessionApi,
    ) -> Result<(), BaseError> {
        let mut data = Map::new();
        data.insert(QUESTIONER_STATE_KEY.to_string(), state.serialize());
        session.update_state(data)
    }

    /// Python `_create_llm_instance()` (questioner_comp.py:808-820): the direct
    /// `Model(client_config, model_config)`, or the resource-manager entry for
    /// `model_id` (through [`crate::global_model_registry`]).
    async fn create_llm_instance(&self) -> Result<Arc<Model>, BaseError> {
        let Some(model_id) = self.config.model_id.as_deref() else {
            let (Some(client_config), Some(model_config)) = (
                self.config.model_client_config.as_ref(),
                self.config.model_config.as_ref(),
            ) else {
                return Err(questioner_invoke_call_failed(
                    "failed to create llm instance",
                ));
            };
            let model = Model::new(client_config.clone(), Some(model_config.clone()))?;
            return Ok(Arc::new(model));
        };
        let Some(registry) = crate::global_model_registry::global() else {
            return Err(questioner_invoke_call_failed(
                "failed to create llm instance",
            ));
        };
        let guard = registry.read().await;
        guard
            .get_model(model_id)
            .ok_or_else(|| questioner_invoke_call_failed("failed to create llm instance"))
    }

    /// Python `_initialize_if_needed()` (questioner_comp.py:822-832) — the
    /// failure wraps `_create_llm_instance`'s error and is not cached.
    async fn initialize_if_needed(&self) -> Result<Arc<Model>, BaseError> {
        if let Some(model) = self.llm.get() {
            return Ok(model.clone());
        }
        let model = self
            .create_llm_instance()
            .await
            .map_err(|_| questioner_invoke_call_failed("failed to initialize llm if needed"))?;
        let _ = self.llm.set(model.clone());
        Ok(model)
    }

    /// Python `_handle_questioner_direct_reply_safe(inputs, session, context,
    /// current_state)` (questioner_comp.py:865-874) — the handler's result plus
    /// the state it ended in. Upstream smuggles the state back through
    /// `result['_state']`; the port returns the pair (module divergences).
    async fn handle_questioner_direct_reply_safe(
        &self,
        inputs: &Value,
        session: &NodeSessionApi,
        ctx: Option<&Value>,
        current_state: QuestionerState,
    ) -> Result<(Value, QuestionerState), BaseError> {
        let mut handler = QuestionerDirectReplyHandler::new()
            .config(self.config.clone())
            .model(self.llm.get().cloned())
            .state(current_state)
            .prompt(self.prompt.clone());
        let result = handler.handle(inputs, session, ctx).await?;
        Ok((result, handler.get_state()))
    }

    /// Python `invoke(inputs, session, context)` (questioner_comp.py:811-834).
    async fn invoke_impl(
        &self,
        inputs: &Value,
        session: &NodeSessionApi,
        ctx: Option<&Value>,
    ) -> Result<Value, BaseError> {
        let state_from_session = Self::load_state_from_session(session);
        // Recover the suspended state, or start fresh.
        let mut current_state = if state_from_session.is_undergoing_interaction() {
            state_from_session
        } else {
            QuestionerState::default()
        };

        current_state = current_state.handle_event(QuestionerEvent::StartEvent);
        self.initialize_if_needed().await?;

        let mut invoke_result = Value::Object(Map::new());
        if self.config.response_type == ResponseType::ReplyDirectly.as_str() {
            let (result, state) = self
                .handle_questioner_direct_reply_safe(inputs, session, ctx, current_state)
                .await?;
            invoke_result = result;
            current_state = state;
        }

        if current_state.is_undergoing_interaction() {
            Self::store_state_to_session(&current_state, session)?;
            // `invoke_result.get("question", "")` — the interact payload.
            let question = invoke_result
                .get("question")
                .cloned()
                .unwrap_or_else(empty_string_value);
            // The graph cannot suspend on this (module divergences): the
            // `GraphInterrupt` renders to `COMP_SESSION_INTERACT_ERROR`.
            session
                .interact(question)
                .map_err(|error| BaseError::from(&error))?;
        } else {
            // Clear state when the component completes normally, so the next
            // invocation starts fresh (`QuestionerState()`).
            let new_state = QuestionerState::default();
            *self
                .state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()) = new_state.clone();
            Self::store_state_to_session(&new_state, session)?;
        }

        Ok(invoke_result)
    }
}

#[async_trait]
impl ComponentExecutable for QuestionerExecutable {
    /// Python `invoke` (questioner_comp.py:811-834).
    async fn invoke(
        &self,
        inputs: Value,
        session: NodeSessionApi,
        ctx: Option<&Value>,
    ) -> Result<Value, BaseError> {
        self.invoke_impl(&inputs, &session, ctx).await
    }

    /// The `component_type_str` of the log lines (questioner_comp.py:563, 581).
    fn component_type(&self) -> &str {
        "QuestionerComponent"
    }

    fn class_name(&self) -> &str {
        "QuestionerExecutable"
    }
}

// ---- QuestionerComponent (questioner_comp.py:881-888) ----

/// Python `QuestionerComponent(ComponentComposable)` (questioner_comp.py:881) —
/// the graph-construction holder.
pub struct QuestionerComponent {
    /// Python's `_questioner_config` (required here — module divergences: the
    /// upstream `= None` default would fail at `to_executable`).
    questioner_config: QuestionerConfig,
    /// Python's lazy `_executable` (questioner_comp.py:885) — memoized (module
    /// divergences).
    executable: Mutex<Option<Arc<QuestionerExecutable>>>,
}

impl QuestionerComponent {
    /// Python `__init__` (questioner_comp.py:882-885) plus the eager
    /// [`validate_config`] that upstream runs in the executable's constructor
    /// (module divergences).
    pub fn new(questioner_comp_config: QuestionerConfig) -> Result<Self, BaseError> {
        validate_config(&questioner_comp_config)?;
        Ok(Self {
            questioner_config: questioner_comp_config,
            executable: Mutex::new(None),
        })
    }

    /// Python's `questioner_config` (no accessor upstream).
    pub fn questioner_config(&self) -> &QuestionerConfig {
        &self.questioner_config
    }

    /// Python `to_executable()` (questioner_comp.py:887-888):
    /// `QuestionerExecutable(config).state(QuestionerState())`.
    pub fn executable(&self) -> Arc<QuestionerExecutable> {
        if let Some(executable) = self
            .executable
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
        {
            return executable;
        }
        let executable = Arc::new(
            QuestionerExecutable::new(self.questioner_config.clone())
                .state(QuestionerState::default()),
        );
        *self
            .executable
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(executable.clone());
        executable
    }
}

impl ComponentComposable for QuestionerComponent {
    /// Python `to_executable` (questioner_comp.py:887-888) — the memoized
    /// executable.
    fn to_executable(&self) -> Arc<dyn Executable> {
        self.executable()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::pin::Pin;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use futures::Stream;

    use crate::models::chunk::AssistantMessageChunk;
    use crate::models::message::AssistantMessage;
    use crate::models::model_clients::client::BaseModelClient;
    use crate::session::internal::NodeSession;
    use crate::session::state_traits::RecoverableState;
    use crate::tools::tool_info::ToolInfo;
    use crate::workflow::components::condition::testing::{mock_session, RecordingState};

    /// The `AsyncMock` for `Model.invoke`
    /// (`test_questioner_comp.py:582-591`): a scripted answer list (the last
    /// answer repeats) plus a call counter.
    struct FakeClient {
        answers: Vec<String>,
        calls: Arc<AtomicUsize>,
    }

    impl FakeClient {
        /// The client plus the counter the tests read.
        fn new(answers: &[&str]) -> (Self, Arc<AtomicUsize>) {
            let calls = Arc::new(AtomicUsize::new(0));
            (
                Self {
                    answers: answers.iter().map(|answer| answer.to_string()).collect(),
                    calls: calls.clone(),
                },
                calls,
            )
        }
    }

    #[async_trait]
    impl BaseModelClient for FakeClient {
        async fn invoke(
            &self,
            _model: &str,
            _messages: &[BaseMessage],
            _tools: Option<&[ToolInfo]>,
        ) -> Result<AssistantMessage, BaseError> {
            let index = self.calls.fetch_add(1, Ordering::SeqCst);
            let answer = self
                .answers
                .get(index.min(self.answers.len().saturating_sub(1)))
                .cloned()
                .unwrap_or_default();
            Ok(AssistantMessage::new(&answer))
        }

        fn stream(
            &self,
            _model: &str,
            _messages: &[BaseMessage],
            _tools: Option<&[ToolInfo]>,
        ) -> Pin<Box<dyn Stream<Item = Result<AssistantMessageChunk, BaseError>> + Send>> {
            Box::pin(futures::stream::empty())
        }
    }

    /// A `Model` whose batch answers are scripted, plus the counter behind it
    /// (the `_create_llm_instance` patch's stand-in).
    fn fake_model_with_answers(answers: &[&str]) -> (Arc<Model>, Arc<AtomicUsize>) {
        let (client, calls) = FakeClient::new(answers);
        (
            Arc::new(Model::with_client(
                Box::new(client),
                fake_model_client_config(),
                Some(fake_model_request_config()),
            )),
            calls,
        )
    }

    /// `_create_model_request_config` (`test_questioner_comp.py:43-50`).
    fn fake_model_request_config() -> ModelRequestConfig {
        ModelRequestConfig {
            temperature: 0.7,
            top_p: 0.9,
            ..ModelRequestConfig::new("gpt-3.5-turbo")
        }
    }

    /// `_create_model_client_config` (`test_questioner_comp.py:53-63`).
    fn fake_model_client_config() -> ModelClientConfig {
        ModelClientConfig::new("OpenAI", "sk-fake", "https://api.openai.com/v1")
    }

    /// The two configs the Python suite always sets, plus the given fields.
    fn config_with_fields(field_names: Vec<FieldInfo>) -> QuestionerConfig {
        QuestionerConfig {
            model_config: Some(fake_model_request_config()),
            model_client_config: Some(fake_model_client_config()),
            field_names,
            ..Default::default()
        }
    }

    /// The `mock_session` node (`test_questioner_comp.py`'s
    /// `Session(NodeSession(...))`), plus the scriptable/recording state behind
    /// it (its `get` is the key-agnostic `get_return`, its `update` calls are
    /// recorded — `condition/testing.rs`).
    fn node_with_state() -> (NodeSessionApi, Arc<RecordingState>) {
        let (session, state) = mock_session();
        let node = NodeSession::new(session, "test-id", None, false);
        (NodeSessionApi::new(node, false), state)
    }

    /// The `patch.object(…, "_create_llm_instance")` seam: an executable with a
    /// scripted model installed.
    fn executable(config: QuestionerConfig, answers: &[&str]) -> Arc<QuestionerExecutable> {
        let (model, _) = fake_model_with_answers(answers);
        let exe = Arc::new(QuestionerExecutable::new(config).state(QuestionerState::default()));
        exe.inject_model(model);
        exe
    }

    /// A handler with the config/model/prompt the executable installs (the
    /// `QuestionerDirectReplyHandler()` builder chain of
    /// `_handle_questioner_direct_reply_safe`).
    fn handler(
        config: &QuestionerConfig,
        answers: &[&str],
        state: QuestionerState,
    ) -> (QuestionerDirectReplyHandler, Arc<AtomicUsize>) {
        let (model, calls) = fake_model_with_answers(answers);
        let prompt =
            PromptTemplate::from_messages(questioner_default_template(config.accept_language));
        let handler = QuestionerDirectReplyHandler::new()
            .config(config.clone())
            .model(Some(model))
            .state(state)
            .prompt(prompt);
        (handler, calls)
    }

    /// The `location` + `departure` pair of the repeat-ask formula: both are
    /// required and neither carries a default, so an un-extracted one triggers
    /// the continue-ask (`_filter_non_extracted_key_fields`).
    fn location_departure_fields() -> Vec<FieldInfo> {
        vec![
            FieldInfo::new("location", "地点").with_required(true),
            FieldInfo::new("departure", "出发地").with_required(true),
        ]
    }

    /// `key_fields` of the Python initial-ask test
    /// (`test_questioner_comp.py:105-108`): `time` carries a default, which
    /// `_update_state_of_key_fields(output.key_fields)` merges into the state
    /// — that is why the upstream initial-ask workflow completes.
    fn location_time_fields() -> Vec<FieldInfo> {
        vec![
            FieldInfo::new("location", "地点").with_required(true),
            FieldInfo::new("time", "时间").with_default_value(json!("today")),
        ]
    }

    // ---- templates + utils (test_questioner_comp.py:345-357) ----

    #[test]
    fn questioner_default_template_is_language_and_role_keyed() {
        // questioner_comp.py:91-101.
        let zh = questioner_default_template(AcceptLanguage::Zh);
        assert_eq!(zh.len(), 2);
        assert_eq!(zh[0].role, "system");
        assert_eq!(zh[1].role, "user");
        let zh_system = zh[0].content_str();
        assert!(zh_system.contains("你是一个信息收集助手"));
        assert!(zh_system.contains("{{required_name}}"));
        assert!(zh_system.contains("{{required_params_list}}"));
        assert!(zh_system.contains("{{extra_info}}"));
        assert!(zh_system.contains("{{example}}"));
        assert!(zh[1].content_str().contains("{{dialogue_history}}"));

        let en = questioner_default_template(AcceptLanguage::En);
        assert!(en[0]
            .content_str()
            .contains("You are an information collection assistant"));
        assert!(en[1].content_str().contains("Conversation History"));
        assert_ne!(zh[0].content_str(), en[0].content_str());
    }

    #[test]
    fn format_template_substitutes_and_renders_missing_keys_as_none() {
        // questioner_comp.py:256-265 — `str(user_fields.get(key))`.
        let mut fields = Map::new();
        fields.insert("query".to_string(), json!("杭州"));
        fields.insert("count".to_string(), json!(2));
        fields.insert("flag".to_string(), json!(true));
        fields.insert("nothing".to_string(), Value::Null);
        fields.insert("obj".to_string(), json!({"a": 1}));
        assert_eq!(
            format_template("{{query}}/{{count}}/{{flag}}/{{nothing}}", &fields),
            "杭州/2/True/None"
        );
        // Containers go through `repr`.
        assert_eq!(format_template("{{obj}}", &fields), "{'a': 1}");
        // A missing key is `str(None)`, not the verbatim placeholder.
        assert_eq!(format_template("x{{missing}}y", &fields), "xNoney");
        assert_eq!(
            format_template("no placeholders", &fields),
            "no placeholders"
        );
    }

    #[test]
    fn format_continue_ask_prefers_the_cn_field_name() {
        // `param.cn_field_name or param.description` (questioner_comp.py:273).
        let fields = vec![
            FieldInfo::new("location", "Location")
                .with_cn_field_name("地点")
                .with_required(true),
            FieldInfo::new("date", "Date").with_required(true),
        ];
        assert_eq!(
            format_continue_ask_question(&fields, AcceptLanguage::Zh),
            "请您提供地点, Date相关的信息"
        );
        assert_eq!(
            format_continue_ask_question(&fields, AcceptLanguage::En),
            "Please provide information related to: 地点, Date"
        );
        assert_eq!(
            format_continue_ask_question(&[], AcceptLanguage::Zh),
            "请您提供相关的信息"
        );
    }

    #[test]
    fn format_continue_ask_accept_language() {
        // `test_questioner_format_continue_ask_accept_language`
        // (test_questioner_comp.py:344-357).
        let key_fields = vec![
            FieldInfo::new("location", "Location").with_required(true),
            FieldInfo::new("date", "Date").with_required(true),
        ];
        let result_en = format_continue_ask_question(&key_fields, AcceptLanguage::En);
        let result_zh = format_continue_ask_question(&key_fields, AcceptLanguage::Zh);
        assert!(result_en.contains("Please provide"));
        assert!(result_zh.contains("请您提供"));
    }

    // ---- QuestionerInput (questioner_comp.py:155-157) ----

    #[test]
    fn questioner_input_model_validate_table() {
        // The pydantic v2.13.4 texts (probed; `extra='allow'`).
        let parsed = QuestionerInput::model_validate(&json!({})).expect("empty dict");
        assert_eq!(parsed.query, QuestionerQuery::Text(String::new()));
        assert_eq!(parsed.query.or_empty(), json!(""));

        let parsed = QuestionerInput::model_validate(&json!({"query": null})).expect("null query");
        assert_eq!(parsed.query, QuestionerQuery::Null);
        assert_eq!(parsed.query.or_empty(), json!(""));

        let parsed =
            QuestionerInput::model_validate(&json!({"query": "你好"})).expect("text query");
        assert_eq!(parsed.query, QuestionerQuery::Text("你好".to_string()));
        assert_eq!(parsed.query.or_empty(), json!("你好"));

        let parsed =
            QuestionerInput::model_validate(&json!({"query": {"a": 1}})).expect("dict query");
        assert_eq!(
            parsed.query,
            QuestionerQuery::Object(json!({"a": 1}).as_object().cloned().unwrap())
        );
        assert_eq!(parsed.query.or_empty(), json!({"a": 1}));

        // `dict` is falsy when empty (`query or ""`).
        let parsed = QuestionerInput::model_validate(&json!({"query": {}})).expect("empty dict");
        assert_eq!(parsed.query.or_empty(), json!(""));

        assert_eq!(
            QuestionerInput::model_validate(&json!({"query": 5})).expect_err("int query"),
            "query.str: Input should be a valid string\nquery.dict[any,any]: Input should be a valid dictionary"
        );
        assert_eq!(
            QuestionerInput::model_validate(&json!([1, 2])).expect_err("non-dict root"),
            ": Input should be a valid dictionary or instance of QuestionerInput"
        );
    }

    #[test]
    fn questioner_input_keeps_extra_fields() {
        // `model_dump(exclude={'query'})` feeds `question_content`'s slots
        // (questioner_comp.py:421).
        let parsed = QuestionerInput::model_validate(&json!({"query": "hi", "name": "张三"}))
            .expect("valid");
        assert_eq!(
            Value::Object(parsed.model_dump_without_query()),
            json!({"name": "张三"})
        );
    }

    // ---- the state machine (questioner_comp.py:172-251) ----

    #[test]
    fn state_machine_transition_table() {
        let fresh = || QuestionerState::default();
        let interact = || QuestionerState {
            status: ExecutionStatus::UserInteract,
            response_num: 1,
            question: "Q".to_string(),
            ..QuestionerState::default()
        };
        let end = || QuestionerState {
            status: ExecutionStatus::End,
            response_num: 2,
            question: "Q2".to_string(),
            extracted_key_fields: json!({"a": 1}).as_object().cloned().unwrap(),
            ..QuestionerState::default()
        };

        // START: `START_EVENT` → self, `USER_INTERACT_EVENT` → USER_INTERACT,
        // `END_EVENT` → END.
        let state = fresh().handle_event(QuestionerEvent::StartEvent);
        assert_eq!(state.status, ExecutionStatus::Start);
        let state = fresh().handle_event(QuestionerEvent::UserInteractEvent);
        assert_eq!(state.status, ExecutionStatus::UserInteract);
        let state = fresh().handle_event(QuestionerEvent::EndEvent);
        assert_eq!(state.status, ExecutionStatus::End);

        // USER_INTERACT: `START_EVENT` → self, `USER_INTERACT_EVENT` → self,
        // `END_EVENT` → END.
        assert_eq!(
            interact().handle_event(QuestionerEvent::StartEvent).status,
            ExecutionStatus::UserInteract
        );
        assert_eq!(
            interact()
                .handle_event(QuestionerEvent::UserInteractEvent)
                .status,
            ExecutionStatus::UserInteract
        );
        let state = interact().handle_event(QuestionerEvent::EndEvent);
        assert_eq!(state.status, ExecutionStatus::End);
        assert_eq!(state.response_num, 1); // fields carried over
        assert_eq!(state.question, "Q");

        // END: `START_EVENT` → a *fresh* state (response_num 0),
        // `USER_INTERACT_EVENT`/`END_EVENT` → self.
        let state = end().handle_event(QuestionerEvent::StartEvent);
        assert_eq!(state, QuestionerState::default());
        assert_eq!(
            end()
                .handle_event(QuestionerEvent::UserInteractEvent)
                .status,
            ExecutionStatus::End
        );
        assert_eq!(
            end().handle_event(QuestionerEvent::EndEvent).status,
            ExecutionStatus::End
        );
    }

    #[test]
    fn state_round_trips_through_json() {
        let state = QuestionerState {
            response_num: 1,
            user_response: json!("北京"),
            question: "请您提供时间相关的信息".to_string(),
            extracted_key_fields: json!({"location": "北京"}).as_object().cloned().unwrap(),
            status: ExecutionStatus::UserInteract,
        };
        let dumped = state.serialize();
        assert_eq!(
            dumped,
            json!({
                "response_num": 1,
                "user_response": "北京",
                "question": "请您提供时间相关的信息",
                "extracted_key_fields": {"location": "北京"},
                "status": "user_interact",
            })
        );
        // `deserialize` = `model_validate` + `handle_event(status)` — idempotent
        // here (`is_undergoing_interaction` survives the round trip).
        let back = QuestionerState::deserialize(&dumped);
        assert_eq!(back, state);
        assert!(back.is_undergoing_interaction());
    }

    #[test]
    fn state_deserialize_is_lenient() {
        // A non-object, an empty dict and an unknown status all fall back to
        // the default state (pydantic would raise — module divergences).
        assert_eq!(
            QuestionerState::deserialize(&json!("nonsense")),
            QuestionerState::default()
        );
        assert_eq!(
            QuestionerState::deserialize(&json!({})),
            QuestionerState::default()
        );
        // An unknown status falls back to `START`; the other fields are kept
        // (pydantic would raise — module divergences).
        let lenient =
            QuestionerState::deserialize(&json!({"status": "unknown", "response_num": 3}));
        assert_eq!(lenient.status, ExecutionStatus::Start);
        assert_eq!(lenient.response_num, 3);
        assert_eq!(
            QuestionerState::deserialize(&json!({"status": "end"})).status,
            ExecutionStatus::End
        );
    }

    // ---- utils: is_valid_value / validate_and_convert_type ----

    #[test]
    fn is_valid_value_table() {
        // questioner_comp.py:320-328.
        assert!(!is_valid_value(&Value::Null));
        assert!(!is_valid_value(&json!("")));
        assert!(!is_valid_value(&json!({})));
        assert!(!is_valid_value(&json!([])));
        assert!(!is_valid_value(&json!("null")));
        assert!(!is_valid_value(&json!("  None ")));
        assert!(!is_valid_value(&json!("NULL")));
        assert!(is_valid_value(&json!("x")));
        assert!(is_valid_value(&json!(0)));
        assert!(is_valid_value(&json!(false)));
        assert!(is_valid_value(&json!({"a": 1})));
        assert!(is_valid_value(&json!([0])));
    }

    #[test]
    fn validate_and_convert_type_table() {
        // questioner_comp.py:330-377.
        assert_eq!(
            validate_and_convert_type(&json!(5), FieldType::String),
            Some(json!("5"))
        );
        assert_eq!(
            validate_and_convert_type(&json!(true), FieldType::String),
            Some(json!("True"))
        );
        assert_eq!(
            validate_and_convert_type(&json!({"a": 1}), FieldType::String),
            Some(json!("{'a': 1}"))
        );
        assert_eq!(
            validate_and_convert_type(&Value::Null, FieldType::String),
            None
        );

        // integer: bool is rejected, whole floats convert, `"3.14"` does not.
        assert_eq!(
            validate_and_convert_type(&json!("25"), FieldType::Integer),
            Some(json!(25))
        );
        assert_eq!(
            validate_and_convert_type(&json!(" 25 "), FieldType::Integer),
            Some(json!(25))
        );
        assert_eq!(
            validate_and_convert_type(&json!(3.0), FieldType::Integer),
            Some(json!(3))
        );
        assert_eq!(
            validate_and_convert_type(&json!(3.14), FieldType::Integer),
            None
        );
        assert_eq!(
            validate_and_convert_type(&json!("3.14"), FieldType::Integer),
            None
        );
        assert_eq!(
            validate_and_convert_type(&json!(true), FieldType::Integer),
            None
        );
        assert_eq!(
            validate_and_convert_type(&json!("x"), FieldType::Integer),
            None
        );

        // number: ints widen, bool is rejected.
        assert_eq!(
            validate_and_convert_type(&json!(98), FieldType::Number),
            Some(json!(98.0))
        );
        assert_eq!(
            validate_and_convert_type(&json!("98.5"), FieldType::Number),
            Some(json!(98.5))
        );
        assert_eq!(
            validate_and_convert_type(&json!(false), FieldType::Number),
            None
        );

        // boolean: only bool and the two case-insensitive strings.
        assert_eq!(
            validate_and_convert_type(&json!(true), FieldType::Boolean),
            Some(json!(true))
        );
        assert_eq!(
            validate_and_convert_type(&json!("TRUE"), FieldType::Boolean),
            Some(json!(true))
        );
        assert_eq!(
            validate_and_convert_type(&json!(" false "), FieldType::Boolean),
            Some(json!(false))
        );
        assert_eq!(
            validate_and_convert_type(&json!("yes"), FieldType::Boolean),
            None
        );
        assert_eq!(
            validate_and_convert_type(&json!(1), FieldType::Boolean),
            None
        );
    }

    #[test]
    fn clean_json_fences_table() {
        // questioner_comp.py:587-588 (both patterns, IGNORECASE).
        assert_eq!(clean_json_fences("```json\n{\"a\": 1}\n```"), "{\"a\": 1}");
        assert_eq!(clean_json_fences("```JSON\n{\"a\": 1}\n```"), "{\"a\": 1}");
        assert_eq!(clean_json_fences("'''json\n{\"a\": 1}\n'''"), "{\"a\": 1}");
        assert_eq!(clean_json_fences("  {\"a\": 1}  "), "{\"a\": 1}");
        assert_eq!(clean_json_fences("{\"a\": 1}"), "{\"a\": 1}");
        assert_eq!(clean_json_fences("not json"), "not json");
    }

    #[test]
    fn format_questioner_output_handles_named_fields_and_defaults() {
        // `QuestionerOutput(**key_fields)` then the cache overwrite
        // (questioner_comp.py:279-284).
        let mut key_fields = Map::new();
        key_fields.insert("location".to_string(), json!("北京"));
        key_fields.insert("question".to_string(), json!("ignored"));
        key_fields.insert("user_response".to_string(), json!("ignored"));
        let cache = OutputCache {
            user_response: json!(""),
            question: String::new(),
            key_fields,
        };
        // Both named fields are dropped by `exclude_defaults`.
        assert_eq!(
            format_questioner_output(&cache),
            json!({"location": "北京"})
        );

        let cache = OutputCache {
            user_response: json!("北京"),
            question: "请您提供时间相关的信息".to_string(),
            key_fields: Map::new(),
        };
        assert_eq!(
            format_questioner_output(&cache),
            json!({"user_response": "北京", "question": "请您提供时间相关的信息"})
        );
    }

    // ---- config validation (questioner_comp.py:752-796) ----

    #[test]
    fn validate_config_table() {
        // `test_invoke_questioner_component_in_workflow_initial_ask`'s config.
        let config = config_with_fields(location_time_fields());
        assert!(validate_config(&config).is_ok());

        let mut bad = config.clone();
        bad.response_type = "direct".to_string();
        let error = validate_config(&bad).expect_err("response type");
        assert_eq!(
            error.code(),
            StatusCode::ComponentQuestionerConfigError.code()
        );

        let mut bad = config.clone();
        bad.field_names = Vec::new();
        assert!(validate_config(&bad).is_err()); // extract on + no fields

        let mut bad = config.clone();
        bad.extract_fields_from_response = false;
        bad.field_names = Vec::new();
        assert!(validate_config(&bad).is_ok()); // extract off → fields may be empty

        let mut bad = config.clone();
        bad.field_names = vec![FieldInfo::new("", "desc")];
        assert!(validate_config(&bad).is_err()); // empty field_name

        let mut bad = config.clone();
        bad.max_response = 0;
        assert!(validate_config(&bad).is_err());
    }

    #[test]
    fn component_new_validates_eagerly_and_memoizes() {
        // `QuestionerComponent.__init__` does not validate upstream; the port
        // does (module divergences).
        let mut bad = config_with_fields(location_time_fields());
        bad.max_response = -1;
        let error = match QuestionerComponent::new(bad) {
            Ok(_) => panic!("expected the config error"),
            Err(error) => error,
        };
        assert_eq!(
            error.code(),
            StatusCode::ComponentQuestionerConfigError.code()
        );

        let component = QuestionerComponent::new(config_with_fields(location_time_fields()))
            .expect("valid config");
        let first = component.executable();
        let second = component.executable();
        assert!(Arc::ptr_eq(&first, &second));
        assert_eq!(component.questioner_config().field_names.len(), 2);
    }

    // ---- the handler (questioner_comp.py:380-741) ----

    #[tokio::test]
    async fn handler_start_state_continue_asks_for_the_missing_field() {
        // The initial-ask shape of `test_questioner_comp.py:89-137`: the LLM
        // returns `location` only, so the required `departure` triggers the ask.
        let config = config_with_fields(location_departure_fields());
        let (mut handler, calls) = handler(
            &config,
            &[r#"{"location": "hangzhou"}"#],
            QuestionerState::default(),
        );
        let (node, _state) = node_with_state();
        let output = handler
            .handle(&json!({"query": "查询杭州的天气"}), &node, None)
            .await
            .expect("handle");
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(output, json!({"question": "请您提供出发地相关的信息"}));
        let state = handler.get_state();
        assert_eq!(state.status, ExecutionStatus::UserInteract);
        assert_eq!(state.question, "请您提供出发地相关的信息");
        assert_eq!(
            Value::Object(state.extracted_key_fields),
            json!({"location": "hangzhou"})
        );
        assert_eq!(state.response_num, 0);
    }

    #[tokio::test]
    async fn handler_repeat_ask_completes_after_feedback() {
        // `test_invoke_questioner_component_in_workflow_repeat_ask`
        // (test_questioner_comp.py:139-200) at the handler level: the resumed
        // round takes the feedback from `session.interact`, extracts the
        // missing field, and ends.
        let config = config_with_fields(location_departure_fields());
        let (mut handler, calls) = handler(
            &config,
            &[r#"{"location": "hangzhou", "departure": "北京"}"#],
            QuestionerState {
                status: ExecutionStatus::UserInteract,
                question: "请您提供出发地相关的信息".to_string(),
                extracted_key_fields: json!({"location": "hangzhou"})
                    .as_object()
                    .cloned()
                    .unwrap(),
                ..QuestionerState::default()
            },
        );
        let (node, state) = node_with_state();
        // The queued interaction input (the `InteractiveInput` the Python test
        // seeds); `RecordingState::get` is key-agnostic, so one entry serves
        // both the state read and the interaction queue.
        state.set_get_return(json!(["明天"]));
        let output = handler
            .handle(&json!({"query": "明天"}), &node, None)
            .await
            .expect("handle");
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        // The completed round keeps the cache's `question` (the ask of the
        // previous round), as upstream does.
        assert_eq!(
            output,
            json!({
                "location": "hangzhou",
                "departure": "北京",
                "user_response": "明天",
                "question": "请您提供出发地相关的信息",
            })
        );
        let after = handler.get_state();
        assert_eq!(after.status, ExecutionStatus::End);
        assert_eq!(after.response_num, 1);
        // The *state's* `user_response` is never assigned upstream (only the
        // `OutputCache`'s is); the feedback lives on the state only through
        // `from_state`'s field copy, so it serializes as `""`.
        assert_eq!(after.user_response, json!(""));
    }

    #[tokio::test]
    async fn handler_without_question_content_or_fields_is_input_invalid() {
        // questioner_comp.py:449-452 — `extract_fields_from_response = false`
        // leaves neither path.
        let config = QuestionerConfig {
            extract_fields_from_response: false,
            field_names: Vec::new(),
            ..config_with_fields(Vec::new())
        };
        let (mut handler, _) = handler(&config, &[], QuestionerState::default());
        let (node, _state) = node_with_state();
        let error = handler
            .handle(&json!({"query": "hi"}), &node, None)
            .await
            .expect_err("input invalid");
        assert_eq!(
            error.code(),
            StatusCode::ComponentQuestionerInputInvalid.code()
        );
    }

    #[tokio::test]
    async fn handler_exceeding_max_response_is_a_runtime_error() {
        // `_check_if_continue_ask`'s `max_response` guard
        // (questioner_comp.py:694-699).
        let config = QuestionerConfig {
            max_response: 1,
            ..config_with_fields(location_departure_fields())
        };
        let (mut handler, _) = handler(
            &config,
            &[r#"{"location": "hangzhou"}"#],
            QuestionerState {
                status: ExecutionStatus::UserInteract,
                response_num: 1,
                ..QuestionerState::default()
            },
        );
        let (node, state) = node_with_state();
        // `_get_latest_human_feedback` issues `response_num + 1` interacts
        // (questioner_comp.py:714) and the Python `Session` caches its
        // `_interaction` (node.py:45-46), so the queue must hold that many
        // entries - `_idx` accumulates across the two calls instead of
        // restarting. The last entry is what `_query` keeps.
        state.set_get_return(json!(["今天", "明天"]));
        let error = handler
            .handle(&json!({"query": "明天"}), &node, None)
            .await
            .expect_err("max response");
        assert_eq!(
            error.code(),
            StatusCode::ComponentQuestionerRuntimeError.code()
        );
    }

    #[tokio::test]
    async fn handler_end_state_returns_the_collected_fields() {
        // `_handle_end_state` (questioner_comp.py:490-495).
        let config = config_with_fields(location_time_fields());
        let (mut handler, _) = handler(
            &config,
            &[],
            QuestionerState {
                status: ExecutionStatus::End,
                user_response: json!("北京"),
                question: "请您提供时间相关的信息".to_string(),
                extracted_key_fields: json!({"location": "北京", "time": "明天"})
                    .as_object()
                    .cloned()
                    .unwrap(),
                ..QuestionerState::default()
            },
        );
        let (node, _state) = node_with_state();
        let output = handler
            .handle(&json!({"query": "x"}), &node, None)
            .await
            .expect("handle");
        assert_eq!(
            output,
            json!({
                "location": "北京",
                "time": "明天",
                "user_response": "北京",
                "question": "请您提供时间相关的信息",
            })
        );
    }

    #[tokio::test]
    async fn handler_static_question_skips_extraction_and_asks() {
        // `_is_set_question_content`'s branch (questioner_comp.py:419-428):
        // the `{{…}}` slots come from the input's extra fields.
        let config = QuestionerConfig {
            question_content: "{{name}}，请问您的出发地？".to_string(),
            ..config_with_fields(Vec::new())
        };
        let (mut handler, calls) = handler(&config, &[], QuestionerState::default());
        let (node, _state) = node_with_state();
        let output = handler
            .handle(&json!({"query": "订票", "name": "张三"}), &node, None)
            .await
            .expect("handle");
        assert_eq!(calls.load(Ordering::SeqCst), 0); // no LLM call
        assert_eq!(output, json!({"question": "张三，请问您的出发地？"}));
        assert_eq!(handler.get_state().status, ExecutionStatus::UserInteract);
    }

    #[tokio::test]
    async fn handler_chat_history_wraps_a_dict_query() {
        // `_get_latest_chat_history`'s fallback
        // (questioner_comp.py:519-532): a dict query becomes a one-element list.
        let config = config_with_fields(Vec::new());
        let (mut handler, _) = handler(&config, &[], QuestionerState::default());
        handler.query = json!({"a": 1});
        let history = handler.get_latest_chat_history(None);
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].role, "user");
        assert_eq!(history[0].content, json!([{"a": 1}]));

        handler.query = json!("hello");
        let history = handler.get_latest_chat_history(None);
        assert_eq!(history[0].content, json!("hello"));
    }

    #[test]
    fn create_prompt_template_keywords_zh_and_en() {
        // questioner_comp.py:539-555 — the five slots.
        let mut config = config_with_fields(vec![
            FieldInfo::new("location", "地点")
                .with_cn_field_name("城市")
                .with_required(true),
            FieldInfo::new("time", "时间"),
        ]);
        config.extra_prompt_for_fields_extraction = "只提取地点".to_string();
        config.example_content = "示例".to_string();
        let history = vec![
            BaseMessage {
                role: "user".to_string(),
                content: json!("你好"),
                name: None,
                tool_call_id: None,
                tool_calls: None,
                reasoning_content: None,
                metadata: None,
            },
            BaseMessage {
                role: "assistant".to_string(),
                content: json!("请问出发地"),
                name: None,
                tool_call_id: None,
                tool_calls: None,
                reasoning_content: None,
                metadata: None,
            },
        ];

        let (handler_zh, _) = handler(&config, &[], QuestionerState::default());
        let keywords = handler_zh.create_prompt_template_keywords(&history);
        assert_eq!(keywords["required_name"], json!("城市1个必要信息"));
        assert_eq!(
            keywords["required_params_list"],
            json!("location: 地点\ntime: 时间")
        );
        assert_eq!(keywords["extra_info"], json!("只提取地点"));
        assert_eq!(keywords["example"], json!("示例"));
        assert_eq!(
            keywords["dialogue_history"],
            json!("user：你好\nassistant：请问出发地")
        );

        config.accept_language = AcceptLanguage::En;
        let (handler_en, _) = handler(&config, &[], QuestionerState::default());
        let keywords = handler_en.create_prompt_template_keywords(&history);
        assert_eq!(
            keywords["required_name"],
            json!("城市 (1 required field(s))")
        );
        assert_eq!(
            keywords["dialogue_history"],
            json!("user: 你好\nassistant: 请问出发地")
        );
    }

    #[test]
    fn build_llm_inputs_substitutes_the_real_template() {
        // `_build_llm_inputs` over `questioner_default_template` (zh): the
        // system message must carry the rendered slots.
        let config = config_with_fields(location_time_fields());
        let (handler, _) = handler(&config, &[], QuestionerState::default());
        let inputs = handler.build_llm_inputs(&[]).expect("built");
        assert_eq!(inputs.len(), 2);
        assert_eq!(inputs[0].role, "system");
        assert!(inputs[0].content_str().contains("地点1个必要信息"));
        assert!(inputs[0]
            .content_str()
            .contains("location: 地点\ntime: 时间"));
        assert!(!inputs[0].content_str().contains("{{required_name}}"));
        assert_eq!(inputs[1].role, "user");
        assert!(inputs[1].content_str().contains("对话历史"));
    }

    // ---- the executable (questioner_comp.py:744-878) ----

    #[tokio::test]
    async fn invoke_completes_and_stores_a_fresh_state() {
        // The initial-ask completion of `test_questioner_comp.py:89-137`
        // without the workflow: `location` extracted, `time` defaulted.
        let config = config_with_fields(location_time_fields());
        let exe = executable(config, &[r#"{"location": "hangzhou"}"#]);
        let (node, state) = node_with_state();
        let output = exe
            .invoke(json!({"query": "查询杭州的天气"}), node, None)
            .await
            .expect("invoke");
        assert_eq!(output, json!({"location": "hangzhou", "time": "today"}));
        // `invoke` clears the state on normal completion (questioner_comp.py:829-833).
        assert_eq!(exe.get_state(), QuestionerState::default());
        assert_eq!(
            state.get_state()["questioner_state"],
            json!({
                "response_num": 0,
                "user_response": "",
                "question": "",
                "extracted_key_fields": {},
                "status": "start",
            })
        );
    }

    #[tokio::test]
    async fn invoke_does_not_carry_state_into_the_next_call() {
        // `test_questioner_state_reset_on_second_workflow_invocation`'s reset
        // half (test_questioner_comp.py:438-559): the second invocation starts
        // from the state the first one wrote back (a fresh START state) and
        // extracts the second round's fields.
        let config = config_with_fields(location_time_fields());
        let (model, calls) =
            fake_model_with_answers(&[r#"{"location": "hangzhou"}"#, r#"{"location": "beijing"}"#]);
        let exe = Arc::new(QuestionerExecutable::new(config).state(QuestionerState::default()));
        exe.inject_model(model);

        // One session for both invocations, so the written-back state is what
        // the second load reads.
        let (base, state) = mock_session();
        let node = NodeSessionApi::new(
            NodeSession::new(base.clone(), "test-id", None, false),
            false,
        );
        let output = exe
            .invoke(json!({"query": "查询杭州的天气"}), node, None)
            .await
            .expect("first invoke");
        assert_eq!(output, json!({"location": "hangzhou", "time": "today"}));

        // Hand the written-back state to the next load (what a real session
        // returns).
        let written = state.get_state()["questioner_state"].clone();
        assert_eq!(written["status"], json!("start"));
        state.set_get_return(json!({"questioner_state": written}));
        let node = NodeSessionApi::new(NodeSession::new(base, "test-id", None, false), false);
        let output = exe
            .invoke(json!({"query": "查询北京的天气"}), node, None)
            .await
            .expect("second invoke");
        assert_eq!(output, json!({"location": "beijing", "time": "today"}));
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn load_state_from_session_reads_the_questioner_state_key() {
        // questioner_comp.py:755-760.
        let exe = QuestionerExecutable::new(config_with_fields(location_time_fields()));

        let (node, state) = node_with_state();
        // The mock's `get` is key-agnostic: `0` is not a dict → fresh state.
        state.set_get_return(json!(0));
        assert_eq!(
            QuestionerExecutable::load_state_from_session(&node),
            QuestionerState::default()
        );

        state.set_get_return(json!({}));
        assert_eq!(
            QuestionerExecutable::load_state_from_session(&node),
            QuestionerState::default()
        );

        state.set_get_return(json!({"questioner_state": null}));
        assert_eq!(
            QuestionerExecutable::load_state_from_session(&node),
            QuestionerState::default()
        );

        state.set_get_return(json!({
            "questioner_state": {
                "response_num": 2,
                "user_response": "北京",
                "question": "请您提供时间相关的信息",
                "extracted_key_fields": {"location": "北京"},
                "status": "user_interact",
            }
        }));
        let loaded = QuestionerExecutable::load_state_from_session(&node);
        assert_eq!(loaded.status, ExecutionStatus::UserInteract);
        assert_eq!(loaded.response_num, 2);
        assert!(loaded.is_undergoing_interaction());

        // `_state` / `get_state()` is the write-only upstream field.
        assert_eq!(exe.get_state(), QuestionerState::default());
    }

    #[tokio::test]
    async fn invoke_without_a_model_is_invoke_call_failed() {
        // `self._model.invoke` on `None` raises inside the upstream `try`
        // (questioner_comp.py:571-577).
        let exe = QuestionerExecutable::new(config_with_fields(location_time_fields()));
        let (node, _state) = node_with_state();
        let error = exe
            .invoke(json!({"query": "x"}), node, None)
            .await
            .expect_err("no model");
        assert_eq!(
            error.code(),
            StatusCode::ComponentQuestionerInvokeCallFailed.code()
        );
    }

    #[tokio::test]
    async fn invoke_static_question_suspends_on_the_interact_call() {
        // `invoke`'s `is_undergoing_interaction` branch
        // (questioner_comp.py:824-827): the state is stored, then
        // `session.interact(question)` returns the queued input (the
        // `InteractiveInput` the Python test seeds).
        let config = QuestionerConfig {
            question_content: "请问您的出发地？".to_string(),
            ..config_with_fields(Vec::new())
        };
        let exe = executable(config, &[]);
        let (node, state) = node_with_state();
        state.set_get_return(json!(["北京"]));
        let output = exe
            .invoke(json!({"query": "订票"}), node, None)
            .await
            .expect("invoke");
        assert_eq!(output, json!({"question": "请问您的出发地？"}));
        assert_eq!(
            state.get_state()["questioner_state"]["status"],
            json!("user_interact")
        );
        assert_eq!(
            state.get_state()["questioner_state"]["question"],
            json!("请问您的出发地？")
        );
    }

    #[tokio::test]
    async fn invoke_resumed_interaction_renders_the_interrupt_as_an_error() {
        // A resumed USER_INTERACT state needs a second `session.interact`, and
        // with no queued input the `GraphInterrupt` renders to a
        // `COMP_SESSION_INTERACT_ERROR` `BaseError` at the *ability* boundary
        // (module divergences). Called directly here, so the blanket
        // `Executable` impl never runs: the graph-facing behaviour — that same
        // error lifting back to `GraphError::Interrupt` — is covered by
        // `workflow::workflow`'s interactive e2e test and `graph::error`'s
        // `from_base_error_lifts_a_flattened_interrupt`.
        let config = QuestionerConfig {
            question_content: "请问您的出发地？".to_string(),
            ..config_with_fields(Vec::new())
        };
        let exe = executable(config, &[]);
        let (node, state) = node_with_state();
        state.set_get_return(json!({"questioner_state": {
            "response_num": 0,
            "user_response": "",
            "question": "请问您的出发地？",
            "extracted_key_fields": {},
            "status": "user_interact",
        }}));
        let error = exe
            .invoke(json!({"query": "北京"}), node, None)
            .await
            .expect_err("interrupt");
        assert_eq!(error.code(), StatusCode::CompSessionInteractError.code());
        // Nothing was stored (the interact call fails before the store on the
        // completion path, and after it on the continue-ask path).
        assert!(exe.get_state().is_undergoing_interaction() == false);
    }

    #[tokio::test]
    async fn invoke_converts_multiple_field_types() {
        // `test_questioner_type_conversion_with_multiple_types`
        // (test_questioner_comp.py:560-661): fenced JSON with string
        // representations for every type.
        let config = config_with_fields(vec![
            FieldInfo::new("name", "User name").with_required(true),
            FieldInfo::new("age", "User age")
                .with_type(FieldType::Integer)
                .with_required(true),
            FieldInfo::new("score", "User score")
                .with_type(FieldType::Number)
                .with_required(true),
            FieldInfo::new("is_vip", "VIP status")
                .with_type(FieldType::Boolean)
                .with_required(true),
        ]);
        let exe = executable(
            config,
            &["```json\n{\n    \"name\": \"Alice\",\n    \"age\": \"25\",\n    \"score\": \"98.5\",\n    \"is_vip\": \"true\"\n}\n```"],
        );
        let (node, _state) = node_with_state();
        let output = exe
            .invoke(
                json!({"query": "Extract user info with multiple types"}),
                node,
                None,
            )
            .await
            .expect("invoke");
        assert_eq!(
            output,
            json!({"name": "Alice", "age": 25, "score": 98.5, "is_vip": true})
        );
    }

    #[tokio::test]
    async fn invoke_type_validation_failure_triggers_continue_ask() {
        // `test_questioner_type_validation_failure_triggers_continue_ask`
        // (test_questioner_comp.py:663-750): a whole-number-less float for an
        // integer field is dropped, so the required field triggers the ask.
        let config = config_with_fields(vec![
            FieldInfo::new("name", "User name").with_required(true),
            FieldInfo::new("age", "User age")
                .with_type(FieldType::Integer)
                .with_required(true),
        ]);
        let exe = executable(config, &[r#"{"name": "Bob", "age": 3.14}"#]);
        let (node, state) = node_with_state();
        let error = exe
            .invoke(json!({"query": "Bob, 3.14"}), node, None)
            .await
            .expect_err("interrupt");
        assert_eq!(error.code(), StatusCode::CompSessionInteractError.code());
        // The continue-ask state was stored before the interact call.
        assert_eq!(
            state.get_state()["questioner_state"]["question"],
            json!("请您提供User age相关的信息")
        );
        assert_eq!(
            state.get_state()["questioner_state"]["extracted_key_fields"],
            json!({"name": "Bob"})
        );
    }

    #[tokio::test]
    async fn invoke_returns_an_empty_output_when_the_llm_output_is_not_json() {
        // The `json.loads` failure branch (questioner_comp.py:590-599): the
        // parse error yields `{}`, so nothing is extracted and every required
        // field triggers the ask (here: an interact error).
        let config =
            config_with_fields(vec![FieldInfo::new("location", "地点").with_required(true)]);
        let exe = executable(config, &["not json at all"]);
        let (node, state) = node_with_state();
        let error = exe
            .invoke(json!({"query": "x"}), node, None)
            .await
            .expect_err("interrupt");
        assert_eq!(error.code(), StatusCode::CompSessionInteractError.code());
        assert_eq!(
            state.get_state()["questioner_state"]["question"],
            json!("请您提供地点相关的信息")
        );
    }

    #[test]
    fn invoke_without_config_or_model_config_is_create_llm_failed() {
        // `_create_llm_instance` with neither `model_id` nor the two configs
        // (questioner_comp.py:810-815) — driven through `initialize_if_needed`.
        let config = QuestionerConfig {
            field_names: location_time_fields(),
            ..Default::default()
        };
        let exe = QuestionerExecutable::new(config).state(QuestionerState::default());
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime");
        let error = match runtime.block_on(exe.initialize_if_needed()) {
            Ok(_) => panic!("expected the llm init error"),
            Err(error) => error,
        };
        assert_eq!(
            error.code(),
            StatusCode::ComponentQuestionerInvokeCallFailed.code()
        );
    }
}
