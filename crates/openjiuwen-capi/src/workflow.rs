//! Workflow builder + run path for the C ABI.
//!
//! # Origin
//!
//! `openjiuwen-core` grew a workflow engine over C23-C37
//! (`crate::workflow::{Workflow, WorkflowConfig, WorkflowSpec, …}`). Until
//! **C38.2b** this file could not use it, for two independent reasons:
//!
//! 1. No crate outside `openjiuwen-core` could implement a workflow component —
//!    the node contract names crate-private types (`NodeSessionApi`,
//!    `Arc<dyn BaseSession>`). C38.2a closed that with
//!    [`openjiuwen_core::workflow::CallbackComponent`] /
//!    [`openjiuwen_core::workflow::WorkflowNodeBody`], the Rust-only seam whose
//!    body is supplied by the host.
//! 2. There was no public way to construct the `session` argument
//!    `Workflow::invoke` takes. C38.1 closed that with
//!    [`openjiuwen_core::session::create_workflow_session`].
//!
//! So the ABI ran its graphs on a **private pregel-style worklist walk** over
//! the `WorkflowSpec` the builder produced. That walk is gone: this file now
//! translates its own plan into a real `Workflow` whose nodes are
//! `CallbackComponent`s, and lets the engine schedule them.
//!
//! # What stays the capi's own
//!
//! - **The builder + wire format.** `add_component` / `add_connect` /
//!   `add_condition_connect` / `add_start_node` / `to_json` keep their
//!   behaviour, and the plan is stored in this file's own shape (raw node JSON
//!   under `comp_configs`, `{"target": …, "condition": …}` edge objects) —
//!   *not* in core's typed `WorkflowSpec`, whose `comp_configs` is a `NodeSpec`
//!   map. The wire format has an out-of-repo consumer
//!   (`shim::GetWorkflowBuilderJson` → `openjiuwen_resource_register_workflow`,
//!   `shim/src/registry.cpp:381`), so `to_json`'s output must stay
//!   `from_json`-parseable verbatim — which the typed spec cannot express.
//! - **The run envelope.** `{"output", "output_node", "nodes", "steps",
//!   "terminated"}` is still built here, from this file's bookkeeping. The
//!   engine's own `WorkflowOutput::result` is the *designated end node's*
//!   output and cannot reproduce the capi's rule (an `output`-kind node wins,
//!   else the node that ran last) when a branch routes away from that node.
//! - **The node kinds.** `input` / `output` / `component` / `agent` /
//!   `workflow` / `passthrough` and their dispatch are unchanged.
//!
//! # Divergences from the pre-C38.2 walk (documented)
//!
//! 1. **Node bodies run on the capi's single-threaded workflow runtime**
//!    (a separate executor for each invocation), not inline on the
//!    caller's stack. The engine schedules every node through `tokio::spawn`
//!    (`graph/pregel/task.rs:81`), and the C++ shim's node trampolines read a
//!    **thread-local** `RunState` (`shim/src/component_bridge.cpp:114`) that
//!    only `RunWorkflowShim`'s own thread pushes. A single-threaded runtime
//!    keeps the spawned tasks on that thread — which is what the inline walk
//!    did implicitly.
//! 2. **Nodes are scheduled by the engine, so the payload hand-off is
//!    state-based.** The walk carried a payload along each edge and ran a node
//!    once per selected incoming edge. Here a node reads the output of the
//!    **predecessor that executed most recently** from a shared cell — exactly
//!    the walk's behaviour for the single-predecessor case (every node the shim
//!    builds), and "latest predecessor wins" for a fan-in, where the walk would
//!    instead have run the node once per predecessor.
//! 3. **Component ids must satisfy the engine's `_validate_comp_id`** — ASCII
//!    letters/digits/`_`/`-`, 1-100 chars (`workflow/engine.rs:680`; Python
//!    `_workflow.py:502-515`). The walk accepted any non-empty id, so a bad id
//!    now fails at `run`, not at `add_component`.
//! 4. **Events are emitted from inside the engine.** `node_start` / `node_end`
//!    still bracket each node, but they now come from the node bodies rather
//!    than the walk's loop head/tail. `terminated` is still always
//!    `"completed"`, exactly as before.
//! 5. **Two step bounds now coexist.** The engine bounds a run by
//!    `MAX_RECURSIVE_LIMIT` super-steps and reports `Recursion limit of …`; the
//!    walk's own guard (`MAX_STEPS` **node executions**, message
//!    `… (possible cycle)`) is kept as well, because the two count different
//!    things — one super-step can execute several nodes, so a wide fan-in cycle
//!    reaches the execution bound first, a narrow one the super-step bound.
//!    Whichever trips first aborts the run; a self-loop reaches them together
//!    and the engine, which checks between steps, wins.
//! 6. **Each run executes on a fresh `Workflow` + session**, so the engine's
//!    workflow hooks (`WORKFLOW_STARTED` / `WORKFLOW_FINISHED`) now fire for
//!    capi runs. They did not before, because no engine ran.
//! 7. **A node sees no engine-side input projection.** The engine hands a node
//!    without an `inputs_schema` a `Null` (`graph/vertex.rs::pre_invoke`,
//!    Python `vertex.py:421-432`); the capi's nodes keep the walk's contract by
//!    reading the payload from the run cell (divergence 2) and declaring no
//!    schema at all.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use openjiuwen_core::common::exception::{build_error, BaseError, StatusCode};
use openjiuwen_core::graph::executable::Router;
use openjiuwen_core::graph::pregel::router::Selector;
use openjiuwen_core::graph::EdgeSource;
use openjiuwen_core::runner::Runner;
use openjiuwen_core::workflow::{
    AddWorkflowCompArgs, CallbackComponent, Workflow, WorkflowCard, WorkflowNodeBody,
};
use serde_json::{json, Map, Value};

use crate::registry;
use crate::runtime::RuntimeInner;

/// Hard cap on node executions per run (mirrors `graph::MAX_RECURSIVE_LIMIT`;
/// divergence 5 keeps the guard *here*).
pub const MAX_STEPS: usize = openjiuwen_core::graph::MAX_RECURSIVE_LIMIT as usize;

/// Sentinel prefix marking "the event callback asked to stop".
pub const CANCELLED: &str = "__openjiuwen_cancelled__";

/// Signature of the `run_stream` event sink: JSON event in, `false` = stop.
///
/// **Owned** (`Arc`), not borrowed: the sink now travels inside the node bodies
/// the engine holds, whose lifetime is not bounded by the caller's borrow
/// (divergence 1).
pub type EventSink = Arc<dyn Fn(Value) -> bool + Send + Sync>;

/// The default `workflow_max_nesting_depth` (the `WorkflowConfig::new` default
/// this file used before C38.2b).
const DEFAULT_NESTING_DEPTH: i32 = 5;

// ---------------------------------------------------------------------------
// Plan: the capi's own builder storage + wire format
// ---------------------------------------------------------------------------

