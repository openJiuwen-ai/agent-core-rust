//! `SearchManager` — the port of
//! `openjiuwen/core/memory/manage/search/search_manager.py`.
//!
//! The read side of the engine: it holds the same manager map the write side
//! holds (`long_term_memory.py:332-338`) and answers four kinds of query — the
//! scored fan-out [`SearchManager::search`], the paginated
//! [`SearchManager::list_user_mem`], and the three type-specific listings the
//! engine's public API exposes (profile, summaries, variables).
//!
//! # Divergences (documented)
//!
//! 1. **`crypto_key` is dropped.** Upstream stores it (`:36`) and never reads
//!    it — the managers it holds carry their own codec — the same drop
//!    `SummaryManager` and `FragmentMemoryManager` take.
//! 2. **`isinstance(manager, XManager)` is a typed direct reference, not
//!    [`std::any::Any::downcast_ref`].** The same `openjiuwen-core` is
//!    statically linked into both the core and the memory `.so`; a `TypeId`
//!    computed in one copy does not match the other's, so an Any-downcast on
//!    the read path silently rejects a borrowed engine's managers (the
//!    cross-`.so` rail bridge hits exactly this on `get_variables`). The three
//!    type-specific calls therefore go through typed fields
//!    ([`SearchManager::with_typed_managers`]) injected by the engine builder,
//!    which runs in the same `.so` as the manager objects:
//!    `list_user_profile` (`:129`), `list_user_summary` (`:147`),
//!    `get_user_variable` / `get_all_user_variable` (`:163`, `:182`).
//! 3. **`set(self.managers.values())` and the `used_types` grouping are ported
//!    with identity semantics** — [`unique_managers`] (base divergence 8) for
//!    the first, `Arc::ptr_eq` for the second, where upstream's `dict` keys
//!    managers by identity because `BaseMemoryManager` defines no `__eq__`
//!    (`:67`).
//! 4. **`SearchParams` is a plain struct.** Upstream's pydantic model validates
//!    on construction and carries three field defaults (`:23-25`); the port's
//!    [`SearchParams`] keeps them as `#[serde(default)]` for deserialization and
//!    spells them out in [`SearchParams::new`]. `top_k` is `i64` (Python's
//!    `int`), `threshold` is `f64`.
//! 5. **`if not self.memory_index: raise` (`:101-106`) has no counterpart.** The
//!    index is injected and non-optional (base divergence 3's reasoning), and
//!    upstream's own engine never builds this manager without one
//!    (`long_term_memory.py:247-256`).
//! 6. **The `score` of a result is read leniently** (fragment divergence 9):
//!    upstream indexes `item["score"]` in both the sort and the threshold
//!    filter (`:88-89`); the port answers `0.0` for a dict without one, which a
//!    `threshold` above zero then drops.
//! 7. **`info`/`debug` tracing is dropped** — this file has none — and so is
//!    `get_user_variable`'s unreachable `if res is None` (`:171-172`): the
//!    variable manager's `query_variable` always answers a map.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::common::exception::{BaseError, StatusCode};
use crate::memory::long_term::manage::index::base_memory_manager::{
    ManagerSearchRequest, MemoryManager, manager_error, sort_by_score_desc,
    truncate_like_python_slice, unique_managers,
};
use crate::memory::long_term::manage::index::fragment_memory_manager::{
    DEFAULT_LIST_BATCH_SIZE, DEFAULT_LIST_OFFSET, FRAGMENT_MEMORY_TYPE, FragmentMemoryManager,
};
use crate::memory::long_term::manage::index::summary_manager::SummaryManager;
use crate::memory::long_term::manage::index::variable_manager::VariableManager;
use crate::memory::long_term::manage::mem_model::memory_unit::MemoryType;
use crate::store::index::{BaseMemoryIndex, MemoryIndexListRequest};

/// `all_mem_manager_list = [item.value for item in MemoryType]` (`:29`) — every
/// type a caller may name in `search_type`, including `unknown` (which no
/// manager is ever registered under, so naming it passes the first check and
/// fails the second).
pub const ALL_MEM_MANAGER_LIST: [&str; 6] = [
    MemoryType::UserProfile.as_str(),
    MemoryType::SemanticMemory.as_str(),
    MemoryType::EpisodicMemory.as_str(),
    MemoryType::Variable.as_str(),
    MemoryType::Summary.as_str(),
    MemoryType::Unknown.as_str(),
];

