//! The memory-unit vocabulary — the port of
//! `openjiuwen/core/memory/manage/mem_model/memory_unit.py`.
//!
//! A *memory unit* is one memory item on its way in: the extractor builds them
//! (`process/extract/generation.py:198-270`), the index managers key them by
//! memory type and turn them into [`MemoryDoc`]s
//! (`manage/index/fragment_memory_manager.py:103`). The unit types are the
//! vocabulary those two halves agree on, which is why they land first (§5.1).
//!
//! [`MemoryDoc`]: crate::memory::storage::memory_index::MemoryDoc
//!
//! # Divergences (documented)
//!
//! 1. **`MemoryType` is re-exported, not redefined (D5).** The port has one
//!    definition — [`crate::memory::long_term_memory_contract::MemoryType`] —
//!    because the shared contract (`MemInfo.type`) and the workflow components
//!    name it too. This module re-exports it so that a reader looking for the
//!    upstream file finds the name here.
//! 2. **`BaseMemoryUnit` is the enum over the three units, not a base class.**
//!    Upstream's `BaseMemoryUnit` (`:29`) is a dataclass nothing ever
//!    constructs — the extractor builds only the three subclasses, and the
//!    managers hold them in a `dict[str, list[BaseMemoryUnit]]` and separate
//!    them with `isinstance` (`variable_manager.py:41`,
//!    `summary_manager.py:46`). Rust has no inheritance and the variant set is
//!    closed in this one file, so the base name becomes the enum: `match`
//!    replaces `isinstance`, `Vec<BaseMemoryUnit>` replaces the list, and
//!    `mem_type` / `mem_id` stay reachable through accessors. Each of the three
//!    units keeps the two fields upstream gives it, so the accessors are plain
//!    field reads.
//! 3. **`VariableUnit`'s two fixed fields are constructor defaults.** Upstream
//!    declares `mem_type` / `mem_id` with `init=False`, so `VariableUnit(...)`
//!    takes neither; [`VariableUnit::new`] is that same two-argument
//!    constructor. The fields stay public and keep their place in the
//!    serialised shape, which is what `AddMemResult` emits
//!    (`long_term_memory.py:61-66`).
//! 4. **`OperationType` replaces upstream's `.value` comparisons.** Upstream
//!    stores the enum on `FragmentMemoryUnit.operation_type`
//!    (`generation.py:251`) but one consumer compares it against the *string*
//!    `OperationType.UPDATE.value` (`fragment_memory_manager.py:37`) — a
//!    comparison that is always false, because the field is never a `str`. The
//!    port keeps one representation (the enum); the manager documents the
//!    branch where it lands.
//! 5. **`SupportMemoryType` has no live consumer.** Its one upstream use is the
//!    KV vector migrator's supported-type filter
//!    (`migration/migrator/vector_migrator.py:86`), deleted under D11. §5.1
//!    lists it as vocabulary, so it is mirrored, and it carries no behaviour.
//! 6. **`BaseMemoryUnit` has no serde impls.** No upstream type puts one on the
//!    wire — `AddMemResult` declares three typed lists, not one heterogeneous
//!    one — so only the three unit structs and the two value enums are
//!    (de)serialisable.

use serde::{Deserialize, Serialize};

pub use crate::memory::long_term_memory_contract::MemoryType;

// ---- OperationType (memory_unit.py:18-21) ----

/// Python `OperationType` (`memory_unit.py:18`) — what the extractor did, or
/// proposes to do, to a fragment.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OperationType {
    /// `add`.
    Add,
    /// `update`.
    Update,
    /// `delete`.
    Delete,
}

// ---- SupportMemoryType (memory_unit.py:24-26) ----

/// Python `SupportMemoryType` (`memory_unit.py:24`) — the memory types the
/// vector migrator treated as index-backed (divergence 5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SupportMemoryType {
    /// `user_profile`.
    UserProfile,
    /// `summary`.
    Summary,
}

// ---- FragmentMemoryUnit (memory_unit.py:36-41) ----