/// What the builder accumulates: the card, the node/edge maps and the explicit
/// entry points, in the wire shape `to_json` publishes.
#[derive(Clone, Debug)]
struct Plan {
    card: Value,
    /// `spec.stream_edges` — stored and round-tripped, never executed (the
    /// streaming surface is C39+).
    stream_edges: Map<String, Value>,
    /// `spec.comp_configs` — node id → the raw node JSON.
    nodes: Map<String, Value>,
    /// `spec.edges` — source id → `[{"target": …, "condition"?: …} | "target"]`.
    edges: Map<String, Value>,
    /// `spec.start_nodes` — explicit entry points, in insertion order.
    start_nodes: Vec<String>,
    max_depth: i32,
}

impl Default for Plan {
    fn default() -> Self {
        Self {
            card: Value::Null,
            stream_edges: Map::new(),
            nodes: Map::new(),
            edges: Map::new(),
            start_nodes: Vec::new(),
            max_depth: DEFAULT_NESTING_DEPTH,
        }
    }
}

/// C ABI handle for a workflow under construction and for running it.
pub struct OpenJiuwenWorkflow {
    plan: Mutex<Plan>,
}

fn object_field(object: &Map<String, Value>, name: &str) -> Result<Map<String, Value>, String> {
    match object.get(name) {
        None | Some(Value::Null) => Ok(Map::new()),
        Some(Value::Object(value)) => Ok(value.clone()),
        Some(_) => Err(format!("workflow spec {name} must be a JSON object")),
    }
}

/// `start_nodes` in the wire format is an array of node ids, but the Java
/// planner also emits `{"id": …}` objects, so both shapes are accepted (the
/// pre-C38.2 walk did the same).
fn start_node_ids(value: &Value) -> Result<Vec<String>, String> {
    let items = value
        .as_array()
        .ok_or_else(|| "workflow spec start_nodes must be an array".to_string())?;
    let mut ids = Vec::new();
    for item in items {
        match item {
            Value::String(id) if !id.is_empty() => ids.push(id.clone()),
            Value::Object(object) => {
                if let Some(id) = object
                    .get("id")
                    .or_else(|| object.get("node_id"))
                    .and_then(Value::as_str)
                    .filter(|id| !id.is_empty())
                {
                    ids.push(id.to_string());
                }
            }
            _ => {}
        }
    }
    Ok(ids)
}

impl OpenJiuwenWorkflow {
    pub fn from_json(value: Value) -> Result<Self, String> {
        let mut plan = Plan::default();
        if !value.is_null() {
            let object = value
                .as_object()
                .ok_or_else(|| "workflow config must be a JSON object".to_string())?;
            if let Some(card) = object.get("card") {
                plan.card = card.clone();
            }
            if let Some(depth) = object.get("workflow_max_nesting_depth") {
                let depth = depth
                    .as_i64()
                    .ok_or_else(|| "workflow_max_nesting_depth must be an integer".to_string())?;
                let depth = i32::try_from(depth)
                    .map_err(|_| "workflow_max_nesting_depth is out of range".to_string())?;
                // Python validates `ge=0, le=10`; the capi normalises (the same
                // clamp the typed `WorkflowConfig` applied).
                plan.max_depth = depth.clamp(0, 10);
            }
            if let Some(spec) = object.get("spec") {
                let spec = spec
                    .as_object()
                    .ok_or_else(|| "workflow spec must be a JSON object".to_string())?;
                plan.edges = object_field(spec, "edges")?;
                plan.stream_edges = object_field(spec, "stream_edges")?;
                plan.nodes = object_field(spec, "comp_configs")?;
                if let Some(start_nodes) = spec.get("start_nodes") {
                    plan.start_nodes = start_node_ids(start_nodes)?;
                }
            }
        }
        Ok(Self {
            plan: Mutex::new(plan),
        })
    }

    pub fn add_component(&self, component: Value) -> Result<(), String> {
        let object = component
            .as_object()
            .ok_or_else(|| "component config must be a JSON object".to_string())?;
        let id = ["id", "component_id", "name"]
            .iter()
            .find_map(|key| object.get(*key).and_then(Value::as_str))
            .filter(|id| !id.is_empty())
            .ok_or_else(|| {
                "component config requires a non-empty id, component_id, or name".to_string()
            })?
            .to_string();
        let mut plan = self.lock()?;
        plan.nodes.insert(id, component);
        Ok(())
    }

    pub fn add_connect(&self, source: String, target: String) -> Result<(), String> {
        self.add_edge(source, json!({"target": target}))
    }

    pub fn add_condition_connect(
        &self,
        source: String,
        target: String,
        condition: String,
    ) -> Result<(), String> {
        self.add_edge(source, json!({"target": target, "condition": condition}))
    }

    fn add_edge(&self, source: String, edge: Value) -> Result<(), String> {
        if source.is_empty() {
            return Err("edge source must not be empty".to_string());
        }
        if edge
            .get("target")
            .and_then(Value::as_str)
            .is_some_and(str::is_empty)
        {
            return Err("edge target must not be empty".to_string());
        }
        let mut plan = self.lock()?;
        match plan.edges.entry(source) {
            serde_json::map::Entry::Vacant(entry) => {
                entry.insert(Value::Array(vec![edge]));
            }
            serde_json::map::Entry::Occupied(mut entry) => match entry.get_mut() {
                Value::Array(items) => items.push(edge),
                previous => {
                    let old = std::mem::replace(previous, Value::Null);
                    *previous = Value::Array(vec![old, edge]);
                }
            },
        }
        Ok(())
    }

    /// Register `node_id` as an explicit entry point (mirrors `WorkflowSpec.start_nodes`).
    pub fn add_start_node(&self, node_id: String) -> Result<(), String> {
        if node_id.is_empty() {
            return Err("start node id must not be empty".to_string());
        }
        let mut plan = self.lock()?;
        if !plan.start_nodes.iter().any(|existing| existing == &node_id) {
            plan.start_nodes.push(node_id);
        }
        Ok(())
    }

    pub fn to_json(&self) -> Result<Value, String> {
        let plan = self.lock()?;
        Ok(json!({
            "card": plan.card,
            "spec": {
                "edges": plan.edges,
                "stream_edges": plan.stream_edges,
                "comp_configs": plan.nodes,
                "start_nodes": plan.start_nodes,
            },
            "workflow_max_nesting_depth": plan.max_depth,
        }))
    }

    fn lock(&self) -> Result<std::sync::MutexGuard<'_, Plan>, String> {
        self.plan
            .lock()
            .map_err(|_| "workflow lock poisoned".to_string())
    }

    fn plan_snapshot(&self) -> Result<Plan, String> {
        self.lock().map(|plan| plan.clone())
    }
}

// ---------------------------------------------------------------------------
// Node plan: the six kinds and their dispatch
// ---------------------------------------------------------------------------

