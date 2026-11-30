//! **E — the long-term memory engine** (`openjiuwen/core/memory/long_term_memory.py`
//! and the package directories it drives).
//!
//! One of the three parallel memory engines (D13), alongside `memory::lite` (L)
//! and `memory::graph` (G). The three are independent: nothing wires them
//! together, and E is the one with production consumers inside this crate — the
//! workflow `memory_write_comp` / `memory_retrieval_comp`, through the shared
//! contract at [`crate::memory::long_term_memory_contract`].
//!
//! Upstream spreads E across the `memory/` package root (`long_term_memory.py`)
//! plus `config/`, `codec/`, `common/`, `manage/`, `process/` and `prompts/`;
//! the port gathers all of it under this module (§4, D13), leaving the
//! module-level contract faces (`long_term_memory_contract`, `memory_events`,
//! `storage`) up in [`crate::memory`] because E, G and L share them.
//!
//! # Where the file mapping stands
//!
//! This file is the engine body — the last piece of E. Everything it drives
//! landed before it:
//!
//! ```text
//! mod.rs                        ← long_term_memory.py (1585): the engine body,
//!                                  singleton facade de-globalised (D6)   [Y12]
//! config.rs                     ← config/config.py (engine config types)  [Y04]
//!
//! codec/aes_storage_codec.rs     ← codec/aes_storage_codec.py             [Y05]
//! common/memory_naming.rs        ← common/base.py                         [Y05]
//! common/distributed_lock.rs     ← common/distributed_lock.py             [Y05]
//! common/kv_prefix_registry.rs   ← common/kv_prefix_registry.py           [Y05]
//! manage/mem_model/memory_unit.rs        ← memory_unit.py                 [Y06]
//! manage/mem_model/data_id_manager.rs    ← data_id_manager.py             [Y06]
//! manage/mem_model/message_manager.rs    ← message_manager.py             [Y06]
//! manage/mem_model/db_model.rs           ← db_model.py                    [Y06]
//! manage/index/{base_memory_manager,fragment_memory_manager,summary_manager,
//!               variable_manager,write_manager}.rs
//! manage/search/search_manager.rs
//! manage/update/mem_update_checker.rs
//! manage/mem_model/{sql_db_store,sql_message_store,user_mem_store,
//!                   semantic_store,scope_user_mapping_manager}.rs
//! manage/mem_model/memory_meta_manager.rs   ← retained from migration/ (D11)
//! process/extract/{generation,memory_analyzer,long_term_memory_extractor,
//!                  extract_params}.rs
//! prompts/prompt_applier.rs       ← prompt_applier.py                     [Y07]
//! ```
//!
//! # Divergences (documented)
//!
//! 1. **No singleton, and no class hierarchy.** Upstream is
//!    `class LongTermMemory(metaclass=Singleton)`; the port is an ordinary
//!    struct its owner constructs (D6, §5.2). Everything the metaclass bought —
//!    one process-wide instance the retrieval components could reach — is sold
//!    by the injected contract trait instead
//!    ([`crate::memory::long_term_memory_contract::LongTermMemory`]), which is
//!    the only `memory` surface the components see. The two names collide, so
//!    the contract is imported aliased below.
//! 2. **`register_plugin` becomes `set_memory_index`.** Upstream instantiates a
//!    caller-supplied class through reflection — `cls(**params)` (`:139`) — and
//!    uses it as the index unless one is already set. Rust has no class
//!    reflection, so the index is *injected*: the caller builds its
//!    `Arc<dyn BaseMemoryIndex>` and the engine never learns its type. The one
//!    in-tree caller of `register_plugin` is `register_store`'s
//!    auto-registration of `SimpleMemoryIndex` (divergence 3).
//! 3. **`vector_store` is not a parameter.** Upstream's two `vector_store` uses
//!    are the auto-registered `SimpleMemoryIndex` (`:187-193`) and the
//!    vector-store migrations (`:205-210`); the index is injected here
//!    (divergence 2) and the migrations are dropped (D11), so the store has no
//!    reader left. The engine still takes an `embedding_model`, because
//!    `_apply_scope_embedding` hands it to the index (`:1408`).
//! 4. **The `isinstance` guards on `register_store` are unrepresentable.** The
//!    four `isinstance(store, BaseXStore)` checks (`:159-180`) and the
//!    "kv store cannot be None" one (`:153-158`) all test a property Rust's
//!    type system enforces: the parameters are typed, and `kv_store` is not an
//!    `Option`. The messages survive in spirit — a wrong store cannot be passed
//!    in the first place.
//! 5. **Migrations are dropped (D11).** `_run_migration` (`:1560`) and its four
//!    callers (`:195-216`) drove `memory/migration/**`, deleted with the rest
//!    of that package. `register_store` therefore installs the stores and
//!    nothing else. The one retained migration file, `memory_meta_manager.rs`,
//!    has its own consumer in `manage/`.
//! 6. **The internal `SqlMessageStore` is built in `set_config`, not
//!    `register_store`.** Upstream constructs it without a key (`:198-201`) and
//!    `set_config` fills the field in afterwards (`:316-318`); the port's
//!    [`SqlMessageStore::new`] takes the key at construction, and the key
//!    arrives with the config — so the store is created where the key is
//!    known. `register_store` still calls `set_config` before returning, so
//!    the engine looks the same from outside.
//! 7. **The caches are behind a lock.** `_scope_config` and `_scope_embedding`
//!    (`:90`, `:107`) are mutated by read paths (`_get_scope_config`,
//!    `_get_scope_embedding_model`) that the port cannot make `&mut self` —
//!    the contract trait takes `&self`. Interior mutability keeps the two
//!    caches internal; the values are cloned out before any `.await`, so the
//!    guard is never held across a suspension point.
//! 8. **The distributed lock is built per call, and its store is required.**
//!    Upstream writes `DistributedLock(self.kv_store, …)` at five sites; the
//!    port does the same, with [`LongTermMemory::kv_store`] answering
//!    `MEMORY_REGISTER_STORE_EXECUTION_ERROR` for a store that was never
//!    registered where upstream would raise an `AttributeError` on `None`.
//! 9. **The entry points are `&self` and take the port's request structs.** The
//!    contract trait (divergence 1) fixes the three it declares; the rest use
//!    [`UserMemPageRequest`] / [`RecentMessagesRequest`] / [`UpdateMemRequest`]
//!    where upstream passes four or more arguments (§5.1's convention), and
//!    positional arguments otherwise.
//! 10. **The event sink replaces the decorator.** Upstream marks six methods
//!     with `@_fw.emit_before(…)` and triggers `MEMORY_SEARCH_FINISHED`
//!     explicitly after each search (`:1016`, `:1131`); the port emits through
//!     an injected [`MemoryEventSink`] at the same seven points (D6,
//!     `memory_events.rs`). The payload is a JSON map of the arguments
//!     upstream's decorator forwarded.
//! 11. **`_check_messages` and `_get_history_messages` copy instead of
//!     truncating in place.** Upstream does `msg.content = msg.content[:N]` on
//!     the caller's own message objects (`:1491`, `:1536`), so a caller
//!     observes its batch mutated after `add_messages`. The port answers new
//!     `Vec<BaseMessage>`s and leaves the input alone. Truncation counts
//!     `char`s, as Python counts code points; a non-text content is passed
//!     through rather than raising (`TypeError` upstream).
//! 12. **`_validate_id` is a pure predicate; the callers raise.** Upstream logs
//!     inside the helper and answers `bool` (`:1544-1573`); the port keeps the
//!     predicate ([`LongTermMemory::validate_id`]) and puts the log line plus
//!     the status-code-specific error at the call site, where the
//!     `memory_type` parameter differs.
//! 13. **The `get_variables` name shapes are an enum.** Upstream's
//!     `names: list[str] | str | None` plus its trailing "names must be
//!     str | list[str] | None" error (`:920-925`) collapse into
//!     [`VariableNames`]; the unreachable error arm is gone.
//! 14. **Search results are read leniently.** Upstream indexes `item["id"]` and
//!     `item["mem"]` directly (`:1013`, `:1128`) and catches the resulting
//!     `KeyError`/`AttributeError`/`ValueError` into a
//!     `MEMORY_GET_MEMORY_EXECUTION_ERROR`; the port reads the same keys with a
//!     fallback and folds every failure into one `BaseError` at the
//!     `search_manager` call, the split `generation.rs` records for its own
//!     lenient reads. `SearchManager::search`'s `None` — unreachable, per its
//!     own contract — is read as an empty list where upstream's `sorted(None)`
//!     would raise into the same wrapper.
//! 15. **The scope embedding model is built through an injected factory.**
//!     Upstream hardcodes `APIEmbedding(config=…)` (`:1440`); `APIEmbedding` is
//!     the retrieval layer, out of `memory`'s reach, and `Embedding` is
//!     already a mirrored face (§3.2 face 4). A caller that wants scope
//!     embeddings installs a [`ScopeEmbeddingFactory`]; with none installed the
//!     lookup answers `None` — upstream's `except` arm, which ends in the same
//!     "No embedding model available" log.
//! 16. **An unset embedding model is left alone, not cleared.**
//!     `_apply_scope_embedding` passes `self._base_embed` — possibly `None` —
//!     to the index (`:1404-1407`); the port's face takes a non-optional
//!     `Arc<dyn Embedding>`, so when neither the scope nor the engine
//!     has a model the index keeps whatever it had. The difference is visible
//!     only when a scope with a configured embedding is followed by one with
//!     none while the engine itself has no model.
//! 17. **`info`/`debug` tracing is dropped; every `warning`/`error` is kept.**
//!     The three `debug` branches of `_get_scope_llm`'s `elif` chain (`:1465`,
//!     `:1471`) are the one place the port cannot keep an observable trace of
//!     having passed through.
//! 18. **A missing manager is one error shape.** Upstream guards
//!     `search_manager` / `write_manager` / `variable_manager` with `if not …:
//!     raise` in most entry points and lets `user_mem_total_num` /
//!     `get_message_by_id` reach an `AttributeError` in others; the port uses
//!     the same guard everywhere, so an unconfigured engine reports
//!     `MEMORY_*_EXECUTION_ERROR` consistently.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::common::exception::{BaseError, StatusCode, StatusCodeTemplate};
pub use crate::memory::long_term::codec::aes_storage_codec::AesStorageCodec;
pub use crate::memory::long_term::common::distributed_lock::DistributedLock;
use crate::memory::long_term::common::kv_prefix_registry::KvPrefixRegistry;
pub use crate::memory::long_term::config::{MemoryEngineConfig, MemoryScopeConfig};
use crate::memory::long_term::manage::index::base_memory_manager::{
    AddMemoriesRequest, MemoryManager,
};
pub use crate::memory::long_term::manage::index::fragment_memory_manager::FragmentMemoryManager;
pub use crate::memory::long_term::manage::index::summary_manager::SummaryManager;
pub use crate::memory::long_term::manage::index::variable_manager::VariableManager;
pub use crate::memory::long_term::manage::index::write_manager::WriteManager;
pub use crate::memory::long_term::manage::mem_model::data_id_manager::DataIdManager;
pub use crate::memory::long_term::manage::mem_model::db_model::create_tables;
pub use crate::memory::long_term::manage::mem_model::memory_unit::{
    BaseMemoryUnit, FragmentMemoryUnit, SummaryUnit, VariableUnit,
};
use crate::memory::long_term::manage::mem_model::message_manager::MessageAddRequest;
pub use crate::memory::long_term::manage::mem_model::message_manager::MessageManager;
pub use crate::memory::long_term::manage::mem_model::scope_user_mapping_manager::{
    KvScopeUserMappingManager, ScopeUserMappingManager,
};
pub use crate::memory::long_term::manage::mem_model::sql_db_store::SqlDbStore;
pub use crate::memory::long_term::manage::mem_model::sql_message_store::SqlMessageStore;
pub use crate::memory::long_term::manage::search::search_manager::{SearchManager, SearchParams};
use crate::memory::long_term::process::extract::generation::GenAllMemoryRequest;
pub use crate::memory::long_term::process::extract::generation::Generator;
pub use crate::memory::long_term::prompts::prompt_applier::PromptApplier;
// 注：`MemoryType` 不再从本行私有导入——下方 `pub use …::memory_unit::MemoryType;` 转出的
// 就是**同一个项**（`memory_unit.rs` 对契约的 `pub use`），故同名解析不变。
use crate::memory::long_term_memory_contract::{
    AddMessagesRequest, LongTermMemory as LongTermMemoryContract, MemInfo, MemResult,
    MemorySearchRequest,
};
pub use crate::memory::memory_events::{MemoryEvent, MemoryEventPayload, MemoryEventSink};
use crate::models::message::BaseMessage;
use crate::models::model::Model;
use crate::models::model_request_config::{ModelClientConfig, ModelRequestConfig};
use crate::store::db::BaseDbStore;
use crate::store::embedding::{Embedding, EmbeddingConfig};
use crate::store::index::{BaseMemoryIndex, MemoryDoc, MemoryIndexListRequest, StorageCodec};
use crate::store::kv::value::RedisValue;
use crate::store::kv::BaseKVStore;
use crate::store::message::BaseMessageStore;

// —— 2026-10-11（C12 门面收窄）：六个内层子模块转 `pub(crate)`，**组内平铺** ——
//    对外只走下方 `pub use` 清单（按清单文档 §3.2 ⑤ 表的 Python 消费项）；
//    引擎自身定义在本文件顶层的项（`LongTermMemory` / `AddMemResult` /
//    `UserMemPageRequest` / `RecentMessagesRequest` / `UpdateMemRequest` /
//    `VariableNames` / `ScopeEmbeddingFactory` / `SCOPE_CONFIG_KEY`）本就在组根，
//    不受影响。crate 内深路径（`crate::memory::long_term::manage::…` 等）不变。
pub(crate) mod codec;
pub(crate) mod common;
pub(crate) mod config;
/// K-V 规则快链路（2026-11-25 起对外开放）：词典 schema、规则抽取、
/// 指令门控、召回融合改写与快链路 trait，供各语言绑定复用。
pub mod fastpath;
/// 宿主存储适配（2026-11-13 起对外开放）：跨 crate 的 FFI 消费面
/// （`HostMemoryStorage` 契约 / `HostKvStore` / `HostMessageStore` /
/// `with_host_storage`），供 jni-memory 桥接宿主 SQLite。
pub mod host_storage;
pub(crate) mod manage;
pub(crate) mod process;
pub(crate) mod prompts;

// —— 组内平铺（Python 消费面：`openjiuwen.core.memory.long_term.*`） ——
//
// 一处**落点更正**：清单文档 §3.2 ⑤ 表把 `EpisodeType` / `AddMemStrategy` /
// `SearchConfig` / `default_strategy` 记在 `memory::long_term::config`，
// 实测这四个定义在 `memory::graph::config`（图谱引擎的取数策略）⇒ 平铺落在
// `memory::graph` 组（见 `graph/mod.rs`），本组不给对外名。
pub use common::memory_naming::parse_memtype_from_idx_name;
pub use config::AgentMemoryConfig;
pub use fastpath::fuse as fuse_query;
pub use fastpath::{FastPathConfig, KvDictionary, KvEntry, MemoryWriteFastPath};
pub use manage::mem_model::memory_unit::{MemoryType, OperationType, SupportMemoryType};
pub use manage::update::mem_update_checker::{MemUpdateChecker, MemoryStatus};
pub use process::extract::extract_params::{ExtractMemoryParams, MemoryOperationParams};
pub use process::extract::long_term_memory_extractor::LongTermMemoryExtractor;
pub use process::extract::memory_analyzer::{MemoryAnalyzer, VariableResult};

// ---- LongTermMemory's class constants (`:80-81`) ----

