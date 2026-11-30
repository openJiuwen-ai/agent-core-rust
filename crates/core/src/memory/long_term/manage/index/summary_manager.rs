//! `SummaryManager` — the port of
//! `openjiuwen/core/memory/manage/index/summary_manager.py`.
//!
//! Summaries live in the memory index rather than the KV store: extraction
//! hands over [`SummaryUnit`]s ([`super::super::mem_model::memory_unit`]), this
//! manager turns each into a [`MemoryDoc`] and the index stores it. Every read
//! and write goes through the injected [`BaseMemoryIndex`] (face 3), the same
//! object the engine wires with the storage codec (`long_term_memory.py:300`).
//!
//! # Divergences (documented)
//!
//! 1. **The trait is [`MemoryManager`]** (base divergence 1): `mem_type` is a
//!    method answering the `"summary"` wire string
//!    ([`SUMMARY_MEM_TYPE`]).
//! 2. **`crypto_key` is dropped.** Upstream's constructor stores it
//!    (`summary_manager.py:20-22`) and never reads it — the codec is set on the
//!    index by the engine, not by the manager. The port takes the index alone.
//! 3. **`_parse_timestamp` is shared** with the fragment manager
//!    ([`parse_timestamp`], base divergence 7).
//! 4. **`memories` is the request struct's map.** The one upstream dictionary
//!    argument is reached through [`AddMemoriesRequest::memories`] (base
//!    divergence 2).
//! 5. **The document dictionaries are [`Value`]s.** Upstream's three result
//!    shapes (`get`, `search`, `list_user_summary`) are built with `json!`, the
//!    same way the index's own documents are read; `timestamp` carries the
//!    `DateTime<Utc>` (serialised RFC 3339), as `MemoryDoc` does.
//! 6. **The list defaults are constants.** `offset: int = 0, batch_size: int =
//!    100` (`:199-200`) become [`DEFAULT_LIST_OFFSET`] / [`DEFAULT_LIST_BATCH_SIZE`],
//!    the `DEFAULT_RETRIES` convention ([`MemUpdateChecker::check`]).
//! 7. **`info`/`debug` tracing is dropped**, and the one warning ("No valid
//!    summary docs to add", `:74-80`) is kept as `log::warn!`.
//!
//! [`MemUpdateChecker::check`]: super::super::super::manage::update::mem_update_checker::MemUpdateChecker::check
//! [`SummaryUnit`]: super::super::mem_model::memory_unit::SummaryUnit

use std::sync::Arc;

use async_trait::async_trait;
use chrono::Utc;
use serde_json::{Value, json};

use super::base_memory_manager::{
    AddMemoriesRequest, ManagerSearchRequest, MemoryManager, parse_timestamp,
    validate_required_params,
};
use crate::common::exception::{BaseError, StatusCode};
use crate::memory::long_term::manage::mem_model::memory_unit::{BaseMemoryUnit, SummaryUnit};
use crate::store::index::{
    BaseMemoryIndex, MemoryDoc, MemoryIndexListRequest, MemoryIndexSearchRequest,
};

/// `MemoryType.SUMMARY.value` (`summary_manager.py:24`) — the wire string for
/// this manager's type.
pub const SUMMARY_MEM_TYPE: &str = "summary";

/// `offset: int = 0` (`:199`), a default argument upstream cannot express in
/// the port (divergence 6).
pub const DEFAULT_LIST_OFFSET: i64 = 0;
/// `batch_size: int = 100` (`:200`), the other default (divergence 6).
pub const DEFAULT_LIST_BATCH_SIZE: i64 = 100;

/// Python `SummaryManager` (`summary_manager.py:15`).
pub struct SummaryManager {
    /// `self.memory_index` (`:21`).
    memory_index: Arc<dyn BaseMemoryIndex>,
}

impl SummaryManager {
    /// `SummaryManager(memory_index, crypto_key)` (`:18-24`) — without the key
    /// the manager never reads (divergence 2).
    pub fn new(memory_index: Arc<dyn BaseMemoryIndex>) -> Self {
        Self { memory_index }
    }

