//! Prompt template — Rust port of `openjiuwen/core/foundation/prompt/`
//! (v0.1.19): `template.py` (79 lines) + `assemble/assembler.py` (148) +
//! `assemble/variables/{variable.py (36), textable.py (73), dictable.py (99)}`.
//! Added as the prerequisite of the workflow LLM components (C34), which build
//! every model input through `PromptTemplate(...).format(...).to_messages()`.
//!
//! | Python | Rust | Note |
//! |---|---|---|
//! | `PromptTemplate` (template.py:14-80) | [`PromptTemplate`] | `content` is a string **or** a message list; `format` returns a new template |
//! | `to_messages` (template.py:37-55) | [`PromptTemplate::to_messages`] | str → one `UserMessage`; list → deep copy |
//! | `format` (template.py:58-80) | [`PromptTemplate::format`] | `{{key}}` / `{{a.b}}` substitution; `None`/absent → the placeholder stays verbatim |
//! | `PromptAssembler` (assembler.py:14-149) | folded into [`PromptTemplate::format`] | see divergences |
//! | `TextableVariable` (textable.py:48-110) | `scan_placeholders` + `substitute` | string content |
//! | `DictableVariable` (dictable.py:120-209) | `collect_placeholders` + `substitute` | list/dict content (multimodal messages) |
//! | `Variable` base class (variable.py:8-37) | not ported | see divergences |
//!
//! # Divergences from Python (documented)
//!
//! - **The `Variable` / `PromptAssembler` machinery is folded into
//!   `format`.** Python's only observable effect from that machinery is the
//!   substitution rule set (discovery, `None`-drop, literal retention, the
//!   dot-walk), which this port implements directly and tests at the
//!   `PromptTemplate` level. Two Python capabilities therefore have no Rust
//!   analogue: (a) caller-supplied `Variable` objects
//!   (`PromptAssembler(**variables)`, assembler.py:83-104 — a keyword whose
//!   value is itself a template, `assembler.py` test `test_assemble`), and
//!   (b) `Variable`/`TextableVariable`/`DictableVariable` as public classes
//!   with `input_keys`/`placeholders`/`eval`. Neither has a consumer in the
//!   Rust port (no workflow component injects a variable), so the Python tests
//!   that exercise them directly are not portable.
//! - **The `msg.get(...)`/`getattr(...)` walk in Python is dict-only here.**
//!   Python walks `placeholder.split(".")` through dicts (`value.get(node)`)
//!   *or object attributes* (`getattr(value, node)`, textable.py:88-92). Rust
//!   `Value` has no attributes, so a non-object intermediate yields the same
//!   `PROMPT_ASSEMBLER_VARIABLE_INIT_FAILED` "error parsing the placeholder"
//!   error Python raises when `getattr` throws (its `test_dictable_variable_nested_obj`
//!   `Author()` case is unrepresentable).
//! - **`content` is typed, not pydantic-coerced.** Python's
//!   `Union[str, List[BaseMessage]]` makes pydantic coerce a list of message
//!   dicts into `BaseMessage`s and reject anything else; [`PromptTemplate::from_value`]
//!   does the same coercion explicitly and returns `PROMPT_TEMPLATE_INVALID`
//!   otherwise. The `to_messages` guard (template.py:49-53) is therefore
//!   unreachable in Rust and [`PromptTemplate::to_messages`] is infallible.
//! - **`str(value)` of a container is Python's `repr`.** `[[{'role': 'user', ...}]]`
//!   renders with single quotes and `True`/`None`, exactly as Python's
//!   `str()` does for containers (test_template_assemble.py:152). Dict key
//!   order matches too: with `serde_json`'s `preserve_order` feature
//!   `Value::Object` is an `IndexMap`, i.e. insertion order, as Python's
//!   `dict` is (workspace `Cargo.toml`). The one gap left is float formatting,
//!   which uses Rust's shortest-round-trip form (`1e20` →
//!   `100000000000000000000`, Python `1e+20`).
//! - **Placeholder discovery keeps Python's quirk.** A placeholder is found by
//!   stripping the captured text (`{{ x }}` → key `x`) but replaced by the
//!   *stripped* literal (`{{x}}`), so a spaced placeholder is discovered yet
//!   left in place (textable.py:59/108).