/// `LongTermMemory.SCOPE_CONFIG_KEY` (`:81`) — the KV prefix the per-scope
/// configs live under.
pub const SCOPE_CONFIG_KEY: &str = "memory_scope_config";

/// The scope-embedding seam (divergence 15): given a scope's
/// [`EmbeddingConfig`], build the backend — `APIEmbedding(config=…)`'s
/// counterpart.
pub type ScopeEmbeddingFactory =
    Arc<dyn Fn(&EmbeddingConfig) -> Result<Arc<dyn Embedding>, BaseError> + Send + Sync>;

// ---- AddMemResult (`:61-66`) ----

/// Python `AddMemResult` (`:61`) — the five lists `add_messages` answers.
///
/// The contract trait cannot carry it (it returns `()`,
/// `long_term_memory_contract.rs` divergence 2), so it lives here and
/// [`LongTermMemory::add_messages_full`] is the method that answers it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AddMemResult {
    /// `variables` — the extracted user variables.
    #[serde(default)]
    pub variables: Vec<VariableUnit>,
    /// `user_profile` — the fragments extracted as user-profile memories.
    #[serde(default)]
    pub user_profile: Vec<FragmentMemoryUnit>,
    /// `semantic_memory` — the fragments extracted as semantic memories.
    #[serde(default)]
    pub semantic_memory: Vec<FragmentMemoryUnit>,
    /// `episodic_memory` — the fragments extracted as episodic memories.
    #[serde(default)]
    pub episodic_memory: Vec<FragmentMemoryUnit>,
    /// `summary` — the conversation summaries.
    #[serde(default)]
    pub summary: Vec<SummaryUnit>,
}

// ---- the request structs (§5.1's four-argument rule, divergence 9) ----

/// `get_user_mem_by_page` (`:1226-1234`) — the five arguments, one of them the
/// `MemoryType` this port spells as a parameter instead of the `UNKNOWN`
/// sentinel.
pub struct UserMemPageRequest<'a> {
    /// `user_id`.
    pub user_id: &'a str,
    /// `scope_id`.
    pub scope_id: &'a str,
    /// `page_size`, default `10` upstream.
    pub page_size: i64,
    /// `page_idx`, default `1` upstream (1-based).
    pub page_idx: i64,
    /// `memory_type`, default `UNKNOWN` — `UNKNOWN` means "no filter".
    pub memory_type: MemoryType,
}

/// `get_recent_messages` (`:698-703`) — `num` included.
pub struct RecentMessagesRequest<'a> {
    /// `user_id`.
    pub user_id: &'a str,
    /// `scope_id`.
    pub scope_id: &'a str,
    /// `session_id`.
    pub session_id: &'a str,
    /// `num`, default `10` upstream.
    pub num: i64,
}

/// `update_mem_by_id` (`:836-841`) — the four arguments, two of them strings
/// the wire order would not distinguish.
pub struct UpdateMemRequest<'a> {
    /// `mem_id`.
    pub mem_id: &'a str,
    /// `memory` — the new content.
    pub memory: &'a str,
    /// `user_id`.
    pub user_id: &'a str,
    /// `scope_id`.
    pub scope_id: &'a str,
}

/// `get_variables`'s three name shapes (`:875-880`, divergence 13).
pub enum VariableNames<'a> {
    /// `None` — every variable of the scope.
    All,
    /// A single name.
    One(&'a str),
    /// Several names.
    Many(&'a [String]),
}

// ---- the scope-user-mapping adapter ----

/// The two mapping backends behind one call shape (`:288-304`).
///
/// Upstream assigns either manager to the same attribute and calls it through
/// duck typing; the two answer different row shapes (`Vec<DbRow>` against
/// `Vec<Value>`), so the port names the union and reads `user_id` out of each.
enum ScopeUserMapping {
    /// The SQL form, when a database store was registered (`:291-292`).
    Sql(ScopeUserMappingManager),
    /// The KV form, otherwise (`:293-298`).
    Kv(KvScopeUserMappingManager),
}

impl ScopeUserMapping {
    /// `self.scope_user_mapping_manager.add(…)` (`:605`).
    async fn add(&self, user_id: &str, scope_id: &str) -> Result<(), BaseError> {
        match self {
            Self::Sql(manager) => manager.add(user_id, scope_id).await,
            Self::Kv(manager) => manager.add(user_id, scope_id).await,
        }
    }

    /// `get_by_scope_id` (`:475`) — the scope's user ids.
    async fn user_ids(&self, scope_id: &str) -> Result<Vec<String>, BaseError> {
        match self {
            Self::Sql(manager) => Ok(manager
                .get_by_scope_id(scope_id)
                .await?
                .unwrap_or_default()
                .iter()
                .map(|row| row.get_text("user_id").unwrap_or_default().to_string())
                .collect()),
            Self::Kv(manager) => Ok(manager
                .get_by_scope_id(scope_id)
                .await?
                .unwrap_or_default()
                .iter()
                .filter_map(|row| row.get("user_id").and_then(Value::as_str))
                .map(str::to_string)
                .collect()),
        }
    }

    /// `delete_by_scope_id` (`:497`).
    async fn delete_by_scope_id(&self, scope_id: &str) -> Result<bool, BaseError> {
        match self {
            Self::Sql(manager) => manager.delete_by_scope_id(scope_id).await,
            Self::Kv(manager) => manager.delete_by_scope_id(scope_id).await,
        }
    }
}

// ---- the scope-LLM view ----

/// The model [`LongTermMemory::get_scope_llm`] answers with.
///
/// Upstream returns either a freshly built `Model` or the cached
/// `self._base_llm`; [`Model`] is not `Clone` (`client: Box<dyn
/// BaseModelClient>`), so the port names the two cases and hands out a
/// reference either way.
enum ScopeLlm<'a> {
    /// Built from a scope or system config on this call.
    Owned(Model),
    /// The engine's cached default.
    Shared(&'a Model),
}

impl ScopeLlm<'_> {
    /// The model behind either arm.
    fn as_model(&self) -> &Model {
        match self {
            Self::Owned(model) => model,
            Self::Shared(model) => model,
        }
    }
}

// ---- LongTermMemory (`:69`) ----

/// Python `LongTermMemory` (`:69`) — the engine (divergence 1).
pub struct LongTermMemory {
    /// `self._sys_mem_config` (`:86`).
    sys_mem_config: Option<MemoryEngineConfig>,
    /// `self._scope_config` (`:87`) — the encrypted configs, keyed by scope
    /// (divergence 7).
    scope_config: Mutex<HashMap<String, MemoryScopeConfig>>,
    /// `self.kv_store` (`:89`).
    kv_store: Option<Arc<dyn BaseKVStore>>,
    /// `self.db_store` (`:91`).
    db_store: Option<Arc<dyn BaseDbStore>>,
    /// `self.message_store` (`:92`).
    message_store: Option<Arc<dyn BaseMessageStore>>,
    /// `self.memory_index` (`:94`) — injected (divergence 2).
    memory_index: Option<Arc<dyn BaseMemoryIndex>>,
    /// `self._storage_codec` (`:95`).
    storage_codec: Option<Arc<dyn StorageCodec>>,
    /// The prefix registry the managers register with — upstream's module-level
    /// singleton (`common/kv_prefix_registry.py`), owned here instead (D6).
    kv_prefix_registry: KvPrefixRegistry,
    /// `self.scope_user_mapping_manager` (`:97`) — either backend
    /// ([`ScopeUserMapping`]).
    scope_user_mapping_manager: Option<ScopeUserMapping>,
    /// `self.message_manager` (`:98`).
    message_manager: Option<Arc<MessageManager>>,
    /// `self.fragment_memory_manager` (`:99`).
    fragment_memory_manager: Option<Arc<FragmentMemoryManager>>,
    /// `self.variable_manager` (`:100`).
    variable_manager: Option<Arc<VariableManager>>,
    /// `self.write_manager` (`:101`).
    write_manager: Option<Arc<WriteManager>>,
    /// `self.summary_manager` (`:102`).
    summary_manager: Option<Arc<SummaryManager>>,
    /// `self.search_manager` (`:103`).
    search_manager: Option<Arc<SearchManager>>,
    /// `self.generator` (`:104`).
    generator: Option<Arc<Generator>>,
    /// `self.fragment_type` (`:105`) — the three fragment memory types.
    fragment_type: Vec<String>,
    /// `self._base_llm` (`:107`).
    base_llm: Option<Model>,
    /// `self._base_embed` (`:109`).
    base_embed: Option<Arc<dyn Embedding>>,
    /// `self._scope_embedding` (`:111`) — the per-scope models (divergence 7).
    scope_embedding: Mutex<HashMap<String, Arc<dyn Embedding>>>,
    /// The port's seam for `APIEmbedding` (divergence 15).
    scope_embedding_factory: Option<ScopeEmbeddingFactory>,
    /// The injected event sink (divergence 10).
    event_sink: Option<Arc<dyn MemoryEventSink>>,
    /// Upstream's `PromptApplier()` singleton (D6) — held so the generator gets
    /// one applier per engine.
    prompt_applier: Arc<PromptApplier>,
}

/// 用于构建完整配置的 [`LongTermMemory`]，且不依赖特定后端。
///
/// KV 存储和记忆索引为必需项。必须通过 [`model`](Self::model) 提供模型，
/// 或在 [`MemoryEngineConfig`] 中同时配置模型请求和客户端配置。数据库、
/// embedding 和消息存储均为可选项，可根据启用的功能按需提供。
#[derive(Default)]
pub struct LongTermMemoryBuilder {
    kv_store: Option<Arc<dyn BaseKVStore>>,
    db_store: Option<Arc<dyn BaseDbStore>>,
    embedding: Option<Arc<dyn Embedding>>,
    message_store: Option<Arc<dyn BaseMessageStore>>,
    memory_index: Option<Arc<dyn BaseMemoryIndex>>,
    model: Option<Model>,
    config: Option<MemoryEngineConfig>,
}

impl LongTermMemoryBuilder {
    /// 设置引擎使用的键值存储。通常也会将同一个存储传给 [`SimpleMemoryIndex`]，
    /// 使引擎和索引共享持久化的记忆数据。
    pub fn kv_store(mut self, store: Arc<dyn BaseKVStore>) -> Self {
        self.kv_store = Some(store);
        self
    }

    /// 设置记忆文档索引实现。
    pub fn memory_index(mut self, index: Arc<dyn BaseMemoryIndex>) -> Self {
        self.memory_index = Some(index);
        self
    }

    /// 设置默认大语言模型。若未设置，builder 会使用 [`MemoryEngineConfig`] 中
    /// 完整的默认模型请求与客户端配置创建模型。
    pub fn model(mut self, model: Model) -> Self {
        self.model = Some(model);
        self
    }

    /// 设置默认 embedding 实现。执行记忆操作时，仍可由 scope 专属的 embedding
    /// 配置覆盖此默认值。
    pub fn embedding(mut self, embedding: Arc<dyn Embedding>) -> Self {
        self.embedding = Some(embedding);
        self
    }

    /// 设置可选的 SQL 数据库后端。若省略，则 scope 与用户的映射信息存储在已注册的
    /// 键值存储中。
    pub fn db_store(mut self, store: Arc<dyn BaseDbStore>) -> Self {
        self.db_store = Some(store);
        self
    }

    /// 设置可选的消息历史后端。若省略但已提供数据库后端，引擎会创建内置 SQL 消息存储。
    pub fn message_store(mut self, store: Arc<dyn BaseMessageStore>) -> Self {
        self.message_store = Some(store);
        self
    }

    /// 设置引擎级记忆配置。
    pub fn config(mut self, config: MemoryEngineConfig) -> Self {
        self.config = Some(config);
        self
    }

    /// 校验必需依赖、注册所提供的后端，并返回可直接使用的记忆引擎。
    ///
    /// # Errors
    /// 缺少 KV 存储、记忆索引或模型，配置无效，或存储初始化失败时返回错误。
    pub async fn build(self) -> Result<LongTermMemory, BaseError> {
        let kv_store = self
            .kv_store
            .ok_or_else(|| config_error("kv_store", "kv_store is required"))?;
        let memory_index = self
            .memory_index
            .ok_or_else(|| config_error("memory_index", "memory_index is required"))?;
        let config = self.config.unwrap_or_default();
        let has_configured_model =
            config.default_model_cfg.is_some() && config.default_model_client_cfg.is_some();
        if self.model.is_none() && !has_configured_model {
            return Err(config_error(
                "model",
                "a model is required; supply .model(...) or configure both default_model_cfg and default_model_client_cfg",
            ));
        }

        let mut memory = LongTermMemory::new();
        memory.set_memory_index(Arc::clone(&memory_index));
        memory
            .register_store_with_config(
                kv_store,
                self.db_store,
                self.embedding,
                self.message_store,
                config,
            )
            .await?;

        if let Some(model) = self.model {
            memory.set_base_llm(model);
        }

        // `register_store` 会保留引擎默认 embedding，供各 scope 选择使用。
        // 此处也将其设置到索引中，使调用方可以立即直接使用或从 KV 恢复该索引。
        if let Some(embedding) = &memory.base_embed {
            memory_index.set_embedding_model(Arc::clone(embedding));
        }

        Ok(memory)
    }
}

impl Default for LongTermMemory {
    fn default() -> Self {
        Self::new()
    }
}

impl LongTermMemory {
    /// 创建与后端无关的 builder，用于构造可直接使用的记忆引擎。
    pub fn builder() -> LongTermMemoryBuilder {
        LongTermMemoryBuilder::default()
    }

    /// The `__init__` product (`:83-112`) — an engine with nothing registered.
    pub fn new() -> Self {
        Self {
            sys_mem_config: None,
            scope_config: Mutex::new(HashMap::new()),
            kv_store: None,
            db_store: None,
            message_store: None,
            memory_index: None,
            storage_codec: None,
            kv_prefix_registry: KvPrefixRegistry::new(),
            scope_user_mapping_manager: None,
            message_manager: None,
            fragment_memory_manager: None,
            variable_manager: None,
            write_manager: None,
            summary_manager: None,
            search_manager: None,
            generator: None,
            fragment_type: Vec::new(),
            base_llm: None,
            base_embed: None,
            scope_embedding: Mutex::new(HashMap::new()),
            scope_embedding_factory: None,
            event_sink: None,
            prompt_applier: Arc::new(PromptApplier::new()),
        }
    }

    /// Build a usable local memory engine without assembling private storage
    /// implementation types. Requires the `store-sqlite` feature.
    ///
    /// Variables, messages and memory payloads are stored in the SQLite file
    /// (`":memory:"` creates an isolated temporary database). Semantic search
    /// uses the supplied embedding model and the existing in-memory vector
    /// backend. Since that backend is process-local, startup rehydrates its
    /// vectors from the durable SQLite/KV payloads before returning the engine.
    #[cfg(feature = "store-sqlite")]
    pub async fn with_sqlite_store(
        path: &str,
        llm: Model,
        embedding: Arc<dyn Embedding>,
    ) -> Result<Self, BaseError> {
        Self::with_sqlite_store_inner(path, llm, Some(embedding)).await
    }

    /// Build a SQLite-backed engine for variable/message memory only.
    ///
    /// This mode deliberately does not construct an embedding client or
    /// rehydrate the process-local vector index.  Variable extraction and
    /// message persistence still use the same SQLite/KV stores, while semantic
    /// searches return an empty result and therefore never issue an embedding
    /// HTTP request.
    #[cfg(feature = "store-sqlite")]
    pub async fn with_sqlite_store_without_embedding(
        path: &str,
        llm: Model,
    ) -> Result<Self, BaseError> {
        Self::with_sqlite_store_inner(path, llm, None).await
    }