/// `top_k: int = 5` (`:23`).
pub const DEFAULT_TOP_K: i64 = 5;
/// `threshold: float = 0.3` (`:24`).
pub const DEFAULT_THRESHOLD: f64 = 0.3;
/// The `memory_type` the three fragment listings report under (`:126`, `:131`).
pub const FRAGMENT_MEMORY_LISTING: &str = "fragment_memory";

/// Python `SearchParams` (`search_manager.py:19-25`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SearchParams {
    /// `user_id` — required upstream.
    pub user_id: String,
    /// `scope_id` — required upstream.
    pub scope_id: String,
    /// `query` — required upstream.
    pub query: String,
    /// `top_k`, default [`DEFAULT_TOP_K`].
    #[serde(default = "default_top_k")]
    pub top_k: i64,
    /// `threshold`, default [`DEFAULT_THRESHOLD`] — the score a hit must reach
    /// to be returned.
    #[serde(default = "default_threshold")]
    pub threshold: f64,
    /// `search_type`, default `None` — the memory types to search, or every
    /// registered manager.
    #[serde(default)]
    pub search_type: Option<Vec<String>>,
}

fn default_top_k() -> i64 {
    DEFAULT_TOP_K
}

fn default_threshold() -> f64 {
    DEFAULT_THRESHOLD
}

impl SearchParams {
    /// `SearchParams(user_id=…, scope_id=…, query=…)` (`:20-22`) — the three
    /// required fields, the two defaults, and no `search_type`.
    pub fn new(
        user_id: impl Into<String>,
        scope_id: impl Into<String>,
        query: impl Into<String>,
    ) -> Self {
        Self {
            user_id: user_id.into(),
            scope_id: scope_id.into(),
            query: query.into(),
            top_k: DEFAULT_TOP_K,
            threshold: DEFAULT_THRESHOLD,
            search_type: None,
        }
    }
}

/// Python `SearchManager` (`search_manager.py:28`).
pub struct SearchManager {
    /// `self.managers` (`:35`) — the map the write side holds too.
    managers: BTreeMap<String, Arc<dyn MemoryManager>>,
    /// 跨 .so 安全的三个类型化直引用。同一 `openjiuwen-core` 会静态链接进
    /// core 与 memory 两个 .so，`std::any::TypeId` 在两份拷贝间不保证一致，
    /// Any-downcast 经桥（rail 直调引擎读路径）会恒失败——真机回归曾因此
    /// 静默丢失全部变量召回。三个类型化列举改走这里，downcast 仅保留在
    /// 与 manager 对象同 .so 的构造期（`with_typed_managers`）。
    fragment: Option<Arc<FragmentMemoryManager>>,
    summary: Option<Arc<SummaryManager>>,
    variable: Option<Arc<VariableManager>>,
    /// `self.memory_index` (`:37`) — read by `list_user_mem` (`:108-110`).
    memory_index: Arc<dyn BaseMemoryIndex>,
}

impl SearchManager {
    /// `SearchManager(managers, crypto_key, memory_index)` (`:31-37`) — the key
    /// is dropped (divergence 1).
    pub fn new(
        managers: BTreeMap<String, Arc<dyn MemoryManager>>,
        memory_index: Arc<dyn BaseMemoryIndex>,
    ) -> Self {
        Self {
            managers,
            fragment: None,
            summary: None,
            variable: None,
            memory_index,
        }
    }

    /// 注入三个类型化直引用（引擎构建期调用——与 manager 对象同 .so，
    /// 此处的类型对应关系可信）。见字段声明的跨 .so 说明。
    pub fn with_typed_managers(
        mut self,
        fragment: Option<Arc<FragmentMemoryManager>>,
        summary: Option<Arc<SummaryManager>>,
        variable: Option<Arc<VariableManager>>,
    ) -> Self {
        self.fragment = fragment;
        self.summary = summary;
        self.variable = variable;
        self
    }

