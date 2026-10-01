//! Graph-store persistence surface.
//!
//! Ported from `com.openjiuwen.core.graph.store.{Store, GraphStore,
//! GraphStoreState, InMemoryStore}`. Collapses vs Java:
//! - `Store` (interface) + `GraphStore` (concrete logging decorator) -> one
//!   `GraphStore` trait (the shape session/checkpointer holds as
//!   `Option<&dyn GraphStore>`). `InMemoryStore` is the concrete impl.
//! - `GraphStoreState` (6-field struct) -> newtype over the structured
//!   [`GraphState`] (was an opaque `Value` wrapper before C13; the engine now
//!   interprets the fields in Rust, so the payload is strongly typed).
//!
//! # Sync seam vs async engine surface
//!
//! The sync [`GraphStore`] trait here is the **session/checkpointer seam** and
//! stays as-is; [`SyncStoreAdapter`] bridges it to the async [`Store`] the
//! engine holds. The async engine surface — Python's `Store` ABC, `GraphState`,
//! `PendingNode`, `create_state` and the `GraphStore` logging decorator —
//! lives in [`base`], with the in-memory implementation in [`inmemory`]; see
//! those modules' docs for the two-`GraphStore` / two-`InMemoryStore` notes.

pub mod base;
pub mod inmemory;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use serde::{Deserialize, Serialize};

use crate::common::exception::BaseError;

// Engine-facing async surface (Python `graph.store.base`).
pub use base::{create_state, GraphState, PendingError, PendingNode, Store};

// ---- GraphStoreState (structured newtype) ----

/// Graph-store state snapshot carried across the sync seam (Java
/// `GraphStoreState`, a 6-field struct; payload is the engine's [`GraphState`]
/// since C13). The session/checkpointer layer stores/restores it without
/// interpreting the fields; the async engine reads them via [`Store`].
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct GraphStoreState(pub GraphState);

impl GraphStoreState {
    pub fn new(value: GraphState) -> Self {
        Self(value)
    }
    pub fn value(&self) -> &GraphState {
        &self.0
    }
    pub fn into_value(self) -> GraphState {
        self.0
    }
}

// ---- GraphStore trait + InMemoryStore ----

/// Graph-store interface (Java `Store` + `GraphStore` decorator collapsed into
/// the trait the session/checkpointer layer holds as `Option<&dyn GraphStore>`).
///
/// `delete` with `ns = None` wipes ALL namespaces for the session; `Some(ns)`
/// deletes by prefix match (hierarchical namespaces, Java `InMemoryStore` parity).
pub trait GraphStore: Send + Sync {
    fn get(&self, session_id: &str, ns: &str) -> Option<GraphStoreState>;
    fn save(&self, session_id: &str, ns: &str, state: GraphStoreState);
    fn delete(&self, session_id: &str, ns: Option<&str>);
}

/// In-memory `GraphStore` (Java `InMemoryStore`). `HashMap` keyed by session
/// then namespace; `delete` does prefix matching and drops empty session
/// entries. Deep-copy isolation is `Clone` on `GraphStoreState` (the inner
/// `GraphState` clones deeply), replacing Java's reflective `deepCopy` walker.
#[derive(Default)]
pub struct InMemoryStore {
    inner: Mutex<HashMap<String, HashMap<String, GraphStoreState>>>,
}

impl InMemoryStore {
    pub fn new() -> Self {
        Self::default()
    }
}

impl GraphStore for InMemoryStore {
    fn get(&self, session_id: &str, ns: &str) -> Option<GraphStoreState> {
        let inner = self.inner.lock().ok()?;
        inner.get(session_id)?.get(ns).cloned()
    }

    fn save(&self, session_id: &str, ns: &str, state: GraphStoreState) {
        if let Ok(mut inner) = self.inner.lock() {
            inner
                .entry(session_id.to_string())
                .or_default()
                .insert(ns.to_string(), state);
        }
    }