    /// `_convert_to_memory_docs` (`:41-63`) — the summary units of `memories`,
    /// as documents. A unit whose summary is empty or whitespace is skipped
    /// (`:53-54`), as is one that is not a [`SummaryUnit`].
    fn convert_to_memory_docs(
        &self,
        memories: &std::collections::BTreeMap<String, Vec<BaseMemoryUnit>>,
    ) -> Vec<MemoryDoc> {
        let mut memory_docs = Vec::new();
        for unit in memories.get(SUMMARY_MEM_TYPE).into_iter().flatten() {
            // `if not isinstance(mem_unit, SummaryUnit): continue` (`:51-52`).
            let Some(unit) = unit.as_summary() else {
                continue;
            };
            // `if not mem_unit.summary or not mem_unit.summary.strip(): continue`
            // (`:53-54`).
            if unit.summary.trim().is_empty() {
                continue;
            }
            memory_docs.push(memory_doc(unit, SUMMARY_MEM_TYPE));
        }
        memory_docs
    }
}

/// The `MemoryDoc(...)` construction (`:55-62`) — the unit's summary as the
/// text, `source_id` and an empty `metadata` in the fields.
fn memory_doc(unit: &SummaryUnit, mem_type: &str) -> MemoryDoc {
    let mut fields = std::collections::BTreeMap::new();
    fields.insert(
        "source_id".to_string(),
        serde_json::to_value(&unit.message_mem_id).unwrap_or(Value::Null),
    );
    fields.insert("metadata".to_string(), json!({}));

    MemoryDoc {
        id: unit.mem_id.clone(),
        text: unit.summary.clone(),
        type_: mem_type.to_string(),
        timestamp: parse_timestamp(&unit.timestamp),
        fields,
    }
}

#[async_trait]
impl MemoryManager for SummaryManager {
    fn mem_type(&self) -> &str {
        SUMMARY_MEM_TYPE
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    /// `add_memories` (`:64-89`) — the units that were handed over, once the
    /// index has stored them.
    async fn add_memories(
        &self,
        request: AddMemoriesRequest<'_>,
    ) -> Result<Vec<BaseMemoryUnit>, BaseError> {
        validate_required_params(
            request.user_id,
            request.scope_id,
            StatusCode::MemoryAddMemoryExecutionError,
            SUMMARY_MEM_TYPE,
        )?;

        let memory_docs = self.convert_to_memory_docs(request.memories);
        if memory_docs.is_empty() {
            // `memory_logger.warning("No valid summary docs to add")` (`:73-80`).
            log::warn!("[memory] No valid summary docs to add");
            return Ok(Vec::new());
        }
        self.memory_index
            .add_memories(request.user_id, request.scope_id, &memory_docs)
            .await?;
        // `return memories[self.mem_type]` (`:84`).
        Ok(request
            .memories
            .get(SUMMARY_MEM_TYPE)
            .cloned()
            .unwrap_or_default())
    }

    /// `update` (`:91-111`) — `Some(false)` when the id is not stored.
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
            SUMMARY_MEM_TYPE,
        )?;