use serde_json::{Map, Value};

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::models::message::BaseMessage;

/// Python `PromptTemplate.placeholder_prefix` default (`template.py:33`).
pub const DEFAULT_PLACEHOLDER_PREFIX: &str = "{{";
/// Python `PromptTemplate.placeholder_suffix` default (`template.py:34`).
pub const DEFAULT_PLACEHOLDER_SUFFIX: &str = "}}";

/// Python `Union[str, List[BaseMessage]]` (`template.py:32`) — the two shapes
/// `to_messages` distinguishes.
#[derive(Debug, Clone, PartialEq)]
pub enum PromptContent {
    Text(String),
    Messages(Vec<BaseMessage>),
}

/// Python `PromptTemplate` (`template.py:14`).
///
/// Interpolates `{{placeholder}}` occurrences in its content, from a string or
/// from the text of every message. Repeats the depth-1 dict walk
/// (`{{user.name}}`) and leaves unknown/`null` keys verbatim.
#[derive(Debug, Clone, PartialEq)]
pub struct PromptTemplate {
    /// Python `name` (`template.py:31`).
    pub name: String,
    /// Python `content` (`template.py:32`).
    pub content: PromptContent,
    /// Python `placeholder_prefix` (`template.py:33`).
    pub placeholder_prefix: String,
    /// Python `placeholder_suffix` (`template.py:34`).
    pub placeholder_suffix: String,
}

impl Default for PromptTemplate {
    /// Python's field defaults: `name=""`, `content=""` (template.py:31-34).
    fn default() -> Self {
        Self::new("")
    }
}

impl PromptTemplate {
    /// `PromptTemplate(content=<str>)` with the default delimiters
    /// (`template.py:31-34`; `content` defaults to the empty string).
    pub fn new(content: &str) -> Self {
        Self {
            name: String::new(),
            content: PromptContent::Text(content.to_string()),
            placeholder_prefix: DEFAULT_PLACEHOLDER_PREFIX.to_string(),
            placeholder_suffix: DEFAULT_PLACEHOLDER_SUFFIX.to_string(),
        }
    }

    /// `PromptTemplate(content=<list[BaseMessage]>)` with the default
    /// delimiters.
    pub fn from_messages(messages: Vec<BaseMessage>) -> Self {
        Self {
            name: String::new(),
            content: PromptContent::Messages(messages),
            placeholder_prefix: DEFAULT_PLACEHOLDER_PREFIX.to_string(),
            placeholder_suffix: DEFAULT_PLACEHOLDER_SUFFIX.to_string(),
        }
    }

    /// The pydantic coercion behind `PromptTemplate(content=...)`
    /// (`template.py:32`): a JSON string becomes [`PromptContent::Text`], a
    /// JSON array is deserialized element-wise into [`BaseMessage`]s. Anything
    /// else is `PROMPT_TEMPLATE_INVALID` (see the module divergences).
    pub fn from_value(content: &Value) -> Result<Self, BaseError> {
        let parsed = match content {
            Value::String(text) => PromptContent::Text(text.clone()),
            Value::Array(items) => {
                let mut messages = Vec::with_capacity(items.len());
                for item in items {
                    messages.push(serde_json::from_value::<BaseMessage>(item.clone()).map_err(
                        |e| {
                            build_error(
                                StatusCode::PromptTemplateInvalid,
                                format!(
                                    "prompt template type must be in str or list[BaseMessage]: {e}"
                                ),
                            )
                        },
                    )?);
                }
                PromptContent::Messages(messages)
            }
            _ => {
                return Err(build_error(
                    StatusCode::PromptTemplateInvalid,
                    "prompt template type must be in str or list[BaseMessage]",
                ))
            }
        };
        Ok(Self {
            name: String::new(),
            content: parsed,
            placeholder_prefix: DEFAULT_PLACEHOLDER_PREFIX.to_string(),
            placeholder_suffix: DEFAULT_PLACEHOLDER_SUFFIX.to_string(),
        })
    }