/// Node contract (all fields JSON):
///
///   {
///     "id": "n1",                       // or "component_id" / "name" (normalised at add time)
///     "type": "input" | "output" | "component" | "agent" | "workflow" | "passthrough",
///     "ref": "<component/agent/workflow id>",   // optional; defaults to the node id
///     "config": { ... }                 // optional; see `decorate`
///   }
///
/// Dispatch by `type`:
///   * `input`        -> node input is the workflow input (bypasses `decorate`).
///   * `output`       -> terminal; its input becomes the run's `output`.
///   * `component`    -> `openjiuwen_resource_register_component` handle,
///                       `ProcessStreamInput(input)`.
///   * `agent`        -> `ResourceMgr` agent, `BaseAgent::invoke(input, None)`.
///   * `workflow`     -> a workflow registered by id, run recursively with
///                       `depth + 1` (bounded by `workflow_max_nesting_depth`).
///   * `passthrough`  -> identity.
///
/// Edge contract (produced by the builder's `add_connect` / `add_condition_connect`):
///   `edges[from] = [ {"target": "to"} | {"target": "to", "condition": "ok"} | "to" ]`
///
/// A conditional edge fires only when the source node's output selects that
/// branch (see `branch_of`); unconditional edges always fire.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NodeKind {
    Input,
    Output,
    Component,
    Agent,
    Workflow,
    Passthrough,
}

/// A node resolved from the plan's `comp_configs`.
#[derive(Debug, Clone)]
struct NodePlan {
    id: String,
    kind: NodeKind,
    reference: String,
    config: Option<Value>,
}

fn parse_node(id: &str, config: &Value) -> NodePlan {
    let kind = match config
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or("component")
        .to_ascii_lowercase()
        .as_str()
    {
        "input" | "start" => NodeKind::Input,
        "output" | "end" => NodeKind::Output,
        "agent" => NodeKind::Agent,
        "workflow" | "sub_workflow" | "subworkflow" => NodeKind::Workflow,
        "passthrough" | "identity" => NodeKind::Passthrough,
        _ => NodeKind::Component,
    };
    let reference = ["ref", "component_id", "agent_id", "workflow_id"]
        .iter()
        .find_map(|key| config.get(*key).and_then(Value::as_str))
        .filter(|value| !value.is_empty())
        .unwrap_or(id)
        .to_string();
    NodePlan {
        id: id.to_string(),
        kind,
        reference,
        config: config
            .get("config")
            .filter(|value| !value.is_null())
            .cloned(),
    }
}

/// Merge a node's static `config` into the value it receives.
fn decorate(payload: Value, config: Option<&Value>) -> Value {
    match config {
        None => payload,
        Some(config) => json!({ "input": payload, "_config": config }),
    }
}

/// Outgoing edges of `node` as `(target, condition)`.
fn successors(edges: &Map<String, Value>, node: &str) -> Vec<(String, Option<String>)> {
    let Some(value) = edges.get(node) else {
        return Vec::new();
    };
    let items: Vec<&Value> = match value {
        Value::Array(items) => items.iter().collect(),
        other => vec![other],
    };
    let mut result = Vec::new();
    for item in items {
        match item {
            Value::String(target) if !target.is_empty() => result.push((target.clone(), None)),
            Value::Object(object) => {
                if let Some(target) = object
                    .get("target")
                    .and_then(Value::as_str)
                    .filter(|t| !t.is_empty())
                {
                    let condition = object
                        .get("condition")
                        .and_then(Value::as_str)
                        .map(str::to_owned);
                    result.push((target.to_string(), condition));
                }
            }
            _ => {}
        }
    }
    result
}

/// The branch a node's output selects, if any. Reads `_branch` / `branch` on an
/// object, or the scalar itself.
fn branch_of(output: &Value) -> Option<String> {
    match output {
        Value::Object(object) => object
            .get("_branch")
            .or_else(|| object.get("branch"))
            .and_then(|value| match value {
                Value::String(value) => Some(value.clone()),
                Value::Null => None,
                other => Some(other.to_string()),
            }),
        Value::String(value) => Some(value.clone()),
        Value::Number(value) => Some(value.to_string()),
        _ => None,
    }
}

/// Every source that has `node` among its successors.
fn predecessors(edges: &Map<String, Value>, node: &str) -> Vec<String> {
    edges
        .keys()
        .filter(|source| {
            successors(edges, source)
                .iter()
                .any(|(target, _)| target == node)
        })
        .cloned()
        .collect()
}

/// The node ids the walk would have seeded with the workflow input.
fn entry_nodes(plan: &Plan, nodes: &[NodePlan]) -> Vec<String> {
    if !plan.start_nodes.is_empty() {
        return plan.start_nodes.clone();
    }
    // Deterministic order (sorted), same as the walk's auto-detection.
    let mut targets: HashSet<String> = HashSet::new();
    for source in plan.edges.keys() {
        for (target, _) in successors(&plan.edges, source) {
            targets.insert(target);
        }
    }
    let mut auto: Vec<String> = nodes
        .iter()
        .filter(|node| node.kind == NodeKind::Input || !targets.contains(node.id.as_str()))
        .map(|node| node.id.clone())
        .collect();
    auto.sort();
    auto
}

/// The node `Workflow::invoke` is told is the end component.
///
/// `Workflow::invoke` reads `get_outputs(end_comp_id)` for its own result, so a
/// real id is required — but the run envelope does not use that result (module
/// docs). Preference: the last `output`-kind sink, then the last sink, then the
/// last node — deterministic, and usually the node the walk would have ended
/// on.
fn end_node(plan: &Plan, nodes: &[NodePlan]) -> Option<String> {
    let sinks: Vec<&NodePlan> = nodes
        .iter()
        .filter(|node| successors(&plan.edges, &node.id).is_empty())
        .collect();
    sinks
        .iter()
        .rev()
        .find(|node| node.kind == NodeKind::Output)
        .map(|node| node.id.clone())
        .or_else(|| sinks.last().map(|node| node.id.clone()))
        .or_else(|| nodes.last().map(|node| node.id.clone()))
}

// ---------------------------------------------------------------------------
// Run cell: the side channel the node bodies share
// ---------------------------------------------------------------------------

fn cancel_error() -> BaseError {
    build_error(
        StatusCode::Error,
        format!("{CANCELLED}: workflow run cancelled by event callback"),
    )
}

fn cell_error() -> BaseError {
    build_error(StatusCode::Error, "workflow run bookkeeping lock poisoned")
}

/// One run's shared bookkeeping.
///
/// The engine hands a node the projection of the session state its schema asks
/// for; a node with no `inputs_schema` receives `Value::Null`
/// (`graph/vertex.rs::pre_invoke`, Python `vertex.py:421-432`). The capi's
/// contract is different — a node sees the payload that reached it — so the
/// bodies read it from here instead, and record their outputs here for the
/// envelope and for the branch selectors.
struct RunCell {
    /// The workflow input this run was started with.
    input: Value,
    depth: i32,
    max_depth: i32,
    sink: Option<EventSink>,
    /// Node id → its latest output (the `nodes` map of the envelope).
    outputs: Mutex<Map<String, Value>>,
    /// `(node id, output)` in execution order, repeats included — `steps` and
    /// the "last executed node" fallback.
    executions: Mutex<Vec<(String, Value)>>,
    /// Node id → index of its last execution (the most recent predecessor).
    last_index: Mutex<HashMap<String, usize>>,
    /// Node executions so far (divergence 5's guard).
    executions_started: Mutex<usize>,
    /// Set once a sink asked to stop (or a sibling already failed that way).
    cancelled: AtomicBool,
}

