//! `FragmentMemoryManager` — the port of
//! `openjiuwen/core/memory/manage/index/fragment_memory_manager.py`.
//!
//! The manager behind all three fragment types (`user_profile`,
//! `semantic_memory`, `episodic_memory`): it turns [`FragmentMemoryUnit`]s into
//! index documents, and it is the one manager that runs the pre-write conflict
//! check ([`MemUpdateChecker`]) before it writes.
//!
//! # Divergences (documented)
//!
//! 1. **The trait is [`MemoryManager`]** (base divergence 1); `mem_type`
//!    answers the literal `"fragment"` ([`FRAGMENT_MANAGER_MEM_TYPE`]) — not one
//!    of the three bucket keys it is registered under.
//! 2. **`_parse_timestamp` is the shared [`parse_timestamp`]** (base divergence
//!    7); `_convert_to_memory_doc` keeps upstream's conditional (`:108-109`,
//!    "now" only for an empty timestamp).
//! 3. **`crypto_key` is dropped.** Upstream stores it (`:58-61`) and never
//!    reads it — the index it holds carries the codec
//!    (`long_term_memory.py:300`) — the same drop `SummaryManager` takes.
//! 4. **`_remove_update_entries_from_process_result` is dropped, and with it
//!    upstream's dead branch.** It compares
//!    `process_result_dict[mem_id].operation_type == OperationType.UPDATE.value`
//!    — an enum field against a *string* (`:36-38`) — which is never true, so
//!    the function removes nothing ([`crate::memory::long_term::manage::mem_model::memory_unit`]
//!    divergence 4). The port keeps the observable behaviour: a unit that
//!    arrived as UPDATE and was deleted still comes back in the returned list.
//! 5. **`delete_memory_id_set` is a `BTreeSet`** where upstream's `set[str]`
//!    iterates in arbitrary order; the ids handed to `delete_memories` are
//!    therefore sorted. `process_result_dict` is an [`IndexMap`] because
//!    upstream's `dict` preserves insertion order and that order is what the
//!    method returns (`:146`, `:191`).
//! 6. **Upstream's `except Exception` → `_wrap_exception` is the port's `?`**
//!    (base divergence 4).
//! 7. **`_add_memory_to_store` is not mirrored.** It has no caller in the
//!    memory package — the write path goes through `add_memories` — and its
//!    three guards (empty user/scope/content, `:421-438`) have exact
//!    counterparts in [`validate_required_params`] and the `elif mem_content`
//!    test (`:374`). Its `debug` line is dropped with it.
//! 8. **`info`/`debug` tracing is dropped**; the `warning`s (`:45`, `:351`,
//!    `:366`) and the `error` at `:271` are kept.
//! 9. **The `score` of a result is read leniently.** Upstream indexes
//!    `item["score"]`; the port answers `0.0` for a dict without one.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use async_trait::async_trait;
use chrono::Utc;
use indexmap::IndexMap;
use serde_json::{Value, json};

use super::base_memory_manager::{
    AddMemoriesRequest, ManagerSearchRequest, MemoryManager, parse_timestamp, sort_by_score_desc,
    truncate_like_python_slice, validate_required_params,
};
use crate::common::exception::{BaseError, StatusCode};
use crate::memory::long_term::manage::mem_model::memory_unit::{
    BaseMemoryUnit, FragmentMemoryUnit, MemoryType, OperationType,
};
use crate::memory::long_term::manage::update::mem_update_checker::{
    DEFAULT_RETRIES, MemUpdateChecker, MemoryStatus,
};
use crate::models::model::Model;
use crate::store::index::{
    BaseMemoryIndex, MemoryDoc, MemoryIndexListRequest, MemoryIndexSearchRequest,
};

/// `FRAGMENT_MEMORY_TYPE` (`fragment_memory_manager.py:26-30`) — the three
/// buckets this manager owns, and the default `mem_types` of `search`.
pub const FRAGMENT_MEMORY_TYPE: [&str; 3] = [
    MemoryType::UserProfile.as_str(),
    MemoryType::SemanticMemory.as_str(),
    MemoryType::EpisodicMemory.as_str(),
];

/// `UPDATE_CHECK_OLD_MEMORY_NUM` (`:54`) — how many old memories the conflict
/// check is shown.
pub const UPDATE_CHECK_OLD_MEMORY_NUM: i64 = 5;
/// `UPDATE_CHECK_OLD_MEMORY_RELEVANCE_THRESHOLD` (`:55`) — the score above
/// which a search hit counts as an old memory for the check.
pub const UPDATE_CHECK_OLD_MEMORY_RELEVANCE_THRESHOLD: f64 = 0.75;
/// `self.mem_type = "fragment"` (`:62`) — the name the manager logs with.
pub const FRAGMENT_MANAGER_MEM_TYPE: &str = "fragment";
/// `offset: int = 0` (`:300`), the first default of `list_fragment_memories`
/// (the `DEFAULT_LIST_OFFSET` convention `SummaryManager` sets).
pub const DEFAULT_LIST_OFFSET: i64 = 0;
/// `batch_size: int = 100` (`:301`), the other default.
pub const DEFAULT_LIST_BATCH_SIZE: i64 = 100;