    #[cfg(feature = "store-sqlite")]
    async fn with_sqlite_store_inner(
        path: &str,
        llm: Model,
        embedding: Option<Arc<dyn Embedding>>,
    ) -> Result<Self, BaseError> {
        Self::with_sqlite_store_inner_with_config(
            path,
            llm,
            embedding,
            MemoryEngineConfig::default(),
        )
        .await
    }

    /// 带 `MemoryEngineConfig` 的 SQLite 便捷构造（快链路等引擎级配置
    /// 的入口）；embedding 传 `None` 等价
    /// [`LongTermMemory::with_sqlite_store_without_embedding`]。
    ///
    /// # Errors
    /// 存储初始化失败或配置（含快链路词典）非法时返回错误。
    #[cfg(feature = "store-sqlite")]
    pub async fn with_sqlite_store_with_config(
        path: &str,
        llm: Model,
        embedding: Option<Arc<dyn Embedding>>,
        config: MemoryEngineConfig,
    ) -> Result<Self, BaseError> {
        Self::with_sqlite_store_inner_with_config(path, llm, embedding, config).await
    }

    #[cfg(feature = "store-sqlite")]
    async fn with_sqlite_store_inner_with_config(
        path: &str,
        llm: Model,
        embedding: Option<Arc<dyn Embedding>>,
        config: MemoryEngineConfig,
    ) -> Result<Self, BaseError> {
        use crate::store::db::sqlite::SqliteDbStore;
        use crate::store::index::SimpleMemoryIndex;
        use crate::store::kv::SqliteKVStore;
        use crate::store::vector::InMemoryVectorStore;

        let kv = Arc::new(
            SqliteKVStore::new(path).map_err(|error| store_error("kv store", error.to_string()))?,
        );
        let db = Arc::new(SqliteDbStore::open(path)?);
        let index = Arc::new(SimpleMemoryIndex::new(
            kv.clone(),
            Arc::new(InMemoryVectorStore::new()),
        ));
        let mut memory = Self::new();
        memory.set_memory_index(index.clone());
        memory
            .register_store_with_config(kv, Some(db), embedding.clone(), None, config)
            .await?;
        if let Some(embedding) = embedding {
            index.set_embedding_model(embedding);
            index.rehydrate_from_kv().await?;
        }
        memory.set_base_llm(llm);
        Ok(memory)
    }

    /// Install the prompt applier the generator uses (D6; upstream reaches a
    /// process-wide singleton).
    pub fn with_prompt_applier(mut self, prompt_applier: Arc<PromptApplier>) -> Self {
        self.prompt_applier = prompt_applier;
        self
    }

    /// Install the event sink (divergence 10).
    pub fn set_event_sink(&mut self, event_sink: Arc<dyn MemoryEventSink>) {
        self.event_sink = Some(event_sink);
    }

    /// Install the scope-embedding factory (divergence 15).
    pub fn set_scope_embedding_factory(&mut self, factory: ScopeEmbeddingFactory) {
        self.scope_embedding_factory = Some(factory);
    }

    /// Install the memory index — the port's replacement for `register_plugin`
    /// (divergence 2).
    pub fn set_memory_index(&mut self, memory_index: Arc<dyn BaseMemoryIndex>) {
        self.memory_index = Some(memory_index);
    }

    /// Install the engine's default model, the one `set_config` would have
    /// built from `default_model_cfg` / `default_model_client_cfg`.
    ///
    /// Upstream assigns the same field inside `set_config` (`:338-341`); the
    /// port also exposes the assignment so a caller — or a test — can supply an
    /// already-built model, the seam `register_plugin` was for.
    pub fn set_base_llm(&mut self, llm: Model) {
        self.base_llm = Some(llm);
    }

    /// `register_store` (`:142-216`) — install the stores and configure the
    /// engine.
    ///
    /// `vector_store` is not a parameter (divergence 3), the `isinstance`
    /// guards are unrepresentable (divergence 4), and the migrations are gone
    /// (divergence 5).
    pub async fn register_store(
        &mut self,
        kv_store: Arc<dyn BaseKVStore>,
        db_store: Option<Arc<dyn BaseDbStore>>,
        embedding_model: Option<Arc<dyn Embedding>>,
        message_store: Option<Arc<dyn BaseMessageStore>>,
    ) -> Result<(), BaseError> {
        self.register_store_with_config(
            kv_store,
            db_store,
            embedding_model,
            message_store,
            MemoryEngineConfig::default(),
        )
        .await
    }

    async fn register_store_with_config(
        &mut self,
        kv_store: Arc<dyn BaseKVStore>,
        db_store: Option<Arc<dyn BaseDbStore>>,
        embedding_model: Option<Arc<dyn Embedding>>,
        message_store: Option<Arc<dyn BaseMessageStore>>,
        config: MemoryEngineConfig,
    ) -> Result<(), BaseError> {
        self.kv_store = Some(kv_store);
        self.db_store = db_store;
        self.base_embed = embedding_model;
        self.message_store = message_store;

        // `if self.db_store: await create_tables(self.db_store)` (`:195-196`).
        if let Some(db_store) = &self.db_store {
            create_tables(db_store.as_ref()).await?;
        }

        // `self.set_config(MemoryEngineConfig())` (`:203`).
        self.set_config(config)
    }

    /// `migrate_between_indices` (`:218-264`) — copy every document from one
    /// index into another, in batches of `100`, leaving the source alone.
    ///
    /// Upstream returns `None` and its failures are exceptions; the port
    /// answers `Result`, and the closing `info` log is kept as `log::info!`.
    pub async fn migrate_between_indices(
        source_index: &dyn BaseMemoryIndex,
        target_index: &dyn BaseMemoryIndex,
    ) -> Result<(), BaseError> {
        let scopes = source_index.list_user_scopes().await?;

        for (user_id, scope_id) in &scopes {
            let user_id = user_id.as_str();
            let scope_id = scope_id.as_str();
            let mut offset: i64 = 0;
            let batch_size: i64 = 100;

            loop {
                let documents = source_index
                    .list_memories(MemoryIndexListRequest {
                        user_id,
                        scope_id,
                        offset,
                        limit: batch_size,
                        mem_types: None,
                    })
                    .await?;
                if documents.is_empty() {
                    break;
                }

                // `MemoryDoc(…, fields=doc.fields.copy())` (`:245-253`).
                let target_documents: Vec<MemoryDoc> = documents
                    .iter()
                    .map(|doc| MemoryDoc {
                        id: doc.id.clone(),
                        text: doc.text.clone(),
                        type_: doc.type_.clone(),
                        timestamp: doc.timestamp,
                        fields: doc.fields.clone(),
                    })
                    .collect();
                target_index
                    .add_memories(user_id, scope_id, &target_documents)
                    .await?;
                offset += batch_size;
            }
        }

        log::info!(
            "[memory] Cross-index migration completed, scope_count={}",
            scopes.len()
        );
        Ok(())
    }

    /// `set_config` (`:266-352`) — build every manager from the config.
    ///
    /// Upstream is synchronous and infallible; the port validates first
    /// ([`MemoryEngineConfig::validate`], `config.rs` divergence 1) and
    /// surfaces a model-client failure from the default config, where upstream
    /// would raise out of `Model(…)`.
    pub fn set_config(&mut self, config: MemoryEngineConfig) -> Result<(), BaseError> {
        // `if not self.kv_store: raise` / `if not self.memory_index: raise`
        // (`:271-282`).
        let Some(kv_store) = self.kv_store.clone() else {
            return Err(config_error(
                "system",
                "kv store must be registered before setting config",
            ));
        };
        let Some(memory_index) = self.memory_index.clone() else {
            return Err(config_error(
                "system",
                "memory_index must be provided (via set_memory_index or register_store)",
            ));
        };
        config.validate()?;
        // sys_mem_config 的落位推迟到全链路装配成功之后（见函数尾部）：
        // 此处持有 config 的唯一引用，避免整份配置（含快链路词典的
        // 深拷贝）在构造期多物化一份。

        // `codec = AesStorageCodec(config.crypto_key)` (`:284-288`).
        let codec: Arc<dyn StorageCodec> =
            Arc::new(AesStorageCodec::new(config.crypto_key.clone()));
        memory_index.set_storage_codec(Arc::clone(&codec));
        self.storage_codec = Some(codec);

        let data_id_generator = DataIdManager::new();

        // `scope_user_mapping_manager` (`:290-298`).
        let sql_db_store = self
            .db_store
            .clone()
            .map(|db_store| Arc::new(SqlDbStore::new(db_store)));
        self.scope_user_mapping_manager = Some(match sql_db_store {
            Some(sql_db_store) => ScopeUserMapping::Sql(ScopeUserMappingManager::new(sql_db_store)),
            None => {
                log::warn!(
                    "[memory] scope_user_mapping will use kv_store backend (db_store not provided)"
                );
                ScopeUserMapping::Kv(KvScopeUserMappingManager::new(
                    kv_store.clone(),
                    &self.kv_prefix_registry,
                ))
            }
        });

        // `if self.message_store: … self.message_manager = MessageManager(…)`
        // (`:300-306`), with the internal `SqlMessageStore` built here
        // (divergence 6).
        if self.message_store.is_none() {
            if let Some(db_store) = &self.db_store {
                let sql_db_store = Arc::new(SqlDbStore::new(Arc::clone(db_store)));
                self.message_store = Some(Arc::new(SqlMessageStore::new(
                    sql_db_store,
                    config.crypto_key.clone(),
                )));
            }
        }
        self.message_manager = self
            .message_store
            .clone()
            .map(|store| Arc::new(MessageManager::new(store)));

        // `fragment_memory_manager` / `summary_manager` / `variable_manager`
        // (`:307-321`).
        let fragment_memory_manager = Arc::new(FragmentMemoryManager::new(memory_index.clone()));
        let summary_manager = Arc::new(SummaryManager::new(memory_index.clone()));
        let variable_manager = Arc::new(VariableManager::new(
            kv_store.clone(),
            config.crypto_key.clone(),
            &self.kv_prefix_registry,
        ));
        self.fragment_memory_manager = Some(fragment_memory_manager.clone());
        self.summary_manager = Some(summary_manager.clone());
        self.variable_manager = Some(variable_manager.clone());

        // `managers = {…}` (`:322-328`).
        let mut managers: BTreeMap<String, Arc<dyn MemoryManager>> = BTreeMap::new();
        let fragment_manager: Arc<dyn MemoryManager> = fragment_memory_manager.clone();
        for name in [
            MemoryType::UserProfile.as_str(),
            MemoryType::EpisodicMemory.as_str(),
            MemoryType::SemanticMemory.as_str(),
        ] {
            managers.insert(name.to_string(), Arc::clone(&fragment_manager));
        }
        let variable_manager_key: Arc<dyn MemoryManager> = variable_manager.clone();
        managers.insert(
            MemoryType::Variable.as_str().to_string(),
            variable_manager_key,
        );
        let summary_manager_key: Arc<dyn MemoryManager> = summary_manager.clone();
        managers.insert(
            MemoryType::Summary.as_str().to_string(),
            summary_manager_key,
        );

        // `self.fragment_type = […]` (`:329-330`).
        self.fragment_type = vec![
            MemoryType::UserProfile.as_str().to_string(),
            MemoryType::EpisodicMemory.as_str().to_string(),
            MemoryType::SemanticMemory.as_str().to_string(),
        ];

        // `write_manager` / `search_manager` / `generator` (`:331-338`).
        self.write_manager = Some(Arc::new(WriteManager::new(
            managers.clone(),
            memory_index.clone(),
        )));
        let search_manager = Arc::new(
            SearchManager::new(managers, memory_index).with_typed_managers(
                Some(fragment_memory_manager),
                Some(summary_manager),
                Some(variable_manager),
            ),
        );
        self.search_manager = Some(search_manager.clone());
        // 快链路装配：任一开关开启即按配置构造（词典缺失等配置错误
        // 在此 fail-fast）；全关或未配置时不装配，行为与历史版本一致。
        let fast_path: Option<Arc<dyn fastpath::MemoryWriteFastPath>> = match &config.fast_path {
            Some(fast_path_config) if fast_path_config.enabled() => {
                let fast_path = fastpath::KvRuleFastPath::from_config(fast_path_config)?;
                Some(Arc::new(fast_path))
            }
            _ => None,
        };
        self.generator = Some(Arc::new(
            Generator::new(
                data_id_generator,
                Some(search_manager),
                self.prompt_applier.clone(),
            )
            .with_fast_path(fast_path),
        ));

        // `if config.default_model_cfg and config.default_model_client_cfg`
        // (`:340-341`).
        if let (Some(model_cfg), Some(client_cfg)) = (
            config.default_model_cfg.as_ref(),
            config.default_model_client_cfg.as_ref(),
        ) {
            self.base_llm = Some(Self::get_llm_from_config(model_cfg, client_cfg)?);
        }

        if self.message_manager.is_none() {
            log::warn!(
                "[memory] Message persistence not enabled: historical context and source tracing are unavailable. Memory will operate in stateless single-turn mode."
            );
        }

        // 全链路装配成功后才落位（move 收尾）：此前所有借用均已完成，
        // 失败路径（validate / from_config / get_llm_from_config 报错）
        // 不再残留半写入的 sys_mem_config。
        self.sys_mem_config = Some(config);

        Ok(())
    }

    /// `set_scope_config` (`:360-408`) — encrypt and store a scope's config.
    pub async fn set_scope_config(
        &self,
        scope_id: &str,
        memory_scope_config: &MemoryScopeConfig,
    ) -> Result<bool, BaseError> {
        if !Self::validate_id(scope_id) {
            log::error!("[memory] Invalid scope_id format, scope_id={scope_id}");
            return Err(config_error("scope", "invalid scope_id format"));
        }

        // `encrypted_config = copy.deepcopy(memory_scope_config)` (`:383`) plus
        // the two api-key encryptions (`:385-394`).
        let mut encrypted_config = memory_scope_config.clone();
        self.encrypt_scope_config(&mut encrypted_config)?;

        self.cache_scope_config(scope_id, encrypted_config.clone());

        let config_key = format!("{SCOPE_CONFIG_KEY}/{scope_id}");
        let config_json = serde_json::to_string(&encrypted_config).map_err(|error| {
            config_error(
                "scope",
                format!("failed to serialise scope config: {error}"),
            )
        })?;
        self.kv_store()?
            .set(&config_key, &RedisValue::from_string(config_json))
            .map_err(|error| crate::memory::errors::kv_store_error("kv_store", error))?;

        // `if scope_id in self._scope_embedding: del …` (`:403-404`).
        self.scope_embedding
            .lock()
            .expect("scope embedding cache")
            .remove(scope_id);

        Ok(true)
    }

    /// `get_scope_config` (`:410-450`) — read a scope's config back, decrypted.
    pub async fn get_scope_config(
        &self,
        scope_id: &str,
    ) -> Result<Option<MemoryScopeConfig>, BaseError> {
        if !Self::validate_id(scope_id) {
            log::error!("[memory] Invalid scope_id format, scope_id={scope_id}");
            return Err(engine_error(
                StatusCode::MemoryGetMemoryExecutionError,
                "scope_config",
                "invalid scope_id format",
            ));
        }

        let config_key = format!("{SCOPE_CONFIG_KEY}/{scope_id}");
        let config_json = self
            .kv_store()?
            .get(&config_key)
            .map_err(|error| crate::memory::errors::kv_store_error("kv_store", error))?;
        let config_json = config_json.as_str().unwrap_or_default();
        if config_json.is_empty() {
            return Ok(None);
        }

        let mut encrypted_config: MemoryScopeConfig =
            serde_json::from_str(config_json).map_err(|error| {
                engine_error(
                    StatusCode::MemoryGetMemoryExecutionError,
                    "scope_config",
                    format!("failed to parse scope config: {error}"),
                )
            })?;
        self.decrypt_scope_config(&mut encrypted_config)?;
        Ok(Some(encrypted_config))
    }

