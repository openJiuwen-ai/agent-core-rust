//! The user-facing graph assembler (Python `openjiuwen.core.graph.graph`).
//!
//! # Origin
//!
//! Ported from `graph.py` (v0.1.19). Python's `Graph` ABC (`graph/base.py`)
//! is ruled noport (C14, `executable.rs` docs) — [`PregelGraph`] is the only
//! implementation, so it stands alone as a concrete struct. The file lands in
//! three commits:
//!
//! | Python (`graph.py`) | Rust | Commit |
//! |---|---|---|
//! | `Branch` + `PregelGraph.__init__`/`start_node`/`_validate_node_id`/`end_node`/`add_node`/`get_nodes`/`add_edge`/`add_conditional_edges`/`register_branch_targets` + `_get_callable_name` (52-143, 361-367) | struct + assembly API + [`EdgeSource`] | C20 |
//! | `_forward_reachable`/`_build_branch_parent`/`_branch_root`/`_resolve_barrier_groups` (145-237) | CNF barrier-group reduction | C21 |
//! | `compile`/`_compile`/`reset` + `CompiledGraph` (239-358) | compile + the runnable wrapper | C22 |
//!
//! # Divergences (documented)
//!
//! - **Router names dropped.** Python keys each source's routers by callable
//!   name (`_get_callable_name`, graph.py:361-367 — `__name__`, class name,
//!   then `repr`; Java uses `getClass().getSimpleName()`), so re-registering a
//!   same-named router overwrites (graph.py:130-131). Rust bans reflection and
//!   the name is never read (`_compile` iterates values only, graph.py:300-302),
//!   so [`PregelGraph::branches`] holds an insertion-ordered [`Vec`] of
//!   routers per source: re-registration **appends** where Python would
//!   overwrite.
//! - **`Branch` dataclass dropped** (graph.py:52-54) — a single-field wrapper
//!   around `condition`; the [`Router`] is stored directly.
//! - **`node is None` / `router is None` guards unportable** (graph.py:88-89,
//!   126-128) — the parameter types already exclude `None`.
//! - **Error construction.** Python `build_error(status, node_id=…, reason=…)`
//!   passes every kwarg as a template param and lets the StatusCode template
//!   render the message; Rust mirrors this with
//!   [`build_error_with_kv`](crate::common::exception::build_error_with_kv)
//!   and an empty message (which triggers `render_message`). The edge
//!   template's `{target_id}` placeholder has no matching param — Python
//!   passes `target_node_id` (graph.py:105-118) — so both render
//!   `<missing:target_id>`; kept as-is.
//! - **Upstream typo preserved**: `"source_node_is is None or empty"`
//!   (graph.py:125, missing `_id`).
//! - **Chaining.** Python's `Self`-returning chain with exceptions becomes
//!   `Result<&mut Self, BaseError>` chained with `?`;
//!   [`register_branch_targets`](PregelGraph::register_branch_targets) never
//!   fails in Python, so it returns `&mut Self` bare.
//! - **`get_nodes` lends the map** instead of copying it (graph.py:100-101);
//!   the shared borrow grants the same no-external-mutation guarantee.
//! - The `pregel`/`checkpointer`/`session` fields are written and read from
//!   `compile` (C22, graph.py:258-264); they sit `#[allow(dead_code)]` until
//!   then.
//! - **CNF determinism (C21).** Python's `_resolve_barrier_groups` iterates
//!   hash-randomised sets (`all_predecessors`, `branch_groups`), so the
//!   result *list order* is nondeterministic per process; Rust pins
//!   first-encounter order (`IndexSet`/`IndexMap`). The observable contract
//!   is the group **set** — compile (C22) consumes the groups
//!   order-insensitively.
//! - **Barrier edges are opaque to reachability (C21).** `forward_reachable`
//!   follows Single-source edges only — Python's `src == node` (graph.py:154)
//!   never matches a list; the design draft's Many branch was a draft bug,
//!   corrected in the design doc. Python's vacuous `isinstance(tgt, str)`
//!   (tgt is always a str) is dropped, and a cyclic `branch_parent` map
//!   loops forever in both implementations (no guard added).
//! - Python's `test_barrier_cnf.py` mocks `_resolve_barrier_groups` **without
//!   Step 5** (the nested-branch hoisting, test_barrier_cnf.py:174-216); the
//!   seven ported tests exercise the real implementation (identical for
//!   non-nested topologies), and nested hoisting gets Rust-native coverage.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;

use indexmap::{IndexMap, IndexSet};
use serde_json::{json, Value};

