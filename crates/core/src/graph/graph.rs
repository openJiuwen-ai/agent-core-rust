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
//! - **`_session` late binding (C22).** Python's `after_step` closure reads
//!   `self._session` at call time (graph.py:244), so a re-`compile` with a new
//!   session retargets the callback of the already-built engine. Rust
//!   reproduces this with a shared `Arc<Mutex<Option<_>>>` slot both the
//!   struct and the closure hold.
//! - **`compile` returns `Result`** (graph.py:239 has no explicit error path,
//!   but Python propagates builder `KeyError`s — unregistered branch sources —
//!   naturally); the builder's typed errors take that path.
//! - **`InteractiveInput` travels as its serialized shape** (C22). Python's
//!   `isinstance(inputs, InteractiveInput)` (graph.py:327) has no Value-level
//!   equivalent; the exact-two-key rule
//!   ([`InteractiveInput::is_serialized_shape`]) is the discriminator
//!   (documented divergence in `interaction.rs`).
//! - **`_invoke` returns `Value::Null`** — Python's `_invoke` never returns
//!   the run result either (implicit `None`, graph.py:315-350); the workflow
//!   layer reads outputs from state (workflow.py:527-529).
//! - **Exception propagation after `post_workflow_execute`.** Python's
//!   in-memory checkpointer re-raises the exception out of the hook
//!   (inmemory.py:89); the Rust hook saves and returns `Ok` (`BaseError` is
//!   not `Clone`), so `CompiledGraph` propagates the held error itself after
//!   the hook succeeds.
//! - **Cancellation.** Python's outer `except CancelledError` posts
//!   `({}, None)` and re-raises; Rust's `GraphError::Cancelled` arm does the
//!   same. The Python debug log ("Pregel execution cancelled") maps to the
//!   `log` facade.
//! - **Non-object user inputs are skipped** in `commit_user_inputs`: the
//!   typed surface takes a `Map`, where Python's root `WorkflowState` would
//!   crash inside `update_by_id` on a non-dict (untested upstream edge).
//! - **GraphStore wiring.** Python wraps the checkpointer's store in the
//!   `GraphStore` logging decorator (store/base.py:75); the Rust bridge is
//!   [`SyncStoreAdapter`] (the sync→async seam) and the decorator's get/save
//!   logging rides the `log` facade elsewhere. A checkpointer without a graph
//!   store maps to `None` (Python's built-ins always carry one).
//! - **`compile`'s `**kwargs` narrows to `context`** — the only kwarg
//!   `Vertex.init` reads (vertex.py:90); the workflow layer passes it
//!   positionally (workflow.py:524).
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
use std::sync::{Arc, Mutex};

use indexmap::{IndexMap, IndexSet};
use serde_json::{json, Value};

use crate::common::exception::{build_error, build_error_with_kv, BaseError, StatusCode};
use crate::graph::error::{GraphError, Interrupt};
use crate::graph::executable::{Executable, ExecutableGraph, Router};
use crate::graph::pregel::constants::{END, MAX_RECURSIVE_LIMIT, START, TASK_STATUS_INTERRUPT};
use crate::graph::pregel::{
    AfterStep, BarrierSource, EdgeEnd, EdgeStart, NodeFn, Pregel, PregelBuilder, PregelConfig,
    PregelLoop, PregelRunOutcome,
};
use crate::graph::store::{Store, SyncStoreAdapter};
use crate::graph::stream_actor::ActorManager;
use crate::graph::vertex::Vertex;
use crate::session::interaction::InteractiveInput;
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
/// Nodes, edges and branches accumulate here until [`PregelGraph::compile`]
/// hands them to [`PregelBuilder`](crate::graph::pregel::PregelBuilder).
pub struct PregelGraph {
    /// Python `self.pregel` — the compiled engine, reused across `compile`
    /// calls (graph.py:60/258-264).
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
    /// Python `self.checkpointer` (graph.py:66) — captured at first compile.
    checkpointer: Option<SharedCheckpointer>,
    /// Python `self._session` (graph.py:67) — read at call time by
    /// `after_step` (the late-binding divergence in the module docs), so it
    /// is a shared slot instead of a plain field.
    session: Arc<Mutex<Option<Arc<dyn BaseSession>>>>,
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
            session: Arc::new(Mutex::new(None)),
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

