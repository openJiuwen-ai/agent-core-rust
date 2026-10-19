//! Workflow engine — Rust port of `openjiuwen/core/workflow/_workflow.py`
//! (v0.1.19), built incrementally:
//!
//! - **C24 (this part)**: `EdgeTopology` + `build_edge_topology` +
//!   `validate_edge_nodes` (DFX) + `auto_complete_abilities` skeleton + the
//!   8 ability-inference rules (`_workflow.py:37-45, 336-443`).
//! - **C25**: `complete_stream_source_groups` (`_workflow.py:445-475`
//!   — ★ 漏掉就流式挂死) + `validate_comp_id`/`validate_comp_ability`/`validate_edge`
//!   helpers (`_workflow.py:486-533`), wired as `auto_complete_abilities`'s
//!   fourth step via the [`BarrierGroupResolver`] trait.
//! - **C27 (this part)**: [`BaseWorkflow`] — the engine struct's
//!   construction half (`add_workflow_comp`/`start_comp`/`end_comp`/the three
//!   edge adders, `_workflow.py:144-291`) with **增量双写** (every call
//!   writes graph + spec + stream registry), plus `validate_schemas`
//!   (`_workflow.py:541-566`) and [`AddWorkflowCompArgs`] (the kwargs).
//! - **C28**: `compile`/`invoke`/`stream` + `WorkflowSessions` — the other
//!   `BaseWorkflow` half.
//! - **C28.5**: [`execute_single_component`] (`_workflow.py:55-140`) — the
//!   single-component runner, plus [`graph_error_to_base`] relocated here from
//!   `workflow/workflow.rs` so both halves share one definition (the dependency
//!   direction stays `workflow → engine`). Its `is_truthy` helper then moved on
//!   to `workflow/base.rs` when the condition components needed it (see there).
//!
//! The C24 rules arrived as free functions over [`WorkflowSpec`] before the
//! struct existed; [`BaseWorkflow::compile`] (C28) will be a thin wrapper
//! around them.
//!
//! # The 8 rules (`_workflow.py:389-433`, design §8.2)
//!
//! All gated on `¬user_provided[node]` (a non-empty user-declared
//! `abilities` list wins):
//!
//! | # | condition | adds | source |
//! |---|---|---|---|
//! | 1 | loop_start ∧ `node ∈ source_stream_map` | `STREAM` | `_complete_loop_node_abilities` |
//! | 2 | loop_start ∧ `node ∈ source_map` | `INVOKE` | 同上 |
//! | 3 | loop_end ∧ `node ∈ target_stream_map` | `COLLECT` | 同上 |
//! | 4 | `node ∈ source_stream_map ∧ node ∈ target_map` | `STREAM` | `_complete_stream_node_abilities` |
//! | 5 | `node ∈ source_stream_map ∧ node ∈ target_stream_map` | `TRANSFORM` | 同上 |
//! | 6 | `node ∈ source_stream_map ∧ node ∉ target_stream_map ∧ node ∉ spec.start_nodes` | `STREAM` | 同上 |
//! | 7 | `node ∈ target_stream_map ∧ node ∈ source_map` | `COLLECT` | 同上 |
//! | 8 | `node ∈ target_map ∧ node ∈ source_map` | `INVOKE` | `_complete_invoke_abilities` |
//!
//! Note rules 4/5 are **not** mutually exclusive (regular in + stream in +
//! stream out → both `STREAM` and `TRANSFORM`); rule 6 is the `elif` arm of
//! rule 5.
//!
//! # Divergences from Python
//!
//! - Rules 1-3 read `getattr(self, '_start_nodes', None)` — the attributes
//!   exist **only on `LoopGroup`** (loop_comp.py:53-54), so they never fire
//!   on a plain `Workflow`. Rust: the [`LoopNodes`] trait with default-empty
//!   accessors, overridden only by the future loop component (C35/C36) —
//!   semantics identical (design §8.2).
//! - Python `user_provided[node]` / `comp_configs[comp_id]` would `KeyError`
//!   on an unregistered loop node; Rust treats a missing entry as
//!   "not user-provided" and skips the append (no-panic rule). Unreachable
//!   for edge nodes — `validate_edge_nodes` runs first.
//! - `EdgeTopology` **copies** the maps (Python aliases the spec dicts);
//!   the rules never mutate edges, so no observable difference.
//! - `sorted(...)` on the missing/registered sets → [`BTreeSet`] iteration;
//!   the reason string mirrors Python's f-string list repr (`['a', 'b']`).

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use indexmap::IndexMap;
use serde_json::{json, Value};

use crate::common::exception::{build_error_full, build_error_with_kv, BaseError, StatusCode};
use crate::graph::executable::Executable;
use crate::graph::io::{CompIOConfig, ComponentAbility, ExceptionConfig, NodeSpec};
use crate::graph::pregel::config::PregelConfig;
use crate::graph::stream_actor::{ActorManager, StreamConsumer, StreamGraph};
use crate::graph::{CompiledGraph, EdgeSource, GraphError, PregelGraph, Router, Vertex};
use crate::session::interaction::InteractiveInput;
use crate::session::internal::{BaseSession, NodeSession, WorkflowSession};
use crate::store::checkpoint::{CheckpointSession, Checkpointer};
use crate::workflow::base::{is_truthy, workflow_drawable_enabled, WorkflowCard};
use crate::workflow::components::ComponentComposable;
use crate::workflow::config::{WorkflowConfig, WorkflowSpec};
use crate::workflow::visualization::{Drawable, ExpandSubgraph};

// ---- execute_single_component (_workflow.py:55-140) ----

/// Python `execute_single_component` (`_workflow.py:55-140`): run **one**
/// component outside any workflow graph — a bare [`Vertex`] over a session
/// created on the spot.
///
/// Sequence (1:1 with Python): a [`WorkflowSession`] keyed by `component_id`
/// → `pre_workflow_execute` → the caller's [`NodeSession`] + user-input seed →
/// `executor.to_executable()` → `Vertex::new` + `init` → the ad-hoc node
/// config → [`PregelConfig`] (the `InnerPregelConfig` shape when the
/// executable is a sub-workflow invoker) → `vertex.call` with the Python
/// `finally` (commit + `get_outputs` + `post_workflow_execute`, whose failure
/// is swallowed) and the `GraphInterrupt` early-return.
///
/// A `GraphInterrupt` returns the first interrupt's value (Python
/// `e.value[0].value`) after the `finally` has run; the interrupt also travels
/// to `post_workflow_execute` as its `exception` argument (Python keeps it in
/// the `except` variable), which is what makes the checkpointer **save** the
/// workflow state instead of clearing it — the single-component twin of the
/// `Workflow::invoke` suspend path. Other graph errors go through
/// [`graph_error_to_base`] — the same workflow-boundary mapping the
/// [`Workflow`](crate::workflow::workflow::Workflow) facade uses.
///
/// # Divergences from Python
///
/// - **The node config is a [`NodeSpec`], attached via
///   [`Vertex::set_node_config`]** (Python assigns `vertex._node_config` a
///   duck-typed `SimpleNodeConfig`). Python's object is *partial*: it has
///   `io_configs` / `abilities` / `max_retries` and nothing else, so its
///   `timeout` falls back to the `getattr(..., -1.0)` default (Rust spells
///   that `-1.0` explicitly), and a stream path would raise `AttributeError`
///   on the missing `stream_io_configs`/`exception_config` (Rust: `None`).
///   Unreachable here — the helper pins `abilities = [INVOKE]`.
/// - **`type(executor).__name__`** (the node type the [`NodeSession`]
///   records) becomes `executable.class_name()`: the component half
///   ([`ComponentComposable`]) has no class-name probe, and for
///   self-executable components the two are the same string.
/// - **The session argument is `Arc<dyn BaseSession>`**, not Python's
///   duck-typed carrier `Session` (`session/workflow.py:9`) — the port has no
///   carrier type (see `workflow/workflow.rs`'s divergences); only
///   `session_id()` is read.
/// - **Input seeding is map-typed**: Python's `commit_user_inputs(inputs)`
///   accepts any payload and stores a non-dict verbatim; the Rust state
///   surface takes a `Map`, so a non-object `inputs` skips the seed. Every
///   in-repo caller passes an object.
/// - Python's `hasattr(executable, "graph_invoker")` probe has no Rust
///   analogue (the trait always provides it) — called unconditionally, same
///   choice as [`Vertex::init`]'s `set_mix` note.
pub async fn execute_single_component(
    component_id: &str,
    session: Arc<dyn BaseSession>,
    executor: &dyn ComponentComposable,
    inputs: Value,
    inputs_schema: Option<Value>,
    outputs_schema: Option<Value>,
    context: Option<Value>,
) -> Result<Value, BaseError> {
    // 1. WorkflowSession(workflow_id=component_id, parent=None,
    //    session_id=session.get_session_id())
    let parent_session_id = session.session_id().to_string();
    let workflow_session = Arc::new(WorkflowSession::new(
        Some(component_id),
        None,
        Some(&parent_session_id),
        None,
        None,
    ));
    // Python's `isinstance(inputs, InteractiveInput)` discriminator; the Rust
    // `Option<&Value>` hook parameter encodes the same branch (see
    // `Checkpointer::pre_workflow_execute`).
    let interactive = InteractiveInput::is_serialized_shape(&inputs);
    if let Some(checkpointer) = workflow_session.checkpointer().cloned() {
        checkpointer.pre_workflow_execute(
            workflow_session.as_ref(),
            if interactive { Some(&inputs) } else { None },
        )?;
    }

    // 2. NodeSession(workflow_session, component_id, type(executor).__name__)
    let executable = executor.to_executable();
    let node_session = Arc::new(NodeSession::with_type(
        workflow_session.clone(),
        component_id,
        executable.class_name(),
    ));
    if !interactive {
        if let Value::Object(map) = &inputs {
            node_session.state().commit_user_inputs(map.clone());
        }
    }

    // 3. Vertex(component_id, executable) + 4. vertex.init(node_session,
    //    context) — a `False` init mirrors Python's `init` returning False
    //    (`executable is None`, unrepresentable here) without aborting.
    let vertex = Vertex::new(component_id, executable.clone());
    // No actor manager: the node config below pins `abilities = [INVOKE]`, so
    // this vertex never reaches a stream path (see the divergences above).
    vertex.init(node_session.clone(), context, None);

    // 5. The ad-hoc node config (`SimpleNodeConfig`).
    vertex.set_node_config(NodeSpec {
        io_configs: Some(CompIOConfig {
            inputs_schema,
            outputs_schema,
        }),
        abilities: vec![ComponentAbility::Invoke],
        max_retries: 0,
        timeout: -1.0,
        ..NodeSpec::default()
    });

    // 7. PregelConfig — `InnerPregelConfig` (with `parent_ns`) for a
    //    sub-workflow invoker.
    let config = PregelConfig {
        session_id: Some(workflow_session.session_id().to_string()),
        ns: Some(component_id.to_string()),
        recursion_limit: Some(100),
        parent_ns: executable.graph_invoker().then(|| component_id.to_string()),
    };
    let config = serde_json::to_value(&config).map_err(|e| {
        build_error_with_kv(
            StatusCode::WorkflowInnerOrchestrationError,
            "",
            &[("reason", json!(e.to_string()))],
        )
    })?;

    // 8. Execute the component. `except GraphInterrupt as e: exception = e;
    //    return e.value[0].value` — the handler keeps the exception so the
    //    `finally` passes it to `post_workflow_execute` as `exception`
    //    (`inmemory.py:83-89` saves the checkpoint for a *non-None* exception),
    //    then returns the first interrupt's value. `finally` still runs first
    //    (Python's `finally` precedes the `except`'s `return`), and the `Err`
    //    below is never propagated — the early return wins, exactly as the
    //    handler's `return` wins over the re-raised exception in Python.
    let mut interrupt_value: Option<Value> = None;
    let outcome: Result<(), BaseError> = match vertex.call(Some(config)).await {
        Ok(()) => Ok(()),
        Err(GraphError::Interrupt(interrupts)) => {
            interrupt_value = Some(
                interrupts
                    .first()
                    .map(|i| i.0.clone())
                    .unwrap_or(Value::Null),
            );
            Err(graph_error_to_base(GraphError::Interrupt(interrupts)))
        }
        Err(e) => Err(graph_error_to_base(e)),
    };

    // 9. node_session.state().commit()
    node_session.state().commit();
    // 10. result = state().get_outputs(component_id); `result if result else
    //     {}` is Python truthiness, not a null check.
    let result = match node_session.state().get_outputs(Some(component_id)) {
        Some(value) if is_truthy(&value) => value,
        _ => json!({}),
    };
    // post_workflow_execute: Python wraps it in `try/except Exception: pass`.
    if let Some(checkpointer) = workflow_session.checkpointer().cloned() {
        let _ = checkpointer.post_workflow_execute(
            workflow_session.as_ref(),
            Some(&result),
            outcome.as_ref().err(),
        );
    }

    if let Some(value) = interrupt_value {
        return Ok(value);
    }
    outcome?;
    // return result.get(component_id)
    Ok(result.get(component_id).cloned().unwrap_or(Value::Null))
}