use crate::common::exception::{build_error_with_kv, BaseError, StatusCode};
use crate::graph::executable::{Executable, Router};
use crate::graph::pregel::constants::{END, START};
use crate::graph::pregel::Pregel;
use crate::graph::vertex::Vertex;
use crate::session::internal::BaseSession;
use crate::store::checkpoint::SharedCheckpointer;

/// Python's `Union[str, list[str]]` edge-source argument (design §7.1).
///
/// The distinction is load-bearing: `start_node`/`end_node` register their
/// synthetic edges as single-element **lists** (graph.py:71/83), and compile
/// (C22) treats a list source as one barrier member per element.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EdgeSource {
    /// A plain `str` source.
    Single(String),
    /// A `list[str]` source (barrier members / synthetic START·END edges).
    Many(Vec<String>),
}

impl EdgeSource {
    /// Python truthiness (`if not source_node_id`, graph.py:104): `""` and
    /// `[]` are both falsy.
    fn is_empty(&self) -> bool {
        match self {
            EdgeSource::Single(s) => s.is_empty(),
            EdgeSource::Many(v) => v.is_empty(),
        }
    }

    /// The `source_id` error param — Python passes the str/list through
    /// as-is (graph.py:105/111/116).
    fn to_param(&self) -> Value {
        match self {
            EdgeSource::Single(s) => json!(s),
            EdgeSource::Many(v) => json!(v),
        }
    }
}

/// The user-facing graph assembler (Python `PregelGraph`, graph.py:57).
///
/// Nodes, edges and branches accumulate here until `compile` (C22) hands
/// them to [`PregelBuilder`](crate::graph::pregel::PregelBuilder).
pub struct PregelGraph {
    /// Python `self.pregel` — the compiled engine, reused across `compile`
    /// calls (graph.py:60/258-264; populated in C22).
    #[allow(dead_code)] // read from C22 (`compile`/`CompiledGraph`)
    pregel: Option<Arc<Pregel>>,
    /// Python `self.edges` — raw `(source, target)` pairs in registration
    /// order (graph.py:61).
    edges: Vec<(EdgeSource, String)>,
    /// Python `self.waits` — `wait_for_all` node ids (graph.py:62).
    waits: HashSet<String>,
    /// Python `self.nodes` (graph.py:63); `IndexMap` keeps registration
    /// order (Python dict semantics) — compile iterates it.
    nodes: IndexMap<String, Arc<Vertex>>,
    /// Python `self.branches` — routers per source node in registration
    /// order (graph.py:64; naming divergence in the module docs).
    branches: IndexMap<String, Vec<Router>>,
    /// Python `self.branch_targets` (graph.py:65) — feeds the CNF reduction
    /// (C21).
    branch_targets: IndexMap<String, HashSet<String>>,
    /// Python `self.checkpointer` (graph.py:66; populated in C22).
    #[allow(dead_code)] // read from C22 (`compile`)
    checkpointer: Option<SharedCheckpointer>,
    /// Python `self._session` (graph.py:67; populated in C22).
    #[allow(dead_code)] // read from C22 (`compile`)
    session: Option<Arc<dyn BaseSession>>,
}

impl PregelGraph {
    /// Python `PregelGraph()` (graph.py:59-67).
    pub fn new() -> Self {
        Self {
            pregel: None,
            edges: Vec::new(),
            waits: HashSet::new(),
            nodes: IndexMap::new(),
            branches: IndexMap::new(),
            branch_targets: IndexMap::new(),
            checkpointer: None,
            session: None,
        }
    }

    /// Python `start_node` (graph.py:69-72) — `[START] → node_id`.
    pub fn start_node(&mut self, node_id: &str) -> Result<&mut Self, BaseError> {
        self.validate_node_id(node_id)?;
        self.add_edge(EdgeSource::Many(vec![START.to_string()]), node_id)?;
        Ok(self)
    }

    /// Python `_validate_node_id` (graph.py:74-76).
    fn validate_node_id(&self, node_id: &str) -> Result<(), BaseError> {
        if node_id.is_empty() {
            return Err(build_error_with_kv(
                StatusCode::PregelGraphNodeIdInvalid,
                "",
                &[
                    ("node_id", json!(node_id)),
                    ("reason", json!("is None or empty")),
                ],
            ));
        }
        Ok(())
    }

    /// Python `end_node` (graph.py:78-84) — flag the vertex (if it exists;
    /// Python's `.get` silently skips unknown ids) and add `node_id → END`.
    pub fn end_node(&mut self, node_id: &str) -> Result<&mut Self, BaseError> {
        self.validate_node_id(node_id)?;
        if let Some(vertex) = self.nodes.get(node_id) {
            vertex.set_end_node(true);
        }
        self.add_edge(EdgeSource::Many(vec![node_id.to_string()]), END)?;
        Ok(self)
    }