    /// Python `name` setter chain (`template.py:31`, propagated by `format`).
    pub fn with_name(mut self, name: &str) -> Self {
        self.name = name.to_string();
        self
    }

    /// The raw content (`content()` accessor of `template.py:32`).
    pub fn content(&self) -> &PromptContent {
        &self.content
    }

    /// The string shape's text, or `None` when the content is a message list.
    pub fn text(&self) -> Option<&str> {
        match &self.content {
            PromptContent::Text(text) => Some(text),
            PromptContent::Messages(_) => None,
        }
    }

    /// Python `to_messages` (`template.py:37-55`): an empty or string content
    /// yields one `UserMessage`/nothing, a message list is deep-copied.
    ///
    /// The Python type guard (template.py:49-53) is enforced at construction
    /// here (see the module divergences), so this cannot fail.
    pub fn to_messages(&self) -> Vec<BaseMessage> {
        match &self.content {
            // `if not self.content: return []` — an empty string or empty list.
            PromptContent::Text(text) if text.is_empty() => Vec::new(),
            PromptContent::Text(text) => vec![user_message(text)],
            PromptContent::Messages(messages) => messages.clone(),
        }
    }

    /// Python `format` (`template.py:58-80`): substitute every placeholder of
    /// the content from `keywords` and return the new template.
    ///
    /// `None` or an empty object returns a copy, unchanged
    /// (`if not keywords`, template.py:65-66); keys the template does not
    /// mention are ignored, and a `null`/absent value leaves the `{{key}}`
    /// literal in place (assembler.py:109-115).
    pub fn format(&self, keywords: Option<&Value>) -> Result<Self, BaseError> {
        let keywords = match keywords {
            Some(Value::Object(map)) if !map.is_empty() => map,
            _ => return Ok(self.clone()),
        };
        let prefix = self.placeholder_prefix.as_str();
        let suffix = self.placeholder_suffix.as_str();

        let content = match &self.content {
            PromptContent::Text(text) => {
                PromptContent::Text(substitute_string(text, keywords, prefix, suffix)?)
            }
            PromptContent::Messages(messages) => {
                let mut out = messages.clone();
                for message in out.iter_mut() {
                    // `_get_formatter_list` (assembler.py:36-73): a string
                    // content gets a text formatter, a non-empty list of dicts
                    // a dict formatter, anything else no formatter at all.
                    match &message.content {
                        Value::String(text) => {
                            message.content =
                                Value::String(substitute_string(text, keywords, prefix, suffix)?);
                        }
                        Value::Array(items) if !items.is_empty() && items[0].is_object() => {
                            let mut placeholders = Vec::new();
                            collect_placeholders(
                                &message.content,
                                &mut placeholders,
                                prefix,
                                suffix,
                            )?;
                            message.content = substitute(
                                &message.content,
                                &placeholders,
                                keywords,
                                prefix,
                                suffix,
                            )?;
                        }
                        _ => {}
                    }
                }
                PromptContent::Messages(out)
            }
        };

        Ok(Self {
            name: self.name.clone(),
            content,
            placeholder_prefix: self.placeholder_prefix.clone(),
            placeholder_suffix: self.placeholder_suffix.clone(),
        })
    }
}

/// Python `UserMessage(content=...)` (message.py) with the default role.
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

