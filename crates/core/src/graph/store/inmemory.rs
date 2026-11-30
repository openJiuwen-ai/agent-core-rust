//! In-memory async [`Store`] (Python `openjiuwen.core.graph.store.inmemory`).
//!
//! Python → Rust mapping:
//!
//! | Python | Rust | Note |
//! |---|---|---|
//! | `store_ck: defaultdict[str, Dict[str, GraphState]]` | `store: Mutex<HashMap<String, HashMap<String, GraphState>>>` | `{ session_id: { ns: state } }`, insertion via `entry().or_default()` equals `defaultdict(dict)` |
//! | `copy.deepcopy` on get/save | `Clone` on `GraphState` | deep copy without reflection |
//! | `delete(session_id, ns=None)` | same signature | `None` wipes the whole session; `Some(prefix)` deletes by **prefix** match and drops the session entry if it empties |
//! | `_delete_ns_by_prefix` static helper | private `fn delete_ns_by_prefix` | collect matching keys first, then remove (no mutation during iteration) |
//!
//! # Two `InMemoryStore`s
//!
//! Like the two `GraphStore`s (see [`super::base`]): the crate also has a
//! **sync** `InMemoryStore` — the session/checkpointer seam, since 2026-10-08
//! at `store::checkpoint::inmemory::InMemoryStore` (it moved out of `graph`
//! with the face, and its payload is an opaque `Value`) — while this is the
//! **async** engine-facing one over [`GraphState`]. Both keep the upstream
//! name; this one is deliberately NOT re-exported at `graph::store` to avoid
//! the ambiguity — engine call sites spell it
//! `graph::store::inmemory::InMemoryStore`.
//!
//! Poisoned-lock handling mirrors the sync seam (`if let Ok(..)` swallow): no
//! code path holds this lock across a panic, and Python has no equivalent
//! concern (GIL, no unwinding mid-mutation).

use std::collections::HashMap;
use std::sync::Mutex;

use async_trait::async_trait;

use super::base::{GraphState, Store};
use crate::common::exception::BaseError;

/// In-memory [`Store`] (Python `InMemoryStore`, `store/inmemory.py:13`).
#[derive(Debug, Default)]
pub struct InMemoryStore {
    /// Latest graph state per session per namespace — Python `store_ck`
    /// (`defaultdict(dict)`); `Clone`-on-read/write gives the `deepcopy`
    /// isolation.
    store: Mutex<HashMap<String, HashMap<String, GraphState>>>,
}

impl InMemoryStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// Python `_delete_ns_by_prefix`: remove every key starting with `prefix`.
    fn delete_ns_by_prefix(sub_map: &mut HashMap<String, GraphState>, prefix: &str) {
        let ns_to_delete: Vec<String> = sub_map
            .keys()
            .filter(|ns| ns.starts_with(prefix))
            .cloned()
            .collect();
        for ns in ns_to_delete {
            sub_map.remove(&ns);
        }
    }
}

#[async_trait]
impl Store for InMemoryStore {
    async fn get(&self, session_id: &str, ns: &str) -> Result<Option<GraphState>, BaseError> {
        // Python: copy.deepcopy(self.store_ck.get(session_id, {}).get(ns))
        Ok(self
            .store
            .lock()
            .ok()
            .and_then(|store| store.get(session_id).and_then(|s| s.get(ns)).cloned()))
    }

    async fn save(&self, session_id: &str, ns: &str, state: &GraphState) -> Result<(), BaseError> {
        // Python: self.store_ck[session_id][ns] = copy.deepcopy(state)
        if let Ok(mut store) = self.store.lock() {
            store
                .entry(session_id.to_string())
                .or_default()
                .insert(ns.to_string(), state.clone());
        }
        Ok(())
    }

