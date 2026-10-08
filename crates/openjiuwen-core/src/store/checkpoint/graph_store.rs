//! Graph-store face — the synchronous session/checkpointer seam.
//!
//! Ported from Java `com.openjiuwen.core.graph.store.{Store, GraphStore}`
//! (collapsed into one trait: the concrete logging decorator of the same name
//! carries no extra behaviour here), **sunk from `graph::store` on 2026-10-08**.
//!
//! Why it lives here and not in `graph` (§7.2 「归属跟机制走」): the mechanism is
//! *store and fetch*, and `graph` is only the payload's origin and its consumer.
//! Keeping the face there made every storage backend — the concrete implementors
//! of this trait — reach up into `graph`, i.e. an upward `L1 → L3` edge. The face
//! now sits with its backends; the engine reaches *down* to it.
//!
//! # Payload is opaque
//!
//! The payload is a bare [`serde_json::Value`]. The engine's structured
//! `graph::store::GraphState` never crosses this seam: the session/checkpointer
//! layer stores and restores a blob and does not interpret its fields, so the
//! strong typing would only be a name the storage layer has no business knowing.
//! The async engine surface (`graph::store::Store`) keeps `GraphState`; the
//! translation happens in `graph::store::SyncStoreAdapter`, which owns both
//! sides of the seam. See the divergence note there for the serde cost.

use serde_json::Value;

/// Graph-checkpoint store interface: the shape `Checkpointer::graph_store()`
/// hands out as `Option<Arc<dyn GraphStore>>`.
///
/// `delete` with `ns = None` wipes ALL namespaces for the session; `Some(ns)`
/// deletes by prefix match (hierarchical namespaces, Java `InMemoryStore`
/// parity).
pub trait GraphStore: Send + Sync {
    /// The blob saved under `(session_id, ns)`, if any.
    fn get(&self, session_id: &str, ns: &str) -> Option<Value>;
    /// Store `state` under `(session_id, ns)`, replacing any previous blob.
    fn save(&self, session_id: &str, ns: &str, state: Value);
    /// Delete one namespaced blob (`Some(ns)`, prefix match) or the whole
    /// session (`None`).
    fn delete(&self, session_id: &str, ns: Option<&str>);
}
