//! The shared prompt formatting helpers — the port of
//! `openjiuwen/core/memory/graph/extraction/prompts/entity_extraction/base.py`.
//!
//! What every extraction prompt is assembled from: the schema block
//! ([`format_schema_info`]), the source description
//! ([`format_source_description`]), the three keyword groups
//! ([`get_formatting_kwargs`]), the existing relations and entities a
//! de-duplication prompt is shown ([`format_existing_relations`],
//! [`format_existing_entities`]), the relation-type list
//! ([`format_relation_definitions`]) and the language check
//! ([`ensure_valid_language`]).
//!
//! # Divergences (documented)
//!
//! 1. **The registries are the language tables** (see [`super::super`]).
//!    `REGISTERED_LANGUAGE` (`base.py:18`) is [`LANGUAGES`] — membership is
//!    [`language_table`] answering `Some`, which is also how
//!    [`ensure_valid_language`] checks it.
//! 2. **`language` is a [`&LanguageTable`](LanguageTable).** Every helper here
//!    took a language *name* and looked the registries up by it; the port
//!    takes the table the caller resolved once, so a prompt cannot mix two
//!    languages.
//! 3. **`ensure_valid_language` answers the table, and the non-string arm is
//!    gone.** Upstream takes `language: str | Any` and tries `str(language)`
//!    before failing (`base.py:118-127`); the port's parameter is already a
//!    `&str`. The three `MEMORY_GRAPH_LANGUAGE_INVALID` messages collapse to
//!    the two a `&str` can reach — unsupported and too long — and each renders
//!    the status's own message, as upstream's `error_msg=` keyword does.
//! 4. **`indent` is gone.** `format_schema_info(output_model, indent=2,
//!    language)` (`:30-31`) and `get_formatting_kwargs`' transparent
//!    `output_indent` (`:57`) exist to pass that number to
//!    `json.dumps(indent=…)`; [`serde_json::to_string_pretty`] prints two
//!    spaces, which is every call site's value (`extraction_prompts.py` passes
//!    the default or `indent=2` throughout).
//! 5. **The relations and entities are [`Map`]s, and `start_idx` has no
//!    default.** Upstream's `list[dict]` is what `model_dump()` produces
//!    (`extraction_prompts.py:177,194,261`); Rust has no default arguments, so
//!    `start_idx` is always spelled (upstream's defaults are 1 everywhere but
//!    `dedupe_relation_list`'s `format_existing_relations([…], 0)`,
//!    `extraction_prompts.py:264`).
//! 6. **A template placeholder with no value is left as it stands.**
//!    Upstream's `template.format(i=i, **ent)` (`:115`) raises `KeyError` for
//!    a key the entity does not carry; the port's substitution (shared with
//!    `graph_utils::format_list_of_messages`) leaves the `{key}` literal, and
//!    a non-string value renders by `serde_json` — so a bool reads `true`, not
//!    `True`. Neither is reachable through the built-in templates, which use
//!    only `{i}`, `{name}` and `{content}`.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use crate::common::exception::{BaseError, StatusCode, StatusCodeTemplate};
use crate::memory::graph::extraction::base::{LanguageTable, ModelSpec};
use crate::memory::graph::extraction::entity_type_definition::RelationDef;
use crate::memory::graph::graph_utils::{
    apply_template, format_timestamp_iso, load_stored_time_from_db, render_value,
};

use super::entity_extraction_cn::CN;
use super::entity_extraction_en::EN;

/// `SCHEMA_INFO_HEADER` (`base.py:27`) — what opens the schema block.
pub const SCHEMA_INFO_HEADER: &str = "\n\n---\n";

/// `REGISTERED_LANGUAGE` (`base.py:18`, divergence 1) — the languages this
/// engine can write a prompt in, in registration order.
pub static LANGUAGES: [&LanguageTable; 2] = [&CN, &EN];

/// `REGISTERED_LANGUAGE`'s membership test (divergence 1) — the table for a
/// language code, `None` when the code was never registered.
pub fn language_table(language: &str) -> Option<&'static LanguageTable> {
    LANGUAGES
        .iter()
        .copied()
        .find(|table| table.code == language)
}

// ---- ensure_valid_language (base.py:118) ----

/// `ensure_valid_language` (`:118-142`, divergence 3) — the table for
/// `language`, or `MEMORY_GRAPH_LANGUAGE_INVALID` when the language is not
/// registered or its code is longer than `max_len` (the
/// `db_storage_config.language` column width).
pub fn ensure_valid_language(
    language: &str,
    max_len: usize,
) -> Result<&'static LanguageTable, BaseError> {
    let Some(table) = language_table(language) else {
        let registered = LANGUAGES
            .iter()
            .map(|table| format!("'{}'", table.code))
            .collect::<Vec<_>>()
            .join(", ");
        return Err(language_error(format!(
            "graph memory does not support language {language}, registered: {{{registered}}}"
        )));
    };

    if language.len() > max_len {
        return Err(language_error(format!(
            "language \"{language}\" exceeds max length set in db_storage_config.language ({max_len})"
        )));
    }

    Ok(table)
}