    /// Python `add_node` (graph.py:86-98) — wrap `node` in a [`Vertex`] and
    /// register it. Python's `node is None` guard (graph.py:88-89) is
    /// unportable (module docs).
    pub fn add_node(
        &mut self,
        node_id: &str,
        node: Arc<dyn Executable>,
        wait_for_all: bool,
    ) -> Result<&mut Self, BaseError> {
        self.validate_node_id(node_id)?;
        if self.nodes.contains_key(node_id) {
            return Err(build_error_with_kv(
                StatusCode::PregelGraphNodeIdInvalid,
                "",
                &[
                    ("node_id", json!(node_id)),
                    ("reason", json!("already exist, can not add again")),
                ],
            ));
        }
        let vertex = Arc::new(Vertex::new(node_id, node));
        self.nodes.insert(node_id.to_string(), vertex);
        if wait_for_all {
            self.waits.insert(node_id.to_string());
        }
        Ok(self)
    }

    /// Python `get_nodes` (graph.py:100-101) — Python copies the dict; Rust
    /// lends the shared borrow (module docs).
    pub fn get_nodes(&self) -> &IndexMap<String, Arc<Vertex>> {
        &self.nodes
    }

    /// Python `add_edge` (graph.py:103-120) — validate and record a raw edge
    /// (barrier semantics are resolved at compile time, C22).
    pub fn add_edge(
        &mut self,
        source: EdgeSource,
        target: impl Into<String>,
    ) -> Result<&mut Self, BaseError> {
        let target = target.into();
        let edge_invalid = |reason: &str| {
            build_error_with_kv(
                StatusCode::PregelGraphEdgeInvalid,
                "",
                &[
                    ("source_id", source.to_param()),
                    ("target_node_id", json!(target)),
                    ("reason", json!(reason)),
                ],
            )
        };
        if source.is_empty() {
            return Err(edge_invalid("source_node_id is None or empty"));
        }
        if let EdgeSource::Many(items) = &source {
            if items.iter().any(|item| item.is_empty()) {
                return Err(edge_invalid("source_node_id list has None or empty"));
            }
        }
        if target.is_empty() {
            return Err(edge_invalid("target_node_id is None or empty"));
        }
        self.edges.push((source, target));
        Ok(self)
    }

    /// Python `add_conditional_edges` (graph.py:122-132) — attach a router to
    /// `source_node_id`. Python's `router is None` guard (graph.py:126-128)
    /// is unportable; routers accumulate per source (module docs).
    pub fn add_conditional_edges(
        &mut self,
        source_node_id: &str,
        router: Router,
    ) -> Result<&mut Self, BaseError> {
        if source_node_id.is_empty() {
            return Err(build_error_with_kv(
                StatusCode::PregelGraphConditionEdgeInvalid,
                "",
                &[
                    ("source_id", json!(source_node_id)),
                    // Upstream typo ("source_node_is"), preserved verbatim.
                    ("reason", json!("source_node_is is None or empty")),
                ],
            ));
        }
        self.branches
            .entry(source_node_id.to_string())
            .or_default()
            .push(router);
        Ok(self)
    }

    /// Python `register_branch_targets` (graph.py:134-143) — register the
    /// possible targets of a branch node; the CNF reduction (C21) queries
    /// this to merge mutually-exclusive predecessors into OR-groups.
    ///
    /// Registers only when the id is non-empty and more than one target
    /// exists; `targets` non-emptiness is implied by `len > 1` (Python's
    /// redundant middle check, kept for line fidelity).
    pub fn register_branch_targets(
        &mut self,
        branch_node_id: &str,
        targets: HashSet<String>,
    ) -> &mut Self {
        if !branch_node_id.is_empty() && !targets.is_empty() && targets.len() > 1 {
            self.branch_targets.insert(branch_node_id.to_string(), targets);
        }
        self
    }

    // ---- CNF reduction (graph.py:145-237; the capability Java lost) ----

    /// Python `_forward_reachable` (graph.py:145-157) — BFS from `start`
    /// along **Single-source edges only**: Python's `src == node`
    /// (graph.py:154) is always `False` for a list source, so barrier edges
    /// are opaque to reachability. Python's `isinstance(tgt, str)` is vacuous
    /// (tgt is always a str) and dropped.
    fn forward_reachable(&self, start: &str) -> HashSet<String> {
        let mut visited = HashSet::new();
        let mut queue = VecDeque::from([start.to_string()]);
        while let Some(node) = queue.pop_front() {
            if !visited.insert(node.clone()) {
                continue;
            }
            for (src, tgt) in &self.edges {
                if let EdgeSource::Single(s) = src {
                    if s == &node && !visited.contains(tgt) {
                        queue.push_back(tgt.clone());
                    }
                }
            }
        }
        visited
    }

