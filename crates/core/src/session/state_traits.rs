//! Session state trait hierarchy + concrete impls, ported from
//! `com.openjiuwen.core.session.state.*` (11 Java files).
//!
//! Y-shape (no diamond): `ReadableState` + `RecoverableState` are roots;
//! `StateLike` joins both; `CommitStateLike` extends `StateLike`; `State`
//! extends `RecoverableState` ONLY and defines its own `get` (separate from
//! `ReadableState::get`). No type implements both `State` and `StateLike`, so
//! the two `get` methods never collide on a single type.
//!
//! Rust note: a subtrait impl does NOT auto-implement its supertraits, so each
//! concrete type has a separate `impl` block per trait in the hierarchy, with
//! each method placed in the trait that *declares* it (inherited methods are
//! not repeated in subtrait impls).
//!
//! Map type: `serde_json::Map` (`IndexMap`-backed — the workspace enables
//! `serde_json`'s `preserve_order`, so key order is insertion order, as Java's
//! `LinkedHashMap` and Python's `dict` are; see `utils.rs`). `synchronized`
//! -> `Mutex` interior mutability; all trait methods take `&self`. Java's
//! `deepCopy`/`deepCopyMap` collapse to `Value`/`Map::clone` (serde Clone is
//! recursive deep copy).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use serde_json::{Map, Value};

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::session::utils::{get_by_schema, get_by_schema_full, update_dict};

// ================================ Traits ====================================

/// Root: read-side projection of state by schema/prefix.
pub trait ReadableState: Send + Sync {
    /// Get by key (str / list / dict schema). Delegates to `SessionUtils::get_by_schema`.
    /// `Value::Null` key is the "no key" sentinel (callers pass it for the
    /// null-key special cases documented on concrete impls).
    fn get(&self, key: &Value) -> Option<Value>;
    /// Get by key with a nested-path prefix (hardcoded `is_root=true` in Java).
    fn get_by_prefix(&self, key: &Value, nested_prefix: &str) -> Option<Value>;
}

/// Root: full-state get/set (snapshot/restore).
pub trait RecoverableState: Send + Sync {
    fn get_state(&self) -> Map<String, Value>;
    fn set_state(&self, state: Map<String, Value>);
}

/// Joins both roots; adds merge-update + live-state transformer access.
pub trait StateLike: ReadableState + RecoverableState {
    /// Merge `data` into state. `InMemoryCommitState` overrides this to throw
    /// (callers must use `update_by_id`), hence the `Result`.
    fn update(&self, data: Map<String, Value>) -> Result<(), BaseError>;
    /// Pass the **live** internal state map to `transformer` and return its
    /// result. The lock is held for the duration of the call (mirrors Java's
    /// `synchronized`). The map is read-only (Java's `Function` could mutate;
    /// see port decision: default read-only).
    fn get_by_transformer(&self, transformer: &dyn Fn(&Map<String, Value>) -> Value) -> Value;
}

/// Extends `StateLike` with per-node pending-update buffering + commit/rollback.
pub trait CommitStateLike: StateLike {
    /// Buffer a pending update keyed by node id (appended to a per-node list).
    fn update_by_id(&self, node_id: &str, data: Map<String, Value>) -> Result<(), BaseError>;
    /// Flush pending updates. `None` = commit ALL nodes (Java `commit(null)`);
    /// `Some(id)` = commit only that node (replacing its buffer with an empty
    /// list, key retained).
    fn commit(&self, node_id: Option<&str>);
    /// Discard pending updates for `node_id` (replaces buffer with empty list;
    /// creates the entry if absent - matches Java).
    fn rollback(&self, node_id: &str);
    /// Pending updates as `{node_id: [update_map, ...]}`. Deep-copied (Java
    /// shallow-copies the outer map with shared inner lists - safer divergence).
    fn get_updates(&self) -> Map<String, Value>;
    /// Replace pending updates (values must be arrays of objects).
    fn set_updates(&self, updates: Map<String, Value>);
}

/// Extends `RecoverableState` ONLY (not `ReadableState`); defines its own `get`.
///
/// The 12 state-key constants (Java: on the `State` interface) live at module
/// level below - Rust disallows referencing a trait's associated consts via the
/// bare `State::CONST` path (E0790), and module-level `pub const`s are the
/// idiomatic equivalent of a Java interface's static constants.
pub trait State: RecoverableState {
    fn get_global(&self, key: &Value) -> Option<Value>;
    fn update_global(&self, data: Map<String, Value>);
    fn update_trace(&self, span: Value);
    fn update(&self, data: Map<String, Value>) -> Result<(), BaseError>;
    fn get(&self, key: &Value) -> Option<Value>;
    fn dump(&self) -> Map<String, Value>;

    // ---- workflow partition surface (Java: `instanceof WorkflowStateCollection`
    // gates these; non-workflow states skip them). Mirrors Java's
    // `WorkflowStateCollection#getWorkflow` / `updateWorkflow` / `commitCmp` /
    // `commitWorkflow`. Default no-ops so non-workflow `State` impls (e.g.
    // `SessionState`) behave like the Java "not an instance -> skip" branch.
    fn get_workflow(&self, _key: &Value) -> Option<Value> {
        None
    }
    fn update_workflow(&self, _data: Map<String, Value>) {}
    fn commit_cmp(&self) {}
    fn commit_workflow(&self) {}

    // ---- component IO surface (Python `WorkflowStateCollection`: the vertex
    // layer calls these unconditionally on `session.state()`; Python has no
    // trait boundary so non-workflow states would AttributeError — Rust makes
    // the same "not a workflow state -> skip" choice as the partition section
    // above. `update_and_commit_workflow_state` mirrors the Python method of
    // the same name; reads go through `get_workflow` with a string key
    // (Python `get_workflow_state(key)`).
    fn get_inputs(&self, _schema: &Value) -> Option<Value> {
        None
    }
    fn get_inputs_by_transformer(
        &self,
        _transformer: &dyn Fn(&Map<String, Value>) -> Value,
    ) -> Value {
        Value::Null
    }
    fn set_outputs(&self, _results: Value) {}
    fn get_outputs(&self, _output_node_id: Option<&str>) -> Option<Value> {
        None
    }
    fn update_and_commit_workflow_state(&self, _data: Map<String, Value>) {}

    /// The io partition itself (Python `WorkflowStateCollection._io_state`
    /// read directly by the loop machinery, `loop_comp.py:457`). `None` for
    /// every state that is not a workflow state — Python would
    /// `AttributeError` on the attribute access; the promoted-probe
    /// convention keeps the same "not a workflow state -> absent" shape the
    /// section above uses. C32.2.
    fn io_state(&self) -> Option<&Arc<dyn CommitStateLike>> {
        None
    }

    // ---- full-commit surface (Python `WorkflowState.commit`/
    // `commit_user_inputs`, workflow_state.py:132/139; added for C22's graph
    // compile path — after_step commits all four partitions each super-step
    // and `CompiledGraph` seeds user inputs. Same "not a workflow state ->
    // skip" choice as the two sections above.) ----

    /// Flush ALL four partitions (io / comp / global / workflow).
    fn commit(&self) {}

    /// Seed user inputs into the io + global partitions and commit.
    fn commit_user_inputs(&self, _inputs: Map<String, Value>) {}

    // ---- pending-commit surface (C42; Python `WorkflowCommitState.get_updates`
    // / `set_updates`, `workflow_state.py:170-185`). The checkpointer's
    // interactive-resume path only ever holds a `&dyn State` (a sub-workflow
    // session's `state()`), so the two `CommitStateLike` primitives of the same
    // name are promoted here. Same "not a workflow state -> absent" convention
    // as the sections above: `None` / no-op for every other state.
    //
    // A `None` return means "this state keeps no pending-commit buffers".
    // Python's `save` stores the serialized updates only when the blob is
    // truthy, so a state without the attribute (agent) and one with empty
    // buffers agree on the persisted shape.

    /// Pending commit updates across the four partitions, keyed by the four
    /// `*_STATE_UPDATES_KEY`s (Python `WorkflowCommitState.get_updates()`,
    /// `workflow_state.py:170-176`). `None` when the state has no commit
    /// buffers.
    fn get_updates(&self) -> Option<Map<String, Value>> {
        None
    }

    /// Replace the pending commit updates (Python
    /// `WorkflowCommitState.set_updates`, `workflow_state.py:178-185`).
    fn set_updates(&self, _updates: Map<String, Value>) {}
}

