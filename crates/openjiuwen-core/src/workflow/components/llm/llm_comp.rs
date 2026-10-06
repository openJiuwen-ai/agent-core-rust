//! LLM component — Rust port of
//! `openjiuwen/core/workflow/components/llm/llm_comp.py` (v0.1.19, 806 lines).
//!
//! | Python (llm_comp.py) | Rust | Note |
//! |---|---|---|
//! | `MessageRole` (37-40) | [`MessageRole`] | |
//! | `WorkflowLLMResponseType` (43-46) | [`WorkflowLLMResponseType`] | |
//! | `WorkflowLLMUtils.extract_content` (61-65) | [`extract_content`] | chunk content only (the only caller) |
//! | `ValidationUtils` (68-137) | [`validate_type`] / [`validate_json_schema`] / [`validate_outputs_config`] | static-method class → free functions |
//! | `SchemaGenerator.generate_json_schema` (140-165) | [`generate_json_schema`] | |
//! | `JsonParser` (168-196) | [`parse_json_content`] + `clean_markdown_blocks` | |
//! | `OutputFormatter` (199-277) | [`format_response`] + three helpers | |
//! | `LLMPromptFormatter` (280-373) | [`format_prompt`] + [`find_last_user_index`] | the two `_DEFAULT_*_INSTRUCTION` constants are byte-exact |
//! | `LLMCompConfig` (376-387) | [`LLMCompConfig`] | dataclass inheritance → `base: ComponentConfig` composition |
//! | `ResponseFormatConfig` / `OutputParamConfig` (390-397) | `validate_response_format` / `validate_output_param` | hand-written validators replacing pydantic |
//! | `LLMExecutableState` (400-424) | [`LLMExecutableState`] | |
//! | `LLMExecutable` (427-790) | [`LLMExecutable`] | all 4 ability-entry points, 13 private helpers |
//! | `LLMComponent` (793-806) | [`LLMComponent`] | lazy `executable` property → memoized fallible accessor |
//!
//! # Divergences from Python (documented)
//!
//! - **`ctx` is `Option<&Value>`, not a `ModelContext`.** Follows the C14/C15
//!   [`Executable`](crate::graph::executable::Executable) surface (the vertex
//!   stores a `Value`; design §11 line 2143). Everything Python reaches through
//!   the context is therefore inert here: `enable_history` cannot append
//!   `context.get_messages()` to the prompt (nothing exposes a message list),
//!   and the two context writers become no-ops. They are kept as named methods
//!   (they read exactly like Python's call sites) with the guard spelled out.
//!   `enable_history=False` (the default) makes this a no-op upstream too.
//! - **`error_msg=` renders through `error_msg`; `cause=` is dropped.** Python's
//!   `build_error(STATUS, error_msg=…, cause=…)` puts the text in `params` and
//!   chains the exception; the Rust helpers carry `error_msg` in `params` (the
//!   status templates interpolate `{error_msg}`) and have no `source` slot in
//!   the same call — same trade-off as `flow/end_comp.rs`'s `EndConfig.cause`.
//! - **pydantic's message text is not reproduced.** `_validate_template` /
//!   `_validate_response_format` / `_validate_output_config` keep the upstream
//!   status codes and their `error_msg` bodies; the field-level *detail* text
//!   (`Input should be a valid string`) is the port's, as with `EndConfig`.
//!   Two upstream escapes are repaired rather than reproduced: a malformed user
//!   message raises a raw `ValidationError` out of `_validate_template`'s second
//!   loop (outside its `try`), and `_validate_output_config`'s `output_config.items()`
//!   raises `AttributeError` for a non-dict — the port reports
//!   `COMPONENT_LLM_TEMPLATE_CONFIG_ERROR` / `COMPONENT_LLM_CONFIG_ERROR` instead.
//! - **`type(instance)` renders the Python class name.** `validate_type`'s
//!   "expected type X but got `<class 'str'>`" is reproduced by
//!   `python_type_name`; `missing required properties ['a']` by
//!   `python_list_repr`. Container values that Python renders with `repr()`
//!   ("response format {'type': 'xml'} is invalid", "output config parameter's
//!   config {'type': 1} is invalid") render as JSON here, and
//!   `json.dumps(schema, ensure_ascii=False)` is reproduced by
//!   [`python_json_dumps`] (separators `", "` / `": "`, no ASCII escaping).
//! - **`serde_json::Map` is `IndexMap`-backed** (the workspace enables
//!   `serde_json`'s `preserve_order`) → the "first field" of a one-field
//!   `output_config` (`_format_text_response`'s `next(iter(...))`) is the
//!   insertion-first key, as Python's `dict` yields, and generated schemas /
//!   prompt-embedded JSON keep insertion order.
//! - **`json.loads` → `serde_json::from_str`.** Python's decoder accepts
//!   `NaN`/`Infinity`; serde_json does not (they become a parse error).
//!   `key not in properties` is a JSON-object key test — Python's `in` would
//!   also do list-value / substring containment for a malformed `properties`.
//! - **Lazy async generators become eager `Result`s** (the C14/C31 port
//!   decision): Python's `stream` is an async generator whose body — including
//!   `_prepare_model_inputs` and the `COMPONENT_LLM_INVOKE_CALL_FAILED` wrapper —
//!   runs on first `__anext__`. The Rust ability returns the stream eagerly, so
//!   a pre-stream failure is an `Err` from `ComponentExecutable::stream` and a
//!   mid-stream failure is the stream's final `Err` item. Both sit at the same
//!   point in the orchestration (the vertex awaits the ability, then polls).
//! - **A missing `model_id` entry is an error, not `None`.** Python's
//!   `_create_llm_instance` returns whatever the resource manager holds (a
//!   `None` id becomes an `AttributeError` on the next `self._llm.invoke` →
//!   `COMPONENT_LLM_INVOKE_CALL_FAILED`). The Rust port reports
//!   `COMPONENT_LLM_INVOKE_CALL_FAILED` ("failed to create llm instance") from
//!   the init seam, which `_initialize_if_needed` then wraps as
//!   `COMPONENT_LLM_INIT_FAILED`.
//! - **The executable is memoized and shared.** Python's `to_executable()`
//!   builds a fresh `LLMExecutable` on every call (the graph gets its own, the
//!   `executable` property caches another). The port memoizes one instance and
//!   hands it to both `executable()` and `to_executable()` — harmless (the
//!   executable holds only per-run state) and what makes the model-injection
//!   test seam (`LLMExecutable::inject_model`, `cfg(test)`) reach the graph's node.
//!   `to_executable()` is infallible by trait signature while Python's raises,
//!   so the port routes the build-time error through `add_component` (which
//!   `Workflow::add_workflow_comp` calls — the load-bearing path) and returns
//!   [`InvalidConfigExecutable`] from a direct `to_executable()` call.
//! - **`_session` is stored, not just referenced.** Python keeps the `Session`
//!   and reads only `get_executable_id()` / `get_session_id()` / truthiness
//!   from it; the port moves the [`NodeSessionApi`] in and captures the two ids
//!   for the log lines (no await sits between the two).
//! - **Dead upstream members are not ported**: `RESPONSE_FORMAT_TO_PROMPT_MAP`
//!   (49-58), `ROLE_MAP` (28), `_SPAN` / `_WORKFLOW_DATA` / `_ID` / `_CONTENT`
//!   (29-33), `LLMPromptFormatter._get_role` / `_get_content` / `_set_content`
//!   (304-324) and `LLMExecutable._build_template_filters` (672-679) have no
//!   reader in v0.1.19. `WORKFLOW_CHAT_HISTORY` (25) is kept (the sibling C34
//!   files redeclare it) and `MessageRole::Function` / `LLMExecutableState.final_result`
//!   are kept as unreachable-but-declared members.
//! - `LLMComponent(component_config=None)`'s `None` default has no Rust
//!   analogue — the config is required (Python's `to_executable()` would fail
//!   on `None.template_content`).

use std::sync::{Arc, Mutex};

use async_stream::stream;
use async_trait::async_trait;
use futures::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::common::exception::{build_error, build_error_with_kv, BaseError, StatusCode};
use crate::common::user_config;
use crate::common::utils::{format_with_schema, validate_with_schema};
use crate::graph::base::Graph;
use crate::graph::executable::{Executable, GraphStream};
use crate::models::chunk::AssistantMessageChunk;
use crate::models::message::{AssistantMessage, BaseMessage};
use crate::models::model::Model;
use crate::models::model_request_config::{ModelClientConfig, ModelRequestConfig};
use crate::models::prompt::PromptTemplate;
use crate::session::node_session_api::NodeSessionApi;
use crate::workflow::components::base::ComponentConfig;
use crate::workflow::components::component::{ComponentComposable, ComponentExecutable};

// ---- module constants (llm_comp.py:25-33) ----

/// Python `WORKFLOW_CHAT_HISTORY` (llm_comp.py:25).
pub const WORKFLOW_CHAT_HISTORY: &str = "workflow_chat_history";

/// Python `_ROLE` (llm_comp.py:26).
const ROLE: &str = "role";
/// Python `_TYPE` (llm_comp.py:31).
const TYPE: &str = "type";
/// `"system"` — compared as a bare string upstream (`llm_comp.py:448/462/765`);
/// `MessageRole` has no `SYSTEM` member (`llm_comp.py:37-40`).
const SYSTEM_ROLE: &str = "system";

// ---- MessageRole (llm_comp.py:37-40) ----

/// Python `MessageRole` (llm_comp.py:37). `Function` is declared but never
/// constructed upstream (see the module divergences).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MessageRole {
    User,
    Assistant,
    Function,
}

impl MessageRole {
    /// The enum's wire value (Python `MessageRole.USER.value`).
    pub fn as_str(&self) -> &'static str {
        match self {
            MessageRole::User => "user",
            MessageRole::Assistant => "assistant",
            MessageRole::Function => "function",
        }
    }
}

// ---- WorkflowLLMResponseType (llm_comp.py:43-46) ----

/// Python `WorkflowLLMResponseType` (llm_comp.py:43).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkflowLLMResponseType {
    Json,
    Markdown,
    Text,
}

impl WorkflowLLMResponseType {
    /// The enum's wire value (Python `WorkflowLLMResponseType.JSON.value`).
    pub fn as_str(&self) -> &'static str {
        match self {
            WorkflowLLMResponseType::Json => "json",
            WorkflowLLMResponseType::Markdown => "markdown",
            WorkflowLLMResponseType::Text => "text",
        }
    }
}

// ---- WorkflowLLMUtils (llm_comp.py:61-65) ----

/// Python `WorkflowLLMUtils.extract_content` (llm_comp.py:63-64): a chunk's
/// content. Python's `hasattr(response, "content") else str(response)` branch
/// has no Rust analogue — every stream item is an [`AssistantMessageChunk`] —
/// and a `None` content yields `""` where Python yields `None` (the only
/// caller is an `if content:` truthiness test, so the two agree).
pub fn extract_content(chunk: &AssistantMessageChunk) -> String {
    chunk.content.clone().unwrap_or_default()
}

// ---- python value helpers ----

