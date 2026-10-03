//! `Drawable` — Rust port of `openjiuwen/core/graph/visualization/drawable.py`
//! (v0.1.19, 356 lines; the Mermaid rendering half is C37.2).
//!
//! ```text
//! Python (drawable.py)                        Rust (this file)
//! _get_targets 29-43                          — (selector probe, divergence 3)
//! Drawable 46-140                             Drawable
//!   __init__ 47-49                              new
//!   add_node 51-81                              add_node
//!   set_start_node 83-88                        set_start_node
//!   set_end_node 90-95                          set_end_node
//!   set_break_node 97-102                       set_break_node
//!   add_edge 104-124                            add_edge
//!   to_mermaid 126-128                          to_mermaid (delegates to `mermaid`)
//!   to_mermaid_png 130-132                      — not ported (mermaid.ink)
//!   to_mermaid_svg 134-136                      — not ported (mermaid.ink)
//!   get_graph 138-140                           get_graph
//! ```
//!
//! The class is the workflow layer's shadow topology: while
//! [`BaseWorkflow`](crate::workflow::engine::BaseWorkflow) writes the real
//! graph, spec and stream registry, [`BaseWorkflow::drawable`] (present only
//! when `WORKFLOW_DRAWABLE=true`) records the same construction calls in the
//! shape the renderer wants. Upstream re-homes the whole package from
//! `graph/visualization/` to `workflow/visualization/` because `drawable.py`
//! imports `openjiuwen.core.workflow` (`drawable.py:21-22,53-57`) — an edge the
//! Rust port's [`crate::graph`] independence gate forbids.
//!
//! # Divergences from Python
//!
//! 1. **Interior mutability.** Python mutates the graph through `&self`
//!    methods; Rust stores the state behind a [`Mutex`] (the same shape
//!    [`BranchRouter`](crate::workflow::components::flow::BranchRouter) uses
//!    for its shared handle), so the construction hooks can call it from
//!    either `&self` or `&mut self`.
//! 2. **The dispatch chain is a probe chain.** Python's
//!    `isinstance(component, LoopComponent | AdvancedLoopComponent |
//!    SubWorkflowComponent | BranchComponent | IntentDetectionComponent)`
//!    (`drawable.py:58,74,77`) becomes the
//!    [`ComponentComposable`] `as_*` probes (C32.2's promoted-`isinstance`
//!    convention); the component module never has to be downcast.
//!
//!    The `AdvancedLoopComponent` half of the first clause has **no Rust
//!    arm**: upstream lets that class be added to a workflow directly, while
//!    the port's [`AdvancedLoopComponent`] is an internal detail
//!    [`LoopComponent::invoke`] builds per call (C32.2), so it never reaches
//!    [`ComponentComposable`] and could never be passed to `add_node`. Its
//!    `body.drawable` was the same [`LoopGroup`] a `LoopComponent` would draw
//!    from `loop_group.drawable`, so the rendered shape is unchanged.
//!
//! [`LoopComponent::invoke`]: crate::workflow::components::flow::r#loop::loop_comp::LoopComponent
//! [`AdvancedLoopComponent`]: crate::workflow::components::flow::r#loop::loop_comp::AdvancedLoopComponent
//! [`LoopGroup`]: crate::workflow::components::flow::r#loop::loop_comp::LoopGroup
//! 3. **`_get_targets` (29-43) is gone.** It reflected a callable's
//!    `Literal[...]` return annotation with `typing.get_type_hints`; Rust has
//!    no runtime annotations, so a selector declares its drawable targets
//!    through
//!    [`Selector::drawable_branch_targets`](crate::graph::pregel::router::Selector::drawable_branch_targets)
//!    instead (design §10.1). A selector that declares nothing draws no
//!    branch edges — Python would have drawn them from the annotation.
//! 4. **`data` is `Option<&dyn Selector>`, not `Any`.** Python's `add_edge`
//!    takes whatever the caller passed (a `BranchRouter` object or a callable)
//!    and `isinstance`-checks it; the trait object is the same call
//!    collapsed to one static type.
//! 5. **A missing inner drawable degrades to an empty subgraph.** Python reads
//!    `component.loop_group.drawable.get_graph()` unconditionally
//!    (`drawable.py:59-60`) and dies on `None` when the inner workflow was
//!    built while `WORKFLOW_DRAWABLE` was off; Rust answers with an empty
//!    [`DrawableGraph`] (no-panic rule).
//! 6. **`get_graph` returns a clone.** Python hands out the live
//!    [`DrawableGraph`]; its one consumer stores it and mutates the *copy*
//!    (`drawable.py:70` appends the discovered end nodes) — the mutation is
//!    observable on the inner drawable upstream and local here. The rendered
//!    output is identical because the renderer only reads the graph it holds.
//! 7. **`_loop_nodes` is part of the locked state.** Python keeps a bare
//!    `set` beside `self._graph` (`drawable.py:49`); both live in one
//!    [`DrawableState`] here so `add_edge`'s read-then-append is atomic and
//!    there is no lock ordering to get wrong.
//!
//! [`BaseWorkflow::drawable`]: crate::workflow::engine::BaseWorkflow::drawable

