//! The long-term-memory contract shared by the `memory` engine and the two
//! workflow resource components — the mirrors of the upstream types plus the
//! injected trait.
//!
//! **Where this file lives (D5).** Upstream the two components
//! (`memory_write_comp.py`, `memory_retrieval_comp.py`) reach
//! `openjiuwen.core.memory` for exactly one class and three of its methods.
//! The port first landed that surface in
//! `workflow/components/resource/long_term_memory.rs` — an injected face,
//! because the engine was not being ported. Now that it is, the contract moves
//! down to layer 2 (this file); `workflow/components/resource/long_term_memory.rs`
//! becomes a re-export, so the components' `use super::long_term_memory::{…}`
//! still resolves and **neither component changes**. The edge is
//! `workflow` (L3) → `memory` (L2): a legal downward edge.
//!
//! Two kinds of consumer:
//!
//! | consumer | how it uses the contract |
//! |---|---|
//! | `workflow::components::resource::{memory_write_comp, memory_retrieval_comp}` | holds `Arc<dyn LongTermMemory>` and calls two/one methods |
//! | the `memory::long_term` engine (Y04+) | `impl LongTermMemory` for the engine — plus the inherent `add_messages_full`, which answers the `AddMemResult` the trait cannot carry (divergence 2) |
//!
//! | Python | here |
//! |---|---|
//! | `LongTermMemory` (long_term_memory.py:69) | [`LongTermMemory`] |
//! | `LongTermMemory.DEFAULT_VALUE` (80) | [`LONG_TERM_MEMORY_DEFAULT_VALUE`] |
//! | `add_messages` (551-562) | [`LongTermMemory::add_messages`] |
//! | `search_user_mem` (965-971) | [`LongTermMemory::search_user_mem`] |
//! | `search_user_history_summary` (1068-1075) | [`LongTermMemory::search_user_history_summary`] |
//! | `MemInfo` (49-53) | [`MemInfo`] |
//! | `MemResult` (56-58) | [`MemResult`] |
//! | `AddMemResult` (61-66) | **not mirrored here** — the two components never read it; the engine carries the full answer in its own `add_messages_full` (§6.1) |
//! | `MemoryType` (memory_unit.py:9-15) | [`MemoryType`] |
//! | `AgentMemoryConfig` (config/config.py:49-55) | [`AgentMemoryConfig`] |
//!
//! # Divergences (documented)
//!
//! 1. **No `use` of the engine — it is injected.** The components' config
//!    carries an `Arc<dyn LongTermMemory>`; the caller supplies the
//!    implementation (the port's tests supply a double, exactly as
//!    `test_workflow_with_memory.py` passes a `MockMemory(LongTermMemory)`).
//!    Recorded in `jiuwen-core-openjiuwen-core-structure-rules.md` §3 (the
//!    "外部子系统" note) — the same treatment `retrieval_backend` gives
//!    `retrieval`. The `memory` engine is one such implementation, and
//!    `memory` itself still does not reach up: the components depend on this
//!    file, not the other way round.
//! 2. **`add_messages` answers nothing.** Upstream returns an `AddMemResult`
//!    (long_term_memory.py:562) that `MemoryWriteExecutable.invoke` discards
//!    (memory_write_comp.py:89 — no assignment). The port's trait returns
//!    `Result<(), BaseError>` so an implementation is not forced to fabricate a
//!    result type nothing consumed; `AddMemResult` itself is not mirrored.
//! 3. **The argument lists become request structs** ([`AddMessagesRequest`] /
//!    [`MemorySearchRequest`]) — the shape
//!    `workflow/components/resource/retrieval_backend.rs` gives
//!    `KnowledgeBaseRequest` (named as a path, not a link: that file is layer 3
//!    and this one is layer 2). Field-for-field, and all Python defaults are
//!    carried by the components, not by the struct.
//! 4. **`timestamp` is `Option<DateTime<Utc>>`.** Python's
//!    `timestamp: datetime | None` accepts a *naive* datetime and
//!    `LongTermMemory.add_messages` later does `astimezone(timezone.utc)`
//!    (interpretation in local time). A `DateTime<Utc>` cannot represent a
//!    naive value, so the port requires an offset in the wire string: an
//!    offset-less timestamp is an input-validation error here where upstream
//!    would accept it. The normalisation itself stays the engine's job, exactly
//!    as upstream — `add_messages`'s first two statements are the engine's.
//! 5. **`MemoryType` and the config types are mirrored only as far as they are
//!    read.** `MemInfo.type` (the enum), `MemInfo`/`MemResult` (the search
//!    result currency) and `AgentMemoryConfig` (the `add_messages` argument)
//!    are mirrored; `MemoryEngineConfig` / `MemoryScopeConfig` and the
//!    `…Unit` model classes are not — no component names them.
//! 6. **`AgentMemoryConfig`'s pydantic field validators are not run.**
//!    Upstream's `memory/config/config.py` validates only `MemoryEngineConfig`
//!    (not mirrored), so `AgentMemoryConfig` carries none and the port's
//!    `Default` is the exact field-default set.

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::common::exception::BaseError;
use crate::common::schema::Param;
use crate::models::message::BaseMessage;