/// Python `str(value)` for the scalars the error messages interpolate.
///
/// `pub(crate)` since C34.3: `intent_detection_comp.rs` reads an LLM answer's
/// `reason` through it (and keeps [`python_repr`] for the container case).
pub(crate) fn python_str(value: &Value) -> String {
    match value {
        Value::Null => "None".to_string(),
        Value::Bool(true) => "True".to_string(),
        Value::Bool(false) => "False".to_string(),
        Value::String(text) => text.clone(),
        Value::Number(_) => value.to_string(),
        Value::Array(_) | Value::Object(_) => value.to_string(),
    }
}

/// Python truthiness (`if not outputs_config:`, `if field_config.get("required", True):`).
pub(crate) fn py_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(flag) => *flag,
        Value::Number(number) => number.as_f64().map(|f| f != 0.0).unwrap_or(true),
        Value::String(text) => !text.is_empty(),
        Value::Array(items) => !items.is_empty(),
        Value::Object(object) => !object.is_empty(),
    }
}

/// Python `type(instance)` rendered as `str()` does (`<class 'str'>`).
fn python_type_name(value: &Value) -> &'static str {
    match value {
        Value::Null => "<class 'NoneType'>",
        Value::Bool(_) => "<class 'bool'>",
        Value::Number(number) => {
            if number.is_f64() {
                "<class 'float'>"
            } else {
                "<class 'int'>"
            }
        }
        Value::String(_) => "<class 'str'>",
        Value::Array(_) => "<class 'list'>",
        Value::Object(_) => "<class 'dict'>",
    }
}

/// Python's `str()` of a list of strings (`['a', 'b']`) — the
/// `missing required properties` body (`llm_comp.py:115`).
pub(crate) fn python_list_repr(items: &[String]) -> String {
    let inner = items
        .iter()
        .map(|item| format!("'{}'", item))
        .collect::<Vec<_>>()
        .join(", ");
    format!("[{inner}]")
}

/// Python `str(value)` of a *container* — `repr`'s spelling: single-quoted
/// strings, `True`/`False`/`None`, `{'a': 1, 'b': [2]}` (C34.3's
/// `CLASS_KEY_MISSING_REASON_*` interpolates a whole parsed dict this way).
///
/// The escape rules are Python's for the plain-ASCII subset the LLM answers
/// carry: a quote inside a single-quoted string is backslash-escaped, while a
/// single quote inside a double-quoted one is not (Python switches its quoting
/// in that case; the port keeps `'…'` and escapes). Non-ASCII is emitted raw
/// where Python 3 also emits it raw for printable characters.
pub(crate) fn python_repr(value: &Value) -> String {
    match value {
        Value::Null => "None".to_string(),
        Value::Bool(true) => "True".to_string(),
        Value::Bool(false) => "False".to_string(),
        Value::Number(number) => number.to_string(),
        Value::String(text) => format!("'{}'", text.replace('\\', "\\\\").replace('\'', "\\'")),
        Value::Array(items) => {
            let inner = items.iter().map(python_repr).collect::<Vec<_>>().join(", ");
            format!("[{inner}]")
        }
        Value::Object(object) => {
            // `repr` quotes the keys too: `{'a': 1}`.
            let inner = object
                .iter()
                .map(|(key, item)| {
                    format!(
                        "'{}': {}",
                        key.replace('\\', "\\\\").replace('\'', "\\'"),
                        python_repr(item)
                    )
                })
                .collect::<Vec<_>>()
                .join(", ");
            format!("{{{inner}}}")
        }
    }
}

/// Python `json.dumps(value, ensure_ascii=False)` (default separators `", "` /
/// `": "`, no ASCII escaping) — the `${json_schema}` substitution of
/// [`format_prompt`] (`llm_comp.py:368`). Float formatting follows Rust's
/// shortest-round-trip form, so `1e20` prints as Python's `1e+20` does not
/// (module divergences).
pub fn python_json_dumps(value: &Value) -> String {
    let mut out = String::new();
    write_python_json(value, &mut out);
    out
}

fn write_python_json(value: &Value, out: &mut String) {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(true) => out.push_str("true"),
        Value::Bool(false) => out.push_str("false"),
        Value::Number(number) => out.push_str(&number.to_string()),
        Value::String(text) => write_python_json_string(text, out),
        Value::Array(items) => {
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push_str(", ");
                }
                write_python_json(item, out);
            }
            out.push(']');
        }
        Value::Object(object) => {
            out.push('{');
            for (index, (key, item)) in object.iter().enumerate() {
                if index > 0 {
                    out.push_str(", ");
                }
                write_python_json_string(key, out);
                out.push_str(": ");
                write_python_json(item, out);
            }
            out.push('}');
        }
    }
}

/// Python's `json` string escaper with `ensure_ascii=False`.
fn write_python_json_string(text: &str, out: &mut String) {
    out.push('"');
    for character in text.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            control if (control as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", control as u32));
            }
            other => out.push(other),
        }
    }
    out.push('"');
}

// ---- error builders (the `error_msg=` spelling of build_error) ----

/// `build_error(COMPONENT_LLM_CONFIG_INVALID, error_msg=…)` — Python's
/// `ValidationUtils.raise_invalid_params_error` (llm_comp.py:71-75).
fn invalid_params_error(message: &str) -> BaseError {
    build_error_with_kv(
        StatusCode::ComponentLlmConfigInvalid,
        "",
        &[("error_msg", json!(message))],
    )
}

/// `build_error(COMPONENT_LLM_TEMPLATE_CONFIG_ERROR, error_msg=…)`.
fn llm_template_config_error(message: &str) -> BaseError {
    build_error_with_kv(
        StatusCode::ComponentLlmTemplateConfigError,
        "",
        &[("error_msg", json!(message))],
    )
}

/// `build_error(COMPONENT_LLM_CONFIG_ERROR, error_msg=…)`.
fn llm_config_error(message: &str) -> BaseError {
    build_error_with_kv(
        StatusCode::ComponentLlmConfigError,
        "",
        &[("error_msg", json!(message))],
    )
}

/// `build_error(COMPONENT_LLM_RESPONSE_CONFIG_INVALID, error_msg=…)`.
fn llm_response_config_invalid(message: &str) -> BaseError {
    build_error_with_kv(
        StatusCode::ComponentLlmResponseConfigInvalid,
        "",
        &[("error_msg", json!(message))],
    )
}

/// `build_error(COMPONENT_LLM_INVOKE_CALL_FAILED, error_msg=…)`.
fn llm_invoke_call_failed(message: &str) -> BaseError {
    build_error_with_kv(
        StatusCode::ComponentLlmInvokeCallFailed,
        "",
        &[("error_msg", json!(message))],
    )
}

/// `build_error(COMPONENT_LLM_INIT_FAILED, error_msg=…)`.
fn llm_init_failed(message: &str) -> BaseError {
    build_error_with_kv(
        StatusCode::ComponentLlmInitFailed,
        "",
        &[("error_msg", json!(message))],
    )
}

/// `build_error(COMPONENT_LLM_EXECUTION_PROCESS_ERROR, error_msg=…)`.
fn llm_execution_process_error(message: &str) -> BaseError {
    build_error_with_kv(
        StatusCode::ComponentLlmExecutionProcessError,
        "",
        &[("error_msg", json!(message))],
    )
}

/// Python's `except Exception as e: raise build_error(…, error_msg="failed to
/// stream" if sensitive else str(e))` (`llm_comp.py:588-600`) — the same shape
/// as `invoke`'s wrapper (`llm_comp.py:545-557`).
fn wrap_invoke_failure(error: &BaseError, sensitive: bool, sensitive_message: &str) -> BaseError {
    if sensitive {
        llm_invoke_call_failed(sensitive_message)
    } else {
        llm_invoke_call_failed(&error.message())
    }
}

// ---- ValidationUtils (llm_comp.py:68-137) ----

/// Python `ValidationUtils.validate_type` (llm_comp.py:78-94).
pub fn validate_type(instance: &Value, expected_type: &str) -> Result<(), BaseError> {
    // `integer` excludes bools, `number` excludes bools — serde_json's `Bool`
    // is a distinct variant, so the exclusions are structural.
    let matches = match expected_type {
        "object" => instance.is_object(),
        "array" => instance.is_array(),
        "string" => instance.is_string(),
        "integer" => instance.is_i64() || instance.is_u64(),
        "boolean" => instance.is_boolean(),
        "number" => instance.is_number(),
        _ => {
            return Err(invalid_params_error(&format!(
                "{expected_type} is not a valid type"
            )))
        }
    };
    if !matches {
        return Err(invalid_params_error(&format!(
            "expected type {expected_type} but got {}",
            python_type_name(instance)
        )));
    }
    Ok(())
}

/// Python `ValidationUtils.validate_json_schema` (llm_comp.py:96-106).
pub fn validate_json_schema(instance: &Value, schema: &Value) -> Result<(), BaseError> {
    let Some(schema_type) = schema.get(TYPE) else {
        return Err(invalid_params_error("schema must have 'type' key"));
    };
    let Some(expected_type) = schema_type.as_str() else {
        // Python would pass the raw value into `type_validators.get(...)`,
        // which reports "… is not a valid type" for a hashable non-string.
        return Err(invalid_params_error(&format!(
            "{} is not a valid type",
            python_str(schema_type)
        )));
    };
    validate_type(instance, expected_type)?;
    match expected_type {
        "object" => validate_object_properties(instance, schema),
        "array" => validate_array_items(instance, schema),
        _ => Ok(()),
    }
}