/// `build_error(MEMORY_GRAPH_LANGUAGE_INVALID, error_msg=…)` — the status
/// renders its own message (divergence 3).
fn language_error(error_msg: String) -> BaseError {
    StatusCodeTemplate::new(StatusCode::MemoryGraphLanguageInvalid)
        .with("error_msg", Value::from(error_msg))
        .build("")
}

// ---- format_schema_info (base.py:30) ----

/// `format_schema_info` (`:30-44`) — the schema block appended to a prompt:
/// the referenced JSON models, then the readable field list.
///
/// Answers the empty string for no model, as upstream's falsy guard does.
pub fn format_schema_info(output_model: Option<&ModelSpec>, table: &LanguageTable) -> String {
    let Some(model) = output_model else {
        return String::new();
    };
    let (out_str, ref_dict) = model.readable_schema(table);

    let mut schema_info = SCHEMA_INFO_HEADER.to_string();
    if !ref_dict.is_empty() {
        schema_info.push_str(&format!("# {}\n", table.strings.ref_json_object_def));
        for (name, value) in &ref_dict {
            let value_str = serde_json::to_string_pretty(value).expect("a schema node serializes");
            schema_info.push_str(&format!("## {name}\n```json\n{value_str}\n```\n"));
        }
    }
    schema_info.push_str(&format!(
        "---\n# {}\n```python\n{out_str}\n```",
        table.strings.output_format
    ));
    schema_info
}

// ---- format_source_description (base.py:47) ----

/// `format_source_description` (`:47-51`) — the source description wrapped in
/// its language's tags, or the empty string.
pub fn format_source_description(
    source_description: Option<&str>,
    table: &LanguageTable,
) -> String {
    match source_description {
        Some(description) if !description.is_empty() => {
            let mut values = BTreeMap::new();
            values.insert("source_description", description.to_string());
            apply_template(table.strings.source_description, &values)
        }
        _ => String::new(),
    }
}

// ---- get_formatting_kwargs (base.py:54) ----

/// `get_formatting_kwargs` (`:54-76`) — the three keyword arguments every
/// extraction prompt shares: `source_description`, `extra_message` (the schema
/// block) and `context` (the history and the current content, each wrapped).
pub fn get_formatting_kwargs(
    source_description: Option<&str>,
    output_model: Option<&ModelSpec>,
    history: &str,
    content: &str,
    table: &LanguageTable,
) -> Map<String, Value> {
    let mut context = String::new();
    if !history.is_empty() {
        let mut values = BTreeMap::new();
        values.insert("history", history.to_string());
        context.push_str(&apply_template(table.strings.mark_history_msg, &values));
    }
    if !content.is_empty() {
        let mut values = BTreeMap::new();
        values.insert("content", content.to_string());
        context.push_str(&apply_template(table.strings.mark_current_msg, &values));
    }

    let mut kwargs = Map::new();
    kwargs.insert(
        "source_description".to_string(),
        Value::from(format_source_description(source_description, table)),
    );
    kwargs.insert(
        "extra_message".to_string(),
        Value::from(format_schema_info(output_model, table)),
    );
    kwargs.insert("context".to_string(), Value::from(context));
    kwargs
}

// ---- format_relation_definitions (base.py:79) ----