    /// Python `_build_branch_parent` (graph.py:159-171) — map nested branch
    /// nodes to their parent branch node: when a branch exit target is itself
    /// a branch node, terminals under the inner branch belong to the outer
    /// branch path that enters it.
    fn build_branch_parent(&self) -> HashMap<String, String> {
        let nested: HashSet<&String> = self
            .branch_targets
            .keys()
            .chain(self.branches.keys())
            .collect();
        let mut parent = HashMap::new();
        for (branch_node_id, targets) in &self.branch_targets {
            for target in targets {
                if nested.contains(target) {
                    parent.insert(target.clone(), branch_node_id.clone());
                }
            }
        }
        parent
    }

    /// Python `_branch_root` (graph.py:173-178) — walk up to the outermost
    /// branch ancestor. A cyclic parent map loops forever in Python too; no
    /// guard added (module docs).
    fn branch_root(branch_node_id: &str, branch_parent: &HashMap<String, String>) -> String {
        let mut root = branch_node_id.to_string();
        while let Some(p) = branch_parent.get(&root) {
            root = p.clone();
        }
        root
    }

    /// Python `_resolve_barrier_groups` (graph.py:180-237) — resolve mutually
    /// exclusive predecessors into CNF OR-groups. Consumer perspective: for
    /// each branch target, BFS the forward-reachable set, then decide which
    /// predecessors are exclusive to a single branch (OR-group candidates)
    /// vs shared/standalone. Nested branch nodes are hoisted to their root
    /// branch ancestor so inner-branch terminals merge with the outer
    /// branch's sibling exits instead of being AND-ed across levels.
    ///
    /// Six steps, aligned line by line (graph.py:196-237). `target_id` is
    /// part of the Python signature but unused there too (graph.py:181).
    ///
    /// Ownership counts `(branch_id, target)` **pairs**, not distinct
    /// branches (graph.py:204/220-221): a predecessor reachable from two
    /// targets of the *same* branch is standalone, not OR-grouped.
    fn resolve_barrier_groups(
        &self,
        _target_id: &str,
        source_list: Vec<HashSet<String>>,
    ) -> Vec<HashSet<String>> {
        if self.branch_targets.is_empty() || source_list.is_empty() {
            return source_list;
        }

        // Step 1: collect all direct predecessors (graph.py:196-199).
        // `IndexSet`: Python iterates a hash-randomised set (the result list
        // order is nondeterministic per process); Rust pins first-encounter
        // order — the observable contract is the group SET (module docs).
        let mut all_predecessors: IndexSet<String> = IndexSet::new();
        for g in &source_list {
            all_predecessors.extend(g.iter().cloned());
        }

        // Step 2: BFS forward search from each branch target (graph.py:201-205).
        let mut reachable: HashMap<(String, String), HashSet<String>> = HashMap::new();
        for (branch_id, targets) in &self.branch_targets {
            for target in targets {
                reachable.insert(
                    (branch_id.clone(), target.clone()),
                    self.forward_reachable(target),
                );
            }
        }

        // Step 3: which (branch, target) paths reach each predecessor
        // (graph.py:207-213).
        let mut pred_info: HashMap<String, HashSet<(String, String)>> = HashMap::new();
        for p in &all_predecessors {
            let mut owned = HashSet::new();
            for (key, nodes) in &reachable {
                if nodes.contains(p) {
                    owned.insert(key.clone());
                }
            }
            pred_info.insert(p.clone(), owned);
        }

        // Step 4: single-pair predecessors group under their branch (OR-group
        // candidates); the rest stay standalone single-element AND-groups
        // (graph.py:215-225). `IndexMap` keeps first-encounter order
        // (Python's defaultdict insertion order).
        let mut branch_groups: IndexMap<String, HashSet<String>> = IndexMap::new();
        let mut standalone: Vec<HashSet<String>> = Vec::new();
        for p in &all_predecessors {
            let branches = &pred_info[p];
            if branches.len() == 1 {
                // len()==1 guarantees Some; the miss arm is unreachable but
                // keeps the mapping panic-free.
                if let Some((bid, _)) = branches.iter().next() {
                    branch_groups.entry(bid.clone()).or_default().insert(p.clone());
                }
            } else {
                standalone.push(HashSet::from([p.clone()]));
            }
        }

        // Step 5: hoist nested branch groups to root ancestors (graph.py:227-231).
        let branch_parent = self.build_branch_parent();
        let mut root_merged: IndexMap<String, HashSet<String>> = IndexMap::new();
        for (bid, preds) in branch_groups {
            let root = Self::branch_root(&bid, &branch_parent);
            root_merged.entry(root).or_default().extend(preds);
        }

        // Step 6: assemble; fall back to the input when empty (graph.py:233-237).
        let mut result: Vec<HashSet<String>> =
            root_merged.into_values().filter(|g| !g.is_empty()).collect();
        result.extend(standalone);
        if result.is_empty() {
            source_list
        } else {
            result
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::pregel::router::FnSelector;

    /// Minimal `Executable` double — every `on_*` has an `Err` default
    /// (C14), and the assembly API never invokes the node.
    struct NoopExecutable;

    #[async_trait::async_trait]
    impl Executable for NoopExecutable {}

    fn exe() -> Arc<dyn Executable> {
        Arc::new(NoopExecutable)
    }

    fn router() -> Router {
        Arc::new(FnSelector(|| vec!["b".to_string()]))
    }

    /// `Result::expect_err` needs `&mut PregelGraph: Debug`; the C19
    /// manager-test pattern (explicit match) instead.
    fn unwrap_err(result: Result<&mut PregelGraph, BaseError>) -> BaseError {
        match result {
            Ok(_) => panic!("expected an error"),
            Err(e) => e,
        }
    }

    #[test]
    fn new_starts_empty() {
        let g = PregelGraph::new();
        assert!(g.edges.is_empty());
        assert!(g.waits.is_empty());
        assert!(g.nodes.is_empty());
        assert!(g.branches.is_empty());
        assert!(g.branch_targets.is_empty());
    }

    #[test]
    fn start_node_adds_a_many_start_edge() {
        let mut g = PregelGraph::new();
        g.start_node("a").expect("start_node");
        // [START] — a single-element LIST (graph.py:71), not Single(START).
        assert_eq!(
            g.edges,
            vec![(EdgeSource::Many(vec![START.to_string()]), "a".to_string())]
        );
    }

    #[test]
    fn start_node_rejects_empty_id() {
        let mut g = PregelGraph::new();
        let err = unwrap_err(g.start_node(""));
        assert_eq!(err.status(), StatusCode::PregelGraphNodeIdInvalid);
        // Template-rendered message (Python's msg=None path).
        assert_eq!(
            err.message(),
            "node id is invalid, node_id=, error='is None or empty'"
        );
        assert_eq!(
            err.params().get("reason"),
            Some(&json!("is None or empty"))
        );
    }

    #[test]
    fn end_node_flags_existing_vertex_and_adds_end_edge() {
        let mut g = PregelGraph::new();
        g.add_node("a", exe(), false).expect("add_node");
        g.end_node("a").expect("end_node");
        assert!(g.nodes["a"].is_end_node());
        assert_eq!(
            g.edges,
            vec![(EdgeSource::Many(vec!["a".to_string()]), END.to_string())]
        );
    }

    #[test]
    fn end_node_without_vertex_still_adds_the_edge() {
        // Python's .get() silently skips unknown ids (graph.py:80-82).
        let mut g = PregelGraph::new();
        g.end_node("ghost").expect("end_node");
        assert_eq!(g.edges.len(), 1);
        assert!(!g.nodes.contains_key("ghost"));
    }

    #[test]
    fn add_node_registers_the_vertex() {
        let mut g = PregelGraph::new();
        g.add_node("a", exe(), false).expect("add_node");
        let nodes = g.get_nodes();
        assert_eq!(nodes.len(), 1);
        assert_eq!(nodes["a"].node_id(), "a");
        assert!(!nodes["a"].is_end_node());
    }

    #[test]
    fn add_node_rejects_duplicate() {
        let mut g = PregelGraph::new();
        g.add_node("a", exe(), false).expect("add_node");
        let err = unwrap_err(g.add_node("a", exe(), false));
        assert_eq!(err.status(), StatusCode::PregelGraphNodeIdInvalid);
        assert_eq!(
            err.message(),
            "node id is invalid, node_id=a, error='already exist, can not add again'"
        );
        assert_eq!(err.params().get("node_id"), Some(&json!("a")));
    }

    #[test]
    fn add_node_wait_for_all_records_the_wait() {
        let mut g = PregelGraph::new();
        g.add_node("a", exe(), true).expect("add_node");
        g.add_node("b", exe(), false).expect("add_node");
        assert!(g.waits.contains("a"));
        assert!(!g.waits.contains("b"));
    }

    #[test]
    fn add_edge_stores_single_and_many_in_order() {
        let mut g = PregelGraph::new();
        g.add_edge(EdgeSource::Single("a".to_string()), "b")
            .expect("single");
        g.add_edge(
            EdgeSource::Many(vec!["a".to_string(), "c".to_string()]),
            "d",
        )
        .expect("many");
        assert_eq!(
            g.edges,
            vec![
                (EdgeSource::Single("a".to_string()), "b".to_string()),
                (
                    EdgeSource::Many(vec!["a".to_string(), "c".to_string()]),
                    "d".to_string()
                ),
            ]
        );
    }

    #[test]
    fn add_edge_rejects_empty_single_source() {
        let mut g = PregelGraph::new();
        let err = unwrap_err(g.add_edge(EdgeSource::Single(String::new()), "b"));
        assert_eq!(err.status(), StatusCode::PregelGraphEdgeInvalid);
        assert_eq!(
            err.message(),
            "edge is invalid, source_id=, target_id=<missing:target_id>, \
             error='source_node_id is None or empty'"
        );
    }

    #[test]
    fn add_edge_rejects_empty_many_source() {
        let mut g = PregelGraph::new();
        let err = unwrap_err(g.add_edge(EdgeSource::Many(Vec::new()), "b"));
        assert_eq!(err.status(), StatusCode::PregelGraphEdgeInvalid);
        assert_eq!(err.params().get("source_id"), Some(&json!([])));
    }

    #[test]
    fn add_edge_rejects_empty_list_item() {
        let mut g = PregelGraph::new();
        let err = unwrap_err(
            g.add_edge(EdgeSource::Many(vec!["a".to_string(), String::new()]), "b"),
        );
        assert_eq!(err.status(), StatusCode::PregelGraphEdgeInvalid);
        assert!(err
            .message()
            .contains("source_node_id list has None or empty"));
        // The list rides in the params as-is (graph.py:111).
        assert_eq!(err.params().get("source_id"), Some(&json!(["a", ""])));
    }

    #[test]
    fn add_edge_rejects_empty_target() {
        let mut g = PregelGraph::new();
        let err = unwrap_err(g.add_edge(EdgeSource::Single("a".to_string()), ""));
        assert_eq!(err.status(), StatusCode::PregelGraphEdgeInvalid);
        assert!(err.message().contains("target_node_id is None or empty"));
        // Python's template/name mismatch renders verbatim (module docs).
        assert!(err.message().contains("target_id=<missing:target_id>"));
    }

    #[test]
    fn add_conditional_edges_accumulates_routers_per_source() {
        let mut g = PregelGraph::new();
        g.add_conditional_edges("a", router()).expect("first");
        g.add_conditional_edges("a", router()).expect("second");
        g.add_conditional_edges("b", router()).expect("other source");
        // Python would overwrite on the same callable name; Rust appends
        // (module docs).
        assert_eq!(g.branches["a"].len(), 2);
        assert_eq!(g.branches["b"].len(), 1);
    }

    #[test]
    fn add_conditional_edges_rejects_empty_source_with_upstream_typo() {
        let mut g = PregelGraph::new();
        let err = unwrap_err(g.add_conditional_edges("", router()));
        assert_eq!(err.status(), StatusCode::PregelGraphConditionEdgeInvalid);
        // "source_node_is" — upstream typo preserved (graph.py:125).
        assert_eq!(
            err.message(),
            "condition edge is invalid, source_id=, error='source_node_is is None or empty'"
        );
    }

    #[test]
    fn register_branch_targets_requires_multiple_targets() {
        let mut g = PregelGraph::new();
        g.register_branch_targets("br", HashSet::from(["x".to_string(), "y".to_string()]));
        assert!(g.branch_targets.contains_key("br"));

        // Single target / empty id / empty set are all no-ops (graph.py:141).
        g.register_branch_targets("br2", HashSet::from(["x".to_string()]));
        g.register_branch_targets("", HashSet::from(["x".to_string(), "y".to_string()]));
        g.register_branch_targets("br3", HashSet::new());
        assert!(!g.branch_targets.contains_key("br2"));
        assert!(!g.branch_targets.contains_key(""));
        assert!(!g.branch_targets.contains_key("br3"));
    }

    #[test]
    fn assembly_calls_chain_through_result() {
        // Python's Self-chaining; Rust chains through `?`/expect.
        let mut g = PregelGraph::new();
        g.add_node("a", exe(), false)
            .expect("add_node")
            .add_edge(EdgeSource::Single("a".to_string()), "b")
            .expect("add_edge")
            .start_node("a")
            .expect("start_node")
            .end_node("a")
            .expect("end_node");
        g.add_conditional_edges("a", router())
            .expect("add_conditional_edges")
            .register_branch_targets("a", HashSet::from(["x".to_string(), "y".to_string()]));
        assert_eq!(g.edges.len(), 3); // a→b, [START]→a, [a]→END
        assert!(g.nodes["a"].is_end_node());
    }

    // ---- CNF reduction (test_barrier_cnf.py:156-313, 1:1; the Python side
    // mocks the logic without Step 5 — these run the real implementation) ----

    fn set(items: &[&str]) -> HashSet<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    fn cnf_graph(edges: &[(&str, &str)], branch_targets: &[(&str, &[&str])]) -> PregelGraph {
        let mut g = PregelGraph::new();
        for (s, t) in edges {
            g.add_edge(EdgeSource::Single(s.to_string()), t.to_string())
                .expect("add_edge");
        }
        for (bid, targets) in branch_targets {
            g.register_branch_targets(bid, set(targets));
        }
        g
    }

    /// test_barrier_cnf.py:218-221 — no branch_targets → passthrough.
    #[test]
    fn resolve_no_branch_targets_passthrough() {
        let g = cnf_graph(&[], &[]);
        let result = g.resolve_barrier_groups(
            "end",
            vec![set(&["A"]), set(&["B"]), set(&["C"])],
        );
        assert_eq!(result, vec![set(&["A"]), set(&["B"]), set(&["C"])]);
    }

    /// test_barrier_cnf.py:223-234 — same-branch predecessors merge into one
    /// OR-group.
    #[test]
    fn resolve_branch_targets_merge_or_group() {
        let g = cnf_graph(
            &[
                ("branch_1", "LLM_1"),
                ("branch_1", "LLM_2"),
                ("LLM_1", "end"),
                ("LLM_2", "end"),
            ],
            &[("branch_1", &["LLM_1", "LLM_2"])],
        );
        let result = g.resolve_barrier_groups(
            "end",
            vec![set(&["LLM_1"]), set(&["LLM_2"])],
        );
        assert_eq!(result.len(), 1);
        assert_eq!(result[0], set(&["LLM_1", "LLM_2"]));
    }

    /// test_barrier_cnf.py:236-256 — branch nodes + standalone node →
    /// OR-group + standalone group.
    #[test]
    fn resolve_branch_with_standalone_node() {
        let g = cnf_graph(
            &[
                ("branch_1", "LLM_1"),
                ("branch_1", "LLM_2"),
                ("LLM_1", "end"),
                ("LLM_2", "end"),
                ("LLM_3", "end"),
            ],
            &[("branch_1", &["LLM_1", "LLM_2"])],
        );
        let result = g.resolve_barrier_groups(
            "end",
            vec![set(&["LLM_1"]), set(&["LLM_2"]), set(&["LLM_3"])],
        );
        assert_eq!(result.len(), 2);
        let or_groups: Vec<_> = result.iter().filter(|g| g.len() > 1).collect();
        let standalone: Vec<_> = result.iter().filter(|g| g.len() == 1).collect();
        assert_eq!(or_groups.len(), 1);
        assert_eq!(or_groups[0], &set(&["LLM_1", "LLM_2"]));
        assert_eq!(standalone.len(), 1);
        assert_eq!(standalone[0], &set(&["LLM_3"]));
    }

    /// test_barrier_cnf.py:258-280 — two independent branches converging →
    /// two OR-groups (sorted comparison; Python sorts too).
    #[test]
    fn resolve_multiple_independent_branches() {
        let g = cnf_graph(
            &[
                ("branch_1", "A"),
                ("branch_1", "B"),
                ("branch_2", "C"),
                ("branch_2", "D"),
                ("A", "end"),
                ("B", "end"),
                ("C", "end"),
                ("D", "end"),
            ],
            &[("branch_1", &["A", "B"]), ("branch_2", &["C", "D"])],
        );
        let result = g.resolve_barrier_groups(
            "end",
            vec![set(&["A"]), set(&["B"]), set(&["C"]), set(&["D"])],
        );
        assert_eq!(result.len(), 2);
        let mut sorted: Vec<Vec<String>> = result
            .into_iter()
            .map(|g| {
                let mut v: Vec<String> = g.into_iter().collect();
                v.sort();
                v
            })
            .collect();
        sorted.sort();
        assert_eq!(sorted, vec![vec!["A".to_string(), "B".to_string()], vec!["C".to_string(), "D".to_string()]]);
    }

    /// test_barrier_cnf.py:282-295 — only some branch targets connect to the
    /// consumer → the rest are ignored.
    #[test]
    fn resolve_partial_branch_targets_to_end() {
        let g = cnf_graph(
            &[
                ("branch", "A"),
                ("branch", "B"),
                ("branch", "C"),
                ("A", "end"),
                ("B", "end"),
                ("C", "X"),
            ],
            &[("branch", &["A", "B", "C"])],
        );
        let result = g.resolve_barrier_groups("end", vec![set(&["A"]), set(&["B"])]);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0], set(&["A", "B"]));
    }

