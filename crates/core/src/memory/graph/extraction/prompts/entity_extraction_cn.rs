//! The Chinese language table — the port of
//! `openjiuwen/core/memory/graph/extraction/prompts/entity_extraction/cn.py`.
//!
//! Upstream registers this language at import time through ten
//! `REGISTRY[LANGUAGE_CODE] = "…"` assignments in two modules (`cn.py:35-46`
//! and `entity_type_definition.py:43-46`); here they are the fields of one
//! [`LanguageStrings`] and the entries of one description table, collected
//! into [`CN`].
//!
//! # Divergences (documented)
//!
//! 1. **The registry assignments are one table.** `SOURCE_DESCRIPTION[code]`,
//!    `RELATION_FORMAT[code]`, the forty `MULTILINGUAL_DESCRIPTION[code]`
//!    entries and the two default-type descriptions all become members of
//!    [`CN`]; see [`super::super`] on the import-time registries.
//! 2. **The two defaults are `LanguageStrings` fields.**
//!    `ENTITY_DEFINITION_DESCRIPTION` and `RELATION_DEFINITION_DESCRIPTION`
//!    (`entity_type_definition.py:43,46`) are read through
//!    `EntityDef::description` / `RelationDef::description`, so they land
//!    beside the other eight strings rather than in a registry of their own.
//! 3. **The forty-first entry is the punctuation pair.** `":": "："` is what
//!    `MULTILINGUAL_DESCRIPTION` (`cn.py:89`) registers last; a description
//!    no model keys, kept so the table is the registry verbatim.
//! 4. **`LANGUAGE_CODE` is [`CN`]'s `code`.** `cn.py:29` is the key every
//!    assignment above it is subscripted by, and the suffix the template names
//!    carry (`entity_extraction_<operation>_cn`).
//!
//! The module's `register_language()` (`cn.py:32-91`) is what
//! `entity_extraction/__init__.py:16` calls at import; [`CN`] is that
//! registration performed once, at compile time.

use crate::memory::graph::extraction::base::{LanguageStrings, LanguageTable};

/// The Chinese format strings (`cn.py:31-41`).
pub static CN_STRINGS: LanguageStrings = LanguageStrings {
    // `SOURCE_DESCRIPTION[LANGUAGE_CODE]` (`cn.py:31`).
    source_description: "\n<数据源描述>\n{source_description}\n</数据源描述>\n",
    // `REF_JSON_OBJECT_DEF[LANGUAGE_CODE]` (`:32`).
    ref_json_object_def: "相关JSON Object定义",
    // `OUTPUT_FORMAT[LANGUAGE_CODE]` (`:33`).
    output_format: "输出定义（最终输出需要为JSON）",
    // `DISPLAY_ENTITY[LANGUAGE_CODE]` (`:34`).
    display_entity: "{i}. {name}：\n{content}",
    // `MARK_CURRENT_MSG[LANGUAGE_CODE]` (`:35`).
    mark_current_msg: "<当前信息>\n{content}\n</当前信息>\n",
    // `MARK_HISTORY_MSG[LANGUAGE_CODE]` (`:36`).
    mark_history_msg: "<历史信息>\n{history}\n</历史信息>\n",
    // `RELATION_FORMAT[LANGUAGE_CODE]` (`:37`).
    relation_format: "{name}（<{lhs}>-[{name}]-<{rhs}>）：{description}",
    // `NO_RELATION_GIVEN[LANGUAGE_CODE]` (`:38`).
    no_relation_given: "无",
    // `ENTITY_DEFINITION_DESCRIPTION[LANGUAGE_CODE]`
    // (`entity_type_definition.py:43`).
    entity_definition_description: "：默认实体类型。若该实体不属于其他提供的类型，请选此类。",
    // `RELATION_DEFINITION_DESCRIPTION[LANGUAGE_CODE]`
    // (`entity_type_definition.py:46`).
    relation_definition_description: "：默认实体联系类型。",
};

