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

use std::collections::HashSet;
use std::sync::Arc;

use indexmap::IndexMap;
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
}