        let Some(memory_doc) = self
            .memory_index
            .get_by_id(user_id, scope_id, mem_id)
            .await?
        else {
            return Ok(Some(false));
        };
        let updated_doc = MemoryDoc {
            id: mem_id.to_string(),
            text: new_memory.to_string(),
            // `type=self.mem_type` (`:102`) — unlike the fragment manager, which
            // keeps the stored type.
            type_: SUMMARY_MEM_TYPE.to_string(),
            // `datetime.now(timezone.utc)` (`:103`).
            timestamp: Utc::now(),
            fields: memory_doc.fields,
        };
        self.memory_index
            .update_memories(user_id, scope_id, &[updated_doc])
            .await?;
        Ok(Some(true))
    }

    /// `delete` (`:113-126`).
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
            SUMMARY_MEM_TYPE,
        )?;

        self.memory_index
            .delete_memories(user_id, scope_id, &[mem_id.to_string()])
            .await?;
        Ok(Some(true))
    }

    /// `delete_by_user_id` (`:128-141`).
    async fn delete_by_user_id(
        &self,
        user_id: &str,
        scope_id: &str,
    ) -> Result<Option<bool>, BaseError> {
        validate_required_params(
            user_id,
            scope_id,
            StatusCode::MemoryDeleteMemoryExecutionError,
            SUMMARY_MEM_TYPE,
        )?;

        self.memory_index
            .delete_by_user_and_scope(user_id, scope_id)
            .await?;
        Ok(Some(true))
    }

    /// `get` (`:143-165`) — the stored document as its dictionary.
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
            SUMMARY_MEM_TYPE,
        )?;

        let Some(memory_doc) = self
            .memory_index
            .get_by_id(user_id, scope_id, mem_id)
            .await?
        else {
            return Ok(None);
        };
        Ok(Some(json!({
            "id": memory_doc.id,
            "mem": memory_doc.text,
            "mem_type": memory_doc.type_,
            "timestamp": memory_doc.timestamp,
            "source_id": memory_doc.fields.get("source_id"),
            "metadata": memory_doc.fields.get("metadata"),
        })))
    }

    /// `search` (`:167-195`) — this type's hits, best first, each with its
    /// score.
    async fn search(
        &self,
        request: ManagerSearchRequest<'_>,
    ) -> Result<Option<Vec<Value>>, BaseError> {
        validate_required_params(
            request.user_id,
            request.scope_id,
            StatusCode::MemoryGetMemoryExecutionError,
            SUMMARY_MEM_TYPE,
        )?;

        // `mem_types=[self.mem_type]` (`:175`) — the manager searches its own
        // type only.
        let mem_types = vec![SUMMARY_MEM_TYPE.to_string()];
        let search_results = self
            .memory_index
            .search(MemoryIndexSearchRequest {
                user_id: request.user_id,
                scope_id: request.scope_id,
                query: request.query,
                mem_types: Some(mem_types.as_slice()),
                top_k: request.top_k,
            })
            .await?;

        let mut result = Vec::new();
        for (memory_doc, score) in search_results {
            result.push(json!({
                "id": memory_doc.id,
                "mem": memory_doc.text,
                "mem_type": memory_doc.type_,
                "timestamp": memory_doc.timestamp,
                "score": score,
                "source_id": memory_doc.fields.get("source_id"),
                "metadata": memory_doc.fields.get("metadata"),
            }));
        }
        Ok(Some(result))
    }
}