    /// `search` (`:39-89`) — the fan-out, merged by score, thresholded and
    /// truncated.
    ///
    /// `search_type` is validated twice upstream (divergence 2 of the plan's
    /// §5.1 note for this file): every name must be a known type (`:48-55`),
    /// and every one must have a manager (`:58-65`). The types are then grouped
    /// by manager, so a manager owning two of them is asked once, with both.
    pub async fn search(&self, params: &SearchParams) -> Result<Option<Vec<Value>>, BaseError> {
        let user_id = params.user_id.as_str();
        let scope_id = params.scope_id.as_str();
        let query = params.query.as_str();
        let top_k = params.top_k;
        let threshold = params.threshold;

        let grouped = match &params.search_type {
            None => None,
            Some(search_type) => {
                // `:48-55` — a name that is not a memory type at all.
                for name in search_type {
                    if !ALL_MEM_MANAGER_LIST.contains(&name.as_str()) {
                        return Err(manager_error(
                            StatusCode::MemoryGetMemoryExecutionError,
                            name,
                            format!("{name} is not a valid search type"),
                        ));
                    }
                }
                Some(self.group_by_manager(search_type)?)
            }
        };

        let mut result: Vec<Value> = Vec::new();
        match grouped {
            // `:72-76` — no `search_type`: every distinct manager, each
            // searching its own types.
            None => {
                for manager in unique_managers(&self.managers) {
                    let found = manager
                        .search(ManagerSearchRequest {
                            user_id,
                            scope_id,
                            query,
                            top_k,
                            mem_types: None,
                        })
                        .await?;
                    if let Some(found) = found {
                        result.extend(found);
                    }
                }
            }
            // `:78-84` — the named types: one call per manager, carrying the
            // types it owns.
            Some(grouped) => {
                for (manager, types) in grouped {
                    let found = manager
                        .search(ManagerSearchRequest {
                            user_id,
                            scope_id,
                            query,
                            top_k,
                            mem_types: Some(&types),
                        })
                        .await?;
                    // `if res:` (`:83`) — an empty answer is falsy.
                    if let Some(found) = found {
                        if !found.is_empty() {
                            result.extend(found);
                        }
                    }
                }
            }
        }

        // `:86-89` — sorted only when there is more than one page's worth, then
        // filtered and truncated.
        if result.len() as i64 > top_k {
            sort_by_score_desc(&mut result);
        }
        let mut result: Vec<Value> = result
            .into_iter()
            .filter(|item| item.get("score").and_then(Value::as_f64).unwrap_or(0.0) >= threshold)
            .collect();
        truncate_like_python_slice(&mut result, top_k);
        Ok(Some(result))
    }

    /// `list_user_mem` (`:91-120`) — a page of the scope's documents, of one
    /// type or of all of them.
    ///
    /// `nums` is both the page size and the page multiplier: `start = nums *
    /// (pages - 1)` (`:100`). An absent `mem_type` passes an empty type list,
    /// which the index reads as "no filter".
    pub async fn list_user_mem(
        &self,
        user_id: &str,
        scope_id: &str,
        nums: i64,
        pages: i64,
        mem_type: Option<&str>,
    ) -> Result<Vec<Value>, BaseError> {
        let start = nums * (pages - 1);
        let mem_types: Vec<String> = mem_type
            .map(|name| vec![name.to_string()])
            .unwrap_or_default();
        let memories = self
            .memory_index
            .list_memories(MemoryIndexListRequest {
                user_id,
                scope_id,
                offset: start,
                limit: nums,
                mem_types: Some(&mem_types),
            })
            .await?;

        Ok(memories
            .iter()
            .map(|doc| {
                // `{…fixed…, **res.fields}` (`:111-119`) — the document's own
                // fields are spread last and may overwrite the fixed keys.
                let mut entry = Map::new();
                entry.insert("id".to_string(), json!(doc.id));
                entry.insert("user_id".to_string(), json!(user_id));
                entry.insert("scope_id".to_string(), json!(scope_id));
                entry.insert("mem".to_string(), json!(doc.text));
                entry.insert("mem_type".to_string(), json!(doc.type_));
                entry.insert("timestamp".to_string(), json!(doc.timestamp));
                for (key, value) in &doc.fields {
                    entry.insert(key.clone(), value.clone());
                }
                Value::Object(entry)
            })
            .collect())
    }

    /// `list_user_profile` (`:122-138`) — the user-profile fragments, from the
    /// typed fragment manager (the three fragment keys' single object).
    pub async fn list_user_profile(
        &self,
        user_id: &str,
        scope_id: &str,
    ) -> Result<Vec<Value>, BaseError> {
        let fragment = self.fragment.as_deref().ok_or_else(|| {
            manager_error(
                StatusCode::MemoryGetMemoryExecutionError,
                FRAGMENT_MEMORY_LISTING,
                "fragment memory manager not inited",
            )
        })?;
        // Upstream calls it with no arguments (`:135-138`), so the manager's own
        // defaults apply.
        fragment
            .list_fragment_memories(
                user_id,
                scope_id,
                DEFAULT_LIST_OFFSET,
                DEFAULT_LIST_BATCH_SIZE,
                None,
            )
            .await
    }

