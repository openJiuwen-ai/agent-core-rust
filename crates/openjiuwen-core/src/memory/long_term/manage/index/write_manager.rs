//! `WriteManager` — the port of
//! `openjiuwen/core/memory/manage/index/write_manager.py`.
//!
//! The dispatcher the engine holds (`long_term_memory.py:332-338`): it keeps one
//! [`MemoryManager`] per memory type and routes each write to the manager that
//! owns the type. The type for an id-addressed update or delete is read off the
//! index document, not from the caller.
//!
//! # Divergences (documented)
//!
//! 1. **The managers are an `BTreeMap<String, Arc<dyn MemoryManager>>`.** Upstream
//!    takes a `dict[str, BaseMemoryManager]` and iterates `set(self.managers.values())`
//!    (`:23`, `:69`) — identity dedup in arbitrary order. The port dedupes by
//!    pointer ([`WriteManager::unique_managers`]) over an order-deterministic map,
//!    so one manager registered under three types runs once, in the map's key
//!    order rather than a set's.
//! 2. **`add_memories` takes the port's request struct** ([`AddMemoriesRequest`],
//!    base divergence 2) and answers `Result` — upstream's `**kwargs` and its
//!    re-raise (`:28-35`) become `?` after the log line.
//! 3. **The two id-addressed methods answer `Result<(), BaseError>`.** Upstream
//!    returns `None` early when the type lookup fails (`:49`, `:64`) and otherwise
//!    awaits the manager, whose own `Option<bool>` answer it discards; the port
//!    keeps the early return and discards the same way.
//! 4. **`__get_mem_type_from_index` is `mem_type_from_index`, private.** The name
//!    mangling has no Rust counterpart; the visibility carries the same intent.
//! 5. **`info`/`debug` tracing is dropped.** Upstream's `debug` at `:20` is
//!    dropped; the four `warning`s (`:41`, `:56`, `:78`, `:87`) and the `error`
//!    at `:29` are kept.

use std::collections::BTreeMap;
use std::sync::Arc;

use super::base_memory_manager::{AddMemoriesRequest, MemoryManager};
use crate::common::exception::BaseError;
use crate::memory::long_term::manage::mem_model::memory_unit::BaseMemoryUnit;
use crate::memory::storage::memory_index::MemoryIndex;

/// Python `WriteManager` (`write_manager.py:12`).
pub struct WriteManager {
    /// `self.managers` (`:14`) — keyed by the memory type string the engine
    /// registers the manager under, which is not always the manager's own
    /// `mem_type` (the fragment manager answers to three keys but names itself
    /// `fragment`).
    managers: BTreeMap<String, Arc<dyn MemoryManager>>,
    /// `self.memory_index` (`:15`) — read only by the type lookup (`:73`).
    memory_index: Arc<dyn MemoryIndex>,
}

impl WriteManager {
    /// `WriteManager(managers, memory_index)` (`:13`).
    pub fn new(
        managers: BTreeMap<String, Arc<dyn MemoryManager>>,
        memory_index: Arc<dyn MemoryIndex>,
    ) -> Self {
        Self {
            managers,
            memory_index,
        }
    }

    /// `add_memories` (`:17-36`) — every distinct manager, then the units they
    /// answered.
    ///
    /// The first failing manager stops the walk and its error is returned
    /// (upstream re-raises, `:35`), so a partial `result` is dropped.
    pub async fn add_memories(
        &self,
        request: AddMemoriesRequest<'_>,
    ) -> Result<Vec<BaseMemoryUnit>, BaseError> {
        if request.memories.is_empty() {
            return Ok(Vec::new());
        }

        let mut result = Vec::new();
        for manager in self.unique_managers() {
            let units = manager
                .add_memories(AddMemoriesRequest {
                    user_id: request.user_id,
                    scope_id: request.scope_id,
                    memories: request.memories,
                    llm: request.llm,
                })
                .await
                .inspect_err(|error| {
                    log::error!(
                        "[memory] Failed to add mem, memory_type={}, exception={error}",
                        manager.mem_type()
                    );
                })?;
            result.extend(units);
        }
        Ok(result)
    }

