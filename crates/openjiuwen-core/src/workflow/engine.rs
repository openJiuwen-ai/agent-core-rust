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
//! - **C26-C28**: the `BaseWorkflow` struct itself (component registration,
//!   compile, `invoke`/`stream`).
//!
//! Python implements these as `BaseWorkflow` methods; the engine struct
//! arrives in C26, so C24 keeps them as free functions over
//! [`WorkflowSpec`] — the C26 method will be a thin wrapper.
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

use std::collections::{BTreeSet, HashSet};

use indexmap::IndexMap;
use serde_json::json;

use crate::common::exception::{build_error_with_kv, BaseError, StatusCode};
use crate::graph::io::ComponentAbility;
use crate::graph::{EdgeSource, PregelGraph};
use crate::workflow::base::WorkflowCard;
use crate::workflow::config::WorkflowSpec;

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
pub fn source_to_target_map(source_map: &IndexMap<String, Vec<String>>) -> IndexMap<String, Vec<String>> {
    let mut target_map: IndexMap<String, Vec<String>> = IndexMap::new();
    for (source, targets) in source_map {
        for target in targets {
            target_map.entry(target.clone()).or_default().push(source.clone());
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
        if !user_provided.get(node).copied().unwrap_or(false)
            && topo.source_map.contains_key(node)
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
        if matches!(ability, ComponentAbility::Transform | ComponentAbility::Collect) {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::executable::Executable;
    use crate::graph::pregel::router::FnSelector;
    use crate::workflow::config::NodeSpec;
    use serde_json::json;
    use std::sync::Arc;

    /// A no-op executable — the graph fixture never runs it (only the
    /// reduction's branch/edge metadata is read).
    struct StubExecutable;
    impl Executable for StubExecutable {}

    fn spec_with(nodes: &[&str], edges: &[(&str, &[&str])], stream_edges: &[(&str, &[&str])]) -> WorkflowSpec {
        let mut spec = WorkflowSpec::default();
        for n in nodes {
            spec.comp_configs.insert(n.to_string(), NodeSpec::default());
        }
        for (src, tgts) in edges {
            spec.edges
                .insert(src.to_string(), tgts.iter().map(|t| t.to_string()).collect());
        }
        for (src, tgts) in stream_edges {
            spec.stream_edges
                .insert(src.to_string(), tgts.iter().map(|t| t.to_string()).collect());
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
        let spec = spec_with(
            &[],
            &[("a", &["b".as_ref()])],
            &[("c", &["d".as_ref()])],
        );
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
        assert!(msg.contains("  - connection: 'a' -> 'unregistered_node'"), "{msg}");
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
        assert!(msg.contains("  - stream_connection: 'a' -> 'ghost'"), "{msg}");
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
        spec.comp_configs.insert("b".to_string(), NodeSpec::default());
        spec.comp_configs.insert("c".to_string(), NodeSpec::default());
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
        assert_eq!(abilities_of(&spec, "lst"), vec![ComponentAbility::Stream, ComponentAbility::Invoke]);
        assert_eq!(abilities_of(&spec, "le"), vec![ComponentAbility::Collect]);
        // Rules 1-3 touch only the loop lists.
        assert!(abilities_of(&spec, "z").is_empty());
    }

    #[test]
    fn rule_4_stream_for_stream_out_with_regular_input() {
        let mut spec = spec_with(&["p"], &[], &[("p", &["c"])]);
        spec.edges.insert("s".to_string(), vec!["p".to_string()]);
        spec.comp_configs.insert("s".to_string(), NodeSpec::default());
        spec.comp_configs.insert("c".to_string(), NodeSpec::default());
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
        spec.comp_configs.insert("c".to_string(), NodeSpec::default());
        spec.start_nodes = vec!["start".to_string()];
        // p: stream out only, not a start node → STREAM (rule 6 elif).
        let topo = build_edge_topology(&spec);
        let up = get_user_provided_abilities(&spec);
        complete_stream_node_abilities(&mut spec, &topo, &up);
        assert_eq!(abilities_of(&spec, "p"), vec![ComponentAbility::Stream]);

        // A declared start node with stream out only gets nothing (elif arm).
        let mut spec2 = spec_with(&["start"], &[], &[("start", &["c"])]);
        spec2.comp_configs.insert("c".to_string(), NodeSpec::default());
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
        spec.comp_configs.insert("p".to_string(), NodeSpec::default());
        spec.comp_configs.insert("e".to_string(), NodeSpec::default());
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
        spec.comp_configs.insert("e".to_string(), NodeSpec::default());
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
        assert_eq!(abilities_of(&spec, "p"), vec![ComponentAbility::Stream, ComponentAbility::Invoke]);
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
            Some(&vec![vec![
                "p-stream".to_string(),
                "q-stream".to_string()
            ]])
        );
    }

    #[test]
    fn source_groups_missing_producer_comp_config_is_skipped() {
        // Python `comp_configs[pid]` would KeyError; Rust skips (module doc).
        let mut spec = spec_with(&["c"], &[], &[("ghost", &["c"])]);
        spec.comp_configs.insert("c".to_string(), NodeSpec::default());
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
            Some(&vec![vec![
                "x-stream".to_string(),
                "y-stream".to_string()
            ]])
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
            assert!(err.to_string().contains("src_comp_id cannot be empty or None"), "{err}");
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
}