/// Python `FragmentMemoryManager` (`fragment_memory_manager.py:53`).
pub struct FragmentMemoryManager {
    /// `self.memory_index` (`:60`).
    memory_index: Arc<dyn BaseMemoryIndex>,
}

impl FragmentMemoryManager {
    /// `FragmentMemoryManager(memory_index, crypto_key=None)` (`:57-62`) — the
    /// key is dropped (divergence 3).
    pub fn new(memory_index: Arc<dyn BaseMemoryIndex>) -> Self {
        Self { memory_index }
    }

    /// `_convert_to_memory_doc` (`:103-113`) — the `source_id` field carries the
    /// unit's message id, `null` when it has none.
    fn convert_to_memory_doc(&self, mem_unit: &FragmentMemoryUnit) -> MemoryDoc {
        MemoryDoc {
            id: mem_unit.mem_id.clone(),
            text: mem_unit.content.clone(),
            type_: mem_unit.mem_type.as_str().to_string(),
            timestamp: if mem_unit.timestamp.is_empty() {
                Utc::now()
            } else {
                parse_timestamp(&mem_unit.timestamp)
            },
            fields: BTreeMap::from([("source_id".to_string(), json!(mem_unit.message_mem_id))]),
        }
    }

    /// `_doc_to_dict` (`:115-123`) — one search result, or one listed memory.
    fn doc_to_dict(doc: &MemoryDoc, score: f64) -> Value {
        json!({
            "id": doc.id,
            "mem": doc.text,
            "mem_type": doc.type_,
            "timestamp": doc.timestamp,
            "score": score,
            "source_id": doc.fields.get("source_id").cloned().unwrap_or(Value::Null),
        })
    }

    /// `list_fragment_memories` (`:300-334`) — the scope's fragments, sorted by
    /// text and then by timestamp, both descending.
    ///
    /// Upstream sorts the `(mem, str(timestamp))` pairs of the *dicts* with
    /// `reverse=True` (`:329`); the port sorts the documents by
    /// `(text, timestamp)` first, which orders the same pairs and keeps the
    /// comparison on the typed timestamp rather than its rendering.
    pub async fn list_fragment_memories(
        &self,
        user_id: &str,
        scope_id: &str,
        offset: i64,
        batch_size: i64,
        mem_type: Option<MemoryType>,
    ) -> Result<Vec<Value>, BaseError> {
        validate_required_params(
            user_id,
            scope_id,
            StatusCode::MemoryGetMemoryExecutionError,
            FRAGMENT_MANAGER_MEM_TYPE,
        )?;

        let mem_types: Vec<String> = match mem_type {
            Some(mem_type) => {
                let name = mem_type.as_str();
                if !FRAGMENT_MEMORY_TYPE.contains(&name) {
                    log::error!(
                        "[memory] {name} is not a valid memory type, user_id={user_id}, scope_id={scope_id}"
                    );
                    return Ok(Vec::new());
                }
                vec![name.to_string()]
            }
            None => FRAGMENT_MEMORY_TYPE
                .iter()
                .map(|name| name.to_string())
                .collect(),
        };

        let mut memories = self
            .memory_index
            .list_memories(MemoryIndexListRequest {
                user_id,
                scope_id,
                offset,
                limit: batch_size,
                mem_types: Some(&mem_types),
            })
            .await?;
        if memories.is_empty() {
            return Ok(Vec::new());
        }

        memories.sort_by(|left, right| {
            right
                .text
                .cmp(&left.text)
                .then(right.timestamp.cmp(&left.timestamp))
        });
        Ok(memories
            .iter()
            .map(|doc| Self::doc_to_dict(doc, 0.0))
            .collect())
    }

