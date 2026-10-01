//! Graph-store persistence surface.
//!
//! Ported from `com.openjiuwen.core.graph.store.{Store, GraphStore,
//! GraphStoreState, InMemoryStore}`. Collapses vs Java:
//! - `Store` (interface) + `GraphStore` (concrete logging decorator) -> one
//!   `GraphStore` trait (the shape session/checkpointer holds as
//!   `Option<&dyn GraphStore>`). `InMemoryStore` is the concrete impl.
//! - `GraphStoreState` (6-field struct) -> opaque `GraphStoreState(Value)`
//!   newtype; the session/checkpointer stores/restores it opaquely and the
//!   graph engine that interprets the fields stays Java.
//!
//! # Sync seam vs async engine surface
//!
//! The sync [`GraphStore`] trait here is the **session/checkpointer seam** and
//! stays as-is. The async engine surface — Python's `Store` ABC, `GraphState`,
//! `PendingNode`, `create_state` and the `GraphStore` logging decorator —
//! lives in [`base`], with the in-memory implementation in [`inmemory`]; see
//! those modules' docs for the two-`GraphStore` / two-`InMemoryStore` notes.

pub mod base;
pub mod inmemory;

use std::collections::HashMap;
use std::sync::Mutex;

use serde_json::Value;

// Engine-facing async surface (Python `graph.store.base`).
pub use base::{create_state, GraphState, PendingError, PendingNode, Store};

// ---- GraphStoreState (opaque Value newtype) ----

/// Opaque graph-store state snapshot (Java `GraphStoreState`, a 6-field struct).
/// Carried as a single `Value` because the session/checkpointer layer only
/// stores/restores it opaquely - the graph engine that interprets the fields
/// stays Java. (Faithful to the plan's `GraphStoreState(Value)` intent.)
#[derive(Debug, Clone)]
pub struct GraphStoreState(pub Value);

impl GraphStoreState {
    pub fn new(value: Value) -> Self {
        Self(value)
    }
    pub fn value(&self) -> &Value {
        &self.0
    }
    pub fn into_value(self) -> Value {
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
/// entries. Deep-copy isolation is `Clone` on `GraphStoreState` (`Value` is
/// deep-`Clone`), replacing Java's reflective `deepCopy` walker.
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::stream_actor::ActorManager;
    use serde_json::json;

    #[test]
    fn in_memory_store_get_save_delete() {
        let store = InMemoryStore::new();
        store.save("s1", "ns1", GraphStoreState::new(json!({"step": 1})));
        assert_eq!(store.get("s1", "ns1").unwrap().value()["step"], json!(1));
        assert!(store.get("s1", "missing").is_none());

        // prefix delete: "ns1" prefix matches "ns1" and "ns1:child"
        store.save("s1", "ns1:child", GraphStoreState::new(json!({})));
        store.delete("s1", Some("ns1"));
        assert!(store.get("s1", "ns1").is_none());
        assert!(store.get("s1", "ns1:child").is_none());
        // session entry dropped when its ns-map empties.
        assert!(store.get("s1", "anything").is_none());

        // delete-all by None.
        store.save("s2", "nsX", GraphStoreState::new(json!({})));
        store.delete("s2", None);
        assert!(store.get("s2", "nsX").is_none());
    }

    #[test]
    fn graph_store_trait_object_holdable() {
        // Arc<dyn GraphStore> + Arc<dyn ActorManager> are the shapes the
        // checkpointer/session layer holds.
        let store: std::sync::Arc<dyn GraphStore> = std::sync::Arc::new(InMemoryStore::new());
        store.save("s", "ns", GraphStoreState::new(json!({})));
        assert!(store.get("s", "ns").is_some());

        struct NoopActor;
        impl ActorManager for NoopActor {
            fn shutdown(&self) {}
            fn await_completion(&self) {}
        }
        let _am: std::sync::Arc<dyn ActorManager> = std::sync::Arc::new(NoopActor);
    }
}