    fn delete(&self, session_id: &str, ns: Option<&str>) {
        if let Ok(mut inner) = self.inner.lock() {
            match ns {
                None => {
                    inner.remove(session_id);
                }
                Some(prefix) => {
                    if let Some(session_map) = inner.get_mut(session_id) {
                        let to_remove: Vec<String> = session_map
                            .keys()
                            .filter(|k| k.starts_with(prefix))
                            .cloned()
                            .collect();
                        for k in to_remove {
                            session_map.remove(&k);
                        }
                        if session_map.is_empty() {
                            inner.remove(session_id);
                        }
                    }
                }
            }
        }
    }
}

// ---- SyncStoreAdapter (sync seam -> async engine surface) ----

/// Bridge from the sync [`GraphStore`] seam to the async [`Store`] the engine
/// holds (design doc §4.3, minimal-churn decision 2026-10-01: keep the sync
/// seam for its 9 session/checkpointer consumers, adapt rather than rewrite).
///
/// ⚠️ Existing sync impls are in-memory or local KV (HashMap / rusqlite) —
/// short, non-blocking calls, so plain delegation is fine. A future remote KV
/// (Redis etc.) needs `spawn_blocking` or a direct async `Store` impl instead.
pub struct SyncStoreAdapter(pub Arc<dyn GraphStore>);

#[async_trait]
impl Store for SyncStoreAdapter {
    async fn get(&self, session_id: &str, ns: &str) -> Result<Option<GraphState>, BaseError> {
        Ok(self.0.get(session_id, ns).map(GraphStoreState::into_value))
    }

    async fn save(&self, session_id: &str, ns: &str, state: &GraphState) -> Result<(), BaseError> {
        // the sync seam takes ownership; `GraphState` is cheap enough to clone
        // here (it was a `Value` deep-clone before C13)
        self.0
            .save(session_id, ns, GraphStoreState::new(state.clone()));
        Ok(())
    }

