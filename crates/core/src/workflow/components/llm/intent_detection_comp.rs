//! Intent-detection component — Rust port of
//! `openjiuwen/core/workflow/components/llm/intent_detection_comp.py`
//! (v0.1.19, 490 lines).
//!
//! | Python (intent_detection_comp.py) | Rust | Note |
//! |---|---|---|
//! | `get_default_template` (135-148) | [`get_default_template`] | the four prompt literals are byte-exact |
//! | `IntentDetectionCompConfig` (152-163) | [`IntentDetectionCompConfig`] | dataclass inheritance → `base: ComponentConfig` composition; `Literal['zh','en']` → [`AcceptLanguage`] |
//! | `IntentDetectionDefaultConfig` (165-170) | [`IntentDetectionDefaultConfig`] | |
//! | `IntentDetectionInput` (173-175) | [`IntentDetectionInput`] | `model_validate` hand-written (no pydantic) |
//! | `IntentDetectionOutput` (178-181) | [`IntentDetectionOutput`] | `model_dump(exclude_defaults=True)` → [`IntentDetectionOutput::model_dump_exclude_defaults`] |
//! | `IntentDetectionExecutable._refix_llm_output` (196-205) | [`refix_llm_output`] | the `re.DOTALL` search, as a regex |
//! | `IntentDetectionExecutable` (184-460) | [`IntentDetectionExecutable`] | `ast.literal_eval` → [`parse_python_literal`] |
//! | `IntentDetectionComponent` (463-490) | [`IntentDetectionComponent`] | embedded [`BranchRouter`], shared with the executable |
//!
//! The node answers a `{classification_id, reason, category_name}` object and
//! carries its own [`BranchRouter`]: the graph registers a conditional edge
//! through `router()`, and each `invoke` hands the session to that router
//! (`intent_detection_comp.py:209`), so the LLM's decision steers the edge —
//! the same seam `flow/branch_comp.rs` uses.
//!
//! # Divergences from Python (documented)
//!
//! - **`ctx` is `Option<&Value>`, not a `ModelContext`** — the C14/C15
//!   [`Executable`](crate::graph::executable::Executable) surface, exactly as
//!   `llm_comp.rs` records it. `_get_chat_history_from_context` therefore finds
//!   no message list and answers empty, and the two context writers are named
//!   no-ops. Upstream's `enable_history=False` default makes both inert there
//!   too. Consequence: `test_invoke_uses_completed_history_before_writing_current_turn`
//!   (`test_intent_detection_comp.py:118-176`) has no Rust analogue — its whole
//!   subject is the context window.
//! - **`error_msg=` renders through `error_msg`; `cause=` is dropped**
//!   (`_initialize_if_needed` and `_invoke_llm_and_get_result` both chain the
//!   original exception; `build_error_with_cause` would need a
//!   `std::error::Error`, and `BaseError` is not one). Same trade-off as
//!   `llm_comp.rs` / `flow/end_comp.rs`.
//! - **`IntentDetectionExecutable(config).set_router(router)` becomes
//!   `new(config, router)`.** Python's builder-style setter leaves `_router`
//!   `None`, which `invoke` would then dereference (`AttributeError`) — a state
//!   the two-argument constructor makes unrepresentable instead of inventing an
//!   error for it.
//! - **The executable is memoized and shared** (Python builds a fresh
//!   `IntentDetectionExecutable` on every `to_executable()` call, keeping only
//!   the router handle in common). Harmless — the executable holds per-run
//!   state only — and it is what lets the model-injection test seam
//!   (`IntentDetectionExecutable::inject_model`, `cfg(test)`) reach the node the
//!   graph actually runs.
//! - **`ast.literal_eval` → [`parse_python_literal`]**: JSON first, then a
//!   Python-literal normalisation (`True`/`False`/`None`, single-quoted
//!   strings). Literal forms outside that subset (escapes serde_json rejects,
//!   `1_000`, tuples, non-string dict keys) fall to the parse-failure branch
//!   where Python would have succeeded; the reason text still names the
//!   *refixed* output, as upstream's reassigned `result` does.
//! - **A non-`str` `class` value is an error, not a crash.** Python's
//!   `parsed_dict.get(CLASS).replace(...)` raises `AttributeError` straight out
//!   of `invoke`; the port reports
//!   `COMPONENT_INTENT_DETECTION_INVOKE_CALL_FAILED` instead. A non-`str`
//!   `reason` value (`IntentDetectionOutput(reason=…)` — pydantic rejects the
//!   int) is read leniently as `str()`.
//! - **`str()` of containers in the reason texts is reproduced by
//!   [`python_repr`] / [`python_list_repr`]** (`{'class': 'x'}` for the missing
//!   class, `['分类0', '分类1']` for the category list) — the one place in this
//!   package where Python's `repr` matters, hence the dedicated helper rather
//!   than `llm_comp.rs`'s JSON-container fallback.
//! - **`serde_json::Map` is `IndexMap`-backed** (the workspace enables
//!   `serde_json`'s `preserve_order`) → the dumped output object keeps
//!   insertion order, so the fields land in declaration order just as
//!   pydantic's `model_dump` emits them.
//! - **Logging.** Python's `workflow_logger.info(..., event_type=…, metadata={…})`
//!   becomes `log::info!(target: "openjiuwen::workflow", …)` with the event and
//!   metadata flattened into the message (C34.2's convention; the crate has no
//!   structured-logger port).
//! - **`IntentDetectionComponent(component_config=None)` has no Rust analogue** —
//!   the config is required (Python's `to_executable()` would fail on
//!   `None.category_name_list`).
//! - **`_get_intent_id_and_name` answers a tuple, not the `{classificationId,
//!   name}` dict** — the two keys are module constants upstream and the only
//!   caller unwraps them immediately, so they are not ported (see the
//!   constants block). Its `self._config.category_name_list[idx]` would raise
//!   `IndexError` on a desynchronised pair; the port answers the default name
//!   instead (the two lists are maintained together by
//!   `_append_default_category`, so the branch is unreachable through the
//!   public API).
//! - **Dead upstream members are not ported**: the unused constants
//!   (`LUI`/`NAME`/`MODEL`/`CATEGORY_LIST`/`MODEL_SOURCE`/`KG_*`/`FEW_SHOT_NUM`/
//!   `SEARCH_*` … — 26 names with no reader in v0.1.19) and `_pre_process`
//!   (324-327, whose body `_invoke_llm_and_get_result` inlines).
//!   `_validate_llm_parsed_result` (416-418) is kept with no in-file caller, and
//!   `add_component` does **not** register CNF branch targets — upstream's
//!   intent component skips the `hasattr(graph, 'register_branch_targets')`
//!   step that `flow/branch_comp.py:44-49` performs.

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use tokio::sync::OnceCell;

use crate::common::exception::{build_error_with_kv, BaseError, StatusCode};
use crate::common::user_config;
use crate::graph::base::Graph;
use crate::graph::executable::Executable;
use crate::models::message::{AssistantMessage, BaseMessage};
use crate::models::model::Model;
use crate::models::model_request_config::{ModelClientConfig, ModelRequestConfig};
use crate::models::prompt::PromptTemplate;
use crate::session::node_session_api::NodeSessionApi;
use crate::workflow::components::base::ComponentConfig;
use crate::workflow::components::component::{ComponentComposable, ComponentExecutable};
use crate::workflow::components::flow::BranchRouter;
use crate::workflow::components::llm::llm_comp::{
    py_truthy, python_list_repr, python_repr, python_str,
};

// ---- module constants (intent_detection_comp.py:25-70) ----

/// `CLASS` (intent_detection_comp.py:27).
const CLASS: &str = "class";
/// `REASON` (intent_detection_comp.py:28).
const REASON: &str = "reason";
/// `INPUT` (intent_detection_comp.py:29).
const INPUT: &str = "input";
/// `USER_PROMPT` (intent_detection_comp.py:30).
const USER_PROMPT: &str = "user_prompt";
/// `CATEGORY_INFO` (intent_detection_comp.py:31).
const CATEGORY_INFO: &str = "category_info";
/// `DEFAULT_CLASS` (intent_detection_comp.py:33).
const DEFAULT_CLASS: &str = "default_class";
/// `CHAT_HISTORY` (intent_detection_comp.py:34).
const CHAT_HISTORY: &str = "chat_history";
/// `EXAMPLE_CONTENT` (intent_detection_comp.py:35).
const EXAMPLE_CONTENT: &str = "example_content";
/// `ENABLE_HISTORY` (intent_detection_comp.py:36).
const ENABLE_HISTORY: &str = "enable_history";
/// `ENABLE_INPUT` (intent_detection_comp.py:37).
const ENABLE_INPUT: &str = "enable_input";
/// `CHAT_HISTORY_MAX_TURN` (intent_detection_comp.py:41).
const CHAT_HISTORY_MAX_TURN: &str = "chat_history_max_turn";
/// `current_inputs['global_intent_map']` (intent_detection_comp.py:307) — a
/// literal upstream, kept as a named constant here for symmetry.
const GLOBAL_INTENT_MAP: &str = "global_intent_map";
/// `CLASSIFICATION_DEFAULT_ID` (intent_detection_comp.py:67). The two key
/// constants beside it (`CLASSIFICATION_ID` = `"classificationId"`,
/// `CLASSIFICATION_NAME` = `"name"`) are not ported: the port's
/// [`IntentDetectionExecutable::get_intent_id_and_name`] answers the dict's two
/// values directly, so the keys never materialise (module divergences).
const CLASSIFICATION_DEFAULT_ID: i64 = 0;
/// `CLASSIFICATION_DEFAULT_NAME_ZH` (intent_detection_comp.py:69).
const CLASSIFICATION_DEFAULT_NAME_ZH: &str = "默认意图";
/// `CLASSIFICATION_DEFAULT_NAME_EN` (intent_detection_comp.py:70).
const CLASSIFICATION_DEFAULT_NAME_EN: &str = "Default intent";
/// `ROLE_MAP_ZH` (intent_detection_comp.py:36) — the history role labels.
const ROLE_MAP_ZH: [(&str, &str); 4] = [
    ("user", "用户"),
    ("assistant", "助手"),
    ("system", "系统"),
    ("tool", "工具"),
];
/// `ROLE_MAP_EN` (intent_detection_comp.py:47).
const ROLE_MAP_EN: [(&str, &str); 4] = [
    ("user", "User"),
    ("assistant", "Assistant"),
    ("system", "System"),
    ("tool", "Tool"),
];

