//! External-dependency surface for the session layer.
//!
//! Minimal Rust realization of the workflow / graph types the session layer
//! references (Java `core.workflow` + `core.graph.pregel` + `core.graph.store`
//! + `core.graph.stream_actor`). The session layer depends only on the
//! *interfaces* of these - the engines that consume them stay Java (core-rust-sink
//! R-2/R-3: workflow/graph engines remain a Java thin-shell). Only the trait /
//! POJO surface the session touches is sunk here.
//!
//! Collapses vs Java:
//! - `Store` (interface) + `GraphStore` (concrete logging decorator) -> one
//!   `GraphStore` trait (the shape session/checkpointer holds as
//!   `Option<&dyn GraphStore>`). `InMemoryStore` is the concrete impl.
//! - `ActorManager` (concrete class) -> `ActorManager` trait (`shutdown` /
//!   `await_completion`); the full stream-actor engine stays Java.
//! - `GraphStoreState` (6-field struct) -> opaque `GraphStoreState(Value)`
//!   newtype; the session/checkpointer stores/restores it opaquely and the
//!   graph engine that interprets the fields stays Java.

use std::collections::HashMap;
use std::fmt;
use std::sync::Mutex;

use serde_json::{Map, Value};

// ---- marker traits ----

/// Marker for any streamable schema (Java `StreamSchema`).
pub trait StreamSchema: Send + Sync {}

/// Marker for the workflow-chunk union (Java `WorkflowChunk extends StreamSchema`).
/// `OutputSchema` / `TraceSchema` / `CustomSchema` (in `session::stream`) impl it;
/// the union is expressed via this shared marker (mirrors the Python
/// `WorkflowChunk = Union[OutputSchema, CustomSchema, TraceSchema]`).
pub trait WorkflowChunk: StreamSchema {}

// ---- WorkflowConfig / WorkflowSpec (opaque) ----

/// Opaque workflow spec (Java `WorkflowSpec`). Carried as `Value` maps since the
/// session layer only reads/passes it - the engine that interprets edges /
/// comp-configs stays Java.
#[derive(Debug, Clone, Default)]
pub struct WorkflowSpec {
    edges: Map<String, Value>,
    stream_edges: Map<String, Value>,
    comp_configs: Map<String, Value>,
    start_nodes: Vec<Value>,
}

impl WorkflowSpec {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn edges(&self) -> &Map<String, Value> {
        &self.edges
    }
    pub fn stream_edges(&self) -> &Map<String, Value> {
        &self.stream_edges
    }
    pub fn comp_configs(&self) -> &Map<String, Value> {
        &self.comp_configs
    }
    pub fn start_nodes(&self) -> &[Value] {
        &self.start_nodes
    }
    pub fn set_edges(&mut self, m: Map<String, Value>) {
        self.edges = m;
    }
    pub fn set_stream_edges(&mut self, m: Map<String, Value>) {
        self.stream_edges = m;
    }
    pub fn set_comp_configs(&mut self, m: Map<String, Value>) {
        self.comp_configs = m;
    }
    pub fn set_start_nodes(&mut self, v: Vec<Value>) {
        self.start_nodes = v;
    }
}

/// Opaque workflow config (Java `WorkflowConfig`). Holds a `WorkflowSpec` and
/// the max sub-workflow nesting depth (clamped to `[0, 10]`, default 5).
#[derive(Debug, Clone)]
pub struct WorkflowConfig {
    card: Option<Value>,
    spec: WorkflowSpec,
    workflow_max_nesting_depth: i32,
}

impl Default for WorkflowConfig {
    fn default() -> Self {
        Self {
            card: None,
            spec: WorkflowSpec::new(),
            workflow_max_nesting_depth: 5,
        }
    }
}

impl WorkflowConfig {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn with_card(card: Value) -> Self {
        Self {
            card: Some(card),
            ..Self::default()
        }
    }
    pub fn card(&self) -> Option<&Value> {
        self.card.as_ref()
    }
    pub fn set_card(&mut self, card: Value) {
        self.card = Some(card);
    }
    pub fn spec(&self) -> &WorkflowSpec {
        &self.spec
    }
    pub fn spec_mut(&mut self) -> &mut WorkflowSpec {
        &mut self.spec
    }
    pub fn set_spec(&mut self, spec: WorkflowSpec) {
        self.spec = spec;
    }
    pub fn workflow_max_nesting_depth(&self) -> i32 {
        self.workflow_max_nesting_depth
    }
    /// Clamp to `[0, 10]` (Java parity).
    pub fn set_workflow_max_nesting_depth(&mut self, depth: i32) {
        self.workflow_max_nesting_depth = depth.clamp(0, 10);
    }
}