use std::collections::HashSet;
use std::sync::{Mutex, MutexGuard};

use serde_json::json;

use crate::common::exception::{build_error_with_kv, BaseError, StatusCode};
use crate::graph::pregel::router::Selector;
use crate::workflow::components::component::ComponentComposable;

use super::drawable_edge::DrawableEdge;
use super::drawable_graph::{DrawableGraph, DrawableGraphNode};
use super::drawable_node::DrawableNode;
use super::drawable_subgraph_node::DrawableSubgraphNode;

/// The two collections Python keeps on `Drawable` (`drawable.py:48-49`), held
/// together so every mutating call takes one lock (divergence 7).
#[derive(Debug, Default)]
struct DrawableState {
    graph: DrawableGraph,
    loop_nodes: HashSet<String>,
}

/// Python `Drawable` (`drawable.py:46-140`).
#[derive(Debug, Default)]
pub struct Drawable {
    state: Mutex<DrawableState>,
}

impl Drawable {
    /// Python `__init__` (`drawable.py:47-49`) — an empty graph plus the loop
    /// bookkeeping.
    pub fn new() -> Self {
        Self::default()
    }

    /// Locking that cannot fail: a poisoned drawable is still a readable one
    /// (no method panics between the lock and the unlock while holding the
    /// guard).
    fn lock(&self) -> MutexGuard<'_, DrawableState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Python `add_node` (`drawable.py:51-81`) — project one component into the
    /// shadow graph.
    ///
    /// The five-way `isinstance` chain (divergence 2) is walked in Python's
    /// order: loop → sub-workflow → branch/intent → plain.
    pub fn add_node(&self, node_id: &str, component: &dyn ComponentComposable) {
        let mut state = self.lock();
        if let Some(loop_comp) = component.as_loop_component() {
            // Python `component.loop_group.drawable.get_graph()`
            // (`drawable.py:59-60`); the group hands out that snapshot
            // directly (it cannot lend the inner engine's reference).
            let subgraph = loop_comp.loop_group().drawable_graph().unwrap_or_default();
            add_subgraph_node(&mut state, node_id, subgraph);
            state.loop_nodes.insert(node_id.to_string());
            // Python `self.add_edge(node_id, node_id)` (drawable.py:73): the
            // self-loop that the loop-node arm of `add_edge` records as a
            // conditional edge.
            state.graph.edges.push(DrawableEdge {
                source: node_id.to_string(),
                target: Some(node_id.to_string()),
                conditional: true,
                ..Default::default()
            });
            return;
        }
        if let Some(sub_workflow) = component.as_sub_workflow_component() {
            // Python `component.sub_workflow._internal.drawable.get_graph()`
            // (drawable.py:76). The sub-workflow sits behind a `tokio` mutex
            // (C33's `invoke_sub` `&mut` requirement), and this runs at build
            // time with the lock uncontended; a contended lock degrades to an
            // empty subgraph rather than blocking a synchronous call.
            let subgraph = sub_workflow
                .sub_workflow()
                .try_lock()
                .ok()
                .and_then(|workflow| workflow.internal().drawable().map(|d| d.get_graph()))
                .unwrap_or_default();
            state.graph.nodes.insert(
                node_id.to_string(),
                DrawableSubgraphNode::new(node_id, Some(Box::new(subgraph))).into(),
            );
            return;
        }
        let router = component
            .as_branch_component()
            .map(|branch| branch.router() as &dyn Selector)
            .or_else(|| {
                component
                    .as_intent_detection_component()
                    .map(|intent| intent.router() as &dyn Selector)
            });
        state
            .graph
            .nodes
            .insert(node_id.to_string(), DrawableNode::new(node_id).into());
        if let Some(router) = router {
            let edge_data = DrawableEdgeData::Selector(router);
            push_edges(&mut state, node_id, None, true, false, &edge_data);
        }
    }