    async fn delete(&self, session_id: &str, ns: Option<&str>) -> Result<(), BaseError> {
        let Ok(mut store) = self.store.lock() else {
            return Ok(());
        };
        if !store.contains_key(session_id) {
            // Conversation ID doesn't exist, nothing to delete.
            return Ok(());
        }
        match ns {
            None => {
                // Delete all namespaces for this session_id.
                store.remove(session_id);
            }
            Some(prefix) => {
                // Delete specific namespace(s) by prefix under session_id.
                if let Some(sub_map) = store.get_mut(session_id) {
                    Self::delete_ns_by_prefix(sub_map, prefix);
                    // Clean the session entry up if it became empty.
                    if sub_map.is_empty() {
                        store.remove(session_id);
                    }
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::pregel::base::ChannelSnapshot;
    use crate::graph::pregel::message::Message;
    use crate::graph::store::base::{create_state, GraphStore, PendingNode};
    use indexmap::IndexMap;
    use std::sync::Arc;

    // ---- helpers (mirror test_graph_store.py's fixtures) ----

    /// Python's local `Message("pending msg")` dummy — the real [`Message`]
    /// fills the same role (the store treats it opaquely).
    fn pending_msg() -> Message {
        Message::trigger("node1", "pending msg")
    }

    /// Python's `DummyChannel`/`{"ch1": 42}` snapshot stand-in.
    fn ch_snapshot() -> ChannelSnapshot {
        ChannelSnapshot::Trigger {
            messages: vec![Message::trigger("__start__", "ch1")],
        }
    }

    fn sample_state(ns: &str, step: i64, status: &str) -> GraphState {
        let mut channel_snapshot = IndexMap::new();
        channel_snapshot.insert("ch1".to_string(), vec![ch_snapshot()]);
        let mut pending_node = IndexMap::new();
        pending_node.insert(
            "node1".to_string(),
            PendingNode {
                node_name: "n1".to_string(),
                status: status.to_string(),
                exception: vec![],
            },
        );
        create_state(
            ns.to_string(),
            step,
            channel_snapshot,
            Some(vec![pending_msg()]),
            Some(pending_node),
            None,
        )
    }

    // ---- test_graph_store.py: _test_memory_checkpoint_saver ----

    #[tokio::test]
    async fn memory_checkpoint_saver_basic() {
        let saver = InMemoryStore::new();
        let conversation_id = "conv_123";
        let ns = "default";
        let checkpoint = sample_state(ns, 1, "running");

        // ---- Save checkpoint ----
        saver.save(conversation_id, ns, &checkpoint).await.expect("save");

        // ---- Get checkpoint ----
        let loaded = saver.get(conversation_id, ns).await.expect("get");
        let loaded = loaded.expect("Loaded checkpoint should not be None.");
        assert_eq!(loaded.step, 1);
        assert_eq!(loaded.channel_values["ch1"], vec![ch_snapshot()]);
        assert_eq!(loaded.pending_buffer, vec![pending_msg()]);
        assert_eq!(loaded.pending_node["node1"].status, "running");
        assert_eq!(loaded.pending_node["node1"].node_name, "n1");

        // ---- Delete conversation (ns omitted → whole session) ----
        saver.delete(conversation_id, None).await.expect("delete");
        let deleted = saver.get(conversation_id, ns).await.expect("get after delete");
        assert!(
            deleted.is_none(),
            "After delete, checkpoint should be None."
        );
    }

    // ---- test_graph_store.py: _test_delete_checkpoint_by_ns_prefix ----

    #[tokio::test]
    async fn delete_checkpoint_by_ns_prefix() {
        let saver = InMemoryStore::new();
        let conversation_id = "conv_123";
        let checkpoint1 = sample_state("apple", 1, "running1");
        let checkpoint2 = sample_state("apple:orange", 2, "running2");

        // ---- Save checkpoints ----
        saver
            .save(conversation_id, "apple", &checkpoint1)
            .await
            .expect("save 1");
        saver
            .save(conversation_id, "apple:orange", &checkpoint2)
            .await
            .expect("save 2");

        let loaded1 = saver.get(conversation_id, "apple").await.expect("get 1");
        assert!(loaded1.is_some(), "Loaded1 checkpoint should not be None.");
        let loaded2 = saver
            .get(conversation_id, "apple:orange")
            .await
            .expect("get 2");
        assert!(loaded2.is_some(), "Loaded2 checkpoint should not be None.");

        // "apple" is a prefix of both "apple" and "apple:orange".
        saver
            .delete(conversation_id, Some("apple"))
            .await
            .expect("delete by prefix");

        let loaded1 = saver.get(conversation_id, "apple").await.expect("get 1");
        assert!(
            loaded1.is_none(),
            "After delete, loaded1 checkpoint should be None."
        );
        let loaded2 = saver
            .get(conversation_id, "apple:orange")
            .await
            .expect("get 2");
        assert!(
            loaded2.is_none(),
            "After delete, loaded2 checkpoint should be None."
        );
    }

    // ---- test_graph_store.py: _test_memory_graph_store (decorator) ----

    #[tokio::test]
    async fn memory_graph_store_decorator_round_trip() {
        let saver = Arc::new(InMemoryStore::new());
        let graph_checkpoint = GraphStore::new(saver.clone());

        let conversation_id = "conv_321";
        let ns = "default_ns";
        let checkpoint = sample_state(ns, 2, "running2");

        graph_checkpoint
            .save(conversation_id, ns, &checkpoint)
            .await
            .expect("decorator save");

        // read back through the raw saver, like the Python test
        let loaded = saver.get(conversation_id, ns).await.expect("get");
        let loaded = loaded.expect("Loaded checkpoint should not be None.");
        assert_eq!(loaded.step, 2);
        assert_eq!(loaded.channel_values["ch1"], vec![ch_snapshot()]);
        assert_eq!(loaded.pending_buffer, vec![pending_msg()]);
        assert_eq!(loaded.pending_node["node1"].status, "running2");
        // (the Python fixture spells node_name="n2" here; our helper pins
        // "n1" — the round-trip assertion is the point, not the literal)
        assert_eq!(loaded.pending_node["node1"].node_name, "n1");

        // ---- Delete by exact ns (prefix of itself) ----
        saver.delete(conversation_id, Some(ns)).await.expect("delete");
        let deleted = saver.get(conversation_id, ns).await.expect("get after delete");
        assert!(deleted.is_none(), "After delete, checkpoint should be None.");
    }

    // ---- 额外自测（§4.6：Python 未覆盖但 Rust 必须验证）----

    #[tokio::test]
    async fn delete_none_removes_every_namespace_of_the_session_only() {
        let saver = InMemoryStore::new();
        let a = sample_state("wf:a", 1, "running");
        let b = sample_state("wf:b", 2, "running");
        let other = sample_state("other", 3, "running");
        saver.save("s1", "wf:a", &a).await.expect("save");
        saver.save("s1", "wf:b", &b).await.expect("save");
        saver.save("s2", "other", &other).await.expect("save");

        saver.delete("s1", None).await.expect("delete all");
        assert!(saver.get("s1", "wf:a").await.expect("get").is_none());
        assert!(saver.get("s1", "wf:b").await.expect("get").is_none());
        // a sibling session survives
        assert!(saver.get("s2", "other").await.expect("get").is_some());
    }

    #[tokio::test]
    async fn prefix_delete_spares_non_matching_namespaces() {
        let saver = InMemoryStore::new();
        let apple = sample_state("apple", 1, "running");
        let orange = sample_state("apple:orange", 2, "running");
        let banana = sample_state("banana", 3, "running");
        saver.save("s", "apple", &apple).await.expect("save");
        saver.save("s", "apple:orange", &orange).await.expect("save");
        saver.save("s", "banana", &banana).await.expect("save");

        saver.delete("s", Some("apple")).await.expect("delete");
        assert!(saver.get("s", "apple").await.expect("get").is_none());
        assert!(saver.get("s", "apple:orange").await.expect("get").is_none());
        assert!(saver.get("s", "banana").await.expect("get").is_some());
    }

    #[tokio::test]
    async fn save_clones_isolate_store_and_caller() {
        let saver = InMemoryStore::new();
        let mut original = sample_state("default", 1, "running");
        saver.save("s", "default", &original).await.expect("save");

        // mutate the caller's copy — store must be unaffected
        original.step = 99;
        original.pending_buffer.clear();
        let loaded = saver.get("s", "default").await.expect("get").expect("state");
        assert_eq!(loaded.step, 1);
        assert_eq!(loaded.pending_buffer, vec![pending_msg()]);

        // mutate the returned clone — same
        let mut returned = saver.get("s", "default").await.expect("get").expect("state");
        returned.step = 42;
        let again = saver.get("s", "default").await.expect("get").expect("state");
        assert_eq!(again.step, 1);
    }

    #[tokio::test]
    async fn save_overwrites_previous_state_for_same_key() {
        let saver = InMemoryStore::new();
        saver
            .save("s", "ns", &sample_state("ns", 1, "running"))
            .await
            .expect("save 1");
        saver
            .save("s", "ns", &sample_state("ns", 2, "running"))
            .await
            .expect("save 2");
        let loaded = saver.get("s", "ns").await.expect("get").expect("state");
        assert_eq!(loaded.step, 2);
    }

    #[tokio::test]
    async fn get_missing_session_or_namespace_returns_none() {
        let saver = InMemoryStore::new();
        assert!(saver.get("ghost", "ns").await.expect("get").is_none());
        saver
            .save("s", "ns1", &sample_state("ns1", 1, "running"))
            .await
            .expect("save");
        assert!(saver.get("s", "ns2").await.expect("get").is_none());
    }

    #[tokio::test]
    async fn delete_missing_session_is_ok_noop() {
        let saver = InMemoryStore::new();
        saver.delete("ghost", None).await.expect("delete all");
        saver.delete("ghost", Some("prefix")).await.expect("delete ns");
        // the store still works afterwards
        saver
            .save("ghost", "ns", &sample_state("ns", 1, "running"))
            .await
            .expect("save");
        assert!(saver.get("ghost", "ns").await.expect("get").is_some());
    }

    #[tokio::test]
    async fn session_entry_cleanup_keeps_store_reusable() {
        // after a prefix delete empties the session map, the entry is dropped
        // and the same session can be written again
        let saver = InMemoryStore::new();
        saver
            .save("s1", "ns1", &sample_state("ns1", 1, "running"))
            .await
            .expect("save");
        saver.delete("s1", Some("ns1")).await.expect("delete");
        assert!(saver.get("s1", "anything").await.expect("get").is_none());
        saver
            .save("s1", "ns1:child", &sample_state("ns1:child", 2, "running"))
            .await
            .expect("save");
        assert!(
            saver
                .get("s1", "ns1:child")
                .await
                .expect("get")
                .is_some()
        );
    }

    #[tokio::test]
    async fn shared_as_arc_dyn_store_across_tasks() {
        // the shape the engine holds (Option<Arc<dyn Store>>) and the interior
        // mutability story: concurrent saves from spawned tasks
        let store: Arc<dyn Store> = Arc::new(InMemoryStore::new());
        let mut handles = Vec::new();
        for t in 0..4 {
            let store = store.clone();
            handles.push(tokio::spawn(async move {
                let ns = format!("wf:{t}");
                let state = sample_state(&ns, t + 1, "running");
                store.save("s", &ns, &state).await.expect("save");
                let loaded = store.get("s", &ns).await.expect("get").expect("state");
                assert_eq!(loaded.step, t + 1);
            }));
        }
        for h in handles {
            h.await.expect("join");
        }
        // and the engine-shape holdable check
        let engine_view: Option<Arc<dyn Store>> = Some(store);
        assert!(engine_view.is_some());
    }
}