    /// `delete_scope_config` (`:452-503`) — drop a scope's config and every
    /// cache entry that mentions it.
    pub async fn delete_scope_config(&self, scope_id: &str) -> Result<bool, BaseError> {
        if !Self::validate_id(scope_id) {
            log::error!("[memory] Invalid scope_id format, scope_id={scope_id}");
            return Err(engine_error(
                StatusCode::MemoryDeleteMemoryExecutionError,
                "scope_config",
                "invalid scope_id format",
            ));
        }

        let config_key = format!("{SCOPE_CONFIG_KEY}/{scope_id}");
        self.kv_store()?
            .delete(&config_key)
            .map_err(|error| crate::memory::errors::kv_store_error("kv_store", error))
            .map_err(|error| {
                engine_error(
                    StatusCode::MemoryDeleteMemoryExecutionError,
                    "scope_config",
                    format!("failed to delete scope config: {error}"),
                )
            })?;

        self.scope_config
            .lock()
            .expect("scope config cache")
            .remove(scope_id);
        self.scope_embedding
            .lock()
            .expect("scope embedding cache")
            .remove(scope_id);
        Ok(true)
    }

    /// `delete_mem_by_scope` (`:505-549`) — every user's memories in one scope.
    pub async fn delete_mem_by_scope(&self, scope_id: &str) -> Result<bool, BaseError> {
        if !Self::validate_id(scope_id) {
            log::error!("[memory] Invalid scope_id format, scope_id={scope_id}");
            return Err(engine_error(
                StatusCode::MemoryDeleteMemoryExecutionError,
                "all",
                "invalid scope_id format",
            ));
        }

        let Some(mapping) = &self.scope_user_mapping_manager else {
            return Ok(true);
        };
        let user_ids = mapping.user_ids(scope_id).await?;
        if user_ids.is_empty() {
            return Ok(true);
        }

        let kv_store = self.kv_store()?;
        if let Some(write_manager) = &self.write_manager {
            for user_id in &user_ids {
                let mut lock = DistributedLock::new(kv_store.clone(), &format!("user/{user_id}"));
                let write_manager = Arc::clone(write_manager);
                lock.with_lock(async {
                    write_manager.delete_mem_by_user_id(user_id, scope_id).await
                })
                .await?;
            }
        }
        mapping.delete_by_scope_id(scope_id).await?;
        Ok(true)
    }

    /// `add_messages` (`:551-689`) — the write path, answering the full
    /// [`AddMemResult`].
    ///
    /// The contract trait's `add_messages` discards it
    /// (`long_term_memory_contract.rs` divergence 2); this is the inherent
    /// method that keeps it.
    pub async fn add_messages_full(
        &self,
        request: AddMessagesRequest<'_>,
    ) -> Result<AddMemResult, BaseError> {
        // 0 表示不读取历史；负数不是有效的历史窗口，必须在写入消息前拒绝。
        if request.gen_mem_with_history_msg_num < 0 {
            return Err(engine_error(
                StatusCode::MemoryAddMemoryExecutionError,
                "message",
                "history message count must not be negative",
            ));
        }
        // `@_fw.emit_before(MemoryEvents.MEMORY_ADDED)` (`:550`).
        self.emit(MemoryEvent::Added, add_event_payload(&request))
            .await;

        // `if timestamp is None: timestamp = datetime.now(timezone.utc)` —
        // `else: timestamp.astimezone(timezone.utc)` (`:563-566`): a
        // `DateTime<Utc>` is already normalised.
        let timestamp = request.timestamp.unwrap_or_else(Utc::now);

        if !Self::validate_id(request.scope_id) {
            log::error!(
                "[memory] Invalid scope_id format, scope_id={}, user_id={}",
                request.scope_id,
                request.user_id
            );
            return Err(engine_error(
                StatusCode::MemoryAddMemoryExecutionError,
                "all",
                "invalid scope_id format",
            ));
        }

        let mut msg_id = "-1".to_string();
        let llm = self.get_scope_llm(request.scope_id).await;
        let scope_config = self.get_scope_config_cached(request.scope_id).await?;
        self.apply_scope_embedding(request.scope_id).await;

        let kv_store = self.kv_store()?;
        let mut lock = DistributedLock::new(kv_store, &format!("user/{}", request.user_id));
        let write_result = lock
            .with_lock(async {
                // `if not llm: raise` (`:582-590`).
                let Some(llm) = llm else {
                    log::error!(
                        "[memory] LLM is not initialized, user_id={}, scope_id={}",
                        request.user_id,
                        request.scope_id
                    );
                    return Err(engine_error(
                        StatusCode::MemoryAddMemoryExecutionError,
                        "all",
                        "LLM is not initialized",
                    ));
                };

                let history_messages = self
                    .get_history_messages(
                        request.user_id,
                        request.scope_id,
                        request.session_id,
                        request.gen_mem_with_history_msg_num,
                    )
                    .await?;

                // `await self.scope_user_mapping_manager.add(…)` (`:604-605`).
                if let Some(mapping) = &self.scope_user_mapping_manager {
                    mapping.add(request.user_id, request.scope_id).await?;
                }

                // `timestamp_str = timestamp.strftime('%Y-%m-%d %H:%M:%S')`
                // (`:607`).
                let timestamp_str = timestamp.format("%Y-%m-%d %H:%M:%S").to_string();

                // The batch, each message one millisecond apart (`:609-623`).
                for (index, message) in request.messages.iter().enumerate() {
                    let msg_timestamp = timestamp + chrono::Duration::milliseconds(index as i64);
                    let add_request = MessageAddRequest {
                        user_id: Some(request.user_id.to_string()),
                        scope_id: Some(request.scope_id.to_string()),
                        content: Some(message.content_str()),
                        role: Some(message.role.clone()),
                        session_id: Some(request.session_id.to_string()),
                        timestamp: Some(msg_timestamp),
                    };
                    if let Some(message_manager) = &self.message_manager {
                        msg_id = message_manager.add(&add_request).await?;
                    }
                }

                // `if not gen_mem: return AddMemResult()` (`:625-626`).
                if !request.gen_mem {
                    return Ok(Vec::new());
                }

                // `check_res, messages = self._check_messages(messages)` and the
                // early return when no human message is present (`:628-640`).
                let (has_human_message, messages) =
                    self.check_messages(request.messages).await?;
                if !has_human_message {
                    return Ok(Vec::new());
                }

                // `await self.generator.gen_all_memory(…)` (`:642-654`).
                let Some(generator) = &self.generator else {
                    return Ok(Vec::new());
                };
                let sys_mem_config = self.sys_mem_config()?;
                let all_memory = generator
                    .gen_all_memory(GenAllMemoryRequest {
                        messages: &messages,
                        config: request.agent_config,
                        base_chat_model: llm.as_model(),
                        user_id: request.user_id,
                        scope_id: request.scope_id,
                        history_messages: &history_messages,
                        forbidden_variables: &sys_mem_config.forbidden_variables,
                        message_mem_id: &msg_id,
                        timestamp: &timestamp_str,
                        summary_max_token: sys_mem_config.single_turn_history_summary_max_token,
                        scope_config: scope_config.as_ref(),
                    })
                    .await?;

                // `await self.write_manager.add_memories(…)` (`:656-681`).
                let Some(write_manager) = &self.write_manager else {
                    return Err(engine_error(
                        StatusCode::MemoryAddMemoryExecutionError,
                        "all",
                        "write manager is not initialized",
                    ));
                };
                let write_result = write_manager
                    .add_memories(AddMemoriesRequest {
                        user_id: request.user_id,
                        scope_id: request.scope_id,
                        memories: &all_memory,
                        llm: Some(llm.as_model()),
                    })
                    .await
                    .inspect_err(|error| {
                        log::error!(
                            "[memory] Failed to add mem, memory_type=unknown, user_id={}, scope_id={}, exception={error}",
                            request.user_id,
                            request.scope_id
                        );
                    })?;
                Ok(write_result)
            })
            .await?;

        Ok(partition_units(write_result))
    }

    /// `get_recent_messages` (`:691-734`) — the session's newest `num`
    /// messages, oldest first.
    pub async fn get_recent_messages(
        &self,
        request: RecentMessagesRequest<'_>,
    ) -> Result<Vec<BaseMessage>, BaseError> {
        if !Self::validate_id(request.scope_id) {
            log::error!(
                "[memory] Invalid scope_id format, scope_id={}, user_id={}",
                request.scope_id,
                request.user_id
            );
            return Err(engine_error(
                StatusCode::MemoryGetMemoryExecutionError,
                "message",
                "invalid scope_id format",
            ));
        }
        let Some(message_manager) = &self.message_manager else {
            log::warn!("[memory] Recent messages unavailable: message manager is not initialized.");
            return Ok(Vec::new());
        };

        let messages = message_manager
            .get(
                Some(request.user_id),
                Some(request.scope_id),
                Some(request.session_id),
                request.num,
            )
            .await?;
        Ok(messages.into_iter().map(|(message, _)| message).collect())
    }

    /// `get_message_by_id` (`:736-763`) — one message and its timestamp.
    pub async fn get_message_by_id(
        &self,
        msg_id: &str,
    ) -> Result<(BaseMessage, DateTime<Utc>), BaseError> {
        let Some(message_manager) = &self.message_manager else {
            log::warn!("[memory] Message manager is not initialized.");
            return Err(engine_error(
                StatusCode::MemoryGetMemoryExecutionError,
                "message",
                "message manager is not initialized",
            ));
        };
        message_manager.get_by_id(msg_id).await
    }

    /// `delete_messages_by_user_and_scope` (`:765-791`).
    pub async fn delete_messages_by_user_and_scope(
        &self,
        user_id: &str,
        scope_id: &str,
    ) -> Result<(), BaseError> {
        if !Self::validate_id(scope_id) {
            log::error!("[memory] Invalid scope_id format, scope_id={scope_id}, user_id={user_id}");
            return Err(engine_error(
                StatusCode::MemoryDeleteMemoryExecutionError,
                "message",
                "invalid scope_id format",
            ));
        }
        let Some(message_manager) = &self.message_manager else {
            log::warn!("[memory] Cannot delete messages: message manager is not initialized.");
            return Ok(());
        };
        message_manager
            .delete_by_user_and_scope(user_id, scope_id)
            .await?;
        Ok(())
    }

    /// `delete_mem_by_id` (`:793-829`) — one memory, by id.
    pub async fn delete_mem_by_id(
        &self,
        mem_id: &str,
        user_id: &str,
        scope_id: &str,
    ) -> Result<(), BaseError> {
        // `@_fw.emit_before(MemoryEvents.MEMORY_DELETED)` (`:791`).
        self.emit(
            MemoryEvent::Deleted,
            id_event_payload(scope_id, user_id, "mem_id", Value::from(mem_id)),
        )
        .await;

        if !Self::validate_id(scope_id) {
            log::error!(
                "[memory] Invalid scope_id format, scope_id={scope_id}, user_id={user_id}, mem_id={mem_id}"
            );
            return Err(engine_error(
                StatusCode::MemoryDeleteMemoryExecutionError,
                "all",
                "invalid scope_id format",
            ));
        }

        let kv_store = self.kv_store()?;
        let mut lock = DistributedLock::new(kv_store, &format!("user/{user_id}"));
        lock.with_lock(async {
            let Some(write_manager) = &self.write_manager else {
                return Err(engine_error(
                    StatusCode::MemoryDeleteMemoryExecutionError,
                    "all",
                    "write manager is not initialized",
                ));
            };
            write_manager
                .delete_mem_by_id(user_id, scope_id, mem_id)
                .await
        })
        .await
    }

    /// `delete_mem_by_user_id` (`:831-867`) — every memory one user owns in one
    /// scope.
    pub async fn delete_mem_by_user_id(
        &self,
        user_id: &str,
        scope_id: &str,
    ) -> Result<(), BaseError> {
        // `@_fw.emit_before(MemoryEvents.MEMORY_DELETED)` (`:830`).
        self.emit(
            MemoryEvent::Deleted,
            id_event_payload(scope_id, user_id, "mem_id", Value::Null),
        )
        .await;

        if !Self::validate_id(scope_id) {
            log::error!("[memory] Invalid scope_id format, scope_id={scope_id}, user_id={user_id}");
            return Err(engine_error(
                StatusCode::MemoryDeleteMemoryExecutionError,
                "all",
                "invalid scope_id format",
            ));
        }

        let kv_store = self.kv_store()?;
        let mut lock = DistributedLock::new(kv_store, &format!("user/{user_id}"));
        lock.with_lock(async {
            let Some(write_manager) = &self.write_manager else {
                return Err(engine_error(
                    StatusCode::MemoryDeleteMemoryExecutionError,
                    "all",
                    "write manager is not initialized",
                ));
            };
            write_manager.delete_mem_by_user_id(user_id, scope_id).await
        })
        .await
    }

    /// `update_mem_by_id` (`:869-911`) — the new content of one memory.
    pub async fn update_mem_by_id(&self, request: UpdateMemRequest<'_>) -> Result<(), BaseError> {
        // `@_fw.emit_before(MemoryEvents.MEMORY_UPDATED)` (`:868`).
        self.emit(
            MemoryEvent::Updated,
            id_event_payload(
                request.scope_id,
                request.user_id,
                "mem_id",
                Value::from(request.mem_id),
            ),
        )
        .await;

        if !Self::validate_id(request.scope_id) {
            log::error!(
                "[memory] Invalid scope_id format, scope_id={}, user_id={}, mem_id={}",
                request.scope_id,
                request.user_id,
                request.mem_id
            );
            return Err(engine_error(
                StatusCode::MemoryUpdateMemoryExecutionError,
                "all",
                "invalid scope_id format",
            ));
        }

        let kv_store = self.kv_store()?;
        let mut lock = DistributedLock::new(kv_store, &format!("user/{}", request.user_id));
        lock.with_lock(async {
            let Some(write_manager) = &self.write_manager else {
                return Err(engine_error(
                    StatusCode::MemoryUpdateMemoryExecutionError,
                    "all",
                    "write manager is not initialized",
                ));
            };
            self.apply_scope_embedding(request.scope_id).await;
            write_manager
                .update_mem_by_id(
                    request.user_id,
                    request.scope_id,
                    request.mem_id,
                    request.memory,
                )
                .await
        })
        .await
    }

    /// `get_variables` (`:875-925`) — one, several or every variable of a
    /// scope. An absent variable is `None`, as upstream's `ret[name] = value`.
    pub async fn get_variables(
        &self,
        names: VariableNames<'_>,
        user_id: &str,
        scope_id: &str,
    ) -> Result<BTreeMap<String, Option<String>>, BaseError> {
        if !Self::validate_id(scope_id) {
            log::error!("[memory] Invalid scope_id format, scope_id={scope_id}, user_id={user_id}");
            return Err(engine_error(
                StatusCode::MemoryGetMemoryExecutionError,
                MemoryType::Variable.as_str(),
                "invalid scope_id format",
            ));
        }
        let search_manager = self.search_manager()?;

        match names {
            VariableNames::All => {
                search_manager
                    .get_all_user_variable(user_id, scope_id)
                    .await
            }
            VariableNames::One(name) => {
                let value = search_manager
                    .get_user_variable(user_id, scope_id, name)
                    .await?;
                Ok(BTreeMap::from([(name.to_string(), value)]))
            }
            VariableNames::Many(names) => {
                let mut variables = BTreeMap::new();
                for name in names {
                    let value = search_manager
                        .get_user_variable(user_id, scope_id, name)
                        .await?;
                    variables.insert(name.clone(), value);
                }
                Ok(variables)
            }
        }
    }