    /// `list_user_summary` (`:140-154`) — the scope's summaries, from the
    /// summary manager.
    pub async fn list_user_summary(
        &self,
        user_id: &str,
        scope_id: &str,
    ) -> Result<Vec<Value>, BaseError> {
        let name = MemoryType::Summary.as_str();
        let summary = self.summary.as_deref().ok_or_else(|| {
            manager_error(
                StatusCode::MemoryGetMemoryExecutionError,
                name,
                format!("{name} memory manager not inited"),
            )
        })?;
        summary
            .list_user_summary(
                user_id,
                scope_id,
                DEFAULT_LIST_OFFSET,
                DEFAULT_LIST_BATCH_SIZE,
            )
            .await
    }

    /// `get_user_variable` (`:156-173`) — one variable's value, `None` when it
    /// is not stored.
    ///
    /// A blank `var_name` takes the variable manager's prefix branch, which
    /// answers every variable; the name is then not among the keys, so the
    /// answer is `None` — the case upstream's own tests pin
    /// (`test_search_manager.py:94-145`).
    pub async fn get_user_variable(
        &self,
        user_id: &str,
        scope_id: &str,
        var_name: &str,
    ) -> Result<Option<String>, BaseError> {
        let variables = self
            .variable_manager()?
            .query_variable(user_id, scope_id, Some(var_name), None)
            .await?;
        Ok(variables.get(var_name).cloned().flatten())
    }

    /// `get_all_user_variable` (`:175-188`) — every variable of the scope.
    pub async fn get_all_user_variable(
        &self,
        user_id: &str,
        scope_id: &str,
    ) -> Result<BTreeMap<String, Option<String>>, BaseError> {
        self.variable_manager()?
            .query_variable(user_id, scope_id, None, None)
            .await
    }

    /// `used_types` (`:57-69`) — the named types grouped by the manager that
    /// owns them, in first-seen order.
    ///
    /// Every name is a memory type by now (the caller checked), so the only
    /// failure here is a type the engine did not register a manager for.
    fn group_by_manager(
        &self,
        search_type: &[String],
    ) -> Result<Vec<(Arc<dyn MemoryManager>, Vec<String>)>, BaseError> {
        let mut grouped: Vec<(Arc<dyn MemoryManager>, Vec<String>)> = Vec::new();
        for name in search_type {
            let Some(manager) = self.managers.get(name) else {
                return Err(manager_error(
                    StatusCode::MemoryGetMemoryExecutionError,
                    name,
                    format!("{name} memory manager not inited"),
                ));
            };
            match grouped
                .iter_mut()
                .find(|(kept, _)| Arc::ptr_eq(kept, manager))
            {
                Some((_, types)) => types.push(name.clone()),
                None => grouped.push((Arc::clone(manager), vec![name.clone()])),
            }
        }
        Ok(grouped)
    }

    /// The variable manager, or the error upstream raises when it is missing or
    /// is some other manager (`:157-168`, `:176-187`).
    fn variable_manager(&self) -> Result<&VariableManager, BaseError> {
        let name = MemoryType::Variable.as_str();
        self.variable.as_deref().ok_or_else(|| {
            manager_error(
                StatusCode::MemoryGetMemoryExecutionError,
                name,
                format!("{name} memory manager not inited"),
            )
        })
    }
}

// 本模块用例直接构造 sqlite 后端（`SqliteKVStore` / `SqliteDbStore`）⇒ 随
// `store-sqlite` 刀出图（§4.4）：关刀时该后端类型不存在，本模块无编译单元。
#[cfg(all(test, feature = "store-sqlite"))]
mod tests {
    use super::*;
    use std::sync::Mutex;

    use async_trait::async_trait;

    use crate::memory::long_term::manage::index::summary_manager::SummaryManager;
    use crate::memory::long_term::manage::mem_model::memory_unit::{
        BaseMemoryUnit, FragmentMemoryUnit, SummaryUnit, VariableUnit,
    };
    use crate::store::kv::BaseKVStore;
    use crate::store::kv::sqlite::SqliteKVStore;
    use crate::store::testing::{DeterministicEmbedding, InMemoryMemoryIndex};

    use crate::memory::long_term::common::kv_prefix_registry::KvPrefixRegistry;

    /// A manager that records the searches it received and answers a fixed
    /// score per call.
    struct ScoringManager {
        mem_type: &'static str,
        score: f64,
        calls: Arc<Mutex<Vec<String>>>,
    }

