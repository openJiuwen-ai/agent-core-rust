//! Prompt assembly — the port of
//! `openjiuwen/core/memory/graph/extraction/extraction_prompts.py`.
//!
//! Eight assemblers, one per extraction call the graph engine makes, plus the
//! helper that lists new entities ([`format_new_entities`]). Each answers an
//! [`ExtractionPrompt`]: the template's keyword arguments, the template itself
//! and the `response_format` the LLM is constrained to.
//!
//! # Divergences (documented)
//!
//! 1. **The triple is a struct, and the template cannot be missing.** Upstream
//!    answers `(kwargs, PromptTemplate, dict)`, the middle element from
//!    `TemplateManager().get(template_name)` — `None` for a name nobody
//!    registered, which its caller then crashes on. The port answers
//!    [`ExtractionPrompt`]; the ten names are the operation constants below
//!    plus `cn`/`en`, and the tables are embedded (manager divergence 2), so a
//!    miss is a defect of this module and panics with the name it looked for
//!    ([`template_required`]).
//! 2. **The manager is a parameter** (D6, §5.2). Every assembler reached
//!    `TemplateManager()` — the process singleton — to fetch its template; the
//!    port takes the [`PromptManager`] the caller holds, as it takes the
//!    language table.
//! 3. **`language` is the resolved table** — the treatment
//!    [`entity_extraction_base`](super::prompts::entity_extraction_base) gives
//!    its helpers (its divergence 2), so the template name takes `table.code`
//!    where upstream interpolates the string.
//! 4. **`indent` is gone.** It only ever reaches `json.dumps` (`:90,127,176,199`)
//!    and every call site leaves it at 2 — `serde_json::to_string_pretty`'s
//!    indent, which [`attribute_json`] uses.
//! 5. **The declarations are values, the stored rows are maps.**
//!    `format_existing_entities` takes `model_dump()` output upstream; the port
//!    converts an [`Entity`] or [`Relation`] row with [`row`] and hands maps,
//!    while a parsed declaration is the
//!    [`EntityDeclaration`] value (extraction_models divergence 1).
//! 6. **`entity_types=None` has no default argument.** Upstream's default is
//!    `[EntityDef()]` (`:64`); Rust has no default parameters, so the
//!    parameter is `Option<&[&EntityDef]>` and a caller's `None` means
//!    [`ENTITY_DEF`] — as a slice of one, which is what
//!    [`format_new_entities`] reads.
//! 7. **`relation_types` is a slice of values.** Upstream types it
//!    `Optional[list[Type[RelationDef]]]` and always passes `None`
//!    (`graph_memory/base.py:283`); the port takes
//!    `Option<&[RelationDef]>`, matching
//!    [`format_relation_definitions`](super::prompts::entity_extraction_base::format_relation_definitions).
//! 8. **The `summary_target` doubling follows Python's number coercion.** An
//!    `int`, a `float` (truncated by `int()`) or a `bool` (an `int` subclass
//!    upstream) is doubled, and so is a string of ASCII digits; any other
//!    string is left alone, which is also where a non-ASCII digit lands
//!    (Python's `str.isdigit` accepts it and `int()` parses it; `str::parse`
//!    does not).
//! 9. **An out-of-range `entity_type_id` panics.** `entity_types[type_id]`
//!    (`:279,284`) raises `IndexError` upstream, which the caller sees as a
//!    failed add; the port's [`type_at`] panics with the index. The prompt asks
//!    the model to answer an index from the list it was shown, so this is the
//!    model answering something it was told not to.
//! 10. **`reference_time` is local time.** `datetime.fromtimestamp(…)
//!     .isoformat(timespec="seconds")` (`:133`) is a naive rendering in the
//!     host's zone; the port reads [`Local`] the same way.

use std::collections::BTreeSet;
use std::sync::Arc;

use chrono::{Local, TimeZone};
use serde::Serialize;
use serde_json::{Map, Value};