impl SummaryManager {
    /// `list_user_summary` (`:197-228`) — a page of this type's documents,
    /// newest first.
    ///
    /// Not on the trait: only `SearchManager` calls it
    /// (`search_manager.py:152-154`), and it is summary-specific.
    pub async fn list_user_summary(
        &self,
        user_id: &str,
        scope_id: &str,
        offset: i64,
        batch_size: i64,
    ) -> Result<Vec<Value>, BaseError> {
        validate_required_params(
            user_id,
            scope_id,
            StatusCode::MemoryGetMemoryExecutionError,
            SUMMARY_MEM_TYPE,
        )?;

        let mem_types = vec![SUMMARY_MEM_TYPE.to_string()];
        let mut summary_memories = self
            .memory_index
            .list_memories(MemoryIndexListRequest {
                user_id,
                scope_id,
                offset,
                limit: batch_size,
                mem_types: Some(mem_types.as_slice()),
            })
            .await?;
        if summary_memories.is_empty() {
            return Ok(Vec::new());
        }

        // `result.sort(key=lambda x: x['timestamp'], reverse=True)` (`:221`) —
        // applied to the documents, so the comparison is on the instants rather
        // than their text form.
        summary_memories.sort_by(|left, right| right.timestamp.cmp(&left.timestamp));

        Ok(summary_memories
            .into_iter()
            .map(|memory_doc| {
                json!({
                    "id": memory_doc.id,
                    "mem": memory_doc.text,
                    "mem_type": memory_doc.type_,
                    "timestamp": memory_doc.timestamp,
                    "source_id": memory_doc.fields.get("source_id"),
                    "metadata": memory_doc.fields.get("metadata"),
                })
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::long_term::manage::mem_model::memory_unit::MemoryType;
    use crate::store::testing::{DeterministicEmbedding, InMemoryMemoryIndex};
    use std::collections::BTreeMap;

    /// An index with an embedding model (the double's `add` guard, divergence 3
    /// of the double).
    fn index() -> Arc<dyn BaseMemoryIndex> {
        let index = InMemoryMemoryIndex::new();
        index.set_embedding_model(Arc::new(DeterministicEmbedding::new(4)));
        Arc::new(index)
    }

    fn unit(mem_id: &str, summary: &str, timestamp: &str) -> BaseMemoryUnit {
        BaseMemoryUnit::Summary(SummaryUnit::new(
            mem_id,
            summary,
            Some("msg-1".to_string()),
            timestamp,
        ))
    }

    fn memories(units: Vec<BaseMemoryUnit>) -> BTreeMap<String, Vec<BaseMemoryUnit>> {
        BTreeMap::from([(SUMMARY_MEM_TYPE.to_string(), units)])
    }

    fn request<'a>(memories: &'a BTreeMap<String, Vec<BaseMemoryUnit>>) -> AddMemoriesRequest<'a> {
        AddMemoriesRequest {
            user_id: "u1",
            scope_id: "s1",
            memories,
            llm: None,
        }
    }

    #[test]
    fn the_manager_answers_its_wire_type() {
        // `MemoryType.SUMMARY.value` (`:24`).
        let manager = SummaryManager::new(index());
        assert_eq!(manager.mem_type(), "summary");
    }

    #[tokio::test]
    async fn add_memories_stores_the_units_and_answers_them() {
        // `:81-84`.
        let manager = SummaryManager::new(index());
        let units = memories(vec![
            unit("s1", "they discussed tea", "2026-01-02 03:04:05"),
            unit("s2", "they discussed books", "2026-01-02 04:05:06"),
        ]);

        let added = manager.add_memories(request(&units)).await.expect("add");
        assert_eq!(added.len(), 2);
        assert_eq!(added[0].mem_id(), "s1");
    }

    #[tokio::test]
    async fn add_memories_skips_a_blank_summary() {
        // `:53-54` — a whitespace-only summary is not a document.
        let manager = SummaryManager::new(index());
        let units = memories(vec![unit("s1", "   ", ""), unit("s2", "real", "")]);

        let added = manager.add_memories(request(&units)).await.expect("add");
        // The answer is the caller's bucket, so it still holds both units...
        assert_eq!(added.len(), 2);
        // ... but only one document reached the index.
        let hit = manager.get("u1", "s1", "s2").await.expect("get").unwrap();
        assert_eq!(hit["mem"], json!("real"));
        assert!(manager.get("u1", "s1", "s1").await.expect("get").is_none());
    }

    #[tokio::test]
    async fn add_memories_without_a_usable_unit_is_empty() {
        // `:73-80` — the warning path answers `[]`.
        let manager = SummaryManager::new(index());
        let units = memories(vec![BaseMemoryUnit::Fragment(
            crate::memory::long_term::manage::mem_model::memory_unit::FragmentMemoryUnit {
                mem_type: MemoryType::SemanticMemory,
                mem_id: "f1".to_string(),
                content: "not a summary".to_string(),
                message_mem_id: None,
                timestamp: String::new(),
                operation_type: None,
            },
        )]);

        assert!(
            manager
                .add_memories(request(&units))
                .await
                .expect("add")
                .is_empty()
        );
    }

    #[tokio::test]
    async fn add_memories_requires_the_two_ids() {
        // base `_validate_required_params` (`:66-69`).
        let manager = SummaryManager::new(index());
        let units = memories(vec![unit("s1", "text", "")]);

        let err = manager
            .add_memories(AddMemoriesRequest {
                user_id: "",
                scope_id: "s1",
                memories: &units,
                llm: None,
            })
            .await
            .expect_err("no user_id");
        assert_eq!(err.code(), 158002);
    }

    #[tokio::test]
    async fn get_answers_the_document_dictionary() {
        // `:147-162`.
        let manager = SummaryManager::new(index());
        let units = memories(vec![unit(
            "s1",
            "they discussed tea",
            "2026-01-02 03:04:05",
        )]);
        manager.add_memories(request(&units)).await.expect("add");

        let hit = manager.get("u1", "s1", "s1").await.expect("get").unwrap();
        assert_eq!(hit["id"], json!("s1"));
        assert_eq!(hit["mem_type"], json!("summary"));
        assert_eq!(hit["source_id"], json!("msg-1"));
        assert_eq!(hit["metadata"], json!({}));
        assert_eq!(hit["timestamp"], json!("2026-01-02T03:04:05Z"));
    }

    #[tokio::test]
    async fn update_rewrites_a_stored_document_and_reports_a_miss() {
        // `:95-108`.
        let manager = SummaryManager::new(index());
        let units = memories(vec![unit("s1", "before", "")]);
        manager.add_memories(request(&units)).await.expect("add");

        assert_eq!(
            manager
                .update("u1", "s1", "s1", "after")
                .await
                .expect("update"),
            Some(true)
        );
        assert_eq!(
            manager
                .update("u1", "s1", "missing", "after")
                .await
                .expect("update"),
            Some(false)
        );
        let hit = manager.get("u1", "s1", "s1").await.expect("get").unwrap();
        assert_eq!(hit["mem"], json!("after"));
    }

    #[tokio::test]
    async fn delete_and_delete_by_user_id_clear_the_index() {
        // `:117-137`.
        let manager = SummaryManager::new(index());
        let units = memories(vec![unit("s1", "one", ""), unit("s2", "two", "")]);
        manager.add_memories(request(&units)).await.expect("add");

        assert_eq!(
            manager.delete("u1", "s1", "s1").await.expect("delete"),
            Some(true)
        );
        assert!(manager.get("u1", "s1", "s1").await.expect("get").is_none());

        assert_eq!(
            manager
                .delete_by_user_id("u1", "s1")
                .await
                .expect("delete all"),
            Some(true)
        );
        assert!(manager.get("u1", "s1", "s2").await.expect("get").is_none());
    }

    #[tokio::test]
    async fn search_answers_this_type_only() {
        // `:171-190` — `mem_types=[self.mem_type]`.
        let index = index();
        let manager = SummaryManager::new(Arc::clone(&index));
        let units = memories(vec![unit("s1", "tea and books", "")]);
        manager.add_memories(request(&units)).await.expect("add");
        // A document of another type the manager must not surface.
        index
            .add_memories(
                "u1",
                "s1",
                &[MemoryDoc {
                    id: "p1".to_string(),
                    text: "tea".to_string(),
                    type_: "user_profile".to_string(),
                    ..MemoryDoc::default()
                }],
            )
            .await
            .expect("add other");

        let hits = manager
            .search(ManagerSearchRequest {
                user_id: "u1",
                scope_id: "s1",
                query: "tea",
                top_k: 10,
                mem_types: None,
            })
            .await
            .expect("search")
            .expect("some");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0]["id"], json!("s1"));
        assert!(hits[0]["score"].is_number());
    }

    #[tokio::test]
    async fn list_user_summary_answers_newest_first() {
        // `:205-221`.
        let manager = SummaryManager::new(index());
        let units = memories(vec![
            unit("old", "first", "2026-01-02 03:04:05"),
            unit("new", "second", "2026-01-02 04:05:06"),
        ]);
        manager.add_memories(request(&units)).await.expect("add");

        let listed = manager
            .list_user_summary("u1", "s1", DEFAULT_LIST_OFFSET, DEFAULT_LIST_BATCH_SIZE)
            .await
            .expect("list");
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[0]["id"], json!("new"));
        assert_eq!(listed[1]["id"], json!("old"));

        // A page of one (`:205`).
        let page = manager
            .list_user_summary("u1", "s1", 1, 1)
            .await
            .expect("page");
        assert_eq!(page.len(), 1);
        assert_eq!(page[0]["id"], json!("old"));
    }
}