    async fn delete(&self, session_id: &str, ns: Option<&str>) -> Result<(), BaseError> {
        self.0.delete(session_id, ns);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::stream_actor::ActorManager;
    use serde_json::json;

    fn state(ns: &str, step: i64) -> GraphState {
        GraphState {
            ns: ns.to_string(),
            step,
            ..GraphState::default()
        }
    }

    #[test]
    fn in_memory_store_get_save_delete() {
        let store = InMemoryStore::new();
        store.save("s1", "ns1", GraphStoreState::new(state("ns1", 1)));
        assert_eq!(store.get("s1", "ns1").unwrap().value().step, 1);
        assert!(store.get("s1", "missing").is_none());

        // prefix delete: "ns1" prefix matches "ns1" and "ns1:child"
        store.save("s1", "ns1:child", GraphStoreState::new(state("ns1:child", 2)));
        store.delete("s1", Some("ns1"));
        assert!(store.get("s1", "ns1").is_none());
        assert!(store.get("s1", "ns1:child").is_none());
        // session entry dropped when its ns-map empties.
        assert!(store.get("s1", "anything").is_none());

        // delete-all by None.
        store.save("s2", "nsX", GraphStoreState::new(state("nsX", 3)));
        store.delete("s2", None);
        assert!(store.get("s2", "nsX").is_none());
    }

    #[test]
    fn graph_store_trait_object_holdable() {
        // Arc<dyn GraphStore> + Arc<dyn ActorManager> are the shapes the
        // checkpointer/session layer holds.
        let store: std::sync::Arc<dyn GraphStore> = std::sync::Arc::new(InMemoryStore::new());
        store.save("s", "ns", GraphStoreState::new(state("ns", 1)));
        assert!(store.get("s", "ns").is_some());

        struct NoopActor;
        #[async_trait::async_trait]
        impl ActorManager for NoopActor {
            fn shutdown(&self) {}
            fn await_completion(&self) {}
            fn sub_workflow_stream(
                &self,
            ) -> Result<crate::session::stream_emitter::AsyncStreamQueue, BaseError> {
                Err(crate::graph::stream_actor::not_sub_graph_error())
            }
            fn mark_producer_done(&self, _producer_id: &str) {}
            async fn produce(
                &self,
                _producer_id: &str,
                _content: serde_json::Value,
                _ability: crate::graph::io::ComponentAbility,
                _first_frame: bool,
            ) -> Result<(), BaseError> {
                Ok(())
            }
            async fn end_message(
                &self,
                _producer_id: &str,
                _ability: crate::graph::io::ComponentAbility,
            ) -> Result<(), BaseError> {
                Ok(())
            }
            async fn consume(
                &self,
                _consumer_id: &str,
                _ability: crate::graph::io::ComponentAbility,
                _schema: Option<&serde_json::Value>,
                _cb: Option<crate::graph::stream_actor::StreamCb>,
            ) -> Result<crate::graph::executable::InputValue, BaseError> {
                Ok(crate::graph::executable::InputValue::Value(
                    serde_json::Value::Null,
                ))
            }
        }
        let _am: std::sync::Arc<dyn ActorManager> = std::sync::Arc::new(NoopActor);
    }

    // ---- GraphStoreState newtype (C13) ----

    #[test]
    fn graph_store_state_newtype_accessors() {
        let inner = state("ns1", 7);
        let wrapped = GraphStoreState::new(inner.clone());
        assert_eq!(wrapped.value(), &inner);
        assert_eq!(wrapped.0, inner); // tuple field stays pub (seam convention)
        let back = wrapped.into_value();
        assert_eq!(back, inner);
    }

    #[test]
    fn graph_store_state_serde_round_trip() {
        // the wrapper serializes as the bare GraphState object (transparent
        // newtype shape: {"ns":..,"step":..,...}) — same wire format the
        // persistence layer writes via `state.value()`
        let wrapped = GraphStoreState::new(state("ns1", 4));
        let v = serde_json::to_value(&wrapped).expect("serialize");
        assert_eq!(v["ns"], json!("ns1"));
        assert_eq!(v["step"], json!(4));
        let back: GraphStoreState = serde_json::from_value(v).expect("deserialize");
        assert_eq!(back, wrapped);
    }

    // ---- SyncStoreAdapter (C13) ----

    #[tokio::test]
    async fn sync_store_adapter_bridges_seam_to_engine() {
        let sync_store: Arc<dyn GraphStore> = Arc::new(InMemoryStore::new());
        let adapter: Arc<dyn Store> = Arc::new(SyncStoreAdapter(sync_store.clone()));

        // miss
        assert!(adapter.get("s1", "ns1").await.expect("get").is_none());

        // save through the adapter, read through the sync seam
        adapter
            .save("s1", "ns1", &state("ns1", 5))
            .await
            .expect("save");
        let seam_state = sync_store.get("s1", "ns1").expect("visible on the seam");
        assert_eq!(seam_state.value().step, 5);

        // read back through the adapter (unwrapped to GraphState)
        let engine_state = adapter.get("s1", "ns1").await.expect("get").expect("present");
        assert_eq!(engine_state, state("ns1", 5));

        // delete through the adapter, gone on both sides
        adapter.delete("s1", Some("ns1")).await.expect("delete");
        assert!(adapter.get("s1", "ns1").await.expect("get").is_none());
        assert!(sync_store.get("s1", "ns1").is_none());
    }

    #[tokio::test]
    async fn sync_store_adapter_reflects_seam_writes() {
        // the adapter is a live bridge: writes through the sync seam are
        // visible to the engine immediately (same underlying store)
        let sync_store: Arc<dyn GraphStore> = Arc::new(InMemoryStore::new());
        let adapter = SyncStoreAdapter(sync_store.clone());
        sync_store.save("s", "ns", GraphStoreState::new(state("ns", 9)));
        let got = adapter.get("s", "ns").await.expect("get").expect("present");
        assert_eq!(got.step, 9);

        // delete-all through the adapter also reaches the seam
        adapter.delete("s", None).await.expect("delete");
        assert!(sync_store.get("s", "ns").is_none());
    }
}