    /// test_barrier_cnf.py:297-300 — empty source_list → unchanged.
    #[test]
    fn resolve_empty_source_list() {
        let g = cnf_graph(&[], &[("b", &["A", "B"])]);
        let result = g.resolve_barrier_groups("end", vec![]);
        assert!(result.is_empty());
    }

    /// test_barrier_cnf.py:302-312 — BFS forward reachability.
    #[test]
    fn forward_reachable_bfs_follows_single_source_edges() {
        let g = cnf_graph(
            &[("start", "A"), ("A", "B"), ("B", "end"), ("start", "C")],
            &[],
        );
        assert_eq!(g.forward_reachable("A"), set(&["A", "B", "end"]));
        assert_eq!(g.forward_reachable("C"), set(&["C"]));
        assert_eq!(
            g.forward_reachable("start"),
            set(&["start", "A", "B", "C", "end"])
        );
    }

    // ---- Rust-native: the parts Python's mock never covered ----

    /// Step 5 (graph.py:227-231) — nested branch hoisting. The inner
    /// branch's dispatch edges are runtime (router) edges, absent from the
    /// static edge list, exactly the topology Python's docstring describes.
    #[test]
    fn resolve_hoists_nested_branch_groups_to_the_root_ancestor() {
        let g = cnf_graph(
            &[("A", "end"), ("C", "end"), ("D", "end")],
            &[("outer", &["A", "inner"]), ("inner", &["C", "D"])],
        );
        // build_branch_parent / branch_root in isolation.
        let parent = g.build_branch_parent();
        assert_eq!(parent, HashMap::from([("inner".to_string(), "outer".to_string())]));
        assert_eq!(PregelGraph::branch_root("inner", &parent), "outer");
        assert_eq!(PregelGraph::branch_root("outer", &parent), "outer");

        // Inner-branch terminals merge with the outer sibling exit into one
        // OR-group instead of being AND-ed across levels.
        let result = g.resolve_barrier_groups(
            "end",
            vec![set(&["A"]), set(&["C"]), set(&["D"])],
        );
        assert_eq!(result.len(), 1);
        assert_eq!(result[0], set(&["A", "C", "D"]));
    }

