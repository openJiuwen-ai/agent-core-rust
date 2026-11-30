//! Graph construction contract — Rust port of the `Graph` ABC in
//! `openjiuwen/core/graph/base.py:39-58` (v0.1.19).
//!
//! Python declares an all-pass `ABC` (every method body is `pass` — the
//! interface sketch consumers program against, `PregelGraph` being the only
//! real implementation). The ABC was left unported at C14 (module notes in
//! [`crate::graph::executable`]); it is pulled forward to C26 because
//! `workflow::components::ComponentComposable::add_component` receives a graph
//! and must not name the concrete `PregelGraph` (components are also inserted
//! by future alternative assemblers — the ABC's whole point).
//!
//! | Python (base.py) | Rust | Note |
//! |---|---|---|
//! | `start_node`/`end_node`/`add_node`/`add_edge`/`add_conditional_edges`/`compile`/`get_nodes` (39-58) | same names | signatures follow the real `PregelGraph` (C20/C22), not the ABC's untyped sketch |
//! | `compile(session, **kwargs)` | `compile(session, context: Option<Value>)` | the ABC's `**kwargs` is concrete-ified to the single `context` kwarg `PregelGraph::compile` reads |
//! | — | [`Graph::register_branch_targets`] | NOT on the ABC; `PregelGraph` has it and `branch_comp.py:44` probes `hasattr` — §9.2 prescribes promoting it to the trait so the probe disappears |
//!
//! # Divergence from the design sketch (§7.1)
//!
//! - `compile` returns `Result<CompiledGraph, BaseError>` (the real C22
//!   signature), not the sketch's `async ... Arc<CompiledGraph>`; it is a
//!   synchronous builder on both sides (Python `compile` awaits nothing).
//! - The ABC's methods return `Self` for chaining; a Rust trait method
//!   returning `&mut Self` cannot build a vtable (not dyn-compatible), so
//!   the builder methods return **`&mut dyn Graph`** — chaining through the
//!   object seam is preserved, and the concrete `PregelGraph` keeps its
//!   inherent fluent API (`&mut PregelGraph`) for facade-side building.

use std::collections::HashSet;
use std::sync::Arc;

use indexmap::IndexMap;
use serde_json::Value;

use crate::common::exception::BaseError;
use crate::graph::executable::{Executable, Router};
use crate::graph::stream_actor::ActorManager;
use crate::graph::vertex::Vertex;
use crate::graph::{CompiledGraph, EdgeSource, PregelGraph};
use crate::session::internal::BaseSession;

/// The workflow graph a component registers itself into (Python `Graph` ABC,
/// `base.py:39`).
///
/// `PregelGraph` is the reference implementation ([`impl Graph for
/// PregelGraph`] delegates to its inherent builders); the component layer's
/// `add_component` consumes `&mut dyn Graph`. Builder methods return
/// `&mut dyn Graph` (not `&mut Self` — that would break dyn compatibility)
/// so chaining works through the seam, exactly like the ABC's `-> Self`.
pub trait Graph: Send + Sync {
    /// Mark `node_id` as an entry node (Python `start_node`, base.py:40).
    fn start_node(&mut self, node_id: &str) -> Result<&mut dyn Graph, BaseError>;

    /// Mark `node_id` as the exit node (Python `end_node`, base.py:43).
    fn end_node(&mut self, node_id: &str) -> Result<&mut dyn Graph, BaseError>;

    /// Register an executable under `node_id` (Python `add_node`, base.py:46).
    fn add_node(
        &mut self,
        node_id: &str,
        node: Arc<dyn Executable>,
        wait_for_all: bool,
    ) -> Result<&mut dyn Graph, BaseError>;

    /// Record a raw edge (Python `add_edge`, base.py:49).
    fn add_edge(&mut self, source: EdgeSource, target: &str) -> Result<&mut dyn Graph, BaseError>;

    /// Attach a router to `source_node_id` (Python `add_conditional_edges`,
    /// base.py:52).
    fn add_conditional_edges(
        &mut self,
        source_node_id: &str,
        router: Router,
    ) -> Result<&mut dyn Graph, BaseError>;

    /// Declare the possible targets of a branch node (NOT on the Python ABC;
    /// `PregelGraph::register_branch_targets` probed via `hasattr` by
    /// `branch_comp.py:44` — promoted to the trait per design §9.2 so the
    /// duck-typing disappears).
    fn register_branch_targets(
        &mut self,
        branch_node_id: &str,
        targets: HashSet<String>,
    ) -> &mut dyn Graph;