// ---- LongTermMemory.DEFAULT_VALUE (long_term_memory.py:80) ----

/// Python `LongTermMemory.DEFAULT_VALUE` (long_term_memory.py:80) — the
/// placeholder every id-bearing config field defaults to.
///
/// A free const rather than an associated one: [`LongTermMemory`] is used as
/// `dyn`, and associated consts are not dyn-dispatchable.
pub const LONG_TERM_MEMORY_DEFAULT_VALUE: &str = "__default__";

// ---- MemoryType (memory_unit.py:9-15) ----

/// Python `MemoryType` (`memory/manage/mem_model/memory_unit.py:9`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemoryType {
    /// The `MemInfo.type` dataclass default.
    #[default]
    UserProfile,
    SemanticMemory,
    EpisodicMemory,
    Variable,
    Summary,
    Unknown,
}

impl MemoryType {
    /// `MemoryType.value` — the wire string, and the port's one way to read a
    /// type's name without a `str` round-trip.
    ///
    /// `const` so that the two managers that need a list of types
    /// (`FRAGMENT_MEMORY_TYPE`, `ALL_MEM_MANAGER_LIST`) can build theirs from
    /// it in a `const` context, the way upstream builds them from `.value`.
    /// The strings are the `snake_case` forms `serde` emits above.
    pub const fn as_str(&self) -> &'static str {
        match self {
            MemoryType::UserProfile => "user_profile",
            MemoryType::SemanticMemory => "semantic_memory",
            MemoryType::EpisodicMemory => "episodic_memory",
            MemoryType::Variable => "variable",
            MemoryType::Summary => "summary",
            MemoryType::Unknown => "unknown",
        }
    }
}

// ---- MemInfo (long_term_memory.py:49-53) ----

/// Python `MemInfo` (long_term_memory.py:49) — one memory's identity + text.
///
/// `type` is spelled `type_` (the port's convention for a Rust keyword field —
/// the same as `OutputSchema.type_`), with the wire key preserved by `rename`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemInfo {
    /// `mem_id`, default `""`.
    #[serde(default)]
    pub mem_id: String,
    /// `content`, default `""`.
    #[serde(default)]
    pub content: String,
    /// `type`, default `user_profile`.
    #[serde(default, rename = "type")]
    pub type_: MemoryType,
    /// `timestamp`, default `None`. Serialised as `null` when absent, as
    /// pydantic's `model_dump()` does.
    #[serde(default)]
    pub timestamp: Option<DateTime<Utc>>,
}

// ---- MemResult (long_term_memory.py:56-58) ----

/// Python `MemResult` (long_term_memory.py:56) — one search hit.
///
/// `mem_info: MemInfo = Field(default=None)` declares a `None` default on a
/// non-optional annotation; pydantic therefore admits `None`, so the port's
/// field is `Option<MemInfo>`. Same for the wire shape: `null` is emitted when
/// absent.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MemResult {
    /// `mem_info`, default `None`.
    #[serde(default)]
    pub mem_info: Option<MemInfo>,
    /// `score`, default `0.0`.
    #[serde(default)]
    pub score: f64,
}

// ---- AgentMemoryConfig (memory/config/config.py:49-55) ----

/// Python `AgentMemoryConfig` (memory/config/config.py:49) — the per-call
/// memory-switch block `add_messages` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AgentMemoryConfig {
    /// `mem_variables`, default `[]`.
    #[serde(default)]
    pub mem_variables: Vec<Param>,
    /// `enable_long_term_mem`, default `True`.
    #[serde(default = "default_enabled")]
    pub enable_long_term_mem: bool,
    /// `enable_user_profile`, default `True`.
    #[serde(default = "default_enabled")]
    pub enable_user_profile: bool,
    /// `enable_semantic_memory`, default `True`.
    #[serde(default = "default_enabled")]
    pub enable_semantic_memory: bool,
    /// `enable_episodic_memory`, default `True`.
    #[serde(default = "default_enabled")]
    pub enable_episodic_memory: bool,
    /// `enable_summary_memory`, default `True`.
    #[serde(default = "default_enabled")]
    pub enable_summary_memory: bool,
}

fn default_enabled() -> bool {
    true
}

impl Default for AgentMemoryConfig {
    /// `field(default_factory=AgentMemoryConfig)`'s product: every switch on,
    /// no variables.
    fn default() -> Self {
        Self {
            mem_variables: Vec::new(),
            enable_long_term_mem: true,
            enable_user_profile: true,
            enable_semantic_memory: true,
            enable_episodic_memory: true,
            enable_summary_memory: true,
        }
    }
}

// ---- the injected engine ----

