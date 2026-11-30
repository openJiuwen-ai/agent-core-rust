//! Engine-facing graph-state persistence (async).
//!
//! Ported from Python `openjiuwen.core.graph.store.base` (v0.1.19):
//! `PendingNode` / `GraphState` / `Store` / `create_state` / `GraphStore`.
//!
//! # Python → Rust mapping
//!
//! | Python | Rust | Note |
//! |---|---|---|
//! | `PendingNode.exception: list[Exception]` | [`PendingError`] (pure data) | Python/Java persist live `Exception` objects; Rust must not — `kind` keeps the StatusCode name, `message` the text |
//! | `GraphState.channel_values: Dict[str, Any]` | `IndexMap<String, Vec<`[`ChannelSnapshot`]`>>` | Python's dict is really channel key → snapshot list (the engine is the only reader). Strongly typed here. `IndexMap` (not `BTreeMap`) because Python dicts preserve insertion order and [`crate::graph::pregel::channels::ChannelManager`] snapshot/restore already speak `IndexMap` |
//! | `Store` ABC (async) | [`Store`] `#[async_trait]` | |
//! | `GraphStore` (logging decorator) | [`GraphStore`] | |
//!
//! # Two `GraphStore`s
//!
//! The crate also has a **sync** `GraphStore` trait — the session/checkpointer
//! seam, since 2026-10-08 at
//! [`crate::store::checkpoint::graph_store::GraphStore`] (it moved down to
//! layer 1 with its backends; `graph` no longer re-exports it). Python's
//! `GraphStore` is the **async logging decorator** over `Store`. Both keep the
//! upstream name: the sync trait lives with its backends in
//! `store::checkpoint`, this decorator stays at `graph::store::base::GraphStore`
//! (deliberately not re-exported at `graph::store` to avoid the ambiguity). The
//! engine and its tests use this one.

use std::sync::Arc;

use async_trait::async_trait;
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};

use crate::common::exception::BaseError;
use crate::graph::pregel::base::ChannelSnapshot;
use crate::graph::pregel::message::Message;

// ---- PendingNode / PendingError ----

/// A node that failed or interrupted in a super-step (Python `PendingNode`).
///
/// Python/Java put live `Exception` objects into the persisted state; Rust
/// persists pure data — see [`PendingError`].
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct PendingNode {
    pub node_name: String,
    /// `TASK_STATUS_INTERRUPT` (`"__interrupt__"`) or `TASK_STATUS_ERROR`
    /// (`"__error__"`) — Python `PendingNode.status`.
    pub status: String,
    pub exception: Vec<PendingError>,
}

/// Serialized failure info (Python carried the exception object itself).
///
/// `kind` is the Python StatusCode name (e.g.
/// `"WORKFLOW_COMPONENT_EXECUTION_ERROR"`); empty for non-`BaseError`
/// failures (raw exceptions, cancellation, panics) — mirroring Python, where a
/// plain `ValueError` has no status code.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct PendingError {
    pub kind: String,
    pub message: String,
}

// ---- GraphState ----

/// Persisted graph state (Python `GraphState`, `store/base.py:31`).
///
/// Six upstream fields plus a `version` tag (crate snapshot convention, cf.
/// `store/checkpoint/mod.rs::SessionSnapshot`); Python has no version field,
/// so it deserializes from old wire data via `#[serde(default)]`.
#[derive(Clone, Debug, Serialize, Deserialize, Default, PartialEq)]
pub struct GraphState {
    pub ns: String,
    pub step: i64,
    /// Channel key (node name or content-addressed barrier key) → snapshots.
    pub channel_values: IndexMap<String, Vec<ChannelSnapshot>>,
    pub pending_buffer: Vec<Message>,
    pub pending_node: IndexMap<String, PendingNode>,
    pub node_version: IndexMap<String, i64>,
    #[serde(default = "default_version")]
    pub version: u32,
}

fn default_version() -> u32 {
    1
}

// ---- Store trait ----

/// Async graph-state store (Python `Store` ABC).
///
/// `delete` with `ns = None` removes every namespace of the session;
/// `Some(prefix)` deletes by **prefix** match (hierarchical namespaces) —
/// same contract as the sync
/// [`GraphStore`](crate::store::checkpoint::graph_store::GraphStore).
#[async_trait]
pub trait Store: Send + Sync {
    async fn get(&self, session_id: &str, ns: &str) -> Result<Option<GraphState>, BaseError>;
    async fn save(&self, session_id: &str, ns: &str, state: &GraphState) -> Result<(), BaseError>;
    async fn delete(&self, session_id: &str, ns: Option<&str>) -> Result<(), BaseError>;
}