/// Python `FragmentMemoryUnit` (`memory_unit.py:36`) — one extracted memory
/// fragment: a user-profile, semantic or episodic item.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FragmentMemoryUnit {
    /// `mem_type` — `user_profile`, `semantic_memory` or `episodic_memory`;
    /// the extractor picks it from the category it read
    /// (`generation.py:230-251`).
    pub mem_type: MemoryType,
    /// `mem_id` — a generated id ([`super::data_id_manager::DataIdManager`]).
    pub mem_id: String,
    /// `content` — the memory text.
    pub content: String,
    /// `message_mem_id` — the message the unit came from, absent for a unit
    /// built from an instruction rather than a message.
    #[serde(default)]
    pub message_mem_id: Option<String>,
    /// `timestamp`, default `""`.
    #[serde(default)]
    pub timestamp: String,
    /// `operation_type` — `add` for a freshly extracted unit; absent for a unit
    /// that is not the result of a write decision.
    #[serde(default)]
    pub operation_type: Option<OperationType>,
}

// ---- VariableUnit (memory_unit.py:44-49) ----

/// Python `VariableUnit` (`memory_unit.py:44`) — one extracted user or session
/// variable, stored in the KV store rather than the index.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VariableUnit {
    /// `mem_type` — `init=False`, always `variable` upstream (divergence 3).
    #[serde(default = "variable_mem_type")]
    pub mem_type: MemoryType,
    /// `mem_id` — `init=False`, always `""` upstream; no consumer reads it.
    #[serde(default)]
    pub mem_id: String,
    /// `variable_name` — the variable's key.
    pub variable_name: String,
    /// `variable_mem` — the variable's value.
    pub variable_mem: String,
}

/// The `init=False` default of [`VariableUnit::mem_type`] (`:46`).
fn variable_mem_type() -> MemoryType {
    MemoryType::Variable
}

impl VariableUnit {
    /// `VariableUnit(variable_name=…, variable_mem=…)` (`generation.py:203`) —
    /// the two fields upstream's constructor takes; the other two are the
    /// declaration defaults (divergence 3).
    pub fn new(variable_name: impl Into<String>, variable_mem: impl Into<String>) -> Self {
        Self {
            mem_type: MemoryType::Variable,
            mem_id: String::new(),
            variable_name: variable_name.into(),
            variable_mem: variable_mem.into(),
        }
    }
}

// ---- SummaryUnit (memory_unit.py:52-57) ----

/// Python `SummaryUnit` (`memory_unit.py:52`) — one extracted conversation
/// summary.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SummaryUnit {
    /// `mem_type` — `init=False`, always `summary` upstream.
    #[serde(default = "summary_mem_type")]
    pub mem_type: MemoryType,
    /// `mem_id` — required upstream; the extractor passes a generated id
    /// (`generation.py:216-217`).
    pub mem_id: String,
    /// `summary` — the summary text.
    pub summary: String,
    /// `message_mem_id` — the message the summary covers.
    #[serde(default)]
    pub message_mem_id: Option<String>,
    /// `timestamp`, default `""`.
    #[serde(default)]
    pub timestamp: String,
}

/// The `init=False` default of [`SummaryUnit::mem_type`] (`:54`).
fn summary_mem_type() -> MemoryType {
    MemoryType::Summary
}

impl SummaryUnit {
    /// `SummaryUnit(mem_id=…, summary=…, message_mem_id=…, timestamp=…)`
    /// (`generation.py:217-222`) — upstream's keyword order without the
    /// `init=False` `mem_type`.
    pub fn new(
        mem_id: impl Into<String>,
        summary: impl Into<String>,
        message_mem_id: Option<String>,
        timestamp: impl Into<String>,
    ) -> Self {
        Self {
            mem_type: MemoryType::Summary,
            mem_id: mem_id.into(),
            summary: summary.into(),
            message_mem_id,
            timestamp: timestamp.into(),
        }
    }
}

// ---- BaseMemoryUnit (memory_unit.py:29-33) ----