/// The `add_messages` call (long_term_memory.py:551-562), field-for-field.
///
/// All eight values are the *component's* config plus the write input; the
/// Python defaults live on the components
/// (`MemoryWriteCompConfig.scope_id` …), so this struct carries no defaults.
pub struct AddMessagesRequest<'a> {
    /// `messages` — the batch to write.
    pub messages: &'a [BaseMessage],
    /// `agent_config`.
    pub agent_config: &'a AgentMemoryConfig,
    /// `user_id`.
    pub user_id: &'a str,
    /// `scope_id`.
    pub scope_id: &'a str,
    /// `session_id`.
    pub session_id: &'a str,
    /// `timestamp` — `None` means "now", decided by the engine
    /// (long_term_memory.py:563-564).
    pub timestamp: Option<DateTime<Utc>>,
    /// `gen_mem` — whether to run memory generation.
    pub gen_mem: bool,
    /// `gen_mem_with_history_msg_num`.
    pub gen_mem_with_history_msg_num: i64,
}

/// The two search calls (long_term_memory.py:965-971, 1068-1075), whose
/// parameter lists are identical.
pub struct MemorySearchRequest<'a> {
    /// `query`.
    pub query: &'a str,
    /// `num` (the component's `top_k`).
    pub num: i64,
    /// `user_id`.
    pub user_id: &'a str,
    /// `scope_id`.
    pub scope_id: &'a str,
    /// `threshold`.
    pub threshold: f64,
}

/// The upstream `memory` package as the two resource components use it.
///
/// Implemented by the caller (and by this port's test doubles); the components
/// never reach a `memory` module.
#[async_trait]
pub trait LongTermMemory: Send + Sync {
    /// Python `add_messages` (long_term_memory.py:551) — the result is
    /// discarded upstream (divergence 2).
    async fn add_messages(&self, request: AddMessagesRequest<'_>) -> Result<(), BaseError>;

    /// Python `search_user_mem` (long_term_memory.py:965) — fragment memories.
    async fn search_user_mem(
        &self,
        request: MemorySearchRequest<'_>,
    ) -> Result<Vec<MemResult>, BaseError>;

    /// Python `search_user_history_summary` (long_term_memory.py:1068) —
    /// summary memories.
    async fn search_user_history_summary(
        &self,
        request: MemorySearchRequest<'_>,
    ) -> Result<Vec<MemResult>, BaseError>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn memory_type_serialises_snake_case() {
        // memory_unit.py:9-15 — the `.value` spellings.
        assert_eq!(
            serde_json::to_value(MemoryType::UserProfile).unwrap(),
            json!("user_profile")
        );
        assert_eq!(
            serde_json::to_value(MemoryType::SemanticMemory).unwrap(),
            json!("semantic_memory")
        );
        assert_eq!(
            serde_json::to_value(MemoryType::EpisodicMemory).unwrap(),
            json!("episodic_memory")
        );
        assert_eq!(
            serde_json::to_value(MemoryType::Variable).unwrap(),
            json!("variable")
        );
        assert_eq!(
            serde_json::to_value(MemoryType::Summary).unwrap(),
            json!("summary")
        );
        assert_eq!(
            serde_json::to_value(MemoryType::Unknown).unwrap(),
            json!("unknown")
        );
        assert_eq!(MemoryType::default(), MemoryType::UserProfile);
    }

    #[test]
    fn mem_info_defaults_match_the_pydantic_fields() {
        // long_term_memory.py:49-53 — every field has a default, so `{}` is
        // valid, and the emission keeps `timestamp: null` as `model_dump()`
        // does.
        let info: MemInfo = serde_json::from_value(json!({})).unwrap();
        assert_eq!(
            info,
            MemInfo {
                mem_id: String::new(),
                content: String::new(),
                type_: MemoryType::UserProfile,
                timestamp: None,
            }
        );
        assert_eq!(
            serde_json::to_value(&info).unwrap(),
            json!({"mem_id": "", "content": "", "type": "user_profile", "timestamp": null})
        );
    }

    #[test]
    fn mem_result_keeps_the_wire_shape() {
        // The shape `test_workflow_with_memory.py:75-82` builds, read back the
        // way the test reads it (`["mem_info"]["mem_id"]`).
        let result = MemResult {
            mem_info: Some(MemInfo {
                mem_id: "mem_1".to_string(),
                content: "Test memory".to_string(),
                type_: MemoryType::UserProfile,
                timestamp: None,
            }),
            score: 0.85,
        };
        let value = serde_json::to_value(&result).unwrap();
        assert_eq!(value["mem_info"]["mem_id"], json!("mem_1"));
        assert_eq!(value["score"], json!(0.85));
        let back: MemResult = serde_json::from_value(value).unwrap();
        assert_eq!(back, result);
        // `mem_info=None` is `Field(default=None)` upstream (divergence note in
        // the struct docs).
        let empty: MemResult = serde_json::from_value(json!({})).unwrap();
        assert_eq!(empty, MemResult::default());
    }

    #[test]
    fn agent_memory_config_defaults_are_all_enabled() {
        // memory/config/config.py:49-55.
        let config = AgentMemoryConfig::default();
        assert!(config.mem_variables.is_empty());
        assert!(config.enable_long_term_mem);
        assert!(config.enable_user_profile);
        assert!(config.enable_semantic_memory);
        assert!(config.enable_episodic_memory);
        assert!(config.enable_summary_memory);
        // Deserialising an empty object yields the same (every field defaulted).
        let decoded: AgentMemoryConfig = serde_json::from_value(json!({})).unwrap();
        assert_eq!(decoded, config);
    }
}