    /// `update_mem_by_id` (`:38-51`) — route by the index's document type.
    ///
    /// A type the index cannot supply, or one no manager owns, is a warning and
    /// no write (`:40-49`).
    pub async fn update_mem_by_id(
        &self,
        user_id: &str,
        scope_id: &str,
        mem_id: &str,
        memory: &str,
    ) -> Result<(), BaseError> {
        let Some(mem_type) = self.mem_type_from_index(user_id, scope_id, mem_id).await? else {
            log::warn!(
                "[memory] Skipping this update due to failure in getting memory type, memory_id={mem_id}, user_id={user_id}, scope_id={scope_id}"
            );
            return Ok(());
        };
        if let Some(manager) = self.managers.get(&mem_type) {
            manager.update(user_id, scope_id, mem_id, memory).await?;
        }
        Ok(())
    }

    /// `delete_mem_by_id` (`:53-66`) — the delete half of the same route.
    pub async fn delete_mem_by_id(
        &self,
        user_id: &str,
        scope_id: &str,
        mem_id: &str,
    ) -> Result<(), BaseError> {
        let Some(mem_type) = self.mem_type_from_index(user_id, scope_id, mem_id).await? else {
            log::warn!(
                "[memory] Skipping this deletion due to failure in getting memory type, memory_id={mem_id}, user_id={user_id}, scope_id={scope_id}"
            );
            return Ok(());
        };
        if let Some(manager) = self.managers.get(&mem_type) {
            manager.delete(user_id, scope_id, mem_id).await?;
        }
        Ok(())
    }

    /// `delete_mem_by_user_id` (`:68-70`) — every distinct manager, each of
    /// which clears its own share of the scope.
    pub async fn delete_mem_by_user_id(
        &self,
        user_id: &str,
        scope_id: &str,
    ) -> Result<(), BaseError> {
        for manager in self.unique_managers() {
            manager.delete_by_user_id(user_id, scope_id).await?;
        }
        Ok(())
    }

    /// `__get_mem_type_from_index` (`:72-94`) — the type of a stored document,
    /// when a manager owns it (divergence 4).
    async fn mem_type_from_index(
        &self,
        user_id: &str,
        scope_id: &str,
        mem_id: &str,
    ) -> Result<Option<String>, BaseError> {
        if let Some(memory_doc) = self
            .memory_index
            .get_by_id(user_id, scope_id, mem_id)
            .await?
        {
            if !memory_doc.type_.is_empty() {
                if self.managers.contains_key(&memory_doc.type_) {
                    return Ok(Some(memory_doc.type_));
                }
                log::warn!(
                    "[memory] Unsupported mem_type, memory_id={mem_id}, memory_type={}, user_id={user_id}, scope_id={scope_id}",
                    memory_doc.type_
                );
            }
        }
        log::warn!(
            "[memory] Nonexistent memory or memory type, memory_id={mem_id}, user_id={user_id}, scope_id={scope_id}"
        );
        Ok(None)
    }

