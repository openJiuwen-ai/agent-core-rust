//! The extraction response models — the port of
//! `openjiuwen/core/memory/graph/extraction/extraction_models.py`.
//!
//! Twelve `MultilingualBaseModel` subclasses, each the shape one extraction
//! call must answer with: the declarations ([`ENTITY_EXTRACTION`]), the
//! summary ([`ENTITY_SUMMARY`]), the de-duplication verdicts, the relation
//! facts and the relation merge. Each is a [`ModelSpec`] — the annotation
//! the class declares, its docstring and its `Field(description="{{[key]}}")`
//! placeholders — so the schema and the prompt are derived the same way they
//! are upstream (see [`super::base`]).
//!
//! # Divergences (documented)
//!
//! 1. **The classes are constants, and `EntityDeclaration` is also a value.**
//!    `MultilingualBaseModel`'s reflection is replaced by the explicit field
//!    tables of [`super::base`]; the schemas are the payload and the parser
//!    reads the answer back as plain JSON (`super::parse_response`), so no
//!    other model needs a Rust type. `EntityDeclaration` does: `graph_memory`
//!    builds one per extracted entity (`base.py:721`) and reads its two fields
//!    back through
//!    [`format_new_entities`](super::extraction_prompts::format_new_entities)
//!    (`extraction_prompts.py:284,289`), which is the [`EntityDeclaration`]
//!    struct below.
//! 2. **`Datetime` is kept even though nothing calls it.** Upstream marks the
//!    class `(Unused)` in its own comment and docstring (`:14-15`), and the
//!    port keeps it for the same reason the docstring's six placeholders are
//!    in both language tables: dropping it would quietly drop six registered
//!    descriptions with it.

use serde::{Deserialize, Serialize};

use super::base::{ArrayItem, JsonType, ModelField, ModelSpec};

/// `Datetime` (`extraction_models.py:15`) — declared and unused (divergence 2).
pub static DATETIME: ModelSpec = ModelSpec {
    name: "Datetime",
    doc: "Representing Datetime (Unused)",
    fields: &[
        ModelField {
            name: "year",
            json_type: JsonType::Int,
            description: "{{[year]}}",
        },
        ModelField {
            name: "month",
            json_type: JsonType::Int,
            description: "{{[month]}}",
        },
        ModelField {
            name: "day",
            json_type: JsonType::Int,
            description: "{{[day]}}",
        },
        ModelField {
            name: "hour",
            json_type: JsonType::Int,
            description: "{{[hour]}}",
        },
        ModelField {
            name: "minute",
            json_type: JsonType::Int,
            description: "{{[minute]}}",
        },
        ModelField {
            name: "second",
            json_type: JsonType::Int,
            description: "{{[second]}}",
        },
    ],
};

/// `EntityDeclaration` (`:27`) — one extracted entity, by name and type index.
pub static ENTITY_DECLARATION: ModelSpec = ModelSpec {
    name: "EntityDeclaration",
    doc: "Entity Declaration",
    fields: &[
        ModelField {
            name: "name",
            json_type: JsonType::Str,
            description: "{{[ent_def_name]}}",
        },
        ModelField {
            name: "entity_type_id",
            json_type: JsonType::Int,
            description: "{{[ent_def_type]}}",
        },
    ],
};

/// Python `EntityDeclaration` (`:27`) as a value (divergence 1) — what
/// `graph_memory` builds per extracted entity and hands to
/// [`format_new_entities`](super::extraction_prompts::format_new_entities).
///
/// The two field names are the JSON keys [`ENTITY_DECLARATION`] puts on the
/// wire, so a parsed answer deserializes straight into it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntityDeclaration {
    /// `name` (`:30`).
    pub name: String,
    /// `entity_type_id` (`:31`) — an index into the entity-type list the
    /// prompt was shown.
    pub entity_type_id: i64,
}