/// `JSON_PARSE_FAIL_REASON_ZH` (intent_detection_comp.py:55) — 解析失败时的 reason 模板
const JSON_PARSE_FAIL_REASON_ZH: &str =
    r#"当前意图识别的输出:'{result}'格式不符合有效的JSON规范，导致解析失败，因此返回默认分类。"#;

/// `JSON_PARSE_FAIL_REASON_EN` (intent_detection_comp.py:56) — the same, `en`
const JSON_PARSE_FAIL_REASON_EN: &str = r#"The intent detection output '{result}' does not conform to valid JSON format, parsing failed, therefore default category is returned."#;

/// `CLASS_KEY_MISSING_REASON_ZH` (intent_detection_comp.py:58) — 缺少 `class` 键时的 reason 模板
const CLASS_KEY_MISSING_REASON_ZH: &str =
    r#"当前意图识别的输出 '{result}' 缺少必要的输出'class'分类信息，因此返回默认分类。"#;

/// `CLASS_KEY_MISSING_REASON_EN` (intent_detection_comp.py:59) — the same, `en`
const CLASS_KEY_MISSING_REASON_EN: &str = r#"The intent detection output '{result}' is missing the required 'class' classification field, therefore default category is returned."#;

/// `VALIDATION_FAIL_REASON_ZH` (intent_detection_comp.py:61) — 分类不在 `category_list` 时的 reason 模板
const VALIDATION_FAIL_REASON_ZH: &str = r#"当前意图识别的输出类别 '{intent_class}' 不在预定义的分类列表: '{category_list}'中，因此系统返回默认分类。"#;

/// `VALIDATION_FAIL_REASON_EN` (intent_detection_comp.py:62) — the same, `en`
const VALIDATION_FAIL_REASON_EN: &str = r#"The intent detection output class '{intent_class}' is not in the predefined category list: '{category_list}', therefore default category is returned."#;

// ---- AcceptLanguage + templates (intent_detection_comp.py:46-148) ----

/// `DEFAULT_SYSTEM_PROMPT_ZH` (intent_detection_comp.py:89) — 系统提示词（中文）
const DEFAULT_SYSTEM_PROMPT_ZH: &str = r#"你是一个识别用户输入意图的AI助手。"#;

/// `DEFAULT_SYSTEM_PROMPT_EN` (intent_detection_comp.py:90) — the same, `en`
const DEFAULT_SYSTEM_PROMPT_EN: &str =
    r#"You are an AI assistant that identifies user input intent."#;

/// `DEFAULT_USER_PROMPT_ZH` (intent_detection_comp.py:92) — 用户提示词模板（中文）——六个 `{{…}}` 占位符
const DEFAULT_USER_PROMPT_ZH: &str = r#"
{{user_prompt}}

当前可供选择的功能分类如下：
{{category_info}}

用户与助手的对话历史：
{{chat_history}}

当前输入：
{{input}}

请根据当前输入和对话历史分析并输出最适合的功能分类。输出格式为 JSON，包含以下两个字段：
class: 代表分类结果
reason: 说明为何选择该分类
例如: {"class": "分类xx", "reason": "当前输入xxx"}
请参考以下示例：
{{example_content}}
如果没有合适的分类，请输出 {{default_class}}。
"#;

/// `DEFAULT_USER_PROMPT_EN` (intent_detection_comp.py:113) — the same, `en`
const DEFAULT_USER_PROMPT_EN: &str = r#"
{{user_prompt}}

Available function categories:
{{category_info}}

Conversation history between user and assistant:
{{chat_history}}

Current input:
{{input}}

Please analyze the current input and conversation history, and output the most suitable function category. Output format is JSON with the following two fields:
class: represents the classification result
reason: explains why this classification was chosen
Example: {"class": "Category1", "reason": "Current input xxx"}
Please refer to the following examples:
{{example_content}}
If no suitable category exists, output {{default_class}}.
"#;

/// Python's `Literal['zh', 'en']` accept-language argument
/// (intent_detection_comp.py:162).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AcceptLanguage {
    /// `'zh'` — the upstream default.
    #[default]
    Zh,
    /// `'en'`.
    En,
}

impl AcceptLanguage {
    /// `'zh'` / `'en'`.
    pub fn as_str(&self) -> &'static str {
        match self {
            AcceptLanguage::Zh => "zh",
            AcceptLanguage::En => "en",
        }
    }
}

/// Python `get_default_template(accept_language)` (intent_detection_comp.py:135-148):
/// the system + user prompt pair for the language.
pub fn get_default_template(language: AcceptLanguage) -> PromptTemplate {
    match language {
        AcceptLanguage::En => PromptTemplate::from_messages(vec![
            system_message(DEFAULT_SYSTEM_PROMPT_EN),
            user_message(DEFAULT_USER_PROMPT_EN),
        ]),
        AcceptLanguage::Zh => PromptTemplate::from_messages(vec![
            system_message(DEFAULT_SYSTEM_PROMPT_ZH),
            user_message(DEFAULT_USER_PROMPT_ZH),
        ]),
    }
}

/// `SystemMessage(content=…)` as a [`BaseMessage`] (the shape
/// `models/prompt.rs` builds from).
fn system_message(content: &str) -> BaseMessage {
    BaseMessage {
        role: "system".to_string(),
        content: Value::String(content.to_string()),
        name: None,
        tool_call_id: None,
        tool_calls: None,
        reasoning_content: None,
        metadata: None,
    }
}

/// `UserMessage(content=…)` as a [`BaseMessage`].
fn user_message(content: &str) -> BaseMessage {
    BaseMessage {
        role: "user".to_string(),
        content: Value::String(content.to_string()),
        name: None,
        tool_call_id: None,
        tool_calls: None,
        reasoning_content: None,
        metadata: None,
    }
}

// ---- error builders (the `build_error(COMPONENT_INTENT_DETECTION_*, error_msg=…)` family) ----

/// `build_error(COMPONENT_INTENT_DETECTION_INVOKE_CALL_FAILED, error_msg=…)`
/// (intent_detection_comp.py:257-260, 351-356).
fn intent_invoke_call_failed(message: &str) -> BaseError {
    build_error_with_kv(
        StatusCode::ComponentIntentDetectionInvokeCallFailed,
        "",
        &[("error_msg", json!(message))],
    )
}

/// `build_error(COMPONENT_INTENT_DETECTION_LLM_INIT_FAILED, error_msg=…)`
/// (intent_detection_comp.py:269-273).
fn intent_llm_init_failed(message: &str) -> BaseError {
    build_error_with_kv(
        StatusCode::ComponentIntentDetectionLlmInitFailed,
        "",
        &[("error_msg", json!(message))],
    )
}

/// `build_error(COMPONENT_INTENT_DETECTION_INPUT_PARAM_ERROR, error_msg=…)`
/// (intent_detection_comp.py:299-303).
fn intent_input_param_error(message: &str) -> BaseError {
    build_error_with_kv(
        StatusCode::ComponentIntentDetectionInputParamError,
        "",
        &[("error_msg", json!(message))],
    )
}

// ---- config (intent_detection_comp.py:152-170) ----

/// Python `IntentDetectionCompConfig` (intent_detection_comp.py:152) — the
/// dataclass's `ComponentConfig` inheritance as composition (same shape as
/// `LLMCompConfig`).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct IntentDetectionCompConfig {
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
    /// `category_name_list` — the labels (the ids are generated).
    #[serde(default)]
    pub category_name_list: Vec<String>,
    /// `user_prompt`.
    #[serde(default)]
    pub user_prompt: String,
    /// `example_content` — the few-shot block, joined by a blank line.
    #[serde(default)]
    pub example_content: Vec<String>,
    /// `enable_history`.
    #[serde(default)]
    pub enable_history: bool,
    /// `chat_history_max_turn` — the dataclass default is `3`.
    #[serde(default = "default_chat_history_max_turn")]
    pub chat_history_max_turn: i64,
    /// `accept_language` — `Literal['zh', 'en']`, default `'zh'`.
    #[serde(default)]
    pub accept_language: AcceptLanguage,
}

fn default_chat_history_max_turn() -> i64 {
    3
}

