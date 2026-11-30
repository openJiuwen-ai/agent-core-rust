//! Message conversion and entity update helpers — the port of
//! `openjiuwen/core/memory/graph/graph_memory/utils.py` (86 lines).
//!
//! Four helpers, all reached from `base.rs`: [`msg2dict`] and
//! [`assemble_invoke_params`] build the arguments of every LLM call the engine
//! makes, and [`update_entity`] folds an entity-enrich answer back into an
//! [`Entity`].
//!
//! # Divergences (documented)
//!
//! 1. **`msg2dict`'s type guard is the type itself.** Upstream raises
//!    `MEMORY_STORE_VALIDATION_INVALID` when the argument is not a list or
//!    holds anything but a dict or a `BaseMessage` (`:26-31`); the port takes
//!    `&[MessageLike]`, so the first two cases are unrepresentable. The third
//!    still exists where a shape is genuinely open: [`assemble_invoke_params`]
//!    is handed a [`PromptContent`], whose string form *is* upstream's
//!    failure (`:82`), and it raises the same error there.
//! 2. **`preserve_meta` is ported but unused.** Both call sites —
//!    [`assemble_invoke_params`] (`:82`) and `_prepare_episodes`
//!    (`base.py:575`) — take the default `False`. The `True` branch
//!    (`msg.model_dump(mode="python")`, `:33`) is the message's serde dump.
//! 3. **`**kwargs` is gone.** It only ever reached `model_dump` (`:33`) and no
//!    caller passes one.
//! 4. **`str(...)` on a non-scalar renders the JSON way.** `_parse_summary`'s
//!    `str(summary) if summary else ""` (`:46`) answers a Python repr — `True`
//!    for a bool, `{'a': 1}` for an object. The port renders `true` and
//!    `{"a": 1}` (see [`python_str`]). The shapes a summary actually takes — a
//!    string, or a list of them — agree exactly, and so do numbers.
//! 5. **A non-object answer reads as empty instead of raising.**
//!    `extracted_entity_info.get` (`:43`) is a dict method; upstream raises
//!    `AttributeError` when `parse_json` answered a number or a bool. The port
//!    normalizes the answer to a map first ([`extracted_entity_info`]).
//! 6. **An empty parsed array reads as empty instead of raising.**
//!    `extracted_entity_info[0]` (`:44`) is an `IndexError` on `[]`; the port
//!    answers the empty map the same way it does a missing answer.
//! 7. **`casefold` is `to_lowercase`** (`:50`). The three probe words are
//!    ASCII, where the two agree.
//! 8. **[`is_truthy`] is memory-local.** Python's `if output_model:` (`:83`)
//!    is truthiness over a `Value`; the same test lives in `workflow/base.rs`
//!    (`:169`) but that is layer 3, and `memory` may not name it (assertion
//!    10). The port keeps its own copy here, at the bottom of the graph
//!    engine, for [`assemble_invoke_params`] and for the callers in
//!    [`super::parse_llm_response`].

use serde_json::{Map, Value};

use crate::common::exception::{BaseError, StatusCode, StatusCodeTemplate};
use crate::memory::graph::extraction::parse_response::parse_json;
use crate::memory::graph::graph_object::Entity;
use crate::models::message::BaseMessage;
use crate::models::prompt::{PromptContent, PromptTemplate};

/// `MEMORY_STORE_VALIDATION_INVALID`'s `store_type` (`:30`, `:82`).
const STORE_TYPE: &str = "graph memory";

/// `build_error(MEMORY_STORE_VALIDATION_INVALID, store_type="graph memory",
/// error_msg=…)` (`:29-33`).
pub(crate) fn validation_error(error_msg: impl Into<String>) -> BaseError {
    let error_msg = error_msg.into();
    StatusCodeTemplate::new(StatusCode::MemoryStoreValidationInvalid)
        .with("store_type", Value::from(STORE_TYPE))
        .with("error_msg", Value::from(error_msg.clone()))
        .build(error_msg)
}