/// `Duplication` (`:34`) — one existing entity and the candidates that repeat
/// it.
pub static DUPLICATION: ModelSpec = ModelSpec {
    name: "Duplication",
    doc: "Entity De-duplication",
    fields: &[
        ModelField {
            name: "name",
            json_type: JsonType::Str,
            description: "{{[ent_dupe_name]}}",
        },
        ModelField {
            name: "id",
            json_type: JsonType::Int,
            description: "{{[ent_dupe_id]}}",
        },
        ModelField {
            name: "duplicate_ids",
            json_type: JsonType::Array(ArrayItem::Int),
            description: "{{[ent_dupe_id_list]}}",
        },
    ],
};

/// `Fact` (`:42`) — one extracted relation between two declared entities.
pub static FACT: ModelSpec = ModelSpec {
    name: "Fact",
    doc: "Factual Relation",
    fields: &[
        ModelField {
            name: "name",
            json_type: JsonType::Str,
            description: "{{[rel_name]}}",
        },
        ModelField {
            name: "fact",
            json_type: JsonType::Str,
            description: "{{[rel_fact]}}",
        },
        ModelField {
            name: "valid_since",
            json_type: JsonType::Str,
            description: "{{[rel_valid_since]}}",
        },
        ModelField {
            name: "valid_until",
            json_type: JsonType::Str,
            description: "{{[rel_valid_until]}}",
        },
        ModelField {
            name: "source_id",
            json_type: JsonType::Int,
            description: "{{[rel_source_id]}}",
        },
        ModelField {
            name: "target_id",
            json_type: JsonType::Int,
            description: "{{[rel_target_id]}}",
        },
    ],
};

/// `PossibleTimezone` (`:53`) — one timezone the conversation may be in.
pub static POSSIBLE_TIMEZONE: ModelSpec = ModelSpec {
    name: "PossibleTimezone",
    doc: "Possible Timezone Guess",
    fields: &[
        ModelField {
            name: "name",
            json_type: JsonType::Str,
            description: "{{[tz_name]}}",
        },
        ModelField {
            name: "offset_from_utc",
            json_type: JsonType::Str,
            description: "{{[tz_offset]}}",
        },
        ModelField {
            name: "reasoning",
            json_type: JsonType::Str,
            description: "{{[tz_reason]}}",
        },
    ],
};

/// `EntityExtraction` (`:62`) — the declaration extraction's output.
pub static ENTITY_EXTRACTION: ModelSpec = ModelSpec {
    name: "EntityExtraction",
    doc: "Output for entity declaration extraction",
    fields: &[ModelField {
        name: "extracted_entities",
        json_type: JsonType::Array(ArrayItem::Object(&ENTITY_DECLARATION)),
        description: "{{[ent_ext_list]}}",
    }],
};

/// `EntitySummary` (`:68`) — the summary and attribute extraction's output,
/// and the entity merge's.
pub static ENTITY_SUMMARY: ModelSpec = ModelSpec {
    name: "EntitySummary",
    doc: "Output for entity summary & attribute extraction",
    fields: &[
        ModelField {
            name: "summary",
            json_type: JsonType::Str,
            description: "{{[ent_summary]}}",
        },
        ModelField {
            name: "attributes",
            json_type: JsonType::Dict,
            description: "{{[ent_attributes]}}",
        },
    ],
};

/// `EntityDuplication` (`:75`) — the entity de-duplication's output.
pub static ENTITY_DUPLICATION: ModelSpec = ModelSpec {
    name: "EntityDuplication",
    doc: "Output for entity de-duplication",
    fields: &[ModelField {
        name: "duplicated_entities",
        json_type: JsonType::Array(ArrayItem::Object(&DUPLICATION)),
        description: "{{[ent_dupe_list]}}",
    }],
};

/// `RelationExtraction` (`:81`) — the relation extraction's output.
pub static RELATION_EXTRACTION: ModelSpec = ModelSpec {
    name: "RelationExtraction",
    doc: "Output for relation extraction",
    fields: &[ModelField {
        name: "extracted_relations",
        json_type: JsonType::Array(ArrayItem::Object(&FACT)),
        description: "{{[rel_ext_list]}}",
    }],
};