use crate::memory::graph::config::EpisodeType;
use crate::memory::graph::extraction::base::{LanguageTable, ModelSpec};
use crate::memory::graph::extraction::entity_type_definition::{
    EntityDef, RelationDef, ENTITY_DEF,
};
use crate::memory::graph::extraction::extraction_models::{
    EntityDeclaration, ENTITY_DUPLICATION, ENTITY_EXTRACTION, ENTITY_SUMMARY, MERGE_RELATIONS,
    RELATION_EXTRACTION, RELEVANT_FACTS, TIMEZONE_PREDICTIONS,
};
use crate::memory::graph::extraction::prompts::entity_extraction_base::{
    format_existing_entities, format_existing_relations, format_relation_definitions,
    get_formatting_kwargs,
};
use crate::memory::graph::extraction::prompts::manager::PromptManager;
use crate::memory::graph::graph_object::{Entity, Relation};
use crate::models::prompt::PromptTemplate;

/// Upstream's `(kwargs, template, response_format)` triple (`:48`).
#[derive(Clone)]
pub struct ExtractionPrompt {
    /// The keyword arguments the template is formatted with.
    pub kwargs: Map<String, Value>,
    /// The template `TemplateManager().get(template_name)` answered
    /// (divergence 1).
    pub template: Arc<PromptTemplate>,
    /// `output_model.response_format(language)` — the LLM's output schema.
    pub response_format: Value,
}

// ---- extract_entity_declaration (extraction_prompts.py:38) ----