impl Default for IntentDetectionCompConfig {
    /// The dataclass field defaults (`chat_history_max_turn = 3`, the rest
    /// zero/empty — `default_factory=list` for the two lists).
    fn default() -> Self {
        Self {
            base: ComponentConfig::default(),
            model_id: None,
            model_client_config: None,
            model_config: None,
            category_name_list: Vec::new(),
            user_prompt: String::new(),
            example_content: Vec::new(),
            enable_history: false,
            chat_history_max_turn: default_chat_history_max_turn(),
            accept_language: AcceptLanguage::default(),
        }
    }
}

/// Python `IntentDetectionDefaultConfig` (intent_detection_comp.py:165) — the
/// generated category vocabulary + the prompt template the executable derives
/// from the language.
pub struct IntentDetectionDefaultConfig {
    /// `category_list` — `分类0`/`Category0` (the default) followed by one
    /// entry per `category_name_list` item.
    pub category_list: Vec<String>,
    /// `intent_detection_template`.
    pub intent_detection_template: PromptTemplate,
    /// `default_class` — `分类0` / `Category0`.
    pub default_class: String,
    /// `enable_input` — always `True` upstream (dataclass default); kept as a
    /// field because the executable reads it.
    pub enable_input: bool,
}

impl Default for IntentDetectionDefaultConfig {
    /// The dataclass defaults: the `zh` template and `分类0`.
    fn default() -> Self {
        Self {
            category_list: Vec::new(),
            intent_detection_template: get_default_template(AcceptLanguage::Zh),
            default_class: "分类0".to_string(),
            enable_input: true,
        }
    }
}

// ---- IntentDetectionInput / IntentDetectionOutput (intent_detection_comp.py:173-181) ----

/// Python `IntentDetectionInput` (intent_detection_comp.py:173): `query: str`
/// with `extra='allow'` — extra keys are ignored, `query` is required and must
/// be a string (pydantic does not coerce an int here).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntentDetectionInput {
    /// `query`.
    pub query: String,
}

impl IntentDetectionInput {
    /// Python `IntentDetectionInput.model_validate(inputs)`. `Err` carries
    /// `ExceptionUtils.format_validation_error`'s text (`loc: msg` per error);
    /// only one field exists, so there is at most one line.
    pub fn model_validate(value: &Value) -> Result<Self, String> {
        let Value::Object(map) = value else {
            // Pydantic's model-level error has an empty `loc` (probed against
            // pydantic v2 for `'abc'` and `[1, 2]`).
            return Err(
                ": Input should be a valid dictionary or instance of IntentDetectionInput"
                    .to_string(),
            );
        };
        match map.get("query") {
            None => Err("query: Field required".to_string()),
            Some(Value::String(text)) => Ok(Self {
                query: text.clone(),
            }),
            Some(_) => Err("query: Input should be a valid string".to_string()),
        }
    }
}

/// Python `IntentDetectionOutput` (intent_detection_comp.py:178).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntentDetectionOutput {
    /// `classification_id`, default `-1`.
    #[serde(default = "default_classification_id")]
    pub classification_id: i64,
    /// `reason`, default `""`.
    #[serde(default)]
    pub reason: String,
    /// `category_name`, default `""`.
    #[serde(default)]
    pub category_name: String,
}

fn default_classification_id() -> i64 {
    -1
}

impl Default for IntentDetectionOutput {
    fn default() -> Self {
        Self {
            classification_id: default_classification_id(),
            reason: String::new(),
            category_name: String::new(),
        }
    }
}

impl IntentDetectionOutput {
    /// Python `model_dump(exclude_defaults=True)` (intent_detection_comp.py:333):
    /// only the fields differing from the model defaults, in insertion order
    /// (`serde_json::Map` is `IndexMap`-backed).
    pub fn model_dump_exclude_defaults(&self) -> Value {
        let defaults = Self::default();
        let mut map = Map::new();
        if self.classification_id != defaults.classification_id {
            map.insert(
                "classification_id".to_string(),
                json!(self.classification_id),
            );
        }
        if self.reason != defaults.reason {
            map.insert("reason".to_string(), json!(self.reason));
        }
        if self.category_name != defaults.category_name {
            map.insert("category_name".to_string(), json!(self.category_name));
        }
        Value::Object(map)
    }
}

// ---- `_refix_llm_output` + the literal parse (intent_detection_comp.py:196-205, 377-403) ----

/// `r'\{.*\}'` with `re.DOTALL` (intent_detection_comp.py:198).
fn json_block_regex() -> &'static Regex {
    static PATTERN: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    PATTERN.get_or_init(|| Regex::new(r"(?s)\{.*\}").expect("valid json block regex"))
}

/// `r'\d+'` (the `Category` normalisation, intent_detection_comp.py:396).
fn digits_regex() -> &'static Regex {
    static PATTERN: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    PATTERN.get_or_init(|| Regex::new(r"\d+").expect("valid digits regex"))
}

/// `re.search(r"Category\d+" | r"分类\d+", intent_class, re.IGNORECASE)`
/// (intent_detection_comp.py:394).
fn category_regex(language: AcceptLanguage) -> &'static Regex {
    static ZH: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    static EN: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    match language {
        AcceptLanguage::Zh => {
            ZH.get_or_init(|| Regex::new(r"(?i)分类\d+").expect("valid zh regex"))
        }
        AcceptLanguage::En => {
            EN.get_or_init(|| Regex::new(r"(?i)Category\d+").expect("valid en regex"))
        }
    }
}

/// Python `IntentDetectionExecutable._refix_llm_output`
/// (intent_detection_comp.py:196-205): the first `{…}` span (DOTALL, greedy —
/// first `{` through the last `}`, which is what `re.search` returns) with the
/// three lowercase keywords folded to their Python spellings. No match →
/// the input, unchanged.
pub fn refix_llm_output(input: &str) -> String {
    let Some(block) = json_block_regex().find(input) else {
        return input.to_string();
    };
    block
        .as_str()
        .replace("false", "False")
        .replace("true", "True")
        .replace("null", "None")
}

/// Python `ast.literal_eval` for the LLM-answer subset: plain JSON first, then
/// the Python-literal spellings (`True`/`False`/`None`, single-quoted strings).
/// `None` is upstream's `except Exception` arm.
pub fn parse_python_literal(text: &str) -> Option<Value> {
    if let Ok(value) = serde_json::from_str::<Value>(text) {
        return Some(value);
    }
    serde_json::from_str::<Value>(&normalize_python_literals(text)?).ok()
}

/// Rewrites a Python literal into JSON: `True`/`False`/`None` (and their
/// lowercase spellings, which `refix_llm_output` already produced) become
/// `true`/`false`/`null`, single-quoted strings become double-quoted ones.
/// `None` when a string literal is unterminated — a parse failure either way.
fn normalize_python_literals(text: &str) -> Option<String> {
    let mut out = String::with_capacity(text.len() + 8);
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            // A single-quoted Python string literal → a JSON string.
            '\'' => {
                out.push('"');
                loop {
                    match chars.next()? {
                        '\\' => match chars.next()? {
                            '\'' => out.push('\''),
                            escaped => {
                                out.push('\\');
                                out.push(escaped);
                            }
                        },
                        '"' => out.push_str("\\\""),
                        '\'' => {
                            out.push('"');
                            break;
                        }
                        other => out.push(other),
                    }
                }
            }
            // A double-quoted span is already JSON: copy it verbatim (an
            // apostrophe inside must not start a new string).
            '"' => {
                out.push('"');
                loop {
                    match chars.next()? {
                        '\\' => {
                            out.push('\\');
                            out.push(chars.next()?);
                        }
                        '"' => {
                            out.push('"');
                            break;
                        }
                        other => out.push(other),
                    }
                }
            }
            // An identifier: the three Python keywords (plus the lowercase
            // spellings) map onto their JSON form; anything else is copied so
            // serde_json rejects it, as `literal_eval` would.
            ch if ch.is_alphabetic() || ch == '_' => {
                let mut word = String::from(ch);
                while let Some(next) = chars.peek() {
                    if next.is_alphanumeric() || *next == '_' {
                        word.push(*next);
                        let _ = chars.next();
                    } else {
                        break;
                    }
                }
                out.push_str(match word.as_str() {
                    "True" | "true" => "true",
                    "False" | "false" => "false",
                    "None" | "null" => "null",
                    other => other,
                });
            }
            other => out.push(other),
        }
    }
    Some(out)
}

/// Python `tpl.format(**slots)` for the reason templates: one left-to-right
/// pass, so a substituted value is never rescanned (`str.format` semantics).
fn format_reason(template: &str, slots: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut index = 0;
    while index < template.len() {
        if template.as_bytes()[index] == b'{' {
            if let Some(end) = template[index..].find('}') {
                let key = &template[index + 1..index + end];
                if let Some((_, value)) = slots.iter().find(|(name, _)| *name == key) {
                    out.push_str(value);
                    index += end + 1;
                    continue;
                }
            }
        }
        match template[index..].chars().next() {
            Some(ch) => {
                out.push(ch);
                index += ch.len_utf8();
            }
            None => break,
        }
    }
    out
}

// ---- IntentDetectionExecutable (intent_detection_comp.py:184-460) ----