    /// `set(self.managers.values())` (`:23`, `:69`) — each manager once, by
    /// identity, in this map's key order (divergence 1).
    fn unique_managers(&self) -> Vec<Arc<dyn MemoryManager>> {
        let mut unique: Vec<Arc<dyn MemoryManager>> = Vec::new();
        for manager in self.managers.values() {
            let already_kept = unique
                .iter()
                .any(|kept| std::ptr::addr_eq(Arc::as_ptr(kept), Arc::as_ptr(manager)));
            if !already_kept {
                unique.push(Arc::clone(manager));
            }
        }
        unique
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    use async_trait::async_trait;
    use serde_json::Value;

    use super::super::base_memory_manager::ManagerSearchRequest;
    use crate::memory::long_term::manage::mem_model::memory_unit::{
        FragmentMemoryUnit, MemoryType, SummaryUnit,
    };
    use crate::memory::storage::memory_index::{MemoryDoc, MemoryIndex};
    use crate::memory::storage::testing::{DeterministicEmbedding, InMemoryMemoryIndex};

    /// A manager that names the calls it received, and can fail on demand.
    struct RecordingManager {
        mem_type: &'static str,
        calls: Arc<Mutex<Vec<String>>>,
        failing: bool,
    }

    impl RecordingManager {
        fn new(mem_type: &'static str, calls: Arc<Mutex<Vec<String>>>) -> Self {
            Self {
                mem_type,
                calls,
                failing: false,
            }
        }

        fn failing(mem_type: &'static str, calls: Arc<Mutex<Vec<String>>>) -> Self {
            Self {
                mem_type,
                calls,
                failing: true,
            }
        }

        fn record(&self, call: String) {
            self.calls.lock().expect("lock").push(call);
        }
    }

    #[async_trait]
    impl MemoryManager for RecordingManager {
        fn mem_type(&self) -> &str {
            self.mem_type
        }

        async fn add_memories(
            &self,
            request: AddMemoriesRequest<'_>,
        ) -> Result<Vec<BaseMemoryUnit>, BaseError> {
            self.record(format!("add:{}", self.mem_type));
            if self.failing {
                return Err(super::super::base_memory_manager::manager_error(
                    crate::common::exception::StatusCode::MemoryAddMemoryExecutionError,
                    self.mem_type,
                    "boom",
                ));
            }
            Ok(request
                .memories
                .values()
                .flatten()
                .filter(|unit| unit.as_summary().is_some())
                .cloned()
                .collect())
        }

        async fn update(
            &self,
            _user_id: &str,
            _scope_id: &str,
            mem_id: &str,
            new_memory: &str,
        ) -> Result<Option<bool>, BaseError> {
            self.record(format!("update:{}:{mem_id}:{new_memory}", self.mem_type));
            Ok(Some(true))
        }

        async fn delete(
            &self,
            _user_id: &str,
            _scope_id: &str,
            mem_id: &str,
        ) -> Result<Option<bool>, BaseError> {
            self.record(format!("delete:{}:{mem_id}", self.mem_type));
            Ok(Some(true))
        }

        async fn delete_by_user_id(
            &self,
            user_id: &str,
            scope_id: &str,
        ) -> Result<Option<bool>, BaseError> {
            self.record(format!(
                "delete_by_user_id:{}:{user_id}:{scope_id}",
                self.mem_type
            ));
            Ok(Some(true))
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
            _request: ManagerSearchRequest<'_>,
        ) -> Result<Option<Vec<Value>>, BaseError> {
            Ok(None)
        }
    }

    fn summary(id: &str) -> BaseMemoryUnit {
        BaseMemoryUnit::Summary(SummaryUnit::new(id, "a summary", None, ""))
    }

    fn memories(units: Vec<BaseMemoryUnit>) -> BTreeMap<String, Vec<BaseMemoryUnit>> {
        BTreeMap::from([("summary".to_string(), units)])
    }

    fn index() -> Arc<dyn MemoryIndex> {
        let index = InMemoryMemoryIndex::new();
        index.set_embedding_model(Arc::new(DeterministicEmbedding::new(4)));
        Arc::new(index)
    }

    /// The `(managers, calls)` pair the tests share: one manager registered
    /// under `summary`, one under the three fragment types.
    fn dispatcher(
        failing: Option<&'static str>,
    ) -> (WriteManager, Arc<Mutex<Vec<String>>>, Arc<dyn MemoryIndex>) {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let mut managers: BTreeMap<String, Arc<dyn MemoryManager>> = BTreeMap::new();
        // One manager object under three keys, as the engine registers the
        // fragment manager.
        let fragment: Arc<dyn MemoryManager> = match failing {
            Some("fragment") => Arc::new(RecordingManager::failing("fragment", Arc::clone(&calls))),
            _ => Arc::new(RecordingManager::new("fragment", Arc::clone(&calls))),
        };
        for mem_type in ["user_profile", "semantic_memory", "episodic_memory"] {
            managers.insert(mem_type.to_string(), Arc::clone(&fragment));
        }
        managers.insert(
            "summary".to_string(),
            match failing {
                Some("summary") => {
                    Arc::new(RecordingManager::failing("summary", Arc::clone(&calls)))
                }
                _ => Arc::new(RecordingManager::new("summary", Arc::clone(&calls))),
            },
        );
        let index = index();
        (
            WriteManager::new(managers, Arc::clone(&index)),
            calls,
            index,
        )
    }

    fn recorded(calls: &Arc<Mutex<Vec<String>>>) -> Vec<String> {
        calls.lock().expect("lock").clone()
    }

    #[tokio::test]
    async fn add_memories_runs_each_distinct_manager_once() {
        // `:23` — `set(self.managers.values())`: the fragment manager answers
        // under three keys but is called once (divergence 1).
        let (dispatcher, calls, _index) = dispatcher(None);
        let units = memories(vec![summary("m1")]);

        let added = dispatcher
            .add_memories(AddMemoriesRequest {
                user_id: "u1",
                scope_id: "s1",
                memories: &units,
                llm: None,
            })
            .await
            .expect("add");

        assert_eq!(
            recorded(&calls),
            vec!["add:fragment".to_string(), "add:summary".to_string(),],
            "fragment under three keys, once; summary once"
        );
        assert_eq!(added.len(), 2, "each manager answered the summary unit");
    }

    #[tokio::test]
    async fn empty_memories_touch_no_manager() {
        // `:19-21`.
        let (dispatcher, calls, _index) = dispatcher(None);
        let units = BTreeMap::new();

        let added = dispatcher
            .add_memories(AddMemoriesRequest {
                user_id: "u1",
                scope_id: "s1",
                memories: &units,
                llm: None,
            })
            .await
            .expect("add");
        assert!(added.is_empty());
        assert!(recorded(&calls).is_empty());
    }

    #[tokio::test]
    async fn a_failing_manager_stops_the_walk_and_propagates() {
        // `:28-35` — the error is logged and re-raised, so the units already
        // collected are dropped.
        let (dispatcher, calls, _index) = dispatcher(Some("fragment"));
        let units = memories(vec![summary("m1")]);

        let err = dispatcher
            .add_memories(AddMemoriesRequest {
                user_id: "u1",
                scope_id: "s1",
                memories: &units,
                llm: None,
            })
            .await
            .expect_err("fragment fails");
        assert_eq!(err.code(), 158002);
        // The fragment manager is first, so the summary manager never runs.
        assert_eq!(recorded(&calls), vec!["add:fragment".to_string()]);
    }

    #[tokio::test]
    async fn update_and_delete_route_by_the_documents_type() {
        // `:38-66` — the type comes from the index, not the caller.
        let (dispatcher, calls, index) = dispatcher(None);
        index
            .add_memories(
                "u1",
                "s1",
                &[MemoryDoc {
                    id: "m1".to_string(),
                    text: "stored".to_string(),
                    type_: "summary".to_string(),
                    ..MemoryDoc::default()
                }],
            )
            .await
            .expect("index add");

        dispatcher
            .update_mem_by_id("u1", "s1", "m1", "rewritten")
            .await
            .expect("update");
        dispatcher
            .delete_mem_by_id("u1", "s1", "m1")
            .await
            .expect("delete");

        assert_eq!(
            recorded(&calls),
            vec![
                "update:summary:m1:rewritten".to_string(),
                "delete:summary:m1".to_string(),
            ]
        );
    }

    #[tokio::test]
    async fn a_document_no_manager_owns_is_skipped() {
        // `:76-85` — "Unsupported mem_type": the doc exists, the type is
        // unknown, so nothing is written.
        let (dispatcher, calls, index) = dispatcher(None);
        index
            .add_memories(
                "u1",
                "s1",
                &[MemoryDoc {
                    id: "m1".to_string(),
                    text: "stored".to_string(),
                    type_: "unheard_of".to_string(),
                    ..MemoryDoc::default()
                }],
            )
            .await
            .expect("index add");

        dispatcher
            .update_mem_by_id("u1", "s1", "m1", "rewritten")
            .await
            .expect("update");
        dispatcher
            .delete_mem_by_id("u1", "s1", "m1")
            .await
            .expect("delete");
        assert!(recorded(&calls).is_empty());
    }

    #[tokio::test]
    async fn an_absent_document_is_skipped() {
        // `:87-94` — "Nonexistent memory or memory type".
        let (dispatcher, calls, _index) = dispatcher(None);

        dispatcher
            .update_mem_by_id("u1", "s1", "absent", "rewritten")
            .await
            .expect("update");
        dispatcher
            .delete_mem_by_id("u1", "s1", "absent")
            .await
            .expect("delete");
        assert!(recorded(&calls).is_empty());
    }

    #[tokio::test]
    async fn delete_by_user_id_runs_each_distinct_manager_once() {
        // `:68-70`.
        let (dispatcher, calls, _index) = dispatcher(None);

        dispatcher
            .delete_mem_by_user_id("u1", "s1")
            .await
            .expect("delete");
        assert_eq!(
            recorded(&calls),
            vec![
                "delete_by_user_id:fragment:u1:s1".to_string(),
                "delete_by_user_id:summary:u1:s1".to_string(),
            ]
        );
    }

    #[test]
    fn the_fragment_unit_has_no_port_counterpart_in_the_dispatcher() {
        // The document type is the only route back to a manager; a unit's own
        // `mem_type` is not consulted (`:72-94`).
        let unit = BaseMemoryUnit::Fragment(FragmentMemoryUnit {
            mem_type: MemoryType::UserProfile,
            mem_id: "f1".to_string(),
            content: "likes tea".to_string(),
            message_mem_id: None,
            timestamp: String::new(),
            operation_type: None,
        });
        assert!(unit.as_summary().is_none());
    }
}