/// [`GraphError`] → [`BaseError`] for the workflow boundary. The graph's own
/// failures (`Execution`) pass through untouched — Python propagates the
/// original exception; the control-flow variants (interrupt / cancel /
/// recursion budget) have no Python exception twin to re-raise, so they map
/// to `WORKFLOW_INNER_ORCHESTRATION_ERROR` (and the recursion budget to
/// `WORKFLOW_EXECUTION_ERROR`, mirroring `_execute_with_timeout`'s
/// `RecursionError` arm).
///
/// Shared by the [`Workflow`](crate::workflow::workflow::Workflow) facade and
/// [`execute_single_component`]; lives in the `_workflow.py` port so both read
/// the graph error through one mapping.
pub(crate) fn graph_error_to_base(e: GraphError) -> BaseError {
    match e {
        GraphError::Execution(inner) => inner,
        GraphError::RecursionLimit { current, max } => build_error_with_kv(
            StatusCode::WorkflowExecutionError,
            "",
            &[(
                "reason",
                json!(format!(
                    "Recursion limit of {max} reached at step {current}"
                )),
            )],
        ),
        other => build_error_with_kv(
            StatusCode::WorkflowInnerOrchestrationError,
            "",
            &[("reason", json!(other.to_string()))],
        ),
    }
}

// ---- ConnectionType (_workflow.py:138) ----

/// Type of workflow connection (Python `ConnectionType`); the `.value`
/// strings appear in the DFX error details.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectionType {
    /// Regular data edge (`"connection"`).
    Connection,
    /// Streaming data edge (`"stream_connection"`).
    StreamConnection,
}

impl ConnectionType {
    /// Python `.value`.
    pub fn value(&self) -> &'static str {
        match self {
            ConnectionType::Connection => "connection",
            ConnectionType::StreamConnection => "stream_connection",
        }
    }
}

// ---- EdgeTopology (_workflow.py:37-45) ----

/// Edge topology context for ability inference (Python `EdgeTopology`
/// dataclass). Maps are insertion-ordered (`IndexMap`) — Python dicts are.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EdgeTopology {
    /// `spec.edges` as-is (source → [targets]).
    pub source_map: IndexMap<String, Vec<String>>,
    /// `spec.edges` reversed (target → [sources]).
    pub target_map: IndexMap<String, Vec<String>>,
    /// `spec.stream_edges` as-is.
    pub source_stream_map: IndexMap<String, Vec<String>>,
    /// `spec.stream_edges` reversed.
    pub target_stream_map: IndexMap<String, Vec<String>>,
}

impl EdgeTopology {
    /// Python `all_edge_nodes` — every node referenced in either edge kind.
    /// A [`BTreeSet`]: Python only consumes it through `sorted(...)` (the DFX
    /// message), and sorted iteration keeps the message deterministic.
    pub fn all_edge_nodes(&self) -> BTreeSet<String> {
        let mut nodes = BTreeSet::new();
        for key in self
            .source_map
            .keys()
            .chain(self.target_map.keys())
            .chain(self.source_stream_map.keys())
            .chain(self.target_stream_map.keys())
        {
            nodes.insert(key.clone());
        }
        nodes
    }
}

// ---- LoopNodes (design §8.2 — rules 1-3's hidden semantics) ----

/// The loop-node accessors rules 1-3 read (Python
/// `getattr(self, '_start_nodes', None) or []` — attributes that exist only
/// on `LoopGroup`, loop_comp.py:53-54, so the rules never fire on a plain
/// `Workflow`). Default-empty reproduces that exactly; the loop component
/// (C35/C36) overrides.
pub trait LoopNodes {
    /// Python `LoopGroup._start_nodes`.
    fn loop_start_nodes(&self) -> &[String] {
        &[]
    }
    /// Python `LoopGroup._end_nodes`.
    fn loop_end_nodes(&self) -> &[String] {
        &[]
    }
}

/// Plain-workflow accessor set — rules 1-3 never fire (the trait defaults).
pub struct NoLoopNodes;

impl LoopNodes for NoLoopNodes {}

// ---- build_edge_topology (_workflow.py:347-355) ----

/// Python `_build_edge_topology`: snapshot both edge maps plus their
/// source→target inversions.
pub fn build_edge_topology(spec: &WorkflowSpec) -> EdgeTopology {
    EdgeTopology {
        source_map: spec.edges.clone(),
        target_map: source_to_target_map(&spec.edges),
        source_stream_map: spec.stream_edges.clone(),
        target_stream_map: source_to_target_map(&spec.stream_edges),
    }
}

/// Python `_source_to_target_map` (_workflow.py:477-484): reverse a
/// source→targets map, appending each source under every target in
/// iteration order (duplicates preserved — Python appends unconditionally).
pub fn source_to_target_map(
    source_map: &IndexMap<String, Vec<String>>,
) -> IndexMap<String, Vec<String>> {
    let mut target_map: IndexMap<String, Vec<String>> = IndexMap::new();
    for (source, targets) in source_map {
        for target in targets {
            target_map
                .entry(target.clone())
                .or_default()
                .push(source.clone());
        }
    }
    target_map
}

// ---- validate_edge_nodes (_workflow.py:357-370, DFX) ----

/// Python `_validate_edge_nodes`: every node referenced in edges must be
/// registered in `comp_configs` (via `add_workflow_comp`/`set_start_comp`/
/// `set_end_comp`), else a `WORKFLOW_COMPILE_ERROR` carrying the missing ids
/// (sorted), the registered ids (sorted) and the offending edge lines.
pub fn validate_edge_nodes(spec: &WorkflowSpec, topo: &EdgeTopology) -> Result<(), BaseError> {
    let registered: BTreeSet<String> = spec.comp_configs.keys().cloned().collect();
    let all_edge_nodes = topo.all_edge_nodes();
    let missing: Vec<String> = all_edge_nodes.difference(&registered).cloned().collect();
    if missing.is_empty() {
        return Ok(());
    }

    let edge_details = collect_problematic_edges(topo, &missing);
    // Python f-string list reprs, mirrored for cross-checkable messages.
    let registered_list: Vec<String> = registered.into_iter().collect();
    let reason = format!(
        "Component ID mismatch: nodes {} are referenced in edges \
         but not registered via add_workflow_comp/set_start_comp/set_end_comp.\n\
         Registered components: {}\n\
         Problematic edges:\n{}",
        py_list(&missing),
        py_list(&registered_list),
        edge_details.join("\n")
    );
    // Python: build_error(StatusCode.WORKFLOW_COMPILE_ERROR, reason=...) —
    // no `workflow` kwarg, so the template renders `workflow=<missing:workflow>`
    // on both ends.
    Err(build_error_with_kv(
        StatusCode::WorkflowCompileError,
        "",
        &[("reason", json!(reason))],
    ))
}

/// Python `_collect_problematic_edges` (_workflow.py:372-382): one line per
/// edge that references a missing node, connections before stream
/// connections, insertion order within each.
fn collect_problematic_edges(topo: &EdgeTopology, missing: &[String]) -> Vec<String> {
    let mut edge_details = Vec::new();
    for (connection_type, edge_map) in [
        (ConnectionType::Connection, &topo.source_map),
        (ConnectionType::StreamConnection, &topo.source_stream_map),
    ] {
        for (src, targets) in edge_map {
            for tgt in targets {
                if missing.contains(src) || missing.contains(tgt) {
                    edge_details.push(format!(
                        "  - {}: '{}' -> '{}'",
                        connection_type.value(),
                        src,
                        tgt
                    ));
                }
            }
        }
    }
    edge_details
}

/// Python list-repr formatting (`['a', 'b']`) for the DFX message.
fn py_list(items: &[String]) -> String {
    let quoted: Vec<String> = items.iter().map(|s| format!("'{s}'")).collect();
    format!("[{}]", quoted.join(", "))
}

// ---- user_provided + the 8 rules (_workflow.py:384-439) ----

/// Python `_get_user_provided_abilities`: which components declare a
/// non-empty `abilities` list (user-provided configs win over inference).
pub fn get_user_provided_abilities(spec: &WorkflowSpec) -> IndexMap<String, bool> {
    spec.comp_configs
        .iter()
        .map(|(comp_id, conf)| (comp_id.clone(), !conf.abilities.is_empty()))
        .collect()
}

/// Python `_complete_loop_node_abilities` (rules 1-3). Fires only through
/// [`LoopNodes`] overrides — see the trait docs.
pub fn complete_loop_node_abilities(
    spec: &mut WorkflowSpec,
    topo: &EdgeTopology,
    user_provided: &IndexMap<String, bool>,
    loop_nodes: &dyn LoopNodes,
) {
    for node in loop_nodes.loop_start_nodes() {
        if user_provided.get(node).copied().unwrap_or(false) {
            continue;
        }
        if topo.source_stream_map.contains_key(node) {
            add_ability_to_node(spec, node, ComponentAbility::Stream);
        }
        if topo.source_map.contains_key(node) {
            add_ability_to_node(spec, node, ComponentAbility::Invoke);
        }
    }
    for node in loop_nodes.loop_end_nodes() {
        if user_provided.get(node).copied().unwrap_or(false) {
            continue;
        }
        if topo.target_stream_map.contains_key(node) {
            add_ability_to_node(spec, node, ComponentAbility::Collect);
        }
    }
}

/// Python `_complete_stream_node_abilities` (rules 4-7): nodes on streaming
/// edges gain `STREAM`/`TRANSFORM` (out) or `COLLECT` (in).
pub fn complete_stream_node_abilities(
    spec: &mut WorkflowSpec,
    topo: &EdgeTopology,
    user_provided: &IndexMap<String, bool>,
) {
    // Nodes that output stream.
    for node in topo.source_stream_map.keys() {
        if user_provided.get(node).copied().unwrap_or(false) {
            continue;
        }
        // Rule 4: regular input + streaming output → STREAM.
        if topo.target_map.contains_key(node) {
            add_ability_to_node(spec, node, ComponentAbility::Stream);
        }
        // Rule 5: streaming input + streaming output → TRANSFORM;
        // rule 6 (the elif): stream out, neither stream in nor a start node
        // ("when branch target node with stream edge") → STREAM.
        if topo.target_stream_map.contains_key(node) {
            add_ability_to_node(spec, node, ComponentAbility::Transform);
        } else if !spec.start_nodes.iter().any(|n| n == node) {
            add_ability_to_node(spec, node, ComponentAbility::Stream);
        }
    }
    // Nodes that receive stream.
    for node in topo.target_stream_map.keys() {
        if user_provided.get(node).copied().unwrap_or(false) {
            continue;
        }
        // Rule 7: streaming input + regular output → COLLECT.
        if topo.source_map.contains_key(node) {
            add_ability_to_node(spec, node, ComponentAbility::Collect);
        }
    }
}

/// Python `_complete_invoke_abilities` (rule 8): nodes with both a regular
/// input and a regular output gain `INVOKE`.
pub fn complete_invoke_abilities(
    spec: &mut WorkflowSpec,
    topo: &EdgeTopology,
    user_provided: &IndexMap<String, bool>,
) {
    for node in topo.target_map.keys() {
        if !user_provided.get(node).copied().unwrap_or(false) && topo.source_map.contains_key(node)
        {
            add_ability_to_node(spec, node, ComponentAbility::Invoke);
        }
    }
}

/// Python `_add_ability_to_node` (_workflow.py:435-439): idempotent append —
/// skipped when the ability is already declared.
pub fn add_ability_to_node(spec: &mut WorkflowSpec, comp_id: &str, ability: ComponentAbility) {
    if let Some(conf) = spec.comp_configs.get_mut(comp_id) {
        if !conf.abilities.contains(&ability) {
            conf.abilities.push(ability);
        }
    }
}

// ---- BarrierGroupResolver (Python's duck-typed graph probe, _workflow.py:451) ----