impl RunCell {
    fn root(input: Value, max_depth: i32, sink: Option<EventSink>) -> Self {
        Self::new(input, 0, max_depth, sink)
    }

    fn new(input: Value, depth: i32, max_depth: i32, sink: Option<EventSink>) -> Self {
        Self {
            input,
            depth,
            max_depth,
            sink,
            outputs: Mutex::new(Map::new()),
            executions: Mutex::new(Vec::new()),
            last_index: Mutex::new(HashMap::new()),
            executions_started: Mutex::new(0),
            cancelled: AtomicBool::new(false),
        }
    }

    /// A sub-workflow's cell: `depth + 1`, the *outer* run's `max_depth` (the
    /// walk passed the same value down), and the shared sink.
    fn child(&self, input: Value) -> Self {
        Self::new(input, self.depth + 1, self.max_depth, self.sink.clone())
    }

    fn emit(&self, event: Value) -> Result<(), BaseError> {
        if self.cancelled.load(Ordering::SeqCst) {
            return Err(cancel_error());
        }
        if let Some(sink) = &self.sink {
            if !sink(event) {
                self.cancelled.store(true, Ordering::SeqCst);
                return Err(cancel_error());
            }
        }
        Ok(())
    }

    fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    /// The walk's `steps > MAX_STEPS` guard, kept verbatim (divergence 5).
    fn begin_execution(&self) -> Result<(), BaseError> {
        let mut started = self.executions_started.lock().map_err(|_| cell_error())?;
        *started += 1;
        if *started > MAX_STEPS {
            return Err(build_error(
                StatusCode::Error,
                format!("workflow exceeded {MAX_STEPS} node executions (possible cycle)"),
            ));
        }
        Ok(())
    }

    fn record(&self, id: &str, output: Value) -> Result<(), BaseError> {
        let index = {
            let mut executions = self.executions.lock().map_err(|_| cell_error())?;
            executions.push((id.to_string(), output.clone()));
            executions.len() - 1
        };
        self.last_index
            .lock()
            .map_err(|_| cell_error())?
            .insert(id.to_string(), index);
        self.outputs
            .lock()
            .map_err(|_| cell_error())?
            .insert(id.to_string(), output);
        Ok(())
    }

    fn output_of(&self, id: &str) -> Value {
        self.outputs
            .lock()
            .map(|outputs| outputs.get(id).cloned().unwrap_or(Value::Null))
            .unwrap_or(Value::Null)
    }

    fn has_run(&self, id: &str) -> bool {
        self.last_index
            .lock()
            .map(|last_index| last_index.contains_key(id))
            .unwrap_or(false)
    }

    /// The output of the most recently executed node among `candidates`
    /// (divergence 2).
    fn latest_output(&self, candidates: &[String]) -> Value {
        let Ok(last_index) = self.last_index.lock() else {
            return Value::Null;
        };
        let Ok(outputs) = self.outputs.lock() else {
            return Value::Null;
        };
        let mut best: Option<(usize, String)> = None;
        for id in candidates {
            let Some(index) = last_index.get(id).copied() else {
                continue;
            };
            let better = match &best {
                None => true,
                Some((current, _)) => index > *current,
            };
            if better {
                best = Some((index, id.clone()));
            }
        }
        match best.and_then(|(_, id)| outputs.get(&id).cloned()) {
            Some(value) => value,
            None => Value::Null,
        }
    }

    fn snapshot(&self) -> (Vec<(String, Value)>, Map<String, Value>) {
        let executions = self
            .executions
            .lock()
            .map(|executions| executions.clone())
            .unwrap_or_default();
        let outputs = self
            .outputs
            .lock()
            .map(|outputs| outputs.clone())
            .unwrap_or_default();
        (executions, outputs)
    }
}

// ---------------------------------------------------------------------------
// The engine adapter: one CallbackComponent body per node
// ---------------------------------------------------------------------------

/// A plan node as the engine sees it — a [`CallbackComponent`] body that
/// reproduces the walk's per-node behaviour (payload, decoration, events,
/// dispatch, bookkeeping).
struct NodeAdapter {
    cell: Arc<RunCell>,
    id: String,
    kind: NodeKind,
    reference: String,
    config: Option<Value>,
    /// Incoming edge sources — the candidates for this node's payload
    /// (divergence 2).
    predecessors: Vec<String>,
    /// An explicit entry point (`start_nodes`, i.e. the walk's seeded entries).
    entry: bool,
}

impl NodeAdapter {
    /// The value the node acts on: the run input for an entry node's first
    /// dispatch or for a node with no predecessor, else the most recently
    /// executed predecessor's output.
    fn payload(&self) -> Value {
        if self.entry && !self.cell.has_run(&self.id) {
            return self.cell.input.clone();
        }
        if self.predecessors.is_empty() {
            return self.cell.input.clone();
        }
        self.cell.latest_output(&self.predecessors)
    }

    async fn dispatch(&self, node_input: Value) -> Result<Value, BaseError> {
        match self.kind {
            NodeKind::Input | NodeKind::Output | NodeKind::Passthrough => Ok(node_input),
            NodeKind::Component => {
                let component = registry::get_component(&self.reference).ok_or_else(|| {
                    build_error(
                        StatusCode::Error,
                        format!("component '{}' is not registered", self.reference),
                    )
                })?;
                // `Component::Run` is the node-execution entry; `process_stream_input`
                // is only the fallback for components migrated onto the streaming-only
                // shape. Preferring `run` keeps the old C++ execution contract intact.
                component
                    .invoke_node(&node_input)
                    .map_err(|message| build_error(StatusCode::Error, message))
            }
            NodeKind::Agent => {
                let entry = {
                    let manager = Runner::resource_mgr();
                    let guard = manager.read().await;
                    guard.get_agent_by_id(&self.reference)
                }
                .ok_or_else(|| {
                    build_error(
                        StatusCode::Error,
                        format!("agent '{}' is not registered", self.reference),
                    )
                })?;
                let mut agent = entry.build();
                agent.invoke(node_input, None).await
            }
            NodeKind::Workflow => {
                let sub = registry::get_workflow(&self.reference).ok_or_else(|| {
                    build_error(
                        StatusCode::Error,
                        format!("workflow '{}' is not registered", self.reference),
                    )
                })?;
                let sub_plan = sub
                    .plan_snapshot()
                    .map_err(|message| build_error(StatusCode::Error, message))?;
                let nested = run_plan(&sub_plan, Arc::new(self.cell.child(node_input))).await?;
                // Unwrap the nested run's envelope so a sub-workflow is
                // transparent to its parent: the parent receives the child's
                // `output`, not the child's bookkeeping fields.
                Ok(nested.get("output").cloned().unwrap_or(nested))
            }
        }
    }
}