/// Python `BaseMemoryUnit` (`memory_unit.py:29`) — the common view over the
/// three units (divergence 2).
///
/// A `dict[str, list[BaseMemoryUnit]]` upstream becomes a `&[BaseMemoryUnit]`,
/// and `isinstance(unit, VariableUnit)` becomes
/// [`BaseMemoryUnit::as_variable`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BaseMemoryUnit {
    /// A [`FragmentMemoryUnit`] (profile / semantic / episodic).
    Fragment(FragmentMemoryUnit),
    /// A [`VariableUnit`].
    Variable(VariableUnit),
    /// A [`SummaryUnit`].
    Summary(SummaryUnit),
}

impl BaseMemoryUnit {
    /// `mem_type` — the discriminator every unit carries.
    pub fn mem_type(&self) -> MemoryType {
        match self {
            Self::Fragment(unit) => unit.mem_type,
            Self::Variable(unit) => unit.mem_type,
            Self::Summary(unit) => unit.mem_type,
        }
    }

    /// `mem_id`.
    pub fn mem_id(&self) -> &str {
        match self {
            Self::Fragment(unit) => &unit.mem_id,
            Self::Variable(unit) => &unit.mem_id,
            Self::Summary(unit) => &unit.mem_id,
        }
    }

    /// The fragment, or `None` — the port of
    /// `isinstance(unit, FragmentMemoryUnit)`.
    pub fn as_fragment(&self) -> Option<&FragmentMemoryUnit> {
        match self {
            Self::Fragment(unit) => Some(unit),
            _ => None,
        }
    }

    /// The variable, or `None` — the port of `isinstance(unit, VariableUnit)`.
    pub fn as_variable(&self) -> Option<&VariableUnit> {
        match self {
            Self::Variable(unit) => Some(unit),
            _ => None,
        }
    }

    /// The summary, or `None` — the port of `isinstance(unit, SummaryUnit)`.
    pub fn as_summary(&self) -> Option<&SummaryUnit> {
        match self {
            Self::Summary(unit) => Some(unit),
            _ => None,
        }
    }
}

impl From<FragmentMemoryUnit> for BaseMemoryUnit {
    fn from(unit: FragmentMemoryUnit) -> Self {
        Self::Fragment(unit)
    }
}

impl From<VariableUnit> for BaseMemoryUnit {
    fn from(unit: VariableUnit) -> Self {
        Self::Variable(unit)
    }
}