/// Python `IntentDetectionExecutable` (intent_detection_comp.py:184) — the
/// intent node's runtime: prompt the model for a `{class, reason}` object, map
/// the class onto the generated category list, and hand the session to the
/// embedded router.
pub struct IntentDetectionExecutable {
    /// Python `_config` (intent_detection_comp.py:191).
    config: IntentDetectionCompConfig,
    /// Python `_default_config` (intent_detection_comp.py:192).
    default_config: IntentDetectionDefaultConfig,
    /// Python `_session` — see the module divergences.
    session: Mutex<Option<NodeSessionApi>>,
    /// Python `_llm` + `_initialized` (intent_detection_comp.py:188-189), a
    /// `OnceCell` because upstream creates the model once and retries after a
    /// failure.
    llm: OnceCell<Arc<Model>>,
    /// Python `_router`, set through `set_router`
    /// (intent_detection_comp.py:193, 232-234).
    router: BranchRouter,
}

impl IntentDetectionExecutable {
    /// Python `__init__` (intent_detection_comp.py:186-195) with `set_router`
    /// folded into the constructor (module divergences): derive the category
    /// vocabulary, then prepend the default category to both lists.
    pub fn new(config: IntentDetectionCompConfig, router: BranchRouter) -> Self {
        let mut executable = Self {
            default_config: init_default_config_category_list(&config),
            config,
            session: Mutex::new(None),
            llm: OnceCell::new(),
            router,
        };
        executable.append_default_category();
        executable
    }

    /// Python's `_config` (no accessor upstream; kept for parity with
    /// `llm_comp.rs`).
    pub fn config(&self) -> &IntentDetectionCompConfig {
        &self.config
    }

    /// Python's `_default_config`.
    pub fn default_config(&self) -> &IntentDetectionDefaultConfig {
        &self.default_config
    }

    /// Test seam for Python's
    /// `patch.object(IntentDetectionExecutable, "_create_llm_instance")`
    /// (`test_intent_detection_comp.py:100-103`): install the model instance
    /// `_initialize_if_needed` would otherwise create. Ignored when a model is
    /// already installed.
    #[cfg(test)]
    pub(crate) fn inject_model(&self, model: Arc<Model>) {
        let _ = self.llm.set(model);
    }

    /// Python `post_commit` (intent_detection_comp.py:236-237).
    pub fn post_commit_flag(&self) -> bool {
        true
    }

    /// Python `set_router` (intent_detection_comp.py:232-234) — the handle the
    /// component shares with the graph.
    pub fn router(&self) -> &BranchRouter {
        &self.router
    }

    /// Python `_set_session` (intent_detection_comp.py:251-252) followed by the
    /// router's `set_session` from `invoke` (`:209`) — the two statements are
    /// one call here because the id pair the log lines read comes off the same
    /// session value that has to move into the cell (Rust's `NodeSessionApi` is
    /// not `Clone`). The router gets a clone of the node session whose `state`
    /// is the shared `Arc` (`session/internal.rs`), exactly as
    /// `flow/branch_comp.rs` wires it.
    fn set_session(&self, session: NodeSessionApi) -> (String, String) {
        let executable_id = session.executable_id().to_string();
        let session_id = session.session_id().to_string();
        let base: Arc<dyn crate::session::internal::BaseSession> =
            Arc::new(session.inner().clone());
        self.router.set_session(base);
        *self
            .session
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(session);
        (executable_id, session_id)
    }

    fn component_id(&self) -> String {
        self.session
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .as_ref()
            .map(|session| session.executable_id().to_string())
            .unwrap_or_default()
    }

    fn session_id(&self) -> String {
        self.session
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .as_ref()
            .map(|session| session.session_id().to_string())
            .unwrap_or_default()
    }

    /// Python `invoke` (intent_detection_comp.py:207-230).
    async fn invoke_impl(
        &self,
        inputs: &Value,
        session: NodeSessionApi,
        ctx: Option<&Value>,
    ) -> Result<Value, BaseError> {
        let (component_id, session_id) = self.set_session(session);
        self.initialize_if_needed().await?;
        let chat_history = self.get_chat_history_from_context(ctx);
        let current_inputs = self.prepare_detection_inputs(inputs, &chat_history)?;
        let llm_output = self.invoke_llm_and_get_result(&current_inputs).await?;
        log::info!(
            target: "openjiuwen::workflow",
            "Intent detection completed (component_id={}, component_type_str=IntentDetectionComponent, session_id={}, has_output={}, output_length={}, sensitive_mode={})",
            component_id,
            session_id,
            !llm_output.is_empty(),
            llm_output.chars().count(),
            user_config::is_sensitive()
        );
        self.write_user_message_to_context(inputs, ctx);
        self.write_assistant_message_to_context(&llm_output, ctx);
        self.parse_detection_result(&llm_output)
    }

    /// Python `_get_chat_history_from_context` (intent_detection_comp.py:239-245)
    /// — empty here: the context is an opaque `Value` (module divergences), so
    /// there is no `get_context_window(...).get_messages()` to read.
    fn get_chat_history_from_context(&self, _ctx: Option<&Value>) -> Vec<BaseMessage> {
        Vec::new()
    }