// ---- State key constants (Java: `State` interface constants) ----
// Module-level so they can be referenced by bare name (Rust E0790 disallows
// `State::CONST` even with a default value).
pub const GLOBAL_STATE_KEY: &str = "global_state";
pub const IO_STATE_KEY: &str = "io_state";
pub const IO_STATE_UPDATES_KEY: &str = "io_state_updates";
pub const GLOBAL_STATE_UPDATES_KEY: &str = "global_state_updates";
pub const COMP_STATE_KEY: &str = "comp_state";
pub const COMP_STATE_UPDATES_KEY: &str = "comp_state_updates";
pub const WORKFLOW_STATE_KEY: &str = "workflow_state";
pub const WORKFLOW_STATE_UPDATES_KEY: &str = "workflow_state_updates";
pub const AGENT_STATE_KEY: &str = "agent_state";
pub const TRACE_STATE_KEY: &str = "trace_state";
pub const DEFAULT_NODE_ID: &str = "default";
pub const DEFAULT_WORKFLOW_ID: &str = "workflow";

// ============================ InMemoryStateLike =============================

/// `InMemoryStateLike` (Java: `implements StateLike`). Backed by a single
/// insertion-ordered map (here `serde_json::Map`). Stored as `Value::Object`
/// so `SessionUtils::get_by_schema` / `update_dict` can operate on a `&Value`
/// without cloning the whole map on every read.
pub struct InMemoryStateLike {
    state: Mutex<Value>,
}

impl Default for InMemoryStateLike {
    fn default() -> Self {
        Self::new()
    }
}

impl InMemoryStateLike {
    pub fn new() -> Self {
        Self {
            state: Mutex::new(Value::Object(Map::new())),
        }
    }

    /// Defensive copy of `initial` (Java: `new LinkedHashMap<>(initialState)`).
    pub fn with_initial(initial: Option<Map<String, Value>>) -> Self {
        Self {
            state: Mutex::new(Value::Object(initial.unwrap_or_default())),
        }
    }
}

impl ReadableState for InMemoryStateLike {
    fn get(&self, key: &Value) -> Option<Value> {
        let state = self.state.lock().unwrap();
        // `get_by_schema` returns an owned `Value` (already a deep copy of the
        // projected subset) - matches Java's `deepCopy(getBySchema(...))`.
        get_by_schema(key, &state)
    }

    fn get_by_prefix(&self, key: &Value, nested_prefix: &str) -> Option<Value> {
        let state = self.state.lock().unwrap();
        get_by_schema_full(key, &state, Some(nested_prefix), true)
    }
}

impl RecoverableState for InMemoryStateLike {
    fn get_state(&self) -> Map<String, Value> {
        self.state
            .lock()
            .unwrap()
            .as_object()
            .cloned()
            .unwrap_or_default()
    }

    fn set_state(&self, state: Map<String, Value>) {
        // Takes the map as-is (no copy) - Java: `this.state = newState`.
        *self.state.lock().unwrap() = Value::Object(state);
    }
}

impl StateLike for InMemoryStateLike {
    fn update(&self, data: Map<String, Value>) -> Result<(), BaseError> {
        let mut state = self.state.lock().unwrap();
        // `update_dict` reads `data` by shared ref and deep-copies values into
        // `source`, so the caller's map is not aliased - no defensive clone
        // needed (Java's `deepCopyMap(data)` is covered by ownership/borrows).
        update_dict(&data, &mut state, false);
        Ok(())
    }

    fn get_by_transformer(&self, transformer: &dyn Fn(&Map<String, Value>) -> Value) -> Value {
        let state = self.state.lock().unwrap();
        // Live `&Map` reference; lock held during the call (mirrors synchronized).
        match state.as_object() {
            Some(m) => transformer(m),
            None => transformer(&Map::new()),
        }
    }
}

// ============================ InMemoryCommitState ===========================

/// `InMemoryCommitState` (Java: `implements CommitStateLike`). Wraps an
/// underlying committed `StateLike` plus a per-node pending-update buffer.
pub struct InMemoryCommitState {
    state: InMemoryStateLike,
    updates: Mutex<HashMap<String, Vec<Map<String, Value>>>>,
}

impl Default for InMemoryCommitState {
    fn default() -> Self {
        Self::new()
    }
}

impl InMemoryCommitState {
    pub fn new() -> Self {
        Self {
            state: InMemoryStateLike::new(),
            updates: Mutex::new(HashMap::new()),
        }
    }

    pub fn with_state(state: InMemoryStateLike) -> Self {
        Self {
            state,
            updates: Mutex::new(HashMap::new()),
        }
    }
}

impl ReadableState for InMemoryCommitState {
    fn get(&self, key: &Value) -> Option<Value> {
        self.state.get(key)
    }
    fn get_by_prefix(&self, key: &Value, nested_prefix: &str) -> Option<Value> {
        self.state.get_by_prefix(key, nested_prefix)
    }
}

impl RecoverableState for InMemoryCommitState {
    fn get_state(&self) -> Map<String, Value> {
        self.state.get_state()
    }
    fn set_state(&self, state: Map<String, Value>) {
        self.state.set_state(state);
    }
}

impl StateLike for InMemoryCommitState {
    fn update(&self, _data: Map<String, Value>) -> Result<(), BaseError> {
        // Faithful parity: Java throws StatusCode.ERROR here to force update_by_id.
        Err(build_error(
            StatusCode::Error,
            "commit state update must support node_id",
        ))
    }

    fn get_by_transformer(&self, transformer: &dyn Fn(&Map<String, Value>) -> Value) -> Value {
        self.state.get_by_transformer(transformer)
    }
}

impl CommitStateLike for InMemoryCommitState {
    fn update_by_id(&self, node_id: &str, data: Map<String, Value>) -> Result<(), BaseError> {
        // Java: `nodeId == null` throws; Rust `&str` cannot be null, so that
        // defensive branch is unreachable here. Appends `data` (moved).
        let mut updates = self.updates.lock().unwrap();
        updates.entry(node_id.to_string()).or_default().push(data);
        Ok(())
    }

    fn commit(&self, node_id: Option<&str>) {
        let mut updates = self.updates.lock().unwrap();
        match node_id {
            None => {
                // Snapshot all buffered updates, clear, then apply while still
                // holding the `updates` lock (lock order: updates -> state).
                let mut all: Vec<Map<String, Value>> = Vec::new();
                for node_updates in updates.values() {
                    for u in node_updates {
                        all.push(u.clone());
                    }
                }
                updates.clear();
                for u in &all {
                    let _ = self.state.update(u.clone());
                }
            }
            Some(nid) => {
                let empty = updates.get(nid).map_or(true, |v| v.is_empty());
                if empty {
                    return;
                }
                let node_updates = updates.get(nid).cloned().unwrap_or_default();
                // Replace with EMPTY list (key retained, not removed).
                updates.insert(nid.to_string(), Vec::new());
                for u in &node_updates {
                    let _ = self.state.update(u.clone());
                }
            }
        }
    }

    fn rollback(&self, node_id: &str) {
        let mut updates = self.updates.lock().unwrap();
        // Always replaces with empty; creates the entry if absent (Java parity).
        updates.insert(node_id.to_string(), Vec::new());
    }

    fn get_updates(&self) -> Map<String, Value> {
        let updates = self.updates.lock().unwrap();
        let mut result = Map::new();
        for (k, v) in updates.iter() {
            let arr: Vec<Value> = v.iter().map(|m| Value::Object(m.clone())).collect();
            result.insert(k.clone(), Value::Array(arr));
        }
        result
    }

    fn set_updates(&self, new_updates: Map<String, Value>) {
        let mut updates = self.updates.lock().unwrap();
        updates.clear();
        for (k, v) in new_updates {
            if let Value::Array(arr) = v {
                let maps: Vec<Map<String, Value>> = arr
                    .into_iter()
                    .filter_map(|item| match item {
                        Value::Object(m) => Some(m),
                        _ => None, // skip non-objects (Java would ClassCastException)
                    })
                    .collect();
                updates.insert(k, maps);
            }
        }
    }
}

// ============================ AgentStateCollection ==========================

/// `AgentStateCollection` (Java: `implements State`). Two partitions
/// (global + agent) each backed by an `InMemoryStateLike`, plus a trace map.
pub struct AgentStateCollection {
    global_state: InMemoryStateLike,
    agent_state: InMemoryStateLike,
    trace_state: Mutex<Map<String, Value>>,
}

impl Default for AgentStateCollection {
    fn default() -> Self {
        Self::new()
    }
}

impl AgentStateCollection {
    pub fn new() -> Self {
        Self {
            global_state: InMemoryStateLike::new(),
            agent_state: InMemoryStateLike::new(),
            trace_state: Mutex::new(Map::new()),
        }
    }

    pub fn get_global_state_like(&self) -> &InMemoryStateLike {
        &self.global_state
    }
}

impl RecoverableState for AgentStateCollection {
    fn get_state(&self) -> Map<String, Value> {
        let mut result = Map::new();
        result.insert(
            GLOBAL_STATE_KEY.to_string(),
            Value::Object(self.global_state.get_state()),
        );
        result.insert(
            AGENT_STATE_KEY.to_string(),
            Value::Object(self.agent_state.get_state()),
        );
        result
    }