    /// Python `set_start_node` (`drawable.py:83-88`).
    pub fn set_start_node(&self, node_id: &str) -> Result<(), BaseError> {
        self.mark_node(
            node_id,
            StatusCode::DrawableGraphStartNodeInvalid,
            |state| &mut state.graph.start_nodes,
        )
    }

    /// Python `set_end_node` (`drawable.py:90-95`).
    pub fn set_end_node(&self, node_id: &str) -> Result<(), BaseError> {
        self.mark_node(node_id, StatusCode::DrawableGraphEndNodeInvalid, |state| {
            &mut state.graph.end_nodes
        })
    }

    /// Python `set_break_node` (`drawable.py:97-102`).
    pub fn set_break_node(&self, node_id: &str) -> Result<(), BaseError> {
        self.mark_node(
            node_id,
            StatusCode::DrawableGraphBreakNodeInvalid,
            |state| &mut state.graph.break_nodes,
        )
    }

    /// The shared body of the three `set_*_node` methods: reject an unknown id,
    /// then append (Python appends without deduplicating).
    fn mark_node(
        &self,
        node_id: &str,
        code: StatusCode,
        list: impl FnOnce(&mut DrawableState) -> &mut Vec<String>,
    ) -> Result<(), BaseError> {
        let mut state = self.lock();
        if !state.graph.nodes.contains_key(node_id) {
            return Err(build_error_with_kv(
                code,
                "",
                &[
                    ("node_id", json!(node_id)),
                    (
                        "reason",
                        json!(format!("node '{node_id}' does not exist in the graph")),
                    ),
                ],
            ));
        }
        list(&mut state).push(node_id.to_string());
        Ok(())
    }

    /// Python `add_edge` (`drawable.py:104-124`).
    ///
    /// Three arms, in Python's order: a source that is a loop node always
    /// records a *conditional* self/target edge and ignores the arguments
    /// (`:107-109`); a non-conditional call records exactly one edge
    /// (`:110-113`); a conditional call fans out over the selector's declared
    /// targets, labelling each edge with its branch data (`:114-124`).
    pub fn add_edge(
        &self,
        source: &str,
        target: Option<&str>,
        conditional: bool,
        streaming: bool,
        data: Option<&dyn Selector>,
    ) {
        let mut state = self.lock();
        let edge_data = match data {
            Some(selector) => DrawableEdgeData::Selector(selector),
            None => DrawableEdgeData::None,
        };
        push_edges(
            &mut state,
            source,
            target,
            conditional,
            streaming,
            &edge_data,
        );
    }

    /// Python `get_graph` (`drawable.py:138-140`) — a clone (divergence 6).
    pub fn get_graph(&self) -> DrawableGraph {
        self.lock().graph.clone()
    }

    /// Python `to_mermaid` (`drawable.py:126-128`): render the shadow graph as
    /// Mermaid flowchart source, delegating to [`super::mermaid`].
    ///
    /// The method lives here (not in `mermaid.rs`) because it is the only
    /// caller that needs the locked [`DrawableState`], which is private to this
    /// module. Python's no-`mermaid` stub raises `ImportError` from here when
    /// the optional package is missing (`drawable.py:143-159`); the port has no
    /// such state (`mermaid.rs`, divergence 1).
    pub fn to_mermaid(
        &self,
        title: &str,
        expand_subgraph: super::mermaid::ExpandSubgraph,
        enable_animation: bool,
    ) -> Result<String, BaseError> {
        let state = self.lock();
        super::mermaid::to_mermaid(&state.graph, title, expand_subgraph, enable_animation)
    }
}

/// The `data` argument of [`Drawable::add_edge`], lifted out of the borrow of
/// the locked state so the edge builder can be a free function.
enum DrawableEdgeData<'a> {
    /// `data=None` (or a non-`BranchRouter` object under the old reflection
    /// path — divergence 3).
    None,
    /// The selector probe of divergence 3.
    Selector(&'a dyn Selector),
}