/// `extract_entity_declaration` (`:38-68`) — the name-and-type extraction,
/// whose operation is the episode type (`conversation` / `document` / `json`).
pub fn extract_entity_declaration(
    manager: &PromptManager,
    table: &LanguageTable,
    src_type: EpisodeType,
    content: &str,
    history: &str,
    description: Option<&str>,
    entity_types: Option<&[&'static EntityDef]>,
    extras: Option<&Map<String, Value>>,
) -> ExtractionPrompt {
    let model = &ENTITY_EXTRACTION;
    let mut kwargs = get_formatting_kwargs(description, Some(model), history, content, table);
    extend(&mut kwargs, extras);

    // `:63-64` — the default type list (divergence 6).
    let types: &[&EntityDef] = entity_types.unwrap_or(&[&ENTITY_DEF]);
    // `:65-67` — `{i}. {name}{description}`, indexes from 0, no separator.
    kwargs.insert(
        "entity_types".to_string(),
        Value::from(
            types
                .iter()
                .enumerate()
                .map(|(i, entity_type)| format!("{i}. {}", entity_type.display(table)))
                .collect::<Vec<_>>()
                .join("\n"),
        ),
    );
    prompt(
        manager,
        &format!("entity_extraction_{}_{}", src_type.as_str(), table.code),
        model,
        table,
        kwargs,
    )
}

// ---- extract_entity_attributes (extraction_prompts.py:71) ----

/// `extract_entity_attributes` (`:71-97`) — the summary and attribute
/// extraction for one entity.
pub fn extract_entity_attributes(
    manager: &PromptManager,
    table: &LanguageTable,
    entity: &Entity,
    content: &str,
    history: &str,
    extras: Option<&Map<String, Value>>,
) -> ExtractionPrompt {
    let model = &ENTITY_SUMMARY;
    let mut kwargs = get_formatting_kwargs(None, Some(model), history, content, table);
    kwargs.insert("entity_name".to_string(), Value::from(entity.name.clone()));
    kwargs.insert(
        "entity_summary".to_string(),
        Value::from(entity.content.clone()),
    );
    if !entity.attributes.is_empty() {
        kwargs.insert(
            "entity_attribute".to_string(),
            Value::from(attribute_json(&entity.attributes)),
        );
    }
    extend(&mut kwargs, extras);

    // `:93-96` — a human's summary target counts for two (divergence 8).
    if entity.obj_type.to_lowercase() == "human" {
        if let Some(doubled) = kwargs.get("summary_target").and_then(python_int) {
            kwargs.insert("summary_target".to_string(), Value::from(doubled * 2));
        }
    }
    prompt(
        manager,
        &format!("entity_extraction_summary_create_{}", table.code),
        model,
        table,
        kwargs,
    )
}

// ---- extract_relation_declaration (extraction_prompts.py:100) ----

/// `extract_relation_declaration` (`:100-135`) — the relation extraction over
/// the declarations just extracted.
#[allow(clippy::too_many_arguments)]
pub fn extract_relation_declaration(
    manager: &PromptManager,
    table: &LanguageTable,
    relation_types: Option<&[RelationDef]>,
    entities: &[EntityDeclaration],
    reference_time: i64,
    tz_info: &Value,
    content: &str,
    history: &str,
    entity_types: Option<&[&'static EntityDef]>,
    description: Option<&str>,
) -> ExtractionPrompt {
    let model = &RELATION_EXTRACTION;
    let mut kwargs = get_formatting_kwargs(description, Some(model), history, content, table);

    // `:126-129` — a dict or list is dumped, anything else is `str()`-ed.
    kwargs.insert(
        "tz_info".to_string(),
        match tz_info {
            Value::Object(_) | Value::Array(_) => {
                Value::from(serde_json::to_string_pretty(tz_info).expect("a JSON value dumps"))
            }
            other => Value::from(str_value(other)),
        },
    );
    kwargs.insert(
        "entities".to_string(),
        Value::from(format_new_entities(entities, entity_types, 1, table)),
    );
    kwargs.insert(
        "relation_types".to_string(),
        Value::from(format_relation_definitions(
            relation_types.unwrap_or(&[]),
            table,
        )),
    );
    // `:133` — a naive local rendering (divergence 10).
    let reference = Local
        .timestamp_opt(reference_time, 0)
        .single()
        .expect("every i64 second is a representable instant");
    kwargs.insert(
        "reference_time".to_string(),
        Value::from(reference.format("%Y-%m-%dT%H:%M:%S").to_string()),
    );
    kwargs.insert(
        "id_range".to_string(),
        Value::from(format!("1-{}", entities.len())),
    );
    prompt(
        manager,
        &format!("entity_extraction_relation_{}", table.code),
        model,
        table,
        kwargs,
    )
}

// ---- extract_timezone (extraction_prompts.py:138) ----

/// `extract_timezone` (`:138-158`) — the possible-timezone prediction, run
/// ahead of the declarations.
pub fn extract_timezone(
    manager: &PromptManager,
    table: &LanguageTable,
    content: &str,
    history: &str,
    description: Option<&str>,
) -> ExtractionPrompt {
    let model = &TIMEZONE_PREDICTIONS;
    let kwargs = get_formatting_kwargs(description, Some(model), history, content, table);
    prompt(
        manager,
        &format!("entity_extraction_timezone_{}", table.code),
        model,
        table,
        kwargs,
    )
}

// ---- merge_existing_entities (extraction_prompts.py:161) ----

/// `merge_existing_entities` (`:161-180`) — the entity merge prompt: the
/// target and the entities about to fold into it.
pub fn merge_existing_entities(
    manager: &PromptManager,
    table: &LanguageTable,
    target: &Entity,
    sources: &[Entity],
    extras: Option<&Map<String, Value>>,
) -> ExtractionPrompt {
    let model = &ENTITY_SUMMARY;
    // `:172` — no content and no history, so the context is empty.
    let mut kwargs = get_formatting_kwargs(None, Some(model), "", "", table);
    kwargs.insert("entity_name".to_string(), Value::from(target.name.clone()));
    kwargs.insert(
        "entity_summary".to_string(),
        Value::from(target.content.clone()),
    );
    if !target.attributes.is_empty() {
        kwargs.insert(
            "entity_attribute".to_string(),
            Value::from(attribute_json(&target.attributes)),
        );
    }
    kwargs.insert(
        "entities_to_merge".to_string(),
        Value::from(format_existing_entities(
            &sources.iter().map(row).collect::<Vec<_>>(),
            1,
            table,
        )),
    );
    extend(&mut kwargs, extras);
    prompt(
        manager,
        &format!("entity_extraction_entity_merge_{}", table.code),
        model,
        table,
        kwargs,
    )
}

// ---- filter_relations_for_merge (extraction_prompts.py:183) ----

/// `filter_relations_for_merge` (`:183-203`) — which of an entity's relations
/// a merge has to look at.
pub fn filter_relations_for_merge(
    manager: &PromptManager,
    table: &LanguageTable,
    target: &Entity,
    relations: &[Relation],
    extras: Option<&Map<String, Value>>,
) -> ExtractionPrompt {
    let model = &RELEVANT_FACTS;
    // `:195` — no content and no history, so the context is empty.
    let mut kwargs = get_formatting_kwargs(None, Some(model), "", "", table);
    kwargs.insert("entity_name".to_string(), Value::from(target.name.clone()));
    kwargs.insert(
        "entity_summary".to_string(),
        Value::from(target.content.clone()),
    );
    if !target.attributes.is_empty() {
        kwargs.insert(
            "entity_attribute".to_string(),
            Value::from(attribute_json(&target.attributes)),
        );
    }
    // `:200` — the validity window is left out of a filter prompt.
    kwargs.insert(
        "existing_relations".to_string(),
        Value::from(format_existing_relations(
            &relations.iter().map(row).collect::<Vec<_>>(),
            1,
            false,
        )),
    );
    extend(&mut kwargs, extras);
    prompt(
        manager,
        &format!("entity_extraction_relation_filter_{}", table.code),
        model,
        table,
        kwargs,
    )
}

// ---- dedupe_entity_list (extraction_prompts.py:206) ----

/// `dedupe_entity_list` (`:206-234`) — the entity de-duplication prompt: the
/// stored entities, then the candidates numbered on from them.
#[allow(clippy::too_many_arguments)]
pub fn dedupe_entity_list(
    manager: &PromptManager,
    table: &LanguageTable,
    content: &str,
    candidate_entities: &[EntityDeclaration],
    existing_entities: &[Map<String, Value>],
    entity_types: Option<&[&'static EntityDef]>,
    history: &str,
    description: Option<&str>,
) -> ExtractionPrompt {
    let model = &ENTITY_DUPLICATION;
    let mut kwargs = get_formatting_kwargs(description, Some(model), history, content, table);
    kwargs.insert(
        "entities".to_string(),
        Value::from(format_existing_entities(existing_entities, 1, table)),
    );
    kwargs.insert(
        "candidate_entities".to_string(),
        Value::from(format_new_entities(
            candidate_entities,
            entity_types,
            existing_entities.len() + 1,
            table,
        )),
    );
    prompt(
        manager,
        &format!("entity_extraction_dedupe_entity_{}", table.code),
        model,
        table,
        kwargs,
    )
}

// ---- dedupe_relation_list (extraction_prompts.py:237) ----

/// `dedupe_relation_list` (`:237-265`) — the relation merge prompt: the two
/// endpoint entities, the stored relations and the new one.
#[allow(clippy::too_many_arguments)]
pub fn dedupe_relation_list(
    manager: &PromptManager,
    table: &LanguageTable,
    content: &str,
    relation: &Relation,
    existing_relations: &[Relation],
    existing_entities: &[Map<String, Value>],
    history: &str,
    description: Option<&str>,
) -> ExtractionPrompt {
    let model = &MERGE_RELATIONS;
    let mut kwargs = get_formatting_kwargs(description, Some(model), history, content, table);
    kwargs.insert(
        "entities".to_string(),
        Value::from(format_existing_entities(existing_entities, 1, table)),
    );
    kwargs.insert(
        "existing_relations".to_string(),
        Value::from(format_existing_relations(
            &existing_relations.iter().map(row).collect::<Vec<_>>(),
            1,
            true,
        )),
    );
    // `:264` — the new relation is listed on its own from index 0, and the
    // number it was given is taken back off.
    let new_relation = format_existing_relations(&[row(relation)], 0, true);
    kwargs.insert(
        "new_relation".to_string(),
        Value::from(new_relation.strip_prefix("0. ").unwrap_or(&new_relation)),
    );
    prompt(
        manager,
        &format!("entity_extraction_dedupe_relation_{}", table.code),
        model,
        table,
        kwargs,
    )
}

// ---- format_new_entities (extraction_prompts.py:268) ----

/// `format_new_entities` (`:268-290`) — the candidate entities as a list,
/// either with the type list they index into prepended or plain.
pub fn format_new_entities(
    entities: &[EntityDeclaration],
    entity_types: Option<&[&'static EntityDef]>,
    start_idx: usize,
    table: &LanguageTable,
) -> String {
    let mut entity_list: Vec<String> = Vec::new();
    if let Some(types) = entity_types.filter(|types| !types.is_empty()) {
        // `:276-277` — the separator is the language's punctuation pair, and
        // the type list is ordered by index regardless of the entities' order.
        let sep = table.description(":");
        let type_ids: BTreeSet<i64> = entities
            .iter()
            .map(|entity| entity.entity_type_id)
            .collect();
        entity_list.extend(type_ids.into_iter().map(|type_id| {
            let entity_type = type_at(types, type_id);
            format!(
                "{}{sep}{}",
                entity_type.name,
                entity_type.description(table)
            )
        }));
        entity_list.push("---".to_string());
        entity_list.extend(entities.iter().enumerate().map(|(index, entity)| {
            format!(
                "{}. {} ({})",
                index + start_idx,
                entity.name,
                type_at(types, entity.entity_type_id).name
            )
        }));
    } else {
        // `:289` — the names alone.
        entity_list.extend(
            entities
                .iter()
                .enumerate()
                .map(|(index, entity)| format!("{}. {}", index + start_idx, entity.name)),
        );
    }
    entity_list.join("\n")
}

// ---- helpers ----

/// `TemplateManager().get(template_name)` plus the `output_model
/// .response_format(language)` that always travels with it (`:68`).
fn prompt(
    manager: &PromptManager,
    template_name: &str,
    model: &'static ModelSpec,
    table: &LanguageTable,
    kwargs: Map<String, Value>,
) -> ExtractionPrompt {
    ExtractionPrompt {
        kwargs,
        template: template_required(manager, template_name),
        response_format: model.response_format(table),
    }
}

/// The registered template (divergence 1).
///
/// # Panics
///
/// When the shipped tables carry no template under `name` — the name is built
/// from the operation constants of this module and `table.code`, both
/// compile-time.
fn template_required(manager: &PromptManager, name: &str) -> Arc<PromptTemplate> {
    manager
        .get(name)
        .unwrap_or_else(|| panic!("the shipped prompt tables carry no `{name}`"))
}

/// `entity_types[type_id]` (`:279,284`, divergence 9).
///
/// # Panics
///
/// When `type_id` is negative or past the end of the type list.
fn type_at(types: &[&'static EntityDef], type_id: i64) -> &'static EntityDef {
    let index = usize::try_from(type_id)
        .ok()
        .filter(|index| *index < types.len())
        .unwrap_or_else(|| {
            panic!(
                "entity_type_id {type_id} is out of range for {} entity types",
                types.len()
            )
        });
    types[index]
}

/// `kwargs.update(extras)` (`:61-62,91-92,178-179,201-202`).
fn extend(kwargs: &mut Map<String, Value>, extras: Option<&Map<String, Value>>) {
    if let Some(extras) = extras {
        kwargs.extend(
            extras
                .iter()
                .map(|(key, value)| (key.clone(), value.clone())),
        );
    }
}

/// `json.dumps(attributes, ensure_ascii=False, indent=2)` (`:90,176,199`,
/// divergence 4).
fn attribute_json(attributes: &Map<String, Value>) -> String {
    serde_json::to_string_pretty(attributes).expect("a JSON map dumps")
}

/// `model_dump()` of a stored row (divergence 5).
fn row<T: Serialize>(row: &T) -> Map<String, Value> {
    serde_json::to_value(row)
        .expect("a graph object row serializes")
        .as_object()
        .expect("a graph object row serializes to an object")
        .clone()
}

/// `int(summary_target)` for the values Python's `int()` accepts here
/// (divergence 8).
fn python_int(value: &Value) -> Option<i64> {
    match value {
        Value::Bool(flag) => Some(i64::from(*flag)),
        Value::Number(number) => number
            .as_i64()
            .or_else(|| number.as_f64().map(|float| float as i64)),
        Value::String(text) if !text.is_empty() && text.chars().all(|c| c.is_ascii_digit()) => {
            text.parse::<i64>().ok()
        }
        _ => None,
    }
}

/// `str(tz_info)` for the non-container case (`:129`) — Python's spelling,
/// where a `None` reads `None` and a bool `True`.
fn str_value(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Null => "None".to_string(),
        Value::Bool(true) => "True".to_string(),
        Value::Bool(false) => "False".to_string(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::graph::extraction::entity_type_definition::HUMAN_ENTITY;
    use crate::memory::graph::extraction::prompts::entity_extraction_cn::CN;
    use serde_json::json;

    fn manager() -> PromptManager {
        PromptManager::new()
    }

    fn entity(name: &str, content: &str) -> Entity {
        Entity {
            name: name.to_string(),
            content: content.to_string(),
            ..serde_json::from_value(json!({"uuid": "u", "created_at": 0})).expect("a row")
        }
    }

    fn relation(content: &str) -> Relation {
        Relation {
            content: content.to_string(),
            ..serde_json::from_value(json!({"uuid": "r", "created_at": 0})).expect("a row")
        }
    }

    fn declaration(name: &str, entity_type_id: i64) -> EntityDeclaration {
        EntityDeclaration {
            name: name.to_string(),
            entity_type_id,
        }
    }

    fn extras(value: Value) -> Map<String, Value> {
        value.as_object().expect("object").clone()
    }

    #[test]
    fn the_declaration_prompt_names_its_template_after_the_episode_type() {
        // extraction_prompts.py:50-51 — `entity_extraction_<src_type>_cn`.
        for (src_type, operation) in [
            (EpisodeType::Conversation, "conversation"),
            (EpisodeType::Document, "document"),
            (EpisodeType::Json, "json"),
        ] {
            let assembled =
                extract_entity_declaration(&manager(), &CN, src_type, "now", "", None, None, None);
            assert_eq!(
                assembled.template.name,
                format!("entity_extraction_{operation}_cn")
            );
        }
    }

    #[test]
    fn the_declaration_prompt_lists_the_default_entity_type() {
        // extraction_prompts.py:63-67 — `[EntityDef()]`, numbered from 0.
        let assembled = extract_entity_declaration(
            &manager(),
            &CN,
            EpisodeType::Conversation,
            "now",
            "",
            None,
            None,
            None,
        );
        assert_eq!(
            assembled.kwargs["entity_types"],
            json!("0. Entity：默认实体类型。若该实体不属于其他提供的类型，请选此类。")
        );
        assert_eq!(assembled.template.name, "entity_extraction_conversation_cn");
    }

    #[test]
    fn the_declaration_prompt_merges_the_extras_last() {
        // extraction_prompts.py:61-62 — `kwargs.update(extras)`.
        let extras = extras(json!({"summary_target": 3, "language": "en"}));
        let assembled = extract_entity_declaration(
            &manager(),
            &CN,
            EpisodeType::Conversation,
            "now",
            "",
            None,
            None,
            Some(&extras),
        );
        assert_eq!(assembled.kwargs["summary_target"], json!(3));
        assert_eq!(assembled.kwargs["language"], json!("en"));
    }

    #[test]
    fn the_summary_prompt_carries_the_entity_and_its_attributes() {
        // extraction_prompts.py:87-90.
        let mut target = entity("Alice", "a person");
        target.attributes = extras(json!({"age": 30}));
        let assembled = extract_entity_attributes(&manager(), &CN, &target, "now", "", None);
        assert_eq!(assembled.kwargs["entity_name"], json!("Alice"));
        assert_eq!(assembled.kwargs["entity_summary"], json!("a person"));
        assert_eq!(
            assembled.kwargs["entity_attribute"],
            json!("{\n  \"age\": 30\n}")
        );
        assert_eq!(
            assembled.template.name,
            "entity_extraction_summary_create_cn"
        );
        assert_eq!(assembled.response_format["type"], json!("json_schema"));
    }

    #[test]
    fn an_entity_without_attributes_has_no_attribute_keyword() {
        // extraction_prompts.py:89 — `if entity.attributes:`.
        let assembled =
            extract_entity_attributes(&manager(), &CN, &entity("Alice", ""), "now", "", None);
        assert!(!assembled.kwargs.contains_key("entity_attribute"));
    }

    #[test]
    fn a_human_summary_target_counts_for_two() {
        // extraction_prompts.py:93-96 — the human-only doubling.
        let mut human = entity("Alice", "");
        human.obj_type = "Human".to_string();
        let target = extras(json!({"summary_target": 3}));
        let assembled =
            extract_entity_attributes(&manager(), &CN, &human, "now", "", Some(&target));
        assert_eq!(assembled.kwargs["summary_target"], json!(6));

        // A digit string is doubled too, and any other target is left alone.
        let target = extras(json!({"summary_target": "4"}));
        let assembled =
            extract_entity_attributes(&manager(), &CN, &human, "now", "", Some(&target));
        assert_eq!(assembled.kwargs["summary_target"], json!(8));

        let target = extras(json!({"summary_target": "many"}));
        let assembled =
            extract_entity_attributes(&manager(), &CN, &human, "now", "", Some(&target));
        assert_eq!(assembled.kwargs["summary_target"], json!("many"));

        // Only a human's is (the object type is case-folded).
        let mut assistant = entity("Bob", "");
        assistant.obj_type = "AI".to_string();
        let target = extras(json!({"summary_target": 3}));
        let assembled =
            extract_entity_attributes(&manager(), &CN, &assistant, "now", "", Some(&target));
        assert_eq!(assembled.kwargs["summary_target"], json!(3));
    }

    #[test]
    fn the_relation_prompt_carries_the_timezone_facts_and_the_range() {
        // extraction_prompts.py:126-134.
        let declarations = [declaration("Alice", 0), declaration("Bob", 1)];
        let tz_info = json!([{"name": "UTC+08", "offset_from_utc": "+08:00"}]);
        let assembled = extract_relation_declaration(
            &manager(),
            &CN,
            None,
            &declarations,
            0,
            &tz_info,
            "now",
            "",
            None,
            None,
        );
        assert_eq!(assembled.kwargs["id_range"], json!("1-2"));
        // A list is dumped with two-space indentation.
        assert_eq!(
            assembled.kwargs["tz_info"],
            json!("[\n  {\n    \"name\": \"UTC+08\",\n    \"offset_from_utc\": \"+08:00\"\n  }\n]")
        );
        // `relation_types=None` is the language's no-relation line.
        assert_eq!(assembled.kwargs["relation_types"], json!("无"));
        // Epoch 0 rendered in the host's zone, which is whatever it is
        // (divergence 10) — so the expectation is read off the same zone.
        let expected = Local
            .timestamp_opt(0, 0)
            .single()
            .expect("a representable instant")
            .format("%Y-%m-%dT%H:%M:%S")
            .to_string();
        assert_eq!(assembled.kwargs["reference_time"], json!(expected));
        assert_eq!(assembled.kwargs["entities"], json!("1. Alice\n2. Bob"));
        assert_eq!(assembled.template.name, "entity_extraction_relation_cn");
    }

    #[test]
    fn a_scalar_timezone_info_is_read_as_a_string() {
        // extraction_prompts.py:129 — `str(tz_info)`.
        let assembled = extract_relation_declaration(
            &manager(),
            &CN,
            None,
            &[],
            0,
            &json!("UTC+08:00"),
            "now",
            "",
            None,
            None,
        );
        assert_eq!(assembled.kwargs["tz_info"], json!("UTC+08:00"));
        assert_eq!(assembled.kwargs["id_range"], json!("1-0"));
    }

    #[test]
    fn the_timezone_prompt_is_the_plain_one() {
        // extraction_prompts.py:150-157.
        let assembled = extract_timezone(&manager(), &CN, "now", "past", Some("a chat"));
        assert_eq!(assembled.template.name, "entity_extraction_timezone_cn");
        assert_eq!(
            assembled.kwargs["source_description"],
            json!("\n<数据源描述>\na chat\n</数据源描述>\n")
        );
        assert_eq!(
            assembled.kwargs["context"],
            json!("<历史信息>\npast\n</历史信息>\n<当前信息>\nnow\n</当前信息>\n")
        );
    }

    #[test]
    fn the_merge_prompt_lists_the_source_entities() {
        // extraction_prompts.py:172-177 — the target and its sources.
        let target = entity("Alice", "a person");
        let sources = [entity("Alicia", "a person, too")];
        let assembled = merge_existing_entities(&manager(), &CN, &target, &sources, None);
        assert_eq!(assembled.template.name, "entity_extraction_entity_merge_cn");
        // No content and no history, so the context stays empty.
        assert_eq!(assembled.kwargs["context"], json!(""));
        assert_eq!(
            assembled.kwargs["entities_to_merge"],
            json!("1. Alicia：\na person, too")
        );
    }

    #[test]
    fn the_filter_prompt_leaves_the_validity_window_out() {
        // extraction_prompts.py:200 — `include_time=False`.
        let target = entity("Alice", "a person");
        let mut stored = relation("works with Bob");
        stored.valid_since = 1_757_491_013;
        let assembled = filter_relations_for_merge(&manager(), &CN, &target, &[stored], None);
        assert_eq!(
            assembled.template.name,
            "entity_extraction_relation_filter_cn"
        );
        assert_eq!(
            assembled.kwargs["existing_relations"],
            json!("1. works with Bob")
        );
        assert_eq!(assembled.kwargs["entity_name"], json!("Alice"));
    }

    #[test]
    fn the_dedupe_prompt_numbers_the_candidates_on_from_the_stored_entities() {
        // extraction_prompts.py:230-233 — the candidates follow the stored
        // entities' numbering.
        let existing = vec![extras(json!({"name": "Alice", "content": "a person"}))];
        let candidates = [declaration("Alicia", 0)];
        let assembled = dedupe_entity_list(
            &manager(),
            &CN,
            "now",
            &candidates,
            &existing,
            Some(&[&ENTITY_DEF]),
            "",
            None,
        );
        assert_eq!(assembled.kwargs["entities"], json!("1. Alice：\na person"));
        // The type list carries no index, and the language's separator is
        // prefixed to a description that already begins with one
        // (`extraction_prompts.py:277-279`).
        assert_eq!(
            assembled.kwargs["candidate_entities"],
            json!(
                "Entity：：默认实体类型。若该实体不属于其他提供的类型，请选此类。\n\
                 ---\n\
                 2. Alicia (Entity)"
            )
        );
        assert_eq!(
            assembled.template.name,
            "entity_extraction_dedupe_entity_cn"
        );
    }

    #[test]
    fn the_relation_dedupe_prompt_numbers_the_new_relation_from_zero() {
        // extraction_prompts.py:262-264 — `removeprefix("0. ")`.
        let endpoints = vec![extras(json!({"name": "Alice", "content": "a person"}))];
        let assembled = dedupe_relation_list(
            &manager(),
            &CN,
            "now",
            &relation("works with Bob"),
            &[relation("knows Bob")],
            &endpoints,
            "",
            None,
        );
        assert_eq!(
            assembled.template.name,
            "entity_extraction_dedupe_relation_cn"
        );
        assert_eq!(
            assembled.kwargs["existing_relations"],
            json!("1. knows Bob")
        );
        assert_eq!(assembled.kwargs["new_relation"], json!("works with Bob"));
        assert_eq!(assembled.kwargs["entities"], json!("1. Alice：\na person"));
    }

    #[test]
    fn the_new_entity_list_orders_its_types_by_index() {
        // extraction_prompts.py:276-285 — a set, sorted.
        let types = [&ENTITY_DEF, &HUMAN_ENTITY];
        let entities = [declaration("Alice", 1), declaration("Bob", 0)];
        let formatted = format_new_entities(&entities, Some(&types), 1, &CN);
        assert_eq!(
            formatted,
            "Entity：：默认实体类型。若该实体不属于其他提供的类型，请选此类。\n\
             Human：：默认实体类型。若该实体不属于其他提供的类型，请选此类。\n\
             ---\n\
             1. Alice (Human)\n\
             2. Bob (Entity)"
        );
    }

    #[test]
    fn the_new_entity_list_without_types_is_the_names_alone() {
        // extraction_prompts.py:287-289.
        let entities = [declaration("Alice", 0)];
        assert_eq!(format_new_entities(&entities, None, 1, &CN), "1. Alice");
        assert_eq!(
            format_new_entities(&entities, Some(&[]), 3, &CN),
            "3. Alice"
        );
    }

    #[test]
    fn every_assembled_template_name_is_registered() {
        // Divergence 1 — the ten names, both languages.
        let manager = manager();
        for language in ["cn", "en"] {
            let code = language;
            for name in [
                format!("entity_extraction_conversation_{code}"),
                format!("entity_extraction_document_{code}"),
                format!("entity_extraction_json_{code}"),
                format!("entity_extraction_summary_create_{code}"),
                format!("entity_extraction_relation_{code}"),
                format!("entity_extraction_timezone_{code}"),
                format!("entity_extraction_entity_merge_{code}"),
                format!("entity_extraction_relation_filter_{code}"),
                format!("entity_extraction_dedupe_entity_{code}"),
                format!("entity_extraction_dedupe_relation_{code}"),
            ] {
                assert!(manager.contains(&name), "{name}");
            }
        }
    }
}