/// Substitute every placeholder of one string (`TextableVariable.update`,
/// textable.py:78-110).
///
/// Placeholders are discovered once (deduplicated, first-seen order) and then
/// replaced sequentially, so a substituted value that itself contains another
/// `{{placeholder}}` is substituted in turn — same order as Python's loop over
/// `self.placeholders`.
fn substitute_string(
    text: &str,
    keywords: &Map<String, Value>,
    prefix: &str,
    suffix: &str,
) -> Result<String, BaseError> {
    let mut out = text.to_string();
    for placeholder in scan_placeholders(text, prefix, suffix)? {
        let replacement = resolve(placeholder.as_str(), keywords, prefix, suffix)?;
        out = out.replace(
            &format!("{prefix}{placeholder}{suffix}"),
            replacement.as_str(),
        );
    }
    Ok(out)
}

/// Deep substitution over a message's structured content
/// (`DictableVariable.update`/`_recursive_format`, dictable.py:161-209).
fn substitute(
    value: &Value,
    placeholders: &[String],
    keywords: &Map<String, Value>,
    prefix: &str,
    suffix: &str,
) -> Result<Value, BaseError> {
    Ok(match value {
        Value::String(text) => {
            let mut out = text.to_string();
            for placeholder in placeholders {
                // `if placeholder_str not in formatted_text: continue`
                // (dictable.py:180-181) — a global replace is a no-op anyway.
                let replacement = resolve(placeholder.as_str(), keywords, prefix, suffix)?;
                out = out.replace(
                    &format!("{prefix}{placeholder}{suffix}"),
                    replacement.as_str(),
                );
            }
            Value::String(out)
        }
        Value::Array(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                out.push(substitute(item, placeholders, keywords, prefix, suffix)?);
            }
            Value::Array(out)
        }
        Value::Object(map) => {
            let mut out = Map::new();
            for (key, item) in map {
                out.insert(
                    key.clone(),
                    substitute(item, placeholders, keywords, prefix, suffix)?,
                );
            }
            Value::Object(out)
        }
        other => other.clone(),
    })
}

/// The substituted text for one placeholder (`Variable.eval` +
/// `TextableVariable.update`, textable.py:78-110).
///
/// `{{key}}` resolves through `keywords`; `{{a.b}}` walks objects. A
/// `null`/absent top-level key leaves the literal placeholder in place
/// (assembler.py:109-115) — unless the placeholder is dotted, where Python's
/// injected default (`"{{a}}"`) is then walked into its second segment and
/// fails (module divergences).
fn resolve(
    placeholder: &str,
    keywords: &Map<String, Value>,
    prefix: &str,
    suffix: &str,
) -> Result<String, BaseError> {
    let mut segments = placeholder.split('.');
    let first = segments.next().unwrap_or_default();

    if matches!(keywords.get(first), None | Some(Value::Null)) {
        if placeholder.contains('.') {
            return Err(placeholder_error(placeholder));
        }
        return Ok(format!("{prefix}{placeholder}{suffix}"));
    }

    let mut current = keywords.get(first).unwrap_or(&Value::Null);
    for segment in segments {
        current = match current {
            Value::Object(map) => map.get(segment).unwrap_or(&Value::Null),
            // Python's `getattr(value, node)` on a non-dict (textable.py:92).
            _ => return Err(placeholder_error(placeholder)),
        };
    }

    if !matches!(
        current,
        Value::String(_) | Value::Number(_) | Value::Bool(_)
    ) {
        // Python logs `prompt_logger.info("Converting non-string value using
        // str()."...)` here (textable.py:100-107).
        log::debug!(
            "prompt template: converting non-string value with str() for placeholder `{placeholder}`"
        );
    }

    Ok(python_str(current))
}

/// Python's `build_error(PROMPT_ASSEMBLER_VARIABLE_INIT_FAILED,
/// error_msg=f"error parsing the placeholder `{p}`")` (textable.py:94-98).
fn placeholder_error(placeholder: &str) -> BaseError {
    build_error(
        StatusCode::PromptAssemblerVariableInitFailed,
        format!("error parsing the placeholder `{placeholder}`"),
    )
}