/// `format_relation_definitions` (`:79-89`) — one line per relation type, or
/// the language's "no relation given" line when there are none.
pub fn format_relation_definitions(
    relation_types: &[RelationDef],
    table: &LanguageTable,
) -> String {
    if relation_types.is_empty() {
        return table.strings.no_relation_given.to_string();
    }
    relation_types
        .iter()
        .map(|relation_type| {
            let mut values = BTreeMap::new();
            values.insert("name", relation_type.name.to_string());
            values.insert("description", relation_type.description(table).to_string());
            values.insert("lhs", relation_type.lhs.name.to_string());
            values.insert("rhs", relation_type.rhs.name.to_string());
            apply_template(table.strings.relation_format, &values)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

// ---- format_existing_relations (base.py:92) ----

/// `format_existing_relations` (`:92-109`) — the stored relations as a
/// numbered list, each optionally carrying its validity window.
pub fn format_existing_relations(
    relations: &[Map<String, Value>],
    start_idx: usize,
    include_time: bool,
) -> String {
    const TEMPLATE: &str = "{i}. {content}";
    let mut string_builder = Vec::with_capacity(relations.len());
    for (i, relation) in relations
        .iter()
        .enumerate()
        .map(|(i, r)| (i + start_idx, r))
    {
        let mut content = relation
            .get("content")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let valid_since = relation
            .get("valid_since")
            .and_then(Value::as_i64)
            .unwrap_or(0);
        let valid_until = relation
            .get("valid_until")
            .and_then(Value::as_i64)
            .unwrap_or(0);
        if include_time && valid_since != -1 {
            let offset_since = relation
                .get("offset_since")
                .and_then(Value::as_i64)
                .unwrap_or(0);
            content.push_str(&format!(
                "\nvalid_since={}",
                stored_time(valid_since, offset_since)
            ));
        }
        if include_time && valid_until != -1 {
            let offset_until = relation
                .get("offset_until")
                .and_then(Value::as_i64)
                .unwrap_or(0);
            content.push_str(&format!(
                "\nvalid_until={}",
                stored_time(valid_until, offset_until)
            ));
        }
        let mut values = BTreeMap::new();
        values.insert("i", i.to_string());
        values.insert("content", content);
        string_builder.push(apply_template(TEMPLATE, &values));
    }
    string_builder.join("\n\n")
}

/// `load_stored_time_from_db(t, offset).isoformat(timespec="seconds")`
/// (`:102,106`) — the ISO form the prompt prints. Not under `-1`, which the
/// caller has already excluded.
fn stored_time(timestamp: i64, offset_units: i64) -> String {
    let stored = load_stored_time_from_db(timestamp, offset_units)
        .expect("a timestamp other than the sentinel loads");
    format_timestamp_iso(stored.timestamp(), Some(*stored.offset()))
}

// ---- format_existing_entities (base.py:112) ----

/// `format_existing_entities` (`:112-115`) — the stored entities as a numbered
/// list through the language's display template.
pub fn format_existing_entities(
    entities: &[Map<String, Value>],
    start_idx: usize,
    table: &LanguageTable,
) -> String {
    entities
        .iter()
        .enumerate()
        .map(|(index, entity)| {
            let mut values = BTreeMap::new();
            for (key, value) in entity {
                values.insert(key.as_str(), render_value(value));
            }
            // `i` is a keyword in the format call, so it wins over a key named
            // `i` — upstream raises for that collision instead.
            values.insert("i", (index + start_idx).to_string());
            apply_template(table.strings.display_entity, &values)
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::graph::extraction::entity_type_definition::{ENTITY_DEF, HUMAN_ENTITY};
    use crate::memory::graph::extraction::extraction_models::ENTITY_EXTRACTION;
    use serde_json::json;

    fn relation(content: &str, valid_since: i64, valid_until: i64) -> Map<String, Value> {
        json!({
            "content": content,
            "valid_since": valid_since,
            "valid_until": valid_until,
            "offset_since": 0,
            "offset_until": 0,
        })
        .as_object()
        .expect("object")
        .clone()
    }

    #[test]
    fn the_registered_languages_are_cn_and_en() {
        // base.py:18 — `REGISTERED_LANGUAGE`.
        assert_eq!(language_table("cn").map(|table| table.code), Some("cn"));
        assert_eq!(language_table("en").map(|table| table.code), Some("en"));
        assert!(language_table("fr").is_none());
    }

    #[test]
    fn a_registered_language_passes_the_check() {
        // base.py:129-142.
        let table = ensure_valid_language("cn", 16).expect("registered");
        assert_eq!(table.code, "cn");
    }

    #[test]
    fn an_unregistered_language_is_the_language_error() {
        // base.py:129-133 — "does not support language".
        let error = ensure_valid_language("fr", 16).expect_err("unsupported");
        assert_eq!(error.code(), 158200);
        assert!(
            error.message().contains("does not support language fr"),
            "{error}"
        );
        assert!(
            error.message().contains("registered: {'cn', 'en'}"),
            "{error}"
        );
    }

    #[test]
    fn a_language_longer_than_the_column_is_the_language_error() {
        // base.py:135-140 — the `db_storage_config.language` width.
        let error = ensure_valid_language("cn", 1).expect_err("too long");
        assert_eq!(error.code(), 158200);
        assert!(
            error.message().contains(
                "language \"cn\" exceeds max length set in db_storage_config.language (1)"
            ),
            "{error}"
        );
    }

    #[test]
    fn a_source_description_is_wrapped_in_its_tags() {
        // base.py:47-51, cn.py:35.
        assert_eq!(
            format_source_description(Some("a chat"), &CN),
            "\n<数据源描述>\na chat\n</数据源描述>\n"
        );
        assert_eq!(format_source_description(None, &CN), "");
        assert_eq!(format_source_description(Some(""), &CN), "");
    }

    #[test]
    fn the_formatting_kwargs_carry_the_three_shared_keys() {
        // base.py:54-76.
        let kwargs =
            get_formatting_kwargs(Some("a chat"), Some(&ENTITY_EXTRACTION), "past", "now", &CN);
        assert_eq!(
            kwargs["source_description"],
            json!("\n<数据源描述>\na chat\n</数据源描述>\n")
        );
        assert_eq!(
            kwargs["context"],
            json!("<历史信息>\npast\n</历史信息>\n<当前信息>\nnow\n</当前信息>\n")
        );
        assert!(kwargs["extra_message"]
            .as_str()
            .expect("text")
            .starts_with("\n\n---\n# 相关JSON Object定义\n## EntityDeclaration\n```json\n"));
    }

    #[test]
    fn an_empty_history_and_content_leave_no_context() {
        // base.py:66-70 — both halves are conditional.
        let kwargs = get_formatting_kwargs(None, None, "", "", &CN);
        assert_eq!(kwargs["context"], json!(""));
        assert_eq!(kwargs["source_description"], json!(""));
        assert_eq!(kwargs["extra_message"], json!(""));
    }

    #[test]
    fn the_schema_info_lists_the_defs_and_the_field_list() {
        // base.py:30-44 — `SCHEMA_INFO_HEADER`, the defs, then the format.
        let schema_info = format_schema_info(Some(&ENTITY_EXTRACTION), &CN);
        assert!(schema_info.starts_with("\n\n---\n# 相关JSON Object定义\n"));
        assert!(schema_info.contains("## EntityDeclaration\n```json\n{\n"));
        assert!(schema_info.contains("\"新提取实体的名字\""));
        assert!(
            schema_info.ends_with(
                "---\n# 输出定义（最终输出需要为JSON）\n```python\n\
                 extracted_entities: list[EntityDeclaration]  # 新提取的实体列表\n```"
            ),
            "{schema_info}"
        );
    }

    #[test]
    fn no_output_model_means_no_schema_block() {
        // base.py:34,44 — the falsy guard answers "".
        assert_eq!(format_schema_info(None, &CN), "");
    }

    #[test]
    fn relation_types_fall_back_to_the_no_relation_line() {
        // base.py:81-89, cn.py:42 — `format_relation_definitions` is always
        // called with `None` upstream (graph_memory/base.py:286).
        assert_eq!(format_relation_definitions(&[], &CN), "无");
        assert_eq!(format_relation_definitions(&[], &EN), "None");

        let relation_type = RelationDef {
            name: "合作",
            lhs: &HUMAN_ENTITY,
            rhs: &ENTITY_DEF,
        };
        assert_eq!(
            format_relation_definitions(&[relation_type], &CN),
            "合作（<Human>-[合作]-<Entity>）：：默认实体联系类型。"
        );
    }

    #[test]
    fn existing_relations_are_numbered_with_their_time_window() {
        // base.py:92-109 — `{i}. {content}`, then the two `name=value` lines.
        let relations = vec![
            relation("works with", 1_757_491_013, 1_757_519_813),
            relation("knows", -1, -1),
        ];
        let formatted = format_existing_relations(&relations, 1, true);
        let expected = [
            "1. works with\n\
             valid_since=2025-09-10T07:56:53+00:00\n\
             valid_until=2025-09-10T15:56:53+00:00",
            "2. knows",
        ]
        .join("\n\n");
        assert_eq!(formatted, expected);
    }

    #[test]
    fn existing_relations_can_drop_the_time_window() {
        // base.py:100,104 — `include_time=False` (relation filtering).
        let relations = vec![relation("works with", 1_757_491_013, 1_757_519_813)];
        assert_eq!(
            format_existing_relations(&relations, 1, false),
            "1. works with"
        );
        // `start_idx=0` is the new-relation case (extraction_prompts.py:264).
        assert_eq!(
            format_existing_relations(&relations, 0, false),
            "0. works with"
        );
    }

    #[test]
    fn existing_entities_are_rendered_through_the_display_template() {
        // base.py:112-115, cn.py:38 — "{i}. {name}：\n{content}".
        let entities = vec![json!({"name": "Alice", "content": "a person"})
            .as_object()
            .expect("object")
            .clone()];
        assert_eq!(
            format_existing_entities(&entities, 1, &CN),
            "1. Alice：\na person"
        );
        assert_eq!(
            format_existing_entities(&entities, 3, &CN),
            "3. Alice：\na person"
        );
    }
}