    /// Python `_get_category_info` (intent_detection_comp.py:247-249) —
    /// `zip` truncates to the shorter list, as upstream.
    fn category_info(&self) -> String {
        self.default_config
            .category_list
            .iter()
            .zip(self.config.category_name_list.iter())
            .map(|(category_id, category_name)| format!("{category_id}: {category_name}"))
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Python `_create_llm_instance` (intent_detection_comp.py:254-264): the
    /// direct `Model(client_config, model_config)`, or the resource-manager
    /// entry for `model_id` (through [`crate::global_model_registry`]).
    async fn create_llm_instance(&self) -> Result<Arc<Model>, BaseError> {
        let Some(model_id) = self.config.model_id.as_deref() else {
            let (Some(client_config), Some(model_config)) = (
                self.config.model_client_config.as_ref(),
                self.config.model_config.as_ref(),
            ) else {
                return Err(intent_invoke_call_failed("failed to create llm instance"));
            };
            let model = Model::new(client_config.clone(), Some(model_config.clone()))?;
            return Ok(Arc::new(model));
        };
        let Some(registry) = crate::global_model_registry::global() else {
            return Err(intent_invoke_call_failed("failed to create llm instance"));
        };
        let guard = registry.read().await;
        guard
            .get_model(model_id)
            .ok_or_else(|| intent_invoke_call_failed("failed to create llm instance"))
    }

    /// Python `_initialize_if_needed` (intent_detection_comp.py:266-275) — the
    /// failure wraps `_create_llm_instance`'s error and is not cached
    /// (`_initialized` stays false upstream, as the empty `OnceCell` does here).
    async fn initialize_if_needed(&self) -> Result<Arc<Model>, BaseError> {
        if let Some(model) = self.llm.get() {
            return Ok(model.clone());
        }
        let model = self
            .create_llm_instance()
            .await
            .map_err(|_| intent_llm_init_failed("failed to initialize llm if needed"))?;
        let _ = self.llm.set(model.clone());
        Ok(model)
    }

    /// Python `_prepare_detection_inputs` (intent_detection_comp.py:278-308).
    fn prepare_detection_inputs(
        &self,
        inputs: &Value,
        chat_history: &[BaseMessage],
    ) -> Result<Value, BaseError> {
        let mut current_inputs = Map::new();
        current_inputs.insert(USER_PROMPT.to_string(), json!(self.config.user_prompt));
        current_inputs.insert(CATEGORY_INFO.to_string(), json!(self.category_info()));
        current_inputs.insert(
            DEFAULT_CLASS.to_string(),
            json!(self.default_config.default_class),
        );
        current_inputs.insert(
            ENABLE_HISTORY.to_string(),
            json!(self.config.enable_history),
        );
        current_inputs.insert(
            ENABLE_INPUT.to_string(),
            json!(self.default_config.enable_input),
        );
        current_inputs.insert(
            EXAMPLE_CONTENT.to_string(),
            json!(self.config.example_content.join("\n\n")),
        );
        current_inputs.insert(
            CHAT_HISTORY_MAX_TURN.to_string(),
            json!(self.config.chat_history_max_turn),
        );
        current_inputs.insert(CHAT_HISTORY.to_string(), json!(""));

        if self.config.enable_history {
            let history = self.format_chat_history(chat_history);
            current_inputs.insert(CHAT_HISTORY.to_string(), json!(history));
        }

        if self.default_config.enable_input {
            let parsed = IntentDetectionInput::model_validate(inputs)
                .map_err(|error| intent_input_param_error(&error))?;
            // `intent_detection_input.query or ""` — an empty string stays empty.
            current_inputs.insert(INPUT.to_string(), json!(parsed.query));
        }

        current_inputs.insert(GLOBAL_INTENT_MAP.to_string(), json!([]));

        Ok(Value::Object(current_inputs))
    }

    /// Python `_format_chat_history` (intent_detection_comp.py:314-322) —
    /// including `chat_history[-n:]`'s quirk that `n == 0` slices from 0 (the
    /// whole list), not the last zero.
    fn format_chat_history(&self, chat_history: &[BaseMessage]) -> String {
        let role_map = if self.config.accept_language == AcceptLanguage::En {
            ROLE_MAP_EN
        } else {
            ROLE_MAP_ZH
        };
        let turn = self.config.chat_history_max_turn;
        let length = chat_history.len() as i64;
        let start = if turn == 0 {
            0
        } else if turn > 0 {
            (length - turn).max(0)
        } else {
            (-turn).min(length)
        };
        let mut out = String::new();
        for message in &chat_history[start as usize..] {
            if let Some((_, label)) = role_map.iter().find(|(role, _)| *role == message.role) {
                out.push_str(&format!("{label}: {}\n", message.content_str()));
            }
        }
        out
    }

    /// Python `_invoke_llm_and_get_result` (intent_detection_comp.py:336-375).
    async fn invoke_llm_and_get_result(&self, current_inputs: &Value) -> Result<String, BaseError> {
        let llm_inputs = self
            .default_config
            .intent_detection_template
            .format(Some(current_inputs))
            .map(|template| template.to_messages())?;
        let (component_id, session_id) = (self.component_id(), self.session_id());
        log::info!(
            target: "openjiuwen::workflow",
            "Intent detection LLM invoke started (component_id={}, component_type_str=IntentDetectionComponent, session_id={}, has_inputs={}, input_count={}, sensitive_mode={})",
            component_id,
            session_id,
            !llm_inputs.is_empty(),
            llm_inputs.len(),
            user_config::is_sensitive()
        );

        let model = self
            .llm
            .get()
            .cloned()
            .ok_or_else(|| intent_invoke_call_failed("failed to invoke llm and get result"))?;
        let content = match model.invoke_default(&llm_inputs, None).await {
            Ok(answer) => assistant_content(&answer),
            // Python's `cause=e` has no slot (module divergences).
            Err(_) => {
                return Err(intent_invoke_call_failed(
                    "failed to invoke llm and get result",
                ))
            }
        };

        log::info!(
            target: "openjiuwen::workflow",
            "Intent detection LLM invoke completed (component_id={}, component_type_str=IntentDetectionComponent, session_id={}, has_output={}, output_length={}, sensitive_mode={})",
            component_id,
            session_id,
            !content.is_empty(),
            content.chars().count(),
            user_config::is_sensitive()
        );
        Ok(content)
    }

    /// Python `_parse_detection_result` (intent_detection_comp.py:329-334).
    fn parse_detection_result(&self, llm_output: &str) -> Result<Value, BaseError> {
        let (intent_class, reason) = self.post_process_intent_detection(llm_output)?;
        let (classification_id, category_name) = self.get_intent_id_and_name(&intent_class);
        Ok(IntentDetectionOutput {
            classification_id,
            reason,
            category_name,
        }
        .model_dump_exclude_defaults())
    }

    /// Python `_post_process_intent_detection` (intent_detection_comp.py:377-414)
    /// — the literal parse, the `Category\d+` normalisation, and the
    /// category-list validation, all answerable as `(class, reason)`.
    fn post_process_intent_detection(&self, result: &str) -> Result<(String, String), BaseError> {
        let language = self.config.accept_language;
        let (json_fail, class_missing, validation_fail) = if language == AcceptLanguage::En {
            (
                JSON_PARSE_FAIL_REASON_EN,
                CLASS_KEY_MISSING_REASON_EN,
                VALIDATION_FAIL_REASON_EN,
            )
        } else {
            (
                JSON_PARSE_FAIL_REASON_ZH,
                CLASS_KEY_MISSING_REASON_ZH,
                VALIDATION_FAIL_REASON_ZH,
            )
        };
        let default_class = self.default_config.default_class.clone();

        let refixed = refix_llm_output(result);
        let Some(parsed) = parse_python_literal(&refixed) else {
            return Ok((
                default_class,
                format_reason(json_fail, &[("result", &refixed)]),
            ));
        };
        let Value::Object(mut parsed) = parsed else {
            return Ok((
                default_class,
                format_reason(json_fail, &[("result", &refixed)]),
            ));
        };

        // `if not parsed_dict.get(CLASS)` — the missing *and* the falsy value.
        if !parsed.get(CLASS).map(py_truthy).unwrap_or(false) {
            let rendered = python_repr(&Value::Object(parsed));
            return Ok((
                default_class,
                format_reason(class_missing, &[("result", &rendered)]),
            ));
        }
        let Some(class_text) = parsed.get(CLASS).and_then(Value::as_str) else {
            // Python raises `AttributeError` out of `invoke` here (module
            // divergences).
            return Err(intent_invoke_call_failed(
                "failed to post-process intent detection result",
            ));
        };
        let mut intent_class = class_text
            .replace('\n', "")
            .replace(' ', "")
            .replace('"', "")
            .replace('\'', "");

        if let Some(matched) = category_regex(language).find(&intent_class) {
            let matched = matched.as_str().to_string();
            let matched = if language == AcceptLanguage::En {
                match digits_regex().find(&matched) {
                    Some(digits) => format!("Category{}", digits.as_str()),
                    None => matched,
                }
            } else {
                matched
            };
            intent_class = matched.clone();
            parsed.insert(CLASS.to_string(), json!(matched));
        }

        if !self.default_config.category_list.contains(&intent_class) {
            let reason = format_reason(
                validation_fail,
                &[
                    ("intent_class", intent_class.as_str()),
                    (
                        "category_list",
                        python_list_repr(&self.default_config.category_list).as_str(),
                    ),
                ],
            );
            parsed.insert(CLASS.to_string(), json!(default_class));
            parsed.insert(REASON.to_string(), json!(reason));
            intent_class = default_class;
        }

        let reason = match parsed.get(REASON) {
            Some(Value::String(text)) => text.clone(),
            Some(other) => python_str(other),
            None => String::new(),
        };
        Ok((intent_class, reason))
    }

    /// Python `_validate_llm_parsed_result` (intent_detection_comp.py:416-418) —
    /// no in-file caller upstream; kept as the declared API.
    pub fn validate_llm_parsed_result(&self, result: &str) -> bool {
        self.default_config
            .category_list
            .iter()
            .any(|category| category == result)
    }

    /// Python `_append_default_category` (intent_detection_comp.py:420-424).
    fn append_default_category(&mut self) {
        let default_name = if self.config.accept_language == AcceptLanguage::En {
            CLASSIFICATION_DEFAULT_NAME_EN
        } else {
            CLASSIFICATION_DEFAULT_NAME_ZH
        };
        self.default_config
            .category_list
            .insert(0, self.default_config.default_class.clone());
        self.config
            .category_name_list
            .insert(0, default_name.to_string());
    }

    /// Python `_get_intent_id_and_name` (intent_detection_comp.py:426-433) —
    /// `(classification_id, category_name)`; the `{classificationId, name}`
    /// dict's two values (module divergences: the key constants are not ported,
    /// and a desynchronised name list answers the default name where Python
    /// would raise `IndexError`).
    fn get_intent_id_and_name(&self, intent_class: &str) -> (i64, String) {
        let default_name = if self.config.accept_language == AcceptLanguage::En {
            CLASSIFICATION_DEFAULT_NAME_EN
        } else {
            CLASSIFICATION_DEFAULT_NAME_ZH
        };
        let index = self
            .default_config
            .category_list
            .iter()
            .position(|category| category == intent_class);
        match index {
            // Python's `next(..., -1)` + `if idx > -1`.
            Some(index) => (
                index as i64,
                self.config
                    .category_name_list
                    .get(index)
                    .cloned()
                    .unwrap_or_else(|| default_name.to_string()),
            ),
            None => (CLASSIFICATION_DEFAULT_ID, default_name.to_string()),
        }
    }

    /// Python `_write_user_message_to_context` (intent_detection_comp.py:446-454)
    /// — a no-op here (module divergences).
    fn write_user_message_to_context(&self, _inputs: &Value, _ctx: Option<&Value>) {}

    /// Python `_write_assistant_message_to_context` (intent_detection_comp.py:456-460)
    /// — a no-op here (module divergences).
    fn write_assistant_message_to_context(&self, _content: &str, _ctx: Option<&Value>) {}
}

/// Python `_init_default_config_category_list` (intent_detection_comp.py:435-444):
/// the language's template + `分类0`/`Category0` default, then one generated
/// category per configured name.
fn init_default_config_category_list(
    config: &IntentDetectionCompConfig,
) -> IntentDetectionDefaultConfig {
    let language = config.accept_language;
    let prefix = if language == AcceptLanguage::En {
        "Category"
    } else {
        "分类"
    };
    let mut default_config = IntentDetectionDefaultConfig {
        category_list: Vec::new(),
        intent_detection_template: get_default_template(language),
        default_class: format!("{prefix}0"),
        enable_input: true,
    };
    for index in 1..=config.category_name_list.len() {
        default_config
            .category_list
            .push(format!("{prefix}{index}"));
    }
    default_config
}

/// Python `llm_output.content` of the batch answer (`AssistantMessage`).
fn assistant_content(message: &AssistantMessage) -> String {
    message.content_str()
}

#[async_trait]
impl ComponentExecutable for IntentDetectionExecutable {
    /// Python `invoke` (intent_detection_comp.py:207-230).
    async fn invoke(
        &self,
        inputs: Value,
        session: NodeSessionApi,
        ctx: Option<&Value>,
    ) -> Result<Value, BaseError> {
        self.invoke_impl(&inputs, session, ctx).await
    }

    /// Python `post_commit` (intent_detection_comp.py:236-237).
    fn post_commit(&self) -> bool {
        self.post_commit_flag()
    }