/// `re.finditer(prefix + r"([^{}]*?)" + suffix)` (textable.py:56-66): the
/// placeholders of one string, stripped, deduplicated, in first-seen order.
///
/// An empty placeholder (e.g. `{{}}`) is
/// `PROMPT_ASSEMBLER_VARIABLE_INIT_FAILED` "placeholders cannot be empty
/// string" (textable.py:60-64).
fn scan_placeholders(text: &str, prefix: &str, suffix: &str) -> Result<Vec<String>, BaseError> {
    let chars: Vec<char> = text.chars().collect();
    let prefix_chars: Vec<char> = prefix.chars().collect();
    let suffix_chars: Vec<char> = suffix.chars().collect();

    let mut found: Vec<String> = Vec::new();
    let mut index = 0usize;
    while index + prefix_chars.len() <= chars.len() {
        if chars[index..index + prefix_chars.len()] != prefix_chars[..] {
            index += 1;
            continue;
        }
        // `[^{}]*?` — non-greedy, no braces, up to the nearest suffix.
        let body_start = index + prefix_chars.len();
        let mut cursor = body_start;
        let mut body_end = None;
        while cursor + suffix_chars.len() <= chars.len() {
            if chars[cursor..cursor + suffix_chars.len()] == suffix_chars[..] {
                body_end = Some(cursor);
                break;
            }
            if chars[cursor] == '{' || chars[cursor] == '}' {
                break;
            }
            cursor += 1;
        }
        match body_end {
            Some(end) => {
                let raw: String = chars[body_start..end].iter().collect();
                let placeholder = raw.trim().to_string();
                if placeholder.is_empty() {
                    return Err(build_error(
                        StatusCode::PromptAssemblerVariableInitFailed,
                        "placeholders cannot be empty string",
                    ));
                }
                if !found.contains(&placeholder) {
                    found.push(placeholder);
                }
                index = end + suffix_chars.len();
            }
            None => index += 1,
        }
    }
    Ok(found)
}

/// `DictableVariable._scan_placeholders` (dictable.py:143-159) — the
/// placeholders of a whole list/dict structure, deduplicated in scan order.
fn collect_placeholders(
    value: &Value,
    found: &mut Vec<String>,
    prefix: &str,
    suffix: &str,
) -> Result<(), BaseError> {
    match value {
        Value::String(text) => {
            for placeholder in scan_placeholders(text, prefix, suffix)? {
                if !found.contains(&placeholder) {
                    found.push(placeholder);
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_placeholders(item, found, prefix, suffix)?;
            }
        }
        Value::Object(map) => {
            for item in map.values() {
                collect_placeholders(item, found, prefix, suffix)?;
            }
        }
        _ => {}
    }
    Ok(())
}

/// Python `str(value)` for the substituted value (textable.py:109) — a bare
/// string, `True`/`False`/`None`, a number, or a container rendered as
/// Python's `repr`.
fn python_str(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => python_repr(other),
    }
}

/// Python `repr(value)` for the container case of `str()`: single-quoted
/// strings, `True`/`False`/`None`, `, `-joined elements.
fn python_repr(value: &Value) -> String {
    match value {
        Value::Null => "None".to_string(),
        Value::Bool(true) => "True".to_string(),
        Value::Bool(false) => "False".to_string(),
        Value::Number(number) => python_number(number),
        Value::String(text) => format!("'{}'", escape_python_string(text)),
        Value::Array(items) => {
            let rendered: Vec<String> = items.iter().map(python_repr).collect();
            format!("[{}]", rendered.join(", "))
        }
        Value::Object(map) => {
            let rendered: Vec<String> = map
                .iter()
                .map(|(key, item)| {
                    format!("'{}': {}", escape_python_string(key), python_repr(item))
                })
                .collect();
            format!("{{{}}}", rendered.join(", "))
        }
    }
}