    #[async_trait]
    impl MemoryManager for ScoringManager {
        fn mem_type(&self) -> &str {
            self.mem_type
        }

        fn as_any(&self) -> &dyn std::any::Any {
            self
        }

        async fn add_memories(
            &self,
            _request: crate::memory::long_term::manage::index::base_memory_manager::AddMemoriesRequest<'_>,
        ) -> Result<Vec<BaseMemoryUnit>, BaseError> {
            Ok(Vec::new())
        }

        async fn update(
            &self,
            _user_id: &str,
            _scope_id: &str,
            _mem_id: &str,
            _new_memory: &str,
        ) -> Result<Option<bool>, BaseError> {
            Ok(None)
        }

        async fn delete(
            &self,
            _user_id: &str,
            _scope_id: &str,
            _mem_id: &str,
        ) -> Result<Option<bool>, BaseError> {
            Ok(None)
        }

        async fn delete_by_user_id(
            &self,
            _user_id: &str,
            _scope_id: &str,
        ) -> Result<Option<bool>, BaseError> {
            Ok(None)
        }

        async fn get(
            &self,
            _user_id: &str,
            _scope_id: &str,
            _mem_id: &str,
        ) -> Result<Option<Value>, BaseError> {
            Ok(None)
        }

        async fn search(
            &self,
            request: ManagerSearchRequest<'_>,
        ) -> Result<Option<Vec<Value>>, BaseError> {
            let types = request
                .mem_types
                .map(|types| types.join(","))
                .unwrap_or_else(|| "all".to_string());
            self.calls
                .lock()
                .expect("lock")
                .push(format!("{}:{types}", self.mem_type));
            Ok(Some(vec![json!({
                "id": format!("{}-hit", self.mem_type),
                "mem": request.query,
                "mem_type": self.mem_type,
                "score": self.score,
            })]))
        }
    }

    fn index() -> Arc<dyn BaseMemoryIndex> {
        let index = InMemoryMemoryIndex::new();
        index.set_embedding_model(Arc::new(DeterministicEmbedding::new(4)));
        Arc::new(index)
    }

    fn kv_store() -> Arc<dyn BaseKVStore> {
        Arc::new(SqliteKVStore::new(":memory:").expect("in-memory sqlite"))
    }

    fn fragment_unit(mem_id: &str, content: &str) -> FragmentMemoryUnit {
        FragmentMemoryUnit {
            mem_type: MemoryType::UserProfile,
            mem_id: mem_id.to_string(),
            content: content.to_string(),
            message_mem_id: None,
            timestamp: String::new(),
            operation_type: None,
        }
    }

    /// The engine's map (`long_term_memory.py:332-338`) with a scoring double on
    /// every key: one fragment manager under the three fragment keys — identity
    /// is what makes the fan-out ask it once (base divergence 8) — and one
    /// double each under `variable` and `summary`, at 0.4 and 0.2 so the
    /// threshold and the score order are both observable.
    fn scoring_map(calls: Arc<Mutex<Vec<String>>>) -> BTreeMap<String, Arc<dyn MemoryManager>> {
        let mut map: BTreeMap<String, Arc<dyn MemoryManager>> = BTreeMap::new();
        let fragment: Arc<dyn MemoryManager> = Arc::new(ScoringManager {
            mem_type: "fragment",
            score: 0.9,
            calls: Arc::clone(&calls),
        });
        for name in FRAGMENT_MEMORY_TYPE {
            map.insert(name.to_string(), Arc::clone(&fragment));
        }
        for (mem_type, score) in [("variable", 0.4), ("summary", 0.2)] {
            map.insert(
                mem_type.to_string(),
                Arc::new(ScoringManager {
                    mem_type,
                    score,
                    calls: Arc::clone(&calls),
                }),
            );
        }
        map
    }

    fn search_manager() -> (
        SearchManager,
        Arc<dyn BaseMemoryIndex>,
        Arc<Mutex<Vec<String>>>,
    ) {
        let index = index();
        let calls = Arc::new(Mutex::new(Vec::new()));
        (
            SearchManager::new(scoring_map(Arc::clone(&calls)), Arc::clone(&index)),
            index,
            calls,
        )
    }

