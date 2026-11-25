//! Entity and relation type definitions — the port of
//! `openjiuwen/core/memory/graph/extraction/entity_type_definition.py`.
//!
//! The types an extraction may use: an [`EntityDef`] named `Entity`, `Human`
//! or `AI`, and a [`RelationDef`] pairing two of them. A prompt lists them so
//! the LLM can point a declaration at one by index
//! (`super::extraction_prompts::format_new_entities`), and
//! `graph_memory` seeds its state with the three built-ins.
//!
//! # Divergences (documented)
//!
//! 1. **The description registries live in the language tables.** Upstream
//!    declares four module globals here (`:16-19`) that `cn.py` / `en.py`
//!    fill in. The port carries the two that are read
//!    (`ENTITY_DEFINITION_DESCRIPTION`, `RELATION_DEFINITION_DESCRIPTION`) as
//!    [`LanguageStrings`] members and reaches them through the language table
//!    the caller already holds — see `super`'s note on the import-time
//!    registries.
//! 2. **`HUMAN_ENTITY_DESCRIPTION` and `AI_ENTITY_DESCRIPTION` are dropped.**
//!    `HumanEntity` and `AIEntity` re-declare `description =
//!    ENTITY_DEFINITION_DESCRIPTION` (`:49,56`) rather than their own
//!    registry, so the two globals are written by both languages and read by
//!    nothing. Every ported entity type answers the entity-definition string,
//!    which is what upstream's three types do.
//! 3. **`EntityDefAttr` is dropped.** `EntityDef.attributes` (`:33`) is
//!    constructed from it and never read: the two consumers of an `EntityDef`
//!    take its `name` and its `description`.
//! 4. **The classes are values.** `EntityDef`, `HumanEntity` and `AIEntity`
//!    differ only in `name`, so the port has one [`EntityDef`] and three
//!    constants — [`ENTITY_DEF`], [`HUMAN_ENTITY`], [`AI_ENTITY`] — with
//!    [`built_in_entity_types`] for the triple upstream builds at
//!    `graph_memory/base.py:529`.
//! 5. **`description` is a table lookup, not a dict subscript.** Upstream's
//!    `entity.description[language]` becomes
//!    [`EntityDef::description`]`(table)`; the concatenation
//!    `f"{name}{description}"` both call sites perform is
//!    [`EntityDef::display`].
//! 6. **`RelationDef.lhs` / `rhs` are `EntityDef` values, not classes.** They
//!    are read as `rtype.lhs.name` (`prompts/entity_extraction/base.py:85`),
//!    which a value answers the same way.

use super::base::LanguageTable;

/// Python `EntityDef` (`entity_type_definition.py:28`) — one entity type.
///
/// Upstream's `HumanEntity` and `AIEntity` are subclasses that override only
/// `name`; here they are three constants of this one type (divergence 4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EntityDef {
    /// `name` (`:30`) — `"Entity"`, `"Human"` or `"AI"`.
    pub name: &'static str,
}

impl EntityDef {
    /// `description[language]` (`:32`, divergence 1/2) — the default entity
    /// type's description, which every built-in type answers.
    pub fn description(&self, table: &LanguageTable) -> &'static str {
        table.strings.entity_definition_description
    }

    /// The line a prompt lists the type on (`extraction_prompts.py:66,279`) —
    /// `f"{ent.name}{ent.description[language]}"`.
    pub fn display(&self, table: &LanguageTable) -> String {
        format!("{}{}", self.name, self.description(table))
    }
}

/// `EntityDef()` (`entity_type_definition.py:28`) — the default type.
pub const ENTITY_DEF: EntityDef = EntityDef { name: "Entity" };

/// `HumanEntity()` (`:45`).
pub const HUMAN_ENTITY: EntityDef = EntityDef { name: "Human" };

/// `AIEntity()` (`:52`).
pub const AI_ENTITY: EntityDef = EntityDef { name: "AI" };