// ---- create_state ----

/// Build a [`GraphState`] with Python `create_state`'s defaults
/// (`None` → empty buffer / maps).
pub fn create_state(
    ns: String,
    step: i64,
    channel_snapshot: IndexMap<String, Vec<ChannelSnapshot>>,
    pending_buffer: Option<Vec<Message>>,
    pending_node: Option<IndexMap<String, PendingNode>>,
    node_version: Option<IndexMap<String, i64>>,
) -> GraphState {
    GraphState {
        ns,
        step,
        channel_values: channel_snapshot,
        pending_buffer: pending_buffer.unwrap_or_default(),
        pending_node: pending_node.unwrap_or_default(),
        node_version: node_version.unwrap_or_default(),
        version: default_version(),
    }
}

// ---- GraphStore (logging decorator) ----

/// Logging decorator over a [`Store`] (Python `GraphStore`).
///
/// Logs every delegation (miss / begin / success / failure) and re-raises
/// errors — the decorator never swallows. Failure levels mirror Python: `get`
/// and `save` log errors at ERROR, `delete` at DEBUG (upstream quirk kept).
pub struct GraphStore {
    saver: Arc<dyn Store>,
}

impl GraphStore {
    pub fn new(saver: Arc<dyn Store>) -> Self {
        Self { saver }
    }
}

#[async_trait]
impl Store for GraphStore {
    async fn get(&self, session_id: &str, ns: &str) -> Result<Option<GraphState>, BaseError> {
        match self.saver.get(session_id, ns).await {
            Ok(None) => {
                log::debug!(
                    target: "openjiuwen::graph",
                    "Not found graph state for session, session_id='{session_id}', graph_id='{ns}'"
                );
                Ok(None)
            }
            other => other,
            // Python logs an ERROR and re-raises on failure; the `Err` arm
            // returning the error is the re-raise — the caller logs the
            // failure (see `PregelLoop::save_state_on_error`).
        }
    }

    async fn save(&self, session_id: &str, ns: &str, state: &GraphState) -> Result<(), BaseError> {
        log::debug!(
            target: "openjiuwen::graph",
            "Begin to save graph state of super-step[{}], session_id='{session_id}', graph_id='{ns}'",
            state.step
        );
        let result = self.saver.save(session_id, ns, state).await;
        match &result {
            Ok(()) => log::debug!(
                target: "openjiuwen::graph",
                "Succeed to save graph state of super-step[{}], session_id='{session_id}', graph_id='{ns}'",
                state.step
            ),
            Err(e) => log::error!(
                target: "openjiuwen::graph",
                "Failed to save graph state of super-step[{}], session_id='{session_id}', graph_id='{ns}', error='{e}'",
                state.step
            ),
        }
        result
    }