    /// The same map with the engine's *real* variable and summary managers —
    /// the shape the three typed read calls need (with the typed handles
    /// injected, cross-`.so` reads no longer rely on Any-downcast).
    fn engine_map(
        index: &Arc<dyn BaseMemoryIndex>,
    ) -> (SearchManager, Arc<VariableManager>, Arc<SummaryManager>) {
        let mut map: BTreeMap<String, Arc<dyn MemoryManager>> = BTreeMap::new();
        let variables = Arc::new(VariableManager::new(
            kv_store(),
            Vec::new(),
            &KvPrefixRegistry::new(),
        ));
        map.insert(
            MemoryType::Variable.as_str().to_string(),
            Arc::clone(&variables) as Arc<dyn MemoryManager>,
        );
        let summaries = Arc::new(SummaryManager::new(Arc::clone(index)));
        map.insert(
            MemoryType::Summary.as_str().to_string(),
            Arc::clone(&summaries) as Arc<dyn MemoryManager>,
        );
        (
            SearchManager::new(map, Arc::clone(index)).with_typed_managers(
                None,
                Some(Arc::clone(&summaries)),
                Some(Arc::clone(&variables)),
            ),
            variables,
            summaries,
        )
    }

    #[tokio::test]
    async fn search_without_a_type_asks_each_distinct_manager_once() {
        // `:72-76` — the fragment manager answers under three keys but is asked
        // once (base divergence 8).
        let (manager, _index, calls) = search_manager();

        let results = manager
            .search(&SearchParams::new("u1", "s1", "tea"))
            .await
            .expect("search")
            .expect("some");

        // Three distinct managers, in this map's key order: `episodic_memory`
        // reaches the fragment manager, `semantic_memory` and `user_profile`
        // reach it again and are skipped, `summary` and `variable` follow.
        assert_eq!(
            calls.lock().expect("lock").clone(),
            vec![
                "fragment:all".to_string(),
                "summary:all".to_string(),
                "variable:all".to_string(),
            ]
        );
        // The default threshold is 0.3, so the summary's 0.2 falls away and the
        // two survivors come back by descending score.
        assert_eq!(results.len(), 2);
        assert_eq!(results[0]["id"], json!("fragment-hit"));
        assert_eq!(results[1]["id"], json!("variable-hit"));
    }

    #[tokio::test]
    async fn search_with_a_type_groups_by_manager_and_filters_by_threshold() {
        // `:48-69`, `:78-89`.
        let (manager, _index, calls) = search_manager();
        let mut params = SearchParams::new("u1", "s1", "tea");
        params.search_type = Some(vec![
            MemoryType::UserProfile.as_str().to_string(),
            MemoryType::EpisodicMemory.as_str().to_string(),
            MemoryType::SemanticMemory.as_str().to_string(),
            MemoryType::Summary.as_str().to_string(),
        ]);

        let results = manager
            .search(&params)
            .await
            .expect("search")
            .expect("some");
        // One call for the fragment manager, carrying all three of its types,
        // and one for the summary manager.
        assert_eq!(
            calls.lock().expect("lock").clone(),
            vec![
                "fragment:user_profile,episodic_memory,semantic_memory".to_string(),
                "summary:summary".to_string(),
            ]
        );
        // The summary's 0.2 is under the default threshold; the fragment's 0.9
        // survives.
        assert_eq!(results.len(), 1);
        assert_eq!(results[0]["id"], json!("fragment-hit"));

        // A looser threshold lets the summary through, ordered by score.
        let mut loose = params.clone();
        loose.threshold = 0.1;
        let results = manager.search(&loose).await.expect("search").expect("some");
        assert_eq!(results.len(), 2);
        assert_eq!(results[1]["id"], json!("summary-hit"));

        // A stricter one drops even the fragment hit.
        let mut strict = params.clone();
        strict.threshold = 0.95;
        let results = manager
            .search(&strict)
            .await
            .expect("search")
            .expect("some");
        assert!(results.is_empty());
    }

    #[tokio::test]
    async fn a_type_that_is_not_a_memory_type_is_rejected() {
        // `:48-55`.
        let (manager, _index, _calls) = search_manager();
        let mut params = SearchParams::new("u1", "s1", "tea");
        params.search_type = Some(vec!["not_a_type".to_string()]);

        let err = manager.search(&params).await.expect_err("invalid type");
        assert_eq!(err.code(), 158005);
        assert_eq!(err.params().get("memory_type"), Some(&json!("not_a_type")));
        assert!(err.to_string().contains("is not a valid search type"));
    }

