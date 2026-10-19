//! The English language table — the port of
//! `openjiuwen/core/memory/graph/extraction/prompts/entity_extraction/en.py`.
//!
//! Upstream registers this language at import time through ten
//! `REGISTRY[LANGUAGE_CODE] = "…"` assignments in two modules (`en.py:35-46`
//! and `entity_type_definition.py:43-46`); here they are the fields of one
//! [`LanguageStrings`] and the entries of one description table, collected
//! into [`EN`].
//!
//! # Divergences (documented)
//!
//! 1. **The registry assignments are one table.** `SOURCE_DESCRIPTION[code]`,
//!    `RELATION_FORMAT[code]`, the forty `MULTILINGUAL_DESCRIPTION[code]`
//!    entries and the two default-type descriptions all become members of
//!    [`EN`]; see [`super::super`] on the import-time registries.
//! 2. **Four strings are joined.** `en.py` splits four registry values across
//!    two implicit-concatenation lines — the two `valid_since` / `valid_until`
//!    pairs (`:56-57,60-61,66-67,70-71`) and `rel_filter_reasoning`
//!    (`:75-76`); Python reads them as one string and so does the port.
//! 3. **`HUMAN_ENTITY_DESCRIPTION` / `AI_ENTITY_DESCRIPTION` are not
//!    registered** (`en.py:44-45`). `HumanEntity` and `AIEntity` re-declare
//!    `ENTITY_DEFINITION_DESCRIPTION` rather than reading these two
//!    (`entity_type_definition.py:74,89`), so nothing upstream reads them —
//!    see [`super::super::entity_type_definition`], divergence 3.
//! 4. **The forty-first entry is the punctuation pair.** `":": ":"` is what
//!    `MULTILINGUAL_DESCRIPTION` (`en.py:94`) registers last; a description no
//!    model keys, kept so the table is the registry verbatim.
//! 5. **`LANGUAGE_CODE` is [`EN`]'s `code`.** `en.py:29` is the key every
//!    assignment above it is subscripted by, and the suffix the template names
//!    carry (`entity_extraction_<operation>_en`).
//!
//! The module's `register_language()` (`en.py:32-95`) is what
//! `entity_extraction/__init__.py:17` calls at import; [`EN`] is that
//! registration performed once, at compile time.

use crate::memory::graph::extraction::base::{LanguageStrings, LanguageTable};

/// The English format strings (`en.py:35-46`).
pub static EN_STRINGS: LanguageStrings = LanguageStrings {
    // `SOURCE_DESCRIPTION[LANGUAGE_CODE]` (`en.py:35`).
    source_description: "\n<source_description>\n{source_description}\n</source_description>\n",
    // `REF_JSON_OBJECT_DEF[LANGUAGE_CODE]` (`:36`).
    ref_json_object_def: "Definition for relevant JSON objects",
    // `OUTPUT_FORMAT[LANGUAGE_CODE]` (`:37`).
    output_format: "Output Definition (Final Output NEEDS to be JSON)",
    // `DISPLAY_ENTITY[LANGUAGE_CODE]` (`:38`).
    display_entity: "{i}. {name}:\n{content}",
    // `MARK_CURRENT_MSG[LANGUAGE_CODE]` (`:39`).
    mark_current_msg: "<current_messages>\n{content}\n</current_messages>\n",
    // `MARK_HISTORY_MSG[LANGUAGE_CODE]` (`:40`).
    mark_history_msg: "<history_messages>\n{history}\n</history_messages>\n",
    // `RELATION_FORMAT[LANGUAGE_CODE]` (`:41`).
    relation_format: "{name} (<{lhs}>-[{name}]-<{rhs}>): {description}",
    // `NO_RELATION_GIVEN[LANGUAGE_CODE]` (`:42`).
    no_relation_given: "None",
    // `ENTITY_DEFINITION_DESCRIPTION[LANGUAGE_CODE]` (`:43`).
    entity_definition_description:
        ": Default entity type, pick this if no other option is suitable.",
    // `RELATION_DEFINITION_DESCRIPTION[LANGUAGE_CODE]` (`:46`).
    relation_definition_description: ": Default relation type.",
};