    /// Read one entry of Python's public `branch_targets` attribute
    /// (graph.py:65) — registered via
    /// [`register_branch_targets`](PregelGraph::register_branch_targets);
    /// the workflow layer's conditional-connection wiring (C27) reads it
    /// back in tests.
    pub fn branch_targets_of(&self, branch_node_id: &str) -> Option<&HashSet<String>> {
        self.branch_targets.get(branch_node_id)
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
    ///
    /// `pub(crate)`: Python reaches it duck-typed via
    /// `getattr(self._graph, "_resolve_barrier_groups", None)`
    /// (_workflow.py:451); the workflow layer's [`crate::workflow::engine::BarrierGroupResolver`]
    /// impl for `PregelGraph` delegates here (C25).
    pub(crate) fn resolve_barrier_groups(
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

    // ---- compile (graph.py:239-307) ----

    /// Python `compile` (graph.py:239-265) — init every vertex, then (first
    /// call only) build the engine and capture the checkpointer; re-compiles
    /// keep the built engine and rebind the after-step session slot.
    ///
    /// Returns `Result` where Python propagates builder `KeyError`s
    /// (unregistered branch sources) implicitly — the module docs.
    ///
    /// `actor_manager` is the streaming handle every vertex picks up (design
    /// doc §5.3, 2026-10-08): Python's vertices read it off the session, but
    /// the session keeps only the narrow `StreamActorLifecycle` port, so the
    /// wide handle is a concrete `**kwargs`-style parameter here — same
    /// convention as `context` (see [`crate::graph::base`]).
    pub fn compile(
        &mut self,
        session: Arc<dyn BaseSession>,
        context: Option<Value>,
        actor_manager: Option<Arc<dyn ActorManager>>,
    ) -> Result<CompiledGraph, BaseError> {
        // Python `_workflow.py:306` `self._session.set_session(session)` — the
        // workflow's `ProxySession` is filled here, and it is what a
        // session-aware conditional router later reads (`_workflow.py:273`,
        // `:283`). The port carries no proxy: the session goes straight to the
        // registered routers (see `Selector::set_session` for the timing
        // divergence). Done before `vertex.init` so a router can never observe
        // a half-built compile.
        for routers in self.branches.values() {
            for router in routers {
                router.set_session(session.clone());
            }
        }
        for vertex in self.nodes.values() {
            vertex.init(session.clone(), context.clone(), actor_manager.clone());
        }

        // `after_step` (graph.py:243-256) — commit the CURRENT session's
        // state after each super-step (the late-binding slot), then the
        // GRAPH_SUPER_STEP_END debug log. Python's `loop.config['ns']`
        // indexes directly; the Rust field access cannot miss.
        let slot = self.session.clone();
        let after_step: AfterStep = Arc::new(move |loop_: &PregelLoop| {
            if let Ok(guard) = slot.lock() {
                if let Some(session) = guard.as_ref() {
                    session.state().commit();
                }
            }
            log::debug!(
                target: "openjiuwen::graph",
                "Finished to run graph super-step [{}], graph_id='{}', session_id='{}', \
                 ns='{}', active_nodes={:?}",
                loop_.step(),
                loop_.config().ns.as_deref().unwrap_or(""),
                loop_.config().session_id.as_deref().unwrap_or(""),
                loop_.config().ns.as_deref().unwrap_or(""),
                loop_.active_nodes()
            );
            Box::pin(async {})
        });

        let pregel: Arc<Pregel> = match &self.pregel {
            Some(p) => p.clone(),
            None => {
                self.checkpointer = session.checkpointer().cloned();
                // Python `GraphStore(checkpointer.graph_store())` — the
                // logging decorator wrapping the checkpointer's store
                // (module docs for the bridge/divergence).
                let store: Option<Arc<dyn Store>> = self
                    .checkpointer
                    .as_ref()
                    .and_then(|cp| cp.graph_store())
                    .map(|gs| Arc::new(SyncStoreAdapter(gs)) as Arc<dyn Store>);
                let built = Arc::new(self.compile_inner(store, Some(after_step))?);
                self.pregel = Some(built.clone());
                built
            }
        };
        // Python `self._session = session` — both branches (graph.py:263/265).
        if let Ok(mut guard) = self.session.lock() {
            *guard = Some(session);
        }
        Ok(CompiledGraph {
            pregel,
            checkpointer: self.checkpointer.clone(),
        })
    }

    /// Python `_compile` (graph.py:267-303) — three steps: collect barrier
    /// sources per waits-target (a list source contributes one singleton
    /// group **per element**), CNF-resolve the groups, then hand everything
    /// to [`PregelBuilder`]. Renamed without the Python underscore prefix
    /// (same as C21's `resolve_barrier_groups`).
    fn compile_inner(
        &self,
        graph_store: Option<Arc<dyn Store>>,
        step_callback: Option<AfterStep>,
    ) -> Result<Pregel, BaseError> {
        let mut edges: Vec<(EdgeSource, String)> = Vec::new();
        // Python `sources: dict[str, list[set[str]]]`; `IndexMap` keeps
        // first-encounter order (the C21 determinism divergence).
        let mut sources: IndexMap<String, Vec<HashSet<String>>> = IndexMap::new();
        let mut builder = PregelBuilder::new();
        for (node_id, vertex) in &self.nodes {
            let func: Arc<dyn NodeFn> = vertex.clone();
            builder.add_node(node_id.clone(), func);
        }

        // Step 1 (graph.py:277-289): waits-targets collect their sources as
        // singleton groups; everything else stays a plain edge.
        for (source, target) in &self.edges {
            if self.waits.contains(target) {
                let groups = sources.entry(target.clone()).or_default();
                match source {
                    EdgeSource::Single(s) => groups.push(HashSet::from([s.clone()])),
                    EdgeSource::Many(list) => {
                        for s in list {
                            groups.push(HashSet::from([s.clone()]));
                        }
                    }
                }
            } else {
                edges.push((source.clone(), target.clone()));
            }
        }

        // Step 2 (graph.py:291-295): resolve mutually exclusive predecessors
        // into CNF OR-groups.
        for (target, group_list) in sources.iter_mut() {
            *group_list = self.resolve_barrier_groups(target, group_list.clone());
        }

        // Step 3 (graph.py:297-299): singleton groups degrade to bare
        // senders; multi-element groups stay OR-groups.
        for (target, groups) in &sources {
            let start: Vec<BarrierSource> = groups
                .iter()
                .map(|g| match (g.len(), g.iter().next()) {
                    (1, Some(only)) => BarrierSource::Single(only.clone()),
                    _ => BarrierSource::Or(g.iter().cloned().collect()),
                })
                .collect();
            builder.add_edge(EdgeStart::Barrier(start), EdgeEnd::Node(target.clone()))?;
        }
        // Plain edges pass through (graph.py:300-301). A list source (e.g.
        // the synthetic `[START] → x` of `start_node`) becomes a barrier of
        // singletons in the builder (builder.py:40-46) — same in both
        // languages.
        for (source, target) in &edges {
            let start = match source {
                EdgeSource::Single(s) => EdgeStart::Node(s.clone()),
                EdgeSource::Many(list) => EdgeStart::Barrier(
                    list.iter()
                        .map(|s| BarrierSource::Single(s.clone()))
                        .collect(),
                ),
            };
            builder.add_edge(start, EdgeEnd::Node(target.clone()))?;
        }
        // Branch routers (graph.py:303-304; router names dropped — module
        // docs).
        for (start, routers) in &self.branches {
            for router in routers {
                builder.add_branch(start, router.clone())?;
            }
        }
        Ok(builder.build(graph_store, step_callback))
    }

    /// Python `reset` (graph.py:305-307) — reset every vertex. Python is
    /// `async` only to await the cancelled Future; the Rust [`Vertex::reset`]
    /// subsumes that bookkeeping synchronously (vertex.rs docs).
    pub fn reset(&self) {
        for vertex in self.nodes.values() {
            vertex.reset();
        }
    }
}

// ---- CompiledGraph (graph.py:310-358) ----

/// The runnable graph `compile` returns (Python `CompiledGraph`,
/// `ExecutableGraph` subclass) — the engine plus the checkpointer captured
/// at first compile.
pub struct CompiledGraph {
    pregel: Arc<Pregel>,
    /// Python types this non-Optional; `BaseSession::checkpointer` is
    /// `Option` in Rust, so the pre/post hooks are skipped when absent.
    checkpointer: Option<SharedCheckpointer>,
}

impl CompiledGraph {
    /// Python `__init__(self, pregel, checkpointer)` (graph.py:312-315).
    pub fn new(pregel: Arc<Pregel>, checkpointer: Option<SharedCheckpointer>) -> Self {
        Self {
            pregel,
            checkpointer,
        }
    }
}

/// Python `{TASK_STATUS_INTERRUPT: e.value}` — `e.value` is
/// `Interrupt | tuple[Interrupt, ...] | None`: one interrupt passes through
/// bare, several become an array, none becomes null.
fn interrupt_value(vs: Vec<Interrupt>) -> Value {
    if vs.is_empty() {
        Value::Null
    } else if vs.len() == 1 {
        // len==1 guarantees Some; the miss arm keeps it panic-free.
        match vs.into_iter().next() {
            Some(first) => first.into_value(),
            None => Value::Null,
        }
    } else {
        Value::Array(vs.into_iter().map(Interrupt::into_value).collect())
    }
}

#[async_trait::async_trait]
impl Executable for CompiledGraph {}

#[async_trait::async_trait]
impl ExecutableGraph for CompiledGraph {
    /// Python `_invoke` (graph.py:315-350).
    async fn _invoke(
        &self,
        inputs: Option<Value>,
        session: Arc<dyn BaseSession>,
        config: Option<Value>,
    ) -> Result<Value, GraphError> {
        let session_id = session.session_id().to_string();
        let workflow_id = session.workflow_id().to_string();

        // Python `is_main = config is None` (graph.py:320-322): a main run
        // builds the default config; a sub-workflow run receives the caller's
        // PregelConfig through the Value envelope (Python passes the live
        // object through the invoke kwargs).
        let (is_main, run_config): (bool, PregelConfig) = match config {
            None => (
                true,
                PregelConfig {
                    session_id: Some(session_id.clone()),
                    ns: Some(workflow_id.clone()),
                    recursion_limit: Some(MAX_RECURSIVE_LIMIT),
                    parent_ns: None,
                },
            ),
            Some(v) => match serde_json::from_value::<PregelConfig>(v) {
                Ok(c) => (false, c),
                Err(e) => {
                    return Err(GraphError::Execution(build_error(
                        StatusCode::Error,
                        format!("invalid PregelConfig in invoke envelope: {e}"),
                    )))
                }
            },
        };

        if is_main {
            if let Some(cp) = &self.checkpointer {
                // Python `pre_workflow_execute(session, inputs)` inspects the
                // *live* `inputs` and resumes only for an `InteractiveInput`
                // (`inmemory.py:44-46`); every other input takes the
                // "checkpoint lingers -> force-clear or error" branch. The
                // shape discriminator stands in for `isinstance` (module docs),
                // so a plain inputs dict must reach the hook as `None`.
                let interactive = inputs
                    .as_ref()
                    .filter(|v| InteractiveInput::is_serialized_shape(v));
                cp.pre_workflow_execute(session.as_checkpoint_session(), interactive)
                    .map_err(GraphError::Execution)?;
            }
        }
        // Python `if not isinstance(inputs, InteractiveInput)` — the shape
        // discriminator stands in for isinstance (module docs). Python calls
        // `commit_user_inputs(None)` on absent inputs and the impl
        // early-returns; skipping here is the same observable behavior.
        if let Some(v) = &inputs {
            if !InteractiveInput::is_serialized_shape(v) {
                if let Some(map) = v.as_object() {
                    session.state().commit_user_inputs(map.clone());
                }
            }
        }

        let mut exception: Option<GraphError> = None;
        let mut result: Option<Value> = None;
        match self.pregel.run(Some(run_config)).await {
            Ok(PregelRunOutcome::Completed) => {
                result = Some(json!({}));
            }
            Ok(PregelRunOutcome::Interrupted(vs)) => {
                result = Some(json!({ TASK_STATUS_INTERRUPT: interrupt_value(vs) }));
            }
            Err(GraphError::Cancelled) => {
                // Python: the inner handler debug-logs + re-raises; the outer
                // handler posts `({}, None)` and re-raises (graph.py:330-335,
                // 344-348).
                log::debug!(
                    target: "openjiuwen::graph",
                    "Pregel execution cancelled, session_id='{}', workflow_id='{}', cancelled=true",
                    session_id,
                    workflow_id
                );
                if is_main {
                    if let Some(cp) = &self.checkpointer {
                        cp.post_workflow_execute(
                            session.as_checkpoint_session(),
                            Some(&json!({})),
                            None,
                        )
                        .map_err(GraphError::Execution)?;
                    }
                }
                return Err(GraphError::Cancelled);
            }
            Err(e) => {
                exception = Some(e);
            }
        }

        // Python graph.py:337-341: `if is_main: post(...)` / `elif exception
        // is not None: raise` — the non-main path does NOT post.
        if is_main {
            // The hook's BaseError view: `Execution` borrows the original;
            // the other variants synthesize a summary error (Python passes
            // the live exception object; the hook only tests presence).
            let owned_exc: Option<BaseError> = match &exception {
                Some(GraphError::Execution(_)) => None,
                Some(other) => Some(build_error(StatusCode::Error, format!("{other}"))),
                None => None,
            };
            let exc_ref: Option<&BaseError> = match &exception {
                Some(GraphError::Execution(be)) => Some(be),
                Some(_) => owned_exc.as_ref(),
                None => None,
            };
            if let Some(cp) = &self.checkpointer {
                cp.post_workflow_execute(
                    session.as_checkpoint_session(),
                    result.as_ref(),
                    exc_ref,
                )
                .map_err(GraphError::Execution)?;
                // Python's hook re-raises the saved exception (inmemory.py:89);
                // the Rust hook returns Ok — the caller propagates (module
                // docs).
            }
        }
        // Covers both the non-main `raise exception` and the post-hook
        // re-raise of the is_main path.
        if let Some(e) = exception {
            return Err(e);
        }
        // Python `_invoke` implicitly returns None — the run result goes only
        // to `post_workflow_execute`; outputs are read from state
        // (workflow.py:527-529). Faithful: `Value::Null`.
        Ok(Value::Null)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::constants::{CONFIG_KEY, INPUTS_KEY};
    use crate::graph::pregel::router::FnSelector;
    use crate::session::state_traits::{
        InMemoryState, RecoverableState, State, WorkflowCommitState,
    };
    use serde_json::Map;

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

    /// The CNF fixtures' branch router — always picks the "x" arm.
    fn x_router() -> Router {
        Arc::new(FnSelector(|| vec!["x".to_string()]))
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

    // ---- C22: compile / CompiledGraph (graph.py:239-358) ----

    /// A recording component: appends its node id to a shared trace when the
    /// engine invokes it (the vertex's `post_invoke` writes the returned
    /// value into state, so no explicit `set_outputs` is needed).
    struct RecordingExecutable {
        node_id: String,
        trace: Arc<Mutex<Vec<String>>>,
    }

    #[async_trait::async_trait]
    impl Executable for RecordingExecutable {
        async fn on_invoke(
            &self,
            _inputs: Value,
            _session: Arc<dyn BaseSession>,
            _ctx: Option<&Value>,
        ) -> Result<Value, GraphError> {
            if let Ok(mut t) = self.trace.lock() {
                t.push(self.node_id.clone());
            }
            Ok(json!({ "node": self.node_id }))
        }
    }

    fn recording(node_id: &str, trace: &Arc<Mutex<Vec<String>>>) -> Arc<dyn Executable> {
        Arc::new(RecordingExecutable {
            node_id: node_id.to_string(),
            trace: trace.clone(),
        })
    }

    fn trace_snapshot(trace: &Arc<Mutex<Vec<String>>>) -> Vec<String> {
        trace.lock().expect("trace lock").clone()
    }

    /// Session double modeled on internal.rs's `TestBaseSession`, but with
    /// `create_node_state` returning a real child state (WorkflowSession's
    /// behavior, internal.rs:727-728) so per-node io partitions work —
    /// `cfg(test)` items don't cross modules, hence the local copy.
    struct GraphSession {
        session_id: String,
        workflow_id: String,
        config: Arc<crate::session::config::Config>,
        state: Arc<WorkflowCommitState>,
        callback_manager: Arc<crate::session::callback::CallbackManager>,
    }

    impl GraphSession {
        fn arc(id: &str) -> Arc<dyn BaseSession> {
            Arc::new(Self {
                session_id: id.to_string(),
                workflow_id: id.to_string(),
                config: Arc::new(crate::session::config::Config::new()),
                state: Arc::new(InMemoryState::create_empty()),
                callback_manager: Arc::new(crate::session::callback::CallbackManager::new()),
            })
        }
    }

    impl crate::store::checkpoint::CheckpointSession for GraphSession {
        fn session_id(&self) -> &str {
            &self.session_id
        }
        fn state_map(&self) -> Map<String, Value> {
            self.state.get_state()
        }
        fn set_state_map(&self, state: Map<String, Value>) {
            self.state.set_state(state)
        }
        fn update_state(&self, data: Map<String, Value>) -> Result<(), BaseError> {
            self.state.update(data)
        }
        fn force_delete_workflow_state(&self) -> bool {
            self.config.force_delete_workflow_state()
        }
        fn workflow_id(&self) -> &str {
            &self.workflow_id
        }
    }

    impl BaseSession for GraphSession {
        fn tracer(&self) -> Option<&crate::session::tracer::tracer::Tracer> {
            None
        }
        fn stream_writer_manager(&self) -> Option<&crate::session::stream_emitter::StreamWriterManager> {
            None
        }
        fn callback_manager(&self) -> &crate::session::callback::CallbackManager {
            &self.callback_manager
        }
        fn checkpointer(&self) -> Option<&SharedCheckpointer> {
            None
        }
        fn config(&self) -> &crate::session::config::Config {
            &self.config
        }
        fn state(&self) -> &dyn State {
            &*self.state
        }
        fn shared_state(&self) -> Arc<dyn State> {
            self.state.clone()
        }
        fn create_node_state(&self, node_id: &str, parent_id: &str) -> Option<Arc<dyn State>> {
            Some(Arc::new(self.state.create_node_state(node_id, parent_id)))
        }
        fn as_checkpoint_session(&self) -> &dyn crate::store::checkpoint::CheckpointSession {
            self
        }
    }

    fn linear_graph(trace: &Arc<Mutex<Vec<String>>>) -> PregelGraph {
        let mut g = PregelGraph::new();
        g.add_node("a", recording("a", trace), false)
            .expect("add_node");
        g.start_node("a").expect("start_node");
        g.end_node("a").expect("end_node");
        g
    }

    #[test]
    fn compile_inits_every_vertex() {
        // has_call is false until init reads the node spec (vertex.py:97).
        let trace: Arc<Mutex<Vec<String>>> = Arc::default();
        let mut g = linear_graph(&trace);
        assert!(!g.get_nodes()["a"].has_call());
        g.compile(GraphSession::arc("s1"), None, None).expect("compile");
        assert!(g.get_nodes()["a"].has_call());
        assert_eq!(
            g.get_nodes()["a"].component_ability(),
            vec![crate::graph::io::ComponentAbility::Invoke]
        );
    }

    #[test]
    fn compile_rejects_unregistered_branch_source() {
        // Python: builder.add_branch KeyErrors on an unregistered source —
        // compile's typed error path (module docs).
        let trace: Arc<Mutex<Vec<String>>> = Arc::default();
        let mut g = linear_graph(&trace);
        g.add_conditional_edges("ghost", router()).expect("add_conditional_edges");
        let err = match g.compile(GraphSession::arc("s1"), None, None) {
            Ok(_) => panic!("expected an error"),
            Err(e) => e,
        };
        // The builder's attach_router error (builder.rs edge_invalid).
        assert_eq!(err.status(), StatusCode::PregelGraphEdgeInvalid);
    }

    #[test]
    fn recompile_reuses_pregel_and_rebinds_the_session_slot() {
        // graph.py:258-264: the second compile keeps the built engine and
        // only rebinds `self._session` (the late-binding slot).
        let trace: Arc<Mutex<Vec<String>>> = Arc::default();
        let mut g = linear_graph(&trace);
        let s1 = GraphSession::arc("s1");
        let c1 = g.compile(s1, None, None).expect("compile 1");
        let s2 = GraphSession::arc("s2");
        let c2 = g.compile(s2.clone(), None, None).expect("compile 2");
        assert!(
            Arc::ptr_eq(&c1.pregel, &c2.pregel),
            "re-compile must reuse the built engine"
        );
        let slot = g.session.lock().expect("session lock");
        let bound = slot.as_ref().expect("slot holds a session");
        assert!(
            Arc::ptr_eq(bound, &s2),
            "the after_step slot must point at the newest session"
        );
    }

    #[test]
    fn reset_resets_every_vertex() {
        // Python reset (graph.py:305-307) delegates to Vertex.reset; the
        // per-vertex behavior is covered in vertex.rs — here just the loop.
        let trace: Arc<Mutex<Vec<String>>> = Arc::default();
        let g = linear_graph(&trace);
        g.reset();
        assert!(trace_snapshot(&trace).is_empty());
    }

    #[test]
    fn interrupt_value_shapes_match_python() {
        // None / bare Interrupt / tuple of Interrupts (base.py:18).
        assert_eq!(interrupt_value(Vec::new()), Value::Null);
        assert_eq!(
            interrupt_value(vec![Interrupt::new(json!("stop"))]),
            json!("stop")
        );
        assert_eq!(
            interrupt_value(vec![
                Interrupt::new(json!("a")),
                Interrupt::new(json!("b"))
            ]),
            json!(["a", "b"])
        );
    }

    #[tokio::test]
    async fn invoke_rejects_a_non_object_config_envelope() {
        // Python passes the config object through to pregel.run, where a
        // non-dict crashes inner-config creation; the typed surface errors
        // up front (module docs).
        let trace: Arc<Mutex<Vec<String>>> = Arc::default();
        let mut g = linear_graph(&trace);
        let session = GraphSession::arc("wf-bad-cfg");
        let compiled = g.compile(session.clone(), None, None).expect("compile");
        let err = match compiled
            .invoke(json!({INPUTS_KEY: null, CONFIG_KEY: 42}), session)
            .await
        {
            Ok(_) => panic!("expected an error"),
            Err(e) => e,
        };
        assert!(matches!(err, GraphError::Execution(_)));
        assert!(trace_snapshot(&trace).is_empty(), "the graph must not run");
    }

    #[tokio::test]
    async fn interactive_shape_inputs_skip_commit_user_inputs() {
        // graph.py:327: an InteractiveInput resume does not seed the state.
        let trace: Arc<Mutex<Vec<String>>> = Arc::default();
        let mut g = linear_graph(&trace);
        let session = GraphSession::arc("wf-ii");
        let compiled = g.compile(session.clone(), None, None).expect("compile");
        let ii = InteractiveInput::from_raw(json!("resume")).expect("interactive");
        let out = compiled
            .invoke(json!({INPUTS_KEY: ii.to_value(), CONFIG_KEY: null}), session)
            .await
            .expect("invoke");
        assert_eq!(out, Value::Null);
        // The node still ran; only the input commit is skipped.
        assert_eq!(trace_snapshot(&trace), vec!["a".to_string()]);
    }

    /// ★ 里程碑（设计稿 §11.7.6）：Rust 能 compile + run 一张最简线性图，
    /// 端到端跑通 —— PregelGraph 装配 → compile → CompiledGraph::invoke →
    /// 真 Pregel 引擎执行 → outputs 落 state（workflow.py:527-529 的消费方式）。
    #[tokio::test]
    async fn milestone_compiles_and_runs_a_minimal_linear_graph_end_to_end() {
        let trace: Arc<Mutex<Vec<String>>> = Arc::default();
        let mut g = linear_graph(&trace);
        let session = GraphSession::arc("wf-e2e");
        let compiled = g.compile(session.clone(), None, None).expect("compile");
        // The main-workflow envelope (workflow.py:527): config null → is_main.
        let out = compiled
            .invoke(json!({INPUTS_KEY: {"x": 1}, CONFIG_KEY: null}), session.clone())
            .await
            .expect("invoke");
        // Python _invoke implicitly returns None (module docs).
        assert_eq!(out, Value::Null);
        assert_eq!(
            trace_snapshot(&trace),
            vec!["a".to_string()],
            "the node ran exactly once"
        );
        // Outputs land in state under the node id — what after_step's commit
        // flushed and what the workflow layer reads.
        assert_eq!(session.state().get_outputs(Some("a")), Some(json!({"node": "a"})));
    }

    /// CNF through the real engine (C21's reduction wired by compile): a
    /// branch's mutually-exclusive predecessors merge into one OR-group, so
    /// the wait_for_all node fires after EITHER branch arm — not both.
    #[tokio::test]
    async fn compile_runs_branch_barrier_cnf_end_to_end() {
        let trace: Arc<Mutex<Vec<String>>> = Arc::default();
        let mut g = PregelGraph::new();
        for (id, wait) in [("b1", false), ("x", false), ("y", false), ("c", true)] {
            g.add_node(id, recording(id, &trace), wait).expect("add_node");
        }
        g.start_node("b1").expect("start_node");
        g.add_conditional_edges("b1", x_router()).expect("add_conditional_edges");
        g.register_branch_targets("b1", set(&["x", "y"]));
        g.add_edge(EdgeSource::Single("x".to_string()), "c")
            .expect("x→c");
        g.add_edge(EdgeSource::Single("y".to_string()), "c")
            .expect("y→c");
        g.end_node("c").expect("end_node");

        let session = GraphSession::arc("wf-cnf");
        let compiled = g.compile(session, None, None).expect("compile");
        compiled
            .invoke(json!({INPUTS_KEY: null, CONFIG_KEY: null}), GraphSession::arc("wf-cnf"))
            .await
            .expect("invoke");
        // router() picks "x"; the OR-group {x,y} is satisfied by x alone, so
        // c runs (and y never does).
        assert_eq!(trace_snapshot(&trace), vec!["b1", "x", "c"]);
    }

    /// The control case: without `register_branch_targets` there is no CNF
    /// merge, x and y stay separate AND-groups, and c waits for a message
    /// from y that never comes — the graph ends without running c.
    #[tokio::test]
    async fn barrier_without_cnf_waits_for_both_arms() {
        let trace: Arc<Mutex<Vec<String>>> = Arc::default();
        let mut g = PregelGraph::new();
        for (id, wait) in [("b1", false), ("x", false), ("y", false), ("c", true)] {
            g.add_node(id, recording(id, &trace), wait).expect("add_node");
        }
        g.start_node("b1").expect("start_node");
        g.add_conditional_edges("b1", x_router()).expect("add_conditional_edges");
        // NOTE: no register_branch_targets — no OR-group merge.
        g.add_edge(EdgeSource::Single("x".to_string()), "c")
            .expect("x→c");
        g.add_edge(EdgeSource::Single("y".to_string()), "c")
            .expect("y→c");
        g.end_node("c").expect("end_node");

        let session = GraphSession::arc("wf-barrier");
        let compiled = g.compile(session, None, None).expect("compile");
        compiled
            .invoke(json!({INPUTS_KEY: null, CONFIG_KEY: null}), GraphSession::arc("wf-barrier"))
            .await
            .expect("invoke");
        assert_eq!(trace_snapshot(&trace), vec!["b1", "x"]);
    }
}