    /// `search_user_mem` (`:964-1058`) — the fragment memories nearest the
    /// query.
    pub async fn search_user_mem(
        &self,
        request: MemorySearchRequest<'_>,
    ) -> Result<Vec<MemResult>, BaseError> {
        // `@_fw.emit_before(MemoryEvents.MEMORY_SEARCH_STARTED)` (`:963`).
        self.emit(MemoryEvent::SearchStarted, search_started_payload(&request))
            .await;

        if !Self::validate_id(request.scope_id) {
            log::error!(
                "[memory] Invalid scope_id format, scope_id={}, user_id={}, query={}",
                request.scope_id,
                request.user_id,
                request.query
            );
            return Err(engine_error(
                StatusCode::MemoryGetMemoryExecutionError,
                "user_mem",
                "invalid scope_id format",
            ));
        }
        let search_manager = self.search_manager()?;
        self.apply_scope_embedding(request.scope_id).await;

        let mut params = SearchParams::new(request.user_id, request.scope_id, request.query);
        params.top_k = request.num;
        params.threshold = request.threshold;
        params.search_type = Some(self.fragment_type.clone());

        let mut search_data = search_manager
            .search(&params)
            .await
            .map_err(|error| search_error("user_mem", error, request.user_id, request.scope_id))?
            .unwrap_or_default();

        // `sorted(…, key=score, reverse=True)[:num]` (`:1009`).
        search_data.sort_by(|left, right| {
            item_score(right)
                .partial_cmp(&item_score(left))
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        if request.num > 0 {
            search_data.truncate(request.num as usize);
        }

        let mem_results: Vec<MemResult> = search_data
            .iter()
            .map(|item| MemResult {
                mem_info: Some(mem_info_from_item(item, MemoryType::UserProfile)),
                score: item_score(item),
            })
            .collect();

        // `await trigger(MemoryEvents.MEMORY_SEARCH_FINISHED, …)` (`:1016-1019`).
        self.emit(
            MemoryEvent::SearchFinished,
            search_finished_payload(&request, mem_results.len(), "user_mem"),
        )
        .await;
        Ok(mem_results)
    }

    /// `search_user_history_summary` (`:1067-1160`) — the summaries nearest the
    /// query.
    ///
    /// Upstream answers the search manager's order here; only
    /// [`LongTermMemory::search_user_mem`] re-sorts (`:1009`).
    pub async fn search_user_history_summary(
        &self,
        request: MemorySearchRequest<'_>,
    ) -> Result<Vec<MemResult>, BaseError> {
        // `@_fw.emit_before(MemoryEvents.MEMORY_SEARCH_STARTED)` (`:1066`).
        self.emit(MemoryEvent::SearchStarted, search_started_payload(&request))
            .await;

        if !Self::validate_id(request.scope_id) {
            log::error!(
                "[memory] Invalid scope_id format, scope_id={}, user_id={}, query={}",
                request.scope_id,
                request.user_id,
                request.query
            );
            return Err(engine_error(
                StatusCode::MemoryGetMemoryExecutionError,
                "history_summary",
                "invalid scope_id format",
            ));
        }
        let search_manager = self.search_manager()?;
        self.apply_scope_embedding(request.scope_id).await;

        let mut params = SearchParams::new(request.user_id, request.scope_id, request.query);
        params.top_k = request.num;
        params.threshold = request.threshold;
        params.search_type = Some(vec![MemoryType::Summary.as_str().to_string()]);

        let search_data = search_manager
            .search(&params)
            .await
            .map_err(|error| {
                search_error("history_summary", error, request.user_id, request.scope_id)
            })?
            .unwrap_or_default();

        let mem_results: Vec<MemResult> = search_data
            .iter()
            .map(|item| MemResult {
                mem_info: Some(mem_info_from_item(item, MemoryType::Summary)),
                score: item_score(item),
            })
            .collect();

        // `await trigger(MemoryEvents.MEMORY_SEARCH_FINISHED, …)` (`:1131-1134`).
        self.emit(
            MemoryEvent::SearchFinished,
            search_finished_payload(&request, mem_results.len(), "history_summary"),
        )
        .await;
        Ok(mem_results)
    }

    /// `user_mem_total_num` (`:1162-1186`) — how many profile fragments the
    /// scope holds.
    pub async fn user_mem_total_num(
        &self,
        user_id: &str,
        scope_id: &str,
    ) -> Result<usize, BaseError> {
        if !Self::validate_id(scope_id) {
            log::error!("[memory] Invalid scope_id format, scope_id={scope_id}, user_id={user_id}");
            return Err(engine_error(
                StatusCode::MemoryGetMemoryExecutionError,
                "all",
                "invalid scope_id format",
            ));
        }
        let search_data = self
            .search_manager()?
            .list_user_profile(user_id, scope_id)
            .await?;
        Ok(search_data.len())
    }

    /// `get_user_mem_by_page` (`:1188-1261`) — one page of memories, newest
    /// first, optionally filtered to one type.
    pub async fn get_user_mem_by_page(
        &self,
        request: UserMemPageRequest<'_>,
    ) -> Result<Vec<MemInfo>, BaseError> {
        if !Self::validate_id(request.scope_id) {
            log::error!(
                "[memory] Invalid scope_id format, scope_id={}, user_id={}",
                request.scope_id,
                request.user_id
            );
            return Err(engine_error(
                StatusCode::MemoryGetMemoryExecutionError,
                "all",
                "invalid scope_id format",
            ));
        }
        let search_manager = self.search_manager()?;

        // `if memory_type == MemoryType.UNKNOWN: search_memory_type = None`
        // (`:1227-1230`).
        let search_memory_type = match request.memory_type {
            MemoryType::Unknown => None,
            memory_type => Some(memory_type.as_str()),
        };
        let search_data = search_manager
            .list_user_mem(
                request.user_id,
                request.scope_id,
                request.page_size,
                request.page_idx,
                search_memory_type,
            )
            .await?;
        if search_data.is_empty() {
            return Ok(Vec::new());
        }

        Ok(search_data
            .iter()
            .map(|item| mem_info_from_item(item, MemoryType::Unknown))
            .collect())
    }

    /// `update_variables` (`:1263-1306`) — overwrite existing variables.
    pub async fn update_variables(
        &self,
        variables: &BTreeMap<String, String>,
        user_id: &str,
        scope_id: &str,
    ) -> Result<(), BaseError> {
        if !Self::validate_id(scope_id) {
            log::error!("[memory] Invalid scope_id format, scope_id={scope_id}, user_id={user_id}");
            return Err(engine_error(
                StatusCode::MemoryUpdateMemoryExecutionError,
                "variable",
                "invalid scope_id format",
            ));
        }

        let kv_store = self.kv_store()?;
        let mut lock = DistributedLock::new(kv_store, &format!("user/{user_id}"));
        lock.with_lock(async {
            let Some(variable_manager) = &self.variable_manager else {
                return Err(engine_error(
                    StatusCode::MemoryUpdateMemoryExecutionError,
                    "variable",
                    "variable manager is not initialized",
                ));
            };
            for (name, value) in variables {
                variable_manager
                    .update_user_variable(user_id, scope_id, name, value)
                    .await?;
            }
            Ok(())
        })
        .await
    }

    /// `delete_variables` (`:1308-1351`) — drop the named variables.
    pub async fn delete_variables(
        &self,
        names: &[String],
        user_id: &str,
        scope_id: &str,
    ) -> Result<bool, BaseError> {
        if !Self::validate_id(scope_id) {
            log::error!("[memory] Invalid scope_id format, scope_id={scope_id}, user_id={user_id}");
            return Err(engine_error(
                StatusCode::MemoryDeleteMemoryExecutionError,
                "variable",
                "invalid scope_id format",
            ));
        }

        let kv_store = self.kv_store()?;
        let mut lock = DistributedLock::new(kv_store, &format!("user/{user_id}"));
        lock.with_lock(async {
            let Some(variable_manager) = &self.variable_manager else {
                return Err(engine_error(
                    StatusCode::MemoryDeleteMemoryExecutionError,
                    "variable",
                    "variable manager is not initialized",
                ));
            };
            for name in names {
                variable_manager
                    .delete_user_variable(user_id, scope_id, name)
                    .await?;
            }
            Ok(true)
        })
        .await
    }

    // ---- the private helpers (`:1353-1573`) ----

    /// `_get_llm_from_config` (`:1353-1357`) — `Model(model_config=…,
    /// model_client_config=…)`, fallible here (upstream's constructor raises
    /// out of the client factory).
    fn get_llm_from_config(
        model_config: &ModelRequestConfig,
        client_config: &ModelClientConfig,
    ) -> Result<Model, BaseError> {
        Model::new(client_config.clone(), Some(model_config.clone()))
    }

    /// `_get_scope_config` (`:1359-1394`) — the cache first, then the KV store.
    async fn get_scope_config_cached(
        &self,
        scope_id: &str,
    ) -> Result<Option<MemoryScopeConfig>, BaseError> {
        // The cached copy is the *encrypted* one (`:1370-1387`), so it is
        // decrypted on the way out.
        let cached = self
            .scope_config
            .lock()
            .expect("scope config cache")
            .get(scope_id)
            .cloned();
        if let Some(mut config) = cached {
            self.decrypt_scope_config(&mut config)?;
            return Ok(Some(config));
        }
        self.get_scope_config(scope_id).await
    }

    /// `_apply_scope_embedding` (`:1396-1410`) — point the index at the scope's
    /// model, or at the engine's (divergence 16).
    async fn apply_scope_embedding(&self, scope_id: &str) {
        let Some(memory_index) = &self.memory_index else {
            return;
        };

        match self.get_scope_embedding_model(scope_id).await {
            Some(model) => memory_index.set_embedding_model(model),
            None => {
                if let Some(model) = &self.base_embed {
                    memory_index.set_embedding_model(Arc::clone(model));
                }
            }
        }
    }

    /// `_get_scope_embedding_model` (`:1412-1452`) — the cache first, then the
    /// scope's `embedding_cfg` through the injected factory (divergence 15).
    async fn get_scope_embedding_model(&self, scope_id: &str) -> Option<Arc<dyn Embedding>> {
        let cached = self
            .scope_embedding
            .lock()
            .expect("scope embedding cache")
            .get(scope_id)
            .cloned();
        if let Some(model) = cached {
            return Some(model);
        }

        if let Ok(Some(config)) = self.get_scope_config_cached(scope_id).await {
            if let Some(embedding_cfg) = &config.embedding_cfg {
                match &self.scope_embedding_factory {
                    Some(factory) => match factory(embedding_cfg) {
                        Ok(model) => {
                            self.scope_embedding
                                .lock()
                                .expect("scope embedding cache")
                                .insert(scope_id.to_string(), Arc::clone(&model));
                            return Some(model);
                        }
                        Err(error) => log::error!(
                            "[memory] Failed to get or instantiate embedding model, scope_id={scope_id}, exception={error}"
                        ),
                    },
                    None => log::error!(
                        "[memory] No scope embedding factory installed, scope_id={scope_id}"
                    ),
                }
            }
        }

        log::error!("[memory] No embedding model available, scope_id={scope_id}");
        None
    }

    /// 按 `scope_id` 选出这次记忆抽取要使用的大模型。
    /// 同一套 LongTermMemory 会同时服务多个 scope_id。
    /// 记忆数据按 scope 分开存，抽取用的模型也按 scope 分开配，所以写入时必须先用 scope_id 查出这一份配置对应的模型。
    async fn get_scope_llm(&self, scope_id: &str) -> Option<ScopeLlm<'_>> {
        // 查找scope的LLM模型
        match self.scope_llm_lookup(scope_id).await {
            // 如果查找成功，则返回LLM模型
            Ok(llm) => llm,
            // 如果查找失败，则记录错误日志，并返回引擎默认模型
            Err(error) => {
                log::error!(
                    "[memory] Failed to get scope LLM, scope_id={scope_id}, exception={error}"
                );
                // 如果查找失败，则返回引擎默认模型
                self.base_llm.as_ref().map(ScopeLlm::Shared)
            }
        }
    }

    /// 查找scope的LLM模型
    async fn scope_llm_lookup(&self, scope_id: &str) -> Result<Option<ScopeLlm<'_>>, BaseError> {
        // 获取scope的配置
        let config = self.get_scope_config_cached(scope_id).await?;

        // `if config and config.model_cfg and config.model_client_cfg` (`:1464-1465`).
        if let Some(config) = &config {
            if let (Some(model_cfg), Some(client_cfg)) =
                (config.model_cfg.as_ref(), config.model_client_cfg.as_ref())
            {
                return Ok(Some(ScopeLlm::Owned(Self::get_llm_from_config(
                    model_cfg, client_cfg,
                )?)));
            }
        }

        // The `elif` chain falls through to the default config when both
        // halves are present (`:1467-1479`); its three `debug` branches are
        // dropped (divergence 17).
        if let Some(sys_mem_config) = &self.sys_mem_config {
            if let (Some(model_cfg), Some(client_cfg)) = (
                sys_mem_config.default_model_cfg.as_ref(),
                sys_mem_config.default_model_client_cfg.as_ref(),
            ) {
                return Ok(Some(ScopeLlm::Owned(Self::get_llm_from_config(
                    model_cfg, client_cfg,
                )?)));
            }
        }

        Ok(self.base_llm.as_ref().map(ScopeLlm::Shared))
    }

    /// `_check_messages` (`:1502-1519`) — whether the batch carries a human
    /// message, and the batch with every *other* message's content capped at
    /// `input_msg_max_len` (divergence 11).
    async fn check_messages(
        &self,
        messages: &[BaseMessage],
    ) -> Result<(bool, Vec<BaseMessage>), BaseError> {
        let max_len = self.sys_mem_config()?.input_msg_max_len;
        let mut out_messages = Vec::with_capacity(messages.len());
        let mut has_human_message = false;
        for message in messages {
            if message.role == "user" {
                out_messages.push(message.clone());
                has_human_message = true;
                continue;
            }
            out_messages.push(truncate_content(message, max_len));
        }
        Ok((has_human_message, out_messages))
    }

    /// `_get_history_messages` (`:1521-1543`) — the history window, each
    /// non-human message capped at `input_msg_max_len` (divergence 11).
    async fn get_history_messages(
        &self,
        user_id: &str,
        scope_id: &str,
        session_id: &str,
        history_window_size: i64,
    ) -> Result<Vec<BaseMessage>, BaseError> {
        // 显式选择零条历史时，不调用要求正数上限的消息读取接口。
        if history_window_size == 0 {
            return Ok(Vec::new());
        }
        let Some(message_manager) = &self.message_manager else {
            return Ok(Vec::new());
        };
        let max_len = self.sys_mem_config()?.input_msg_max_len;
        let history_messages = message_manager
            .get(
                Some(user_id),
                Some(scope_id),
                Some(session_id),
                history_window_size,
            )
            .await?;

        let mut out_messages = Vec::with_capacity(history_messages.len());
        for (message, _) in history_messages {
            if message.role == "user" {
                out_messages.push(message);
                continue;
            }
            out_messages.push(truncate_content(&message, max_len));
        }
        Ok(out_messages)
    }

    /// `_validate_id` (`:1545-1573`) — a scope id is non-empty, separator-free
    /// and at most 128 code points (divergence 12).
    pub fn validate_id(scope_id: &str) -> bool {
        !scope_id.is_empty() && !scope_id.contains('/') && scope_id.chars().count() <= 128
    }

    // ---- accessors and the two caches ----

    /// The registered KV store, or the error of a store that is missing
    /// (divergence 8).
    fn kv_store(&self) -> Result<Arc<dyn BaseKVStore>, BaseError> {
        self.kv_store
            .clone()
            .ok_or_else(|| store_error("kv store", "kv store is required, cannot be None"))
    }

    /// The system config `set_config` installed.
    fn sys_mem_config(&self) -> Result<&MemoryEngineConfig, BaseError> {
        self.sys_mem_config
            .as_ref()
            .ok_or_else(|| config_error("system", "memory config must be set before use"))
    }