    fn set_state(&self, state: Map<String, Value>) {
        if let Some(Value::Object(g)) = state.get(GLOBAL_STATE_KEY).cloned() {
            self.global_state.set_state(g);
        }
        if let Some(Value::Object(a)) = state.get(AGENT_STATE_KEY).cloned() {
            self.agent_state.set_state(a);
        }
    }
}

impl State for AgentStateCollection {
    fn get(&self, key: &Value) -> Option<Value> {
        if key.is_null() {
            Some(Value::Object(self.agent_state.get_state()))
        } else {
            self.agent_state.get(key)
        }
    }

    fn update(&self, data: Map<String, Value>) -> Result<(), BaseError> {
        self.agent_state.update(data)
    }

    fn update_trace(&self, _span: Value) {
        // No-op placeholder (Java parity).
    }

    fn update_global(&self, data: Map<String, Value>) {
        let _ = self.global_state.update(data);
    }

    fn get_global(&self, key: &Value) -> Option<Value> {
        if key.is_null() {
            Some(Value::Object(self.global_state.get_state()))
        } else {
            self.global_state.get(key)
        }
    }

    fn dump(&self) -> Map<String, Value> {
        let mut result = Map::new();
        result.insert(
            "global_state".into(),
            Value::Object(self.global_state.get_state()),
        );
        result.insert(
            "agent_state".into(),
            Value::Object(self.agent_state.get_state()),
        );
        result.insert(
            "trace_state".into(),
            Value::Object(self.trace_state.lock().unwrap().clone()),
        );
        result
    }
}

// ========================== WorkflowStateCollection =========================

/// `WorkflowStateCollection` (Java: `implements State`, abstract base). Four
/// commit-state partitions (io / global / comp / workflow) shared by reference
/// across node states, plus a shared trace map, `parent_id`, `node_id`.
///
/// In Java this is only ever instantiated as its subclass `WorkflowCommitState`;
/// here it is a concrete struct that `WorkflowCommitState` composes and
/// delegates to (Rust has no inheritance).
pub struct WorkflowStateCollection {
    pub io_state: Arc<dyn CommitStateLike>,
    pub global_state: Arc<dyn CommitStateLike>,
    pub comp_state: Arc<dyn CommitStateLike>,
    pub workflow_state: Arc<dyn CommitStateLike>,
    pub trace_state: Arc<Mutex<Map<String, Value>>>,
    pub parent_id: String,
    pub node_id: String,
}

impl WorkflowStateCollection {
    pub fn new(
        io_state: Arc<dyn CommitStateLike>,
        global_state: Arc<dyn CommitStateLike>,
        comp_state: Arc<dyn CommitStateLike>,
        workflow_state: Arc<dyn CommitStateLike>,
        trace_state: Option<Arc<Mutex<Map<String, Value>>>>,
        parent_id: Option<&str>,
        node_id: Option<&str>,
    ) -> Self {
        Self {
            io_state,
            global_state,
            comp_state,
            workflow_state,
            trace_state: trace_state.unwrap_or_else(|| Arc::new(Mutex::new(Map::new()))),
            parent_id: parent_id.unwrap_or("").to_string(),
            node_id: node_id.unwrap_or(DEFAULT_NODE_ID).to_string(),
        }
    }

    // ---- inherent workflow methods (NOT on the State trait) ----

    pub fn get_workflow(&self, key: &Value) -> Option<Value> {
        if key.is_null() {
            Some(Value::Object(self.workflow_state.get_state()))
        } else {
            self.workflow_state.get(key)
        }
    }

    pub fn update_workflow(&self, data: Map<String, Value>) {
        let _ = self.workflow_state.update_by_id(&self.node_id, data);
    }

    pub fn commit_cmp(&self) {
        self.comp_state.commit(Some(&self.node_id));
        self.io_state.commit(Some(&self.node_id));
    }

    pub fn get_inputs(&self, schema: &Value) -> Option<Value> {
        if schema.is_null() {
            self.io_state.get(&Value::String(self.node_id.clone()))
        } else {
            self.io_state.get_by_prefix(schema, &self.parent_id)
        }
    }

    pub fn get_inputs_by_transformer(
        &self,
        transformer: &dyn Fn(&Map<String, Value>) -> Value,
    ) -> Value {
        // Passes `dump()` (a fresh map) to the transformer, NOT live state.
        transformer(&self.dump())
    }

    pub fn set_outputs(&self, results: Value) {
        let mut wrapped = Map::new();
        wrapped.insert(self.node_id.clone(), results);
        let _ = self.io_state.update_by_id(&self.node_id, wrapped);
    }

    pub fn get_outputs(&self, output_node_id: Option<&str>) -> Option<Value> {
        let target = output_node_id.unwrap_or(&self.node_id);
        self.io_state
            .get_by_prefix(&Value::String(target.to_string()), &self.parent_id)
    }

    pub fn commit_user_inputs(&self, inputs: Map<String, Value>) {
        let io_data = if self.node_id == DEFAULT_NODE_ID {
            inputs.clone()
        } else {
            let mut m = Map::new();
            m.insert(self.node_id.clone(), Value::Object(inputs.clone()));
            m
        };
        let _ = self.io_state.update_by_id(&self.node_id, io_data);
        let _ = self.global_state.update_by_id(&self.node_id, inputs);
        self.commit();
    }

    /// Commit ALL four partitions (Java's default no-arg `commit()` -> `commit(null)`).
    pub fn commit(&self) {
        self.io_state.commit(None);
        self.comp_state.commit(None);
        self.global_state.commit(None);
        self.workflow_state.commit(None);
    }

    pub fn create_node_state(&self, new_node_id: &str, new_parent_id: &str) -> WorkflowCommitState {
        WorkflowCommitState::new(
            self.io_state.clone(),
            self.global_state.clone(),
            self.comp_state.clone(),
            self.workflow_state.clone(),
            Some(self.trace_state.clone()),
            Some(new_parent_id),
            Some(new_node_id),
        )
    }
}

impl RecoverableState for WorkflowStateCollection {
    fn get_state(&self) -> Map<String, Value> {
        Map::new() // empty - real impl in WorkflowCommitState
    }

    fn set_state(&self, _state: Map<String, Value>) {
        // no-op - real impl in WorkflowCommitState
    }
}

impl State for WorkflowStateCollection {
    fn get_global(&self, key: &Value) -> Option<Value> {
        if key.is_null() {
            return None;
        }
        // Fallback chain: global -> io(parentId) -> io(nodeId).
        self.global_state
            .get(key)
            .or_else(|| self.io_state.get_by_prefix(key, &self.parent_id))
            .or_else(|| self.io_state.get_by_prefix(key, &self.node_id))
    }

    fn update_global(&self, data: Map<String, Value>) {
        let _ = self.global_state.update_by_id(&self.node_id, data);
    }

    fn update_trace(&self, span: Value) {
        let mut trace = self.trace_state.lock().unwrap();
        // `putAll({nodeId: span})` -> insert/overwrite this node's entry.
        trace.insert(self.node_id.clone(), span);
    }

    fn update(&self, data: Map<String, Value>) -> Result<(), BaseError> {
        // Wrap as `{nodeId: data}` then buffer under `nodeId` in comp_state.
        let mut wrapped = Map::new();
        wrapped.insert(self.node_id.clone(), Value::Object(data));
        let _ = self.comp_state.update_by_id(&self.node_id, wrapped);
        Ok(())
    }

    fn get(&self, key: &Value) -> Option<Value> {
        if key.is_null() {
            self.comp_state.get(&Value::String(self.node_id.clone()))
        } else {
            self.comp_state.get_by_prefix(key, &self.node_id)
        }
    }

    fn dump(&self) -> Map<String, Value> {
        let mut r = Map::new();
        r.insert("io_state".into(), Value::Object(self.io_state.get_state()));
        r.insert(
            "io_state_updates".into(),
            Value::Object(self.io_state.get_updates()),
        );
        r.insert(
            "global_state".into(),
            Value::Object(self.global_state.get_state()),
        );
        r.insert(
            "global_state_updates".into(),
            Value::Object(self.global_state.get_updates()),
        );
        r.insert(
            "comp_state".into(),
            Value::Object(self.comp_state.get_state()),
        );
        r.insert(
            "comp_state_updates".into(),
            Value::Object(self.comp_state.get_updates()),
        );
        r.insert(
            "workflow_state".into(),
            Value::Object(self.workflow_state.get_state()),
        );
        r.insert(
            "workflow_state_updates".into(),
            Value::Object(self.workflow_state.get_updates()),
        );
        r.insert(
            "trace_state".into(),
            Value::Object(self.trace_state.lock().unwrap().clone()),
        );
        r
    }

    // ---- workflow partition overrides (delegate to the inherent methods;
    // `&self` here is `WorkflowStateCollection` so the inherent bodies resolve
    // to the same `*self.workflow_state` / `*self.comp_state` partitions). ----