/// The CNF reduction `_complete_stream_source_groups` asks the graph for.
///
/// Python: `resolver = getattr(self._graph, "_resolve_barrier_groups", None)`
/// — a duck-typed probe; a graph without the method skips the reduction and
/// every producer stays a singleton group. Rust: this trait with the
/// **identity default** reproduces "no reduction"; [`PregelGraph`] delegates
/// to its C21 inherent method (workflow → graph is the allowed direction).
pub trait BarrierGroupResolver {
    /// Python `_resolve_barrier_groups(target_id, groups)`.
    fn resolve_barrier_groups(
        &self,
        _target_id: &str,
        source_list: Vec<HashSet<String>>,
    ) -> Vec<HashSet<String>> {
        source_list
    }
}

/// The identity default, as a concrete type (plain workflows / tests).
pub struct IdentityResolver;

impl BarrierGroupResolver for IdentityResolver {}

impl BarrierGroupResolver for PregelGraph {
    fn resolve_barrier_groups(
        &self,
        target_id: &str,
        source_list: Vec<HashSet<String>>,
    ) -> Vec<HashSet<String>> {
        // Inherent C21 method — the disambiguation idiom.
        PregelGraph::resolve_barrier_groups(self, target_id, source_list)
    }
}

// ---- complete_stream_source_groups (_workflow.py:445-475) ----

/// Python `_complete_stream_source_groups` — **★ 漏掉就流式挂死** (skip it and
/// every streaming consumer deadlocks waiting for its declared sources).
///
/// Builds `spec.stream_source_groups` aligned with the Pregel barrier groups:
/// per consumer, the singleton producer groups go through the CNF reduction,
/// then each reduced group expands to `"{producer_id}-{ability}"` keys for
/// the producer's `STREAM`/`TRANSFORM` abilities — a singleton group emits
/// **one group per ability**, a multi-producer group merges all keys into
/// **one sorted group** (Python `sorted(...)`, keeping consumers
/// order-insensitive within the group).
pub fn complete_stream_source_groups(
    spec: &mut WorkflowSpec,
    topo: &EdgeTopology,
    resolver: &dyn BarrierGroupResolver,
) {
    let mut source_groups: IndexMap<String, Vec<Vec<String>>> = IndexMap::new();
    for (consumer_id, producer_ids) in &topo.target_stream_map {
        // groups = [{producer_id} for producer_id in producer_ids]
        let groups: Vec<HashSet<String>> = producer_ids
            .iter()
            .map(|p| HashSet::from([p.clone()]))
            .collect();
        let groups = resolver.resolve_barrier_groups(consumer_id, groups);

        let mut stream_groups: Vec<Vec<String>> = Vec::new();
        for group in groups {
            if group.len() == 1 {
                // Singleton group: each matching ability is its own group.
                if let Some(producer_id) = group.iter().next() {
                    if let Some(conf) = spec.comp_configs.get(producer_id) {
                        for ability in &conf.abilities {
                            if matches!(
                                ability,
                                ComponentAbility::Stream | ComponentAbility::Transform
                            ) {
                                stream_groups.push(vec![format!(
                                    "{}-{}",
                                    producer_id,
                                    ability.name()
                                )]);
                            }
                        }
                    }
                }
                continue;
            }
            // Multi-producer group: all keys merge into one sorted group.
            let mut stream_group: Vec<String> = Vec::new();
            for producer_id in &group {
                if let Some(conf) = spec.comp_configs.get(producer_id) {
                    for ability in &conf.abilities {
                        if matches!(
                            ability,
                            ComponentAbility::Stream | ComponentAbility::Transform
                        ) {
                            stream_group.push(format!("{}-{}", producer_id, ability.name()));
                        }
                    }
                }
            }
            if !stream_group.is_empty() {
                stream_group.sort();
                stream_groups.push(stream_group);
            }
        }

        if !stream_groups.is_empty() {
            source_groups.insert(consumer_id.clone(), stream_groups);
        }
    }
    spec.stream_source_groups = source_groups;
}

// ---- id / ability / edge validation (_workflow.py:486-533) ----

/// Python `_validate_comp_id` (_workflow.py:486-500): non-empty, ≤100 chars,
/// `^[A-Za-z0-9_-]+$`.
///
/// Divergences: the `isinstance(str)` branch is unreachable over `&str` and
/// is dropped; the regex is hand-rolled (pest arrives with C29's expression
/// grammar — a character class does not need it).
pub fn validate_comp_id(comp_id: &str, card: &WorkflowCard) -> Result<(), BaseError> {
    let invalid = |reason: &str| {
        build_error_with_kv(
            StatusCode::WorkflowComponentIdInvalid,
            "",
            &[
                ("comp_id", json!(comp_id)),
                ("reason", json!(reason)),
                ("workflow", json!(card.to_str())),
            ],
        )
    };
    if comp_id.is_empty() {
        // Python: `not comp_id` catches None and "" — one reason string.
        return Err(invalid("is None or empty"));
    }
    if comp_id.len() > 100 {
        return Err(invalid("length must not between [1, 100]"));
    }
    if !comp_id
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return Err(invalid(
            "only support letters (a–z, A–Z), digits (0–9), underscores (_) or hyphens (-)",
        ));
    }
    Ok(())
}

/// Python `_validate_comp_ability` (_workflow.py:502-515): `TRANSFORM`/
/// `COLLECT` components must set `wait_for_all`.
///
/// Python normalizes `wait_for_all` to `True` on first sight, so only an
/// **explicit `Some(false)`** errors; `None` passes. The error template has
/// an `ability={ability}` placeholder the Python call site never passes —
/// it renders `ability=<missing:ability>` on both ends (upstream quirk,
/// preserved).
pub fn validate_comp_ability(
    comp_id: &str,
    abilities: Option<&[ComponentAbility]>,
    wait_for_all: Option<bool>,
    card: &WorkflowCard,
) -> Result<(), BaseError> {
    let Some(abilities) = abilities else {
        return Ok(());
    };
    for ability in abilities {
        if matches!(
            ability,
            ComponentAbility::Transform | ComponentAbility::Collect
        ) {
            // Python sets wait_for_all = True when None — later iterations
            // see True, so `None` never errors.
            if wait_for_all == Some(false) {
                return Err(build_error_with_kv(
                    StatusCode::WorkflowComponentAbilityInvalid,
                    "",
                    &[
                        ("comp_id", json!(comp_id)),
                        (
                            "reason",
                            json!("stream components (TRANSFORM/COLLECT) must set 'wait_for_all' to True"),
                        ),
                        ("workflow", json!(card.to_str())),
                    ],
                ));
            }
        }
    }
    Ok(())
}

/// Python `_validate_edge` (_workflow.py:517-533): the source side must be a
/// non-empty id or a list of non-empty ids. `error_code` is the caller's
/// (`add_connection` vs `add_stream_connection`).
///
/// Divergences: the two `isinstance` branches are unreachable over the typed
/// [`EdgeSource`] and dropped; the empty-element reason keeps Python's
/// **literal `{idx}`** (the upstream string is not an f-string — quirk
/// preserved); the `src_comp_id`/`target_comp_id` kwargs exist but the
/// `WORKFLOW_EDGE_INVALID` template reads `{src_cmp_id}`/`{target_cmp_id}`,
/// so both ends render `<missing:src_cmp_id>` (same class of quirk).
pub fn validate_edge(
    src_comp_id: &EdgeSource,
    target_comp_id: &str,
    error_code: StatusCode,
    card: &WorkflowCard,
) -> Result<(), BaseError> {
    let src_json = match src_comp_id {
        EdgeSource::Single(s) => json!(s),
        EdgeSource::Many(v) => json!(v),
    };
    let build = |reason: &str| {
        build_error_with_kv(
            error_code,
            "",
            &[
                ("src_comp_id", src_json.clone()),
                ("target_comp_id", json!(target_comp_id)),
                ("reason", json!(reason)),
                ("workflow", json!(card.to_str())),
            ],
        )
    };
    // Python `if not src_comp_id` — falsy "" and falsy [] share one branch.
    let empty = match src_comp_id {
        EdgeSource::Single(s) => s.is_empty(),
        EdgeSource::Many(v) => v.is_empty(),
    };
    if empty {
        return Err(build("src_comp_id cannot be empty or None"));
    }
    if let EdgeSource::Many(list) = src_comp_id {
        for comp_id in list {
            if comp_id.is_empty() {
                return Err(build(
                    "src_comp_id list contains empty or None value at index {idx}",
                ));
            }
        }
    }
    Ok(())
}

// ---- auto_complete_abilities (_workflow.py:337-345) ----

/// Python `auto_complete_abilities`: the DFX validation + the 8 inference
/// rules + the stream-source-group construction, in Python's order
/// (loop → stream → invoke → source groups). `graph` is the CNF resolver
/// probe (`getattr(self._graph, "_resolve_barrier_groups", None)`).
pub fn auto_complete_abilities(
    spec: &mut WorkflowSpec,
    loop_nodes: &dyn LoopNodes,
    graph: &dyn BarrierGroupResolver,
) -> Result<(), BaseError> {
    let topo = build_edge_topology(spec);
    validate_edge_nodes(spec, &topo)?;
    let user_provided = get_user_provided_abilities(spec);
    complete_loop_node_abilities(spec, &topo, &user_provided, loop_nodes);
    complete_stream_node_abilities(spec, &topo, &user_provided);
    complete_invoke_abilities(spec, &topo, &user_provided);
    // ★ 漏掉就流式挂死.
    complete_stream_source_groups(spec, &topo, graph);
    Ok(())
}

// ---- validate_schemas (_workflow.py:541-566) ----

/// Python `flatten_dict` (common/utils/dict_utils.py:39) reduced to its keys:
/// walk nested dicts/lists to the leaves, key = dotted path with `[idx]`
/// segments appended directly (`format_path`, dict_utils.py:14-27). Ordered
/// (`Vec`, not a set): the duplicate-key check reports the **first** colliding
/// key in walk order, which is Python's dict-iteration order. Private — the
/// schema validation below is the only consumer.
fn flatten_schema(value: &Value) -> Vec<String> {
    fn walk(value: &Value, path: &mut String, out: &mut Vec<String>) {
        match value {
            Value::Object(map) => {
                for (k, v) in map {
                    let saved = path.len();
                    if path.is_empty() {
                        path.push_str(k);
                    } else {
                        path.push('.');
                        path.push_str(k);
                    }
                    walk(v, path, out);
                    path.truncate(saved);
                }
            }
            Value::Array(items) => {
                for (i, v) in items.iter().enumerate() {
                    let saved = path.len();
                    let seg = format!("[{i}]");
                    path.push_str(&seg); // "[i]" never takes a dot separator
                    walk(v, path, out);
                    path.truncate(saved);
                }
            }
            _ => out.push(path.clone()),
        }
    }
    let mut out = Vec::new();
    let mut path = String::new();
    walk(value, &mut path, &mut out);
    out
}

/// Python `_validate_schemas` (_workflow.py:541-566): the batch and stream
/// input schemas must not share a flattened key (same for the output pair).
/// The check only runs when **both** sides are dicts (`isinstance(..., dict)`)
/// — a non-object [`Value`] (or `None`) skips it, exactly like Python's
/// non-dict `Transformer` instance.
///
/// Quirk preserved: the input-side error carries `comp_id` + `reason` +
/// `workflow`, the output-side error carries **only `reason`** (upstream
/// forgot the kwargs — both ends render the same message).
pub fn validate_schemas(
    comp_id: &str,
    inputs_schema: Option<&Value>,
    outputs_schema: Option<&Value>,
    stream_inputs_schema: Option<&Value>,
    stream_outputs_schema: Option<&Value>,
    card: &WorkflowCard,
) -> Result<(), BaseError> {
    if let (Some(Value::Object(_)), Some(Value::Object(_))) = (inputs_schema, stream_inputs_schema)
    {
        let flat_inputs = flatten_schema(inputs_schema.unwrap());
        let flat_stream = flatten_schema(stream_inputs_schema.unwrap());
        for key in &flat_inputs {
            if flat_stream.contains(key) {
                return Err(build_error_with_kv(
                    StatusCode::WorkflowComponentSchemaInvalid,
                    "",
                    &[
                        ("comp_id", json!(comp_id)),
                        (
                            "reason",
                            json!(format!(
                                "duplicate key both exist in inputs_schema with stream_inputs_schema, key={key}"
                            )),
                        ),
                        ("workflow", json!(card.to_str())),
                    ],
                ));
            }
        }
    }
    if let (Some(Value::Object(_)), Some(Value::Object(_))) =
        (outputs_schema, stream_outputs_schema)
    {
        let flat_outputs = flatten_schema(outputs_schema.unwrap());
        let flat_stream = flatten_schema(stream_outputs_schema.unwrap());
        for key in &flat_outputs {
            if flat_stream.contains(key) {
                // Upstream omits comp_id/workflow here (only `reason`).
                return Err(build_error_with_kv(
                    StatusCode::WorkflowComponentSchemaInvalid,
                    "",
                    &[(
                        "reason",
                        json!(format!(
                            "duplicate key both exist in outputs_schema with stream_outputs_schema, key={key}"
                        )),
                    )],
                ));
            }
        }
    }
    Ok(())
}