/// `MULTILINGUAL_DESCRIPTION[LANGUAGE_CODE]` (`en.py:47-95`) — the model
/// fields' descriptions, keyed by the placeholders the models carry.
pub static EN_DESCRIPTIONS: [(&str, &str); 38] = [
    // Entity fields (`:49-60`).
    ("{{[ent_def_name]}}", "Name of extracted entity"),
    (
        "{{[ent_def_type]}}",
        "Type ID of extracted entity, needs to be from the list of provided entity types",
    ),
    ("{{[ent_ext_list]}}", "List of extracted entities"),
    (
        "{{[ent_summary]}}",
        "Important information regarding the entity, a short & concise summary within 250 words",
    ),
    ("{{[ent_attributes]}}", "Entity attributes"),
    ("{{[ent_info]}}", "Extracted entity attributes and summary"),
    (
        "{{[ent_valid_since]}}",
        "Date for when this entity starts to be valid, please use ISO format \
         YYYY-MM-DDTHH:MM:SS[+HH:MM]",
    ),
    (
        "{{[ent_valid_until]}}",
        "Date for when this entity stops being valid, please use ISO format \
         YYYY-MM-DDTHH:MM:SS[+HH:MM]",
    ),
    ("{{[ent_dupe_name]}}", "Name of existing entity"),
    ("{{[ent_dupe_id]}}", "ID of existing entity"),
    (
        "{{[ent_dupe_id_list]}}",
        "List of IDs for entities that may be deplicate of this existing entity",
    ),
    ("{{[ent_dupe_list]}}", "List of duplicate entities"),
    // Relation fields (`:64-81`).
    (
        "{{[rel_valid_since]}}",
        "Date for when this fact / relation starts to be valid, please use ISO format \
         YYYY-MM-DDTHH:MM:SS[+HH:MM]",
    ),
    (
        "{{[rel_valid_until]}}",
        "Date for when this fact / relation stops being valid, please use ISO format \
         YYYY-MM-DDTHH:MM:SS[+HH:MM]",
    ),
    ("{{[rel_fact]}}", "Fact regarding the relation"),
    ("{{[rel_name]}}", "Name of factual relation"),
    ("{{[rel_source_name]}}", "Name of source entity"),
    ("{{[rel_source_id]}}", "ID of source entity"),
    ("{{[rel_target_name]}}", "Name of target entity"),
    ("{{[rel_target_id]}}", "ID of target entity"),
    ("{{[rel_ext_list]}}", "List of extracted relations"),
    (
        "{{[rel_filter_list]}}",
        "List of IDs for facts that are likely relevant to the provided entity",
    ),
    (
        "{{[rel_filter_reasoning]}}",
        "A brief reasoning for why certain facts are irrelevant, no need to be \
         extensive (within 150 words)",
    ),
    (
        "{{[rel_dupe_need_merge]}}",
        "Whether merging is required, if no merge then other fields can be left empty",
    ),
    (
        "{{[rel_dupe_reasoning]}}",
        "Why do we need to merge the new relation with existing?",
    ),
    (
        "{{[rel_dupe_content]}}",
        "Updated fact regarding the relation",
    ),
    (
        "{{[rel_dupe_id_list]}}",
        "List of IDs for existing relations that should be merged within the new relation",
    ),
    // Datetime fields (`:83-92`).
    ("{{[year]}}", "year"),
    ("{{[month]}}", "month"),
    ("{{[day]}}", "day"),
    ("{{[hour]}}", "hour"),
    ("{{[minute]}}", "minute"),
    ("{{[second]}}", "second"),
    ("{{[tz_name]}}", "Timezone's name"),
    ("{{[tz_offset]}}", "Offset from UTC (use +HH:MM format)"),
    ("{{[tz_reason]}}", "Why this candidate"),
    ("{{[tz_list]}}", "List of candidate timezones"),
    // The punctuation pair (`:94`, divergence 4).
    (":", ":"),
];