    fn get_workflow(&self, key: &Value) -> Option<Value> {
        WorkflowStateCollection::get_workflow(self, key)
    }
    fn update_workflow(&self, data: Map<String, Value>) {
        WorkflowStateCollection::update_workflow(self, data);
    }
    fn commit_cmp(&self) {
        WorkflowStateCollection::commit_cmp(self);
    }

    // ---- component IO overrides (same delegation pattern; the inherent
    // bodies live just above). ----

    fn get_inputs(&self, schema: &Value) -> Option<Value> {
        WorkflowStateCollection::get_inputs(self, schema)
    }
    fn get_inputs_by_transformer(
        &self,
        transformer: &dyn Fn(&Map<String, Value>) -> Value,
    ) -> Value {
        WorkflowStateCollection::get_inputs_by_transformer(self, transformer)
    }
    fn set_outputs(&self, results: Value) {
        WorkflowStateCollection::set_outputs(self, results)
    }
    fn get_outputs(&self, output_node_id: Option<&str>) -> Option<Value> {
        WorkflowStateCollection::get_outputs(self, output_node_id)
    }
    fn update_and_commit_workflow_state(&self, data: Map<String, Value>) {
        // WorkflowCommitState owns the inherent form; the collection does the
        // same two steps on its own workflow partition.
        let _ = self.workflow_state.update_by_id(&self.node_id, data);
        self.workflow_state.commit(Some(&self.node_id));
    }

    /// Python `self._io_state` (`loop_comp.py:457`) — the field is public on
    /// this struct, so the accessor is a plain borrow. C32.2.
    fn io_state(&self) -> Option<&Arc<dyn CommitStateLike>> {
        Some(&self.io_state)
    }

    // ---- full-commit overrides (C22; delegate to the inherent methods). ----

    fn commit(&self) {
        WorkflowStateCollection::commit(self)
    }
    fn commit_user_inputs(&self, inputs: Map<String, Value>) {
        WorkflowStateCollection::commit_user_inputs(self, inputs)
    }
}

// ============================= WorkflowCommitState ==========================

/// `WorkflowCommitState` (Java: `extends WorkflowStateCollection`). Composes a
/// `WorkflowStateCollection` (delegates base State methods + inherent workflow
/// methods) and overrides `get_state`/`set_state` with the real 5-partition
/// snapshot/restore, plus commit/rollback/getUpdates/setUpdates.
pub struct WorkflowCommitState {
    base: WorkflowStateCollection,
}

impl WorkflowCommitState {
    pub fn new(
        io_state: Arc<dyn CommitStateLike>,
        global_state: Arc<dyn CommitStateLike>,
        comp_state: Arc<dyn CommitStateLike>,
        workflow_state: Arc<dyn CommitStateLike>,
        trace_state: Option<Arc<Mutex<Map<String, Value>>>>,
        parent_id: Option<&str>,
        node_id: Option<&str>,
    ) -> Self {
        Self {
            base: WorkflowStateCollection::new(
                io_state,
                global_state,
                comp_state,
                workflow_state,
                trace_state,
                parent_id,
                node_id,
            ),
        }
    }

    // ---- delegated base workflow methods (Java inheritance) ----

    pub fn get_workflow(&self, key: &Value) -> Option<Value> {
        self.base.get_workflow(key)
    }
    pub fn update_workflow(&self, data: Map<String, Value>) {
        self.base.update_workflow(data);
    }
    pub fn get_inputs(&self, schema: &Value) -> Option<Value> {
        self.base.get_inputs(schema)
    }
    pub fn get_inputs_by_transformer(
        &self,
        transformer: &dyn Fn(&Map<String, Value>) -> Value,
    ) -> Value {
        self.base.get_inputs_by_transformer(transformer)
    }
    pub fn set_outputs(&self, results: Value) {
        self.base.set_outputs(results);
    }
    pub fn get_outputs(&self, output_node_id: Option<&str>) -> Option<Value> {
        self.base.get_outputs(output_node_id)
    }
    pub fn commit_user_inputs(&self, inputs: Map<String, Value>) {
        self.base.commit_user_inputs(inputs);
    }

    // ---- overrides / new methods ----

    /// Commit ALL four partitions (explicit `null` = all nodes). Functionally
    /// identical to the base `commit()` (independent partitions) - override
    /// exists for explicitness (Java parity).
    pub fn commit(&self) {
        self.base.io_state.commit(None);
        self.base.global_state.commit(None);
        self.base.comp_state.commit(None);
        self.base.workflow_state.commit(None);
    }

    pub fn commit_cmp(&self) {
        self.base.comp_state.commit(Some(&self.base.node_id));
        self.base.io_state.commit(Some(&self.base.node_id));
    }

    pub fn commit_workflow(&self) {
        self.base.workflow_state.commit(Some(&self.base.node_id));
    }

    pub fn update_and_commit_workflow_state(&self, data: Map<String, Value>) {
        let _ = self
            .base
            .workflow_state
            .update_by_id(&self.base.node_id, data);
        self.base.workflow_state.commit(Some(&self.base.node_id));
    }

    /// Roll back pending updates for the current node across all four partitions.
    pub fn rollback(&self) {
        self.base.io_state.rollback(&self.base.node_id);
        self.base.global_state.rollback(&self.base.node_id);
        self.base.comp_state.rollback(&self.base.node_id);
        self.base.workflow_state.rollback(&self.base.node_id);
    }

    pub fn create_node_state(&self, new_node_id: &str, new_parent_id: &str) -> WorkflowCommitState {
        self.base.create_node_state(new_node_id, new_parent_id)
    }

    /// Uses the current `parent_id` as the new parent.
    pub fn create_node_state_with_default_parent(&self, new_node_id: &str) -> WorkflowCommitState {
        self.create_node_state(new_node_id, &self.base.parent_id)
    }

    pub fn get_updates(&self) -> Map<String, Value> {
        let mut u = Map::new();
        u.insert(
            IO_STATE_UPDATES_KEY.into(),
            Value::Object(self.base.io_state.get_updates()),
        );
        u.insert(
            GLOBAL_STATE_UPDATES_KEY.into(),
            Value::Object(self.base.global_state.get_updates()),
        );
        u.insert(
            COMP_STATE_UPDATES_KEY.into(),
            Value::Object(self.base.comp_state.get_updates()),
        );
        u.insert(
            WORKFLOW_STATE_UPDATES_KEY.into(),
            Value::Object(self.base.workflow_state.get_updates()),
        );
        u
    }

    pub fn set_updates(&self, updates: Map<String, Value>) {
        if let Some(Value::Object(io)) = updates.get(IO_STATE_UPDATES_KEY).cloned() {
            self.base.io_state.set_updates(io);
        }
        if let Some(Value::Object(g)) = updates.get(GLOBAL_STATE_UPDATES_KEY).cloned() {
            self.base.global_state.set_updates(g);
        }
        if let Some(Value::Object(c)) = updates.get(COMP_STATE_UPDATES_KEY).cloned() {
            self.base.comp_state.set_updates(c);
        }
        if let Some(Value::Object(w)) = updates.get(WORKFLOW_STATE_UPDATES_KEY).cloned() {
            self.base.workflow_state.set_updates(w);
        }
    }

    // ---- accessors ----

    pub fn get_io_state(&self) -> &Arc<dyn CommitStateLike> {
        &self.base.io_state
    }
    pub fn get_global_state(&self) -> &Arc<dyn CommitStateLike> {
        &self.base.global_state
    }
    pub fn get_comp_state(&self) -> &Arc<dyn CommitStateLike> {
        &self.base.comp_state
    }
    pub fn get_workflow_state(&self) -> &Arc<dyn CommitStateLike> {
        &self.base.workflow_state
    }
    pub fn get_trace_state(&self) -> &Arc<Mutex<Map<String, Value>>> {
        &self.base.trace_state
    }
    pub fn parent_id(&self) -> &str {
        &self.base.parent_id
    }
    pub fn node_id(&self) -> &str {
        &self.base.node_id
    }
}

impl RecoverableState for WorkflowCommitState {
    fn get_state(&self) -> Map<String, Value> {
        // THE real snapshot: 5 partitions (trace defensively copied).
        let mut state = Map::new();
        state.insert(
            IO_STATE_KEY.into(),
            Value::Object(self.base.io_state.get_state()),
        );
        state.insert(
            GLOBAL_STATE_KEY.into(),
            Value::Object(self.base.global_state.get_state()),
        );
        state.insert(
            COMP_STATE_KEY.into(),
            Value::Object(self.base.comp_state.get_state()),
        );
        state.insert(
            WORKFLOW_STATE_KEY.into(),
            Value::Object(self.base.workflow_state.get_state()),
        );
        state.insert(
            TRACE_STATE_KEY.into(),
            Value::Object(self.base.trace_state.lock().unwrap().clone()),
        );
        state
    }