/// Python's `repr` string escaping (the `'`-quoted form).
fn escape_python_string(text: &str) -> String {
    text.replace('\\', "\\\\").replace('\'', "\\'")
}

/// Python's `str`/`repr` of a number: integers verbatim, floats with a `.0`
/// for whole values (`3.0` → `"3.0"`, not Rust's `"3"`).
fn python_number(number: &serde_json::Number) -> String {
    if let Some(int) = number.as_i64() {
        return int.to_string();
    }
    if let Some(uint) = number.as_u64() {
        return uint.to_string();
    }
    let float = number.as_f64().unwrap_or_default();
    if float.is_finite() && float.fract() == 0.0 && float.abs() < 1e16 {
        format!("{float:.1}")
    } else {
        float.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn format_value(template: &PromptTemplate, keywords: Value) -> PromptTemplate {
        template.format(Some(&keywords)).unwrap()
    }

    // ---- placeholder discovery (textable.py:50-76) ----

    #[test]
    fn empty_placeholder_is_rejected() {
        // `pytest.raises(BaseError, TextableVariable, text="{{}}")`
        // (test_template_assemble.py:19).
        let error = scan_placeholders("{{}}", "{{", "}}").unwrap_err();
        assert_eq!(
            error.code(),
            StatusCode::PromptAssemblerVariableInitFailed.code()
        );
        assert!(error
            .message()
            .contains("placeholders cannot be empty string"));
    }

    #[test]
    fn placeholders_are_collected_in_order_and_deduplicated() {
        let found = scan_placeholders("{{x}}{{y}}{{x}}", "{{", "}}").unwrap();
        assert_eq!(found, vec!["x", "y"]);
    }

    #[test]
    fn custom_delimiters_are_honoured() {
        // `TextableVariable(text="Hello, <<>>!", prefix="<<", suffix=">>")` raises
        // (test_template_assemble.py:60-63).
        let error = scan_placeholders("Hello, <<>>!", "<<", ">>").unwrap_err();
        assert_eq!(
            error.code(),
            StatusCode::PromptAssemblerVariableInitFailed.code()
        );
        let found = scan_placeholders("a ${domain}$ b", "${", "}$").unwrap();
        assert_eq!(found, vec!["domain"]);
    }

    #[test]
    fn an_extra_opening_brace_yields_one_placeholder() {
        // The non-greedy body cannot contain braces, so `{{{a}}}` is `{{` + `a` + `}}`.
        assert_eq!(scan_placeholders("{{{a}}}", "{{", "}}").unwrap(), vec!["a"]);
    }

    // ---- substitution (textable.py:78-110) ----

    #[test]
    fn text_substitutes_a_string_placeholder() {
        let template = PromptTemplate::new("You're an expert in the domain of {{domain}}.");
        let formatted = format_value(&template, json!({"domain": "science"}));
        assert_eq!(
            formatted.text(),
            Some("You're an expert in the domain of science.")
        );
    }

    #[test]
    fn text_substitutes_numbers_and_bools_like_python_str() {
        assert_eq!(
            format_value(
                &PromptTemplate::new("This value is {{value}}."),
                json!({"value": 42})
            )
            .text(),
            Some("This value is 42.")
        );
        assert_eq!(
            format_value(&PromptTemplate::new("Count: {{num}}"), json!({"num": true})).text(),
            Some("Count: True")
        );
        assert_eq!(
            format_value(
                &PromptTemplate::new("Total: {{num}}"),
                json!({"num": 100.0})
            )
            .text(),
            Some("Total: 100.0")
        );
    }

    #[test]
    fn dotted_placeholders_walk_objects() {
        let formatted = format_value(
            &PromptTemplate::new("Hello, {{user.name}}!"),
            json!({"user": {"name": "Alice"}}),
        );
        assert_eq!(formatted.text(), Some("Hello, Alice!"));
    }

    #[test]
    fn dotted_placeholder_through_a_non_object_fails() {
        // Python: `getattr("x", "name")` → AttributeError → build_error
        // "error parsing the placeholder" (textable.py:92-98).
        let error = PromptTemplate::new("Hi {{user.name}}")
            .format(Some(&json!({"user": "plain"})))
            .unwrap_err();
        assert_eq!(
            error.code(),
            StatusCode::PromptAssemblerVariableInitFailed.code()
        );
        assert!(error
            .message()
            .contains("error parsing the placeholder `user.name`"));
    }

    #[test]
    fn missing_and_null_keys_keep_the_placeholder() {
        // Partial fill retains `{{domain}}` (test_template_assemble.py:213-221).
        let template = PromptTemplate::new("expert in {{domain}} / {{memory}}");
        let partial = format_value(&template, json!({"memory": "m"}));
        assert_eq!(partial.text(), Some("expert in {{domain}} / m"));
        let with_null = format_value(&template, json!({"domain": null, "memory": "m"}));
        assert_eq!(with_null.text(), Some("expert in {{domain}} / m"));
        // Filling the rest completes the substitution.
        assert_eq!(
            format_value(&partial, json!({"domain": "math"})).text(),
            Some("expert in math / m")
        );
    }

    #[test]
    fn redundant_keywords_are_ignored() {
        // test_template_assemble.py:254-257.
        let formatted = format_value(
            &PromptTemplate::new("Hi {{name}}"),
            json!({"name": "Bob", "age": 20}),
        );
        assert_eq!(formatted.text(), Some("Hi Bob"));
    }

    #[test]
    fn none_or_empty_keywords_return_an_unchanged_copy() {
        // test_template_assemble.py:244-252.
        let template = PromptTemplate::new("Hello {{name}}");
        assert_eq!(
            template.format(None).unwrap().text(),
            Some("Hello {{name}}")
        );
        assert_eq!(
            template.format(Some(&json!({}))).unwrap().text(),
            Some("Hello {{name}}")
        );
    }

    #[test]
    fn a_container_value_renders_as_python_repr() {
        // test_template_assemble.py:204-211 — `str([{...}])` keeps single quotes.
        // Key order is Python's: `serde_json`'s `preserve_order` feature makes
        // `Value::Object` an `IndexMap`, so the nested dict renders in
        // insertion order exactly as a Python `dict` does.
        let template = PromptTemplate::new("`#system#`math`#user#`{{memory}}");
        let formatted = format_value(
            &template,
            json!({"memory": [{"role": "user", "content": "你是谁"}]}),
        );
        assert_eq!(
            formatted.text(),
            Some("`#system#`math`#user#`[{'role': 'user', 'content': '你是谁'}]")
        );
        // The other declaration order renders as declared, not sorted.
        let content_first = format_value(
            &template,
            json!({"memory": [{"content": "你是谁", "role": "user"}]}),
        );
        assert_eq!(
            content_first.text(),
            Some("`#system#`math`#user#`[{'content': '你是谁', 'role': 'user'}]")
        );
    }

    #[test]
    fn python_repr_covers_the_python_scalar_forms() {
        assert_eq!(python_str(&json!(null)), "None");
        assert_eq!(python_str(&json!(true)), "True");
        assert_eq!(python_str(&json!(false)), "False");
        assert_eq!(python_str(&json!(3)), "3");
        assert_eq!(python_str(&json!(3.5)), "3.5");
        assert_eq!(python_str(&json!([1, "a"])), "[1, 'a']");
        assert_eq!(python_str(&json!({"k": "v"})), "{'k': 'v'}");
    }

    // ---- to_messages (template.py:37-55) ----

    #[test]
    fn to_messages_wraps_a_string_in_one_user_message() {
        let messages = PromptTemplate::new("hi").to_messages();
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].role, "user");
        assert_eq!(messages[0].content, json!("hi"));
    }

    #[test]
    fn to_messages_of_empty_content_is_empty() {
        assert!(PromptTemplate::new("").to_messages().is_empty());
        assert!(PromptTemplate::from_messages(Vec::new())
            .to_messages()
            .is_empty());
    }

    #[test]
    fn to_messages_of_a_message_list_is_a_copy() {
        let messages = vec![
            user_message("a"),
            BaseMessage {
                role: "assistant".to_string(),
                content: json!("b"),
                ..user_message("")
            },
        ];
        let template = PromptTemplate::from_messages(messages.clone());
        assert_eq!(template.to_messages(), messages);
    }

    // ---- message-list content (assembler.py:36-73, dictable.py) ----

    #[test]
    fn message_contents_are_substituted_independently() {
        // test_template_assemble.py:230-242.
        let template = PromptTemplate::from_messages(vec![
            user_message("Hello {{name}}!"),
            BaseMessage {
                role: "assistant".to_string(),
                content: json!("I'm your assistant for {{domain}}."),
                ..user_message("")
            },
        ]);
        let messages =
            format_value(&template, json!({"name": "Alice", "domain": "AI"})).to_messages();
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[0].content, json!("Hello Alice!"));
        assert_eq!(messages[1].content, json!("I'm your assistant for AI."));
    }

    #[test]
    fn structured_message_content_is_substituted_recursively() {
        // test_dict_template_integration (test_template_assemble.py:318-343).
        let template = PromptTemplate::from_messages(vec![
            BaseMessage {
                role: "system".to_string(),
                content: json!("You are a helper."),
                ..user_message("")
            },
            BaseMessage {
                role: "user".to_string(),
                content: json!([
                    {"type": "text", "text": "Describe this: {{query}}"},
                    {"type": "image_url", "image_url": {"url": "{{image_url}}"}}
                ]),
                ..user_message("")
            },
        ]);
        let messages = format_value(
            &template,
            json!({"query": "a cute cat", "image_url": "https://picsum.photos/200"}),
        )
        .to_messages();
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[0].content, json!("You are a helper."));
        assert_eq!(
            messages[1].content,
            json!([
                {"type": "text", "text": "Describe this: a cute cat"},
                {"type": "image_url", "image_url": {"url": "https://picsum.photos/200"}}
            ])
        );
    }

    #[test]
    fn message_content_without_a_formatter_is_left_alone() {
        // `_get_formatter_list` skips a non-string, non-dict-list content
        // (assembler.py:70-72).
        let template = PromptTemplate::from_messages(vec![BaseMessage {
            role: "assistant".to_string(),
            content: json!(3),
            ..user_message("")
        }]);
        let messages = format_value(&template, json!({"name": "Alice"})).to_messages();
        assert_eq!(messages[0].content, json!(3));
    }

    // ---- from_value (pydantic coercion, template.py:32) ----

    #[test]
    fn from_value_accepts_a_string_and_a_message_list() {
        assert_eq!(
            PromptTemplate::from_value(&json!("hi")).unwrap().text(),
            Some("hi")
        );
        let template =
            PromptTemplate::from_value(&json!([{"role": "user", "content": "Hello {query}"}]))
                .unwrap();
        assert_eq!(template.to_messages().len(), 1);
        assert_eq!(template.to_messages()[0].content, json!("Hello {query}"));
    }

    #[test]
    fn from_value_rejects_other_shapes() {
        let error = PromptTemplate::from_value(&json!(3)).unwrap_err();
        assert_eq!(error.code(), StatusCode::PromptTemplateInvalid.code());
        // A list element that is not a message is rejected element-wise.
        assert!(PromptTemplate::from_value(&json!(["nope"])).is_err());
    }

    #[test]
    fn placeholders_that_are_not_present_are_left_verbatim() {
        // The `{query}` single-brace form of llm_comp fixtures is not a
        // placeholder for this dialect.
        let formatted = format_value(
            &PromptTemplate::new("Hello {query}"),
            json!({"query": "pytest"}),
        );
        assert_eq!(formatted.text(), Some("Hello {query}"));
    }
}