#[async_trait]
impl WorkflowNodeBody for NodeAdapter {
    async fn run(&self, _inputs: Value) -> Result<Value, BaseError> {
        self.cell.begin_execution()?;
        let node_input = match self.kind {
            NodeKind::Input => self.payload(),
            _ => decorate(self.payload(), self.config.as_ref()),
        };
        self.cell.emit(json!({
            "phase": "node_start",
            "node": self.id,
            "depth": self.cell.depth,
            "input": node_input,
        }))?;
        let output = self.dispatch(node_input).await?;
        self.cell.emit(json!({
            "phase": "node_end",
            "node": self.id,
            "depth": self.cell.depth,
            "output": output,
        }))?;
        self.cell.record(&self.id, output.clone())?;
        Ok(output)
    }
}

/// A conditional edge: fires only when the source node's output selects it.
///
/// `Selector::select` takes no arguments, so the source id is baked in at
/// construction and the branch value is read from the run cell
/// (`graph/pregel/router.rs:107`).
struct BranchSelector {
    cell: Arc<RunCell>,
    source: String,
    target: String,
    condition: Option<String>,
}

#[async_trait]
impl Selector for BranchSelector {
    async fn select(&self) -> Result<Vec<String>, BaseError> {
        let branch = branch_of(&self.cell.output_of(&self.source));
        let fire = match &self.condition {
            None => true,
            Some(condition) => branch.as_deref() == Some(condition.as_str()),
        };
        Ok(if fire {
            vec![self.target.clone()]
        } else {
            Vec::new()
        })
    }
}

// ---------------------------------------------------------------------------
// Building + running on the engine
// ---------------------------------------------------------------------------

fn card_of(plan: &Plan) -> WorkflowCard {
    let mut card = WorkflowCard::default();
    if let Some(object) = plan.card.as_object() {
        if let Some(id) = object
            .get("id")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
        {
            card.id = id.to_string();
        }
        if let Some(name) = object.get("name").and_then(Value::as_str) {
            card.name = name.to_string();
        }
        if let Some(description) = object.get("description").and_then(Value::as_str) {
            card.description = description.to_string();
        }
        if let Some(version) = object.get("version").and_then(Value::as_str) {
            card.version = version.to_string();
        }
        if let Some(params) = object.get("input_params") {
            card.input_params = Some(params.clone());
        }
    }
    card
}

/// Translate `plan` into a real [`Workflow`] whose nodes are the
/// [`NodeAdapter`] callback components.
fn build_workflow(
    plan: &Plan,
    nodes: &[NodePlan],
    entries: &[String],
    end: Option<&str>,
    cell: &Arc<RunCell>,
) -> Result<Workflow, BaseError> {
    let mut workflow = Workflow::new(card_of(plan));
    for node in nodes {
        let adapter = NodeAdapter {
            cell: cell.clone(),
            id: node.id.clone(),
            kind: node.kind,
            reference: node.reference.clone(),
            config: node.config.clone(),
            predecessors: predecessors(&plan.edges, &node.id),
            entry: entries.iter().any(|id| id == &node.id),
        };
        let component = CallbackComponent::new(Arc::new(adapter));
        if Some(node.id.as_str()) == end {
            // `set_end_comp` registers the node as the end component; the run
            // envelope still ignores the engine's own result (module docs).
            workflow.set_end_comp(&node.id, &component, None, None, None, None, None, None)?;
        } else {
            workflow.add_workflow_comp(&node.id, &component, AddWorkflowCompArgs::default())?;
        }
    }
    for id in entries {
        // `start_comp` only adds the `[START] → id` edge and the spec entry; the
        // component itself was registered above.
        workflow.internal_mut().start_comp(id)?;
    }
    for source in plan.edges.keys() {
        for (target, condition) in successors(&plan.edges, source) {
            match condition {
                None => {
                    workflow.add_connection(EdgeSource::Single(source.clone()), &target)?;
                }
                Some(condition) => {
                    let router: Router = Arc::new(BranchSelector {
                        cell: cell.clone(),
                        source: source.clone(),
                        target: target.clone(),
                        condition: Some(condition),
                    });
                    workflow.add_conditional_connection(source, router)?;
                }
            }
        }
    }
    Ok(workflow)
}

/// Run one plan on the engine and return its envelope.
async fn run_plan(plan: &Plan, cell: Arc<RunCell>) -> Result<Value, BaseError> {
    if cell.depth > cell.max_depth {
        return Err(build_error(
            StatusCode::Error,
            format!(
                "workflow nesting depth {} exceeds workflow_max_nesting_depth {}",
                cell.depth, cell.max_depth
            ),
        ));
    }
    let nodes: Vec<NodePlan> = plan
        .nodes
        .iter()
        .map(|(id, config)| parse_node(id, config))
        .collect();
    let entries = entry_nodes(plan, &nodes);
    if nodes.is_empty() || entries.is_empty() {
        return Err(build_error(
            StatusCode::Error,
            "workflow has no start nodes and no input nodes".to_string(),
        ));
    }
    let end = end_node(plan, &nodes);

    let mut workflow = build_workflow(plan, &nodes, &entries, end.as_deref(), &cell)?;
    // `Workflow::invoke` needs a session; `create_workflow_session` is the
    // public constructor C38.1 added (the trait itself stays crate-private).
    let session = openjiuwen_core::session::create_workflow_session(None);
    let _ = workflow.invoke(cell.input.clone(), session, None).await?;

    let (executions, outputs) = cell.snapshot();
    // The walk's terminal rule: the last `output`-kind node wins, else the node
    // that ran last (value-based, exactly as before).
    let mut final_output = Value::Null;
    let mut final_node: Option<String> = None;
    for (id, output) in &executions {
        if nodes
            .iter()
            .any(|node| node.id == *id && node.kind == NodeKind::Output)
        {
            final_output = output.clone();
            final_node = Some(id.clone());
        }
    }
    if final_output.is_null() {
        if let Some((id, output)) = executions.last() {
            final_output = output.clone();
            final_node = Some(id.clone());
        }
    }
    Ok(json!({
        "output": final_output,
        "output_node": final_node,
        "nodes": outputs,
        "steps": executions.len(),
        "terminated": "completed",
    }))
}

impl OpenJiuwenWorkflow {
    /// Run the workflow to completion.
    ///
    /// Returns `{"output": …, "output_node": …, "nodes": {node_id: output},
    /// "steps": n, "terminated": "completed"}`. Sub-workflow nesting is bounded
    /// by the config's `workflow_max_nesting_depth`.
    pub fn run(
        &self,
        _runtime: &RuntimeInner,
        input: Value,
        on_event: Option<EventSink>,
    ) -> Result<Value, String> {
        let plan = self.plan_snapshot()?;
        let cell = Arc::new(RunCell::root(input, plan.max_depth, on_event));
        // Each invocation owns its executor. Sharing a current-thread runtime
        // lets concurrent block_on callers poll each other's C++ TLS callbacks.
        let executor = tokio::runtime::Builder::new_current_thread()
            .enable_all().build().map_err(|e| e.to_string())?;
        let result = executor.block_on(run_plan(&plan, cell.clone()));
        if cell.is_cancelled() {
            return Err(format!(
                "{CANCELLED}: workflow run cancelled by event callback"
            ));
        }
        result.map_err(|error| error.message().to_string())
    }
}

