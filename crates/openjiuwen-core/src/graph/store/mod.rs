//! Graph-store surface: the async engine store + the bridge to the sync seam.
//!
//! Ported from `com.openjiuwen.core.graph.store.{Store, GraphStore,
//! GraphStoreState, InMemoryStore}`. Collapses vs Java:
//! - `Store` (interface) + `GraphStore` (concrete logging decorator) -> one
//!   `Store` trait, the async engine surface in [`base`]; the in-memory engine
//!   backend is [`inmemory`].
//! - `Interrupt` / `GraphInterrupt` value carriers -> `session::interrupt`
//!   (sunk 2026-10-08; see that module).
//!
//! # Two stores, two seams (2026-10-08)
//!
//! | | face | payload | home |
//! |---|---|---|---|
//! | sync **seam** (session/checkpointer) | [`crate::store::checkpoint::graph_store::GraphStore`] | `serde_json::Value` | `store::checkpoint` |
//! | async **engine** surface | [`Store`] ([`base`]) | [`GraphState`] | here |
//!
//! The sync face, its in-memory backend (`store::checkpoint::inmemory::
//! InMemoryStore`) and the `GraphStoreState` newtype **moved out of `graph`**
//! (`L1 → L3` up-edge removal — `structure-rules` §3 注记 retires the old
//! "`store → graph` is legal" carve-out). What remains here is the engine-side
//! surface plus [`SyncStoreAdapter`], which bridges the two.
//!
//! # Sync seam vs async engine surface
//!
//! The sync trait is the **session/checkpointer seam**; [`SyncStoreAdapter`]
//! bridges it to the async [`Store`] the engine holds. The async engine
//! surface — Python's `Store` ABC, `GraphState`, `PendingNode`, `create_state`
//! — lives in [`base`], with the async in-memory engine backend in
//! [`inmemory`]; see those modules' docs for the two-`InMemoryStore` note.

pub mod base;
pub mod inmemory;

use std::sync::Arc;

use async_trait::async_trait;

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::store::checkpoint::graph_store::GraphStore;

// Engine-facing async surface (Python `graph.store.base`).
pub use base::{create_state, GraphState, PendingError, PendingNode, Store};

// ---- SyncStoreAdapter (sync seam -> async engine surface) ----

/// Bridge from the sync [`GraphStore`] seam to the async [`Store`] the engine
/// holds (design doc §4.3, minimal-churn decision 2026-10-01: keep the sync
/// seam for its 9 session/checkpointer consumers, adapt rather than rewrite).
///
/// ⚠️ Existing sync impls are in-memory or local KV (HashMap / rusqlite) —
/// short, non-blocking calls, so plain delegation is fine. A future remote KV
/// (Redis etc.) needs `spawn_blocking` or a direct async `Store` impl instead.
///
/// # Divergence: the seam payload is value-ified
///
/// `save` / `get` cross the seam as `serde_json::Value`, so the in-memory
/// backend pays **one serde pass per super-step** instead of storing a
/// `GraphState` object directly (the persistence backend already paid this —
/// it writes JSON to a KV). This is the price of keeping the sync seam free of
/// the engine's `GraphState`; the wire bytes are unchanged, because the retired
/// `GraphStoreState` newtype was serde-transparent and `serde_json` runs with
/// `preserve_order` (workspace `Cargo.toml`), so key order round-trips.
pub struct SyncStoreAdapter(pub Arc<dyn GraphStore>);

#[async_trait]
impl Store for SyncStoreAdapter {
    async fn get(&self, session_id: &str, ns: &str) -> Result<Option<GraphState>, BaseError> {
        match self.0.get(session_id, ns) {
            Some(value) => match serde_json::from_value(value) {
                Ok(state) => Ok(Some(state)),
                // A blob that no longer parses as a `GraphState` is a miss, not
                // a hard error — same shape as the persistence backend's
                // `from_str(..).ok()?` (it never gated on the dump-type marker).
                Err(_) => Ok(None),
            },
            None => Ok(None),
        }
    }

    async fn save(&self, session_id: &str, ns: &str, state: &GraphState) -> Result<(), BaseError> {
        let value = serde_json::to_value(state).map_err(|e| {
            build_error(
                StatusCode::GraphStateCommitError,
                format!("serialize graph state: {e}"),
            )
        })?;
        self.0.save(session_id, ns, value);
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
    use crate::store::checkpoint::inmemory::InMemoryStore;
    use crate::store::checkpoint::graph_store::GraphStore as _;
    use serde_json::json;

    fn state(ns: &str, step: i64) -> GraphState {
        GraphState {
            ns: ns.to_string(),
            step,
            ..GraphState::default()
        }
    }

    // ---- SyncStoreAdapter ----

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
        assert_eq!(seam_state["step"], json!(5));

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
        sync_store.save("s", "ns", serde_json::to_value(state("ns", 9)).unwrap());
        let got = adapter.get("s", "ns").await.expect("get").expect("present");
        assert_eq!(got.step, 9);

        // delete-all through the adapter also reaches the seam
        adapter.delete("s", None).await.expect("delete");
        assert!(sync_store.get("s", "ns").is_none());
    }

    #[tokio::test]
    async fn sync_store_adapter_treats_unparsable_blob_as_a_miss() {
        let sync_store: Arc<dyn GraphStore> = Arc::new(InMemoryStore::new());
        let adapter = SyncStoreAdapter(sync_store.clone());
        sync_store.save("s", "ns", json!({ "not_a_state": true }));
        assert!(adapter.get("s", "ns").await.expect("get").is_none());
    }
}