/// `MULTILINGUAL_DESCRIPTION[LANGUAGE_CODE]` (`cn.py:47-89`) — the model
/// fields' descriptions, keyed by the placeholders the models carry.
pub static CN_DESCRIPTIONS: [(&str, &str); 38] = [
    // Entity fields (`:49-60`).
    ("{{[ent_def_name]}}", "新提取实体的名字"),
    (
        "{{[ent_def_type]}}",
        "新提取实体的类型id，需要在提供的实体类型中",
    ),
    ("{{[ent_ext_list]}}", "新提取的实体列表"),
    (
        "{{[ent_summary]}}",
        "实体相关的重要信息，500字以内的简要摘要",
    ),
    ("{{[ent_attributes]}}", "实体的属性值"),
    ("{{[ent_info]}}", "提取的实体属性与摘要"),
    (
        "{{[ent_valid_since]}}",
        "实体的生效日期，请使用ISO格式YYYY-MM-DDTHH:MM:SS[+HH:MM]",
    ),
    (
        "{{[ent_valid_until]}}",
        "实体的中止日期，请使用ISO格式YYYY-MM-DDTHH:MM:SS[+HH:MM]",
    ),
    ("{{[ent_dupe_name]}}", "现有实体的名字"),
    ("{{[ent_dupe_id]}}", "现有实体的ID"),
    ("{{[ent_dupe_id_list]}}", "与现有实体重复的实体ID列表"),
    ("{{[ent_dupe_list]}}", "重复实体列表"),
    // Relation fields (`:62-76`).
    (
        "{{[rel_valid_since]}}",
        "事实/关系的生效日期，请使用ISO格式YYYY-MM-DDTHH:MM:SS[+HH:MM]",
    ),
    (
        "{{[rel_valid_until]}}",
        "事实/关系的中止日期，请使用ISO格式YYYY-MM-DDTHH:MM:SS[+HH:MM]",
    ),
    ("{{[rel_fact]}}", "关于实体联系的事实"),
    ("{{[rel_name]}}", "该实体联系的名称"),
    ("{{[rel_source_name]}}", "主体的实体名称"),
    ("{{[rel_source_id]}}", "主体的实体ID"),
    ("{{[rel_target_name]}}", "客体的实体名称"),
    ("{{[rel_target_id]}}", "客体的实体ID"),
    ("{{[rel_ext_list]}}", "新提取的关系列表"),
    ("{{[rel_filter_list]}}", "与给定实体可能相关的事实ID列表"),
    (
        "{{[rel_filter_reasoning]}}",
        "关于为何特定事实与给定实体无关，提供简单推理过程, 无需过于详尽（100字内）",
    ),
    (
        "{{[rel_dupe_need_merge]}}",
        "是否需要融合，若不需要后面所有内容可以留空",
    ),
    (
        "{{[rel_dupe_reasoning]}}",
        "为何需要将新增关系与现有关系融合？",
    ),
    ("{{[rel_dupe_content]}}", "更新后的实体联系事实"),
    (
        "{{[rel_dupe_id_list]}}",
        "需要与新增关系融合的已有关系ID列表",
    ),
    // Datetime fields (`:78-87`).
    ("{{[year]}}", "年"),
    ("{{[month]}}", "月"),
    ("{{[day]}}", "日"),
    ("{{[hour]}}", "小时"),
    ("{{[minute]}}", "分钟"),
    ("{{[second]}}", "秒"),
    ("{{[tz_name]}}", "时区名"),
    ("{{[tz_offset]}}", "相对于UTC标准时的时差（用+HH:MM格式）"),
    ("{{[tz_reason]}}", "为什么可能是这个时区"),
    ("{{[tz_list]}}", "可能的时区列表"),
    // The punctuation pair (`:89`, divergence 3).
    (":", "："),
];

/// The registered Chinese language — `cn.py`'s `LANGUAGE_CODE`, the strings
/// above it and the description registry below (divergence 4).
pub static CN: LanguageTable = LanguageTable {
    code: "cn",
    strings: &CN_STRINGS,
    descriptions: &CN_DESCRIPTIONS,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_language_code_is_cn() {
        // cn.py:29.
        assert_eq!(CN.code, "cn");
    }

    #[test]
    fn the_format_strings_are_the_wrapped_chinese_ones() {
        // cn.py:31-41, entity_type_definition.py:43,46.
        let strings = CN.strings;
        assert_eq!(
            strings.source_description,
            "\n<数据源描述>\n{source_description}\n</数据源描述>\n"
        );
        assert_eq!(strings.ref_json_object_def, "相关JSON Object定义");
        assert_eq!(strings.output_format, "输出定义（最终输出需要为JSON）");
        assert_eq!(strings.display_entity, "{i}. {name}：\n{content}");
        assert_eq!(
            strings.mark_current_msg,
            "<当前信息>\n{content}\n</当前信息>\n"
        );
        assert_eq!(
            strings.mark_history_msg,
            "<历史信息>\n{history}\n</历史信息>\n"
        );
        assert_eq!(
            strings.relation_format,
            "{name}（<{lhs}>-[{name}]-<{rhs}>）：{description}"
        );
        assert_eq!(strings.no_relation_given, "无");
        assert_eq!(
            strings.entity_definition_description,
            "：默认实体类型。若该实体不属于其他提供的类型，请选此类。"
        );
        assert_eq!(
            strings.relation_definition_description,
            "：默认实体联系类型。"
        );
    }

    #[test]
    fn the_description_registry_is_complete() {
        // cn.py:47-89 — forty keys, the punctuation pair last.
        assert_eq!(CN.descriptions.len(), 38);
        assert_eq!(CN.description("{{[ent_def_name]}}"), "新提取实体的名字");
        assert_eq!(CN.description("{{[tz_list]}}"), "可能的时区列表");
        assert_eq!(CN.description(":"), "：");
        // A key no model carries is absent, as upstream's `dict` lookup is.
        assert!(CN.try_description("{{[nope]}}").is_none());
    }

    #[test]
    fn every_placeholder_the_models_carry_is_registered() {
        for &(key, text) in CN.descriptions {
            assert_eq!(CN.description(key), text, "{key}");
            assert!(!text.is_empty(), "{key}");
        }
    }
}