// ---------------------------------------------------------------------------
// Builder tests: wire format round-trip
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_components_and_edges() {
        let workflow = OpenJiuwenWorkflow::from_json(json!({
            "card": {"id": "wf"},
            "workflow_max_nesting_depth": 20
        }))
        .unwrap();
        workflow
            .add_component(json!({"id": "source", "type": "input"}))
            .unwrap();
        workflow
            .add_component(json!({"component_id": "sink", "type": "output"}))
            .unwrap();
        workflow
            .add_connect("source".into(), "sink".into())
            .unwrap();
        workflow
            .add_condition_connect("source".into(), "sink".into(), "ok".into())
            .unwrap();

        let value = workflow.to_json().unwrap();
        assert_eq!(value["workflow_max_nesting_depth"], 10);
        assert_eq!(value["spec"]["comp_configs"]["source"]["type"], "input");
        assert_eq!(
            value["spec"]["edges"]["source"].as_array().unwrap().len(),
            2
        );
    }

    /// The wire format is what `openjiuwen_resource_register_workflow` feeds
    /// back into `from_json` (`shim/src/registry.cpp:381`).
    #[test]
    fn to_json_round_trips_through_from_json() {
        let workflow = OpenJiuwenWorkflow::from_json(json!({
            "card": {"id": "wf", "name": "round-trip"},
            "spec": {
                "edges": {"a": [{"target": "b", "condition": "go"}]},
                "stream_edges": {"a": ["b"]},
                "comp_configs": {"a": {"id": "a", "type": "input"}},
                "start_nodes": ["a"]
            },
            "workflow_max_nesting_depth": 3
        }))
        .unwrap();
        let value = workflow.to_json().unwrap();
        let reparsed = OpenJiuwenWorkflow::from_json(value.clone()).unwrap();
        assert_eq!(reparsed.to_json().unwrap(), value);
    }
}

// ---------------------------------------------------------------------------
// Execution tests: the capi's node contract on the real engine
// ---------------------------------------------------------------------------

#[cfg(test)]
mod engine_tests {
    use super::*;
    use crate::abi::{
        owned_json, OpenJiuwenComponentCallbacks, OpenJiuwenError, OpenJiuwenJsonView,
        OpenJiuwenOwnedJson, STATUS_OK,
    };
    use crate::component::OpenJiuwenComponent;
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn runtime() -> RuntimeInner {
        RuntimeInner::new(None).unwrap()
    }

    fn workflow(config: Value) -> OpenJiuwenWorkflow {
        OpenJiuwenWorkflow::from_json(config).unwrap()
    }

    struct Counter {
        calls: Arc<AtomicUsize>,
    }

    unsafe extern "C" fn tag(
        userdata: *mut c_void,
        input: OpenJiuwenJsonView,
        output: *mut OpenJiuwenOwnedJson,
        _error: *mut OpenJiuwenError,
    ) -> i32 {
        let counter = &*(userdata as *const Counter);
        counter.calls.fetch_add(1, Ordering::SeqCst);
        let bytes = std::slice::from_raw_parts(input.data, input.size);
        let value: Value = serde_json::from_slice(bytes).unwrap();
        *output = owned_json(&json!({"tagged": value})).unwrap();
        STATUS_OK
    }

    /// A component that selects a branch from its input's `branch` field.
    unsafe extern "C" fn branch(
        userdata: *mut c_void,
        input: OpenJiuwenJsonView,
        output: *mut OpenJiuwenOwnedJson,
        _error: *mut OpenJiuwenError,
    ) -> i32 {
        let counter = &*(userdata as *const Counter);
        counter.calls.fetch_add(1, Ordering::SeqCst);
        let bytes = std::slice::from_raw_parts(input.data, input.size);
        let value: Value = serde_json::from_slice(bytes).unwrap();
        let picked = value
            .get("branch")
            .or_else(|| value.pointer("/input/branch"))
            .and_then(Value::as_str)
            .unwrap_or("none")
            .to_string();
        *output = owned_json(&json!({"_branch": picked})).unwrap();
        STATUS_OK
    }

    /// A component with a constant output — used to exercise the cycle guard
    /// without the payload nesting on every iteration.
    unsafe extern "C" fn constant(
        userdata: *mut c_void,
        _input: OpenJiuwenJsonView,
        output: *mut OpenJiuwenOwnedJson,
        _error: *mut OpenJiuwenError,
    ) -> i32 {
        let counter = &*(userdata as *const Counter);
        counter.calls.fetch_add(1, Ordering::SeqCst);
        *output = owned_json(&json!({"ok": true})).unwrap();
        STATUS_OK
    }

    /// `Run`-shape node: echoes whatever it was handed, under a marker key.
    unsafe extern "C" fn run_marker(
        userdata: *mut c_void,
        input: OpenJiuwenJsonView,
        output: *mut OpenJiuwenOwnedJson,
        _error: *mut OpenJiuwenError,
    ) -> i32 {
        let counter = &*(userdata as *const Counter);
        counter.calls.fetch_add(1, Ordering::SeqCst);
        let bytes = std::slice::from_raw_parts(input.data, input.size);
        let value: Value = serde_json::from_slice(bytes).unwrap();
        *output = owned_json(&json!({"ran": value})).unwrap();
        STATUS_OK
    }

    /// Streaming-only component (the pre-`run` shape), exercised through the
    /// fallback path.
    fn component(
        id: &str,
        process: crate::abi::OpenJiuwenComponentProcessFn,
    ) -> (OpenJiuwenComponent, Arc<AtomicUsize>) {
        let calls = Arc::new(AtomicUsize::new(0));
        let userdata = Box::into_raw(Box::new(Counter {
            calls: calls.clone(),
        })) as *mut c_void;
        let callbacks = OpenJiuwenComponentCallbacks {
            struct_size: std::mem::size_of::<OpenJiuwenComponentCallbacks>() as u32,
            userdata,
            run: None,
            process_stream_input: Some(process),
            get_stream_filter: None,
            notify_cancel: None,
            notify_timeout: None,
            destroy: None,
        };
        (
            OpenJiuwenComponent::new(id, id, "component", callbacks).unwrap(),
            calls,
        )
    }

    /// `Run`-only component: the shape every tvservice component has.
    fn run_component(
        id: &str,
        run: crate::abi::OpenJiuwenComponentRunFn,
    ) -> (OpenJiuwenComponent, Arc<AtomicUsize>) {
        let calls = Arc::new(AtomicUsize::new(0));
        let userdata = Box::into_raw(Box::new(Counter {
            calls: calls.clone(),
        })) as *mut c_void;
        let callbacks = OpenJiuwenComponentCallbacks {
            struct_size: std::mem::size_of::<OpenJiuwenComponentCallbacks>() as u32,
            userdata,
            run: Some(run),
            process_stream_input: None,
            get_stream_filter: None,
            notify_cancel: None,
            notify_timeout: None,
            destroy: None,
        };
        (
            OpenJiuwenComponent::new(id, id, "component", callbacks).unwrap(),
            calls,
        )
    }