// ---- Interrupt / GraphInterrupt ----

/// Thin wrapper around an arbitrary value (Java `Interrupt(Object)`).
#[derive(Debug, Clone)]
pub struct Interrupt(pub Value);

impl Interrupt {
    pub fn new(value: Value) -> Self {
        Self(value)
    }
    pub fn value(&self) -> &Value {
        &self.0
    }
}

impl fmt::Display for Interrupt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Interrupt{{value={}}}", self.0)
    }
}

/// Graph-interrupt error (Java `GraphInterrupt extends Exception`, checked).
/// Wraps an optional `Interrupt` value; raised by the interaction layer to
/// suspend graph execution (see `session::interaction`, Commit 6).
#[derive(Debug, Clone)]
pub struct GraphInterrupt {
    value: Option<Interrupt>,
}

impl GraphInterrupt {
    pub fn new() -> Self {
        Self { value: None }
    }
    pub fn with_value(value: Interrupt) -> Self {
        Self { value: Some(value) }
    }
    pub fn value(&self) -> Option<&Interrupt> {
        self.value.as_ref()
    }
}

impl Default for GraphInterrupt {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Display for GraphInterrupt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.value {
            Some(v) => write!(f, "{v}"),
            None => write!(f, "GraphInterrupt"),
        }
    }
}

impl std::error::Error for GraphInterrupt {}

// ---- PregelConstants (Java `core.graph.pregel.PregelConstants`) ----

pub const START: &str = "__start__";
pub const END: &str = "__end__";
pub const MAX_RECURSIVE_LIMIT: i32 = 10000;
pub const TASK_STATUS_INTERRUPT: &str = "__interrupt__";
pub const TASK_STATUS_ERROR: &str = "__error__";
pub const NS_SEPARATOR: &str = ":";
pub const NS_REPLACE_CHAR: &str = "#";
pub const NS: &str = "ns";
pub const PARENT_NS: &str = "parent_ns";
pub const SESSION_ID: &str = "session_id";
pub const RECURSION_LIMIT: &str = "recursion_limit";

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

// ---- ActorManager trait ----

/// Actor-manager interface (Java `ActorManager`, concrete). The session layer
/// holds `Option<Arc<dyn ActorManager>>` and calls `shutdown()` on teardown.
/// The full concrete stream-actor engine (reverse graph, `StreamActor`s) stays
/// Java; only the lifecycle interface session depends on is sunk.
pub trait ActorManager: Send + Sync {
    /// Signal all stream actors to shut down (release resources).
    fn shutdown(&self);
    /// Block until all in-flight stream actors have completed.
    fn await_completion(&self);
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn workflow_config_clamps_nesting_depth() {
        let mut cfg = WorkflowConfig::new();
        assert_eq!(cfg.workflow_max_nesting_depth(), 5);
        cfg.set_workflow_max_nesting_depth(-1);
        assert_eq!(cfg.workflow_max_nesting_depth(), 0);
        cfg.set_workflow_max_nesting_depth(99);
        assert_eq!(cfg.workflow_max_nesting_depth(), 10);
        cfg.set_workflow_max_nesting_depth(7);
        assert_eq!(cfg.workflow_max_nesting_depth(), 7);
    }

    #[test]
    fn graph_interrupt_display_and_value() {
        let gi = GraphInterrupt::new();
        assert!(gi.value().is_none());
        assert_eq!(format!("{gi}"), "GraphInterrupt");
        let gi2 = GraphInterrupt::with_value(Interrupt::new(json!({"step": 3})));
        let v = gi2.value().expect("value present");
        assert_eq!(v.value()["step"], json!(3));
        assert!(format!("{gi2}").contains("Interrupt"));
    }

    #[test]
    fn in_memory_store_get_save_delete() {
        let store = InMemoryStore::new();
        store.save(
            "s1",
            "ns1",
            GraphStoreState::new(json!({"step": 1})),
        );
        assert_eq!(
            store.get("s1", "ns1").unwrap().value()["step"],
            json!(1)
        );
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
    fn pregel_constants() {
        assert_eq!(TASK_STATUS_INTERRUPT, "__interrupt__");
        assert_eq!(TASK_STATUS_ERROR, "__error__");
        assert_eq!(START, "__start__");
        assert_eq!(END, "__end__");
        assert_eq!(MAX_RECURSIVE_LIMIT, 10000);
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