    /// Validate + freeze the graph (Python `compile`, base.py:55).
    ///
    /// `context` and `actor_manager` concretize the ABC's `**kwargs` (the
    /// shouting convention recorded in this module's docs); `actor_manager`
    /// joined them with the β inversion (design doc §5.3, 2026-10-08) — the
    /// vertex-facing streaming handle the session no longer carries.
    fn compile(
        &mut self,
        session: Arc<dyn BaseSession>,
        context: Option<Value>,
        actor_manager: Option<Arc<dyn ActorManager>>,
    ) -> Result<CompiledGraph, BaseError>;

    /// The registered vertices, insertion-ordered (Python `get_nodes`,
    /// base.py:58 — Python copies the dict, Rust lends the map).
    fn get_nodes(&self) -> &IndexMap<String, Arc<Vertex>>;
}

impl Graph for PregelGraph {
    fn start_node(&mut self, node_id: &str) -> Result<&mut dyn Graph, BaseError> {
        PregelGraph::start_node(self, node_id).map(|g| g as &mut dyn Graph)
    }

    fn end_node(&mut self, node_id: &str) -> Result<&mut dyn Graph, BaseError> {
        PregelGraph::end_node(self, node_id).map(|g| g as &mut dyn Graph)
    }

    fn add_node(
        &mut self,
        node_id: &str,
        node: Arc<dyn Executable>,
        wait_for_all: bool,
    ) -> Result<&mut dyn Graph, BaseError> {
        PregelGraph::add_node(self, node_id, node, wait_for_all).map(|g| g as &mut dyn Graph)
    }

    fn add_edge(&mut self, source: EdgeSource, target: &str) -> Result<&mut dyn Graph, BaseError> {
        PregelGraph::add_edge(self, source, target).map(|g| g as &mut dyn Graph)
    }

    fn add_conditional_edges(
        &mut self,
        source_node_id: &str,
        router: Router,
    ) -> Result<&mut dyn Graph, BaseError> {
        PregelGraph::add_conditional_edges(self, source_node_id, router)
            .map(|g| g as &mut dyn Graph)
    }

    fn register_branch_targets(
        &mut self,
        branch_node_id: &str,
        targets: HashSet<String>,
    ) -> &mut dyn Graph {
        PregelGraph::register_branch_targets(self, branch_node_id, targets) as &mut dyn Graph
    }

    fn compile(
        &mut self,
        session: Arc<dyn BaseSession>,
        context: Option<Value>,
        actor_manager: Option<Arc<dyn ActorManager>>,
    ) -> Result<CompiledGraph, BaseError> {
        PregelGraph::compile(self, session, context, actor_manager)
    }

    fn get_nodes(&self) -> &IndexMap<String, Arc<Vertex>> {
        PregelGraph::get_nodes(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::executable::Executable;
    use serde_json::json;

    // C25's engine tests already exercise PregelGraph end-to-end; here only
    // the trait-object delegation is under test.

    struct StubExec;
    #[async_trait::async_trait]
    impl Executable for StubExec {}

    fn session() -> Arc<dyn BaseSession> {
        // A minimal non-node BaseSession (the same shape the graph.rs tests use).
        Arc::new(crate::session::agent_session::AgentSession::new(
            "t".to_string(),
            std::sync::Arc::new(crate::session::config::Config::new()),
            None,
            crate::session::agent_session::AgentCard::default(),
            None,
        ))
    }

    #[test]
    fn graph_trait_delegates_to_pregel_inherent_builders() {
        let mut g = PregelGraph::new();
        let dyn_g: &mut dyn Graph = &mut g;
        dyn_g
            .add_node("n1", Arc::new(StubExec), false)
            .expect("add_node");
        dyn_g.add_edge(EdgeSource::Single("n1".to_string()), "n2").expect("edge");
        dyn_g.start_node("n1").expect("start");
        dyn_g.end_node("n2").expect("end");
        assert!(dyn_g.get_nodes().contains_key("n1"));
    }

    #[test]
    fn graph_trait_register_branch_targets_and_compile() {
        let mut g = PregelGraph::new();
        let dyn_g: &mut dyn Graph = &mut g;
        dyn_g
            .add_node("b1", Arc::new(StubExec), false)
            .expect("add_node");
        dyn_g
            .add_node("t1", Arc::new(StubExec), false)
            .expect("add_node");
        dyn_g
            .add_node("t2", Arc::new(StubExec), false)
            .expect("add_node");
        dyn_g.start_node("b1").expect("start");
        dyn_g.end_node("t1").expect("end");
        dyn_g.register_branch_targets("b1", HashSet::from(["t1".into(), "t2".into()]));
        // compile through the trait (C22's inherent path re-run via &mut dyn Graph).
        let compiled = dyn_g.compile(session(), Some(json!({})), None).expect("compile");
        let _ = compiled;
    }
}