    fn set_state(&self, state: Map<String, Value>) {
        if let Some(Value::Object(io)) = state.get(IO_STATE_KEY).cloned() {
            self.base.io_state.set_state(io);
        }
        if let Some(Value::Object(g)) = state.get(GLOBAL_STATE_KEY).cloned() {
            self.base.global_state.set_state(g);
        }
        if let Some(Value::Object(c)) = state.get(COMP_STATE_KEY).cloned() {
            self.base.comp_state.set_state(c);
        }
        if let Some(Value::Object(w)) = state.get(WORKFLOW_STATE_KEY).cloned() {
            self.base.workflow_state.set_state(w);
        }
        if let Some(Value::Object(t)) = state.get(TRACE_STATE_KEY).cloned() {
            // Java reassigns the field (breaks sharing). With `Arc<Mutex<Map>>`
            // we replace contents - all Arc holders see the new map. Intentional
            // divergence (consistent with `update_trace` mutating the shared map).
            *self.base.trace_state.lock().unwrap() = t;
        }
    }
}

impl State for WorkflowCommitState {
    fn get_global(&self, key: &Value) -> Option<Value> {
        self.base.get_global(key)
    }
    fn update_global(&self, data: Map<String, Value>) {
        self.base.update_global(data);
    }
    fn update_trace(&self, span: Value) {
        self.base.update_trace(span);
    }
    fn update(&self, data: Map<String, Value>) -> Result<(), BaseError> {
        self.base.update(data)
    }
    fn get(&self, key: &Value) -> Option<Value> {
        self.base.get(key)
    }
    fn dump(&self) -> Map<String, Value> {
        self.base.dump()
    }
    // ---- workflow partition overrides. Java parity: `WorkflowInteraction`
    // nests `instanceof WorkflowCommitState -> commitWorkflow()`; the other 3
    // are inherited from `WorkflowStateCollection`. `WorkflowCommitState`
    // owns `commit_workflow` (commits only `workflow_state`); the other 3
    // delegate to `self.base.*` (same partitions).
    fn get_workflow(&self, key: &Value) -> Option<Value> {
        self.base.get_workflow(key)
    }
    fn update_workflow(&self, data: Map<String, Value>) {
        self.base.update_workflow(data);
    }
    fn commit_cmp(&self) {
        self.base.commit_cmp();
    }
    fn commit_workflow(&self) {
        WorkflowCommitState::commit_workflow(self);
    }

    // ---- component IO overrides (delegate to `base`, mirroring the
    // inherent `WorkflowCommitState` wrappers). ----

    fn get_inputs(&self, schema: &Value) -> Option<Value> {
        self.base.get_inputs(schema)
    }
    fn get_inputs_by_transformer(
        &self,
        transformer: &dyn Fn(&Map<String, Value>) -> Value,
    ) -> Value {
        self.base.get_inputs_by_transformer(transformer)
    }
    fn set_outputs(&self, results: Value) {
        self.base.set_outputs(results)
    }
    fn get_outputs(&self, output_node_id: Option<&str>) -> Option<Value> {
        self.base.get_outputs(output_node_id)
    }
    fn update_and_commit_workflow_state(&self, data: Map<String, Value>) {
        WorkflowCommitState::update_and_commit_workflow_state(self, data)
    }

    /// Python `self._io_state` (`loop_comp.py:457`) — reached through the
    /// delegated base (`WorkflowCommitState` composes the collection; Java
    /// inherits the field). C32.2.
    fn io_state(&self) -> Option<&Arc<dyn CommitStateLike>> {
        Some(self.get_io_state())
    }

    // ---- full-commit overrides (C22; the inherent wrappers sit just above
    // in the delegated-base block). ----

    fn commit(&self) {
        WorkflowCommitState::commit(self)
    }
    fn commit_user_inputs(&self, inputs: Map<String, Value>) {
        WorkflowCommitState::commit_user_inputs(self, inputs)
    }

    // ---- pending-commit surface (C42): the trait form of the inherent
    // `get_updates` / `set_updates` above, reached through `session.state()`
    // when the checkpointer holds only a `&dyn State`. The `WorkflowCommitState::`
    // path form picks the inherent methods (they are declared on the concrete
    // type, which wins over the trait's).

    fn get_updates(&self) -> Option<Map<String, Value>> {
        Some(WorkflowCommitState::get_updates(self))
    }
    fn set_updates(&self, updates: Map<String, Value>) {
        WorkflowCommitState::set_updates(self, updates)
    }
}

// ============================== InMemoryState ===============================

/// `InMemoryState` (Java: `final`, private ctor - pure static factory).
pub struct InMemoryState;

impl InMemoryState {
    /// Build a root `WorkflowCommitState` from 5 optional partition maps.
    /// Each partition is `InMemoryCommitState(InMemoryStateLike(initialMap))`;
    /// root `parent_id=""`, `node_id="default"`.
    pub fn create(
        io_state: Option<Map<String, Value>>,
        global_state: Option<Map<String, Value>>,
        comp_state: Option<Map<String, Value>>,
        workflow_state: Option<Map<String, Value>>,
        trace_state: Option<Map<String, Value>>,
    ) -> WorkflowCommitState {
        let trace = trace_state.map(|m| Arc::new(Mutex::new(m)));
        WorkflowCommitState::new(
            Arc::new(InMemoryCommitState::with_state(
                InMemoryStateLike::with_initial(io_state),
            )),
            Arc::new(InMemoryCommitState::with_state(
                InMemoryStateLike::with_initial(global_state),
            )),
            Arc::new(InMemoryCommitState::with_state(
                InMemoryStateLike::with_initial(comp_state),
            )),
            Arc::new(InMemoryCommitState::with_state(
                InMemoryStateLike::with_initial(workflow_state),
            )),
            trace,
            Some(""),
            Some(DEFAULT_NODE_ID),
        )
    }

    pub fn create_empty() -> WorkflowCommitState {
        Self::create(None, None, None, None, None)
    }