/// Python `ValidationUtils._validate_object_properties` (llm_comp.py:108-118).
fn validate_object_properties(instance: &Value, schema: &Value) -> Result<(), BaseError> {
    let Some(properties) = schema.get("properties") else {
        return Ok(());
    };
    let Some(instance_object) = instance.as_object() else {
        // `validate_type` already guaranteed an object for the callers.
        return Ok(());
    };
    let required = schema
        .get("required")
        .and_then(Value::as_array)
        .map(|fields| {
            fields
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let missing: Vec<String> = required
        .into_iter()
        .filter(|field| !instance_object.contains_key(field))
        .collect();
    if !missing.is_empty() {
        return Err(invalid_params_error(&format!(
            "missing required properties {}",
            python_list_repr(&missing)
        )));
    }
    let Some(properties) = properties.as_object() else {
        // Python's `schema["properties"].items()` raises `AttributeError` for a
        // non-dict; the port stops here (module divergences).
        return Ok(());
    };
    for (prop_name, prop_schema) in properties {
        if let Some(value) = instance_object.get(prop_name) {
            validate_json_schema(value, prop_schema)?;
        }
    }
    Ok(())
}

/// Python `ValidationUtils._validate_array_items` (llm_comp.py:120-129).
fn validate_array_items(instance: &Value, schema: &Value) -> Result<(), BaseError> {
    let Some(items) = schema.get("items") else {
        return Ok(());
    };
    let Some(array) = instance.as_array() else {
        return Ok(());
    };
    for (index, item) in array.iter().enumerate() {
        if validate_json_schema(item, items).is_err() {
            // `f"invalid array item {i}: {type(e).__name__}"` — every error the
            // nested call can raise is a `BaseError`.
            return Err(invalid_params_error(&format!(
                "invalid array item {index}: BaseError"
            )));
        }
    }
    Ok(())
}

/// Python `ValidationUtils.validate_outputs_config` (llm_comp.py:131-137).
pub fn validate_outputs_config(outputs_config: &Value) -> Result<(), BaseError> {
    if !py_truthy(outputs_config) {
        return Err(invalid_params_error("outputs config must not be empty"));
    }
    if !outputs_config.is_object() {
        return Err(invalid_params_error("outputs config must be a dict"));
    }
    Ok(())
}

// ---- SchemaGenerator (llm_comp.py:140-165) ----

/// Python `SchemaGenerator.generate_json_schema` (llm_comp.py:141-165).
///
/// `field_config.get(...)` is a mapping read; a non-object field config yields
/// the `{}` default here where Python raises `AttributeError`.
pub fn generate_json_schema(outputs_config: &Value) -> Value {
    let mut properties = Map::new();
    let mut required: Vec<Value> = Vec::new();
    let fields = outputs_config.as_object();
    for (field_name, field_config) in fields.into_iter().flatten() {
        let mut property = Map::new();
        property.insert(
            TYPE.to_string(),
            field_config
                .get(TYPE)
                .cloned()
                .unwrap_or_else(|| json!("string")),
        );
        property.insert(
            "description".to_string(),
            field_config
                .get("description")
                .cloned()
                .unwrap_or_else(|| json!("")),
        );
        match field_config.get(TYPE).and_then(Value::as_str) {
            Some("array") => {
                if let Some(items) = field_config.get("items") {
                    property.insert("items".to_string(), items.clone());
                }
            }
            Some("object") => {
                if let Some(nested) = field_config.get("properties") {
                    property.insert("properties".to_string(), nested.clone());
                }
            }
            _ => {}
        }
        if field_config.get("required").map(py_truthy).unwrap_or(true) {
            required.push(json!(field_name));
        }
        properties.insert(field_name.clone(), Value::Object(property));
    }
    json!({
        "type": "object",
        "properties": properties,
        "required": required,
    })
}

// ---- JsonParser (llm_comp.py:168-196) ----

/// Python `JsonParser.parse_json_content` (llm_comp.py:169-179).
pub fn parse_json_content(response_content: &str) -> Result<Value, BaseError> {
    let content = clean_markdown_blocks(response_content);
    match serde_json::from_str::<Value>(&content) {
        Ok(value) => Ok(value),
        Err(_) => Err(if user_config::is_sensitive() {
            invalid_params_error("Json parse error")
        } else {
            invalid_params_error(&format!("Json parse error: {response_content}"))
        }),
    }
}

/// Python `JsonParser._clean_markdown_blocks` (llm_comp.py:181-196).
fn clean_markdown_blocks(content: &str) -> String {
    let content = content.trim();
    if !(content.starts_with("```") && content.ends_with("```")) {
        return content.to_string();
    }
    let mut lines: Vec<&str> = content.split('\n').collect();
    if lines.first().is_some_and(|line| line.starts_with("```")) {
        lines.remove(0);
    }
    if lines.last() == Some(&"```") {
        lines.pop();
    }
    lines.join("\n").trim().to_string()
}

// ---- OutputFormatter (llm_comp.py:199-277) ----

/// Python `OutputFormatter.format_response` (llm_comp.py:200-215).
pub fn format_response(
    response_content: &str,
    response_format: &Value,
    outputs_config: &Value,
) -> Result<Value, BaseError> {
    let response_type = response_format.get(TYPE).cloned().unwrap_or(Value::Null);
    validate_outputs_config(outputs_config)?;
    match response_type.as_str() {
        Some("text") | Some("markdown") => format_text_response(response_content, outputs_config),
        Some("json") => format_json_response(response_content, outputs_config),
        _ => Err(invalid_params_error(&format!(
            "no supported response type: '{}'",
            python_str(&response_type)
        ))),
    }
}

/// Python `OutputFormatter._format_text_response` (llm_comp.py:217-223).
fn format_text_response(
    response_content: &str,
    outputs_config: &Value,
) -> Result<Value, BaseError> {
    let field_name = outputs_config
        .as_object()
        .and_then(|object| object.keys().next().cloned());
    let Some(field_name) = field_name else {
        return Err(invalid_params_error("outputs config must be a dict"));
    };
    if outputs_config.as_object().map(Map::len) != Some(1) {
        return Err(invalid_params_error(
            "text/markdown response type, outputs_config must contain only one field",
        ));
    }
    let mut output = Map::new();
    output.insert(field_name, Value::String(response_content.to_string()));
    Ok(Value::Object(output))
}

/// Python `OutputFormatter._format_json_response` (llm_comp.py:225-241).
fn format_json_response(
    response_content: &str,
    outputs_config: &Value,
) -> Result<Value, BaseError> {
    if !py_truthy(outputs_config) {
        return Err(invalid_params_error(
            "json response format, output config should contain at least one field",
        ));
    }
    let mut parsed = parse_json_content(response_content)?;
    if outputs_config.get(TYPE).and_then(Value::as_str) == Some("object") {
        validate_with_schema(&parsed, outputs_config)?;
        return format_with_schema(&parsed, outputs_config);
    }
    let json_schema = generate_json_schema(outputs_config);
    // Python's `_validate_json_schema` re-raises a `BaseError` unchanged and maps
    // any *other* exception to COMPONENT_LLM_CONFIG_INVALID; the nested call can
    // only produce `BaseError`s, so only that branch exists here.
    validate_json_schema(&parsed, &json_schema)?;
    extract_configured_fields(&mut parsed, outputs_config)
}

/// Python `OutputFormatter._extract_configured_fields` (llm_comp.py:255-277):
/// keep the configured fields, prune unconfigured sub-keys of object values,
/// and report the missing required ones.
fn extract_configured_fields(
    parsed_json: &mut Value,
    outputs_config: &Value,
) -> Result<Value, BaseError> {
    let Some(config_fields) = outputs_config.as_object() else {
        return Err(invalid_params_error("outputs config must be a dict"));
    };
    let Some(parsed) = parsed_json.as_object_mut() else {
        return Err(invalid_params_error("outputs config must be a dict"));
    };
    let mut output = Map::new();
    let mut missing_keys: Vec<String> = Vec::new();
    for (field_name, field_config) in config_fields {
        let Some(value) = parsed.get_mut(field_name) else {
            if field_config.get("required").map(py_truthy).unwrap_or(true) {
                missing_keys.push(field_name.clone());
            }
            continue;
        };
        // `iterable_data = list(v) if (v := parsed_json[field]) and
        // isinstance(v, dict) else []` (llm_comp.py:265).
        if py_truthy(value) && value.is_object() {
            let properties = field_config
                .get("properties")
                .cloned()
                .unwrap_or_else(|| json!({}));
            let keys: Vec<String> = value
                .as_object()
                .map(|object| object.keys().cloned().collect())
                .unwrap_or_default();
            if let Some(object) = value.as_object_mut() {
                for key in keys {
                    if properties.get(&key).is_none() {
                        object.remove(&key);
                    }
                }
            }
        }
        output.insert(field_name.clone(), value.clone());
    }
    if !missing_keys.is_empty() {
        return Err(if user_config::is_sensitive() {
            invalid_params_error("missing required fields.")
        } else {
            invalid_params_error(&format!(
                "missing required fields: {}",
                missing_keys.join(", ")
            ))
        });
    }
    Ok(Value::Object(output))
}

// ---- LLMPromptFormatter (llm_comp.py:280-373) ----

/// Python `LLMPromptFormatter._DEFAULT_MARKDOWN_INSTRUCTION` (llm_comp.py:282-292).
const DEFAULT_MARKDOWN_INSTRUCTION: &str = concat!(
    "Please return the answer in markdown format.\n",
    "- For headings, use number signs (#).\n",
    "- For list items, start with dashes (-).\n",
    "- To emphasize text, wrap it with asterisks (*).\n",
    "- For code or commands, surround them with backticks (`).\n",
    "- For quoted text, use greater than signs (>).\n",
    "- For links, wrap the text in square brackets [], followed by the URL in parentheses ().\n",
    "- For images, use square brackets [] for the alt text, followed by the image URL in parentheses ().\n",
    "The question is: ${query}."
);

/// Python `LLMPromptFormatter._DEFAULT_JSON_INSTRUCTION` (llm_comp.py:294-302).
const DEFAULT_JSON_INSTRUCTION: &str = concat!(
    "Carefully consider the user's question to ensure your answer is logical and makes sense.\n",
    "- Make sure your explanation is concise and easy to understand, not verbose.\n",
    "- Strictly return the answer in valid JSON format only, and ",
    "\"DO NOT ADD ANY COMMENTS BEFORE OR AFTER IT\" to ensure it could be formatted ",
    "as a JSON instance that conforms to the JSON schema below.\n",
    "Here is the JSON schema: ${json_schema}.\n",
    "The question is: ${query}."
);

/// Python `LLMPromptFormatter._find_last_user_index` (llm_comp.py:326-331).
pub fn find_last_user_index(history: &[BaseMessage]) -> Option<usize> {
    history
        .iter()
        .rposition(|message| message.role == MessageRole::User.as_str())
}

/// Python `LLMPromptFormatter.format_prompt` (llm_comp.py:333-373): rewrite the
/// last user message with the response-format instruction (a no-op for `text`
/// or when there is no user message).
///
/// `response_format.get(...)` is a mapping read here: a non-object renders as
/// "no type" where Python raises `AttributeError` (module divergences), and a
/// non-string instruction value falls back to the default.
pub fn format_prompt(history: &mut [BaseMessage], response_format: &Value, output_config: &Value) {
    let res_type = response_format.get(TYPE).and_then(Value::as_str);
    if res_type == Some(WorkflowLLMResponseType::Text.as_str()) {
        return;
    }
    let Some(last_user_idx) = find_last_user_index(history) else {
        return;
    };
    let query = history[last_user_idx].content_str();
    let mut prompt = query.clone();
    match res_type {
        Some("markdown") => {
            let instruction = response_format
                .get("markdownInstruction")
                .and_then(Value::as_str)
                .filter(|text| !text.is_empty())
                .unwrap_or(DEFAULT_MARKDOWN_INSTRUCTION);
            prompt = instruction.replace("${query}", &query);
        }
        Some("json") => {
            let json_schema = if output_config.get(TYPE).and_then(Value::as_str) == Some("object") {
                output_config.clone()
            } else {
                generate_json_schema(output_config)
            };
            let instruction = response_format
                .get("jsonInstruction")
                .and_then(Value::as_str)
                .filter(|text| !text.is_empty())
                .unwrap_or(DEFAULT_JSON_INSTRUCTION);
            prompt = instruction
                .replace("${json_schema}", &python_json_dumps(&json_schema))
                .replace("${query}", &query);
        }
        _ => {}
    }
    history[last_user_idx].content = Value::String(prompt);
}

// ---- LLMCompConfig (llm_comp.py:376-387) ----

/// Python `LLMCompConfig` (llm_comp.py:376) — the dataclass extending
/// `ComponentConfig`; the inheritance becomes the `base` field (see
/// `components/base.rs`).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LLMCompConfig {
    /// The inherited `ComponentConfig` half (`metadata`).
    #[serde(flatten)]
    pub base: ComponentConfig,
    /// Python `model_id` — a resource-manager id resolved through
    /// [`crate::global_model_registry`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_id: Option<String>,
    /// Python `model_client_config` — the direct-construction half.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_client_config: Option<ModelClientConfig>,
    /// Python `model_config` — the direct-construction half.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_config: Option<ModelRequestConfig>,
    /// Python `template_content: List[Any]` — the raw message dicts.
    #[serde(default)]
    pub template_content: Vec<Value>,
    /// Python `system_prompt_template` (annotated `SystemMessage`, not
    /// validated by the dataclass).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system_prompt_template: Option<BaseMessage>,
    /// Python `user_prompt_template` (annotated `UserMessage`, not validated).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_prompt_template: Option<BaseMessage>,
    /// Python `response_format` — defaults to `{}`.
    #[serde(default = "empty_object")]
    pub response_format: Value,
    /// Python `output_config` — defaults to `{}`.
    #[serde(default = "empty_object")]
    pub output_config: Value,
    /// Python `enable_history`.
    #[serde(default)]
    pub enable_history: bool,
    /// Python `cache_stream`.
    #[serde(default)]
    pub cache_stream: bool,
}

fn empty_object() -> Value {
    json!({})
}

impl Default for LLMCompConfig {
    /// The dataclass field defaults (llm_comp.py:378-387).
    fn default() -> Self {
        Self {
            base: ComponentConfig::default(),
            model_id: None,
            model_client_config: None,
            model_config: None,
            template_content: Vec::new(),
            system_prompt_template: None,
            user_prompt_template: None,
            response_format: json!({}),
            output_config: json!({}),
            enable_history: false,
            cache_stream: false,
        }
    }
}

// ---- ResponseFormatConfig / OutputParamConfig (llm_comp.py:390-397) ----

/// Python `ResponseFormatConfig.model_validate(response_format)`
/// (llm_comp.py:390-391, 508-516): `type` must be a string matching
/// `^(text|markdown|json)$` (pydantic ignores unknown keys, so
/// `markdownInstruction` / `jsonInstruction` may ride along).
fn validate_response_format(
    response_format: &Value,
    output_config: &Value,
) -> Result<(), BaseError> {
    let response_type = response_format
        .get(TYPE)
        .and_then(Value::as_str)
        .filter(|text| matches!(*text, "text" | "markdown" | "json"))
        .ok_or_else(|| {
            llm_response_config_invalid(&format!(
                "response format {} is invalid",
                python_str(response_format)
            ))
        })?;
    if matches!(response_type, "text" | "markdown") && output_config_length(output_config) != 1 {
        return Err(llm_response_config_invalid(
            "output config must contain exactly one parameter for text or markdown response type",
        ));
    }
    Ok(())
}

/// Python `len(output_config)` — the mapping length (a non-mapping is `0`,
/// where Python's `len()` would raise for `None`).
fn output_config_length(output_config: &Value) -> usize {
    output_config
        .as_object()
        .map(Map::len)
        .or_else(|| output_config.as_array().map(Vec::len))
        .unwrap_or(0)
}

/// Python `OutputParamConfig.model_validate(value)` (llm_comp.py:394-397,
/// 490-504): `type` / `description` strings, `required` bool-coercible; other
/// keys are ignored, as pydantic's default `extra="ignore"` does.
fn validate_output_param(value: &Value) -> Result<(), String> {
    let Some(object) = value.as_object() else {
        return Err("Input should be a valid dictionary".to_string());
    };
    if let Some(param_type) = object.get(TYPE) {
        if !param_type.is_string() {
            return Err("Input should be a valid string: type".to_string());
        }
    }
    if let Some(description) = object.get("description") {
        if !description.is_string() {
            return Err("Input should be a valid string: description".to_string());
        }
    }
    if let Some(required) = object.get("required") {
        if !is_bool_like(required) {
            return Err("Input should be a valid boolean: required".to_string());
        }
    }
    Ok(())
}

/// pydantic v2's lax `bool` coercion: `true`/`false`, `0`/`1`, and the
/// `yes`/`no`/`on`/`off`/`true`/`false`/`1`/`0` strings (case-insensitive).
fn is_bool_like(value: &Value) -> bool {
    match value {
        Value::Bool(_) => true,
        Value::Number(number) => matches!(number.as_i64(), Some(0) | Some(1)),
        Value::String(text) => matches!(
            text.to_lowercase().as_str(),
            "true" | "false" | "yes" | "no" | "on" | "off" | "1" | "0"
        ),
        _ => false,
    }
}

// ---- LLMExecutableState (llm_comp.py:400-424) ----

/// Python `LLMExecutableState` (llm_comp.py:400) — the `cache_stream` result
/// cache.
#[derive(Debug, Clone)]
pub struct LLMExecutableState {
    /// Python `final_result` — declared and cleared, never filled upstream
    /// (keep as declared; the merged result is built on demand).
    pub final_result: Value,
    accumulated_content: String,
}

impl Default for LLMExecutableState {
    fn default() -> Self {
        Self::new()
    }
}

impl LLMExecutableState {
    /// Python `__init__` (llm_comp.py:403-405).
    pub fn new() -> Self {
        Self {
            final_result: json!({}),
            accumulated_content: String::new(),
        }
    }

    /// Python `accumulate_content` (llm_comp.py:407-409).
    pub fn accumulate_content(&mut self, content: &str) {
        self.accumulated_content.push_str(content);
    }

    /// Python `build_final_result` (llm_comp.py:411-419): `{}` until a chunk
    /// arrived, else the formatted accumulated content.
    pub fn build_final_result(
        &self,
        response_format: &Value,
        output_config: &Value,
    ) -> Result<Value, BaseError> {
        if self.accumulated_content.is_empty() {
            return Ok(json!({}));
        }
        format_response(&self.accumulated_content, response_format, output_config)
    }

    /// Python `clear` (llm_comp.py:421-424).
    pub fn clear(&mut self) {
        self.final_result = json!({});
        self.accumulated_content.clear();
    }

    /// The accumulated text (test/observability accessor; Python's private
    /// `_accumulated_content`).
    pub fn accumulated_content(&self) -> &str {
        &self.accumulated_content
    }
}

// ---- LLMExecutable (llm_comp.py:427-790) ----

/// Python `LLMExecutable` (llm_comp.py:427) — the LLM node's runtime: builds
/// every model input through a [`PromptTemplate`], calls the model, and formats
/// the answer into the configured output shape.
pub struct LLMExecutable {
    /// Python `_config` (llm_comp.py:431).
    config: LLMCompConfig,
    /// Python `_llm` + `_initialized` (llm_comp.py:432-433) — a `OnceCell`
    /// because upstream's "created exactly once, retried after a failure" is
    /// exactly `OnceCell::get`/`set`.
    llm: tokio::sync::OnceCell<Arc<Model>>,
    /// Python `_session` (llm_comp.py:434) — see the module divergences.
    session: Mutex<Option<NodeSessionApi>>,
    /// Python `_state` (llm_comp.py:436), `Arc`-shared so the stream generator
    /// can accumulate into it.
    state: Arc<Mutex<LLMExecutableState>>,
}

impl LLMExecutable {
    /// Python `__init__` (llm_comp.py:428-436): validate the config, then hold
    /// it. Python's `_validate_config` order is template → response format →
    /// output config (`llm_comp.py:787-790`).
    pub fn new(config: LLMCompConfig) -> Result<Self, BaseError> {
        validate_template(
            &config.template_content,
            config.system_prompt_template.as_ref(),
            config.user_prompt_template.as_ref(),
        )?;
        validate_response_format(&config.response_format, &config.output_config)?;
        validate_output_config(&config.output_config)?;
        Ok(Self {
            config,
            llm: tokio::sync::OnceCell::new(),
            session: Mutex::new(None),
            state: Arc::new(Mutex::new(LLMExecutableState::new())),
        })
    }

    /// Python's `config` property (llm_comp.py:438-440).
    pub fn config(&self) -> &LLMCompConfig {
        &self.config
    }

    /// Test seam for Python's `patch("…llm_comp.Model")` (test_llm_comp.py:123-126):
    /// install the model instance `_initialize_if_needed` would otherwise
    /// create, so a stub client can stand in for the provider. Ignored when a
    /// model is already installed.
    #[cfg(test)]
    pub(crate) fn inject_model(&self, model: Arc<Model>) {
        let _ = self.llm.set(model);
    }

    fn lock_state(&self) -> std::sync::MutexGuard<'_, LLMExecutableState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Python `_set_session` (llm_comp.py:697-698) — moves the session in and
    /// returns the two ids the log lines read (captured while the session is in
    /// hand, since nothing awaits in between).
    fn set_session(&self, session: NodeSessionApi) -> (String, String) {
        let executable_id = session.executable_id().to_string();
        let session_id = session.session_id().to_string();
        *self
            .session
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(session);
        (executable_id, session_id)
    }

    fn has_session(&self) -> bool {
        self.session
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .is_some()
    }

    /// Python `invoke` (llm_comp.py:524-572) — batch in, batch out.
    async fn invoke_impl(
        &self,
        inputs: &Value,
        session: NodeSessionApi,
        ctx: Option<&Value>,
    ) -> Result<Value, BaseError> {
        let (component_id, session_id) = self.set_session(session);
        let model_inputs = self.prepare_model_inputs(inputs).await?;
        log::info!(
            target: "openjiuwen::workflow",
            "LLM component invoke started (component_id={}, component_type=LLMComponent, session_id={}, model_name={}, has_inputs={}, sensitive_mode={})",
            component_id,
            session_id,
            self.model_name_for_log(),
            !model_inputs.is_empty(),
            user_config::is_sensitive()
        );
        self.write_user_message_to_context(&model_inputs, ctx);
        let model = self.initialize_if_needed().await?;
        let response = match model.invoke_default(&model_inputs, None).await {
            Ok(answer) => extract_content_from_message(&answer),
            Err(error) => {
                return Err(wrap_invoke_failure(
                    &error,
                    user_config::is_sensitive(),
                    "invoke llm failed",
                ))
            }
        };
        log::info!(
            target: "openjiuwen::workflow",
            "LLM component invoke completed (component_id={}, response_length={}, sensitive_mode={})",
            component_id,
            response.chars().count(),
            user_config::is_sensitive()
        );
        self.write_assistant_message_to_context(&response, ctx);
        self.create_output(&response)
    }

    /// Python `stream` (llm_comp.py:574-600) — batch in, stream out.
    async fn stream_impl(
        &self,
        inputs: Value,
        session: NodeSessionApi,
        ctx: Option<&Value>,
    ) -> Result<GraphStream<Value>, BaseError> {
        self.set_session(session);
        // `if self._config.cache_stream: self._state.clear()`.
        if self.config.cache_stream {
            self.lock_state().clear();
        }
        let sensitive = user_config::is_sensitive();
        let is_json = self
            .config
            .response_format
            .get(TYPE)
            .and_then(Value::as_str)
            == Some(WorkflowLLMResponseType::Json.as_str());
        if is_json {
            // Python `_invoke_for_json_format` yields exactly one frame.
            let frame = self
                .invoke_for_json_format(&inputs, ctx)
                .await
                .map_err(|error| wrap_invoke_failure(&error, sensitive, "failed to stream"))?;
            return Ok(Box::pin(futures::stream::iter(vec![Ok(frame)])));
        }
        let model = self
            .initialize_if_needed()
            .await
            .map_err(|error| wrap_invoke_failure(&error, sensitive, "failed to stream"))?;
        let model_inputs = self.get_model_input(&inputs)?;
        self.write_user_message_to_context(&model_inputs, ctx);
        // Python `_stream_with_chunks` (llm_comp.py:733-752): one frame per
        // non-empty chunk, accumulated for the cache and re-cleared on failure.
        let cache_stream = self.config.cache_stream;
        let response_format = self.config.response_format.clone();
        let output_config = self.config.output_config.clone();
        let state = self.state.clone();
        let mut source = model.stream(model.model_name(), &model_inputs, None);
        Ok(Box::pin(stream! {
            while let Some(item) = source.next().await {
                let chunk = match item {
                    Ok(chunk) => chunk,
                    Err(error) => {
                        if cache_stream {
                            state
                                .lock()
                                .unwrap_or_else(|poisoned| poisoned.into_inner())
                                .clear();
                        }
                        yield Err(wrap_invoke_failure(&error, sensitive, "failed to stream"));
                        return;
                    }
                };
                let content = extract_content(&chunk);
                if content.is_empty() {
                    continue;
                }
                if cache_stream {
                    state
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner())
                        .accumulate_content(&content);
                }
                match format_response(&content, &response_format, &output_config) {
                    Ok(frame) => yield Ok(frame),
                    Err(error) => {
                        if cache_stream {
                            state
                                .lock()
                                .unwrap_or_else(|poisoned| poisoned.into_inner())
                                .clear();
                        }
                        yield Err(wrap_invoke_failure(&error, sensitive, "failed to stream"));
                        return;
                    }
                }
            }
        }))
    }

    /// Python `get_stream_output` (llm_comp.py:602-610): the merged cache when
    /// `cache_stream` is on and a session ran, else `None` (an empty merge is
    /// `None` too — `output = final_result if final_result else output`).
    pub fn get_stream_output(&self) -> Result<Option<Value>, BaseError> {
        if !self.config.cache_stream || !self.has_session() {
            return Ok(None);
        }
        let final_result = self
            .lock_state()
            .build_final_result(&self.config.response_format, &self.config.output_config)?;
        Ok(if py_truthy(&final_result) {
            Some(final_result)
        } else {
            None
        })
    }

    /// Python `_initialize_if_needed` (llm_comp.py:612-622): create the model
    /// once, wrapping any failure as `COMPONENT_LLM_INIT_FAILED`.
    ///
    /// Python's `cause=e` has no slot here: the Rust helpers carry `error_msg`
    /// in `params` and chain a `std::error::Error`, which `BaseError` is not
    /// (module divergences) — the inner `COMPONENT_LLM_INVOKE_CALL_FAILED` text
    /// is the same message, so nothing is lost in the common path.
    async fn initialize_if_needed(&self) -> Result<Arc<Model>, BaseError> {
        if let Some(model) = self.llm.get() {
            return Ok(model.clone());
        }
        let model = self
            .create_llm_instance()
            .await
            .map_err(|_| llm_init_failed("failed to initialize llm if needed"))?;
        let _ = self.llm.set(model.clone());
        Ok(model)
    }

    /// Python `_create_llm_instance` (llm_comp.py:624-634): a direct
    /// `Model(client_config, model_config)`, or the resource-manager entry for
    /// `model_id` (via [`crate::global_model_registry`] — the port of Python's
    /// `Runner.resource_mgr.get_model`).
    async fn create_llm_instance(&self) -> Result<Arc<Model>, BaseError> {
        let Some(model_id) = self.config.model_id.as_deref() else {
            let (Some(client_config), Some(model_config)) = (
                self.config.model_client_config.as_ref(),
                self.config.model_config.as_ref(),
            ) else {
                return Err(llm_invoke_call_failed("failed to create llm instance"));
            };
            let model = Model::new(client_config.clone(), Some(model_config.clone()))?;
            return Ok(Arc::new(model));
        };
        let Some(registry) = crate::global_model_registry::global() else {
            return Err(llm_invoke_call_failed("failed to create llm instance"));
        };
        let guard = registry.read().await;
        guard
            .get_model(model_id)
            .ok_or_else(|| llm_invoke_call_failed("failed to create llm instance"))
    }

    /// Python `_build_user_prompt_content` (llm_comp.py:636-654).
    fn build_user_prompt_content(&self, inputs: &Value) -> Result<Vec<BaseMessage>, BaseError> {
        if self.config.system_prompt_template.is_some()
            || self.config.user_prompt_template.is_some()
        {
            return match &self.config.user_prompt_template {
                // `if user_prompt_template is None: return [UserMessage(content="")]`.
                None => Ok(vec![user_message("")]),
                Some(template) => PromptTemplate::from_messages(vec![template.clone()])
                    .format(Some(inputs))
                    .map(|formatted| formatted.to_messages()),
            };
        }
        if self.config.template_content.is_empty() {
            return Ok(vec![user_message("")]);
        }
        let user_prompts: Vec<&Value> = self
            .config
            .template_content
            .iter()
            .filter(|element| {
                element.get(ROLE).and_then(Value::as_str) == Some(MessageRole::User.as_str())
            })
            .collect();
        // Python indexes `user_prompt[0]`; `validate_template` guarantees one for
        // a non-empty template, so this re-derives the guard instead of panicking.
        let Some(first_user) = user_prompts.first() else {
            return Err(llm_template_config_error("user message is required"));
        };
        PromptTemplate::from_value(&Value::Array(vec![(*first_user).clone()]))
            .and_then(|template| template.format(Some(inputs)))
            .map(|formatted| formatted.to_messages())
    }

    /// Python `_get_model_input` (llm_comp.py:656-662).
    fn get_model_input(&self, inputs: &Value) -> Result<Vec<BaseMessage>, BaseError> {
        let system_prompt = self.build_system_prompt(inputs)?;
        let user_prompt = self.build_user_prompt_content(inputs)?;
        let mut all_prompts =
            self.insert_history_to_system_and_user_prompt(system_prompt, user_prompt);
        format_prompt(
            &mut all_prompts,
            &self.config.response_format,
            &self.config.output_config,
        );
        Ok(all_prompts)
    }

    /// Python `_insert_history_to_system_and_user_prompt` (llm_comp.py:664-670).
    ///
    /// The `enable_history` / `_context.get_messages()` append has no Rust
    /// analogue (the context is an opaque `Value` — module divergences);
    /// `enable_history` defaults to `false`, where Python also appends nothing.
    fn insert_history_to_system_and_user_prompt(
        &self,
        system_prompt: Vec<BaseMessage>,
        user_prompt: Vec<BaseMessage>,
    ) -> Vec<BaseMessage> {
        let mut history = system_prompt;
        history.extend(user_prompt);
        history
    }

    /// Python `_create_output` (llm_comp.py:681-695): format the answer, and
    /// re-tag a `COMPONENT_LLM_CONFIG_INVALID` failure as
    /// `COMPONENT_LLM_EXECUTION_PROCESS_ERROR`.
    fn create_output(&self, llm_output: &str) -> Result<Value, BaseError> {
        match format_response(
            llm_output,
            &self.config.response_format,
            &self.config.output_config,
        ) {
            Ok(output) => Ok(output),
            Err(error) if error.status() == StatusCode::ComponentLlmConfigInvalid => {
                Err(llm_execution_process_error(&error.message()))
            }
            Err(error) => Err(error),
        }
    }

    /// Python `_prepare_model_inputs` (llm_comp.py:703-705).
    async fn prepare_model_inputs(&self, inputs: &Value) -> Result<Vec<BaseMessage>, BaseError> {
        self.initialize_if_needed().await?;
        self.get_model_input(inputs)
    }

    /// Python `_invoke_for_json_format` (llm_comp.py:707-731): the JSON
    /// response type takes the batch model call inside the stream path.
    async fn invoke_for_json_format(
        &self,
        inputs: &Value,
        ctx: Option<&Value>,
    ) -> Result<Value, BaseError> {
        let model_inputs = self.prepare_model_inputs(inputs).await?;
        let (component_id, session_id) = (self.component_id(), self.session_id());
        log::info!(
            target: "openjiuwen::workflow",
            "LLM component JSON format invoke started (component_id={}, component_type=LLMComponent, session_id={}, response_format=json, has_inputs={}, sensitive_mode={})",
            component_id,
            session_id,
            !model_inputs.is_empty(),
            user_config::is_sensitive()
        );
        self.write_user_message_to_context(&model_inputs, ctx);
        // Python does not wrap this call — the outer `stream` wrapper reports it.
        let model = self.initialize_if_needed().await?;
        let answer = model.invoke_default(&model_inputs, None).await?;
        let content = extract_content_from_message(&answer);
        if self.config.cache_stream {
            self.lock_state().accumulate_content(&content);
        }
        self.write_assistant_message_to_context(&content, ctx);
        self.create_output(&content)
    }

    /// Python `_build_system_prompt` (llm_comp.py:754-769).
    fn build_system_prompt(&self, inputs: &Value) -> Result<Vec<BaseMessage>, BaseError> {
        if self.config.system_prompt_template.is_some()
            || self.config.user_prompt_template.is_some()
        {
            return match &self.config.system_prompt_template {
                None => Ok(Vec::new()),
                Some(template) => PromptTemplate::from_messages(vec![template.clone()])
                    .format(Some(inputs))
                    .map(|formatted| formatted.to_messages()),
            };
        }
        // The leading run of `system` elements (Python `break`s at the first
        // non-system element).
        let system_prompt: Vec<Value> = self
            .config
            .template_content
            .iter()
            .take_while(|element| element.get(ROLE).and_then(Value::as_str) == Some(SYSTEM_ROLE))
            .cloned()
            .collect();
        PromptTemplate::from_value(&Value::Array(system_prompt))
            .and_then(|template| template.format(Some(inputs)))
            .map(|formatted| formatted.to_messages())
    }

    /// Python `_write_user_message_to_context` (llm_comp.py:771-779) — a no-op
    /// here: the context is an opaque `Value` (module divergences), and the
    /// upstream guard `not self._config.enable_history` skips the default case.
    fn write_user_message_to_context(&self, _model_inputs: &[BaseMessage], _ctx: Option<&Value>) {}

    /// Python `_write_assistant_message_to_context` (llm_comp.py:781-785) — a
    /// no-op here, same reason.
    fn write_assistant_message_to_context(&self, _content: &str, _ctx: Option<&Value>) {}

    fn model_name_for_log(&self) -> &str {
        self.config
            .model_config
            .as_ref()
            .map(|config| config.model_name.as_str())
            .unwrap_or("")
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
}

/// Python `response.content` of the batch answer (`llm_response.content`,
/// llm_comp.py:544) — `BaseMessage::content_str` gives the string form for the
/// `Value`-typed Rust field (a non-string content renders as JSON where Python's
/// `str()` would render a list — module divergences).
fn extract_content_from_message(message: &AssistantMessage) -> String {
    message.content_str()
}

/// Python `UserMessage(content=…)` for the empty-prompt fallbacks
/// (`llm_comp.py:642/647`).
fn user_message(content: &str) -> BaseMessage {
    BaseMessage {
        role: MessageRole::User.as_str().to_string(),
        content: Value::String(content.to_string()),
        name: None,
        tool_call_id: None,
        tool_calls: None,
        reasoning_content: None,
        metadata: None,
    }
}

// ---- config validation (llm_comp.py:442-522, 787-790) ----

/// Python `LLMExecutable._validate_template` (llm_comp.py:442-472).
fn validate_template(
    template_content: &[Value],
    system_prompt_template: Option<&BaseMessage>,
    user_prompt_template: Option<&BaseMessage>,
) -> Result<(), BaseError> {
    // `if system_prompt_template or user_prompt_template or not template_content: return`
    if system_prompt_template.is_some()
        || user_prompt_template.is_some()
        || template_content.is_empty()
    {
        return Ok(());
    }
    for element in template_content {
        if element.get(ROLE).and_then(Value::as_str) == Some(SYSTEM_ROLE)
            && validate_message_shape(element).is_err()
        {
            return Err(llm_template_config_error("system message is invalid"));
        }
    }
    let mut contains_user_message = false;
    for element in template_content {
        let role = element.get(ROLE).and_then(Value::as_str);
        if role == Some(MessageRole::User.as_str()) {
            // Python's raw `ValidationError` escape → a status error here.
            if validate_message_shape(element).is_err() {
                return Err(llm_template_config_error("user message is invalid"));
            }
            contains_user_message = true;
        }
        if contains_user_message && role == Some(SYSTEM_ROLE) {
            if validate_message_shape(element).is_err() {
                return Err(llm_template_config_error("system message is invalid"));
            }
            return Err(llm_template_config_error(
                "system message must be before user message",
            ));
        }
    }
    if !contains_user_message {
        return Err(llm_template_config_error("user message is required"));
    }
    Ok(())
}

/// The `SystemMessage` / `UserMessage` pydantic shape a template element must
/// satisfy: a mapping whose `role` (if present) is a string, whose `content`
/// (if present) is a string or a list of strings / mappings, and whose
/// `name` (if present) is a string or null. Unknown keys are ignored.
fn validate_message_shape(element: &Value) -> Result<(), String> {
    let Some(object) = element.as_object() else {
        return Err("Input should be a valid dictionary".to_string());
    };
    if let Some(role) = object.get(ROLE) {
        if !role.is_string() {
            return Err("Input should be a valid string: role".to_string());
        }
    }
    if let Some(content) = object.get("content") {
        let ok = content.is_string()
            || content.as_array().is_some_and(|items| {
                items
                    .iter()
                    .all(|item| item.is_string() || item.is_object())
            });
        if !ok {
            return Err("Input should be a valid string or list: content".to_string());
        }
    }
    if let Some(name) = object.get("name") {
        if !name.is_string() && !name.is_null() {
            return Err("Input should be a valid string: name".to_string());
        }
    }
    if let Some(metadata) = object.get("metadata") {
        if !metadata.is_object() {
            return Err("Input should be a valid dictionary: metadata".to_string());
        }
    }
    Ok(())
}

/// Python `LLMExecutable._validate_output_config` (llm_comp.py:474-504).
fn validate_output_config(output_config: &Value) -> Result<(), BaseError> {
    if !py_truthy(output_config) {
        return Err(llm_config_error("output config is empty"));
    }
    if output_config.get(TYPE).and_then(Value::as_str) == Some("object") {
        // The schema-object shape (validated by `SchemaUtils` at format time).
        return Ok(());
    }
    let Some(fields) = output_config.as_object() else {
        // Python's `output_config.items()` raises `AttributeError` here.
        return Err(llm_config_error("output config must be a dict"));
    };
    for (param, value) in fields {
        if param.is_empty() {
            return Err(llm_config_error(&format!(
                "output config parameter {param} is empty"
            )));
        }
        if validate_output_param(value).is_err() {
            return Err(if user_config::is_sensitive() {
                llm_config_error("output config parameter's config value is invalid")
            } else {
                llm_config_error(&format!(
                    "output config parameter's config {} is invalid",
                    python_str(value)
                ))
            });
        }
    }
    Ok(())
}

#[async_trait]
impl ComponentExecutable for LLMExecutable {
    /// Python `invoke` (llm_comp.py:524-572).
    async fn invoke(
        &self,
        inputs: Value,
        session: NodeSessionApi,
        ctx: Option<&Value>,
    ) -> Result<Value, BaseError> {
        self.invoke_impl(&inputs, session, ctx).await
    }

    /// Python `stream` (llm_comp.py:574-600) — see the module divergences for
    /// the eager-`Result` shape of this async-generator port.
    async fn stream(
        &self,
        inputs: Value,
        session: NodeSessionApi,
        ctx: Option<&Value>,
    ) -> Result<GraphStream<Value>, BaseError> {
        self.stream_impl(inputs, session, ctx).await
    }

    /// Python's `stream_output` probe (llm_comp.py:602-610 is `get_stream_output`;
    /// the vertex reaches it through the probe surface). A failure is logged
    /// and reported as `None`, as `SubWorkflowComponent` does — upstream's
    /// `OperationError` would surface on the `collect` path instead.
    fn stream_output(&self) -> Option<Value> {
        match self.get_stream_output() {
            Ok(output) => output,
            Err(error) => {
                log::warn!(
                    target: "openjiuwen::workflow",
                    "LLM component failed to build the cached stream output: {} (status={})",
                    error.message(),
                    error.code()
                );
                None
            }
        }
    }

    /// Python `LLMExecutable` is the graph node, not a template holder
    /// (`llm_comp.py` never sets `mix`).
    fn component_type(&self) -> &str {
        "LLMComponent"
    }

    fn class_name(&self) -> &str {
        "LLMExecutable"
    }
}

// ---- LLMComponent (llm_comp.py:793-806) ----

/// Python `LLMComponent` (llm_comp.py:793) — the graph-construction holder; the
/// runtime is [`LLMExecutable`].
pub struct LLMComponent {
    config: LLMCompConfig,
    /// Python's lazy `_executable` (llm_comp.py:796-803) — memoized (see the
    /// module divergences).
    executable: Mutex<Option<Arc<LLMExecutable>>>,
}

impl LLMComponent {
    /// Python `__init__` (llm_comp.py:794-797).
    pub fn new(component_config: LLMCompConfig) -> Self {
        Self {
            config: component_config,
            executable: Mutex::new(None),
        }
    }

    /// Python's `executable` property (llm_comp.py:799-803): build the
    /// [`LLMExecutable`] once (validating the config) and reuse it.
    pub fn executable(&self) -> Result<Arc<LLMExecutable>, BaseError> {
        if let Some(executable) = self
            .executable
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
        {
            return Ok(executable);
        }
        let executable = Arc::new(LLMExecutable::new(self.config.clone())?);
        *self
            .executable
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(executable.clone());
        Ok(executable)
    }
}

impl ComponentComposable for LLMComponent {
    /// Python's default `add_component` (component.py:235-248) with the
    /// build-time validation kept: `Python`'s
    /// `graph.add_node(node_id, self.to_executable(), …)` raises where
    /// `to_executable()` validates, so the error must not be swallowed by the
    /// infallible Rust trait method.
    fn add_component(
        &self,
        graph: &mut dyn Graph,
        node_id: &str,
        wait_for_all: bool,
    ) -> Result<(), BaseError> {
        let executable = self.executable()?;
        graph
            .add_node(node_id, executable, wait_for_all)
            .map(|_| ())
    }

    /// Python `to_executable` (llm_comp.py:805-806) — see the module
    /// divergences: the memoized executable when the config validates, else the
    /// [`InvalidConfigExecutable`] stand-in (a direct caller gets the
    /// validation error from the first ability call).
    fn to_executable(&self) -> Arc<dyn Executable> {
        match self.executable() {
            Ok(executable) => executable,
            Err(error) => {
                log::warn!(
                    target: "openjiuwen::workflow",
                    "LLM component config is invalid, to_executable returns a failing executable: {}",
                    error.message()
                );
                Arc::new(InvalidConfigExecutable {
                    status: error.status(),
                    message: error.message().to_string(),
                })
            }
        }
    }
}

/// The no-panic stand-in `to_executable` returns for an invalid config (see the
/// module divergences): every ability reports the validation error that Python
/// would have raised at graph-build time.
struct InvalidConfigExecutable {
    status: StatusCode,
    message: String,
}

#[async_trait]
impl ComponentExecutable for InvalidConfigExecutable {
    async fn invoke(
        &self,
        _inputs: Value,
        _session: NodeSessionApi,
        _ctx: Option<&Value>,
    ) -> Result<Value, BaseError> {
        Err(build_error(self.status, self.message.clone()))
    }

    async fn stream(
        &self,
        _inputs: Value,
        _session: NodeSessionApi,
        _ctx: Option<&Value>,
    ) -> Result<GraphStream<Value>, BaseError> {
        Err(build_error(self.status, self.message.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::pin::Pin;

    use futures::Stream;

    use crate::graph::EdgeSource;
    use crate::graph::PregelGraph;
    use crate::models::model_clients::client::BaseModelClient;
    use crate::session::internal::{BaseSession, NodeSession, WorkflowSession};
    use crate::session::node_session_api::NodeSessionApi;
    use crate::tools::tool_info::ToolInfo;
    use crate::workflow::base::WorkflowCard;
    use crate::workflow::components::condition::testing::mock_session;
    use crate::workflow::components::flow::{End, Start};
    use crate::workflow::engine::AddWorkflowCompArgs;
    use crate::workflow::Workflow;

    /// `test_llm_comp.py:80-118`'s `FakeModel`: `invoke` answers
    /// `"mocked response"`, `stream` yields these nine chunks.
    const FAKE_CHUNKS: [&str; 9] = [
        "Hello",
        " ",
        "world",
        "!",
        " This",
        " is",
        " a",
        " streamed",
        " response.",
    ];
    const FAKE_ANSWER: &str = "mocked response";

    /// The stubbed `Model` client (Python's `FakeModel` overrides `_client`).
    struct FakeClient;

    #[async_trait]
    impl BaseModelClient for FakeClient {
        async fn invoke(
            &self,
            _model: &str,
            _messages: &[BaseMessage],
            _tools: Option<&[ToolInfo]>,
        ) -> Result<AssistantMessage, BaseError> {
            Ok(AssistantMessage::new(FAKE_ANSWER))
        }

        fn stream(
            &self,
            _model: &str,
            _messages: &[BaseMessage],
            _tools: Option<&[ToolInfo]>,
        ) -> Pin<Box<dyn Stream<Item = Result<AssistantMessageChunk, BaseError>> + Send>> {
            let chunks: Vec<Result<AssistantMessageChunk, BaseError>> = FAKE_CHUNKS
                .iter()
                .map(|text| {
                    let mut chunk = AssistantMessageChunk::empty();
                    chunk.content = Some((*text).to_string());
                    Ok(chunk)
                })
                .collect();
            Box::pin(futures::stream::iter(chunks))
        }
    }

    /// Python `FakeModel(...)`: `ModelClientConfig`/`ModelRequestConfig` are the
    /// fake's (`test_llm_comp.py:82-96`), and the real `Model` seam is the
    /// injected [`FakeClient`].
    fn fake_model() -> Arc<Model> {
        Arc::new(Model::with_client(
            Box::new(FakeClient),
            ModelClientConfig::new("OpenAI", "fake-key", "http://fake.api.com"),
            Some(ModelRequestConfig::new("gpt-3.5-turbo")),
        ))
    }

    /// `fake_model_client_config` (`test_llm_comp.py:69-78`).
    fn fake_model_client_config() -> ModelClientConfig {
        ModelClientConfig::new("OpenAI", "sk-fake", "https://api.openai.com/v1")
    }

    /// `fake_model_config` (`test_llm_comp.py:61-67`).
    fn fake_model_config() -> ModelRequestConfig {
        ModelRequestConfig::new("gpt-3.5-turbo")
    }

    /// `fake_input(**kw) -> {"userFields": kw}` (`test_llm_comp.py:55-57`).
    fn fake_input(query: &str) -> Value {
        json!({"userFields": {"query": query}})
    }

    /// A fresh `LLMExecutable` with the fake model installed (the Rust seam for
    /// Python's `patch("…llm_comp.Model")`).
    fn executable(config: LLMCompConfig) -> Arc<LLMExecutable> {
        let executable = Arc::new(LLMExecutable::new(config).expect("config validates"));
        executable.inject_model(fake_model());
        executable
    }

    /// `fake_node_ctx` (`test_llm_comp.py:50-52`): `Session(NodeSession(…,
    /// "test"))`.
    fn node_ctx() -> NodeSessionApi {
        let (session, _state) = mock_session();
        NodeSessionApi::new(NodeSession::new(session, "test", None, false), false)
    }

    /// The `text` config of `test_invoke_success` / `test_stream_success`
    /// (`test_llm_comp.py:141-148`).
    fn text_config() -> LLMCompConfig {
        LLMCompConfig {
            model_client_config: Some(fake_model_client_config()),
            model_config: Some(fake_model_config()),
            template_content: vec![json!({"role": "user", "content": "Hello {query}"})],
            response_format: json!({"type": "text"}),
            output_config: json!({"result": {"type": "string", "required": true}}),
            ..Default::default()
        }
    }

    fn e2e_session() -> Arc<dyn BaseSession> {
        Arc::new(WorkflowSession::new(
            None,
            None,
            Some(&uuid::Uuid::new_v4().to_string()),
            None,
            None,
        ))
    }

    // ---- TestLLMExecutableInvoke (test_llm_comp.py:127-208) ----

    #[tokio::test]
    async fn test_invoke_success() {
        // test_llm_comp.py:129-156.
        let exe = executable(text_config());
        let output = exe
            .invoke(
                fake_input("pytest"),
                node_ctx(),
                Some(&json!({})), // Python's `context=Mock()`
            )
            .await
            .expect("invoke");
        assert_eq!(output, json!({"result": FAKE_ANSWER}));
    }

    #[tokio::test]
    async fn test_stream_success() {
        // test_llm_comp.py:158-189. Python's own assertion is `len(chunks) >= 1`
        // (the fixture's `astream` comment is stale — `FakeModel.stream` yields
        // nine chunks); the port asserts the exact per-chunk frames, which is
        // the stronger form of the same claim.
        let exe = executable(text_config());
        let mut stream = exe
            .stream(fake_input("pytest"), node_ctx(), Some(&json!({})))
            .await
            .expect("stream");
        let mut frames = Vec::new();
        while let Some(item) = stream.next().await {
            frames.push(item.expect("chunk"));
        }
        assert_eq!(frames.len(), FAKE_CHUNKS.len());
        for (frame, expected) in frames.iter().zip(FAKE_CHUNKS.iter()) {
            assert_eq!(frame, &json!({"result": expected}));
        }
        assert_eq!(
            frames
                .iter()
                .map(|frame| frame["result"].as_str().unwrap_or_default())
                .collect::<String>(),
            FAKE_CHUNKS.join("")
        );
    }

    #[tokio::test]
    async fn test_invoke_llm_exception() {
        // test_llm_comp.py:191-207: `response_format={"type": "text"}` with the
        // `output_config` default `{}` → the text/markdown arity check fires at
        // construction time. (Python's `try/except` swallows the case where the
        // class does *not* raise; the port asserts the error is there.)
        let config = LLMCompConfig {
            model_client_config: Some(fake_model_client_config()),
            model_config: Some(fake_model_config()),
            template_content: vec![json!({"role": "user", "content": "Hello {name}"})],
            response_format: json!({"type": "text"}),
            ..Default::default()
        };
        let error = LLMExecutable::new(config)
            .map(|_| ())
            .expect_err("empty output_config");
        assert_eq!(
            error.status(),
            StatusCode::ComponentLlmResponseConfigInvalid
        );
        assert_eq!(error.code(), 101001);
    }

    #[tokio::test]
    async fn test_llm_in_workflow() {
        // test_llm_comp.py:209-253. Python's `MockStartNode`/`MockEndNode` are
        // pass-through doubles for `Start`/`End` under these schemas.
        let llm_config = LLMCompConfig {
            model_client_config: Some(fake_model_client_config()),
            model_config: Some(fake_model_config()),
            template_content: vec![json!({"role": "user", "content": "Hello {name}"})],
            response_format: json!({"type": "text"}),
            output_config: json!({"result": {"type": "string", "required": true}}),
            ..Default::default()
        };
        let llm_comp = LLMComponent::new(llm_config);
        llm_comp
            .executable()
            .expect("valid config")
            .inject_model(fake_model());

        let mut flow = Workflow::new(WorkflowCard::default());
        flow.set_start_comp(
            "start",
            &Start,
            Some(json!({"a": "${user.inputs.a}", "b": "${user.inputs.b}"})),
            None,
            None,
        )
        .expect("set start");
        flow.set_end_comp(
            "end",
            &End::default(),
            Some(json!({"a": "${a.result}", "b": "${b.result}"})),
            None,
            None,
            None,
            None,
            None,
        )
        .expect("set end");
        flow.add_workflow_comp(
            "llm",
            &llm_comp,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({
                    "a": "${start.a}",
                    "userFields": {"query": "${start.query}"},
                })),
                ..Default::default()
            },
        )
        .expect("add llm");
        flow.add_connection(EdgeSource::Single("start".into()), "llm")
            .expect("start -> llm");
        flow.add_connection(EdgeSource::Single("llm".into()), "end")
            .expect("llm -> end");

        let result = flow
            .invoke(
                json!({"a": 2, "userFields": {"query": "pytest"}}),
                e2e_session(),
                None,
            )
            .await
            .expect("workflow invoke");
        assert!(!result.result.is_null(), "{}", result.result);
    }

    #[tokio::test]
    async fn test_start_llm_end_in_workflow() {
        // test_llm_comp.py:255-285. Python prints the result / never asserts;
        // the port asserts the end template rendered the mock answer.
        let llm_config = LLMCompConfig {
            model_client_config: Some(fake_model_client_config()),
            model_config: Some(fake_model_config()),
            template_content: vec![json!({"role": "user", "content": "Hello {name}"})],
            response_format: json!({"type": "text"}),
            output_config: json!({"output": {"type": "string", "required": true}}),
            ..Default::default()
        };
        let llm_comp = LLMComponent::new(llm_config);
        llm_comp
            .executable()
            .expect("valid config")
            .inject_model(fake_model());

        let mut flow = Workflow::new(WorkflowCard::default());
        flow.set_start_comp("s", &Start, Some(json!({"query": "${query}"})), None, None)
            .expect("set start");
        flow.set_end_comp(
            "e",
            &End::new(Some(json!({"responseTemplate": "{{output}}"}))).expect("end config"),
            Some(json!({"output": "${llm.output}"})),
            None,
            None,
            None,
            None,
            None,
        )
        .expect("set end");
        flow.add_workflow_comp(
            "llm",
            &llm_comp,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"query": "${s.query}"})),
                ..Default::default()
            },
        )
        .expect("add llm");
        flow.add_connection(EdgeSource::Single("s".into()), "llm")
            .expect("s -> llm");
        flow.add_connection(EdgeSource::Single("llm".into()), "e")
            .expect("llm -> e");

        let result = flow
            .invoke(json!({"query": "yzq test query"}), e2e_session(), None)
            .await
            .expect("workflow invoke");
        assert_eq!(
            result.result["response"],
            json!(FAKE_ANSWER),
            "the end template renders the llm output: {}",
            result.result
        );
    }

    // ---- TestLLMModelInputs (test_llm_comp.py:595-885) ----
    //
    // Python subclasses `LLMExecutable` to reach `_prepare_model_inputs`; the
    // port reaches the same seam through the config + `inject_model` pair.

    /// `prepare_model_inputs` with the fake model installed (Python's
    /// `TestLLMExecutable`).
    async fn prepare(config: LLMCompConfig, query: &str) -> Vec<BaseMessage> {
        let exe = executable(config);
        exe.prepare_model_inputs(&fake_input(query))
            .await
            .expect("prepare model inputs")
    }

    fn message(role: &str, content: &str) -> BaseMessage {
        BaseMessage {
            role: role.to_string(),
            content: Value::String(content.to_string()),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        }
    }

    fn system_message(content: &str) -> BaseMessage {
        message(SYSTEM_ROLE, content)
    }

    fn user_template(content: &str) -> BaseMessage {
        message(MessageRole::User.as_str(), content)
    }

    /// The shared config of the 12 cases: template content is what varies.
    fn inputs_config(template_content: Vec<Value>) -> LLMCompConfig {
        LLMCompConfig {
            model_client_config: Some(fake_model_client_config()),
            model_config: Some(fake_model_config()),
            template_content,
            response_format: json!({"type": "text"}),
            output_config: json!({"result": {"type": "string", "required": true}}),
            ..Default::default()
        }
    }

    #[tokio::test]
    async fn test_system_exists_user_missing_appends_empty_user() {
        // test_llm_comp.py:597-622.
        let config = LLMCompConfig {
            system_prompt_template: Some(system_message("system prompt template")),
            ..inputs_config(vec![json!({"role": "user", "content": "Hello {query}"})])
        };
        let inputs = prepare(config, "pytest").await;
        assert_eq!(
            inputs,
            vec![system_message("system prompt template"), user_template(""),]
        );
    }

    #[tokio::test]
    async fn test_system_exists_user_exists_keeps_user() {
        // test_llm_comp.py:624-650.
        let config = LLMCompConfig {
            system_prompt_template: Some(system_message("system prompt template")),
            user_prompt_template: Some(user_template("user prompt template")),
            ..inputs_config(vec![json!({"role": "user", "content": "Hello {query}"})])
        };
        let inputs = prepare(config, "pytest").await;
        assert_eq!(
            inputs,
            vec![
                system_message("system prompt template"),
                user_template("user prompt template"),
            ]
        );
    }

    #[tokio::test]
    async fn test_system_missing_user_exists_keeps_user() {
        // test_llm_comp.py:652-675.
        let config = LLMCompConfig {
            user_prompt_template: Some(user_template("user prompt template")),
            ..inputs_config(vec![json!({"role": "user", "content": "Hello {query}"})])
        };
        let inputs = prepare(config, "pytest").await;
        assert_eq!(inputs, vec![user_template("user prompt template")]);
    }

    #[tokio::test]
    async fn test_prepare_model_inputs_system_and_user_keeps_both() {
        // test_llm_comp.py:677-702.
        let config = LLMCompConfig {
            system_prompt_template: Some(system_message("system prompt template")),
            user_prompt_template: Some(user_template("user prompt template")),
            ..inputs_config(vec![json!({"role": "user", "content": "Hello {query}"})])
        };
        let inputs = prepare(config, "pytest").await;
        assert_eq!(
            inputs,
            vec![
                system_message("system prompt template"),
                user_template("user prompt template"),
            ]
        );
    }

    #[tokio::test]
    async fn test_prepare_model_inputs_system_missing_user_missing() {
        // test_llm_comp.py:704-728: single-brace `{query}` stays literal (the
        // prompt dialect is `{{query}}`).
        let config = inputs_config(vec![
            json!({"role": "system", "content": "hello {query}"}),
            json!({"role": "user", "content": "Hello {query}"}),
        ]);
        let inputs = prepare(config, "pytest").await;
        assert_eq!(
            inputs,
            vec![
                system_message("hello {query}"),
                user_template("Hello {query}"),
            ]
        );
    }

    #[tokio::test]
    async fn test_template_empty_system_exists_user_missing_adds_empty_user() {
        // test_llm_comp.py:730-755.
        let config = LLMCompConfig {
            system_prompt_template: Some(system_message("system prompt template")),
            ..inputs_config(Vec::new())
        };
        let inputs = prepare(config, "pytest").await;
        assert_eq!(
            inputs,
            vec![system_message("system prompt template"), user_template(""),]
        );
    }

    #[tokio::test]
    async fn test_template_empty_system_missing_user_exists_keeps_user() {
        // test_llm_comp.py:757-780.
        let config = LLMCompConfig {
            user_prompt_template: Some(user_template("user prompt template")),
            ..inputs_config(Vec::new())
        };
        let inputs = prepare(config, "pytest").await;
        assert_eq!(inputs, vec![user_template("user prompt template")]);
    }

    #[tokio::test]
    async fn test_template_empty_system_and_user_exists_keeps_both() {
        // test_llm_comp.py:782-808.
        let config = LLMCompConfig {
            system_prompt_template: Some(system_message("system prompt template")),
            user_prompt_template: Some(user_template("user prompt template")),
            ..inputs_config(Vec::new())
        };
        let inputs = prepare(config, "pytest").await;
        assert_eq!(
            inputs,
            vec![
                system_message("system prompt template"),
                user_template("user prompt template"),
            ]
        );
    }

    #[tokio::test]
    async fn test_template_missing_system_missing_user_missing() {
        // test_llm_comp.py:810-830: no `template_content` key at all.
        let inputs = prepare(inputs_config(Vec::new()), "pytest").await;
        assert_eq!(inputs, vec![user_template("")]);
    }

    #[tokio::test]
    async fn test_template_empty_system_missing_user_missing() {
        // test_llm_comp.py:832-856: the explicit empty list (identical outcome
        // to the missing key — Python distinguishes them only by the dict shape).
        let inputs = prepare(inputs_config(vec![]), "pytest").await;
        assert_eq!(inputs, vec![user_template("")]);
    }

    // ---- config validation (llm_comp.py:442-522, 787-790) ----

    #[test]
    fn new_rejects_an_invalid_template() {
        // llm_comp.py:442-472: a `user` before any `system` ordering violation.
        let config = inputs_config(vec![
            json!({"role": "user", "content": "hi"}),
            json!({"role": "system", "content": "late"}),
        ]);
        let error = LLMExecutable::new(config)
            .map(|_| ())
            .expect_err("template order");
        assert_eq!(error.status(), StatusCode::ComponentLlmTemplateConfigError);
    }

    #[test]
    fn new_rejects_an_empty_output_config() {
        // llm_comp.py:474-504 — `if not output_config:`. The response type must
        // be `json`: `text`/`markdown` are checked first and would report the
        // arity error instead (`_validate_config` order is template →
        // response_format → output_config, llm_comp.py:787-790).
        let config = LLMCompConfig {
            response_format: json!({"type": "json"}),
            output_config: json!({}),
            ..inputs_config(vec![json!({"role": "user", "content": "hi"})])
        };
        let error = LLMExecutable::new(config)
            .map(|_| ())
            .expect_err("empty output config");
        assert_eq!(error.status(), StatusCode::ComponentLlmConfigError);
    }

    #[test]
    fn new_accepts_the_object_schema_output_config() {
        // llm_comp.py:479-480: `output_config["type"] == "object"` short-circuits.
        let config = LLMCompConfig {
            response_format: json!({"type": "json"}),
            output_config: json!({
                "type": "object",
                "properties": {"a": {"type": "string", "description": "d"}},
                "required": ["a"],
            }),
            ..inputs_config(vec![json!({"role": "user", "content": "hi"})])
        };
        assert!(LLMExecutable::new(config).is_ok());
    }

    // ---- the prompt formatter / schema generator (llm_comp.py:333-373, 140-165) ----

    #[test]
    fn format_prompt_rewrites_the_last_user_message_for_markdown() {
        // llm_comp.py:333-373 with the default markdown instruction.
        let mut history = vec![user_template("first"), user_template("second")];
        format_prompt(
            &mut history,
            &json!({"type": "markdown"}),
            &json!({"result": {"type": "string"}}),
        );
        let rewritten = history[1].content_str();
        assert!(
            rewritten.ends_with("The question is: second."),
            "{rewritten}"
        );
        assert!(!rewritten.ends_with("The question is: first."));
        assert_eq!(history[0].content_str(), "first");
    }

    #[test]
    fn format_prompt_is_a_no_op_for_text_and_without_a_user_message() {
        // llm_comp.py:334-336 (`text` returns immediately) and 342-343 (no user
        // message → nothing to rewrite).
        let mut history = vec![system_message("sys")];
        format_prompt(&mut history, &json!({"type": "text"}), &json!({}));
        assert_eq!(history, vec![system_message("sys")]);

        let mut no_user = vec![system_message("sys")];
        format_prompt(&mut no_user, &json!({"type": "json"}), &json!({}));
        assert_eq!(no_user, vec![system_message("sys")]);
    }

    #[test]
    fn generate_json_schema_matches_the_python_shape() {
        // llm_comp.py:141-165.
        let schema = generate_json_schema(&json!({
            "answer": {"type": "string", "description": "the answer"},
            "optional": {"type": "integer", "required": false},
        }));
        assert_eq!(
            schema,
            json!({
                "type": "object",
                "properties": {
                    "answer": {"type": "string", "description": "the answer"},
                    "optional": {"type": "integer", "description": ""},
                },
                "required": ["answer"],
            })
        );
    }

    #[test]
    fn python_json_dumps_uses_python_separators_and_keeps_non_ascii() {
        // Python `json.dumps({"a": 1, "b": "中文"}, ensure_ascii=False)`.
        assert_eq!(
            python_json_dumps(&json!({"a": 1, "b": "中文"})),
            "{\"a\": 1, \"b\": \"中文\"}"
        );
    }

    #[test]
    fn format_json_response_extracts_only_the_configured_fields() {
        // llm_comp.py:225-277, the `output_config` non-object path.
        let output = format_response(
            "{\"keep\": \"1\", \"drop\": \"2\"}",
            &json!({"type": "json"}),
            &json!({"keep": {"type": "string", "required": true}}),
        )
        .expect("json format");
        assert_eq!(output, json!({"keep": "1"}));
    }

    #[test]
    fn format_json_response_reports_a_missing_required_field() {
        // llm_comp.py:231-234 — the schema check runs before the extraction, so
        // the missing field is reported there (the `_extract_configured_fields`
        // branch of llm_comp.py:269-274 is unreachable through this path: its
        // `required` test is the same one `generate_json_schema` used).
        let error = format_response(
            "{\"other\": \"1\"}",
            &json!({"type": "json"}),
            &json!({"keep": {"type": "string", "required": true}}),
        )
        .expect_err("missing required field");
        assert_eq!(error.status(), StatusCode::ComponentLlmConfigInvalid);
        assert!(
            error
                .message()
                .contains("missing required properties ['keep']"),
            "{error}"
        );
    }

    #[test]
    fn format_text_response_requires_exactly_one_field() {
        // llm_comp.py:217-223.
        let output = format_response(
            "hello",
            &json!({"type": "markdown"}),
            &json!({"result": {"type": "string"}}),
        )
        .expect("markdown format");
        assert_eq!(output, json!({"result": "hello"}));

        let error = format_response(
            "hello",
            &json!({"type": "text"}),
            &json!({"a": {}, "b": {}}),
        )
        .expect_err("two fields");
        assert!(
            error.message().contains("must contain only one field"),
            "{error}"
        );
    }

    #[test]
    fn parse_json_content_strips_a_markdown_fence() {
        // llm_comp.py:169-196.
        assert_eq!(
            parse_json_content("```json\n{\"a\": 1}\n```").expect("parsed"),
            json!({"a": 1})
        );
        assert_eq!(
            parse_json_content("{\"a\": 1}").expect("parsed"),
            json!({"a": 1})
        );
    }

    #[test]
    fn validate_json_schema_reports_missing_required_properties() {
        // llm_comp.py:96-118 (`validate_json_schema`) with the Python-rendered
        // list body.
        let error = validate_json_schema(
            &json!({"present": 1}),
            &json!({
                "type": "object",
                "required": ["absent"],
                "properties": {"present": {"type": "integer"}},
            }),
        )
        .expect_err("missing required");
        assert!(
            error
                .message()
                .contains("missing required properties ['absent']"),
            "{error}"
        );
    }

    // ---- LLMExecutableState (llm_comp.py:400-424) ----

    #[test]
    fn executor_state_accumulates_and_clears() {
        // llm_comp.py:403-424.
        let mut state = LLMExecutableState::new();
        assert_eq!(
            state
                .build_final_result(&json!({"type": "text"}), &json!({"r": {}}))
                .expect("empty"),
            json!({})
        );
        state.accumulate_content("a");
        state.accumulate_content("b");
        assert_eq!(state.accumulated_content(), "ab");
        assert_eq!(
            state
                .build_final_result(&json!({"type": "text"}), &json!({"r": {}}))
                .expect("formatted"),
            json!({"r": "ab"})
        );
        state.clear();
        assert_eq!(state.accumulated_content(), "");
        assert_eq!(state.final_result, json!({}));
    }

    // ---- LLMComponent (llm_comp.py:793-806) ----

    #[test]
    fn component_memoizes_the_executable_and_reports_config_errors_from_add_component() {
        // llm_comp.py:796-806 — the lazy property; the port additionally
        // memoizes (module divergences).
        let component = LLMComponent::new(text_config());
        let first = component.executable().expect("valid config");
        let second = component.executable().expect("memoized");
        assert!(Arc::ptr_eq(&first, &second));

        // An invalid config: `executable()` is the fallible seam,
        // `to_executable()` yields the failing stand-in.
        let broken = LLMComponent::new(LLMCompConfig {
            response_format: json!({"type": "nope"}),
            ..text_config()
        });
        let error = broken
            .executable()
            .map(|_| ())
            .expect_err("invalid response format");
        assert_eq!(
            error.status(),
            StatusCode::ComponentLlmResponseConfigInvalid
        );

        let mut graph = PregelGraph::new();
        let error = broken
            .add_component(&mut graph, "llm", false)
            .expect_err("add_component surfaces the config error");
        assert_eq!(
            error.status(),
            StatusCode::ComponentLlmResponseConfigInvalid
        );
    }
}