// ---- BaseWorkflow (_workflow.py:144-291) — construction half (C27) ----

/// The kwargs of Python `add_workflow_comp` (_workflow.py:169-178) as one
/// struct: 12 optional knobs would be unreadable positionally, and the facade
/// (`Workflow::set_start_comp`/`set_end_comp`) fills only a few each. Defaults
/// are Python's: `wait_for_all=None`, schemas `None`, `comp_ability=None`,
/// `max_retries=0`, `timeout=-1.0`, `exception_config=None`, `name=None`.
#[derive(Clone, Debug)]
pub struct AddWorkflowCompArgs {
    pub wait_for_all: Option<bool>,
    pub inputs_schema: Option<Value>,
    pub outputs_schema: Option<Value>,
    pub stream_inputs_schema: Option<Value>,
    pub stream_outputs_schema: Option<Value>,
    pub comp_ability: Option<Vec<ComponentAbility>>,
    pub max_retries: i32,
    pub timeout: f64,
    pub exception_config: Option<ExceptionConfig>,
    pub name: Option<String>,
}

impl Default for AddWorkflowCompArgs {
    fn default() -> Self {
        Self {
            wait_for_all: None,
            inputs_schema: None,
            outputs_schema: None,
            stream_inputs_schema: None,
            stream_outputs_schema: None,
            comp_ability: None,
            max_retries: 0,
            timeout: -1.0,
            exception_config: None,
            name: None,
        }
    }
}

/// The workflow engine state (Python `BaseWorkflow`, _workflow.py:144): the
/// graph + the config/spec + the stream-actor registry, mutated
/// **incrementally** — every construction call dual-writes the graph and the
/// spec (and the stream registry for stream edges).
///
/// C27 covers the construction half (`add_workflow_comp`/`start_comp`/
/// `end_comp`/the three edge adders); `compile`/`invoke`/`stream` land with
/// C28. Python fields NOT ported yet:
/// - `_session` (`ProxySession`) — **not ported, by design**: Python creates
///   the proxy at construction and fills it in `compile`
///   (`_workflow.py:151,306`) so a router registered before the first run can
///   still read the session later. Rust cannot hand out an `Arc<dyn
///   BaseSession>` before the compile, so the session goes **straight to the
///   registered routers at compile time** instead
///   ([`PregelGraph::compile`](crate::graph::PregelGraph) →
///   [`Selector::set_session`](crate::graph::pregel::router::Selector::set_session);
///   timing divergence documented there). No proxy type, no `None`-stub hole.
/// - `_workflow_spec` — Python aliases `config.spec` by reference; Rust
///   reaches it through [`BaseWorkflow::spec_mut`] (`None` spec → an empty
///   spec is created — Python would crash on `None[comp_id]`; no-panic
///   divergence).
///
/// `_drawable` (C37) is the shadow graph: every construction call below
/// dual-writes it too — same "增量双写" discipline as the spec — but only when
/// `WORKFLOW_DRAWABLE` was set when this engine was built.
pub struct BaseWorkflow {
    graph: PregelGraph,
    workflow_config: WorkflowConfig,
    stream_actor: StreamGraph,
    /// Python `self._drawable` (`_workflow.py:152-156`) — `None` unless
    /// [`workflow_drawable_enabled`] held at construction. Held by value, like
    /// Python's plain attribute: [`Drawable`] mutates through its own interior
    /// lock, so `&Drawable` is all any hook needs. A [`LoopGroup`] cannot lend
    /// that reference past the mutex it keeps this engine behind, so it hands
    /// out a [`DrawableGraph`] snapshot instead
    /// ([`LoopGroup::drawable_graph`]).
    ///
    /// [`DrawableGraph`]: crate::workflow::visualization::DrawableGraph
    /// [`LoopGroup`]: crate::workflow::components::flow::r#loop::loop_comp::LoopGroup
    /// [`LoopGroup::drawable_graph`]: crate::workflow::components::flow::r#loop::loop_comp::LoopGroup::drawable_graph
    drawable: Option<Drawable>,
}

impl BaseWorkflow {
    /// Python `BaseWorkflow(workflow_config, new_graph)` — the graph is
    /// concrete [`PregelGraph`]: it is the ABC's only implementation
    /// upstream, and the component seam stays the [`crate::graph::Graph`]
    /// trait (`add_component` receives `&mut dyn Graph`).
    ///
    /// The `WORKFLOW_DRAWABLE` gate is read **here, once** (`_workflow.py:153-156`)
    /// — a later env flip does not grow a shadow graph on a built engine, and
    /// an engine built while the gate was on keeps drawing.
    pub fn new(workflow_config: WorkflowConfig, graph: PregelGraph) -> Self {
        Self {
            graph,
            workflow_config,
            stream_actor: StreamGraph::new(),
            drawable: workflow_drawable_enabled().then(Drawable::new),
        }
    }

    /// Python `config()`.
    pub fn config(&self) -> &WorkflowConfig {
        &self.workflow_config
    }

    /// Python `stream_actor()`.
    pub fn stream_actor(&self) -> &StreamGraph {
        &self.stream_actor
    }

    /// Python `drawable` (`_workflow.py:313-315`) — the shadow graph, `None`
    /// when the engine was built with `WORKFLOW_DRAWABLE` off.
    pub fn drawable(&self) -> Option<&Drawable> {
        self.drawable.as_ref()
    }

    /// Python `to_mermaid` (`_workflow.py:317-321`): render the shadow graph,
    /// or the empty string when the gate was off at construction.
    ///
    /// The empty-string arm short-circuits **before** any validation — upstream
    /// returns `""` for `expand_subgraph=-1` too, whereas the gate-on path
    /// raises (`mermaid.rs`, divergence 5). The `str | bytes` union of Python's
    /// `draw` is split at [`Workflow::draw`], which is the only caller.
    pub fn to_mermaid(
        &self,
        title: &str,
        expand_subgraph: ExpandSubgraph,
        enable_animation: bool,
    ) -> Result<String, BaseError> {
        match self.drawable.as_ref() {
            Some(drawable) => drawable.to_mermaid(title, expand_subgraph, enable_animation),
            None => Ok(String::new()),
        }
    }

    /// The graph (Python's private `_graph`, lent for inspection; mutation
    /// goes through the construction methods).
    pub fn graph(&self) -> &PregelGraph {
        &self.graph
    }

    /// Python `reset` (`_workflow.py:333-334`) — `await self._graph.reset()`
    /// (the workflow facade's `finally`, workflow.py:588). Rust's graph reset
    /// is synchronous: it re-arms the per-node stream-done pairs and zeroes the
    /// call counters, so there is no cancellation to await.
    pub fn reset(&self) {
        self.graph.reset();
    }

    /// `self._workflow_spec` — the spec inside the config, created empty on
    /// first write (see the struct docs for the divergence).
    fn spec_mut(&mut self) -> &mut WorkflowSpec {
        self.workflow_config
            .spec
            .get_or_insert_with(WorkflowSpec::default)
    }

    /// Python `add_workflow_comp` (_workflow.py:164-198): validate → write
    /// the `NodeSpec` into the spec → register into the graph via
    /// `add_component`. **增量双写**: spec and graph are both written; a
    /// failing `add_component` leaves the spec entry in place (Python's
    /// order — the spec write happens first).
    pub fn add_workflow_comp(
        &mut self,
        comp_id: &str,
        workflow_comp: &dyn ComponentComposable,
        args: AddWorkflowCompArgs,
    ) -> Result<(), BaseError> {
        let card = self.workflow_config.card.clone();
        validate_comp_id(comp_id, &card)?;
        validate_schemas(
            comp_id,
            args.inputs_schema.as_ref(),
            args.outputs_schema.as_ref(),
            args.stream_inputs_schema.as_ref(),
            args.stream_outputs_schema.as_ref(),
            &card,
        )?;
        validate_comp_ability(
            comp_id,
            args.comp_ability.as_deref(),
            args.wait_for_all,
            &card,
        )?;
        let node_spec = NodeSpec {
            io_configs: Some(CompIOConfig {
                inputs_schema: args.inputs_schema,
                outputs_schema: args.outputs_schema,
            }),
            stream_io_configs: Some(CompIOConfig {
                inputs_schema: args.stream_inputs_schema,
                outputs_schema: args.stream_outputs_schema,
            }),
            abilities: args.comp_ability.unwrap_or_default(),
            max_retries: args.max_retries,
            timeout: args.timeout,
            exception_config: args.exception_config,
            name: args.name,
        };
        self.spec_mut()
            .comp_configs
            .insert(comp_id.to_string(), node_spec);
        // Python: `if wait_for_all is None: wait_for_all = False` — AFTER
        // validation (a None passing TRANSFORM/COLLECT registers as false,
        // the local True inside _validate_comp_ability never escapes).
        let wait_for_all = args.wait_for_all.unwrap_or(false);
        workflow_comp.add_component(&mut self.graph, comp_id, wait_for_all)?;
        // Python `if self._drawable: self._drawable.add_node(comp_id,
        // workflow_comp)` (`_workflow.py:196-197`) — after the graph
        // registration (`:195`), so the loop/sub-workflow arms can already
        // read the component's own inner drawable.
        if let Some(drawable) = self.drawable.as_ref() {
            drawable.add_node(comp_id, workflow_comp);
        }
        Ok(())
    }

    /// Python `start_comp` (_workflow.py:200-209).
    pub fn start_comp(&mut self, start_comp_id: &str) -> Result<(), BaseError> {
        validate_comp_id(start_comp_id, &self.workflow_config.card)?;
        self.graph.start_node(start_comp_id)?;
        // Python `_workflow.py:206-207` — before the spec append, so a
        // rejected id leaves the spec untouched (it can only be rejected when
        // `add_node` never saw it).
        if let Some(drawable) = self.drawable.as_ref() {
            drawable.set_start_node(start_comp_id)?;
        }
        self.spec_mut().start_nodes.push(start_comp_id.to_string());
        Ok(())
    }

    /// Python `end_comp` (_workflow.py:211-219).
    pub fn end_comp(&mut self, end_comp_id: &str) -> Result<(), BaseError> {
        validate_comp_id(end_comp_id, &self.workflow_config.card)?;
        self.graph.end_node(end_comp_id)?;
        if let Some(drawable) = self.drawable.as_ref() {
            drawable.set_end_node(end_comp_id)?;
        }
        Ok(())
    }

    /// Python `add_connection` (_workflow.py:221-239): a regular data edge —
    /// graph + spec, the list and single branches unified (they are
    /// character-for-character identical apart from the loop).
    pub fn add_connection(
        &mut self,
        src_comp_id: EdgeSource,
        target_comp_id: &str,
    ) -> Result<(), BaseError> {
        validate_edge(
            &src_comp_id,
            target_comp_id,
            StatusCode::WorkflowEdgeInvalid,
            &self.workflow_config.card,
        )?;
        self.graph.add_edge(src_comp_id.clone(), target_comp_id)?;
        // Python's two arms differ only in the iteration (`_workflow.py:227-238`):
        // a `list` source writes one spec edge + one drawable edge per id, a
        // single source once. Flattening to a list first keeps the spec and
        // drawable halves over the same ids — the spec write (`spec_mut`
        // borrows all of `self`) closes before the drawable read, so the two
        // passes cannot interleave observably (`Drawable::add_edge` cannot
        // fail).
        let sources: Vec<String> = match src_comp_id {
            EdgeSource::Single(src) => vec![src],
            EdgeSource::Many(sources) => sources,
        };
        let target = target_comp_id.to_string();
        {
            let spec = self.spec_mut();
            for source_id in &sources {
                spec.edges
                    .entry(source_id.clone())
                    .or_default()
                    .push(target.clone());
            }
        }
        if let Some(drawable) = self.drawable.as_ref() {
            for source_id in &sources {
                drawable.add_edge(source_id, Some(target_comp_id), false, false, None);
            }
        }
        Ok(())
    }