    #[test]
    fn linear_chain_runs_start_to_output() {
        let rt = runtime();
        let wf = workflow(json!({"card": {"id": "linear"}}));
        wf.add_component(json!({"id": "in", "type": "input"}))
            .unwrap();
        wf.add_component(json!({"id": "mid", "type": "component", "ref": "eng-mid"}))
            .unwrap();
        wf.add_component(json!({"id": "out", "type": "output"}))
            .unwrap();
        wf.add_connect("in".into(), "mid".into()).unwrap();
        wf.add_connect("mid".into(), "out".into()).unwrap();

        let (component, calls) = component("eng-mid", tag);
        assert!(registry::register_component(Arc::new(component)).is_none());

        let result = wf.run(&rt, json!({"value": 7}), None).unwrap();
        assert_eq!(result["steps"], 3);
        assert_eq!(result["output_node"], "out");
        assert_eq!(result["output"], json!({"tagged": {"value": 7}}));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(result["terminated"], "completed");
        registry::unregister_component("eng-mid");
    }

    /// A `run`-only component (the shape every tvservice component has) is
    /// dispatched through `Run`, and a node `config` still reaches it decorated.
    #[test]
    fn run_only_component_is_dispatched_through_run() {
        let rt = runtime();
        let wf = workflow(json!({"card": {"id": "run-shape"}}));
        wf.add_component(json!({"id": "in", "type": "input"}))
            .unwrap();
        wf.add_component(json!({"id": "mid", "type": "component", "ref": "eng-run"}))
            .unwrap();
        wf.add_component(json!({"id": "out", "type": "output"}))
            .unwrap();
        wf.add_connect("in".into(), "mid".into()).unwrap();
        wf.add_connect("mid".into(), "out".into()).unwrap();

        let (comp, calls) = run_component("eng-run", run_marker);
        registry::register_component(Arc::new(comp));

        let result = wf.run(&rt, json!({"value": 11}), None).unwrap();
        assert_eq!(
            calls.load(Ordering::SeqCst),
            1,
            "Run must be the entry point"
        );
        assert_eq!(result["output"], json!({"ran": {"value": 11}}));
        registry::unregister_component("eng-run");
    }

    /// With a node `config`, `Run` receives the decorated
    /// `{"input": …, "_config": …}` envelope.
    #[test]
    fn run_receives_decorated_config() {
        let rt = runtime();
        let wf = workflow(json!({"card": {"id": "run-config"}}));
        wf.add_component(json!({"id": "in", "type": "input"}))
            .unwrap();
        wf.add_component(json!({
            "id": "mid",
            "type": "component",
            "ref": "eng-cfg",
            "config": {"mode": "strict"}
        }))
        .unwrap();
        wf.add_component(json!({"id": "out", "type": "output"}))
            .unwrap();
        wf.add_connect("in".into(), "mid".into()).unwrap();
        wf.add_connect("mid".into(), "out".into()).unwrap();

        let (comp, _) = run_component("eng-cfg", run_marker);
        registry::register_component(Arc::new(comp));

        let result = wf.run(&rt, json!({"value": 3}), None).unwrap();
        assert_eq!(result["output"]["ran"]["input"], json!({"value": 3}));
        assert_eq!(
            result["output"]["ran"]["_config"],
            json!({"mode": "strict"})
        );
        registry::unregister_component("eng-cfg");
    }

    #[test]
    fn conditional_edges_follow_the_selected_branch() {
        let rt = runtime();
        let wf = workflow(json!({"card": {"id": "branchy"}}));
        wf.add_component(json!({"id": "in", "type": "input"}))
            .unwrap();
        wf.add_component(json!({"id": "gate", "type": "component", "ref": "eng-gate"}))
            .unwrap();
        wf.add_component(json!({"id": "left", "type": "component", "ref": "eng-left"}))
            .unwrap();
        wf.add_component(json!({"id": "right", "type": "output"}))
            .unwrap();
        wf.add_connect("in".into(), "gate".into()).unwrap();
        wf.add_condition_connect("gate".into(), "left".into(), "go".into())
            .unwrap();
        wf.add_condition_connect("gate".into(), "right".into(), "stop".into())
            .unwrap();

        let (gate, _) = component("eng-gate", branch);
        let (left, left_calls) = component("eng-left", tag);
        registry::register_component(Arc::new(gate));
        registry::register_component(Arc::new(left));

        // branch=go -> the "go" edge fires, the "stop" edge does not.
        let result = wf.run(&rt, json!({"branch": "go"}), None).unwrap();
        assert_eq!(left_calls.load(Ordering::SeqCst), 1);
        assert_eq!(
            result["nodes"]["left"],
            json!({"tagged": {"_branch": "go"}})
        );
        assert!(result["nodes"].get("right").is_none());
        // No `output`-kind node ran, so the last executed node wins.
        assert_eq!(result["output"], json!({"tagged": {"_branch": "go"}}));

        // branch=stop -> only the output node runs.
        let result = wf.run(&rt, json!({"branch": "stop"}), None).unwrap();
        assert_eq!(left_calls.load(Ordering::SeqCst), 1, "left must not re-run");
        assert!(result["nodes"].get("right").is_some());
        assert_eq!(result["output_node"], "right");

        registry::unregister_component("eng-gate");
        registry::unregister_component("eng-left");
    }

    #[test]
    fn nested_workflow_is_depth_bounded() {
        let rt = runtime();
        // max nesting depth is clamped to [0, 10]; 0 forbids any sub-workflow.
        let outer = workflow(json!({"card": {"id": "outer"}, "workflow_max_nesting_depth": 0}));
        outer
            .add_component(json!({"id": "in", "type": "input"}))
            .unwrap();
        outer
            .add_component(json!({"id": "sub", "type": "workflow", "ref": "eng-sub"}))
            .unwrap();
        outer.add_connect("in".into(), "sub".into()).unwrap();

        let inner = workflow(json!({"card": {"id": "inner"}}));
        inner
            .add_component(json!({"id": "in", "type": "input"}))
            .unwrap();
        registry::register_workflow("eng-sub", Arc::new(inner));

        let error = outer.run(&rt, json!({}), None).unwrap_err();
        assert!(
            error.contains("exceeds workflow_max_nesting_depth"),
            "{error}"
        );

        // Depth 1 allows exactly one level.
        let outer = workflow(json!({"card": {"id": "outer"}, "workflow_max_nesting_depth": 1}));
        outer
            .add_component(json!({"id": "in", "type": "input"}))
            .unwrap();
        outer
            .add_component(json!({"id": "sub", "type": "workflow", "ref": "eng-sub2"}))
            .unwrap();
        outer.add_connect("in".into(), "sub".into()).unwrap();
        let leaf = workflow(json!({"card": {"id": "leaf"}}));
        leaf.add_component(json!({"id": "in", "type": "input"}))
            .unwrap();
        registry::register_workflow("eng-sub2", Arc::new(leaf));
        let result = outer.run(&rt, json!({"v": 1}), None).unwrap();
        assert_eq!(result["steps"], 2);
        assert_eq!(result["output"], json!({"v": 1}));
        registry::unregister_workflow("eng-sub");
        registry::unregister_workflow("eng-sub2");
    }

