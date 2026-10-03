//! `DrawableSubgraphNode` — Rust port of
//! `openjiuwen/core/graph/visualization/drawable_subgraph_node.py` (v0.1.19,
//! 12 lines).
//!
//! ```text
//! Python (drawable_subgraph_node.py)  Rust (this file)
//! DrawableSubgraphNode(DrawableNode)  DrawableSubgraphNode
//!   subgraph 13                         node: DrawableNode
//!                                       subgraph: Option<Box<DrawableGraph>>
//! ```
//!
//! # Divergences from Python
//!
//! - **Inheritance becomes composition.** Python's `DrawableSubgraphNode` *is*
//!   a `DrawableNode` with one extra field; Rust has no field-adding
//!   inheritance, so the base node is embedded as [`Self::node`] and the
//!   graph's node table holds an enum
//!   ([`DrawableGraphNode`](super::drawable_graph::DrawableGraphNode)) that
//!   discriminates the two shapes — the same 判别代替继承 decision the crate
//!   already made for `Message`/`TriggerMessage`/`BarrierMessage` (design
//!   §11.1).
//! - **`Box` around the subgraph** breaks the
//!   `DrawableGraph → DrawableGraphNode → DrawableSubgraphNode → DrawableGraph`
//!   type cycle that Python's reference semantics hides.
//! - **`subgraph=None` is unrepresentable in the loop/sub-workflow paths.**
//!   `Drawable::add_node` always hands over a graph (`drawable.py:71,75-76`);
//!   Python's `Optional` default is only reachable by constructing the node by
//!   hand, which then crashes the renderer on `node.subgraph.nodes`
//!   (`drawable.py:281`). The field stays `Option` to mirror the dataclass.

use super::drawable_graph::DrawableGraph;
use super::drawable_node::DrawableNode;

/// Python `DrawableSubgraphNode` (`drawable_subgraph_node.py:11-13`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DrawableSubgraphNode {
    /// The inherited `DrawableNode` fields.
    pub node: DrawableNode,
    /// Python `subgraph`.
    pub subgraph: Option<Box<DrawableGraph>>,
}

impl DrawableSubgraphNode {
    /// Python `DrawableSubgraphNode(id=node_id, subgraph=...)` — the id lands
    /// on the embedded base node.
    pub fn new(id: impl Into<String>, subgraph: Option<Box<DrawableGraph>>) -> Self {
        Self {
            node: DrawableNode::new(id),
            subgraph,
        }
    }

    /// Python's inherited `.id` attribute.
    pub fn id(&self) -> &str {
        &self.node.id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn id_reads_through_to_the_embedded_node() {
        let node = DrawableSubgraphNode::new("l", Some(Box::new(DrawableGraph::default())));
        assert_eq!(node.id(), "l");
        assert!(node.subgraph.is_some());
    }
}