/// The registered English language — `en.py`'s `LANGUAGE_CODE`, the strings
/// above it and the description registry below (divergence 5).
pub static EN: LanguageTable = LanguageTable {
    code: "en",
    strings: &EN_STRINGS,
    descriptions: &EN_DESCRIPTIONS,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_language_code_is_en() {
        // en.py:29.
        assert_eq!(EN.code, "en");
    }

    #[test]
    fn the_format_strings_are_the_wrapped_english_ones() {
        // en.py:35-46, entity_type_definition.py:43,46.
        let strings = EN.strings;
        assert_eq!(
            strings.source_description,
            "\n<source_description>\n{source_description}\n</source_description>\n"
        );
        assert_eq!(
            strings.ref_json_object_def,
            "Definition for relevant JSON objects"
        );
        assert_eq!(
            strings.output_format,
            "Output Definition (Final Output NEEDS to be JSON)"
        );
        assert_eq!(strings.display_entity, "{i}. {name}:\n{content}");
        assert_eq!(
            strings.mark_current_msg,
            "<current_messages>\n{content}\n</current_messages>\n"
        );
        assert_eq!(
            strings.mark_history_msg,
            "<history_messages>\n{history}\n</history_messages>\n"
        );
        assert_eq!(
            strings.relation_format,
            "{name} (<{lhs}>-[{name}]-<{rhs}>): {description}"
        );
        assert_eq!(strings.no_relation_given, "None");
        assert_eq!(
            strings.entity_definition_description,
            ": Default entity type, pick this if no other option is suitable."
        );
        assert_eq!(
            strings.relation_definition_description,
            ": Default relation type."
        );
    }

    #[test]
    fn the_joined_strings_read_as_one_line() {
        // en.py:56-57,60-61,66-67,70-71,75-76 — implicit concatenation
        // (divergence 2).
        assert_eq!(
            EN.description("{{[ent_valid_since]}}"),
            "Date for when this entity starts to be valid, please use ISO format \
             YYYY-MM-DDTHH:MM:SS[+HH:MM]"
        );
        assert_eq!(
            EN.description("{{[ent_valid_until]}}"),
            "Date for when this entity stops being valid, please use ISO format \
             YYYY-MM-DDTHH:MM:SS[+HH:MM]"
        );
        assert_eq!(
            EN.description("{{[rel_valid_since]}}"),
            "Date for when this fact / relation starts to be valid, please use ISO format \
             YYYY-MM-DDTHH:MM:SS[+HH:MM]"
        );
        assert_eq!(
            EN.description("{{[rel_valid_until]}}"),
            "Date for when this fact / relation stops being valid, please use ISO format \
             YYYY-MM-DDTHH:MM:SS[+HH:MM]"
        );
        assert_eq!(
            EN.description("{{[rel_filter_reasoning]}}"),
            "A brief reasoning for why certain facts are irrelevant, no need to be \
             extensive (within 150 words)"
        );
    }

    #[test]
    fn the_description_registry_is_complete() {
        // en.py:47-95 — forty keys, the punctuation pair last.
        assert_eq!(EN.descriptions.len(), 38);
        assert_eq!(
            EN.description("{{[ent_def_name]}}"),
            "Name of extracted entity"
        );
        assert_eq!(
            EN.description("{{[tz_list]}}"),
            "List of candidate timezones"
        );
        assert_eq!(EN.description(":"), ":");
        // The two re-declared entity descriptions are not registered
        // (divergence 3).
        assert!(EN.try_description("{{[human]}}").is_none());
    }

    #[test]
    fn every_placeholder_the_models_carry_is_registered() {
        for &(key, text) in EN.descriptions {
            assert_eq!(EN.description(key), text, "{key}");
            assert!(!text.is_empty(), "{key}");
        }
    }
}