    /// `_get_new_mem_units_and_update_memories` (`:336-387`) — sort the batch,
    /// apply the `update` units, and answer the new ones.
    async fn get_new_mem_units_and_update_memories(
        &self,
        user_id: &str,
        scope_id: &str,
        memories: &BTreeMap<String, Vec<BaseMemoryUnit>>,
        delete_memory_id_set: &mut BTreeSet<String>,
        process_result: &mut IndexMap<String, FragmentMemoryUnit>,
    ) -> Result<IndexMap<String, FragmentMemoryUnit>, BaseError> {
        let mut new_mem_units: IndexMap<String, FragmentMemoryUnit> = IndexMap::new();
        let mut update_mem_units: IndexMap<String, FragmentMemoryUnit> = IndexMap::new();

        for (mem_type, memory_list) in memories {
            // `if mem_type not in FRAGMENT_MEMORY_TYPE: continue` (`:347-348`).
            if !FRAGMENT_MEMORY_TYPE.contains(&mem_type.as_str()) {
                continue;
            }
            for unit in memory_list {
                let Some(mem_unit) = unit.as_fragment() else {
                    log::warn!(
                        "[memory] mem_unit is not a FragmentMemoryUnit, memory_type={mem_type}, user_id={user_id}, scope_id={scope_id}"
                    );
                    continue;
                };

                let mem_content = &mem_unit.content;
                let mem_id = &mem_unit.mem_id;
                if mem_unit.operation_type == Some(OperationType::Update) && !mem_content.is_empty()
                {
                    if update_mem_units.contains_key(mem_id) {
                        log::warn!(
                            "[memory] update memory duplicate, old will be overwrite, memory_id={mem_id}"
                        );
                    }
                    update_mem_units.insert(mem_id.clone(), mem_unit.clone());
                } else if mem_unit.operation_type == Some(OperationType::Delete) {
                    delete_memory_id_set.insert(mem_id.clone());
                    process_result.insert(mem_id.clone(), mem_unit.clone());
                } else if !mem_content.is_empty() {
                    new_mem_units.insert(mem_id.clone(), mem_unit.clone());
                }
            }
        }

        if !update_mem_units.is_empty() {
            let update_docs: Vec<MemoryDoc> = update_mem_units
                .values()
                .map(|unit| self.convert_to_memory_doc(unit))
                .collect();
            self.memory_index
                .update_memories(user_id, scope_id, &update_docs)
                .await?;
            process_result.extend(update_mem_units);
        }

        Ok(new_mem_units)
    }

    /// `_get_related_old_memories` (`:389-413`) — the stored memories a new one
    /// is similar enough to, keyed by id.
    ///
    /// The similarity search is this manager's own `search`, so the threshold is
    /// applied to that result's `score` (`:409`) — strictly above it, and each
    /// old memory is offered once.
    async fn get_related_old_memories(
        &self,
        new_mem_content: &IndexMap<String, String>,
        user_id: &str,
        scope_id: &str,
    ) -> Result<IndexMap<String, String>, BaseError> {
        let mut old_memories: IndexMap<String, String> = IndexMap::new();
        for new_mem in new_mem_content.values() {
            let search_results = self
                .search(ManagerSearchRequest {
                    user_id,
                    scope_id,
                    query: new_mem,
                    top_k: UPDATE_CHECK_OLD_MEMORY_NUM,
                    mem_types: None,
                })
                .await?;
            let Some(search_results) = search_results else {
                continue;
            };
            for result in search_results {
                let result_id = result.get("id").and_then(Value::as_str).unwrap_or_default();
                let result_score = result.get("score").and_then(Value::as_f64).unwrap_or(0.0);
                let result_content = result
                    .get("mem")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                // `result_id and … and result_id not in old_mem_ids` (`:409-410`)
                // — the ids already taken are exactly this map's keys.
                if !result_id.is_empty()
                    && result_score > UPDATE_CHECK_OLD_MEMORY_RELEVANCE_THRESHOLD
                    && !old_memories.contains_key(result_id)
                {
                    old_memories.insert(result_id.to_string(), result_content.to_string());
                }
            }
        }
        Ok(old_memories)
    }

    /// `delete_memory_id_set` handed to the index (`:144`, `:154`, `:185`).
    async fn delete_memories_by_id(
        &self,
        user_id: &str,
        scope_id: &str,
        ids: &BTreeSet<String>,
    ) -> Result<(), BaseError> {
        let ids: Vec<String> = ids.iter().cloned().collect();
        self.memory_index
            .delete_memories(user_id, scope_id, &ids)
            .await
    }

    /// `add_docs = [...]; await self.memory_index.add_memories(...)` (`:157-158`,
    /// `:188-189`).
    async fn add_memories_to_index(
        &self,
        user_id: &str,
        scope_id: &str,
        units: &[FragmentMemoryUnit],
    ) -> Result<(), BaseError> {
        let docs: Vec<MemoryDoc> = units
            .iter()
            .map(|unit| self.convert_to_memory_doc(unit))
            .collect();
        self.memory_index
            .add_memories(user_id, scope_id, &docs)
            .await
    }
}

/// `_append_mem_unit_list_to_dict` (`:41-50`) — the units keyed by id, the last
/// one for a repeated id winning.
fn append_mem_unit_list_to_dict(
    mem_unit_dict: &mut IndexMap<String, FragmentMemoryUnit>,
    mem_unit_list: &[FragmentMemoryUnit],
) {
    for mem_unit in mem_unit_list {
        if mem_unit_dict.contains_key(&mem_unit.mem_id) {
            log::warn!(
                "[memory] mem duplicate, old will be overwrite, memory_id={}",
                mem_unit.mem_id
            );
        }
        mem_unit_dict.insert(mem_unit.mem_id.clone(), mem_unit.clone());
    }
}