/// Python truthiness over a [`Value`] — `if x:` in the upstream source.
///
/// Falsy is `None`, `False`, `0`/`0.0`, `""`, `[]` and `{}`; everything else is
/// truthy. `memory` carries its own copy because the identical helper in
/// `workflow/base.rs:169` belongs to layer 3 (divergence 8).
pub(crate) fn is_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(flag) => *flag,
        Value::Number(number) => number.as_f64().map(|n| n != 0.0).unwrap_or(true),
        Value::String(text) => !text.is_empty(),
        Value::Array(items) => !items.is_empty(),
        Value::Object(object) => !object.is_empty(),
    }
}

// ---- MessageLike (utils.py:27) ----

/// Python `dict | BaseMessage` (`:27`) — one entry of the `messages` list
/// `msg2dict` accepts.
#[derive(Clone, Debug, PartialEq)]
pub enum MessageLike {
    /// A message already in dict shape; it passes through unchanged.
    Dict(Map<String, Value>),
    /// A [`BaseMessage`], converted to `role` / `content` (or dumped, when
    /// `preserve_meta` is set).
    Message(Box<BaseMessage>),
}

impl MessageLike {
    /// A raw dict entry.
    pub fn dict(object: Map<String, Value>) -> Self {
        Self::Dict(object)
    }

    /// A message entry.
    pub fn message(message: BaseMessage) -> Self {
        Self::Message(Box::new(message))
    }
}

// ---- msg2dict (utils.py:22) ----

/// `msg2dict` (`:22-34`) — the message list as a list of dicts.
///
/// `preserve_meta=False` answers `{role, content}` for a [`BaseMessage`]
/// (`:34`); `preserve_meta=True` answers its full dump (`:33`, divergence 2).
/// A dict entry is returned as it stands either way.
pub fn msg2dict(messages: &[MessageLike], preserve_meta: bool) -> Vec<Map<String, Value>> {
    messages
        .iter()
        .map(|message| match message {
            MessageLike::Dict(object) => object.clone(),
            MessageLike::Message(message) if preserve_meta => serde_json::to_value(&**message)
                .ok()
                .and_then(|value| match value {
                    Value::Object(object) => Some(object),
                    _ => None,
                })
                .unwrap_or_default(),
            MessageLike::Message(message) => {
                // `dict(role=msg.role, content=msg.content)` (`:34`).
                let mut object = Map::new();
                object.insert("role".to_string(), Value::String(message.role.clone()));
                object.insert("content".to_string(), message.content.clone());
                object
            }
        })
        .collect()
}

// ---- assemble_invoke_params (utils.py:78) ----

/// `assemble_invoke_params` (`:78-85`) — the request of one LLM call: the
/// formatted template's messages, and the response format when there is one.
///
/// The template is formatted with `kwargs` first (`:82`); a string template
/// answers the same validation failure `msg2dict` raises upstream
/// (divergence 1). `output_model` is Python-truthy-tested (`:83`), so an empty
/// object adds nothing.
pub fn assemble_invoke_params(
    kwargs: &Map<String, Value>,
    template: &PromptTemplate,
    output_model: Option<&Value>,
) -> Result<Map<String, Value>, BaseError> {
    let formatted = template.format(Some(&Value::Object(kwargs.clone())))?;
    let messages: Vec<MessageLike> = match &formatted.content {
        PromptContent::Messages(messages) => {
            messages.iter().cloned().map(MessageLike::message).collect()
        }
        // `msg2dict`'s `isinstance(messages, list)` guard (`:26-31`).
        PromptContent::Text(_) => {
            return Err(validation_error(
                "Input is not a list of dict or BaseMessage",
            ))
        }
    };

    let mut params = Map::new();
    params.insert(
        "messages".to_string(),
        Value::Array(
            msg2dict(&messages, false)
                .into_iter()
                .map(Value::Object)
                .collect(),
        ),
    );
    if let Some(output_model) = output_model {
        if is_truthy(output_model) {
            params.insert("response_format".to_string(), output_model.clone());
        }
    }
    Ok(params)
}

// ---- update_entity (utils.py:37) ----