/// `[EntityDef(), HumanEntity(), AIEntity()]`
/// (`graph_memory/base.py:529`) — the types the graph engine seeds a state
/// with when its configuration names none.
pub fn built_in_entity_types() -> [EntityDef; 3] {
    [ENTITY_DEF, HUMAN_ENTITY, AI_ENTITY]
}

/// [`built_in_entity_types`] as references — the slice the prompt builders
/// take (`extraction_prompts.rs`'s `Option<&[&'static EntityDef]>`).
///
/// The engine keeps its state's types as owned [`EntityDef`] values
/// (`base.py:529`), so the two built-ins it hands to a prompt are read off
/// this constant rather than borrowed from the state.
pub const BUILT_IN_ENTITY_TYPE_REFS: [&EntityDef; 3] = [&ENTITY_DEF, &HUMAN_ENTITY, &AI_ENTITY];

/// Python `RelationDef` (`entity_type_definition.py:36`) — one relation type,
/// between two entity types.
///
/// No caller constructs one: `extract_relation_declaration` is only ever
/// called with `relation_types=None` (`graph_memory/base.py:286`), so
/// `format_relation_definitions` always answers its language's
/// "no relation given" line. The type is ported because the prompts and the
/// schema name it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RelationDef {
    /// `name` (`:38`) — the relation's own name.
    pub name: &'static str,
    /// `lhs` (`:41`) — the left-hand entity type.
    pub lhs: &'static EntityDef,
    /// `rhs` (`:42`) — the right-hand entity type.
    pub rhs: &'static EntityDef,
}

impl RelationDef {
    /// `description[language]` (`:40`, divergence 1).
    pub fn description(&self, table: &LanguageTable) -> &'static str {
        table.strings.relation_definition_description
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::graph::extraction::base::LanguageStrings;
    use crate::memory::graph::extraction::prompts::entity_extraction_en::EN;

    #[test]
    fn the_three_built_in_types_are_named_as_upstream_names_them() {
        // entity_type_definition.py:28-56, graph_memory/base.py:529.
        let types = built_in_entity_types();
        assert_eq!(types.map(|entity| entity.name), ["Entity", "Human", "AI"]);
        assert_eq!(ENTITY_DEF.name, "Entity");
        assert_eq!(HUMAN_ENTITY.name, "Human");
        assert_eq!(AI_ENTITY.name, "AI");
    }

    #[test]
    fn every_type_answers_the_entity_definition_description() {
        // entity_type_definition.py:49,56 — Human and AI re-declare the same
        // registry, so they read the same string as Entity (divergence 2).
        let description = ": Default entity type, pick this if no other option is suitable.";
        assert_eq!(ENTITY_DEF.description(&EN), description);
        assert_eq!(HUMAN_ENTITY.description(&EN), description);
        assert_eq!(AI_ENTITY.description(&EN), description);

        // The prompt lists them as "name" + "description".
        assert_eq!(ENTITY_DEF.display(&EN), format!("Entity{description}"));
    }

    #[test]
    fn a_relation_type_answers_the_relation_definition_description() {
        // entity_type_definition.py:40,46.
        let relation = RelationDef {
            name: "Relation",
            lhs: &ENTITY_DEF,
            rhs: &ENTITY_DEF,
        };
        assert_eq!(relation.name, "Relation");
        assert_eq!(relation.lhs.name, "Entity");
        assert_eq!(relation.rhs.name, "Entity");
        assert_eq!(relation.description(&EN), ": Default relation type.");
    }

    #[test]
    fn the_language_strings_carry_both_type_descriptions() {
        // The two registries the port keeps are language-table members
        // (base.rs, divergence 1).
        let strings: &LanguageStrings = EN.strings;
        assert!(!strings.entity_definition_description.is_empty());
        assert!(!strings.relation_definition_description.is_empty());
    }
}