    /// Inverse of `WorkflowCommitState::get_state()`.
    pub fn from_map(state_map: &Map<String, Value>) -> WorkflowCommitState {
        let get_obj = |key: &str| state_map.get(key).and_then(|v| v.as_object()).cloned();
        Self::create(
            get_obj(IO_STATE_KEY),
            get_obj(GLOBAL_STATE_KEY),
            get_obj(COMP_STATE_KEY),
            get_obj(WORKFLOW_STATE_KEY),
            get_obj(TRACE_STATE_KEY),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // ---- InMemoryStateLike ----

    #[test]
    fn in_memory_state_like_get_update_and_schema() {
        let s = InMemoryStateLike::new();
        let mut data = Map::new();
        data.insert("user".to_string(), json!({"age": 30, "name": "X"}));
        s.update(data).unwrap();
        // ref-path schema projection.
        assert_eq!(s.get(&json!("${user.age}")), Some(json!(30)));
        // plain key (root string resolved as path).
        assert_eq!(s.get(&json!("user.name")), Some(json!("X")));
        // missing.
        assert_eq!(s.get(&json!("user.missing")), None);
    }

    #[test]
    fn in_memory_state_like_update_dict_null_deletes() {
        let s = InMemoryStateLike::new();
        let mut data = Map::new();
        data.insert("a".to_string(), json!(1));
        data.insert("b".to_string(), json!(2));
        s.update(data).unwrap();
        let mut del = Map::new();
        del.insert("a".to_string(), Value::Null);
        s.update(del).unwrap();
        assert_eq!(s.get(&json!("a")), None);
        assert_eq!(s.get(&json!("b")), Some(json!(2)));
    }

    #[test]
    fn in_memory_state_like_get_state_set_state() {
        let s = InMemoryStateLike::new();
        let mut initial = Map::new();
        initial.insert("k".to_string(), json!("v"));
        s.set_state(initial);
        let snap = s.get_state();
        assert_eq!(snap.get("k"), Some(&json!("v")));
    }

    #[test]
    fn in_memory_state_like_get_by_transformer_sees_live_state() {
        let s = InMemoryStateLike::new();
        let mut data = Map::new();
        data.insert("n".to_string(), json!(42));
        s.update(data).unwrap();
        let v = s.get_by_transformer(&|m| Value::from(m.len()));
        assert_eq!(v, json!(1));
    }

    #[test]
    fn in_memory_state_like_get_by_prefix() {
        let s = InMemoryStateLike::new();
        let mut data = Map::new();
        data.insert("node1".to_string(), json!({"x": 1}));
        data.insert("node2".to_string(), json!({"x": 2}));
        s.update(data).unwrap();
        assert_eq!(s.get_by_prefix(&json!("x"), "node1"), Some(json!(1)));
    }

    // ---- InMemoryCommitState ----

    #[test]
    fn in_memory_commit_state_update_throws() {
        let cs = InMemoryCommitState::new();
        let err = cs.update(Map::new()).unwrap_err();
        assert!(format!("{err}").contains("must support node_id"));
    }

    #[test]
    fn in_memory_commit_state_buffer_commit_and_rollback() {
        let cs = InMemoryCommitState::new();
        let mut d1 = Map::new();
        d1.insert("a".to_string(), json!(1));
        cs.update_by_id("n1", d1).unwrap();
        let mut d2 = Map::new();
        d2.insert("b".to_string(), json!(2));
        cs.update_by_id("n1", d2).unwrap();
        // pending updates buffered.
        let ups = cs.get_updates();
        assert_eq!(ups["n1"].as_array().unwrap().len(), 2);

        // commit n1 flushes into underlying state.
        cs.commit(Some("n1"));
        assert_eq!(cs.get(&json!("a")), Some(json!(1)));
        assert_eq!(cs.get(&json!("b")), Some(json!(2)));
        // buffer replaced with empty list (key retained).
        let ups = cs.get_updates();
        assert!(ups["n1"].as_array().unwrap().is_empty());

        // commit(Some) on empty buffer is a no-op (no panic).
        cs.commit(Some("n1"));
    }

    #[test]
    fn in_memory_commit_state_commit_all() {
        let cs = InMemoryCommitState::new();
        let mut d = Map::new();
        d.insert("a".to_string(), json!(1));
        cs.update_by_id("n1", d).unwrap();
        let mut d = Map::new();
        d.insert("b".to_string(), json!(2));
        cs.update_by_id("n2", d).unwrap();
        cs.commit(None);
        assert_eq!(cs.get(&json!("a")), Some(json!(1)));
        assert_eq!(cs.get(&json!("b")), Some(json!(2)));
        // all buffers cleared.
        assert!(cs.get_updates().is_empty());
    }

    #[test]
    fn in_memory_commit_state_rollback_discards() {
        let cs = InMemoryCommitState::new();
        let mut d = Map::new();
        d.insert("a".to_string(), json!(1));
        cs.update_by_id("n1", d).unwrap();
        cs.rollback("n1");
        assert!(cs.get_updates()["n1"].as_array().unwrap().is_empty());
        cs.commit(Some("n1"));
        // rolled-back update was NOT applied.
        assert_eq!(cs.get(&json!("a")), None);
    }

    #[test]
    fn in_memory_commit_state_set_updates_round_trip() {
        let cs = InMemoryCommitState::new();
        let mut ups = Map::new();
        ups.insert("n1".to_string(), json!([{"a": 1}, {"b": 2}]));
        cs.set_updates(ups);
        let got = cs.get_updates();
        assert_eq!(got["n1"].as_array().unwrap().len(), 2);
        cs.commit(Some("n1"));
        assert_eq!(cs.get(&json!("a")), Some(json!(1)));
        assert_eq!(cs.get(&json!("b")), Some(json!(2)));
    }

    // ---- AgentStateCollection ----

    #[test]
    fn agent_state_collection_partitions() {
        let s = AgentStateCollection::new();
        let mut g = Map::new();
        g.insert("gk".to_string(), json!("gv"));
        s.update_global(g);
        let mut a = Map::new();
        a.insert("ak".to_string(), json!("av"));
        s.update(a).unwrap();

        assert_eq!(s.get_global(&json!("gk")), Some(json!("gv")));
        assert_eq!(s.get(&json!("ak")), Some(json!("av")));
        // null key returns full partition.
        assert_eq!(s.get(&Value::Null).unwrap()["ak"], json!("av"));
        assert_eq!(s.get_global(&Value::Null).unwrap()["gk"], json!("gv"));

        let snap = s.get_state();
        assert!(snap.contains_key(GLOBAL_STATE_KEY));
        assert!(snap.contains_key(AGENT_STATE_KEY));
        assert_eq!(snap[GLOBAL_STATE_KEY]["gk"], json!("gv"));
        assert_eq!(snap[AGENT_STATE_KEY]["ak"], json!("av"));
    }

    #[test]
    fn agent_state_collection_set_state_restores_partitions() {
        let s = AgentStateCollection::new();
        let mut state = Map::new();
        state.insert(GLOBAL_STATE_KEY.to_string(), json!({"gk": "gv"}));
        state.insert(AGENT_STATE_KEY.to_string(), json!({"ak": "av"}));
        s.set_state(state);
        assert_eq!(s.get_global(&json!("gk")), Some(json!("gv")));
        assert_eq!(s.get(&json!("ak")), Some(json!("av")));
    }

    #[test]
    fn agent_state_collection_update_trace_is_noop() {
        let s = AgentStateCollection::new();
        s.update_trace(json!({"span": 1}));
        // trace partition remains empty (no-op placeholder).
        assert!(s.dump()["trace_state"].as_object().unwrap().is_empty());
    }

    // ---- WorkflowCommitState (via InMemoryState factory) ----

    #[test]
    fn workflow_commit_state_get_state_set_state_round_trip() {
        let wfc = InMemoryState::create_empty();
        let mut global = Map::new();
        global.insert("gk".to_string(), json!("gv"));
        let mut comp = Map::new();
        comp.insert("ck".to_string(), json!("cv"));
        let mut state = Map::new();
        state.insert(GLOBAL_STATE_KEY.to_string(), Value::Object(global));
        state.insert(COMP_STATE_KEY.to_string(), Value::Object(comp));
        state.insert(TRACE_STATE_KEY.to_string(), json!({"t": 1}));
        wfc.set_state(state);

        let snap = wfc.get_state();
        assert_eq!(snap[GLOBAL_STATE_KEY]["gk"], json!("gv"));
        assert_eq!(snap[COMP_STATE_KEY]["ck"], json!("cv"));
        assert_eq!(snap[TRACE_STATE_KEY]["t"], json!(1));

        // from_map is the inverse.
        let wfc2 = InMemoryState::from_map(&snap);
        let snap2 = wfc2.get_state();
        assert_eq!(snap2[GLOBAL_STATE_KEY]["gk"], json!("gv"));
        assert_eq!(snap2[COMP_STATE_KEY]["ck"], json!("cv"));
    }

    #[test]
    fn workflow_commit_state_update_global_and_get_global_fallback() {
        let wfc = InMemoryState::create_empty();
        // root node: nodeId == "default".
        assert_eq!(wfc.node_id(), DEFAULT_NODE_ID);
        // buffered update_global (not yet committed) -> get_global sees nothing.
        let mut g = Map::new();
        g.insert("gk".to_string(), json!("gv"));
        wfc.update_global(g);
        assert_eq!(wfc.get_global(&json!("gk")), None);
        // commit flushes the buffer.
        wfc.commit();
        assert_eq!(wfc.get_global(&json!("gk")), Some(json!("gv")));
    }

    #[test]
    fn workflow_commit_state_update_wraps_by_node_id() {
        let wfc = InMemoryState::create_empty();
        let mut data = Map::new();
        data.insert("ck".to_string(), json!("cv"));
        wfc.update(data).unwrap();
        wfc.commit();
        // comp_state for "default" node holds {"ck":"cv"} under key "default".
        assert_eq!(wfc.get(&Value::Null), Some(json!({"ck": "cv"})));
        assert_eq!(wfc.get(&json!("ck")), Some(json!("cv")));
    }

    #[test]
    fn workflow_commit_state_rollback_discards_pending() {
        let wfc = InMemoryState::create_empty();
        let mut g = Map::new();
        g.insert("gk".to_string(), json!("gv"));
        wfc.update_global(g);
        wfc.rollback();
        wfc.commit();
        assert_eq!(wfc.get_global(&json!("gk")), None);
    }

    #[test]
    fn workflow_commit_state_create_node_state_shares_partitions() {
        let wfc = InMemoryState::create_empty();
        let child = wfc.create_node_state("child1", "default");
        assert_eq!(child.node_id(), "child1");
        assert_eq!(child.parent_id(), "default");
        // child writes to global (buffered under "child1"); the underlying
        // partition Arc is shared, so after commit the parent reads it.
        let mut g = Map::new();
        g.insert("shared".to_string(), json!(true));
        child.update_global(g);
        child.commit();
        assert_eq!(wfc.get_global(&json!("shared")), Some(json!(true)));
    }

    #[test]
    fn workflow_commit_state_commit_user_inputs_root_node() {
        let wfc = InMemoryState::create_empty();
        // root node (default) -> inputs written flat to io + global, then committed.
        let mut inputs = Map::new();
        inputs.insert("q".to_string(), json!("hello"));
        wfc.commit_user_inputs(inputs);
        assert_eq!(wfc.get_global(&json!("q")), Some(json!("hello")));
    }

    #[test]
    fn workflow_commit_state_get_updates_set_updates() {
        let wfc = InMemoryState::create_empty();
        let mut g = Map::new();
        g.insert("gk".to_string(), json!("gv"));
        wfc.update_global(g);
        let ups = wfc.get_updates();
        assert!(ups.contains_key(GLOBAL_STATE_UPDATES_KEY));

        // set_updates on a fresh state restores the buffer.
        let wfc2 = InMemoryState::create_empty();
        wfc2.set_updates(ups);
        wfc2.commit();
        assert_eq!(wfc2.get_global(&json!("gk")), Some(json!("gv")));
    }

    #[test]
    fn workflow_commit_state_update_trace_shared_across_nodes() {
        let wfc = InMemoryState::create_empty();
        let child = wfc.create_node_state("child1", "default");
        child.update_trace(json!("span1"));
        // trace_state is shared (Arc) - parent dump sees the child's trace entry.
        let dump = wfc.dump();
        assert_eq!(dump["trace_state"]["child1"], json!("span1"));
    }

    #[test]
    fn workflow_commit_state_get_inputs_and_set_outputs() {
        let wfc = InMemoryState::create_empty();
        // root node: set_outputs writes {default: results} to io (buffered).
        wfc.set_outputs(json!({"answer": 42}));
        wfc.commit();
        // get_outputs reads io by prefix(parentId="") -> the "default" entry.
        let out = wfc.get_outputs(None).unwrap();
        assert_eq!(out["answer"], json!(42));
        // get_inputs with null schema returns the whole io node entry.
        let inputs = wfc.get_inputs(&Value::Null).unwrap();
        assert_eq!(inputs["answer"], json!(42));
    }
}

// —— migrate_tests：原 src/tests/rust/tests/migrate/session/state.rs 整体挪入
// （session 子模块收 pub(crate)，外部测试挪入 crate 内部；迁移自 Java StateTest）——
#[cfg(test)]
mod migrate_tests {
    use super::*;

    use serde_json::{Map, Value, json};

    use super::{
        AGENT_STATE_KEY, COMP_STATE_KEY, GLOBAL_STATE_KEY, IO_STATE_KEY, TRACE_STATE_KEY,
        WORKFLOW_STATE_KEY, CommitStateLike, ReadableState, RecoverableState, State, StateLike,
    };

    // ---------- InMemoryStateLike ----------

    #[test]
    fn in_memory_state_like_default_constructor_empty() {
        let state = super::InMemoryStateLike::new();
        assert!(state.get_state().is_empty());
    }

    #[test]
    fn in_memory_state_like_with_initial() {
        let mut initial = Map::new();
        initial.insert("key".to_string(), json!("value"));
        let state = super::InMemoryStateLike::with_initial(Some(initial));
        assert_eq!(state.get(&json!("key")), Some(json!("value")));
    }

    #[test]
    fn in_memory_state_like_null_initial_empty() {
        let state = super::InMemoryStateLike::with_initial(None);
        assert!(state.get_state().is_empty());
    }

    #[test]
    fn in_memory_state_like_update_merges_data() {
        let state = super::InMemoryStateLike::new();
        let mut data = Map::new();
        data.insert("a".to_string(), json!(1));
        data.insert("b".to_string(), json!(2));
        state.update(data).unwrap();
        assert_eq!(state.get(&json!("a")), Some(json!(1)));
        assert_eq!(state.get(&json!("b")), Some(json!(2)));
    }

    #[test]
    fn in_memory_state_like_update_merges_nested_maps() {
        let state = super::InMemoryStateLike::new();
        let mut nested = Map::new();
        nested.insert("a".to_string(), json!(1));
        let mut data = Map::new();
        data.insert("data".to_string(), Value::Object(nested));
        state.update(data).unwrap();
        let mut upd = Map::new();
        upd.insert("data".to_string(), json!({"b": 2}));
        state.update(upd).unwrap();
        let result = state.get(&json!("data")).unwrap();
        assert_eq!(result["a"], json!(1));
        assert_eq!(result["b"], json!(2));
    }

    #[test]
    fn in_memory_state_like_get_state_is_deep_copy() {
        let state = super::InMemoryStateLike::new();
        let mut initial = Map::new();
        initial.insert("key".to_string(), json!("value"));
        state.set_state(initial);
        let mut copy = state.get_state();
        copy.insert("newKey".to_string(), json!("newValue"));
        // Copy mutation must not affect the original state.
        assert_eq!(state.get(&json!("newKey")), None);
    }

    #[test]
    fn in_memory_state_like_get_null_key_returns_none() {
        let state = super::InMemoryStateLike::new();
        let mut initial = Map::new();
        initial.insert("key".to_string(), json!("value"));
        state.set_state(initial);
        // `get_by_schema` with a null schema returns None.
        assert_eq!(state.get(&Value::Null), None);
    }

    #[test]
    fn in_memory_state_like_set_state_replaces() {
        let state = super::InMemoryStateLike::new();
        let mut old = Map::new();
        old.insert("old".to_string(), json!("value"));
        state.set_state(old);
        let mut new_state = Map::new();
        new_state.insert("new".to_string(), json!("value"));
        state.set_state(new_state);
        assert_eq!(state.get(&json!("old")), None);
        assert_eq!(state.get(&json!("new")), Some(json!("value")));
    }

    // ---------- InMemoryCommitState ----------

    #[test]
    fn commit_state_update_by_id_and_commit() {
        let cs = super::InMemoryCommitState::new();
        let mut data = Map::new();
        data.insert("key".to_string(), json!("value"));
        cs.update_by_id("node1", data).unwrap();
        // Before commit, state is empty.
        assert_eq!(cs.get(&json!("key")), None);
        cs.commit(Some("node1"));
        assert_eq!(cs.get(&json!("key")), Some(json!("value")));
    }

    #[test]
    fn commit_state_commit_none_commits_all() {
        let cs = super::InMemoryCommitState::new();
        let mut d1 = Map::new();
        d1.insert("key1".to_string(), json!("value1"));
        cs.update_by_id("node1", d1).unwrap();
        let mut d2 = Map::new();
        d2.insert("key2".to_string(), json!("value2"));
        cs.update_by_id("node2", d2).unwrap();
        cs.commit(None);
        assert_eq!(cs.get(&json!("key1")), Some(json!("value1")));
        assert_eq!(cs.get(&json!("key2")), Some(json!("value2")));
    }

    #[test]
    fn commit_state_rollback_discards() {
        let cs = super::InMemoryCommitState::new();
        let mut data = Map::new();
        data.insert("key".to_string(), json!("value"));
        cs.update_by_id("node1", data).unwrap();
        cs.rollback("node1");
        cs.commit(Some("node1"));
        assert_eq!(cs.get(&json!("key")), None);
    }

    #[test]
    fn commit_state_update_without_node_id_throws() {
        let cs = super::InMemoryCommitState::new();
        let err = cs.update(Map::new()).unwrap_err();
        assert!(format!("{err}").contains("must support node_id"));
    }

    #[test]
    fn commit_state_get_updates_returns_pending() {
        let cs = super::InMemoryCommitState::new();
        let mut data = Map::new();
        data.insert("key".to_string(), json!("value"));
        cs.update_by_id("node1", data).unwrap();
        let updates = cs.get_updates();
        assert!(!updates.is_empty());
        assert!(updates.contains_key("node1"));
    }

    #[test]
    fn commit_state_get_updates_empty_after_commit() {
        let cs = super::InMemoryCommitState::new();
        let mut data = Map::new();
        data.insert("key".to_string(), json!("value"));
        cs.update_by_id("node1", data).unwrap();
        cs.commit(None);
        assert!(cs.get_updates().is_empty());
    }

    #[test]
    fn commit_state_multiple_updates_accumulate() {
        let cs = super::InMemoryCommitState::new();
        let mut d1 = Map::new();
        d1.insert("key1".to_string(), json!("value1"));
        cs.update_by_id("node1", d1).unwrap();
        let mut d2 = Map::new();
        d2.insert("key2".to_string(), json!("value2"));
        cs.update_by_id("node1", d2).unwrap();
        cs.commit(Some("node1"));
        assert_eq!(cs.get(&json!("key1")), Some(json!("value1")));
        assert_eq!(cs.get(&json!("key2")), Some(json!("value2")));
    }

    // ---------- WorkflowCommitState (via InMemoryState factory) ----------

    #[test]
    fn workflow_commit_state_create_empty() {
        let state = super::InMemoryState::create_empty();
        // Root node defaults to DEFAULT_NODE_ID.
        assert_eq!(state.node_id(), super::DEFAULT_NODE_ID);
        assert_eq!(state.get_state()[GLOBAL_STATE_KEY], json!({}));
    }

    #[test]
    fn workflow_commit_state_commit_all_partitions() {
        let state = super::InMemoryState::create_empty();
        state.get_global_state().update_by_id("node1", Map::new()).unwrap();
        let mut data = Map::new();
        data.insert("key".to_string(), json!("value"));
        state.get_global_state().update_by_id("node1", data).unwrap();
        state.commit();
        assert_eq!(state.get_global(&json!("key")), Some(json!("value")));
    }

    #[test]
    fn workflow_commit_state_commit_cmp_commits_component() {
        let state = super::InMemoryState::create_empty();
        let node = state.create_node_state_with_default_parent("node1");
        let mut data = Map::new();
        data.insert("k".to_string(), json!("v"));
        node.update(data).unwrap();
        node.commit_cmp();
        // Component state committed for node1 (node's own view).
        assert_eq!(node.get(&json!("k")), Some(json!("v")));
    }

    #[test]
    fn workflow_commit_state_rollback_reverts_pending() {
        let state = super::InMemoryState::create_empty();
        let mut g = Map::new();
        g.insert("key".to_string(), json!("value"));
        state.get_global_state().update_by_id("default", g).unwrap();
        state.rollback();
        state.commit();
        assert_eq!(state.get_global(&json!("key")), None);
    }

    #[test]
    fn workflow_commit_state_get_set_state_round_trip() {
        let state = super::InMemoryState::create_empty();
        let mut g = Map::new();
        g.insert("key".to_string(), json!("value"));
        state.get_global_state().update_by_id("default", g).unwrap();
        state.commit();

        let snapshot = state.get_state();
        assert!(snapshot.contains_key(GLOBAL_STATE_KEY));

        let state2 = super::InMemoryState::create_empty();
        state2.set_state(snapshot);
        assert_eq!(state2.get_global(&json!("key")), Some(json!("value")));
    }

    #[test]
    fn workflow_commit_state_create_node_state_scoped() {
        let state = super::InMemoryState::create_empty();
        let node = state.create_node_state_with_default_parent("node1");
        assert_eq!(node.node_id(), "node1");
        assert_eq!(node.parent_id(), "");
    }

    #[test]
    fn workflow_commit_state_create_with_initial_global() {
        // Java: InMemoryState.create(null, {globalKey: globalValue}, null, null, null).
        let mut global = Map::new();
        global.insert("globalKey".to_string(), json!("globalValue"));
        let state = super::InMemoryState::create(None, Some(global), None, None, None);
        assert_eq!(state.get_global(&json!("globalKey")), Some(json!("globalValue")));
    }

    #[test]
    fn workflow_commit_state_from_map() {
        let mut state_map = Map::new();
        state_map.insert(GLOBAL_STATE_KEY.to_string(), json!({"key": "value"}));
        state_map.insert(IO_STATE_KEY.to_string(), json!({}));
        state_map.insert(COMP_STATE_KEY.to_string(), json!({}));
        state_map.insert(WORKFLOW_STATE_KEY.to_string(), json!({}));
        state_map.insert(TRACE_STATE_KEY.to_string(), json!({}));
        let state = super::InMemoryState::from_map(&state_map);
        assert_eq!(state.get_global(&json!("key")), Some(json!("value")));
    }

    #[test]
    fn workflow_commit_state_from_map_null_returns_empty() {
        // Java: fromMap(null) returns an empty-but-non-null state.
        let state = super::InMemoryState::from_map(&Map::new());
        assert_eq!(state.get_state()[GLOBAL_STATE_KEY], json!({}));
    }

    // ---------- AgentStateCollection ----------

    #[test]
    fn agent_state_collection_default_empty() {
        let state = super::AgentStateCollection::new();
        assert_eq!(state.get_global(&json!("any_key")), None);
        assert_eq!(state.get(&json!("any_key")), None);
    }

    #[test]
    fn agent_state_collection_update_global_and_get() {
        let state = super::AgentStateCollection::new();
        let mut g = Map::new();
        g.insert("key".to_string(), json!("value"));
        state.update_global(g);
        assert_eq!(state.get_global(&json!("key")), Some(json!("value")));
    }

    #[test]
    fn agent_state_collection_update_and_get_agent() {
        let state = super::AgentStateCollection::new();
        let mut a = Map::new();
        a.insert("agent_key".to_string(), json!("agent_value"));
        state.update(a).unwrap();
        assert_eq!(state.get(&json!("agent_key")), Some(json!("agent_value")));
    }

    #[test]
    fn agent_state_collection_get_null_returns_full_agent_state() {
        let state = super::AgentStateCollection::new();
        let mut a = Map::new();
        a.insert("key".to_string(), json!("value"));
        state.update(a).unwrap();
        let result = state.get(&Value::Null).unwrap();
        assert!(result.is_object());
        assert_eq!(result["key"], json!("value"));
    }

    #[test]
    fn agent_state_collection_get_global_null_returns_full_global_state() {
        let state = super::AgentStateCollection::new();
        let mut g = Map::new();
        g.insert("key".to_string(), json!("value"));
        state.update_global(g);
        let result = state.get_global(&Value::Null).unwrap();
        assert!(result.is_object());
        assert_eq!(result["key"], json!("value"));
    }

    #[test]
    fn agent_state_collection_dump_structure() {
        let state = super::AgentStateCollection::new();
        let mut g = Map::new();
        g.insert("gkey".to_string(), json!("gvalue"));
        state.update_global(g);
        let mut a = Map::new();
        a.insert("akey".to_string(), json!("avalue"));
        state.update(a).unwrap();

        let dump = state.dump();
        assert!(dump.contains_key(GLOBAL_STATE_KEY));
        assert!(dump.contains_key(AGENT_STATE_KEY));
        assert!(dump.contains_key(TRACE_STATE_KEY));
        assert_eq!(dump[GLOBAL_STATE_KEY]["gkey"], json!("gvalue"));
    }

    #[test]
    fn agent_state_collection_get_state_contains_partitions() {
        let state = super::AgentStateCollection::new();
        let mut g = Map::new();
        g.insert("key".to_string(), json!("value"));
        state.update_global(g);
        let state_map = state.get_state();
        assert!(state_map.contains_key(GLOBAL_STATE_KEY));
    }

    #[test]
    fn agent_state_collection_set_state_restores() {
        let state = super::AgentStateCollection::new();
        let mut input = Map::new();
        input.insert(GLOBAL_STATE_KEY.to_string(), json!({"restored": "value"}));
        input.insert(AGENT_STATE_KEY.to_string(), json!({"agent_restored": "value2"}));
        state.set_state(input);
        assert_eq!(state.get_global(&json!("restored")), Some(json!("value")));
        assert_eq!(state.get(&json!("agent_restored")), Some(json!("value2")));
    }

    // ---------- WorkflowStateCollection ----------

    #[test]
    fn workflow_state_collection_node_isolation() {
        let state = super::InMemoryState::create_empty();
        let node1 = state.create_node_state_with_default_parent("node1");
        let node2 = state.create_node_state_with_default_parent("node2");

        let mut d1 = Map::new();
        d1.insert("key".to_string(), json!("node1_value"));
        node1.update(d1).unwrap();
        let mut d2 = Map::new();
        d2.insert("key".to_string(), json!("node2_value"));
        node2.update(d2).unwrap();

        state.commit();
        assert_eq!(node1.get(&json!("key")), Some(json!("node1_value")));
        assert_eq!(node2.get(&json!("key")), Some(json!("node2_value")));
    }

    #[test]
    fn workflow_state_collection_global_shared() {
        let state = super::InMemoryState::create_empty();
        let node1 = state.create_node_state_with_default_parent("node1");
        let node2 = state.create_node_state_with_default_parent("node2");

        let mut g = Map::new();
        g.insert("shared".to_string(), json!("value"));
        node1.update_global(g);
        state.commit();

        assert_eq!(node2.get_global(&json!("shared")), Some(json!("value")));
    }

    #[test]
    fn workflow_state_collection_set_and_get_outputs() {
        let state = super::InMemoryState::create_empty();
        let node = state.create_node_state_with_default_parent("node1");
        node.set_outputs(json!({"result": "output_value"}));
        // Commit the ioState updates.
        state.get_io_state().commit(None);

        // After commit, ioState holds node1's outputs nested under "node1".
        let node1_data = state.get_io_state().get(&json!("node1")).unwrap();
        assert!(node1_data.is_object());
        assert_eq!(node1_data["result"], json!("output_value"));
        // get_outputs resolves the same data.
        assert_eq!(node.get_outputs(None).unwrap()["result"], json!("output_value"));
    }

    #[test]
    fn workflow_state_collection_commit_user_inputs() {
        let state = super::InMemoryState::create_empty();
        let mut inputs = Map::new();
        inputs.insert("a".to_string(), json!(1));
        inputs.insert("b".to_string(), json!(2));
        state.commit_user_inputs(inputs);
        assert_eq!(state.get_io_state().get(&json!("a")), Some(json!(1)));
        assert_eq!(state.get_io_state().get(&json!("b")), Some(json!(2)));
    }

    #[test]
    fn workflow_state_collection_dump_contains_all_partitions() {
        let state = super::InMemoryState::create_empty();
        let node = state.create_node_state_with_default_parent("node1");
        let dump = node.dump();
        assert!(dump.contains_key(IO_STATE_KEY));
        assert!(dump.contains_key(COMP_STATE_KEY));
        assert!(dump.contains_key(GLOBAL_STATE_KEY));
        assert!(dump.contains_key(WORKFLOW_STATE_KEY));
        assert!(dump.contains_key(TRACE_STATE_KEY));
    }
}