    /// The `component_type_str` of the two log lines
    /// (intent_detection_comp.py:213, 341).
    fn component_type(&self) -> &str {
        "IntentDetectionComponent"
    }

    fn class_name(&self) -> &str {
        "IntentDetectionExecutable"
    }
}

// ---- IntentDetectionComponent (intent_detection_comp.py:463-490) ----

/// Python `IntentDetectionComponent` (intent_detection_comp.py:463) — the
/// graph-construction holder: it owns the [`BranchRouter`] and hands it to the
/// executable it builds.
pub struct IntentDetectionComponent {
    config: IntentDetectionCompConfig,
    /// Python `_router = BranchRouter()` (intent_detection_comp.py:468) — the
    /// bare default reports no trace (`branch_router.py:42`).
    router: BranchRouter,
    /// Python's lazy `_executable` (intent_detection_comp.py:465, 470-474) —
    /// memoized (module divergences).
    executable: Mutex<Option<Arc<IntentDetectionExecutable>>>,
}

impl IntentDetectionComponent {
    /// Python `__init__` (intent_detection_comp.py:464-468). The config is
    /// required (module divergences).
    pub fn new(component_config: IntentDetectionCompConfig) -> Self {
        Self {
            config: component_config,
            router: BranchRouter::default(),
            executable: Mutex::new(None),
        }
    }

    /// Python's `executable` property (intent_detection_comp.py:470-474):
    /// build the [`IntentDetectionExecutable`] once and reuse it (it shares
    /// this component's router handle).
    pub fn executable(&self) -> Arc<IntentDetectionExecutable> {
        if let Some(executable) = self
            .executable
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
        {
            return executable;
        }
        let executable = Arc::new(IntentDetectionExecutable::new(
            self.config.clone(),
            self.router.clone(),
        ));
        *self
            .executable
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(executable.clone());
        executable
    }

    /// Python `add_branch` (intent_detection_comp.py:483-487) — unlike
    /// `flow/branch_comp.rs`, upstream's intent component applies no emptiness
    /// guards; the bare string is normalised to a one-element list and the
    /// router's own errors are the only failure.
    pub fn add_branch(
        &self,
        condition: crate::workflow::components::flow::BranchCondition,
        target: impl Into<crate::workflow::components::flow::BranchTarget>,
        branch_id: Option<&str>,
    ) -> Result<(), BaseError> {
        self.router.add_branch(condition, target, branch_id)
    }

    /// Python `router` (intent_detection_comp.py:489-490).
    pub fn router(&self) -> &BranchRouter {
        &self.router
    }
}

impl ComponentComposable for IntentDetectionComponent {
    /// Python `add_component` (intent_detection_comp.py:476-478): the node, then
    /// the conditional edge. No CNF branch targets (module divergences).
    fn add_component(
        &self,
        graph: &mut dyn Graph,
        node_id: &str,
        wait_for_all: bool,
    ) -> Result<(), BaseError> {
        graph.add_node(node_id, self.to_executable(), wait_for_all)?;
        graph.add_conditional_edges(node_id, Arc::new(self.router.clone()))?;
        Ok(())
    }

    /// Python `to_executable` (intent_detection_comp.py:480-481) — the
    /// memoized executable.
    fn to_executable(&self) -> Arc<dyn Executable> {
        self.executable()
    }

