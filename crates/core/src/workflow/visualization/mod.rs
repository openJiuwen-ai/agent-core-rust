//! Workflow visualization — Rust port of
//! `openjiuwen/core/graph/visualization/` (v0.1.19, 419 lines across five
//! modules: `drawable.py` 356 + the four dataclass files 63).
//!
//! # Why this package lives under `workflow`
//!
//! Upstream keeps the package under `graph/visualization/`, but
//! `drawable.py:21-22,53-57` imports `openjiuwen.core.workflow`
//! (`ComponentComposable`, `BranchRouter`, `LoopComponent`,
//! `AdvancedLoopComponent`, `SubWorkflowComponent`, `BranchComponent`,
//! `IntentDetectionComponent`) — a `graph → workflow` edge. The Rust port's
//! [`crate::graph`] independence gate (`arch_graph_independence`) forbids that
//! direction, so the whole package is re-homed to the consumer's side; the
//! alignment table records the move in its `graph/visualization/drawable.py`
//! row.
//!
//! # Layout
//!
//! | Python | Rust |
//! |---|---|
//! | `drawable.py` | [`drawable`] (+ the renderer in [`mermaid`]) |
//! | `drawable_edge.py` | [`drawable_edge`] |
//! | `drawable_graph.py` | [`drawable_graph`] |
//! | `drawable_node.py` | [`drawable_node`] |
//! | `drawable_subgraph_node.py` | [`drawable_subgraph_node`] |
//!
//! [`mermaid`] is Rust-only: upstream renders through the third-party
//! `mermaid` package (`mermaid-py` 0.8.3) and keeps only a thin delegating
//! class in `drawable.py` (`_MermaidDiagram`, `drawable.py:163-356`), so the
//! port's byte-for-byte replacement of that package lives in its own file.
//!
//! Upstream's `visualization/__init__.py` is **empty** and
//! `workflow/__init__.py` never imports the package (only `_workflow.py` does,
//! lazily, under the `WORKFLOW_DRAWABLE` gate), so nothing here is re-exported
//! at the `workflow` root either.
//!
//! # Divergences from Python
//!
//! Each file carries its own list; the ones that only make sense package-wide:
//!
//! 1. **The Mermaid renderer's package gate becomes a build-time choice.**
//!    Python guards the `mermaid` import and raises `ImportError` from every
//!    entry point when the optional package is missing
//!    (`drawable.py:11-18,143-159`); Rust's text rendering needs no dependency
//!    at all, so it is compiled in unconditionally and the PNG/SVG paths are
//!    not ported (they would call the `mermaid.ink` service — design §10.1
//!    forbids that runtime dependency). See [`mermaid`] for the entry-point
//!    mapping.
//! 2. **The branch-label plumbing crosses the layer boundary.** Python's
//!    `DrawableBranchRouter` is a `graph/visualization` dataclass that
//!    `workflow` fills in; here the type lives in
//!    [`crate::graph::pregel::router`] so
//!    [`Selector`](crate::graph::pregel::router::Selector) can name it in its
//!    probe signature, and [`drawable_edge`] re-exports it.

pub mod drawable;
pub mod drawable_edge;
pub mod drawable_graph;
pub mod drawable_node;
pub mod drawable_subgraph_node;
pub mod mermaid;

pub use drawable::Drawable;
pub use drawable_edge::{DrawableBranchRouter, DrawableEdge};
pub use drawable_graph::{DrawableGraph, DrawableGraphNode};
pub use drawable_node::DrawableNode;
pub use drawable_subgraph_node::DrawableSubgraphNode;
pub use mermaid::ExpandSubgraph;