impl From<SummaryUnit> for BaseMemoryUnit {
    fn from(unit: SummaryUnit) -> Self {
        Self::Summary(unit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn fragment() -> FragmentMemoryUnit {
        FragmentMemoryUnit {
            mem_type: MemoryType::SemanticMemory,
            mem_id: "f1".to_string(),
            content: "the user prefers tea".to_string(),
            message_mem_id: Some("m1".to_string()),
            timestamp: "2026-01-02 03:04:05".to_string(),
            operation_type: Some(OperationType::Add),
        }
    }

    #[test]
    fn operation_type_values_match_upstreams() {
        // memory_unit.py:19-21 — `"add"` / `"update"` / `"delete"`.
        assert_eq!(
            serde_json::to_value(OperationType::Add).unwrap(),
            json!("add")
        );
        assert_eq!(
            serde_json::to_value(OperationType::Update).unwrap(),
            json!("update")
        );
        assert_eq!(
            serde_json::to_value(OperationType::Delete).unwrap(),
            json!("delete")
        );
    }

    #[test]
    fn support_memory_type_values_match_upstreams() {
        // memory_unit.py:25-26 — `"user_profile"` / `"summary"`.
        assert_eq!(
            serde_json::to_value(SupportMemoryType::UserProfile).unwrap(),
            json!("user_profile")
        );
        assert_eq!(
            serde_json::to_value(SupportMemoryType::Summary).unwrap(),
            json!("summary")
        );
    }

    #[test]
    fn a_fragment_round_trips_through_json() {
        // The shape `AddMemResult.user_profile` emits (`long_term_memory.py:63`).
        let unit = fragment();
        assert_eq!(
            serde_json::to_value(&unit).unwrap(),
            json!({
                "mem_type": "semantic_memory",
                "mem_id": "f1",
                "content": "the user prefers tea",
                "message_mem_id": "m1",
                "timestamp": "2026-01-02 03:04:05",
                "operation_type": "add",
            })
        );
        let back: FragmentMemoryUnit =
            serde_json::from_value(serde_json::to_value(&unit).unwrap()).expect("round trip");
        assert_eq!(back, unit);
    }

    #[test]
    fn a_fragment_without_optional_fields_gets_the_declaration_defaults() {
        // `message_mem_id=None`, `timestamp=""`, `operation_type=None` (`:39-41`).
        let unit: FragmentMemoryUnit = serde_json::from_value(json!({
            "mem_type": "user_profile",
            "mem_id": "f2",
            "content": "lives in Berlin",
        }))
        .unwrap();
        assert_eq!(unit.message_mem_id, None);
        assert_eq!(unit.timestamp, "");
        assert_eq!(unit.operation_type, None);
    }

    #[test]
    fn a_variable_unit_carries_the_init_false_fields() {
        // :46-47 — `mem_type` is always `variable` and `mem_id` always `""`,
        // and both stay in the serialised shape.
        let unit = VariableUnit::new("city", "Berlin");
        assert_eq!(unit.mem_type, MemoryType::Variable);
        assert_eq!(unit.mem_id, "");
        assert_eq!(
            serde_json::to_value(&unit).unwrap(),
            json!({
                "mem_type": "variable",
                "mem_id": "",
                "variable_name": "city",
                "variable_mem": "Berlin",
            })
        );
    }

    #[test]
    fn a_summary_unit_takes_mem_id_and_fills_its_type() {
        // :54 — `mem_type` is `init=False`; `generation.py:217-222` passes the
        // other four.
        let unit = SummaryUnit::new(
            "s1",
            "they discussed tea",
            Some("m9".to_string()),
            "2026-01-02 03:04:05",
        );
        assert_eq!(unit.mem_type, MemoryType::Summary);
        assert_eq!(unit.mem_id, "s1");
        assert_eq!(unit.message_mem_id.as_deref(), Some("m9"));
        assert_eq!(unit.timestamp, "2026-01-02 03:04:05");
    }

    #[test]
    fn a_summary_unit_defaults_its_optional_fields() {
        // `message_mem_id` / `timestamp` have declaration defaults (`:56-57`).
        let unit: SummaryUnit = serde_json::from_value(json!({
            "mem_id": "s1",
            "summary": "they discussed tea",
        }))
        .unwrap();
        assert_eq!(unit.mem_type, MemoryType::Summary);
        assert_eq!(unit.message_mem_id, None);
        assert_eq!(unit.timestamp, "");
    }

    #[test]
    fn the_enum_reaches_every_units_identity() {
        let fragment = BaseMemoryUnit::from(fragment());
        assert_eq!(fragment.mem_type(), MemoryType::SemanticMemory);
        assert_eq!(fragment.mem_id(), "f1");

        let variable = BaseMemoryUnit::from(VariableUnit::new("city", "Berlin"));
        assert_eq!(variable.mem_type(), MemoryType::Variable);
        assert_eq!(variable.mem_id(), "");

        let summary = BaseMemoryUnit::from(SummaryUnit::new("s1", "text", None, ""));
        assert_eq!(summary.mem_type(), MemoryType::Summary);
        assert_eq!(summary.mem_id(), "s1");
    }

    #[test]
    fn the_enum_discriminates_the_way_isinstance_did() {
        // `variable_manager.py:41` / `summary_manager.py:46` — a manager takes
        // only its own unit and skips the rest.
        let units = vec![
            BaseMemoryUnit::from(fragment()),
            BaseMemoryUnit::from(VariableUnit::new("city", "Berlin")),
            BaseMemoryUnit::from(SummaryUnit::new("s1", "text", None, "")),
        ];

        assert_eq!(
            units
                .iter()
                .filter(|unit| unit.as_variable().is_some())
                .count(),
            1
        );
        assert_eq!(
            units
                .iter()
                .filter(|unit| unit.as_summary().is_some())
                .count(),
            1
        );
        assert_eq!(
            units
                .iter()
                .filter(|unit| unit.as_fragment().is_some())
                .count(),
            1
        );
        assert_eq!(
            units[1].as_variable().expect("the variable").variable_name,
            "city"
        );
        assert_eq!(units[0].as_variable(), None);
    }
}