    /// Ownership counts (branch_id, target) **pairs** (graph.py:204), not
    /// distinct branches: a predecessor reachable from two targets of the
    /// same branch stays standalone.
    #[test]
    fn resolve_treats_same_branch_two_path_ownership_as_standalone() {
        let g = cnf_graph(
            &[
                ("X", "W"),
                ("Y", "W"),
                ("X", "end"),
                ("Y", "end"),
                ("W", "end"),
            ],
            &[("b", &["X", "Y"])],
        );
        let result = g.resolve_barrier_groups(
            "end",
            vec![set(&["X"]), set(&["Y"]), set(&["W"])],
        );
        // {X, Y} is the OR-group; W is reachable via both branch targets →
        // standalone AND-group (not merged into the OR-group).
        assert_eq!(result.len(), 2);
        let or_groups: Vec<_> = result.iter().filter(|g| g.len() > 1).collect();
        assert_eq!(or_groups.len(), 1);
        assert_eq!(or_groups[0], &set(&["X", "Y"]));
        assert!(result.contains(&set(&["W"])));
    }

    /// Barrier (list-source) edges are opaque to reachability — Python's
    /// `src == node` never matches a list (graph.py:154).
    #[test]
    fn forward_reachable_skips_barrier_edges() {
        let mut g = PregelGraph::new();
        g.add_edge(EdgeSource::Single("a".to_string()), "b")
            .expect("add_edge");
        g.add_edge(
            EdgeSource::Many(vec!["b".to_string(), "c".to_string()]),
            "end",
        )
        .expect("add_edge");
        // b→end rides a barrier edge: not followed.
        assert_eq!(g.forward_reachable("b"), set(&["b"]));
        assert_eq!(g.forward_reachable("a"), set(&["a", "b"]));
    }
}