/// `update_entity` (`:37-47`) — fold an entity-enrich answer into `entity`.
///
/// The answer is parsed against `extraction_schema` and then read for its
/// `summary` and `attributes` members; a member that is absent, or that parses
/// to the wrong shape, leaves the entity as it was.
pub fn update_entity(entity: &mut Entity, response: &str, extraction_schema: &Value) {
    let extracted = extracted_entity_info(response, extraction_schema);
    parse_summary(entity, &extracted);
    parse_attributes(entity, &extracted);
}

/// `parse_json(...) or {}`, the list/string normalization and the two `dict`
/// coercions of `:38-42`, all folded into "the map the member lookups run
/// against" (divergences 5, 6).
fn extracted_entity_info(response: &str, extraction_schema: &Value) -> Map<String, Value> {
    let parsed =
        parse_json(response, Some(extraction_schema)).unwrap_or_else(|| Value::Object(Map::new()));
    // `if isinstance(extracted_entity_info, list): extracted_entity_info[0]`.
    let parsed = match parsed {
        Value::Array(items) => items.into_iter().next().unwrap_or(Value::Null),
        other => other,
    };
    match parsed {
        // `dict(summary=extracted_entity_info)` (`:42`).
        Value::String(text) => {
            let mut object = Map::new();
            object.insert("summary".to_string(), Value::String(text));
            object
        }
        Value::Object(object) => object,
        _ => Map::new(),
    }
}