/// `return list(process_result_dict.values())` (`:146`, `:160`, `:191`).
fn process_result_units(
    process_result: IndexMap<String, FragmentMemoryUnit>,
) -> Vec<BaseMemoryUnit> {
    process_result
        .into_values()
        .map(BaseMemoryUnit::Fragment)
        .collect()
}

#[async_trait]
impl MemoryManager for FragmentMemoryManager {
    fn mem_type(&self) -> &str {
        FRAGMENT_MANAGER_MEM_TYPE
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    /// `add_memories` (`:125-195`) — the batch, with the conflict check between
    /// the new units and the similar stored ones.
    async fn add_memories(
        &self,
        request: AddMemoriesRequest<'_>,
    ) -> Result<Vec<BaseMemoryUnit>, BaseError> {
        validate_required_params(
            request.user_id,
            request.scope_id,
            StatusCode::MemoryAddMemoryExecutionError,
            FRAGMENT_MANAGER_MEM_TYPE,
        )?;

        let mut delete_memory_id_set: BTreeSet<String> = BTreeSet::new();
        let mut process_result: IndexMap<String, FragmentMemoryUnit> = IndexMap::new();
        let mut add_memory_unit_list: Vec<FragmentMemoryUnit> = Vec::new();

        // Step 1 (`:137-140`).
        let new_mem_units = self
            .get_new_mem_units_and_update_memories(
                request.user_id,
                request.scope_id,
                request.memories,
                &mut delete_memory_id_set,
                &mut process_result,
            )
            .await?;
        let new_mem_content: IndexMap<String, String> = new_mem_units
            .iter()
            .map(|(mem_id, unit)| (mem_id.clone(), unit.content.clone()))
            .collect();

        if new_mem_units.is_empty() {
            // `:142-146` — nothing new, so only the deletions are left.
            if !delete_memory_id_set.is_empty() {
                self.delete_memories_by_id(
                    request.user_id,
                    request.scope_id,
                    &delete_memory_id_set,
                )
                .await?;
            }
            return Ok(process_result_units(process_result));
        }

        // Step 2 (`:148-149`).
        let old_memories = self
            .get_related_old_memories(&new_mem_content, request.user_id, request.scope_id)
            .await?;

        // `:151-160` — one new memory and nothing like it: write it, no check.
        if old_memories.is_empty() && new_mem_content.len() == 1 {
            if !delete_memory_id_set.is_empty() {
                self.delete_memories_by_id(
                    request.user_id,
                    request.scope_id,
                    &delete_memory_id_set,
                )
                .await?;
            }
            add_memory_unit_list = new_mem_units.values().cloned().collect();
            self.add_memories_to_index(request.user_id, request.scope_id, &add_memory_unit_list)
                .await?;
            append_mem_unit_list_to_dict(&mut process_result, &add_memory_unit_list);
            return Ok(process_result_units(process_result));
        }

        // Step 3 (`:162-168`) — the checker is built per call, as upstream's
        // `MemUpdateChecker()` is.
        let checker = MemUpdateChecker::default();
        let action_items = checker
            .check(
                &new_mem_content,
                &old_memories,
                request.llm,
                DEFAULT_RETRIES,
            )
            .await?;

        // Step 4 (`:176-191`).
        for action_item in &action_items {
            match action_item.status {
                MemoryStatus::Add => {
                    if let Some(unit) = new_mem_units.get(&action_item.id) {
                        add_memory_unit_list.push(unit.clone());
                    }
                }
                MemoryStatus::Delete => {
                    delete_memory_id_set.insert(action_item.id.clone());
                }
            }
        }

        if !delete_memory_id_set.is_empty() {
            self.delete_memories_by_id(request.user_id, request.scope_id, &delete_memory_id_set)
                .await?;
        }
        if !add_memory_unit_list.is_empty() {
            self.add_memories_to_index(request.user_id, request.scope_id, &add_memory_unit_list)
                .await?;
            append_mem_unit_list_to_dict(&mut process_result, &add_memory_unit_list);
        }
        Ok(process_result_units(process_result))
    }

    /// `update` (`:197-219`) — replace one document's text, keeping its type and
    /// fields.
    async fn update(
        &self,
        user_id: &str,
        scope_id: &str,
        mem_id: &str,
        new_memory: &str,
    ) -> Result<Option<bool>, BaseError> {
        validate_required_params(
            user_id,
            scope_id,
            StatusCode::MemoryUpdateMemoryExecutionError,
            FRAGMENT_MANAGER_MEM_TYPE,
        )?;

        let Some(old_doc) = self
            .memory_index
            .get_by_id(user_id, scope_id, mem_id)
            .await?
        else {
            return Ok(Some(false));
        };
        let updated_doc = MemoryDoc {
            id: mem_id.to_string(),
            text: new_memory.to_string(),
            type_: old_doc.type_,
            timestamp: Utc::now(),
            fields: old_doc.fields,
        };
        self.memory_index
            .update_memories(user_id, scope_id, &[updated_doc])
            .await?;
        Ok(Some(true))
    }

    /// `delete` (`:262-284`) — a missing document is an error log and `false`.
    async fn delete(
        &self,
        user_id: &str,
        scope_id: &str,
        mem_id: &str,
    ) -> Result<Option<bool>, BaseError> {
        validate_required_params(
            user_id,
            scope_id,
            StatusCode::MemoryDeleteMemoryExecutionError,
            FRAGMENT_MANAGER_MEM_TYPE,
        )?;

        if self
            .memory_index
            .get_by_id(user_id, scope_id, mem_id)
            .await?
            .is_none()
        {
            log::error!(
                "[memory] Delete memory failed, memory not found, memory_id={mem_id}, user_id={user_id}, scope_id={scope_id}"
            );
            return Ok(Some(false));
        }
        self.memory_index
            .delete_memories(user_id, scope_id, &[mem_id.to_string()])
            .await?;
        Ok(Some(true))
    }

    /// `delete_by_user_id` (`:286-298`) — the manager's whole share of the
    /// scope.
    async fn delete_by_user_id(
        &self,
        user_id: &str,
        scope_id: &str,
    ) -> Result<Option<bool>, BaseError> {
        validate_required_params(
            user_id,
            scope_id,
            StatusCode::MemoryDeleteMemoryExecutionError,
            FRAGMENT_MANAGER_MEM_TYPE,
        )?;

        self.memory_index
            .delete_by_user_and_scope(user_id, scope_id)
            .await?;
        Ok(Some(true))
    }

    /// `search` (`:221-244`) — the three fragment types by default, truncated to
    /// `top_k` after the sort.
    async fn search(
        &self,
        request: ManagerSearchRequest<'_>,
    ) -> Result<Option<Vec<Value>>, BaseError> {
        validate_required_params(
            request.user_id,
            request.scope_id,
            StatusCode::MemoryGetMemoryExecutionError,
            FRAGMENT_MANAGER_MEM_TYPE,
        )?;

        // `mem_types if mem_types else FRAGMENT_MEMORY_TYPE` (`:234`) — an
        // empty list is falsy upstream, so it takes the default too.
        let mem_types: Vec<String> = match request.mem_types {
            Some(mem_types) if !mem_types.is_empty() => mem_types.to_vec(),
            _ => FRAGMENT_MEMORY_TYPE
                .iter()
                .map(|name| name.to_string())
                .collect(),
        };
        let search_results = self
            .memory_index
            .search(MemoryIndexSearchRequest {
                user_id: request.user_id,
                scope_id: request.scope_id,
                query: request.query,
                mem_types: Some(&mem_types),
                top_k: request.top_k,
            })
            .await?;

        let mut result: Vec<Value> = search_results
            .iter()
            .map(|(doc, score)| Self::doc_to_dict(doc, *score))
            .collect();
        sort_by_score_desc(&mut result);
        truncate_like_python_slice(&mut result, request.top_k);
        Ok(Some(result))
    }

    /// `get` (`:246-260`) — one document, no score.
    async fn get(
        &self,
        user_id: &str,
        scope_id: &str,
        mem_id: &str,
    ) -> Result<Option<Value>, BaseError> {
        validate_required_params(
            user_id,
            scope_id,
            StatusCode::MemoryGetMemoryExecutionError,
            FRAGMENT_MANAGER_MEM_TYPE,
        )?;

        Ok(self
            .memory_index
            .get_by_id(user_id, scope_id, mem_id)
            .await?
            .map(|doc| Self::doc_to_dict(&doc, 0.0)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    use crate::models::ModelClientConfig;
    use crate::models::model::Model;
    use crate::store::testing::{DeterministicEmbedding, InMemoryMemoryIndex};
    use crate::tools::tool_info::ToolInfo;

    /// A model client that answers a fixed script of replies (`mem_update_checker`'s
    /// test double, enough here to drive the real checker).
    struct StubClient {
        responses: Vec<String>,
        calls: Arc<Mutex<usize>>,
    }

    #[async_trait::async_trait]
    impl crate::models::client::BaseModelClient for StubClient {
        async fn invoke(
            &self,
            _model: &str,
            _messages: &[crate::models::BaseMessage],
            _tools: Option<&[ToolInfo]>,
        ) -> Result<crate::models::AssistantMessage, BaseError> {
            let mut calls = self.calls.lock().expect("lock");
            let index = (*calls).min(self.responses.len() - 1);
            *calls += 1;
            Ok(crate::models::AssistantMessage::new(&self.responses[index]))
        }

        fn stream(
            &self,
            _model: &str,
            _messages: &[crate::models::BaseMessage],
            _tools: Option<&[ToolInfo]>,
        ) -> futures::stream::BoxStream<
            'static,
            Result<crate::models::AssistantMessageChunk, BaseError>,
        > {
            Box::pin(futures::stream::empty())
        }
    }

    fn stub_model(responses: &[&str]) -> Model {
        Model::with_client(
            Box::new(StubClient {
                responses: responses.iter().map(|s| s.to_string()).collect(),
                calls: Arc::new(Mutex::new(0)),
            }),
            ModelClientConfig::new("OpenAI", "stub", "https://stub/v1"),
            None,
        )
    }

    fn index() -> Arc<dyn BaseMemoryIndex> {
        let index = InMemoryMemoryIndex::new();
        index.set_embedding_model(Arc::new(DeterministicEmbedding::new(4)));
        Arc::new(index)
    }

    fn manager() -> (FragmentMemoryManager, Arc<dyn BaseMemoryIndex>) {
        let index = index();
        (FragmentMemoryManager::new(Arc::clone(&index)), index)
    }

    fn fragment(mem_id: &str, mem_type: MemoryType, content: &str) -> FragmentMemoryUnit {
        FragmentMemoryUnit {
            mem_type,
            mem_id: mem_id.to_string(),
            content: content.to_string(),
            message_mem_id: None,
            timestamp: String::new(),
            operation_type: None,
        }
    }

    fn memories(units: Vec<FragmentMemoryUnit>) -> BTreeMap<String, Vec<BaseMemoryUnit>> {
        let mut batch: BTreeMap<String, Vec<BaseMemoryUnit>> = BTreeMap::new();
        for unit in units {
            batch
                .entry(unit.mem_type.as_str().to_string())
                .or_default()
                .push(BaseMemoryUnit::Fragment(unit));
        }
        batch
    }

    async fn add(
        manager: &FragmentMemoryManager,
        batch: &BTreeMap<String, Vec<BaseMemoryUnit>>,
        llm: Option<&Model>,
    ) -> Result<Vec<BaseMemoryUnit>, BaseError> {
        manager
            .add_memories(AddMemoriesRequest {
                user_id: "u1",
                scope_id: "s1",
                memories: batch,
                llm,
            })
            .await
    }

    #[test]
    fn the_document_carries_the_units_type_and_message_id() {
        // `:103-113`.
        let (manager, _index) = manager();
        let mut unit = fragment("m1", MemoryType::SemanticMemory, "likes tea");
        unit.message_mem_id = Some("msg-1".to_string());

        let doc = manager.convert_to_memory_doc(&unit);
        assert_eq!(doc.id, "m1");
        assert_eq!(doc.text, "likes tea");
        assert_eq!(doc.type_, "semantic_memory");
        assert_eq!(doc.fields["source_id"], json!("msg-1"));
    }

    #[tokio::test]
    async fn a_single_new_memory_with_nothing_like_it_skips_the_check() {
        // `:151-160` — no old memories and one new one: written without a model.
        let (manager, index) = manager();
        let batch = memories(vec![fragment("m1", MemoryType::UserProfile, "likes tea")]);

        let added = add(&manager, &batch, None).await.expect("add");
        assert_eq!(added.len(), 1);
        assert!(matches!(
            added[0].as_fragment().map(|u| u.mem_id.as_str()),
            Some("m1")
        ));

        let stored = index.get_by_id("u1", "s1", "m1").await.expect("get");
        assert_eq!(stored.expect("stored").text, "likes tea");
    }

    #[tokio::test]
    async fn two_new_memories_run_the_check_and_add_what_it_keeps() {
        // `:162-191` — the checker's ADD decisions are written.
        let (manager, index) = manager();
        let batch = memories(vec![
            fragment("m1", MemoryType::UserProfile, "likes tea"),
            fragment("m2", MemoryType::UserProfile, "likes coffee"),
        ]);
        let model = stub_model(
            &[r#"[{"id": "m1", "content": "likes tea", "result": "none"},
                                   {"id": "m2", "content": "likes coffee", "result": "none"}]"#],
        );

        let added = add(&manager, &batch, Some(&model)).await.expect("add");
        assert_eq!(added.len(), 2);
        assert!(
            index
                .get_by_id("u1", "s1", "m2")
                .await
                .expect("get")
                .is_some()
        );
    }

    #[tokio::test]
    async fn a_delete_unit_is_removed_and_comes_back_in_the_result() {
        // `:371-373` + `:142-146` — nothing new, so the delete runs; the unit
        // stays in the returned list (divergence 4 drops upstream's no-op
        // removal).
        let (manager, index) = manager();
        let batch = memories(vec![fragment("m0", MemoryType::UserProfile, "likes tea")]);
        add(&manager, &batch, None).await.expect("seed");

        let mut unit = fragment("m0", MemoryType::UserProfile, "likes tea");
        unit.operation_type = Some(OperationType::Delete);
        let delete_only = memories(vec![unit]);

        let result = add(&manager, &delete_only, None).await.expect("delete");
        assert_eq!(result.len(), 1);
        assert!(
            index
                .get_by_id("u1", "s1", "m0")
                .await
                .expect("get")
                .is_none()
        );
    }

    #[tokio::test]
    async fn an_update_unit_is_written_before_the_check() {
        // `:363-370`, `:377-385` — UPDATE goes through `update_memories`, not
        // the checker, and lands in the result.
        let (manager, index) = manager();
        let batch = memories(vec![fragment("m1", MemoryType::UserProfile, "likes tea")]);
        add(&manager, &batch, None).await.expect("seed");

        let mut unit = fragment("m1", MemoryType::UserProfile, "likes coffee");
        unit.operation_type = Some(OperationType::Update);
        let update_only = memories(vec![unit]);

        let result = add(&manager, &update_only, None).await.expect("update");
        assert_eq!(result.len(), 1);
        assert_eq!(
            index
                .get_by_id("u1", "s1", "m1")
                .await
                .expect("get")
                .expect("stored")
                .text,
            "likes coffee"
        );
    }

    #[tokio::test]
    async fn a_unit_that_is_both_update_and_delete_keeps_its_update_entry() {
        // Divergence 4 — upstream's `_remove_update_entries_from_process_result`
        // compares an enum to a string and never removes; the UPDATE entry
        // therefore survives the DELETE that follows it.
        let (manager, index) = manager();
        let seed = memories(vec![fragment("m1", MemoryType::UserProfile, "likes tea")]);
        add(&manager, &seed, None).await.expect("seed");

        let mut updating = fragment("m1", MemoryType::UserProfile, "likes coffee");
        updating.operation_type = Some(OperationType::Update);
        let mut deleting = fragment("m1", MemoryType::UserProfile, "likes tea");
        deleting.operation_type = Some(OperationType::Delete);
        let batch = BTreeMap::from([(
            MemoryType::UserProfile.as_str().to_string(),
            vec![
                BaseMemoryUnit::Fragment(updating),
                BaseMemoryUnit::Fragment(deleting),
            ],
        )]);

        let result = add(&manager, &batch, None).await.expect("add");
        // The UPDATE unit overwrote the DELETE unit in `process_result`, and the
        // id was deleted, so the result holds the update unit while the index
        // does not.
        assert_eq!(result.len(), 1);
        assert!(
            index
                .get_by_id("u1", "s1", "m1")
                .await
                .expect("get")
                .is_none()
        );
        assert!(matches!(result[0].as_fragment(), Some(unit) if unit.content == "likes coffee"));
    }

    #[tokio::test]
    async fn a_non_fragment_unit_in_a_fragment_bucket_is_skipped() {
        // `:350-358`.
        let (manager, _index) = manager();
        let batch = BTreeMap::from([(
            MemoryType::UserProfile.as_str().to_string(),
            vec![BaseMemoryUnit::Fragment(fragment(
                "m1",
                MemoryType::UserProfile,
                "likes tea",
            ))],
        )]);
        add(&manager, &batch, None).await.expect("add");

        let mut variable_bucket = batch.clone();
        variable_bucket.insert(
            MemoryType::Variable.as_str().to_string(),
            vec![BaseMemoryUnit::Fragment(fragment(
                "v1",
                MemoryType::Variable,
                "ignored",
            ))],
        );
        let added = add(&manager, &variable_bucket, None).await.expect("add");
        assert_eq!(added.len(), 1, "the variable bucket is not this manager's");
    }

    #[tokio::test]
    async fn search_defaults_to_the_three_fragment_types_and_truncates() {
        // `:228-240`.
        let (manager, index) = manager();
        let batch = memories(vec![
            fragment("m1", MemoryType::UserProfile, "tea tea"),
            fragment("m2", MemoryType::SemanticMemory, "tea"),
            fragment("m3", MemoryType::EpisodicMemory, "tea"),
        ]);
        add(&manager, &batch, None).await.expect("add");
        // A summary-typed document, put straight into the index: the default
        // search asks only for the three fragment types (`:230-234`), so it can
        // never come back.
        index
            .add_memories(
                "u1",
                "s1",
                &[MemoryDoc {
                    id: "sum1".to_string(),
                    text: "tea".to_string(),
                    type_: MemoryType::Summary.as_str().to_string(),
                    ..MemoryDoc::default()
                }],
            )
            .await
            .expect("add");

        let results = manager
            .search(ManagerSearchRequest {
                user_id: "u1",
                scope_id: "s1",
                query: "tea",
                top_k: 2,
                mem_types: None,
            })
            .await
            .expect("search")
            .expect("some");
        // Truncated to `top_k` and ordered by descending score. The double's
        // embedding is a hash of the whole text (`testing.rs`), so which two of
        // the three fragment documents survive is not fixed.
        assert_eq!(results.len(), 2);
        let scores: Vec<f64> = results
            .iter()
            .map(|item| item["score"].as_f64().expect("score"))
            .collect();
        assert!(scores[0] >= scores[1], "scores descend: {scores:?}");
        for item in &results {
            let id = item["id"].as_str().expect("id");
            assert!(["m1", "m2", "m3"].contains(&id), "unexpected hit {id}");
        }

        // An explicit `mem_types` narrows the search.
        let types = vec![MemoryType::SemanticMemory.as_str().to_string()];
        let narrowed = manager
            .search(ManagerSearchRequest {
                user_id: "u1",
                scope_id: "s1",
                query: "tea",
                top_k: 5,
                mem_types: Some(&types),
            })
            .await
            .expect("search")
            .expect("some");
        assert_eq!(narrowed.len(), 1);
        assert_eq!(narrowed[0]["id"], json!("m2"));
    }

    #[tokio::test]
    async fn get_update_and_delete_round_trip_one_document() {
        // `:197-284`.
        let (manager, _index) = manager();
        let batch = memories(vec![fragment("m1", MemoryType::UserProfile, "likes tea")]);
        add(&manager, &batch, None).await.expect("add");

        let fetched = manager
            .get("u1", "s1", "m1")
            .await
            .expect("get")
            .expect("some");
        assert_eq!(fetched["mem"], json!("likes tea"));
        assert_eq!(fetched["score"], json!(0.0));
        assert_eq!(fetched["mem_type"], json!("user_profile"));

        assert_eq!(
            manager
                .update("u1", "s1", "m1", "likes coffee")
                .await
                .expect("update"),
            Some(true)
        );
        assert_eq!(
            manager
                .get("u1", "s1", "m1")
                .await
                .expect("get")
                .expect("some")["mem"],
            json!("likes coffee")
        );

        assert_eq!(
            manager.delete("u1", "s1", "m1").await.expect("delete"),
            Some(true)
        );
        assert!(manager.get("u1", "s1", "m1").await.expect("get").is_none());
        // A second delete finds nothing (`:270-278`).
        assert_eq!(
            manager.delete("u1", "s1", "m1").await.expect("delete"),
            Some(false)
        );
        // Updating an absent document is `false` (`:205-206`).
        assert_eq!(
            manager
                .update("u1", "s1", "absent", "x")
                .await
                .expect("update"),
            Some(false)
        );
    }

    #[tokio::test]
    async fn delete_by_user_id_clears_the_scope() {
        // `:286-298`.
        let (manager, index) = manager();
        let batch = memories(vec![fragment("m1", MemoryType::UserProfile, "likes tea")]);
        add(&manager, &batch, None).await.expect("add");

        assert_eq!(
            manager.delete_by_user_id("u1", "s1").await.expect("delete"),
            Some(true)
        );
        assert!(
            index
                .get_by_id("u1", "s1", "m1")
                .await
                .expect("get")
                .is_none()
        );
    }

    #[tokio::test]
    async fn list_fragment_memories_sorts_and_rejects_a_foreign_type() {
        // `:300-334`.
        let (manager, _index) = manager();
        let batch = memories(vec![
            fragment("m1", MemoryType::UserProfile, "a"),
            fragment("m2", MemoryType::SemanticMemory, "b"),
        ]);
        add(&manager, &batch, None).await.expect("add");

        let listed = manager
            .list_fragment_memories("u1", "s1", 0, 100, None)
            .await
            .expect("list");
        assert_eq!(listed.len(), 2);
        // Sorted by text, descending.
        assert_eq!(listed[0]["mem"], json!("b"));
        assert_eq!(listed[1]["mem"], json!("a"));

        let only = manager
            .list_fragment_memories("u1", "s1", 0, 100, Some(MemoryType::SemanticMemory))
            .await
            .expect("list");
        assert_eq!(only.len(), 1);
        assert_eq!(only[0]["id"], json!("m2"));

        // `:310-318` — a type this manager does not own answers nothing.
        let foreign = manager
            .list_fragment_memories("u1", "s1", 0, 100, Some(MemoryType::Summary))
            .await
            .expect("list");
        assert!(foreign.is_empty());
    }

    #[tokio::test]
    async fn the_empty_ids_are_the_operations_error() {
        // `:127-130` — the add guard, under this manager's type.
        let (manager, _index) = manager();
        let batch = memories(vec![fragment("m1", MemoryType::UserProfile, "likes tea")]);
        let err = manager
            .add_memories(AddMemoriesRequest {
                user_id: "",
                scope_id: "s1",
                memories: &batch,
                llm: None,
            })
            .await
            .expect_err("no user_id");
        assert_eq!(err.code(), 158002);
        assert_eq!(err.params().get("memory_type"), Some(&json!("fragment")));
    }
}