    /// `encrypted_config.model_client_cfg.api_key = codec.encode(…)` and the
    /// embedding half of `set_scope_config` (`:385-394`).
    fn encrypt_scope_config(&self, config: &mut MemoryScopeConfig) -> Result<(), BaseError> {
        let Some(codec) = &self.storage_codec else {
            return Err(config_error("scope", "storage codec is not initialized"));
        };
        if let Some(model_client_cfg) = &mut config.model_client_cfg {
            if !model_client_cfg.api_key.is_empty() {
                model_client_cfg.api_key = codec.encode(&model_client_cfg.api_key)?;
            }
        }
        if let Some(embedding_cfg) = &mut config.embedding_cfg {
            if let Some(api_key) = &embedding_cfg.api_key {
                if !api_key.is_empty() {
                    embedding_cfg.api_key = Some(codec.encode(api_key)?);
                }
            }
        }
        Ok(())
    }

    /// The `decode` half (`:432-444`, `:1377-1387`).
    fn decrypt_scope_config(&self, config: &mut MemoryScopeConfig) -> Result<(), BaseError> {
        let Some(codec) = &self.storage_codec else {
            return Err(engine_error(
                StatusCode::MemoryGetMemoryExecutionError,
                "scope_config",
                "storage codec is not initialized",
            ));
        };
        if let Some(model_client_cfg) = &mut config.model_client_cfg {
            if !model_client_cfg.api_key.is_empty() {
                model_client_cfg.api_key = codec.decode(&model_client_cfg.api_key)?;
            }
        }
        if let Some(embedding_cfg) = &mut config.embedding_cfg {
            if let Some(api_key) = &embedding_cfg.api_key {
                if !api_key.is_empty() {
                    embedding_cfg.api_key = Some(codec.decode(api_key)?);
                }
            }
        }
        Ok(())
    }

    /// `self._scope_config[scope_id] = encrypted_config` (`:396`).
    fn cache_scope_config(&self, scope_id: &str, config: MemoryScopeConfig) {
        self.scope_config
            .lock()
            .expect("scope config cache")
            .insert(scope_id.to_string(), config);
    }

    /// The search manager, or the error of an unconfigured engine
    /// (divergence 18).
    fn search_manager(&self) -> Result<&Arc<SearchManager>, BaseError> {
        self.search_manager.as_ref().ok_or_else(|| {
            engine_error(
                StatusCode::MemoryGetMemoryExecutionError,
                "all",
                "search manager is not initialized",
            )
        })
    }

    /// Report one event, when a sink is installed (divergence 10).
    async fn emit(&self, event: MemoryEvent, payload: MemoryEventPayload) {
        if let Some(event_sink) = &self.event_sink {
            event_sink.emit(event, payload).await;
        }
    }
}

// ---- the contract (`long_term_memory_contract.rs`) ----

#[async_trait]
impl LongTermMemoryContract for LongTermMemory {
    /// `add_messages` (`:551`) — the full result is dropped
    /// (`long_term_memory_contract.rs` divergence 2).
    async fn add_messages(&self, request: AddMessagesRequest<'_>) -> Result<(), BaseError> {
        LongTermMemory::add_messages_full(self, request)
            .await
            .map(|_| ())
    }

    /// `search_user_mem` (`:965`).
    async fn search_user_mem(
        &self,
        request: MemorySearchRequest<'_>,
    ) -> Result<Vec<MemResult>, BaseError> {
        LongTermMemory::search_user_mem(self, request).await
    }

    /// `search_user_history_summary` (`:1068`).
    async fn search_user_history_summary(
        &self,
        request: MemorySearchRequest<'_>,
    ) -> Result<Vec<MemResult>, BaseError> {
        LongTermMemory::search_user_history_summary(self, request).await
    }
}

// ---- the shared helpers ----

/// `build_error(StatusCode.X, memory_type=…, error_msg=…)` — the engine's
/// entry-point errors.
fn engine_error(
    status_code: StatusCode,
    memory_type: &str,
    error_msg: impl Into<String>,
) -> BaseError {
    let error_msg = error_msg.into();
    StatusCodeTemplate::new(status_code)
        .with("memory_type", Value::from(memory_type))
        .with("error_msg", Value::from(error_msg.clone()))
        .build(error_msg)
}

/// `build_error(StatusCode.MEMORY_REGISTER_STORE_EXECUTION_ERROR,
/// store_type=…, error_msg=…)` (`:152-158`).
fn store_error(store_type: &str, error_msg: impl Into<String>) -> BaseError {
    let error_msg = error_msg.into();
    StatusCodeTemplate::new(StatusCode::MemoryRegisterStoreExecutionError)
        .with("store_type", Value::from(store_type))
        .with("error_msg", Value::from(error_msg.clone()))
        .build(error_msg)
}

/// `build_error(StatusCode.MEMORY_SET_CONFIG_EXECUTION_ERROR, config_type=…,
/// error_msg=…)` (`:273-277`).
fn config_error(config_type: &str, error_msg: impl Into<String>) -> BaseError {
    let error_msg = error_msg.into();
    StatusCodeTemplate::new(StatusCode::MemorySetConfigExecutionError)
        .with("config_type", Value::from(config_type))
        .with("error_msg", Value::from(error_msg.clone()))
        .build(error_msg)
}

/// The search wrapper of divergence 14 — upstream's three `except` arms
/// (`:1040-1058`, `:1155-1160`) folded into one.
fn search_error(memory_type: &str, error: BaseError, user_id: &str, scope_id: &str) -> BaseError {
    log::warn!(
        "[memory] Search has exception, memory_type={memory_type}, user_id={user_id}, scope_id={scope_id}, exception={error}"
    );
    engine_error(
        StatusCode::MemoryGetMemoryExecutionError,
        memory_type,
        error.to_string(),
    )
}

/// `var.mem_type.value == …` over the five comprehensions of `:683-688`.
fn partition_units(units: Vec<BaseMemoryUnit>) -> AddMemResult {
    let mut result = AddMemResult::default();
    for unit in units {
        match unit {
            BaseMemoryUnit::Variable(unit) => result.variables.push(unit),
            BaseMemoryUnit::Summary(unit) => result.summary.push(unit),
            BaseMemoryUnit::Fragment(unit) => match unit.mem_type {
                MemoryType::UserProfile => result.user_profile.push(unit),
                MemoryType::SemanticMemory => result.semantic_memory.push(unit),
                MemoryType::EpisodicMemory => result.episodic_memory.push(unit),
                // A fragment of any other type is dropped by all five
                // comprehensions upstream too.
                _ => {}
            },
        }
    }
    result
}

/// `msg.content[:self._sys_mem_config.input_msg_max_len]` (`:1512`, `:1536`) —
/// a fresh message with its text content capped (divergence 11).
fn truncate_content(message: &BaseMessage, max_len: i64) -> BaseMessage {
    let mut message = message.clone();
    if let Value::String(content) = &message.content {
        if max_len >= 0 {
            let truncated: String = content.chars().take(max_len as usize).collect();
            message.content = Value::String(truncated);
        }
    }
    message
}

/// `item.get("score", 0.0)` (`:1009`, `:1015`).
fn item_score(item: &Value) -> f64 {
    item.get("score").and_then(Value::as_f64).unwrap_or(0.0)
}

/// The `MemInfo` of one search hit (`:1010-1014`, `:1125-1132`, `:1244-1252`).
///
/// Every read is lenient where upstream indexes directly (divergence 14); an
/// unreadable timestamp is `None`, and an unknown `mem_type` falls back to
/// `default_type`.
fn mem_info_from_item(item: &Value, default_type: MemoryType) -> MemInfo {
    MemInfo {
        mem_id: item
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        content: item
            .get("mem")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        type_: item
            .get("mem_type")
            .and_then(Value::as_str)
            .and_then(parse_memory_type)
            .unwrap_or(default_type),
        timestamp: item
            .get("timestamp")
            .and_then(Value::as_str)
            .and_then(|text| DateTime::parse_from_rfc3339(text).ok())
            .map(|timestamp| timestamp.with_timezone(&Utc)),
    }
}

/// `MemoryType(value)` — the wire name back to the enum.
fn parse_memory_type(name: &str) -> Option<MemoryType> {
    serde_json::from_value::<MemoryType>(Value::from(name)).ok()
}

/// The `MEMORY_ADDED` payload — upstream's bound arguments (`:551-562`).
fn add_event_payload(request: &AddMessagesRequest<'_>) -> MemoryEventPayload {
    let mut payload = MemoryEventPayload::new();
    payload.insert(
        "messages".to_string(),
        serde_json::to_value(request.messages).unwrap_or(Value::Null),
    );
    payload.insert(
        "agent_config".to_string(),
        serde_json::to_value(request.agent_config).unwrap_or(Value::Null),
    );
    payload.insert("user_id".to_string(), Value::from(request.user_id));
    payload.insert("scope_id".to_string(), Value::from(request.scope_id));
    payload.insert("session_id".to_string(), Value::from(request.session_id));
    payload.insert(
        "timestamp".to_string(),
        request
            .timestamp
            .map(|timestamp| Value::from(timestamp.to_rfc3339()))
            .unwrap_or(Value::Null),
    );
    payload.insert("gen_mem".to_string(), Value::from(request.gen_mem));
    payload.insert(
        "gen_mem_with_history_msg_num".to_string(),
        Value::from(request.gen_mem_with_history_msg_num),
    );
    payload
}

/// The `MEMORY_SEARCH_STARTED` payload — the two searches' bound arguments
/// (`:964-970`, `:1067-1074`).
fn search_started_payload(request: &MemorySearchRequest<'_>) -> MemoryEventPayload {
    let mut payload = MemoryEventPayload::new();
    payload.insert("query".to_string(), Value::from(request.query));
    payload.insert("num".to_string(), Value::from(request.num));
    payload.insert("user_id".to_string(), Value::from(request.user_id));
    payload.insert("scope_id".to_string(), Value::from(request.scope_id));
    payload.insert("threshold".to_string(), Value::from(request.threshold));
    payload
}

/// The `MEMORY_SEARCH_FINISHED` payload (`:1016-1019`, `:1131-1134`).
fn search_finished_payload(
    request: &MemorySearchRequest<'_>,
    result_count: usize,
    search_type: &str,
) -> MemoryEventPayload {
    let mut payload = MemoryEventPayload::new();
    payload.insert("scope_id".to_string(), Value::from(request.scope_id));
    payload.insert("user_id".to_string(), Value::from(request.user_id));
    payload.insert("query".to_string(), Value::from(request.query));
    payload.insert("result_count".to_string(), Value::from(result_count));
    payload.insert("search_type".to_string(), Value::from(search_type));
    payload
}

/// The three id-addressed delete/update payloads (`:792-796`, `:831-834`,
/// `:869-874`) — the ids upstream's decorator forwarded.
fn id_event_payload(scope_id: &str, user_id: &str, key: &str, value: Value) -> MemoryEventPayload {
    let mut payload = Map::new();
    payload.insert("scope_id".to_string(), Value::from(scope_id));
    payload.insert("user_id".to_string(), Value::from(user_id));
    payload.insert(key.to_string(), value);
    payload
}