    #[tokio::test]
    async fn a_type_with_no_manager_is_rejected() {
        // `:58-65` — `unknown` is a memory type but no manager owns it.
        let (manager, _index, _calls) = search_manager();
        let mut params = SearchParams::new("u1", "s1", "tea");
        params.search_type = Some(vec![MemoryType::Unknown.as_str().to_string()]);

        let err = manager.search(&params).await.expect_err("no manager");
        assert_eq!(err.code(), 158005);
        assert!(err.to_string().contains("memory manager not inited"));
    }

    #[tokio::test]
    async fn the_search_is_truncated_to_top_k() {
        // `:87-89`.
        let (manager, _index, _calls) = search_manager();
        let mut params = SearchParams::new("u1", "s1", "tea");
        params.top_k = 1;

        let results = manager
            .search(&params)
            .await
            .expect("search")
            .expect("some");
        assert_eq!(results.len(), 1);
        assert_eq!(results[0]["id"], json!("fragment-hit"));
    }

    #[tokio::test]
    async fn list_user_profile_without_a_typed_fragment_manager_is_not_inited() {
        // `:122-138`. The map's fragment keys hold scoring doubles, and no typed
        // handle was injected — the listing must answer "not inited" rather than
        // consult the doubles (the typed field is the single source of truth,
        // cross-.so safe where an Any-downcast is not).
        let (manager, _index, _calls) = search_manager();
        let err = manager
            .list_user_profile("u1", "s1")
            .await
            .expect_err("not inited");
        assert!(
            err.to_string()
                .contains("fragment memory manager not inited")
        );
    }

    #[tokio::test]
    async fn list_user_profile_reads_through_a_real_fragment_manager() {
        // `:122-138` — the same call, with the engine's real manager in place.
        let index = index();
        let mut map: BTreeMap<String, Arc<dyn MemoryManager>> = BTreeMap::new();
        let fragment = Arc::new(FragmentMemoryManager::new(Arc::clone(&index)));
        for name in FRAGMENT_MEMORY_TYPE {
            map.insert(
                name.to_string(),
                Arc::clone(&fragment) as Arc<dyn MemoryManager>,
            );
        }
        let manager = SearchManager::new(map, Arc::clone(&index)).with_typed_managers(
            Some(Arc::clone(&fragment)),
            None,
            None,
        );
        fragment
            .add_memories(
                crate::memory::long_term::manage::index::base_memory_manager::AddMemoriesRequest {
                    user_id: "u1",
                    scope_id: "s1",
                    memories: &BTreeMap::from([(
                        MemoryType::UserProfile.as_str().to_string(),
                        vec![BaseMemoryUnit::Fragment(fragment_unit("m1", "likes tea"))],
                    )]),
                    llm: None,
                },
            )
            .await
            .expect("add");

        let profile = manager.list_user_profile("u1", "s1").await.expect("list");
        assert_eq!(profile.len(), 1);
        assert_eq!(profile[0]["id"], json!("m1"));
        assert_eq!(profile[0]["mem"], json!("likes tea"));

        // Without the typed handle the listing is "not inited", regardless of
        // what the map keys hold (the typed field is the single source of truth).
        let mut incomplete: BTreeMap<String, Arc<dyn MemoryManager>> = BTreeMap::new();
        incomplete.insert(
            MemoryType::UserProfile.as_str().to_string(),
            Arc::clone(&fragment) as Arc<dyn MemoryManager>,
        );
        let partial = SearchManager::new(incomplete, Arc::clone(&index));
        let err = partial
            .list_user_profile("u1", "s1")
            .await
            .expect_err("not inited");
        assert!(
            err.to_string()
                .contains("fragment memory manager not inited")
        );
    }