    /// Python `add_stream_connection` (_workflow.py:241-253).
    ///
    /// ⚠️ **Known abstraction leak, preserved by design (§8.3)**: the graph
    /// receives a **normal edge** — the graph itself never learns which edges
    /// are stream edges; that topology lives only in
    /// `spec.stream_edges` + the stream-actor registry. Do NOT add an
    /// `EdgeKind` to the graph here.
    ///
    /// Divergence: Python's `get_nodes()[target]` raises a raw `KeyError`
    /// when the target is not yet registered; Rust returns a typed error
    /// (no-panic rule).
    pub fn add_stream_connection(
        &mut self,
        src_comp_id: &str,
        target_comp_id: &str,
    ) -> Result<(), BaseError> {
        validate_edge(
            &EdgeSource::Single(src_comp_id.to_string()),
            target_comp_id,
            StatusCode::WorkflowStreamEdgeInvalid,
            &self.workflow_config.card,
        )?;
        self.graph
            .add_edge(EdgeSource::Single(src_comp_id.to_string()), target_comp_id)?;
        let consumer: Arc<dyn StreamConsumer> = self
            .graph
            .get_nodes()
            .get(target_comp_id)
            .cloned()
            .ok_or_else(|| {
                // Divergence (Rust-only error, so the kwargs follow the
                // WORKFLOW_STREAM_EDGE_INVALID template's placeholders).
                build_error_with_kv(
                    StatusCode::WorkflowStreamEdgeInvalid,
                    "",
                    &[
                        ("src_cmp_id", json!(src_comp_id)),
                        ("target_cmp_id", json!(target_comp_id)),
                        (
                            "reason",
                            json!("stream connection target is not a registered component"),
                        ),
                        ("workflow", json!(self.workflow_config.card.to_str())),
                    ],
                )
            })?;
        self.stream_actor
            .add_stream_consumer(consumer, target_comp_id);
        let spec = self.spec_mut();
        spec.stream_edges
            .entry(src_comp_id.to_string())
            .or_default()
            .push(target_comp_id.to_string());
        // Python `self._drawable.add_edge(src, target, False, True)`
        // (`_workflow.py:251-252`) — the `streaming` flag lives only here.
        if let Some(drawable) = self.drawable.as_ref() {
            drawable.add_edge(src_comp_id, Some(target_comp_id), false, true, None);
        }
        Ok(())
    }

    /// Python `add_conditional_connection` (_workflow.py:255-291).
    ///
    /// Divergences: the `isinstance(src, str)` / `not router` /
    /// `isinstance(router, Callable)` arms are killed by static typing
    /// (`src: &str`, [`Router`] is a non-null `Arc`); the
    /// `isinstance(router, BranchRouter)` arm becomes the
    /// [`Selector::branch_targets`] probe (the branch router overrides it,
    /// C30) — when it reports more than one target the CNF branch targets
    /// are registered. The `router.set_session(proxy)` handoff and the
    /// `inspect.signature` session-aware plain-callable wrapper are deferred
    /// with the `ProxySession`/`RouterSession` wrapper layer (C30): a
    /// session-aware router implements [`Selector`] directly.
    pub fn add_conditional_connection(
        &mut self,
        src_comp_id: &str,
        router: Router,
    ) -> Result<(), BaseError> {
        if src_comp_id.is_empty() {
            return Err(build_error_with_kv(
                StatusCode::WorkflowConditionEdgeInvalid,
                "",
                &[
                    ("src_comp_id", json!(src_comp_id)),
                    ("reason", json!("src_comp_id cannot be empty or None")),
                    ("workflow", json!(self.workflow_config.card.to_str())),
                ],
            ));
        }
        self.graph
            .add_conditional_edges(src_comp_id, router.clone())?;
        // Python: only the BranchRouter arm registers targets.
        if let Some(all_targets) = router.branch_targets() {
            if all_targets.len() > 1 {
                self.graph.register_branch_targets(src_comp_id, all_targets);
            }
        }
        // Python `self._drawable.add_edge(source=src, conditional=True,
        // data=router)` (`_workflow.py:289-290`) — both `router` arms pass the
        // **caller's** router, not the session-wrapping `new_router` the
        // non-BranchRouter arm registers in the graph; the drawable then asks
        // it for `drawable_branch_targets()` (Python's `isinstance(data,
        // BranchRouter)` test).
        if let Some(drawable) = self.drawable.as_ref() {
            drawable.add_edge(src_comp_id, None, true, false, Some(router.as_ref()));
        }
        Ok(())
    }

    /// Python `auto_complete_abilities` (_workflow.py:337-345) — the method
    /// wrapper over this module's [`auto_complete_abilities`] free function
    /// (which already performs `_build_edge_topology` + `_validate_edge_nodes`
    /// internally, exactly like the Python original).
    ///
    /// `BaseWorkflow` is never a loop group, so the loop-shape rules take
    /// [`NoLoopNodes`]; the graph supplies barrier-group resolution
    /// (`impl BarrierGroupResolver for PregelGraph`, this module).
    ///
    /// Field-level borrows instead of [`BaseWorkflow::spec_mut`] +
    /// [`BaseWorkflow::graph`]: the spec and the graph are disjoint fields, but
    /// `spec_mut()` borrows all of `self` for as long as its return value
    /// lives, which would collide with `&self.graph`.
    pub fn auto_complete_abilities(&mut self) -> Result<(), BaseError> {
        self.auto_complete_abilities_with(&NoLoopNodes)
    }

    /// The loop-shaped overload of [`BaseWorkflow::auto_complete_abilities`].
    ///
    /// `LoopGroup` (`loop_comp.py:150`) is itself a `BaseWorkflow` subclass, so
    /// Python's polymorphic `self.auto_complete_abilities()` call resolves to
    /// *its* override, which is the base method with the loop start/end node
    /// lists visible — that is what rules 1-3 of the free function read. Rust
    /// has no virtual dispatch, so the trait object is handed over explicitly.
    ///
    /// The caller holds the group behind `&self` (`Executable::on_invoke`), so
    /// it cannot lend `&self` while `workflow_config` and `graph` are borrowed
    /// mutably. It passes a lightweight snapshot implementing [`LoopNodes`]
    /// instead — the two node id lists, which are plain `Vec<String>` fields on
    /// the group; the free function only ever calls the two accessors.
    pub fn auto_complete_abilities_with(
        &mut self,
        loop_nodes: &dyn LoopNodes,
    ) -> Result<(), BaseError> {
        let spec = self
            .workflow_config
            .spec
            .get_or_insert_with(WorkflowSpec::default);
        auto_complete_abilities(spec, loop_nodes, &self.graph)
    }