    #[test]
    fn events_are_emitted_and_can_cancel_the_run() {
        let rt = runtime();
        let wf = workflow(json!({"card": {"id": "events"}}));
        wf.add_component(json!({"id": "in", "type": "input"}))
            .unwrap();
        wf.add_component(json!({"id": "out", "type": "output"}))
            .unwrap();
        wf.add_connect("in".into(), "out".into()).unwrap();

        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let record = seen.clone();
        let sink: EventSink = Arc::new(move |event: Value| {
            record
                .lock()
                .unwrap()
                .push(event["phase"].as_str().unwrap().to_string());
            true
        });
        wf.run(&rt, json!({"v": 1}), Some(sink)).unwrap();
        assert_eq!(
            *seen.lock().unwrap(),
            vec!["node_start", "node_end", "node_start", "node_end"]
        );

        let stop: EventSink = Arc::new(|_event: Value| false);
        let error = wf.run(&rt, json!({"v": 1}), Some(stop)).unwrap_err();
        assert!(error.starts_with(CANCELLED), "{error}");
    }

    #[test]
    fn missing_component_is_reported() {
        let rt = runtime();
        let wf = workflow(json!({"card": {"id": "missing"}}));
        wf.add_component(json!({"id": "in", "type": "input"}))
            .unwrap();
        wf.add_component(json!({"id": "ghost", "type": "component", "ref": "nope"}))
            .unwrap();
        wf.add_connect("in".into(), "ghost".into()).unwrap();
        let error = wf.run(&rt, json!({}), None).unwrap_err();
        assert!(
            error.contains("component 'nope' is not registered"),
            "{error}"
        );
    }

    #[test]
    fn explicit_start_nodes_override_auto_detection() {
        let rt = runtime();
        let wf = workflow(json!({"card": {"id": "explicit"}}));
        wf.add_component(json!({"id": "a", "type": "output"}))
            .unwrap();
        wf.add_component(json!({"id": "b", "type": "output"}))
            .unwrap();
        wf.add_start_node("b".into()).unwrap();
        let result = wf.run(&rt, json!({"pick": "b"}), None).unwrap();
        assert_eq!(result["steps"], 1);
        assert_eq!(result["output_node"], "b");
        assert!(result["nodes"].get("a").is_none());
    }

    #[test]
    fn node_config_is_merged_under_underscore_config() {
        let rt = runtime();
        let wf = workflow(json!({"card": {"id": "cfg"}}));
        wf.add_component(json!({"id": "in", "type": "input"}))
            .unwrap();
        wf.add_component(json!({
            "id": "obs",
            "type": "component",
            "ref": "eng-merge",
            "config": {"region": "tv-home"}
        }))
        .unwrap();
        wf.add_component(json!({"id": "out", "type": "output"}))
            .unwrap();
        wf.add_connect("in".into(), "obs".into()).unwrap();
        wf.add_connect("obs".into(), "out".into()).unwrap();

        let (component, _) = component("eng-merge", tag);
        registry::register_component(Arc::new(component));
        let result = wf.run(&rt, json!({"frame": 1}), None).unwrap();
        assert_eq!(
            result["nodes"]["obs"],
            json!({"tagged": {"input": {"frame": 1}, "_config": {"region": "tv-home"}}})
        );
        registry::unregister_component("eng-merge");
    }

    #[test]
    fn cycles_are_bounded_by_max_steps() {
        let rt = runtime();
        let wf = workflow(json!({"card": {"id": "cycle"}}));
        wf.add_component(json!({"id": "a", "type": "component", "ref": "eng-loop"}))
            .unwrap();
        wf.add_connect("a".into(), "a".into()).unwrap();
        // A self-loop has no entry point, so the start node is explicit.
        wf.add_start_node("a".into()).unwrap();
        // Constant output: the payload must not grow, so the only thing that
        // can stop the loop is a step bound.
        let (component, _) = component("eng-loop", constant);
        registry::register_component(Arc::new(component));
        let error = wf.run(&rt, json!({}), None).unwrap_err();
        // Two bounds can end a cycle (module docs, divergence 5): the engine's
        // `MAX_RECURSIVE_LIMIT` super-steps, or the capi's own node-execution
        // guard. One node per super-step, so here they are reached together and
        // the engine — which checks between steps — reports first.
        assert!(
            error.contains("Recursion limit") || error.contains("possible cycle"),
            "{error}"
        );
        registry::unregister_component("eng-loop");
    }

    /// The capi's node bodies must run on the thread that called `run`: the C++
    /// shim's node trampolines read a **thread-local** `RunState`
    /// (`shim/src/component_bridge.cpp:114`), so the engine's `tokio::spawn`
    /// has to stay on the caller's thread (divergence 1).
    #[test]
    fn node_bodies_stay_on_the_calling_thread() {
        let rt = runtime();
        let wf = workflow(json!({"card": {"id": "affinity"}}));
        wf.add_component(json!({"id": "in", "type": "input"}))
            .unwrap();
        wf.add_component(json!({
            "id": "mid",
            "type": "component",
            "ref": "eng-affinity"
        }))
        .unwrap();
        wf.add_connect("in".into(), "mid".into()).unwrap();

        let caller = std::thread::current().id();
        let seen = Arc::new(std::sync::Mutex::new(None));
        let userdata = Box::into_raw(Box::new(seen.clone())) as *mut c_void;
        let callbacks = OpenJiuwenComponentCallbacks {
            struct_size: std::mem::size_of::<OpenJiuwenComponentCallbacks>() as u32,
            userdata,
            run: Some(record_thread),
            process_stream_input: None,
            get_stream_filter: None,
            notify_cancel: None,
            notify_timeout: None,
            destroy: None,
        };
        let comp = OpenJiuwenComponent::new("eng-affinity", "eng-affinity", "component", callbacks)
            .unwrap();
        registry::register_component(Arc::new(comp));

        wf.run(&rt, json!({}), None).unwrap();
        assert_eq!(*seen.lock().unwrap(), Some(caller));
        registry::unregister_component("eng-affinity");
    }

    /// `userdata` = `Arc<Mutex<Option<ThreadId>>>` (boxed); records the
    /// invoking thread.
    unsafe extern "C" fn record_thread(
        userdata: *mut c_void,
        input: OpenJiuwenJsonView,
        output: *mut OpenJiuwenOwnedJson,
        _error: *mut OpenJiuwenError,
    ) -> i32 {
        let seen =
            &*(userdata as *const std::sync::Arc<std::sync::Mutex<Option<std::thread::ThreadId>>>);
        *seen.lock().unwrap() = Some(std::thread::current().id());
        let bytes = std::slice::from_raw_parts(input.data, input.size);
        let value: Value = serde_json::from_slice(bytes).unwrap_or(Value::Null);
        *output = owned_json(&value).unwrap();
        STATUS_OK
    }
}