    /// Python `isinstance(component, IntentDetectionComponent)`
    /// (`drawable.py:77`).
    fn as_intent_detection_component(&self) -> Option<&IntentDetectionComponent> {
        Some(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::pin::Pin;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use futures::Stream;

    use crate::graph::pregel::router::Selector;
    use crate::graph::PregelGraph;
    use crate::models::chunk::AssistantMessageChunk;
    use crate::models::model_clients::client::BaseModelClient;
    use crate::session::internal::NodeSession;
    use crate::tools::tool_info::ToolInfo;
    use crate::workflow::components::condition::testing::mock_session;
    use crate::workflow::components::flow::BranchCondition;

    /// Python's `AsyncMock` for `Model.invoke` (`test_intent_detection_comp.py:101-102`):
    /// the canned answer plus a call counter (`llm_mock.invoke.assert_called_once()`).
    struct FakeClient {
        answer: String,
        calls: Arc<AtomicUsize>,
    }

    impl FakeClient {
        /// The client plus the counter the test reads.
        fn new(answer: &str) -> (Self, Arc<AtomicUsize>) {
            let calls = Arc::new(AtomicUsize::new(0));
            (
                Self {
                    answer: answer.to_string(),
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
            self.calls.fetch_add(1, Ordering::SeqCst);
            Ok(AssistantMessage::new(&self.answer))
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

    /// A `Model` whose batch answer is `answer` (the `_create_llm_instance`
    /// patch's stand-in).
    fn fake_model(answer: &str) -> Arc<Model> {
        Arc::new(Model::with_client(
            Box::new(FakeClient::new(answer).0),
            fake_model_client_config(),
            Some(fake_model_request_config()),
        ))
    }

    /// `_create_model_request_config` (`test_intent_detection_comp.py:44-50`).
    fn fake_model_request_config() -> ModelRequestConfig {
        ModelRequestConfig {
            temperature: 0.7,
            top_p: 0.9,
            ..ModelRequestConfig::new("gpt-3.5-turbo")
        }
    }

    /// `_create_model_client_config` (`test_intent_detection_comp.py:53-63`).
    fn fake_model_client_config() -> ModelClientConfig {
        ModelClientConfig::new("OpenAI", "sk-fake", "https://api.openai.com/v1")
    }

    /// `fake_config` (`test_intent_detection_comp.py:81-89`).
    fn fake_config() -> IntentDetectionCompConfig {
        IntentDetectionCompConfig {
            user_prompt: "请判断用户意图".to_string(),
            category_name_list: vec!["name1".into(), "name2".into(), "name3".into()],
            model_config: Some(fake_model_request_config()),
            model_client_config: Some(fake_model_client_config()),
            ..Default::default()
        }
    }

    /// The `accept_language='en'` config of `test_invoke_success_accept_language_en`.
    fn english_config(category_name_list: &[&str]) -> IntentDetectionCompConfig {
        IntentDetectionCompConfig {
            user_prompt: "Determine user intent".to_string(),
            category_name_list: category_name_list
                .iter()
                .map(|name| name.to_string())
                .collect(),
            model_config: Some(fake_model_request_config()),
            model_client_config: Some(fake_model_client_config()),
            accept_language: AcceptLanguage::En,
            ..Default::default()
        }
    }

    /// `fake_ctx` (`test_intent_detection_comp.py:66-68`): `Session(NodeSession(…, "test-id"))`.
    fn node_ctx() -> NodeSessionApi {
        let (session, _state) = mock_session();
        NodeSessionApi::new(NodeSession::new(session, "test-id", None, false), false)
    }

    /// The Rust seam for `patch.object(IntentDetectionExecutable, "_create_llm_instance")`:
    /// an executable with the canned-answer model installed.
    fn executable(
        config: IntentDetectionCompConfig,
        answer: &str,
    ) -> Arc<IntentDetectionExecutable> {
        let exe = Arc::new(IntentDetectionExecutable::new(
            config,
            BranchRouter::default(),
        ));
        exe.inject_model(fake_model(answer));
        exe
    }

    /// [`executable`] plus the `invoke` counter behind it.
    fn executable_with_counter(
        config: IntentDetectionCompConfig,
        answer: &str,
    ) -> (Arc<IntentDetectionExecutable>, Arc<AtomicUsize>) {
        let (client, calls) = FakeClient::new(answer);
        let exe = Arc::new(IntentDetectionExecutable::new(
            config,
            BranchRouter::default(),
        ));
        exe.inject_model(Arc::new(Model::with_client(
            Box::new(client),
            fake_model_client_config(),
            Some(fake_model_request_config()),
        )));
        (exe, calls)
    }

    // ---- TestIntentDetectionExecutableInvoke (test_intent_detection_comp.py:91-176) ----

    #[tokio::test]
    async fn test_invoke_success() {
        // test_intent_detection_comp.py:92-106.
        let (exe, calls) =
            executable_with_counter(fake_config(), r#"{"class": "分类2", "reason": "ok"}"#);
        let output = exe
            .invoke(
                json!({"query": "你好"}),
                node_ctx(),
                Some(&json!({})), // Python's `context=Mock()`
            )
            .await
            .expect("invoke");
        assert_eq!(output["category_name"], json!("name2"));
        assert_eq!(output["classification_id"], json!(2));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn test_invoke_success_accept_language_en() {
        // test_intent_detection_comp.py:109-126.
        let exe = executable(
            english_config(&["weather", "travel", "other"]),
            r#"{"class": "Category2", "reason": "User asks about travel"}"#,
        );
        let output = exe
            .invoke(
                json!({"query": "I want to travel"}),
                node_ctx(),
                Some(&json!({})),
            )
            .await
            .expect("invoke");
        assert_eq!(output["category_name"], json!("travel"));
        assert_eq!(output["classification_id"], json!(2));
    }

    #[tokio::test]
    async fn test_invoke_success_accept_language_en_case_insensitive() {
        // test_intent_detection_comp.py:129-146 — `category1` must match
        // `Category1` (the `re.IGNORECASE` in the pattern).
        let exe = executable(
            english_config(&["weather"]),
            r#"{"class": "category1", "reason": "weather query"}"#,
        );
        let output = exe
            .invoke(
                json!({"query": "What is the weather"}),
                node_ctx(),
                Some(&json!({})),
            )
            .await
            .expect("invoke");
        assert_eq!(output["category_name"], json!("weather"));
        assert_eq!(output["classification_id"], json!(1));
    }

    // ---- the config / default-config derivations ----

    #[test]
    fn default_config_generates_the_category_vocabulary() {
        // `_init_default_config_category_list` + `_append_default_category`
        // (intent_detection_comp.py:435-444, 420-424).
        let exe = IntentDetectionExecutable::new(fake_config(), BranchRouter::default());
        assert_eq!(
            exe.default_config().category_list,
            vec!["分类0", "分类1", "分类2", "分类3"]
        );
        assert_eq!(exe.default_config().default_class, "分类0");
        assert!(exe.default_config().enable_input);
        // `_append_default_category` also prepends the name on the config.
        assert_eq!(
            exe.config().category_name_list,
            vec!["默认意图", "name1", "name2", "name3"]
        );
        assert_eq!(
            exe.category_info(),
            "分类0: 默认意图\n分类1: name1\n分类2: name2\n分类3: name3"
        );

        // The `en` spelling.
        let en = IntentDetectionExecutable::new(
            IntentDetectionCompConfig {
                category_name_list: vec!["weather".into(), "travel".into()],
                accept_language: AcceptLanguage::En,
                ..Default::default()
            },
            BranchRouter::default(),
        );
        assert_eq!(
            en.default_config().category_list,
            vec!["Category0", "Category1", "Category2"]
        );
        assert_eq!(en.default_config().default_class, "Category0");
        assert_eq!(
            en.config().category_name_list,
            vec!["Default intent", "weather", "travel"]
        );

        // No configured names → only the default category.
        let bare = IntentDetectionExecutable::new(
            IntentDetectionCompConfig::default(),
            BranchRouter::default(),
        );
        assert_eq!(bare.default_config().category_list, vec!["分类0"]);
    }

    #[test]
    fn get_intent_id_and_name_maps_the_generated_ids() {
        // `_get_intent_id_and_name` (intent_detection_comp.py:426-433).
        let exe = IntentDetectionExecutable::new(fake_config(), BranchRouter::default());
        assert_eq!(
            exe.get_intent_id_and_name("分类2"),
            (2, "name2".to_string())
        );
        assert_eq!(
            exe.get_intent_id_and_name("分类0"),
            (0, "默认意图".to_string())
        );
        // An unknown class cannot come out of `_post_process` (it substitutes
        // the default), but the fallback is Python's `idx == -1` branch.
        assert_eq!(
            exe.get_intent_id_and_name("分类9"),
            (0, "默认意图".to_string())
        );
        assert!(exe.validate_llm_parsed_result("分类1"));
        assert!(!exe.validate_llm_parsed_result("分类9"));
    }

    #[test]
    fn intent_detection_input_matches_model_validate() {
        // `IntentDetectionInput` (intent_detection_comp.py:173-175), with the
        // `format_validation_error` texts probed against pydantic v2.
        assert_eq!(
            IntentDetectionInput::model_validate(&json!({"query": "hi", "extra": 1}))
                .expect("extra is allowed"),
            IntentDetectionInput {
                query: "hi".to_string()
            }
        );
        assert_eq!(
            IntentDetectionInput::model_validate(&json!({})).expect_err("required"),
            "query: Field required"
        );
        assert_eq!(
            IntentDetectionInput::model_validate(&json!({"query": 5})).expect_err("not a string"),
            "query: Input should be a valid string"
        );
        assert_eq!(
            IntentDetectionInput::model_validate(&json!([1, 2])).expect_err("not a dict"),
            ": Input should be a valid dictionary or instance of IntentDetectionInput"
        );
    }

    #[test]
    fn output_dump_excludes_the_defaults() {
        // `model_dump(exclude_defaults=True)` (intent_detection_comp.py:333).
        assert_eq!(
            IntentDetectionOutput::default().model_dump_exclude_defaults(),
            json!({})
        );
        assert_eq!(
            IntentDetectionOutput {
                classification_id: 2,
                reason: String::new(),
                category_name: "name2".to_string(),
            }
            .model_dump_exclude_defaults(),
            json!({"classification_id": 2, "category_name": "name2"})
        );
        assert_eq!(
            IntentDetectionOutput {
                classification_id: -1,
                reason: "why".to_string(),
                category_name: String::new(),
            }
            .model_dump_exclude_defaults(),
            json!({"reason": "why"})
        );
    }

    // ---- the literal plumbing ----

    #[test]
    fn refix_llm_output_extracts_the_first_brace_block() {
        // `_refix_llm_output` (intent_detection_comp.py:196-205).
        assert_eq!(
            refix_llm_output("prefix {\"class\": \"分类1\"} suffix"),
            "{\"class\": \"分类1\"}"
        );
        // DOTALL: the block may span lines, and greedy: through the last `}`.
        assert_eq!(refix_llm_output("a {\n b } c { d }"), "{\n b } c { d }");
        // The three keyword rewrites.
        assert_eq!(
            refix_llm_output("{\"ok\": true, \"x\": null, \"y\": false}"),
            "{\"ok\": True, \"x\": None, \"y\": False}"
        );
        // No `{`, and a `}` before the first `{` → unchanged.
        assert_eq!(refix_llm_output("no json here"), "no json here");
        assert_eq!(refix_llm_output("} then {"), "} then {");
    }

    #[test]
    fn parse_python_literal_accepts_json_and_python_spellings() {
        assert_eq!(
            parse_python_literal(r#"{"class": "x"}"#).expect("json"),
            json!({"class": "x"})
        );
        // Single quotes, True/False/None — the post-`refix` spelling.
        assert_eq!(
            parse_python_literal("{'class': 'x', 'ok': True, 'skip': None, 'n': False}")
                .expect("python literal"),
            json!({"class": "x", "ok": true, "skip": null, "n": false})
        );
        // Lowercase keywords too (a caller that skipped `refix_llm_output`).
        assert_eq!(
            parse_python_literal("{'ok': true}").expect("lowercase"),
            json!({"ok": true})
        );
        // An apostrophe inside a double-quoted string does not start one.
        assert_eq!(
            parse_python_literal(r#"{"a": "it's"}"#).expect("apostrophe"),
            json!({"a": "it's"})
        );
        // Escapes inside a single-quoted string.
        assert_eq!(
            parse_python_literal(r"{'a': 'it\'s'}").expect("escaped quote"),
            json!({"a": "it's"})
        );
        // Unparseable → None (Python's `except Exception`).
        assert!(parse_python_literal("分类1").is_none());
        assert!(parse_python_literal("{'a': 'unterminated}").is_none());
    }

    // ---- TestIntentDetectionPostProcess (the reason texts + validation) ----

    #[test]
    fn post_process_returns_the_parsed_class_and_reason() {
        let exe = IntentDetectionExecutable::new(fake_config(), BranchRouter::default());
        assert_eq!(
            exe.post_process_intent_detection(r#"{"class": "分类1", "reason": "because"}"#)
                .expect("parsed"),
            ("分类1".to_string(), "because".to_string())
        );
        // The class is stripped of whitespace/quotes (intent_detection_comp.py:392).
        assert_eq!(
            exe.post_process_intent_detection("{\"class\": \" 分类1 \\n\"}")
                .expect("parsed"),
            ("分类1".to_string(), String::new())
        );
    }

    #[test]
    fn post_process_falls_back_on_unparseable_output() {
        // The `JSON_PARSE_FAIL_REASON_ZH` branch, naming the *refixed* text.
        let exe = IntentDetectionExecutable::new(fake_config(), BranchRouter::default());
        let (intent_class, reason) = exe
            .post_process_intent_detection("not a json at all")
            .expect("default");
        assert_eq!(intent_class, "分类0");
        assert_eq!(
            reason,
            "当前意图识别的输出:'not a json at all'格式不符合有效的JSON规范，导致解析失败，因此返回默认分类。"
        );

        // `en` uses the English text.
        let en =
            IntentDetectionExecutable::new(english_config(&["weather"]), BranchRouter::default());
        let (intent_class, reason) = en
            .post_process_intent_detection("[1, 2, 3]")
            .expect("default");
        assert_eq!(intent_class, "Category0");
        assert_eq!(
            reason,
            "The intent detection output '[1, 2, 3]' does not conform to valid JSON format, parsing failed, therefore default category is returned."
        );
    }

    #[test]
    fn post_process_reports_a_missing_class_key() {
        // `CLASS_KEY_MISSING_REASON_ZH` — the `{result}` slot is Python's
        // `str(dict)` (`python_repr`).
        let exe = IntentDetectionExecutable::new(fake_config(), BranchRouter::default());
        let (intent_class, reason) = exe
            .post_process_intent_detection(r#"{"reason": "no class here"}"#)
            .expect("default");
        assert_eq!(intent_class, "分类0");
        assert_eq!(
            reason,
            "当前意图识别的输出 '{'reason': 'no class here'}' 缺少必要的输出'class'分类信息，因此返回默认分类。"
        );

        // The falsy-value form of `if not parsed_dict.get(CLASS)`.
        let (_intent_class, reason) = exe
            .post_process_intent_detection(r#"{"class": "", "reason": "empty"}"#)
            .expect("default");
        assert!(reason.contains("缺少必要的输出'class'分类信息"), "{reason}");
    }

    #[test]
    fn post_process_reports_a_class_outside_the_category_list() {
        // `VALIDATION_FAIL_REASON_ZH` with the Python `str(list)` slot, and the
        // class replaced by the default (intent_detection_comp.py:405-411).
        let exe = IntentDetectionExecutable::new(fake_config(), BranchRouter::default());
        let (intent_class, reason) = exe
            .post_process_intent_detection(r#"{"class": "分类9", "reason": "out of range"}"#)
            .expect("default");
        assert_eq!(intent_class, "分类0");
        assert_eq!(
            reason,
            "当前意图识别的输出类别 '分类9' 不在预定义的分类列表: '['分类0', '分类1', '分类2', '分类3']'中，因此系统返回默认分类。"
        );
    }

    #[test]
    fn post_process_normalises_the_category_spelling() {
        // `re.IGNORECASE` + the `Category{digits}` rewrite (intent_detection_comp.py:394-401).
        let en = IntentDetectionExecutable::new(
            english_config(&["weather", "travel"]),
            BranchRouter::default(),
        );
        assert_eq!(
            en.post_process_intent_detection(r#"{"class": "CATEGORY1xxx", "reason": "r"}"#)
                .expect("normalised"),
            ("Category1".to_string(), "r".to_string())
        );
        // A `class` with no `Category\d+` match stays as-is → validation fails.
        let (intent_class, _reason) = en
            .post_process_intent_detection(r#"{"class": "weather", "reason": "r"}"#)
            .expect("default");
        assert_eq!(intent_class, "Category0");
    }

    #[test]
    fn post_process_rejects_a_non_string_class() {
        // Python raises `AttributeError` here (module divergences).
        let exe = IntentDetectionExecutable::new(fake_config(), BranchRouter::default());
        let error = exe
            .post_process_intent_detection(r#"{"class": 2, "reason": "r"}"#)
            .expect_err("non-string class");
        assert_eq!(
            error.code(),
            StatusCode::ComponentIntentDetectionInvokeCallFailed.code()
        );
    }

    #[test]
    fn post_process_reads_a_non_string_reason_leniently() {
        // `IntentDetectionOutput(reason=5)` would raise in pydantic; the port
        // reads `str()` (module divergences).
        let exe = IntentDetectionExecutable::new(fake_config(), BranchRouter::default());
        let (intent_class, reason) = exe
            .post_process_intent_detection(r#"{"class": "分类1", "reason": 5}"#)
            .expect("parsed");
        assert_eq!(intent_class, "分类1");
        assert_eq!(reason, "5");
    }

    #[test]
    fn parse_detection_result_completes_the_output() {
        // `_parse_detection_result` (intent_detection_comp.py:329-334).
        let exe = IntentDetectionExecutable::new(fake_config(), BranchRouter::default());
        assert_eq!(
            exe.parse_detection_result(r#"{"class": "分类2", "reason": "ok"}"#)
                .expect("output"),
            json!({"classification_id": 2, "category_name": "name2", "reason": "ok"})
        );
        // The fail path still lands on the default category (index 0).
        assert_eq!(
            exe.parse_detection_result("garbage").expect("output"),
            json!({
                "classification_id": 0,
                "category_name": "默认意图",
                "reason": "当前意图识别的输出:'garbage'格式不符合有效的JSON规范，导致解析失败，因此返回默认分类。"
            })
        );
    }

    #[test]
    fn format_chat_history_follows_the_role_map_and_slice() {
        // `_format_chat_history` (intent_detection_comp.py:314-322).
        let exe = IntentDetectionExecutable::new(
            IntentDetectionCompConfig {
                enable_history: true,
                chat_history_max_turn: 2,
                ..fake_config()
            },
            BranchRouter::default(),
        );
        let history = vec![
            user_message("first"),
            assistant_message("second"),
            user_message("third"),
        ];
        // The last two turns, labelled in Chinese, one per line.
        assert_eq!(
            exe.format_chat_history(&history),
            "助手: second\n用户: third\n"
        );

        // An unmapped role contributes nothing.
        let mut unknown = user_message("hi");
        unknown.role = "unknown".to_string();
        assert_eq!(exe.format_chat_history(&[unknown]), "");
    }

    /// A `BaseMessage` with the assistant role (the history fixture).
    fn assistant_message(content: &str) -> BaseMessage {
        BaseMessage {
            role: "assistant".to_string(),
            content: Value::String(content.to_string()),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        }
    }

    // ---- config defaults / wiring ----

    #[test]
    fn config_defaults_match_the_dataclass() {
        let config = IntentDetectionCompConfig::default();
        assert_eq!(config.chat_history_max_turn, 3);
        assert_eq!(config.accept_language, AcceptLanguage::Zh);
        assert_eq!(AcceptLanguage::En.as_str(), "en");
        assert!(!config.enable_history);
    }

    // ---- IntentDetectionComponent (test_intent_detection_comp.py:178-275) ----

    #[test]
    fn add_component_registers_the_node_and_the_conditional_edge() {
        // `add_component` (intent_detection_comp.py:476-478). The node is
        // registered with the memoized executable, and the router reaches the
        // graph as `Router` (no branch targets — upstream skips them).
        let component = IntentDetectionComponent::new(fake_config());
        // `isinstance(component, IntentDetectionComponent)` (`drawable.py:77`)
        // — the visualizer reaches the router through this probe.
        assert!(component.as_intent_detection_component().is_some());
        component
            .add_branch(
                BranchCondition::Expression("${intent.classification_id} == 2".into()),
                vec!["end"],
                Some("查询天气分支"),
            )
            .expect("branch");

        let mut graph = PregelGraph::new();
        component
            .add_component(&mut graph, "intent", false)
            .expect("add component");

        assert!(graph.get_nodes().contains_key("intent"));
        let exec = graph.get_nodes()["intent"]
            .executable()
            .expect("the vertex holds an executable");
        assert_eq!(exec.class_name(), "IntentDetectionExecutable");
        assert!(exec.post_commit());
        // The CNF branch-target step `flow/branch_comp.py` performs is not
        // taken by this component.
        assert!(graph.branch_targets_of("intent").is_none());
    }

    #[tokio::test]
    async fn the_graph_executable_shares_the_components_router() {
        // `to_executable()` hands the executable *this* router handle, so the
        // session `invoke` stores is visible on the component's router — the
        // select path the graph's conditional edge uses.
        let component = IntentDetectionComponent::new(fake_config());
        component
            .add_branch(
                BranchCondition::Expression("${intent.classification_id} == 2".into()),
                vec!["end"],
                None,
            )
            .expect("branch");
        let exe = component.executable();
        exe.inject_model(fake_model(r#"{"class": "分类2", "reason": "ok"}"#));

        let mut graph = PregelGraph::new();
        component
            .add_component(&mut graph, "intent", false)
            .expect("add component");
        let exec = graph.get_nodes()["intent"]
            .executable()
            .expect("the vertex holds an executable");

        let (session, state) = mock_session();
        state.set_global("intent.classification_id", json!(2));
        let node = NodeSession::new(session, "intent", Some("IntentDetectionComponent"), false);
        let output = exec
            .on_invoke(json!({"query": "天气"}), Arc::new(node), None)
            .await
            .expect("on_invoke");
        assert_eq!(
            output,
            json!({"classification_id": 2, "category_name": "name2", "reason": "ok"})
        );

        // The same handle the graph got now carries the session, and the edge
        // resolves against the committed output.
        assert!(component.router().session().is_some());
        assert_eq!(
            component.router().select().await.expect("select"),
            vec!["end"]
        );
    }

    #[tokio::test]
    async fn the_router_registered_with_the_graph_selects_on_the_committed_output() {
        // The `Router` half of `add_component` (intent_detection_comp.py:477-478):
        // the arc the graph holds is this component's router, and it decides
        // against the state the run wrote — Python's
        // `test_start_intent_end_stream` asserts the same decision, but only
        // over a live model. (The full `Workflow` e2e stays out: every
        // component-registered conditional edge shares the deferred
        // `add_conditional_connection` gap recorded in C27/C30 — the graph-level
        // shape below is the proven one, and it is what `branch_comp.rs`
        // exercises.)
        use crate::graph::Router;

        let component = IntentDetectionComponent::new(fake_config());
        component
            .add_branch(
                BranchCondition::Expression("${intent.classification_id} == 2".into()),
                vec!["end"],
                Some("查询天气分支"),
            )
            .expect("branch");
        component
            .add_branch(
                BranchCondition::Expression("${intent.classification_id} != 2".into()),
                vec!["其他"],
                Some("默认分支"),
            )
            .expect("branch");

        let mut graph = PregelGraph::new();
        component
            .add_component(&mut graph, "intent", false)
            .expect("add component");
        let router: Router = Arc::new(component.router().clone());

        let (session, state) = mock_session();
        state.set_global("intent.classification_id", json!(2));
        component.router().set_session(session);
        assert_eq!(router.select().await.expect("select"), vec!["end"]);

        // The other arm: a different committed id picks the other target.
        let (session, state) = mock_session();
        state.set_global("intent.classification_id", json!(1));
        component.router().set_session(session);
        assert_eq!(router.select().await.expect("select"), vec!["其他"]);
    }
}