/// `RelevantFacts` (`:87`) — the relation filtering's output.
pub static RELEVANT_FACTS: ModelSpec = ModelSpec {
    name: "RelevantFacts",
    doc: "Output for fact/relation filtering",
    fields: &[
        ModelField {
            name: "brief_reasoning",
            json_type: JsonType::Str,
            description: "{{[rel_filter_reasoning]}}",
        },
        ModelField {
            name: "relevant_relations",
            json_type: JsonType::Array(ArrayItem::Int),
            description: "{{[rel_filter_list]}}",
        },
    ],
};

/// `TimezonePredictions` (`:94`) — the timezone extraction's output.
pub static TIMEZONE_PREDICTIONS: ModelSpec = ModelSpec {
    name: "TimezonePredictions",
    doc: "Output for timezone prediction",
    fields: &[ModelField {
        name: "extracted_relations",
        json_type: JsonType::Array(ArrayItem::Object(&POSSIBLE_TIMEZONE)),
        description: "{{[tz_list]}}",
    }],
};

/// `MergeRelations` (`:100`) — the relation de-duplication's output.
pub static MERGE_RELATIONS: ModelSpec = ModelSpec {
    name: "MergeRelations",
    doc: "Output for relation merging",
    fields: &[
        ModelField {
            name: "need_merging",
            json_type: JsonType::Bool,
            description: "{{[rel_dupe_need_merge]}}",
        },
        ModelField {
            name: "short_reasoning",
            json_type: JsonType::Str,
            description: "{{[rel_dupe_reasoning]}}",
        },
        ModelField {
            name: "combined_content",
            json_type: JsonType::Str,
            description: "{{[rel_dupe_content]}}",
        },
        ModelField {
            name: "duplicate_ids",
            json_type: JsonType::Array(ArrayItem::Int),
            description: "{{[rel_dupe_id_list]}}",
        },
        ModelField {
            name: "valid_since",
            json_type: JsonType::Str,
            description: "{{[rel_valid_since]}}",
        },
        ModelField {
            name: "valid_until",
            json_type: JsonType::Str,
            description: "{{[rel_valid_until]}}",
        },
    ],
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::graph::extraction::prompts::entity_extraction_cn::CN;
    use serde_json::json;

    #[test]
    fn the_twelve_models_are_named_as_their_classes_are() {
        // The `cls.__name__` pydantic uses for the schema title.
        let names: Vec<&str> = [
            &DATETIME,
            &ENTITY_DECLARATION,
            &DUPLICATION,
            &FACT,
            &POSSIBLE_TIMEZONE,
            &ENTITY_EXTRACTION,
            &ENTITY_SUMMARY,
            &ENTITY_DUPLICATION,
            &RELATION_EXTRACTION,
            &RELEVANT_FACTS,
            &TIMEZONE_PREDICTIONS,
            &MERGE_RELATIONS,
        ]
        .map(|spec| spec.name)
        .to_vec();
        assert_eq!(
            names,
            [
                "Datetime",
                "EntityDeclaration",
                "Duplication",
                "Fact",
                "PossibleTimezone",
                "EntityExtraction",
                "EntitySummary",
                "EntityDuplication",
                "RelationExtraction",
                "RelevantFacts",
                "TimezonePredictions",
                "MergeRelations",
            ]
        );
    }

    #[test]
    fn every_placeholder_is_in_the_chinese_table() {
        // cn.py:47-90 registers every `{{[key]}}` these models name.
        for spec in [
            &DATETIME,
            &ENTITY_DECLARATION,
            &DUPLICATION,
            &FACT,
            &POSSIBLE_TIMEZONE,
            &ENTITY_EXTRACTION,
            &ENTITY_SUMMARY,
            &ENTITY_DUPLICATION,
            &RELATION_EXTRACTION,
            &RELEVANT_FACTS,
            &TIMEZONE_PREDICTIONS,
            &MERGE_RELATIONS,
        ] {
            for field in spec.fields {
                assert!(
                    CN.try_description(field.description).is_some(),
                    "{}'s {} is not registered",
                    spec.name,
                    field.name
                );
            }
        }
    }

    #[test]
    fn the_declaration_extraction_schema_holds_its_nested_model() {
        // extraction_models.py:65 — `list[EntityDeclaration]`.
        let schema = ENTITY_EXTRACTION.json_schema(&CN, false);
        assert_eq!(
            schema["properties"]["extracted_entities"]["items"],
            json!({"$ref": "#/$defs/EntityDeclaration"})
        );
        assert_eq!(
            schema["$defs"]["EntityDeclaration"]["properties"]["name"]["description"],
            json!("新提取实体的名字")
        );
        assert_eq!(
            schema["description"],
            json!("Output for entity declaration extraction")
        );
    }

    #[test]
    fn the_readable_schema_of_the_declaration_extraction() {
        // extraction_models.py:62-65, read through base.py:47-69.
        let (output_format, references) = ENTITY_EXTRACTION.readable_schema(&CN);
        assert_eq!(
            output_format,
            "extracted_entities: list[EntityDeclaration]  # 新提取的实体列表"
        );
        assert_eq!(
            references["EntityDeclaration"]["name"],
            json!({"type": "string", "description": "新提取实体的名字"})
        );
        assert_eq!(
            references["EntityDeclaration"]["entity_type_id"],
            json!({"type": "integer", "description": "新提取实体的类型id，需要在提供的实体类型中"})
        );
    }

    #[test]
    fn the_merge_relations_schema_keeps_its_field_order() {
        // extraction_models.py:100-108 — six fields, a bool first.
        let schema = MERGE_RELATIONS.json_schema(&CN, true);
        assert_eq!(
            schema["required"],
            json!([
                "need_merging",
                "short_reasoning",
                "combined_content",
                "duplicate_ids",
                "valid_since",
                "valid_until",
            ])
        );
        assert_eq!(
            schema["properties"]["need_merging"]["type"],
            json!("boolean")
        );
        assert_eq!(
            schema["properties"]["duplicate_ids"]["items"],
            json!({"type": "integer"})
        );
        // The two time fields carry their own placeholders, so their
        // descriptions differ (they are one `start` / `stop` pair).
        assert_eq!(
            schema["properties"]["valid_since"]["description"],
            json!("事实/关系的生效日期，请使用ISO格式YYYY-MM-DDTHH:MM:SS[+HH:MM]")
        );
        assert_eq!(
            schema["properties"]["valid_until"]["description"],
            json!("事实/关系的中止日期，请使用ISO格式YYYY-MM-DDTHH:MM:SS[+HH:MM]")
        );
        assert!(schema.get("$defs").is_none());
    }

    #[test]
    fn the_summary_model_has_an_open_object_field() {
        // extraction_models.py:72 — a bare `dict`, which stays open.
        let schema = ENTITY_SUMMARY.json_schema(&CN, true);
        assert_eq!(
            schema["properties"]["attributes"],
            json!({
                "additionalProperties": true,
                "title": "Attributes",
                "type": "object",
                "description": "实体的属性值",
            })
        );
    }

    #[test]
    fn a_parsed_declaration_deserializes_into_the_value_type() {
        // graph_memory/base.py:721 — `EntityDeclaration(**ent)`.
        let declaration: EntityDeclaration =
            serde_json::from_value(json!({"name": "Alice", "entity_type_id": 1}))
                .expect("the schema's own shape");
        assert_eq!(declaration.name, "Alice");
        assert_eq!(declaration.entity_type_id, 1);
        assert_eq!(
            serde_json::to_value(&declaration).expect("serializes"),
            json!({"name": "Alice", "entity_type_id": 1})
        );
    }
}