/// Python's `self.add_edge(node_id, node_id)` for loop components
/// (`drawable.py:73`) and the sub-workflow arm's node insert.
fn add_subgraph_node(state: &mut DrawableState, node_id: &str, subgraph: DrawableGraph) {
    // Python discovers the subgraph's end nodes by out-degree when the inner
    // workflow never declared any (`drawable.py:61-70`).
    let mut subgraph = subgraph;
    if subgraph.end_nodes.is_empty() {
        let mut out_degrees: Vec<(String, u32)> =
            subgraph.nodes.keys().map(|id| (id.clone(), 0u32)).collect();
        for edge in &subgraph.edges {
            match out_degrees.iter_mut().find(|(id, _)| id == &edge.source) {
                Some((_, degree)) => *degree += 1,
                None => out_degrees.push((edge.source.clone(), 1)),
            }
        }
        for (id, degree) in out_degrees {
            if degree == 0 {
                subgraph.end_nodes.push(id);
            }
        }
    }
    state.graph.nodes.insert(
        node_id.to_string(),
        DrawableGraphNode::Subgraph(DrawableSubgraphNode::new(node_id, Some(Box::new(subgraph)))),
    );
}

/// Python `Drawable.add_edge`'s body (`drawable.py:106-124`), on an
/// already-locked state.
fn push_edges(
    state: &mut DrawableState,
    source: &str,
    target: Option<&str>,
    conditional: bool,
    streaming: bool,
    data: &DrawableEdgeData<'_>,
) {
    if state.loop_nodes.contains(source) {
        state.graph.edges.push(DrawableEdge {
            source: source.to_string(),
            target: target.map(|t| t.to_string()),
            conditional: true,
            ..Default::default()
        });
        return;
    }
    if !conditional {
        state.graph.edges.push(DrawableEdge {
            source: source.to_string(),
            target: target.map(|t| t.to_string()),
            conditional,
            streaming,
            ..Default::default()
        });
        return;
    }
    let drawable_branch_router = match data {
        DrawableEdgeData::Selector(selector) => selector.drawable_branch_targets(),
        DrawableEdgeData::None => None,
    };
    // Python keeps two parallel lists (`targets`, `datas`) and indexes the
    // label list with the target index (`drawable.py:121-124`); the probe
    // returns the same pair, so a short `datas` simply yields `None` labels.
    let (targets, datas) = match drawable_branch_router {
        Some(branch) => (branch.targets, branch.datas),
        None => (Vec::new(), Vec::new()),
    };
    for (index, branch_target) in targets.into_iter().enumerate() {
        state.graph.edges.push(DrawableEdge {
            source: source.to_string(),
            target: Some(branch_target),
            data: datas.get(index).cloned(),
            conditional,
            streaming,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    use crate::workflow::base::{drawable_env_guard, DrawableEnvVar, WorkflowCard};
    use crate::workflow::components::condition::AlwaysTrue;
    use crate::workflow::components::flow::{
        BranchComponent, BranchCondition, LoopComponent, LoopGroup, Start, SubWorkflowComponent,
    };
    use crate::workflow::config::WorkflowConfig;
    use crate::workflow::engine::AddWorkflowCompArgs;
    use crate::workflow::Workflow;

    /// A loop group holding one pass-through node, declared as both its start
    /// and its end — the smallest group [`LoopComponent::new`] accepts.
    fn one_node_loop_group() -> LoopGroup {
        let mut group = LoopGroup::new();
        group
            .add_workflow_comp("body", &Start, AddWorkflowCompArgs::default())
            .expect("body node");
        group.start_comp("body").expect("start");
        group.end_comp("body").expect("end");
        group
    }

    #[test]
    fn empty_graph_is_the_python_constructor() {
        let drawable = Drawable::new();
        let graph = drawable.get_graph();
        assert!(graph.nodes.is_empty());
        assert!(graph.edges.is_empty());
        assert!(graph.start_nodes.is_empty());
        assert!(graph.end_nodes.is_empty());
        assert!(graph.break_nodes.is_empty());
    }

    #[test]
    fn set_start_node_rejects_an_unknown_id() {
        let drawable = Drawable::new();
        let error = drawable.set_start_node("start").unwrap_err();
        assert_eq!(error.status(), StatusCode::DrawableGraphStartNodeInvalid);
        assert_eq!(error.status().name(), "DRAWABLE_GRAPH_START_NODE_INVALID");
    }

    #[test]
    fn set_end_node_rejects_an_unknown_id() {
        let drawable = Drawable::new();
        let error = drawable.set_end_node("end").unwrap_err();
        assert_eq!(error.status(), StatusCode::DrawableGraphEndNodeInvalid);
    }

    #[test]
    fn set_break_node_rejects_an_unknown_id() {
        let drawable = Drawable::new();
        let error = drawable.set_break_node("break").unwrap_err();
        assert_eq!(error.status(), StatusCode::DrawableGraphBreakNodeInvalid);
    }

    #[test]
    fn a_plain_edge_records_both_ends_and_no_data() {
        let drawable = Drawable::new();
        drawable.add_edge("a", Some("b"), false, false, None);
        let graph = drawable.get_graph();
        assert_eq!(graph.edges.len(), 1);
        assert_eq!(graph.edges[0].source, "a");
        assert_eq!(graph.edges[0].target.as_deref(), Some("b"));
        assert_eq!(graph.edges[0].data, None);
        assert!(!graph.edges[0].conditional);
        assert!(!graph.edges[0].streaming);
    }

    #[test]
    fn a_stream_edge_is_marked_streaming() {
        let drawable = Drawable::new();
        drawable.add_edge("a", Some("b"), false, true, None);
        let graph = drawable.get_graph();
        assert!(graph.edges[0].streaming);
        assert!(!graph.edges[0].conditional);
    }

    #[test]
    fn a_conditional_edge_without_declared_targets_draws_nothing() {
        // Python would have reflected the selector's `Literal[...]` return
        // annotation here (divergence 3).
        let drawable = Drawable::new();
        drawable.add_edge("a", None, true, false, None);
        assert!(drawable.get_graph().edges.is_empty());
    }

    #[test]
    fn a_plain_component_becomes_a_markable_node() {
        // The `else` arm of `drawable.py:79-80`: no subgraph, no router.
        let drawable = Drawable::new();
        drawable.add_node("start", &Start);
        drawable.set_start_node("start").expect("start is known");
        let graph = drawable.get_graph();
        assert_eq!(
            graph.nodes.keys().cloned().collect::<Vec<_>>(),
            vec!["start"]
        );
        assert!(graph.nodes["start"].as_subgraph().is_none());
        assert_eq!(graph.start_nodes, vec!["start".to_string()]);
        assert!(graph.edges.is_empty());
    }

    #[test]
    fn a_node_without_a_drawable_router_adds_no_edge() {
        // `drawable.py:79-80`: the node is recorded even when the component
        // carries no `WORKFLOW_DRAWABLE`-enabled router (the gate was off when
        // the router was built), but no conditional edge follows.
        let _guard = drawable_env_guard();
        let branch = {
            let _env = DrawableEnvVar::off();
            let branch = BranchComponent::new();
            branch
                .add_branch(
                    BranchCondition::Expression("state.x > 1".into()),
                    "t1",
                    Some("b1"),
                )
                .expect("branch");
            branch
        };

        let drawable = Drawable::new();
        drawable.add_node("branch_1", &branch);
        let graph = drawable.get_graph();
        assert!(graph.nodes.contains_key("branch_1"));
        assert!(graph.edges.is_empty());
    }

    #[test]
    fn a_branch_router_fans_out_into_labelled_conditional_edges() {
        // `drawable.py:77-78` + `:114-124`: the router's `(targets, datas)`
        // pairs become one conditional edge each, the label riding in `data`.
        let _guard = drawable_env_guard();
        let branch = {
            let _env = DrawableEnvVar::on();
            let branch = BranchComponent::new();
            // A `str` condition overrides the branch id with its own text
            // (`branch_router.py:59-61`); a `Condition` keeps the id, and an
            // unnamed branch labels with `""`.
            branch
                .add_branch(
                    BranchCondition::Expression("state.x > 1".into()),
                    "t1",
                    Some("b1"),
                )
                .expect("expression branch");
            branch
                .add_branch(BranchCondition::Condition(Arc::new(AlwaysTrue)), "t2", None)
                .expect("condition branch");
            branch
        };

        let drawable = Drawable::new();
        drawable.add_node("branch_1", &branch);
        let graph = drawable.get_graph();
        let labelled: Vec<(&str, Option<&str>)> = graph
            .edges
            .iter()
            .map(|edge| (edge.target.as_deref().unwrap_or(""), edge.data.as_deref()))
            .collect();
        assert_eq!(
            labelled,
            vec![("t1", Some("state.x > 1")), ("t2", Some(""))]
        );
        assert!(graph.edges.iter().all(|edge| edge.conditional));
        assert_eq!(graph.edges[0].source, "branch_1");
    }

    #[test]
    fn a_loop_component_becomes_a_subgraph_node_with_a_self_edge() {
        // `drawable.py:58-73`: the group's own graph is nested, the loop node
        // joins `_loop_nodes`, and the self edge is added right away.
        let _guard = drawable_env_guard();
        let loop_comp = {
            let _env = DrawableEnvVar::on();
            let group = one_node_loop_group();
            LoopComponent::new(Arc::new(group), json!({})).expect("loop component")
        };

        let drawable = Drawable::new();
        drawable.add_node("loop_1", &loop_comp);
        // A later edge out of a loop node is forced conditional and swallows
        // its arguments (`drawable.py:107-109`) — including `streaming`.
        drawable.add_edge("loop_1", Some("next"), false, true, None);

        let graph = drawable.get_graph();
        let inner = graph.nodes["loop_1"]
            .as_subgraph()
            .expect("loop node is a subgraph node")
            .subgraph
            .as_ref()
            .expect("the loop arm nests the group's graph");
        assert_eq!(
            inner.nodes.keys().cloned().collect::<Vec<_>>(),
            vec!["body"]
        );
        assert_eq!(inner.start_nodes, vec!["body".to_string()]);
        assert_eq!(inner.end_nodes, vec!["body".to_string()]);
        assert_eq!(graph.edges.len(), 2);
        assert_eq!(graph.edges[0].target.as_deref(), Some("loop_1"));
        assert!(graph.edges[0].conditional);
        assert_eq!(graph.edges[1].target.as_deref(), Some("next"));
        assert!(graph.edges[1].conditional);
        assert!(
            !graph.edges[1].streaming,
            "the loop arm ignores its arguments"
        );
    }

    #[test]
    fn a_sub_workflow_component_nests_the_inner_graph_verbatim() {
        // `drawable.py:74-76`: the inner workflow's graph, nested **as is** —
        // the out-degree end-node discovery of `:61-70` belongs to the loop
        // arm alone, so an inner workflow that declared no end keeps an empty
        // `end_nodes` here (and the renderer decides what to make of that).
        let _guard = drawable_env_guard();
        let sub_workflow = {
            let _env = DrawableEnvVar::on();
            let mut inner = Workflow::from_config(WorkflowConfig::new(WorkflowCard::default()));
            inner
                .internal_mut()
                .add_workflow_comp("body", &Start, AddWorkflowCompArgs::default())
                .expect("body node");
            SubWorkflowComponent::new(inner, false)
        };

        let drawable = Drawable::new();
        drawable.add_node("sub_1", &sub_workflow);
        let graph = drawable.get_graph();
        let inner = graph.nodes["sub_1"]
            .as_subgraph()
            .expect("sub-workflow is a subgraph node")
            .subgraph
            .as_ref()
            .expect("the sub-workflow arm nests the inner graph");
        assert_eq!(
            inner.nodes.keys().cloned().collect::<Vec<_>>(),
            vec!["body"]
        );
        assert!(inner.start_nodes.is_empty());
        assert!(inner.end_nodes.is_empty());
        assert!(graph.edges.is_empty());
    }

    #[test]
    fn end_node_discovery_ignores_edges_into_unknown_nodes() {
        // `drawable.py:62-69`: `out_degrees` starts from the graph's nodes and
        // an edge adds an entry for a source it does not know — that entry is
        // born at 0 and immediately incremented, so it is never mistaken for a
        // sink. Insertion order decides the order of the discovered list.
        let mut state = DrawableState::default();
        let mut subgraph = DrawableGraph::default();
        subgraph
            .nodes
            .insert("a".into(), DrawableNode::new("a").into());
        subgraph
            .nodes
            .insert("b".into(), DrawableNode::new("b").into());
        subgraph.edges.push(DrawableEdge {
            source: "a".into(),
            target: Some("b".into()),
            ..Default::default()
        });
        subgraph.edges.push(DrawableEdge {
            source: "ghost".into(),
            target: Some("a".into()),
            ..Default::default()
        });
        add_subgraph_node(&mut state, "n", subgraph);
        let inner = state.graph.nodes["n"].as_subgraph().unwrap();
        assert_eq!(
            inner.subgraph.as_ref().unwrap().end_nodes,
            vec!["b".to_string()]
        );
    }

    #[test]
    fn a_declared_end_node_suppresses_the_discovery() {
        // `drawable.py:61`: the discovery only runs on an empty `end_nodes`.
        let mut state = DrawableState::default();
        let mut subgraph = DrawableGraph::default();
        subgraph
            .nodes
            .insert("a".into(), DrawableNode::new("a").into());
        subgraph.end_nodes.push("a".to_string());
        add_subgraph_node(&mut state, "n", subgraph);
        let inner = state.graph.nodes["n"].as_subgraph().unwrap();
        assert_eq!(
            inner.subgraph.as_ref().unwrap().end_nodes,
            vec!["a".to_string()]
        );
    }
}