    async fn delete(&self, session_id: &str, ns: Option<&str>) -> Result<(), BaseError> {
        let what = ns.unwrap_or("all");
        log::debug!(
            target: "openjiuwen::graph",
            "Begin to delete {what} graph states for session, session_id='{session_id}', graph_id='{}'",
            ns.unwrap_or("")
        );
        let result = self.saver.delete(session_id, ns).await;
        match &result {
            Ok(()) => log::debug!(
                target: "openjiuwen::graph",
                "Succeed to delete {what} graph states for session, session_id='{session_id}', graph_id='{}'",
                ns.unwrap_or("")
            ),
            // Python logs the delete failure at DEBUG (upstream quirk).
            Err(e) => log::debug!(
                target: "openjiuwen::graph",
                "Failed to delete {what} graph states for session, session_id='{session_id}', graph_id='{}', error='{e}'",
                ns.unwrap_or("")
            ),
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::pregel::constants::{TASK_STATUS_ERROR, TASK_STATUS_INTERRUPT};
    use serde_json::json;
    use std::sync::Mutex;

    // ---- helpers ----

    fn sample_state() -> GraphState {
        let mut channel_values = IndexMap::new();
        channel_values.insert(
            "a".to_string(),
            vec![ChannelSnapshot::Trigger {
                messages: vec![Message::trigger("__start__", "a")],
            }],
        );
        channel_values.insert(
            "barrier:a&b->c".to_string(),
            vec![ChannelSnapshot::Barrier {
                received: vec!["a".to_string()],
            }],
        );
        let mut pending_node = IndexMap::new();
        pending_node.insert(
            "b".to_string(),
            PendingNode {
                node_name: "b".to_string(),
                status: TASK_STATUS_ERROR.to_string(),
                exception: vec![PendingError {
                    kind: "WORKFLOW_COMPONENT_EXECUTION_ERROR".to_string(),
                    message: "boom".to_string(),
                }],
            },
        );
        let mut node_version = IndexMap::new();
        node_version.insert("a".to_string(), 1);
        GraphState {
            ns: "wf".to_string(),
            step: 3,
            channel_values,
            pending_buffer: vec![Message::barrier("a", "barrier:a&b->c")],
            pending_node,
            node_version,
            version: default_version(),
        }
    }

    // ---- GraphState serde ----

    #[test]
    fn graph_state_serde_roundtrip_and_literal_wire_keys() {
        let state = sample_state();
        let v = serde_json::to_value(&state).expect("serialize");

        // literal wire keys, mirroring Python's dataclass field names
        assert_eq!(v["ns"], json!("wf"));
        assert_eq!(v["step"], json!(3));
        assert!(v.get("channel_values").is_some());
        assert!(v.get("pending_buffer").is_some());
        assert!(v.get("pending_node").is_some());
        assert!(v.get("node_version").is_some());
        assert_eq!(v["version"], json!(1));
        // nested shapes survive
        assert_eq!(v["pending_buffer"][0]["kind"], json!("barrier"));
        assert_eq!(v["pending_node"]["b"]["status"], json!("__error__"));
        assert_eq!(
            v["pending_node"]["b"]["exception"][0]["kind"],
            json!("WORKFLOW_COMPONENT_EXECUTION_ERROR")
        );
        assert_eq!(
            v["channel_values"]["a"][0]["kind"],
            json!("trigger")
        );
        assert_eq!(
            v["channel_values"]["barrier:a&b->c"][0]["kind"],
            json!("barrier")
        );

        let back: GraphState = serde_json::from_value(v).expect("deserialize");
        assert_eq!(back, state);
    }

    #[test]
    fn graph_state_version_defaults_on_old_wire() {
        // a state persisted before the `version` field existed
        let old = json!({
            "ns": "wf", "step": 0,
            "channel_values": {}, "pending_buffer": [],
            "pending_node": {}, "node_version": {}
        });
        let state: GraphState = serde_json::from_value(old).expect("deserialize");
        assert_eq!(state.version, 1);
    }

    #[test]
    fn graph_state_default_is_empty() {
        let state = GraphState::default();
        assert_eq!(state.ns, "");
        assert_eq!(state.step, 0);
        assert!(state.channel_values.is_empty());
        assert!(state.pending_buffer.is_empty());
        assert!(state.pending_node.is_empty());
        assert!(state.node_version.is_empty());
    }

    // ---- create_state ----

    #[test]
    fn create_state_fills_none_with_defaults() {
        let state = create_state("ns".to_string(), 2, IndexMap::new(), None, None, None);
        assert_eq!(state.ns, "ns");
        assert_eq!(state.step, 2);
        assert!(state.pending_buffer.is_empty());
        assert!(state.pending_node.is_empty());
        assert!(state.node_version.is_empty());
        assert_eq!(state.version, 1);
    }

    #[test]
    fn create_state_keeps_given_parts() {
        let state = create_state(
            "ns".to_string(),
            5,
            IndexMap::new(),
            Some(vec![Message::trigger("a", "b")]),
            None,
            Some(IndexMap::from([("a".to_string(), 1)])),
        );
        assert_eq!(state.pending_buffer, vec![Message::trigger("a", "b")]);
        assert_eq!(state.node_version.get("a"), Some(&1));
    }

    // ---- PendingNode / PendingError ----

    #[test]
    fn pending_node_status_uses_task_status_constants() {
        let interrupted = PendingNode {
            node_name: "a".into(),
            status: TASK_STATUS_INTERRUPT.to_string(),
            exception: vec![PendingError {
                kind: String::new(),
                message: "Interrupt{value=null}".into(),
            }],
        };
        assert_eq!(interrupted.status, "__interrupt__");
        let failed = PendingNode {
            node_name: "b".into(),
            status: TASK_STATUS_ERROR.to_string(),
            exception: vec![],
        };
        assert_eq!(failed.status, "__error__");
    }

    #[test]
    fn pending_error_round_trips_empty_kind() {
        // non-BaseError failures carry an empty kind
        let e = PendingError {
            kind: String::new(),
            message: "Simulated Runtime Error in B".into(),
        };
        let v = serde_json::to_value(&e).expect("serialize");
        assert_eq!(v["kind"], json!(""));
        assert_eq!(v["message"], json!("Simulated Runtime Error in B"));
        let back: PendingError = serde_json::from_value(v).expect("deserialize");
        assert_eq!(back, e);
    }

    // ---- GraphStore decorator ----

    /// Records calls and can fail on demand (`BaseError` is not `Clone`, so
    /// failures are described by StatusCode and rebuilt per call).
    struct MockStore {
        calls: Mutex<Vec<String>>,
        fail_with: Option<crate::common::exception::StatusCode>,
        saved: Mutex<Vec<GraphState>>,
    }

    impl MockStore {
        fn new() -> Self {
            Self {
                calls: Mutex::new(Vec::new()),
                fail_with: None,
                saved: Mutex::new(Vec::new()),
            }
        }
        fn failing(status: crate::common::exception::StatusCode) -> Self {
            Self {
                fail_with: Some(status),
                ..Self::new()
            }
        }
        fn error(&self) -> Option<BaseError> {
            self.fail_with
                .map(|s| crate::common::exception::build_error(s, "disk full"))
        }
    }

    #[async_trait]
    impl Store for MockStore {
        async fn get(&self, session_id: &str, ns: &str) -> Result<Option<GraphState>, BaseError> {
            self.calls
                .lock()
                .expect("lock")
                .push(format!("get:{session_id}:{ns}"));
            if let Some(e) = self.error() {
                return Err(e);
            }
            Ok(self.saved.lock().expect("lock").first().cloned())
        }

        async fn save(&self, session_id: &str, ns: &str, state: &GraphState) -> Result<(), BaseError> {
            self.calls
                .lock()
                .expect("lock")
                .push(format!("save:{session_id}:{ns}"));
            if let Some(e) = self.error() {
                return Err(e);
            }
            self.saved.lock().expect("lock").push(state.clone());
            Ok(())
        }

        async fn delete(&self, session_id: &str, ns: Option<&str>) -> Result<(), BaseError> {
            self.calls
                .lock()
                .expect("lock")
                .push(format!("delete:{session_id}:{:?}", ns));
            if let Some(e) = self.error() {
                return Err(e);
            }
            Ok(())
        }
    }

    #[tokio::test]
    async fn graph_store_decorator_delegates_all_three() {
        let mock = Arc::new(MockStore::new());
        let store: Arc<dyn Store> = Arc::new(GraphStore::new(mock.clone()));

        assert!(store.get("s1", "wf").await.expect("get").is_none());
        let state = sample_state();
        store.save("s1", "wf", &state).await.expect("save");
        let got = store.get("s1", "wf").await.expect("get");
        assert_eq!(got.as_ref(), Some(&state));
        store.delete("s1", Some("wf")).await.expect("delete");
        store.delete("s1", None).await.expect("delete all");

        assert_eq!(
            *mock.calls.lock().expect("lock"),
            vec![
                "get:s1:wf".to_string(),
                "save:s1:wf".to_string(),
                "get:s1:wf".to_string(),
                "delete:s1:Some(\"wf\")".to_string(),
                "delete:s1:None".to_string(),
            ]
        );
    }

    #[tokio::test]
    async fn graph_store_decorator_propagates_errors() {
        // the decorator logs but never swallows — every method re-raises
        let store: Arc<dyn Store> = Arc::new(GraphStore::new(Arc::new(MockStore::failing(
            crate::common::exception::StatusCode::GraphStateCommitError,
        ))));
        assert!(store.get("s", "n").await.is_err());
        assert!(store.save("s", "n", &sample_state()).await.is_err());
        assert!(store.delete("s", None).await.is_err());
    }

    #[tokio::test]
    async fn store_trait_object_is_holdable() {
        // contract shape the engine holds: Option<Arc<dyn Store>>
        let store: Option<Arc<dyn Store>> = Some(Arc::new(GraphStore::new(Arc::new(MockStore::new()))));
        assert!(store.is_some());
    }
}