/// Python `str(value)` — the rendering `_parse_summary` (`:55`) and the fact
/// de-duplication (`parse_llm_response.rs:102`) both need (divergence 4).
pub(crate) fn python_str(value: &Value) -> String {
    match value {
        Value::Bool(true) => "True".to_string(),
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// `_parse_summary` (`:50-57`) — set `entity.content` from the answer's
/// `summary`, unless it is blank or one of the three placeholder words.
fn parse_summary(entity: &mut Entity, extracted: &Map<String, Value>) {
    let summary = match extracted.get("summary") {
        // `get("summary", "")`, and a JSON `null` — both falsy upstream.
        None | Some(Value::Null) => String::new(),
        Some(Value::String(text)) => text.clone(),
        // `"\n".join(line.strip() for line in summary)` (`:53`). A non-string
        // element raises upstream; the port reads it as the empty line.
        Some(Value::Array(lines)) => lines
            .iter()
            .map(|line| line.as_str().unwrap_or_default().trim())
            .collect::<Vec<_>>()
            .join("\n"),
        // `str(summary) if summary else ""` (`:55`).
        Some(other) if is_truthy(other) => python_str(other),
        Some(_) => String::new(),
    };
    let summary = summary.trim().to_string();
    let cleaned = summary.to_lowercase();
    if !summary.is_empty()
        && !["null", "none", "empty"]
            .iter()
            .any(|word| cleaned.contains(word))
    {
        entity.content = summary;
    }
}

/// `_parse_attributes` (`:60-70`) — set `entity.attributes` from the answer's
/// `attributes`, refusing anything that is not a non-empty object.
fn parse_attributes(entity: &mut Entity, extracted: &Map<String, Value>) {
    let attributes = match extracted.get("attributes") {
        None => None,
        // `attributes = parse_json(attributes)` (`:62`).
        Some(Value::String(text)) => parse_json(text, None),
        // `attributes = dict(attributes)` (`:64`).
        Some(Value::Array(items)) => pairs_to_object(items),
        Some(other) => Some(other.clone()),
    };
    let attributes = match attributes {
        Some(Value::Object(object)) => object,
        // `if not isinstance(attributes, dict): attributes = {}` (`:68`).
        _ => Map::new(),
    };
    if !attributes.is_empty() {
        entity.attributes = attributes;
    }
}

/// Python `dict(attributes)` on a list (`:64`) — a list of two-element pairs,
/// or `None` where upstream would raise and fall through to `{}`
/// (divergence 7).
fn pairs_to_object(items: &[Value]) -> Option<Value> {
    let mut object = Map::new();
    for item in items {
        let Value::Array(pair) = item else {
            return None;
        };
        let [key, value] = pair.as_slice() else {
            return None;
        };
        let key = key.as_str()?;
        object.insert(key.to_string(), value.clone());
    }
    Some(Value::Object(object))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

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

    fn sample_entity() -> Entity {
        let mut entity = Entity::new("e1", 0);
        entity.content = "original".to_string();
        entity
    }

    #[test]
    fn a_message_becomes_role_and_content() {
        // :34 — `dict(role=msg.role, content=msg.content)`.
        let messages = [MessageLike::message(message("user", "hello"))];
        let converted = msg2dict(&messages, false);
        assert_eq!(converted[0]["role"], "user");
        assert_eq!(converted[0]["content"], "hello");
        // Nothing else comes along.
        assert_eq!(converted[0].len(), 2);
    }

    #[test]
    fn preserve_meta_keeps_every_field() {
        // :33 — `msg.model_dump(mode="python")`.
        let messages = [MessageLike::message(message("user", "hello"))];
        let dumped = &msg2dict(&messages, true)[0];
        assert_eq!(dumped["role"], "user");
        assert_eq!(dumped["content"], "hello");
        assert_eq!(dumped["name"], Value::Null);
        assert!(dumped.contains_key("tool_calls"));
    }

    #[test]
    fn a_dict_passes_through_unchanged() {
        // :34 — the `else msg` branch.
        let dict = json!({"role": "assistant", "content": "hi", "extra": 1});
        let messages = [MessageLike::dict(dict.as_object().unwrap().clone())];
        assert_eq!(
            msg2dict(&messages, false)[0],
            dict.as_object().unwrap().clone()
        );
        assert_eq!(
            msg2dict(&messages, true)[0],
            dict.as_object().unwrap().clone()
        );
    }

    #[test]
    fn assemble_invoke_params_fills_messages_and_response_format() {
        // :82-84.
        let template = PromptTemplate::from_messages(vec![message("system", "answer {{q}}")]);
        let kwargs = json!({"q": "why"}).as_object().unwrap().clone();
        let schema = json!({"type": "json_object"});

        let params = assemble_invoke_params(&kwargs, &template, Some(&schema)).expect("assembles");
        assert_eq!(
            params["messages"],
            json!([{"role": "system", "content": "answer why"}])
        );
        assert_eq!(params["response_format"], schema);
    }

    #[test]
    fn a_string_template_is_the_validation_failure() {
        // :26-31 — `isinstance(messages, list)` fails on the formatted text.
        let template = PromptTemplate::new("answer {{q}}");
        let kwargs = json!({"q": "why"}).as_object().unwrap().clone();
        let error = assemble_invoke_params(&kwargs, &template, None).expect_err("rejects");
        assert_eq!(error.code(), 158008);
        assert!(error
            .to_string()
            .contains("not a list of dict or BaseMessage"));
    }

    #[test]
    fn an_empty_output_model_is_skipped() {
        // :83 — `if output_model:` is truthiness, so `{}` adds nothing.
        let template = PromptTemplate::from_messages(vec![message("user", "q")]);
        let kwargs = Map::new();
        assert!(
            !assemble_invoke_params(&kwargs, &template, Some(&json!({})))
                .expect("assembles")
                .contains_key("response_format")
        );
        assert!(!assemble_invoke_params(&kwargs, &template, None)
            .expect("assembles")
            .contains_key("response_format"));
    }

    #[test]
    fn the_truthiness_test_matches_python() {
        // :83 — the falsy shapes of `if x:`.
        for falsy in [
            json!(null),
            json!(false),
            json!(0),
            json!(0.0),
            json!(""),
            json!([]),
            json!({}),
        ] {
            assert!(!is_truthy(&falsy), "{falsy}");
        }
        for truthy in [
            json!(true),
            json!(1),
            json!("x"),
            json!([0]),
            json!({"a": 0}),
        ] {
            assert!(is_truthy(&truthy), "{truthy}");
        }
    }

    #[test]
    fn update_entity_takes_the_summary_and_the_attributes() {
        // :37-47 with a well-formed answer. The schema carries no `required`,
        // so `parse_json` answers the answer itself rather than the emptied
        // map its `must_contain_key` branch always answers
        // (`parse_response.rs`, divergence 1).
        let schema = json!({});
        let response =
            "```json\n{\"summary\": \"Alice likes tea\", \"attributes\": {\"age\": 30}}\n```";
        let mut entity = sample_entity();
        update_entity(&mut entity, response, &schema);
        assert_eq!(entity.content, "Alice likes tea");
        assert_eq!(
            entity.attributes,
            json!({"age": 30}).as_object().unwrap().clone()
        );
    }

    #[test]
    fn a_placeholder_summary_is_ignored() {
        // :56 — `all(null_word not in summary_cleaned for …)`.
        let mut entity = sample_entity();
        update_entity(&mut entity, "{\"summary\": \"NULL\"}", &json!({}));
        assert_eq!(entity.content, "original");

        update_entity(&mut entity, "{\"summary\": \"   \"}", &json!({}));
        assert_eq!(entity.content, "original");
    }

    #[test]
    fn a_list_summary_joins_its_lines() {
        // :53 — `"\n".join(line.strip() for line in summary)`.
        let mut entity = sample_entity();
        update_entity(
            &mut entity,
            "{\"summary\": [\"line one \", \" line two\"]}",
            &json!({}),
        );
        assert_eq!(entity.content, "line one\nline two");
    }

    #[test]
    fn a_top_level_list_answer_is_its_first_element() {
        // :44 — `if isinstance(extracted_entity_info, list): [0]`.
        let mut entity = sample_entity();
        update_entity(&mut entity, "[\"first\", \"second\"]", &json!({}));
        assert_eq!(entity.content, "first");
    }

    #[test]
    fn a_bare_string_answer_reads_as_the_summary() {
        // :41-42 — `dict(summary=extracted_entity_info)`.
        let mut entity = sample_entity();
        update_entity(&mut entity, "```json\n\"just text\"\n```", &json!({}));
        assert_eq!(entity.content, "just text");
    }

    #[test]
    fn attributes_parse_from_a_json_string_and_a_pair_list() {
        // :62 — `parse_json(attributes)`; :64 — `dict(attributes)`.
        let mut entity = sample_entity();
        update_entity(
            &mut entity,
            "{\"summary\": \"s\", \"attributes\": \"{\\\"a\\\": 1}\"}",
            &json!({}),
        );
        assert_eq!(
            entity.attributes,
            json!({"a": 1}).as_object().unwrap().clone()
        );

        let mut entity = sample_entity();
        update_entity(
            &mut entity,
            "{\"summary\": \"s\", \"attributes\": [[\"a\", 1], [\"b\", 2]]}",
            &json!({}),
        );
        assert_eq!(
            entity.attributes,
            json!({"a": 1, "b": 2}).as_object().unwrap().clone()
        );
    }

    #[test]
    fn unparseable_attributes_leave_the_entity_alone() {
        // :66-70 — "Cannot parse, don't risk saving bad data".
        for attributes in [json!("not json"), json!([1, 2]), json!([["a"]]), json!(3)] {
            let mut entity = sample_entity();
            entity.attributes = json!({"kept": true}).as_object().unwrap().clone();
            let response = json!({"summary": "s", "attributes": attributes}).to_string();
            update_entity(&mut entity, &response, &json!({}));
            assert_eq!(
                entity.attributes,
                json!({"kept": true}).as_object().unwrap().clone(),
                "{attributes}"
            );
        }
    }

    #[test]
    fn an_unparseable_answer_leaves_the_entity_alone() {
        // Divergences 5, 6 — a number and an empty array both read as empty.
        for response in ["not json at all", "42", "[]"] {
            let mut entity = sample_entity();
            update_entity(&mut entity, response, &json!({}));
            assert_eq!(entity.content, "original", "{response}");
            assert!(entity.attributes.is_empty(), "{response}");
        }
    }
}