    #[tokio::test]
    async fn list_user_summary_reads_through_the_summary_manager() {
        // `:140-154`.
        let index = index();
        let (manager, _variables, summaries) = engine_map(&index);
        summaries
            .add_memories(
                crate::memory::long_term::manage::index::base_memory_manager::AddMemoriesRequest {
                    user_id: "u1",
                    scope_id: "s1",
                    memories: &BTreeMap::from([(
                        MemoryType::Summary.as_str().to_string(),
                        vec![BaseMemoryUnit::Summary(SummaryUnit::new(
                            "s1",
                            "a summary",
                            None,
                            "",
                        ))],
                    )]),
                    llm: None,
                },
            )
            .await
            .expect("add");

        let listed = manager.list_user_summary("u1", "s1").await.expect("list");
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0]["id"], json!("s1"));
    }

    #[tokio::test]
    async fn list_user_summary_without_a_typed_summary_manager_is_not_inited() {
        // `:147-152`. The map's summary key holds a scoring double, but the
        // typed handle decides: none injected → "not inited" (an Any-downcast
        // would be cross-.so unreliable, see the module docs).
        let index = index();
        let mut map: BTreeMap<String, Arc<dyn MemoryManager>> = BTreeMap::new();
        map.insert(
            MemoryType::Summary.as_str().to_string(),
            Arc::new(ScoringManager {
                mem_type: "summary",
                score: 0.5,
                calls: Arc::new(Mutex::new(Vec::new())),
            }),
        );
        let manager = SearchManager::new(map, index);

        let err = manager
            .list_user_summary("u1", "s1")
            .await
            .expect_err("not inited");
        assert!(err.to_string().contains("summary memory manager not inited"));
    }

    #[tokio::test]
    async fn the_variable_calls_read_through_the_variable_manager() {
        // `:156-188`.
        let index = index();
        let (manager, variables, _summaries) = engine_map(&index);
        variables
            .add_memories(
                crate::memory::long_term::manage::index::base_memory_manager::AddMemoriesRequest {
                    user_id: "u1",
                    scope_id: "s1",
                    memories: &BTreeMap::from([(
                        MemoryType::Variable.as_str().to_string(),
                        vec![BaseMemoryUnit::Variable(VariableUnit::new(
                            "city", "Berlin",
                        ))],
                    )]),
                    llm: None,
                },
            )
            .await
            .expect("add");

        assert_eq!(
            manager
                .get_user_variable("u1", "s1", "city")
                .await
                .expect("get"),
            Some("Berlin".to_string())
        );
        // A blank name takes the prefix branch, which has no such key
        // (`test_search_manager.py:94-145`).
        assert_eq!(
            manager
                .get_user_variable("u1", "s1", "")
                .await
                .expect("get"),
            None
        );
        assert_eq!(
            manager
                .get_user_variable("u1", "s1", "absent")
                .await
                .expect("get"),
            None
        );

        let all = manager
            .get_all_user_variable("u1", "s1")
            .await
            .expect("all");
        assert_eq!(all.len(), 1);
        assert_eq!(all["city"], Some("Berlin".to_string()));
    }

    #[tokio::test]
    async fn variable_calls_without_a_typed_variable_manager_are_not_inited() {
        // `:163-168`. The map's variable key holds a scoring double, but the
        // typed handle decides: none injected → "not inited" (an Any-downcast
        // would be cross-.so unreliable, see the module docs).
        let index = index();
        let mut map: BTreeMap<String, Arc<dyn MemoryManager>> = BTreeMap::new();
        map.insert(
            MemoryType::Variable.as_str().to_string(),
            Arc::new(ScoringManager {
                mem_type: "variable",
                score: 0.5,
                calls: Arc::new(Mutex::new(Vec::new())),
            }),
        );
        let manager = SearchManager::new(map, index);

        let err = manager
            .get_user_variable("u1", "s1", "city")
            .await
            .expect_err("not inited");
        assert!(err.to_string().contains("variable memory manager not inited"));
    }

    #[tokio::test]
    async fn list_user_mem_pages_and_spreads_the_documents_fields() {
        // `:91-120`.
        let (manager, index, _calls) = search_manager();
        for (id, text) in [("m1", "a"), ("m2", "b"), ("m3", "c")] {
            index
                .add_memories(
                    "u1",
                    "s1",
                    &[crate::store::index::MemoryDoc {
                        id: id.to_string(),
                        text: text.to_string(),
                        type_: MemoryType::UserProfile.as_str().to_string(),
                        fields: BTreeMap::from([("source_id".to_string(), json!("src-1"))]),
                        ..Default::default()
                    }],
                )
                .await
                .expect("index add");
        }

        // Page 2 of pages of 2 (`nums=2`, `pages=2` → start 2).
        let page = manager
            .list_user_mem("u1", "s1", 2, 2, None)
            .await
            .expect("list");
        assert_eq!(page.len(), 1);
        assert_eq!(page[0]["user_id"], json!("u1"));
        assert_eq!(page[0]["scope_id"], json!("s1"));
        assert_eq!(page[0]["mem_type"], json!("user_profile"));
        // The document's own field is spread into the entry.
        assert_eq!(page[0]["source_id"], json!("src-1"));

        // One type only.
        let typed = manager
            .list_user_mem("u1", "s1", 10, 1, Some(MemoryType::Summary.as_str()))
            .await
            .expect("list");
        assert!(typed.is_empty());
    }
}