// 本模块用例直接构造 sqlite 后端（`SqliteKVStore` / `SqliteDbStore`）⇒ 随
// `store-sqlite` 刀出图（§4.4）：关刀时该后端类型不存在，本模块无编译单元。
#[cfg(all(test, feature = "store-sqlite"))]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use async_trait::async_trait;
    use serde_json::json;

    use super::*;
    use crate::common::security::AES_KEY_LENGTH;
    use crate::memory::long_term::manage::mem_model::memory_unit::OperationType;
    use crate::memory::long_term_memory_contract::AgentMemoryConfig;
    use crate::models::AssistantMessage;
    use crate::store::kv::SqliteKVStore;
    use crate::store::testing::{
        DeterministicEmbedding, InMemoryMemoryIndex, InMemoryMessageStore,
    };
    use crate::tools::tool_info::ToolInfo;

    /// A model client that answers `{}` (`mem_update_checker`'s double, enough
    /// to satisfy the "LLM is not initialized" guard without a network call).
    struct StubClient;

    #[async_trait]
    impl crate::models::client::BaseModelClient for StubClient {
        async fn invoke(
            &self,
            _model: &str,
            _messages: &[BaseMessage],
            _tools: Option<&[ToolInfo]>,
        ) -> Result<AssistantMessage, BaseError> {
            Ok(AssistantMessage::new("{}"))
        }

        fn stream(
            &self,
            _model: &str,
            _messages: &[BaseMessage],
            _tools: Option<&[ToolInfo]>,
        ) -> futures::stream::BoxStream<
            'static,
            Result<crate::models::AssistantMessageChunk, BaseError>,
        > {
            Box::pin(futures::stream::empty())
        }
    }

    fn stub_model() -> Model {
        Model::with_client(
            Box::new(StubClient),
            ModelClientConfig::new("OpenAI", "stub", "https://stub/v1"),
            None,
        )
    }

    /// A client answering the canned answers in order (the last one repeats)
    /// — `generation.rs`'s scripted double, for the engine tests that need the
    /// analyzer and the extractor to answer for real.
    struct ScriptedClient {
        responses: Vec<String>,
        calls: Arc<Mutex<usize>>,
    }

    #[async_trait]
    impl crate::models::client::BaseModelClient for ScriptedClient {
        async fn invoke(
            &self,
            _model: &str,
            _messages: &[BaseMessage],
            _tools: Option<&[ToolInfo]>,
        ) -> Result<AssistantMessage, BaseError> {
            let mut calls = self.calls.lock().unwrap();
            let index = (*calls).min(self.responses.len() - 1);
            *calls += 1;
            Ok(AssistantMessage::new(&self.responses[index]))
        }

        fn stream(
            &self,
            _model: &str,
            _messages: &[BaseMessage],
            _tools: Option<&[ToolInfo]>,
        ) -> futures::stream::BoxStream<
            'static,
            Result<crate::models::AssistantMessageChunk, BaseError>,
        > {
            Box::pin(futures::stream::empty())
        }
    }

    /// A model answering the canned answers in order, and the call counter.
    fn scripted_model(responses: &[&str]) -> (Model, Arc<Mutex<usize>>) {
        let calls = Arc::new(Mutex::new(0));
        let model = Model::with_client(
            Box::new(ScriptedClient {
                responses: responses.iter().map(|r| r.to_string()).collect(),
                calls: calls.clone(),
            }),
            ModelClientConfig::new("OpenAI", "stub", "https://stub/v1"),
            None,
        );
        (model, calls)
    }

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

    /// An engine with a KV store, an in-memory index, an embedding model and a
    /// message store — the shape `register_store` builds for a caller that
    /// injects its index.
    ///
    /// `model` is the engine's base LLM; `None` is upstream's
    /// "LLM is not initialized" state (`:587-598`).
    async fn engine_with(model: Option<Model>) -> LongTermMemory {
        let mut engine = LongTermMemory::new();
        engine.set_memory_index(Arc::new(InMemoryMemoryIndex::new()));
        let kv_store: Arc<dyn BaseKVStore> =
            Arc::new(SqliteKVStore::new(":memory:").expect("in-memory sqlite"));
        engine
            .register_store(
                kv_store,
                None,
                // `self._base_embed = embedding_model` (`:191`) — the index
                // needs one to write documents (`_apply_scope_embedding`).
                Some(Arc::new(DeterministicEmbedding::new(8))),
                Some(Arc::new(InMemoryMessageStore::new())),
            )
            .await
            .expect("register store");
        if let Some(model) = model {
            engine.set_base_llm(model);
        }
        engine
    }

    /// [`engine_with`] and the `{}`-answering [`stub_model`] — enough for the
    /// paths that never reach the model.
    async fn engine() -> LongTermMemory {
        engine_with(Some(stub_model())).await
    }

    // ---- the pure helpers ----

    #[test]
    fn validate_id_mirrors_the_three_rules() {
        // `_validate_id` (`:1545-1573`).
        assert!(LongTermMemory::validate_id("scope-1"));
        assert!(!LongTermMemory::validate_id(""));
        assert!(!LongTermMemory::validate_id("a/b"));
        // 128 code points are allowed, 129 are not; the count is by `char`.
        assert!(LongTermMemory::validate_id(&"x".repeat(128)));
        assert!(!LongTermMemory::validate_id(&"x".repeat(129)));
        assert!(LongTermMemory::validate_id(&"张".repeat(128)));
    }

    #[test]
    fn parse_memory_type_reads_the_wire_names() {
        // `MemoryType(value)` over the six `.value` spellings.
        assert_eq!(
            parse_memory_type("user_profile"),
            Some(MemoryType::UserProfile)
        );
        assert_eq!(parse_memory_type("summary"), Some(MemoryType::Summary));
        assert_eq!(parse_memory_type("unknown"), Some(MemoryType::Unknown));
        assert_eq!(parse_memory_type("nope"), None);
    }

    #[test]
    fn mem_info_reads_hits_leniently() {
        // The five keys of one search hit (`:1010-1014`).
        let item = json!({
            "id": "m1",
            "mem": "likes tea",
            "mem_type": "episodic_memory",
            "timestamp": "2026-10-05T10:00:00Z",
            "score": 0.75,
        });
        let info = mem_info_from_item(&item, MemoryType::UserProfile);
        assert_eq!(info.mem_id, "m1");
        assert_eq!(info.content, "likes tea");
        assert_eq!(info.type_, MemoryType::EpisodicMemory);
        assert!(info.timestamp.is_some());
        assert_eq!(item_score(&item), 0.75);

        // Upstream indexes `item["id"]` directly (divergence 14): a missing key
        // is read as empty rather than raising, and an unknown type takes the
        // caller's default.
        let sparse = json!({"mem_type": "nope", "timestamp": null});
        let info = mem_info_from_item(&sparse, MemoryType::Summary);
        assert_eq!(info.mem_id, "");
        assert_eq!(info.content, "");
        assert_eq!(info.type_, MemoryType::Summary);
        assert_eq!(info.timestamp, None);
        assert_eq!(item_score(&sparse), 0.0);
    }

    #[test]
    fn partition_units_splits_on_the_unit_type() {
        // `var.mem_type.value == …` over the five lists (`:683-688`).
        let units = vec![
            BaseMemoryUnit::Variable(VariableUnit::new("city", "Shenzhen")),
            BaseMemoryUnit::Fragment(fragment(MemoryType::UserProfile, "m1")),
            BaseMemoryUnit::Fragment(fragment(MemoryType::SemanticMemory, "m2")),
            BaseMemoryUnit::Fragment(fragment(MemoryType::EpisodicMemory, "m3")),
            BaseMemoryUnit::Summary(SummaryUnit::new("m4", "summary", None, "")),
        ];
        let result = partition_units(units);
        assert_eq!(result.variables.len(), 1);
        assert_eq!(result.user_profile.len(), 1);
        assert_eq!(result.semantic_memory.len(), 1);
        assert_eq!(result.episodic_memory.len(), 1);
        assert_eq!(result.summary.len(), 1);
        assert_eq!(result.variables[0].variable_name, "city");

        // A fragment of another type is in none of the five lists.
        let dropped = partition_units(vec![BaseMemoryUnit::Fragment(fragment(
            MemoryType::Unknown,
            "m5",
        ))]);
        assert_eq!(dropped, AddMemResult::default());
    }

    pub(super) fn fragment(mem_type: MemoryType, mem_id: &str) -> FragmentMemoryUnit {
        FragmentMemoryUnit {
            mem_type,
            mem_id: mem_id.to_string(),
            content: format!("content of {mem_id}"),
            message_mem_id: None,
            timestamp: String::new(),
            operation_type: Some(OperationType::Add),
        }
    }

    #[test]
    fn truncate_content_caps_only_text() {
        // `msg.content[:input_msg_max_len]` (`:1512`), divergence 11: a fresh
        // message, and a non-text content passes through.
        let truncated = truncate_content(&message("assistant", "abcdef"), 3);
        assert_eq!(truncated.content, Value::String("abc".to_string()));
        assert_eq!(truncated.role, "assistant");

        let longer = truncate_content(&message("assistant", "ab"), 3);
        assert_eq!(longer.content, Value::String("ab".to_string()));

        let mut structured = message("assistant", "");
        structured.content = json!({"a": 1});
        assert_eq!(truncate_content(&structured, 3).content, json!({"a": 1}));
    }

    #[test]
    fn the_event_payloads_carry_upstreams_arguments() {
        // `@_fw.emit_before(MemoryEvents.MEMORY_ADDED)` (`:550-562`).
        let messages = vec![message("user", "hi")];
        let agent_config = AgentMemoryConfig::default();
        let payload = add_event_payload(&AddMessagesRequest {
            messages: &messages,
            agent_config: &agent_config,
            user_id: "u1",
            scope_id: "s1",
            session_id: "sess1",
            timestamp: None,
            gen_mem: true,
            gen_mem_with_history_msg_num: 2,
        });
        assert_eq!(payload["user_id"], Value::from("u1"));
        assert_eq!(payload["gen_mem"], Value::from(true));
        assert_eq!(payload["gen_mem_with_history_msg_num"], Value::from(2));
        assert_eq!(payload["timestamp"], Value::Null);
        assert_eq!(payload["messages"][0]["role"], Value::from("user"));

        // The explicit `trigger(…MEMORY_SEARCH_FINISHED…)` (`:1016-1019`).
        let request = MemorySearchRequest {
            query: "q",
            num: 5,
            user_id: "u1",
            scope_id: "s1",
            threshold: 0.3,
        };
        let started = search_started_payload(&request);
        assert_eq!(started["query"], Value::from("q"));
        assert_eq!(started["num"], Value::from(5));
        assert_eq!(started["threshold"], Value::from(0.3));

        let finished = search_finished_payload(&request, 3, "user_mem");
        assert_eq!(finished["result_count"], Value::from(3));
        assert_eq!(finished["search_type"], Value::from("user_mem"));
    }

    // ---- the assembled engine ----

    #[tokio::test]
    async fn register_store_configures_every_manager() {
        // `set_config` (`:266-352`) builds the two dispatchers and the
        // generator; the three fragment types are `fragment_type` (`:329-330`).
        let engine = engine().await;
        assert!(engine.search_manager.is_some());
        assert!(engine.write_manager.is_some());
        assert!(engine.generator.is_some());
        assert!(engine.message_manager.is_some());
        assert!(engine.scope_user_mapping_manager.is_some());
        assert_eq!(
            engine.fragment_type,
            vec![
                "user_profile".to_string(),
                "episodic_memory".to_string(),
                "semantic_memory".to_string(),
            ]
        );
    }

    #[tokio::test]
    async fn scope_config_round_trips_through_the_kv_store() {
        // `set_scope_config` / `get_scope_config` / `delete_scope_config`
        // (`:360-503`).
        let engine = engine().await;
        let config = MemoryScopeConfig {
            user_profile_definition: "definition".to_string(),
            ..MemoryScopeConfig::default()
        };

        assert!(engine
            .set_scope_config("scope1", &config)
            .await
            .expect("set"));
        let read_back = engine
            .get_scope_config("scope1")
            .await
            .expect("get")
            .expect("some");
        assert_eq!(read_back.user_profile_definition, "definition");
        assert_eq!(
            read_back.semantic_memory_definition,
            MemoryScopeConfig::default().semantic_memory_definition
        );

        // A second scope is independent, and an unset one is `None`.
        assert!(engine
            .get_scope_config("scope2")
            .await
            .expect("get")
            .is_none());

        assert!(engine.delete_scope_config("scope1").await.expect("delete"));
        assert!(engine
            .get_scope_config("scope1")
            .await
            .expect("get")
            .is_none());
    }

    #[tokio::test]
    async fn scope_config_encrypts_the_api_keys_at_rest() {
        // `encrypted_config.model_client_cfg.api_key = codec.encode(…)`
        // (`:385-394`) and the `decode` on the way back (`:432-444`).
        let mut engine = engine().await;
        engine
            .set_config(MemoryEngineConfig {
                crypto_key: vec![7u8; AES_KEY_LENGTH],
                ..MemoryEngineConfig::default()
            })
            .expect("set config");

        let mut client_config = ModelClientConfig::new("OpenAI", "secret-key", "https://api/v1");
        client_config.api_key = "secret-key".to_string();
        let config = MemoryScopeConfig {
            model_client_cfg: Some(client_config),
            ..MemoryScopeConfig::default()
        };
        engine
            .set_scope_config("scope1", &config)
            .await
            .expect("set");

        // The stored JSON holds no plaintext.
        let stored = engine
            .kv_store()
            .expect("kv store")
            .get(&format!("{SCOPE_CONFIG_KEY}/scope1"))
            .expect("get")
            .as_str()
            .expect("a string")
            .to_string();
        assert!(!stored.contains("secret-key"), "{stored}");

        // …and the engine hands the plaintext back.
        let read_back = engine
            .get_scope_config("scope1")
            .await
            .expect("get")
            .expect("some");
        assert_eq!(
            read_back.model_client_cfg.expect("client cfg").api_key,
            "secret-key"
        );
    }

    #[tokio::test]
    async fn an_invalid_scope_id_is_rejected_everywhere() {
        // `if not self._validate_id(…)` on the entry points (divergence 12).
        let engine = engine().await;
        assert!(engine
            .set_scope_config("bad/scope", &MemoryScopeConfig::default())
            .await
            .is_err());
        assert!(engine.get_scope_config("bad/scope").await.is_err());
        assert!(engine.delete_scope_config("bad/scope").await.is_err());
        assert!(engine.delete_mem_by_scope("bad/scope").await.is_err());
        assert!(engine.user_mem_total_num("u1", "").await.is_err());
        assert!(engine
            .delete_mem_by_id("m1", "u1", "bad/scope")
            .await
            .is_err());
    }

    #[tokio::test]
    async fn delete_mem_by_scope_without_a_mapping_is_true() {
        // `if not scope_user_data: return True` (`:479-487`).
        let engine = engine().await;
        assert!(engine.delete_mem_by_scope("scope1").await.expect("delete"));
    }

    /// 快链路测试词典：一条 enum + 一条 percent，命中判定走 triggers。
    fn fast_path_dictionary() -> fastpath::KvDictionary {
        fastpath::KvDictionary::parse(
            r#"{"dictionary":[
                {"key":"氛围灯颜色","type":"enum","values":["红","蓝"],
                 "triggers":["氛围灯颜色","红色","蓝色"]}
            ]}"#,
        )
        .expect("parse fast path dictionary")
    }

    fn fast_path_engine_config() -> MemoryEngineConfig {
        MemoryEngineConfig {
            fast_path: Some(FastPathConfig {
                directive_gated: true,
                kv_write_fast_path: true,
                memory_directives: None,
                dictionary: Some(fast_path_dictionary()),
            }),
            ..MemoryEngineConfig::default()
        }
    }

    #[tokio::test]
    async fn fast_path_rule_extraction_stores_variables_without_model_calls() {
        let (model, calls) = scripted_model(&["{\"has_key_information\": false}"]);
        let mut engine = engine_with(Some(model)).await;
        engine
            .set_config(fast_path_engine_config())
            .expect("set fast path config");

        let result = engine
            .add_messages_full(AddMessagesRequest {
                messages: &[message("user", "请记住：我喜欢的氛围灯是红色")],
                agent_config: &AgentMemoryConfig::default(),
                user_id: "u1",
                scope_id: "scope1",
                session_id: "session1",
                timestamp: None,
                gen_mem: true,
                gen_mem_with_history_msg_num: 0,
            })
            .await
            .expect("add messages");

        // 命中 → 变量落库（零模型调用，模型若被调会返回 has_key_information=false）
        assert_eq!(
            *calls.lock().unwrap(),
            0,
            "fast path must not call the model"
        );
        let variables = engine
            .get_variables(VariableNames::All, "u1", "scope1")
            .await
            .expect("get variables");
        assert_eq!(
            variables.get("氛围灯颜色"),
            Some(&Some("红".to_string())),
            "variables={:?}",
            variables
        );
        let _ = result;
    }

    #[tokio::test]
    async fn fast_path_gate_skips_extraction_without_directive() {
        let (model, calls) = scripted_model(&["{\"has_key_information\": true}"]);
        let mut engine = engine_with(Some(model)).await;
        engine
            .set_config(fast_path_engine_config())
            .expect("set fast path config");

        engine
            .add_messages_full(AddMessagesRequest {
                messages: &[message("user", "今天天气怎么样")],
                agent_config: &AgentMemoryConfig::default(),
                user_id: "u1",
                scope_id: "scope1",
                session_id: "session1",
                timestamp: None,
                gen_mem: true,
                gen_mem_with_history_msg_num: 0,
            })
            .await
            .expect("add messages");

        // 无指令 → 门控短路：既不调模型也不落库
        assert_eq!(*calls.lock().unwrap(), 0, "gate must not call the model");
        let variables = engine
            .get_variables(VariableNames::All, "u1", "scope1")
            .await
            .expect("get variables");
        assert!(variables.is_empty(), "variables={:?}", variables);
    }

    #[tokio::test]
    async fn fast_path_off_falls_back_to_the_model_path() {
        let (model, calls) = scripted_model(&[
            "{\"has_key_information\": false, \"variables\": [], \"summary\": \"\"}",
        ]);
        let mut engine = engine_with(Some(model)).await;
        // 快链路开启但词典未命中（话术域外）→ 合成"无关键信息"；
        // 快链路关闭（仅门控开 + 有指令）→ 放行模型。这里验证后者。
        let mut config = fast_path_engine_config();
        if let Some(fast_path) = &mut config.fast_path {
            fast_path.kv_write_fast_path = false;
        }
        engine.set_config(config).expect("set gate-only config");

        engine
            .add_messages_full(AddMessagesRequest {
                messages: &[message("user", "请记住：我的邮箱是 a@b.com")],
                agent_config: &AgentMemoryConfig::default(),
                user_id: "u1",
                scope_id: "scope1",
                session_id: "session1",
                timestamp: None,
                gen_mem: true,
                gen_mem_with_history_msg_num: 0,
            })
            .await
            .expect("add messages");

        // 门控放行（有指令）+ 快链路关 → 模型路径被调
        assert!(
            *calls.lock().unwrap() > 0,
            "model path must run when fast path is off"
        );
    }

    #[tokio::test]
    async fn add_messages_with_gen_mem_off_stores_the_batch_only() {
        // `if not gen_mem: return AddMemResult()` (`:625-626`) — the messages
        // are persisted first (`:609-623`).
        let engine = engine().await;
        let messages = vec![message("user", "hello"), message("assistant", "hi")];
        let agent_config = AgentMemoryConfig::default();

        let result = engine
            .add_messages_full(AddMessagesRequest {
                messages: &messages,
                agent_config: &agent_config,
                user_id: "u1",
                scope_id: "scope1",
                session_id: "sess1",
                timestamp: None,
                gen_mem: false,
                gen_mem_with_history_msg_num: 0,
            })
            .await
            .expect("add messages");
        assert_eq!(result, AddMemResult::default());

        let recent = engine
            .get_recent_messages(RecentMessagesRequest {
                user_id: "u1",
                scope_id: "scope1",
                session_id: "sess1",
                num: 10,
            })
            .await
            .expect("recent");
        assert_eq!(recent.len(), 2);
        assert_eq!(recent[0].content, Value::String("hello".to_string()));
        assert_eq!(recent[1].role, "assistant");

        // The scope/user pair was registered on the way through (`:604-605`).
        let user_ids = engine
            .scope_user_mapping_manager
            .as_ref()
            .expect("mapping")
            .user_ids("scope1")
            .await
            .expect("user ids");
        assert_eq!(user_ids, vec!["u1".to_string()]);
    }

    #[tokio::test]
    async fn negative_history_window_is_rejected_before_messages_are_stored() {
        // 公共写入接口应在产生副作用前拒绝无效历史窗口。
        let engine = engine().await;
        let messages = vec![message("user", "must not be stored")];
        let agent_config = AgentMemoryConfig::default();
        let result = engine
            .add_messages_full(AddMessagesRequest {
                messages: &messages,
                agent_config: &agent_config,
                user_id: "u1",
                scope_id: "scope1",
                session_id: "sess1",
                timestamp: None,
                gen_mem: false,
                gen_mem_with_history_msg_num: -1,
            })
            .await;
        assert!(result.is_err());
        let recent = engine
            .get_recent_messages(RecentMessagesRequest {
                user_id: "u1",
                scope_id: "scope1",
                session_id: "sess1",
                num: 10,
            })
            .await
            .expect("recent");
        assert!(recent.is_empty());
    }

    #[tokio::test]
    async fn add_messages_without_a_human_message_generates_nothing() {
        // `if not check_res: return AddMemResult()` (`:630-640`).
        let engine = engine().await;
        let messages = vec![message("assistant", "only me")];
        let agent_config = AgentMemoryConfig::default();

        let result = engine
            .add_messages_full(AddMessagesRequest {
                messages: &messages,
                agent_config: &agent_config,
                user_id: "u1",
                scope_id: "scope1",
                session_id: "sess1",
                timestamp: None,
                gen_mem: true,
                gen_mem_with_history_msg_num: 2,
            })
            .await
            .expect("add messages");
        assert_eq!(result, AddMemResult::default());
    }

    /// `test_normal_flow_returns_add_mem_result` — the whole write path: the
    /// analyzer's variables and summary, the extractor's fragment, and the
    /// result partitioned by unit type (`:637-687`).
    #[tokio::test]
    async fn the_normal_flow_returns_the_extracted_memories() {
        let (model, calls) = scripted_model(&[
            // `MemoryAnalyzer.analyze` (`:637-644`).
            r#"{"has_key_information": true,
                "variables": [{"variable_key": "姓名", "variable_value": "Tom"}],
                "summary": "用户介绍了自己"}"#,
            // `LongTermMemoryExtractor.extract_long_term_memory` (`:646-654`).
            r#"{"user_profile": [{"content": "用户名叫Tom"}]}"#,
        ]);
        let engine = engine_with(Some(model)).await;
        let messages = vec![message("user", "我是Tom"), message("assistant", "你好Tom")];
        let agent_config = AgentMemoryConfig::default();

        let result = engine
            .add_messages_full(AddMessagesRequest {
                messages: &messages,
                agent_config: &agent_config,
                user_id: "u1",
                scope_id: "scope1",
                session_id: "sess1",
                timestamp: None,
                gen_mem: true,
                gen_mem_with_history_msg_num: 2,
            })
            .await
            .expect("add messages");

        // The analyzer, then the extractor.
        assert_eq!(*calls.lock().unwrap(), 2);

        // `variables=[var for var in write_result if … VARIABLE …]` (`:682`).
        assert_eq!(result.variables.len(), 1);
        assert_eq!(result.variables[0].variable_name, "姓名");
        assert_eq!(result.variables[0].variable_mem, "Tom");
        assert_eq!(result.variables[0].mem_type, MemoryType::Variable);

        // … `user_profile` (`:683`).
        assert_eq!(result.user_profile.len(), 1);
        let profile = &result.user_profile[0];
        assert_eq!(profile.content, "用户名叫Tom");
        assert_eq!(profile.mem_type, MemoryType::UserProfile);
        assert_eq!(profile.operation_type, Some(OperationType::Add));
        assert!(!profile.timestamp.is_empty());
        assert!(!profile.mem_id.is_empty(), "the id is generated");

        // … `summary` (`:686`).
        assert_eq!(result.summary.len(), 1);
        assert_eq!(result.summary[0].summary, "用户介绍了自己");
        assert_eq!(result.summary[0].mem_type, MemoryType::Summary);
        assert!(
            result.summary[0]
                .message_mem_id
                .as_deref()
                .is_some_and(|id| !id.is_empty()),
            "the summary names its message"
        );
        // The two fragment buckets the answer left out stay empty (`:684-685`).
        assert!(result.semantic_memory.is_empty());
        assert!(result.episodic_memory.is_empty());
    }

    /// `test_disable_long_term_mem_no_fragments` — `enable_long_term_mem=false`
    /// stops after the analyzer (`generation.py:81-88`), so the summary and the
    /// fragments never come back.
    #[tokio::test]
    async fn the_long_term_switch_keeps_only_the_variables() {
        let (model, calls) = scripted_model(&[r#"{"has_key_information": true,
                "variables": [{"variable_key": "姓名", "variable_value": "Tom"}],
                "summary": "用户介绍了自己"}"#]);
        let engine = engine_with(Some(model)).await;
        let messages = vec![message("user", "我是Tom"), message("assistant", "你好")];
        let mut agent_config = AgentMemoryConfig::default();
        agent_config.enable_long_term_mem = false;

        let result = engine
            .add_messages_full(AddMessagesRequest {
                messages: &messages,
                agent_config: &agent_config,
                user_id: "u1",
                scope_id: "scope1",
                session_id: "sess1",
                timestamp: None,
                gen_mem: true,
                gen_mem_with_history_msg_num: 2,
            })
            .await
            .expect("add messages");

        assert_eq!(*calls.lock().unwrap(), 1, "the extractor never runs");
        assert_eq!(result.variables.len(), 1);
        assert!(result.user_profile.is_empty());
        assert!(result.summary.is_empty(), "the summary is not built");
    }

    /// `test_llm_not_initialized_raises_error` — no base LLM and no scope
    /// config naming one, so `_get_scope_llm` answers `None` and the guard
    /// raises the add error (`:587-598`).
    #[tokio::test]
    async fn add_messages_without_an_llm_is_the_add_error() {
        let engine = engine_with(None).await;
        let messages = vec![message("user", "hello")];
        let agent_config = AgentMemoryConfig::default();

        let error = engine
            .add_messages_full(AddMessagesRequest {
                messages: &messages,
                agent_config: &agent_config,
                user_id: "u1",
                scope_id: "scope1",
                session_id: "sess1",
                timestamp: None,
                gen_mem: true,
                gen_mem_with_history_msg_num: 2,
            })
            .await
            .expect_err("no LLM is initialized");

        // `MEMORY_ADD_MEMORY_EXECUTION_ERROR` (`:594-598`).
        assert_eq!(error.code(), 158002);
        assert_eq!(
            error.params().get("error_msg"),
            Some(&Value::from("LLM is not initialized"))
        );
        // The batch is not stored either — the guard runs before the writes.
        assert!(engine
            .get_recent_messages(RecentMessagesRequest {
                user_id: "u1",
                scope_id: "scope1",
                session_id: "sess1",
                num: 10,
            })
            .await
            .expect("recent")
            .is_empty());
    }

    /// The engine half of `test_session_id_in_memory`: a message is stored
    /// under the session it arrived with and read back only from that session.
    #[tokio::test]
    async fn messages_are_read_back_per_session() {
        let engine = engine().await;
        let messages = vec![message("user", "hello"), message("assistant", "hi")];
        let agent_config = AgentMemoryConfig::default();

        engine
            .add_messages_full(AddMessagesRequest {
                messages: &messages,
                agent_config: &agent_config,
                user_id: "u1",
                scope_id: "scope1",
                session_id: "sess1",
                timestamp: None,
                gen_mem: false,
                gen_mem_with_history_msg_num: 2,
            })
            .await
            .expect("add messages");

        let first = engine
            .get_recent_messages(RecentMessagesRequest {
                user_id: "u1",
                scope_id: "scope1",
                session_id: "sess1",
                num: 10,
            })
            .await
            .expect("recent");
        assert_eq!(first.len(), 2);

        let other = engine
            .get_recent_messages(RecentMessagesRequest {
                user_id: "u1",
                scope_id: "scope1",
                session_id: "sess2",
                num: 10,
            })
            .await
            .expect("recent");
        assert!(other.is_empty(), "another session sees nothing");
    }

    #[tokio::test]
    async fn the_contract_trait_delegates_to_the_engine() {
        // `impl LongTermMemory` (`long_term_memory_contract.rs`).
        let engine: Arc<dyn LongTermMemoryContract> = Arc::new(engine().await);
        let messages = vec![message("user", "hello")];
        let agent_config = AgentMemoryConfig::default();

        engine
            .add_messages(AddMessagesRequest {
                messages: &messages,
                agent_config: &agent_config,
                user_id: "u1",
                scope_id: "scope1",
                session_id: "sess1",
                timestamp: None,
                gen_mem: false,
                gen_mem_with_history_msg_num: 2,
            })
            .await
            .expect("add messages");

        let results = engine
            .search_user_mem(MemorySearchRequest {
                query: "hello",
                num: 5,
                user_id: "u1",
                scope_id: "scope1",
                threshold: 0.3,
            })
            .await
            .expect("search");
        assert!(results.is_empty());

        let summaries = engine
            .search_user_history_summary(MemorySearchRequest {
                query: "hello",
                num: 5,
                user_id: "u1",
                scope_id: "scope1",
                threshold: 0.3,
            })
            .await
            .expect("search");
        assert!(summaries.is_empty());
    }

    #[tokio::test]
    async fn the_search_events_fire_around_a_search() {
        // `MEMORY_SEARCH_STARTED` (before) and `MEMORY_SEARCH_FINISHED` (after,
        // `:1016-1019`) — the sink sees both (divergence 10).
        struct RecordingSink {
            seen: Mutex<Vec<(MemoryEvent, MemoryEventPayload)>>,
        }

        #[async_trait]
        impl MemoryEventSink for RecordingSink {
            async fn emit(&self, event: MemoryEvent, payload: MemoryEventPayload) {
                self.seen.lock().expect("lock").push((event, payload));
            }
        }

        let mut engine = engine().await;
        let sink = Arc::new(RecordingSink {
            seen: Mutex::new(Vec::new()),
        });
        engine.set_event_sink(sink.clone());

        engine
            .search_user_mem(MemorySearchRequest {
                query: "hello",
                num: 5,
                user_id: "u1",
                scope_id: "scope1",
                threshold: 0.3,
            })
            .await
            .expect("search");

        let seen = sink.seen.lock().expect("lock");
        assert_eq!(seen.len(), 2);
        assert_eq!(seen[0].0, MemoryEvent::SearchStarted);
        assert_eq!(seen[0].1["query"], Value::from("hello"));
        assert_eq!(seen[1].0, MemoryEvent::SearchFinished);
        assert_eq!(seen[1].1["search_type"], Value::from("user_mem"));
        assert_eq!(seen[1].1["result_count"], Value::from(0));
    }

    #[tokio::test]
    async fn delete_mem_by_id_reports_the_deletion() {
        // `@_fw.emit_before(MemoryEvents.MEMORY_DELETED)` (`:791`) and the
        // write-manager route (the index holds no such id, so the manager
        // answers without a write).
        struct CountingSink {
            seen: AtomicUsize,
        }

        #[async_trait]
        impl MemoryEventSink for CountingSink {
            async fn emit(&self, _event: MemoryEvent, _payload: MemoryEventPayload) {
                self.seen.fetch_add(1, Ordering::SeqCst);
            }
        }

        let mut engine = engine().await;
        engine.set_event_sink(Arc::new(CountingSink {
            seen: AtomicUsize::new(0),
        }));

        engine
            .delete_mem_by_id("m1", "u1", "scope1")
            .await
            .expect("delete");
        engine
            .delete_mem_by_user_id("u1", "scope1")
            .await
            .expect("delete");
        engine
            .update_mem_by_id(UpdateMemRequest {
                mem_id: "m1",
                memory: "new text",
                user_id: "u1",
                scope_id: "scope1",
            })
            .await
            .expect("update");
    }

    /// `test_delete_mem_by_id_write_manager_not_init` — a manager-less engine
    /// answers the delete error, not a panic (`:791-825`).
    #[tokio::test]
    async fn delete_mem_by_id_without_a_write_manager_is_the_delete_error() {
        let mut engine = engine().await;
        engine.write_manager = None;

        let error = engine
            .delete_mem_by_id("mem123", "u1", "scope1")
            .await
            .expect_err("no write manager");
        // `MEMORY_DELETE_MEMORY_EXECUTION_ERROR` (`:810-825`).
        assert_eq!(error.code(), 158003);
        assert_eq!(
            error.params().get("error_msg"),
            Some(&Value::from("write manager is not initialized"))
        );
    }

    #[tokio::test]
    async fn variables_read_back_through_the_search_manager() {
        // `get_variables` (`:875-925`) over the variable manager the engine
        // configured; nothing is stored yet, so every shape is empty.
        let engine = engine().await;
        assert!(engine
            .get_variables(VariableNames::All, "u1", "scope1")
            .await
            .expect("all")
            .is_empty());

        let single = engine
            .get_variables(VariableNames::One("city"), "u1", "scope1")
            .await
            .expect("one");
        assert_eq!(single, BTreeMap::from([("city".to_string(), None)]));

        let many = engine
            .get_variables(
                VariableNames::Many(&["city".to_string(), "lang".to_string()]),
                "u1",
                "scope1",
            )
            .await
            .expect("many");
        assert_eq!(many.len(), 2);
        assert_eq!(many["lang"], None);

        assert!(engine
            .delete_variables(&["city".to_string()], "u1", "scope1")
            .await
            .expect("delete"));
    }

    #[tokio::test]
    async fn user_mem_total_num_and_the_page_are_empty_before_a_write() {
        // `user_mem_total_num` (`:1162`) and `get_user_mem_by_page` (`:1188`).
        let engine = engine().await;
        assert_eq!(
            engine
                .user_mem_total_num("u1", "scope1")
                .await
                .expect("total"),
            0
        );
        assert!(engine
            .get_user_mem_by_page(UserMemPageRequest {
                user_id: "u1",
                scope_id: "scope1",
                page_size: 10,
                page_idx: 1,
                memory_type: MemoryType::Unknown,
            })
            .await
            .expect("page")
            .is_empty());
    }

    #[tokio::test]
    async fn migrate_between_indices_copies_the_documents() {
        // `migrate_between_indices` (`:218-264`).
        let source = InMemoryMemoryIndex::new();
        source.set_embedding_model(Arc::new(DeterministicEmbedding::new(4)));
        source
            .add_memories(
                "u1",
                "scope1",
                &[MemoryDoc {
                    id: "m1".to_string(),
                    text: "likes tea".to_string(),
                    type_: MemoryType::UserProfile.as_str().to_string(),
                    timestamp: Utc::now(),
                    fields: BTreeMap::new(),
                }],
            )
            .await
            .expect("add");

        let target = InMemoryMemoryIndex::new();
        target.set_embedding_model(Arc::new(DeterministicEmbedding::new(4)));
        LongTermMemory::migrate_between_indices(&source, &target)
            .await
            .expect("migrate");

        let documents = target
            .list_memories(MemoryIndexListRequest {
                user_id: "u1",
                scope_id: "scope1",
                offset: 0,
                limit: 10,
                mem_types: None,
            })
            .await
            .expect("list");
        assert_eq!(documents.len(), 1);
        assert_eq!(documents[0].id, "m1");
        assert_eq!(documents[0].text, "likes tea");
        // The source is untouched (`:239-241`).
        assert_eq!(source.len(), 1);
    }
}