    /// Python `compile` (_workflow.py:293-311): the sub-workflow
    /// nesting-depth gate, then the graph compile wrapped as
    /// `WORKFLOW_COMPILE_ERROR`.
    ///
    /// Divergences from Python (see the module doc):
    ///
    /// - The `isinstance(session, WorkflowSession) ->
    ///   session.set_workflow_id(card.id)` branch is unreachable here: the
    ///   workflow session is built *by* the workflow with the id already set
    ///   (`_create_workflow_session`), and `&dyn BaseSession` carries no `&mut`
    ///   setter to poke at. Python's `WorkflowSession.set_workflow_id` is a
    ///   plain overwrite, and the value written is the same one the engine
    ///   passed to its constructor.
    /// - `self._session.set_session(session)` (the module's deferred
    ///   ProxySession) is not ported.
    /// - `cause=e` cannot ride along in [`build_error_full`]; Python's
    ///   `reason=str(e)` already carries the message, so only the `cause` link
    ///   (exception chaining) is lost.
    /// - Python passes the `WorkflowCard` *object* as the `workflow` kwarg, so
    ///   the rendered text is pydantic's model repr. Rust renders
    ///   [`WorkflowCard::to_str`] (`id=..,name=..`) — the portable half of the
    ///   same identity.
    pub fn compile(
        &mut self,
        session: Arc<dyn BaseSession>,
        context: Option<Value>,
        actor_manager: Option<Arc<dyn ActorManager>>,
    ) -> Result<CompiledGraph, BaseError> {
        if let Some(sub) = session.as_sub_workflow_session() {
            let main_workflow_id = sub.main_workflow_id().to_string();
            // Python: `if main_workflow_config and ...` — a missing main
            // config skips the gate entirely.
            if let Some(cfg) = session.config().get_workflow_config(&main_workflow_id) {
                let max_depth = cfg
                    .get("workflow_max_nesting_depth")
                    .and_then(Value::as_i64)
                    .unwrap_or(0);
                if i64::from(sub.workflow_nesting_depth()) > max_depth {
                    // Python: `workflow=main_workflow_config.card.to_str()`
                    // (the main workflow's card, straight from its config).
                    let card = cfg.get("card");
                    let main_card_str = format!(
                        "id={},name={}",
                        card.and_then(|c| c.get("id"))
                            .and_then(Value::as_str)
                            .unwrap_or(""),
                        card.and_then(|c| c.get("name"))
                            .and_then(Value::as_str)
                            .unwrap_or(""),
                    );
                    return Err(build_error_with_kv(
                        StatusCode::WorkflowCompileError,
                        "",
                        &[
                            (
                                "reason",
                                json!(format!(
                                    "workflow nesting hierarchy is too big, must <= {max_depth}"
                                )),
                            ),
                            ("workflow", json!(main_card_str)),
                        ],
                    ));
                }
            }
        }
        self.graph.compile(session, context, actor_manager).map_err(|e| {
            let params: HashMap<String, Value> = [
                ("reason".to_string(), json!(e.to_string())),
                (
                    "workflow".to_string(),
                    json!(self.workflow_config.card.to_str()),
                ),
            ]
            .into_iter()
            .collect();
            build_error_full(StatusCode::WorkflowCompileError, "", params, None)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::executable::Executable;
    use crate::graph::pregel::router::{FnSelector, Selector};
    use crate::workflow::base::WORKFLOW_DRAWABLE;
    use crate::workflow::config::NodeSpec;
    use serde_json::json;
    use std::sync::Arc;

    /// A no-op executable — the graph fixture never runs it (only the
    /// reduction's branch/edge metadata is read).
    struct StubExecutable;
    impl Executable for StubExecutable {}

    fn spec_with(
        nodes: &[&str],
        edges: &[(&str, &[&str])],
        stream_edges: &[(&str, &[&str])],
    ) -> WorkflowSpec {
        let mut spec = WorkflowSpec::default();
        for n in nodes {
            spec.comp_configs.insert(n.to_string(), NodeSpec::default());
        }
        for (src, tgts) in edges {
            spec.edges.insert(
                src.to_string(),
                tgts.iter().map(|t| t.to_string()).collect(),
            );
        }
        for (src, tgts) in stream_edges {
            spec.stream_edges.insert(
                src.to_string(),
                tgts.iter().map(|t| t.to_string()).collect(),
            );
        }
        spec
    }

    fn abilities_of(spec: &WorkflowSpec, node: &str) -> Vec<ComponentAbility> {
        spec.comp_configs[node].abilities.clone()
    }

    #[test]
    fn source_to_target_map_reverses_in_insertion_order() {
        let mut edges = IndexMap::new();
        edges.insert("s1".to_string(), vec!["t1".to_string(), "t2".to_string()]);
        edges.insert("s2".to_string(), vec!["t1".to_string()]);
        let tm = source_to_target_map(&edges);
        // _workflow.py:477-484 — sources appended in edge iteration order.
        assert_eq!(
            tm.get("t1"),
            Some(&vec!["s1".to_string(), "s2".to_string()])
        );
        assert_eq!(tm.get("t2"), Some(&vec!["s1".to_string()]));
        // Insertion order of first appearance.
        let keys: Vec<&String> = tm.keys().collect();
        assert_eq!(keys, vec![&"t1".to_string(), &"t2".to_string()]);
    }

    #[test]
    fn all_edge_nodes_is_the_sorted_union() {
        let spec = spec_with(&[], &[("a", &["b".as_ref()])], &[("c", &["d".as_ref()])]);
        let topo = build_edge_topology(&spec);
        let nodes: Vec<String> = topo.all_edge_nodes().into_iter().collect();
        assert_eq!(nodes, vec!["a", "b", "c", "d"]);
    }

    #[test]
    fn validate_edge_nodes_passes_when_all_registered() {
        let spec = spec_with(&["a", "b"], &[("a", &["b"])], &[]);
        let topo = build_edge_topology(&spec);
        assert!(validate_edge_nodes(&spec, &topo).is_ok());
    }

    #[test]
    fn validate_edge_nodes_reports_missing_registered_and_edges() {
        // Python test_workflow.py:1171 e2e equivalent at function level.
        let spec = spec_with(
            &["start", "a", "end"],
            &[("start", &["a"]), ("a", &["unregistered_node"])],
            &[],
        );
        let topo = build_edge_topology(&spec);
        let err = validate_edge_nodes(&spec, &topo).expect_err("must reject");
        let msg = err.to_string();
        // sorted missing + sorted registered + the offending edge line.
        assert!(msg.contains("['unregistered_node']"), "{msg}");
        assert!(msg.contains("['a', 'end', 'start']"), "{msg}");
        assert!(
            msg.contains("  - connection: 'a' -> 'unregistered_node'"),
            "{msg}"
        );
        // Template renders with the reason param; `workflow` kwarg absent on
        // both ends (graph.py-equivalent <missing:> rendering).
        assert!(msg.contains("<missing:workflow>"), "{msg}");
    }

    #[test]
    fn validate_edge_nodes_lists_stream_edges_with_stream_connection_label() {
        let spec = spec_with(&["a"], &[], &[("a", &["ghost"])]);
        let topo = build_edge_topology(&spec);
        let err = validate_edge_nodes(&spec, &topo).expect_err("must reject");
        let msg = err.to_string();
        assert!(
            msg.contains("  - stream_connection: 'a' -> 'ghost'"),
            "{msg}"
        );
    }

    #[test]
    fn user_provided_abilities_reflect_declared_abilities() {
        let mut spec = spec_with(&["x", "y"], &[], &[]);
        spec.comp_configs.get_mut("x").unwrap().abilities = vec![ComponentAbility::Invoke];
        let up = get_user_provided_abilities(&spec);
        assert_eq!(up.get("x"), Some(&true));
        assert_eq!(up.get("y"), Some(&false));
    }

    #[test]
    fn loop_rules_never_fire_on_plain_workflow() {
        // LoopNodes defaults are empty — mirrors getattr(...) or [].
        let mut spec = spec_with(&["a"], &[("a", &["b".as_ref()])], &[("a", &["c".as_ref()])]);
        spec.comp_configs
            .insert("b".to_string(), NodeSpec::default());
        spec.comp_configs
            .insert("c".to_string(), NodeSpec::default());
        let topo = build_edge_topology(&spec);
        let up = get_user_provided_abilities(&spec);
        complete_loop_node_abilities(&mut spec, &topo, &up, &NoLoopNodes);
        assert!(abilities_of(&spec, "a").is_empty());
    }

    struct LoopFixture {
        starts: Vec<String>,
        ends: Vec<String>,
    }
    impl LoopNodes for LoopFixture {
        fn loop_start_nodes(&self) -> &[String] {
            &self.starts
        }
        fn loop_end_nodes(&self) -> &[String] {
            &self.ends
        }
    }

    #[test]
    fn loop_rules_1_to_3_fire_with_overridden_trait() {
        // Rule 1: loop start with stream out → STREAM; rule 2: regular out →
        // INVOKE; rule 3: loop end with stream in → COLLECT.
        let mut spec = spec_with(
            &["lst", "le"],
            &[("lst", &["x"])],
            &[("lst", &["y"]), ("z", &["le"])],
        );
        for n in ["x", "y", "z"] {
            spec.comp_configs.insert(n.to_string(), NodeSpec::default());
        }
        let topo = build_edge_topology(&spec);
        let up = get_user_provided_abilities(&spec);
        complete_loop_node_abilities(
            &mut spec,
            &topo,
            &up,
            &LoopFixture {
                starts: vec!["lst".to_string()],
                ends: vec!["le".to_string()],
            },
        );
        assert_eq!(
            abilities_of(&spec, "lst"),
            vec![ComponentAbility::Stream, ComponentAbility::Invoke]
        );
        assert_eq!(abilities_of(&spec, "le"), vec![ComponentAbility::Collect]);
        // Rules 1-3 touch only the loop lists.
        assert!(abilities_of(&spec, "z").is_empty());
    }

    #[test]
    fn rule_4_stream_for_stream_out_with_regular_input() {
        let mut spec = spec_with(&["p"], &[], &[("p", &["c"])]);
        spec.edges.insert("s".to_string(), vec!["p".to_string()]);
        spec.comp_configs
            .insert("s".to_string(), NodeSpec::default());
        spec.comp_configs
            .insert("c".to_string(), NodeSpec::default());
        let topo = build_edge_topology(&spec);
        let up = get_user_provided_abilities(&spec);
        complete_stream_node_abilities(&mut spec, &topo, &up);
        assert_eq!(abilities_of(&spec, "p"), vec![ComponentAbility::Stream]);
    }

    #[test]
    fn rules_4_and_5_stack_for_stream_in_and_out_with_regular_input() {
        // Regular in + stream in + stream out → STREAM (rule 4) *and*
        // TRANSFORM (rule 5) — the Python ifs are not mutually exclusive.
        let mut spec = spec_with(&["p"], &[], &[]);
        spec.edges.insert("s".to_string(), vec!["p".to_string()]);
        spec.stream_edges
            .insert("q".to_string(), vec!["p".to_string()]);
        spec.stream_edges
            .insert("p".to_string(), vec!["r".to_string()]);
        for n in ["s", "q", "r"] {
            spec.comp_configs.insert(n.to_string(), NodeSpec::default());
        }
        let topo = build_edge_topology(&spec);
        let up = get_user_provided_abilities(&spec);
        complete_stream_node_abilities(&mut spec, &topo, &up);
        assert_eq!(
            abilities_of(&spec, "p"),
            vec![ComponentAbility::Stream, ComponentAbility::Transform]
        );
    }

    #[test]
    fn rule_6_stream_when_not_stream_in_nor_start_node() {
        let mut spec = spec_with(&["p", "start"], &[], &[("p", &["c"])]);
        spec.comp_configs
            .insert("c".to_string(), NodeSpec::default());
        spec.start_nodes = vec!["start".to_string()];
        // p: stream out only, not a start node → STREAM (rule 6 elif).
        let topo = build_edge_topology(&spec);
        let up = get_user_provided_abilities(&spec);
        complete_stream_node_abilities(&mut spec, &topo, &up);
        assert_eq!(abilities_of(&spec, "p"), vec![ComponentAbility::Stream]);

        // A declared start node with stream out only gets nothing (elif arm).
        let mut spec2 = spec_with(&["start"], &[], &[("start", &["c"])]);
        spec2
            .comp_configs
            .insert("c".to_string(), NodeSpec::default());
        spec2.start_nodes = vec!["start".to_string()];
        let topo2 = build_edge_topology(&spec2);
        let up2 = get_user_provided_abilities(&spec2);
        complete_stream_node_abilities(&mut spec2, &topo2, &up2);
        assert!(abilities_of(&spec2, "start").is_empty());
    }

    #[test]
    fn rule_7_collect_for_stream_in_with_regular_output() {
        let mut spec = spec_with(&["c"], &[], &[("p", &["c"])]);
        spec.edges.insert("c".to_string(), vec!["e".to_string()]);
        spec.comp_configs
            .insert("p".to_string(), NodeSpec::default());
        spec.comp_configs
            .insert("e".to_string(), NodeSpec::default());
        let topo = build_edge_topology(&spec);
        let up = get_user_provided_abilities(&spec);
        complete_stream_node_abilities(&mut spec, &topo, &up);
        assert_eq!(abilities_of(&spec, "c"), vec![ComponentAbility::Collect]);
    }

    #[test]
    fn rule_8_invoke_for_regular_in_and_out() {
        let mut spec = spec_with(&["m"], &[("s", &["m"]), ("m", &["e"])], &[]);
        for n in ["s", "e"] {
            spec.comp_configs.insert(n.to_string(), NodeSpec::default());
        }
        let topo = build_edge_topology(&spec);
        let up = get_user_provided_abilities(&spec);
        complete_invoke_abilities(&mut spec, &topo, &up);
        assert_eq!(abilities_of(&spec, "m"), vec![ComponentAbility::Invoke]);
        // Endpoints without both directions stay empty.
        assert!(abilities_of(&spec, "s").is_empty());
        assert!(abilities_of(&spec, "e").is_empty());
    }

    #[test]
    fn user_provided_nodes_are_skipped_by_every_rule() {
        let mut spec = spec_with(&["full"], &[("s", &["full"]), ("full", &["e"])], &[]);
        spec.stream_edges
            .insert("q".to_string(), vec!["full".to_string()]);
        spec.stream_edges
            .insert("full".to_string(), vec!["r".to_string()]);
        for n in ["s", "e", "q", "r"] {
            spec.comp_configs.insert(n.to_string(), NodeSpec::default());
        }
        // User declared exactly one ability — nothing is inferred.
        spec.comp_configs.get_mut("full").unwrap().abilities = vec![ComponentAbility::Collect];
        let topo = build_edge_topology(&spec);
        let up = get_user_provided_abilities(&spec);
        complete_stream_node_abilities(&mut spec, &topo, &up);
        complete_invoke_abilities(&mut spec, &topo, &up);
        assert_eq!(abilities_of(&spec, "full"), vec![ComponentAbility::Collect]);
    }

    #[test]
    fn add_ability_is_idempotent_and_appends_in_rule_order() {
        let mut spec = spec_with(&["n"], &[("s", &["n"]), ("n", &["e"])], &[]);
        spec.comp_configs
            .insert("e".to_string(), NodeSpec::default());
        add_ability_to_node(&mut spec, "n", ComponentAbility::Invoke);
        add_ability_to_node(&mut spec, "n", ComponentAbility::Invoke);
        assert_eq!(abilities_of(&spec, "n"), vec![ComponentAbility::Invoke]);
        add_ability_to_node(&mut spec, "n", ComponentAbility::Stream);
        assert_eq!(
            abilities_of(&spec, "n"),
            vec![ComponentAbility::Invoke, ComponentAbility::Stream]
        );
        // Unknown comp id: Python KeyErrors; Rust skips (module doc).
        add_ability_to_node(&mut spec, "ghost", ComponentAbility::Stream);
    }

    #[test]
    fn auto_complete_end_to_end_linear_stream_spec() {
        // start -connection-> p -stream-> c -connection-> end:
        // p gets STREAM (rule 4) + INVOKE (rule 8); c gets COLLECT (rule 7);
        // c's declared source group is ["p-stream"].
        let mut spec = spec_with(
            &["start", "p", "c", "end"],
            &[("start", &["p"]), ("p", &["end"]), ("c", &["end"])],
            &[("p", &["c"])],
        );
        spec.start_nodes = vec!["start".to_string()];
        auto_complete_abilities(&mut spec, &NoLoopNodes, &IdentityResolver).expect("ok");
        assert_eq!(
            abilities_of(&spec, "p"),
            vec![ComponentAbility::Stream, ComponentAbility::Invoke]
        );
        assert_eq!(abilities_of(&spec, "c"), vec![ComponentAbility::Collect]);
        assert!(abilities_of(&spec, "start").is_empty());
        assert!(abilities_of(&spec, "end").is_empty());
        assert_eq!(
            spec.stream_source_groups.get("c"),
            Some(&vec![vec!["p-stream".to_string()]])
        );
    }

    // ---- C25 tests ----

    #[test]
    fn source_groups_singleton_producers_one_group_per_ability() {
        // p declares STREAM + TRANSFORM → two singleton groups.
        let mut spec = spec_with(&["p", "c"], &[], &[("p", &["c"])]);
        spec.comp_configs.get_mut("p").unwrap().abilities =
            vec![ComponentAbility::Stream, ComponentAbility::Transform];
        let topo = build_edge_topology(&spec);
        complete_stream_source_groups(&mut spec, &topo, &IdentityResolver);
        assert_eq!(
            spec.stream_source_groups.get("c"),
            Some(&vec![
                vec!["p-stream".to_string()],
                vec!["p-transform".to_string()]
            ])
        );
    }

    #[test]
    fn source_groups_non_stream_producers_are_omitted() {
        // An INVOKE-only producer yields no groups for the consumer.
        let mut spec = spec_with(&["p", "c"], &[], &[("p", &["c"])]);
        spec.comp_configs.get_mut("p").unwrap().abilities = vec![ComponentAbility::Invoke];
        let topo = build_edge_topology(&spec);
        complete_stream_source_groups(&mut spec, &topo, &IdentityResolver);
        assert!(spec.stream_source_groups.is_empty());
    }

    #[test]
    fn source_groups_multi_producer_group_is_sorted_and_merged() {
        // Two singleton groups that survive the identity resolver unchanged
        // are NOT merged (each stays its own group) — merging is the
        // resolver's job. A resolver returning one {q,p} group produces one
        // sorted ["p-stream", "q-stream"] group (Python `sorted`).
        struct Merge;
        impl BarrierGroupResolver for Merge {
            fn resolve_barrier_groups(
                &self,
                _target_id: &str,
                mut source_list: Vec<HashSet<String>>,
            ) -> Vec<HashSet<String>> {
                let merged = source_list.drain(..).flatten().collect::<HashSet<_>>();
                vec![merged]
            }
        }
        let mut spec = spec_with(&["q", "p", "c"], &[], &[("q", &["c"]), ("p", &["c"])]);
        spec.comp_configs.get_mut("q").unwrap().abilities = vec![ComponentAbility::Stream];
        spec.comp_configs.get_mut("p").unwrap().abilities = vec![ComponentAbility::Stream];
        let topo = build_edge_topology(&spec);
        complete_stream_source_groups(&mut spec, &topo, &Merge);
        assert_eq!(
            spec.stream_source_groups.get("c"),
            Some(&vec![vec!["p-stream".to_string(), "q-stream".to_string()]])
        );
    }

    #[test]
    fn source_groups_missing_producer_comp_config_is_skipped() {
        // Python `comp_configs[pid]` would KeyError; Rust skips (module doc).
        let mut spec = spec_with(&["c"], &[], &[("ghost", &["c"])]);
        spec.comp_configs
            .insert("c".to_string(), NodeSpec::default());
        let topo = build_edge_topology(&spec);
        complete_stream_source_groups(&mut spec, &topo, &IdentityResolver);
        assert!(spec.stream_source_groups.is_empty());
    }

    #[test]
    fn source_groups_real_pregel_graph_resolves_cnf_or_group() {
        // The real C21 reduction through the trait: b1 branches to {x, y},
        // both stream into c → the OR-group {x,y} reduces the two singletons
        // into one merged group ["x-stream", "y-stream"].
        let mut g = PregelGraph::new();
        for id in ["b1", "x", "y", "c"] {
            let _ = g.add_node(id, Arc::new(StubExecutable), false);
        }
        let _ = g.start_node("b1");
        let _ = g.add_conditional_edges("b1", Arc::new(FnSelector(|| vec!["x".to_string()])));
        g.register_branch_targets("b1", HashSet::from(["x".to_string(), "y".to_string()]));
        let _ = g.add_edge(EdgeSource::Single("x".to_string()), "c");
        let _ = g.add_edge(EdgeSource::Single("y".to_string()), "c");

        let mut spec = spec_with(&["b1", "x", "y", "c"], &[], &[("x", &["c"]), ("y", &["c"])]);
        spec.comp_configs.get_mut("x").unwrap().abilities = vec![ComponentAbility::Stream];
        spec.comp_configs.get_mut("y").unwrap().abilities = vec![ComponentAbility::Stream];
        let topo = build_edge_topology(&spec);
        complete_stream_source_groups(&mut spec, &topo, &g);
        assert_eq!(
            spec.stream_source_groups.get("c"),
            Some(&vec![vec!["x-stream".to_string(), "y-stream".to_string()]])
        );
    }

    #[test]
    fn validate_comp_id_accepts_and_rejects_per_python() {
        let card = WorkflowCard::default();
        assert!(validate_comp_id("ok_id-1", &card).is_ok());
        assert!(validate_comp_id("", &card).is_err());
        assert!(validate_comp_id(&"a".repeat(101), &card).is_err());
        // 100 chars is the inclusive boundary.
        assert!(validate_comp_id(&"a".repeat(100), &card).is_ok());
        // Space and dot fail the character class.
        let err = validate_comp_id("bad id", &card).expect_err("reject");
        assert!(err.to_string().contains("only support letters"), "{err}");
        assert!(err.to_string().contains("bad id"), "{err}");
    }

    #[test]
    fn validate_comp_ability_only_explicit_false_errors() {
        let card = WorkflowCard::default();
        let tf = [ComponentAbility::Transform];
        // abilities None → Ok.
        assert!(validate_comp_ability("c", None, Some(false), &card).is_ok());
        // wait_for_all None → normalized True → Ok.
        assert!(validate_comp_ability("c", Some(&tf), None, &card).is_ok());
        // Explicit True → Ok.
        assert!(validate_comp_ability("c", Some(&tf), Some(true), &card).is_ok());
        // Explicit False → error; the template's {ability} placeholder is
        // never passed upstream — <missing:ability> on both ends.
        let err = validate_comp_ability("c", Some(&tf), Some(false), &card).expect_err("reject");
        assert!(err.to_string().contains("wait_for_all"), "{err}");
        assert!(err.to_string().contains("<missing:ability>"), "{err}");
        // INVOKE is not stream-shaped — False is fine.
        let inv = [ComponentAbility::Invoke];
        assert!(validate_comp_ability("c", Some(&inv), Some(false), &card).is_ok());
    }

    #[test]
    fn validate_edge_rejects_empty_sources() {
        let card = WorkflowCard::default();
        let code = StatusCode::WorkflowEdgeInvalid;
        assert!(validate_edge(&EdgeSource::Single("s".to_string()), "t", code, &card).is_ok());
        assert!(validate_edge(&EdgeSource::Many(vec!["s".to_string()]), "t", code, &card).is_ok());

        // Single "" and Many [] share the "cannot be empty" branch.
        for src in [EdgeSource::Single(String::new()), EdgeSource::Many(vec![])] {
            let err = validate_edge(&src, "t", code, &card).expect_err("reject");
            assert!(
                err.to_string()
                    .contains("src_comp_id cannot be empty or None"),
                "{err}"
            );
            // The kwargs/template name mismatch renders missing placeholders.
            assert!(err.to_string().contains("<missing:src_cmp_id>"), "{err}");
        }

        // Empty element inside a list keeps the literal {idx} (not an
        // f-string upstream).
        let err = validate_edge(
            &EdgeSource::Many(vec!["a".to_string(), String::new()]),
            "t",
            code,
            &card,
        )
        .expect_err("reject");
        assert!(
            err.to_string()
                .contains("src_comp_id list contains empty or None value at index {idx}"),
            "{err}"
        );
    }

    #[test]
    fn auto_complete_wires_source_groups_after_the_rules() {
        // The C25-completed orchestration: rules fill abilities, then the
        // source groups are built off the *inferred* STREAM ability.
        let mut spec = spec_with(&["p", "c"], &[], &[("p", &["c"])]);
        auto_complete_abilities(&mut spec, &NoLoopNodes, &IdentityResolver).expect("ok");
        // p inferred STREAM (rule 6: stream out, not a start node) → its
        // group appears for c.
        assert_eq!(
            spec.stream_source_groups.get("c"),
            Some(&vec![vec!["p-stream".to_string()]])
        );
    }

    // ---- C27: validate_schemas (_workflow.py:541-566) ----

    #[test]
    fn flatten_schema_dots_objects_and_appends_array_indices() {
        // flatten_dict/format_path (dict_utils.py:14-39): object segments
        // take a dot, `[idx]` segments don't; order = walk order.
        let v = json!({"a": {"b": 1, "c": 2}, "d": [10, {"e": 3}]});
        assert_eq!(
            flatten_schema(&v),
            vec![
                "a.b".to_string(),
                "a.c".to_string(),
                "d[0]".to_string(),
                "d[1].e".to_string(),
            ]
        );
    }

    #[test]
    fn validate_schemas_rejects_duplicate_input_key_with_full_kwargs() {
        let card = WorkflowCard::default();
        let inputs = json!({"x": {"y": 1}});
        let stream_inputs = json!({"x": {"y": 2}});
        let err = validate_schemas("c1", Some(&inputs), None, Some(&stream_inputs), None, &card)
            .err()
            .expect("duplicate key must error");
        let msg = err.to_string();
        assert!(
            msg.contains(
                "duplicate key both exist in inputs_schema with stream_inputs_schema, key=x.y"
            ),
            "{msg}"
        );
        // Input-side error carries all three kwargs — the template renders
        // real values (Python quirk: the output-side error omits two).
        assert!(msg.contains("component 'c1'"), "{msg}");
        assert!(
            msg.contains(&format!("workflow='{}'", card.to_str())),
            "{msg}"
        );
    }

    #[test]
    fn validate_schemas_output_side_error_carries_only_reason() {
        let card = WorkflowCard::default();
        let outputs = json!({"dup": 1});
        let stream_outputs = json!({"dup": 2});
        let err = validate_schemas(
            "c1",
            None,
            Some(&outputs),
            None,
            Some(&stream_outputs),
            &card,
        )
        .err()
        .expect("duplicate key must error");
        let msg = err.to_string();
        assert!(
            msg.contains(
                "duplicate key both exist in outputs_schema with stream_outputs_schema, key=dup"
            ),
            "{msg}"
        );
        // Upstream forgot the comp_id/workflow kwargs on this arm — the
        // template renders them as <missing:...> (observable on both ends).
        assert!(msg.contains("<missing:comp_id>"), "{msg}");
        assert!(msg.contains("<missing:workflow>"), "{msg}");
    }

    #[test]
    fn validate_schemas_skips_when_either_side_is_not_an_object() {
        // Python: `isinstance(..., dict)` on both sides — a non-dict (or
        // absent) schema skips the check entirely.
        let card = WorkflowCard::default();
        let arr = json!([{"dup": 1}]);
        assert!(validate_schemas(
            "c1",
            Some(&arr),
            None,
            Some(&json!({"dup": 2})),
            None,
            &card
        )
        .is_ok());
        assert!(validate_schemas("c1", Some(&json!({"dup": 1})), None, None, None, &card).is_ok());
        // Same flattened key in *disjoint* pairs is fine.
        assert!(validate_schemas(
            "c1",
            Some(&json!({"dup": 1})),
            Some(&json!({"dup": 1})),
            Some(&json!({"other": 2})),
            Some(&json!({"other": 2})),
            &card,
        )
        .is_ok());
    }

    // ---- C27: BaseWorkflow construction (_workflow.py:164-291) ----

    /// A ComponentComposable wrapping the module's StubExecutable —
    /// construction never executes, it only registers.
    struct StubComposable;

    impl ComponentComposable for StubComposable {
        fn to_executable(&self) -> Arc<dyn Executable> {
            Arc::new(StubExecutable)
        }
    }

    fn base_workflow() -> BaseWorkflow {
        BaseWorkflow::new(
            WorkflowConfig::new(WorkflowCard::default()),
            PregelGraph::new(),
        )
    }

    fn spec_of(wf: &BaseWorkflow) -> &WorkflowSpec {
        wf.config()
            .spec
            .as_ref()
            .expect("spec is Some after any write")
    }

    #[test]
    fn add_workflow_comp_args_defaults_match_python() {
        let a = AddWorkflowCompArgs::default();
        assert_eq!(a.wait_for_all, None);
        assert_eq!(a.max_retries, 0);
        assert_eq!(a.timeout, -1.0);
        assert!(
            a.inputs_schema.is_none()
                && a.outputs_schema.is_none()
                && a.stream_inputs_schema.is_none()
                && a.stream_outputs_schema.is_none()
                && a.comp_ability.is_none()
                && a.exception_config.is_none()
                && a.name.is_none()
        );
    }

    #[test]
    fn add_workflow_comp_dual_writes_spec_and_graph() {
        let mut wf = base_workflow();
        let args = AddWorkflowCompArgs {
            inputs_schema: Some(json!({"q": 1})),
            stream_outputs_schema: Some(json!({"r": 2})),
            comp_ability: Some(vec![ComponentAbility::Stream]),
            max_retries: 3,
            timeout: 1.5,
            name: Some("pretty".into()),
            ..Default::default()
        };
        wf.add_workflow_comp("c1", &StubComposable, args)
            .expect("add");

        // Spec side: the NodeSpec with always-Some CompIOConfigs.
        let spec = spec_of(&wf);
        let ns = spec.comp_configs.get("c1").expect("spec.comp_configs[c1]");
        let io = ns.io_configs.as_ref().expect("io_configs always Some");
        assert_eq!(io.inputs_schema, Some(json!({"q": 1})));
        assert_eq!(io.outputs_schema, None);
        let sio = ns
            .stream_io_configs
            .as_ref()
            .expect("stream_io_configs always Some");
        assert_eq!(sio.outputs_schema, Some(json!({"r": 2})));
        assert_eq!(ns.abilities, vec![ComponentAbility::Stream]);
        assert_eq!(ns.max_retries, 3);
        assert_eq!(ns.timeout, 1.5);
        assert_eq!(ns.name.as_deref(), Some("pretty"));

        // Graph side: the component registered as a node.
        assert!(wf.graph().get_nodes().contains_key("c1"));
    }

    #[test]
    fn add_workflow_comp_default_abilities_and_none_wait_for_all() {
        // Python: `abilities=comp_ability if comp_ability is not None else []`
        // and `if wait_for_all is None: wait_for_all = False` — a None
        // wait_for_all registers as false (validation lets None through,
        // the True rebinding inside _validate_comp_ability never escapes).
        let mut wf = base_workflow();
        wf.add_workflow_comp("c1", &StubComposable, AddWorkflowCompArgs::default())
            .expect("add");
        assert_eq!(spec_of(&wf).comp_configs["c1"].abilities, Vec::new());
        assert!(wf.graph().get_nodes().contains_key("c1"));
    }

    #[test]
    fn start_and_end_comp_dual_write() {
        let mut wf = base_workflow();
        wf.add_workflow_comp("a", &StubComposable, AddWorkflowCompArgs::default())
            .expect("add a");
        wf.add_workflow_comp("z", &StubComposable, AddWorkflowCompArgs::default())
            .expect("add z");
        wf.start_comp("a").expect("start");
        wf.end_comp("z").expect("end");

        // Spec: start_nodes appended (end has no spec-side record — Python
        // marks only the graph vertex).
        assert_eq!(spec_of(&wf).start_nodes, vec!["a".to_string()]);
        // Graph: end flag on the vertex (start is a [START] edge, C20).
        assert!(wf.graph().get_nodes()["z"].is_end_node());
        assert!(!wf.graph().get_nodes()["a"].is_end_node());
    }

    #[test]
    fn add_connection_dual_writes_single_and_many_sources() {
        let mut wf = base_workflow();
        for id in ["a", "b", "t"] {
            wf.add_workflow_comp(id, &StubComposable, AddWorkflowCompArgs::default())
                .expect("add");
        }
        wf.add_connection(EdgeSource::Single("a".into()), "t")
            .expect("single");
        wf.add_connection(EdgeSource::Many(vec!["a".into(), "b".into()]), "t")
            .expect("many");

        let spec = spec_of(&wf);
        assert_eq!(
            spec.edges.get("a"),
            Some(&vec!["t".to_string(), "t".to_string()])
        );
        assert_eq!(spec.edges.get("b"), Some(&vec!["t".to_string()]));
        // No duplicate of the target on the graph side is asserted here —
        // the raw edge list is private; the spec is the workflow's record.
    }

    #[test]
    fn add_stream_connection_writes_normal_edge_spec_and_stream_actor() {
        let mut wf = base_workflow();
        for id in ["p", "c"] {
            wf.add_workflow_comp(id, &StubComposable, AddWorkflowCompArgs::default())
                .expect("add");
        }
        wf.add_stream_connection("p", "c").expect("stream edge");

        // Spec: stream_edges.
        assert_eq!(
            spec_of(&wf).stream_edges.get("p"),
            Some(&vec!["c".to_string()])
        );
        // Regular edges stay empty — the graph got the edge, the spec keeps
        // the two topologies disjoint (§8.3 leak note).
        assert!(spec_of(&wf).edges.is_empty());
        // Stream registry: the *vertex* of the target registered as consumer.
        assert!(wf.stream_actor().get_node("c").is_some());
        assert!(wf.stream_actor().get_node("p").is_none());
    }

    #[test]
    fn add_stream_connection_unregistered_target_is_a_typed_error() {
        // Python raises a raw KeyError here (get_nodes()[target]); Rust
        // returns a typed error (no-panic rule, divergence note in the
        // method docs).
        let mut wf = base_workflow();
        wf.add_workflow_comp("p", &StubComposable, AddWorkflowCompArgs::default())
            .expect("add");
        let err = wf
            .add_stream_connection("p", "ghost")
            .err()
            .expect("unregistered target must error");
        let msg = err.to_string();
        assert!(
            msg.contains("stream connection target is not a registered component"),
            "{msg}"
        );
        // The source/target kwargs render through the template placeholders.
        assert!(msg.contains("source='p'"), "{msg}");
        assert!(msg.contains("target='ghost'"), "{msg}");
    }

    #[test]
    fn add_conditional_connection_empty_src_is_invalid() {
        let mut wf = base_workflow();
        let err = wf
            .add_conditional_connection("", Arc::new(FnSelector(Vec::new)))
            .err()
            .expect("empty src must error");
        assert!(
            err.to_string()
                .contains("src_comp_id cannot be empty or None"),
            "{err}"
        );
    }

    #[test]
    fn add_conditional_connection_registers_multi_target_branches_only() {
        let mut wf = base_workflow();
        // Plain selector: branch_targets() → None (default) → no CNF
        // registration, but the router is accepted.
        wf.add_conditional_connection("a", Arc::new(FnSelector(|| vec!["t1".into()])))
            .expect("plain selector ok");
        assert!(wf.graph().branch_targets_of("a").is_none());

        // Branch-shaped selector: branch_targets() → Some({t1, t2}) → the
        // CNF branch targets are registered (Python _workflow.py:272-278,
        // the isinstance(router, BranchRouter) arm).
        struct Branchy;
        #[async_trait::async_trait]
        impl Selector for Branchy {
            async fn select(&self) -> Result<Vec<String>, BaseError> {
                Ok(vec!["t1".into()])
            }
            fn branch_targets(&self) -> Option<HashSet<String>> {
                Some(HashSet::from(["t1".to_string(), "t2".to_string()]))
            }
        }
        wf.add_conditional_connection("b", Arc::new(Branchy))
            .expect("branch selector ok");
        assert_eq!(
            wf.graph().branch_targets_of("b"),
            Some(&HashSet::from(["t1".to_string(), "t2".to_string()]))
        );
    }

    #[test]
    fn add_workflow_comp_spec_survives_a_failed_graph_registration() {
        // Python order: spec write happens BEFORE add_component — a failing
        // graph registration (duplicate node id) leaves the spec entry.
        let mut wf = base_workflow();
        wf.add_workflow_comp("c1", &StubComposable, AddWorkflowCompArgs::default())
            .expect("first");
        let err = wf
            .add_workflow_comp("c1", &StubComposable, AddWorkflowCompArgs::default())
            .err()
            .expect("duplicate node must error");
        assert!(err.to_string().contains("already exist"), "{err}");
        assert!(spec_of(&wf).comp_configs.contains_key("c1"));
    }

    // ---- execute_single_component (_workflow.py:55-140) ----

    /// `test_workflow.py:1633`'s `CustomComponent`: `invoke` ignores its
    /// inputs and returns a fixed payload, so the assertion isolates the
    /// helper's plumbing (vertex init → call → state → `get_outputs`).
    #[derive(Clone)]
    struct SingleComponent;

    #[async_trait::async_trait]
    impl crate::workflow::components::ComponentExecutable for SingleComponent {
        async fn invoke(
            &self,
            _inputs: Value,
            _session: crate::session::node_session_api::NodeSessionApi,
            _ctx: Option<&Value>,
        ) -> Result<Value, BaseError> {
            Ok(json!({"result": "result"}))
        }
    }

    impl ComponentComposable for SingleComponent {
        fn to_executable(&self) -> Arc<dyn Executable> {
            Arc::new(self.clone())
        }
    }

    /// Stand-in for Python's carrier `create_workflow_session()`
    /// (`session/workflow.py:50`) — the port has no carrier type (see
    /// `workflow/workflow.rs`'s divergences); `execute_single_component` only
    /// reads `session_id()`, so a bare [`WorkflowSession`] with a fresh UUID
    /// (Python `str(uuid.uuid4())`) is the whole contract.
    fn create_workflow_session() -> Arc<dyn BaseSession> {
        Arc::new(WorkflowSession::new(
            None,
            None,
            Some(&uuid::Uuid::new_v4().to_string()),
            None,
            None,
        ))
    }

    #[tokio::test]
    async fn execute_single_component_returns_the_components_output() {
        // test_workflow.py:1633 test_single_component_execution, 1:1.
        let result = execute_single_component(
            "test_component",
            create_workflow_session(),
            &SingleComponent,
            json!({"a": "测试输入", "b": "测试输入2"}),
            Some(json!({"a": "${a}", "b": "${b}"})),
            Some(json!({"result": "${result}"})),
            None,
        )
        .await
        .expect("execute_single_component");
        assert_eq!(result, json!({"result": "result"}));
    }

    // ---- C37: the drawable hooks (_workflow.py:152-156, 196-290) ----

    #[test]
    fn drawable_gate_matches_pythons_env_test() {
        let _guard = crate::workflow::base::drawable_env_guard();
        // `os.environ.get(WORKFLOW_DRAWABLE, "false").lower() == "true"` —
        // unset is off, a case-folded "true" is on, anything else (including
        // "1") is off, and nothing is trimmed.
        let previous = std::env::var(WORKFLOW_DRAWABLE).ok();
        std::env::remove_var(WORKFLOW_DRAWABLE);
        assert!(!workflow_drawable_enabled());
        std::env::set_var(WORKFLOW_DRAWABLE, "TRUE");
        assert!(workflow_drawable_enabled());
        std::env::set_var(WORKFLOW_DRAWABLE, "True");
        assert!(workflow_drawable_enabled());
        std::env::set_var(WORKFLOW_DRAWABLE, "1");
        assert!(!workflow_drawable_enabled());
        std::env::set_var(WORKFLOW_DRAWABLE, " true ");
        assert!(!workflow_drawable_enabled());
        match previous {
            Some(value) => std::env::set_var(WORKFLOW_DRAWABLE, value),
            None => std::env::remove_var(WORKFLOW_DRAWABLE),
        }
    }

    #[test]
    fn drawable_gate_is_read_at_construction_and_the_hooks_dual_write() {
        // `_workflow.py:152-156`: the env is read **once**, in the
        // constructor — so a flip after construction changes nothing, and the
        // engine that saw the gate on keeps drawing for its whole life.
        let _guard = crate::workflow::base::drawable_env_guard();
        let previous = std::env::var(WORKFLOW_DRAWABLE).ok();
        std::env::set_var(WORKFLOW_DRAWABLE, "true");
        let mut wf = base_workflow();
        std::env::remove_var(WORKFLOW_DRAWABLE);

        wf.add_workflow_comp("c1", &StubComposable, AddWorkflowCompArgs::default())
            .expect("add c1");
        wf.add_workflow_comp("c2", &StubComposable, AddWorkflowCompArgs::default())
            .expect("add c2");
        wf.start_comp("c1").expect("start");
        wf.end_comp("c2").expect("end");
        wf.add_connection(EdgeSource::Single("c1".into()), "c2")
            .expect("edge");
        wf.add_stream_connection("c1", "c2").expect("stream edge");
        wf.add_conditional_connection("c2", Arc::new(FnSelector(|| vec!["c2".to_string()])))
            .expect("conditional edge");

        let graph = wf.drawable().expect("gate on at construction").get_graph();
        // `add_node` allocates in insertion order — the renderer's node ids
        // depend on it.
        assert_eq!(
            graph.nodes.keys().cloned().collect::<Vec<_>>(),
            vec!["c1".to_string(), "c2".to_string()]
        );
        assert_eq!(graph.start_nodes, vec!["c1".to_string()]);
        assert_eq!(graph.end_nodes, vec!["c2".to_string()]);
        assert!(graph.break_nodes.is_empty());
        // c1→c2 three times: the plain edge, the stream edge (same ids, the
        // `streaming` flag is the only difference), and nothing at all from
        // the conditional one (a plain selector declares no drawable targets).
        assert_eq!(graph.edges.len(), 2);
        assert_eq!(graph.edges[0].source, "c1");
        assert_eq!(graph.edges[0].target.as_deref(), Some("c2"));
        assert!(!graph.edges[0].streaming);
        assert!(graph.edges[1].streaming);
        assert!(!graph.edges[1].conditional);

        // An engine built while the gate was off never grows one.
        let plain = base_workflow();
        assert!(plain.drawable().is_none());
        match previous {
            Some(value) => std::env::set_var(WORKFLOW_DRAWABLE, value),
            None => std::env::remove_var(WORKFLOW_DRAWABLE),
        }
    }
}
