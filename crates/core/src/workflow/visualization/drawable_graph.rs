//! `DrawableGraph` — Rust port of
//! `openjiuwen/core/graph/visualization/drawable_graph.py` (v0.1.19, 16 lines).
//!
//! ```text
//! Python (drawable_graph.py)  Rust (this file)
//! DrawableGraph 10-16         DrawableGraph
//!   nodes: dict[str, ...] 12    nodes: IndexMap<String, DrawableGraphNode>
//!   edges: List[...] 13          edges: Vec<DrawableEdge>
//!   start_nodes: List[...] 14    start_nodes: Vec<String>   (see divergence 2)
//!   end_nodes: List[...] 15      end_nodes: Vec<String>
//!   break_nodes: Optional[...] 16 break_nodes: Vec<String>
//! ```
//!
//! # Divergences from Python
//!
//! - **A genuinely heterogeneous node table.** Python's dict holds both
//!   `DrawableNode` and `DrawableSubgraphNode` values; Rust discriminates them
//!   with [`DrawableGraphNode`] (判别代替继承, design §11.1).
//! - **`start_nodes`/`end_nodes`/`break_nodes` hold **ids**, not node
//!   objects.** Python appends the very object stored in `nodes`
//!   (`drawable.py:88,95,102`) and later tests membership with dataclass
//!   equality (`drawable.py:256,289`) and re-looks-up by
//!   `.id` (`drawable.py:304-306`). Since `nodes` is keyed by id and ids are
//!   unique, an id list is equivalent — and it keeps the two lists from
//!   pinning stale copies of nodes that are re-written in place. The one place
//!   the object form is read, `_gen_mermaid_node`'s `get_node_by_id(...)`, is a
//!   dict lookup by id either way.
//! - **`break_nodes: Optional[List[...]]` → `Vec`.** Python's `optional` never
//!   holds `None` (`Drawable.__init__` seeds `[]`, `drawable.py:48`), and the
//!   one reader iterates it unconditionally (`drawable.py:306`) — a `None`
//!   would crash. The type-level form is a plain vector.
//! - **`dict` → `IndexMap`.** Python's insertion order is load-bearing: the
//!   renderer allocates `node_N` ids by walking `graph.nodes.values()`
//!   (`drawable.py:248`, `:281`), so node numbering follows insertion order.
//!   `serde_json::Map` is `IndexMap`-backed now that the workspace enables
//!   `serde_json`'s `preserve_order`, but `nodes` is a typed map holding
//!   `DrawableNode` values, not a `Value` leaf — so it still carries the order
//!   with the crate's dedicated dict-insertion-order carrier, as the other
//!   typed maps (`workflow_config.py`'s) do.

use indexmap::IndexMap;

use super::drawable_edge::DrawableEdge;
use super::drawable_node::DrawableNode;
use super::drawable_subgraph_node::DrawableSubgraphNode;

/// Python `DrawableGraph.nodes`' entry type — the discriminator that replaces
/// `DrawableSubgraphNode(DrawableNode)`'s inheritance.
#[derive(Debug, Clone, PartialEq)]
pub enum DrawableGraphNode {
    /// A plain [`DrawableNode`] (`drawable.py:78,81`).
    Node(DrawableNode),
    /// A [`DrawableSubgraphNode`] (`drawable.py:71,75-76`).
    Subgraph(DrawableSubgraphNode),
}

impl DrawableGraphNode {
    /// The node's id, whichever shape it is — Python's shared `.id` attribute.
    pub fn id(&self) -> &str {
        match self {
            Self::Node(node) => &node.id,
            Self::Subgraph(node) => node.id(),
        }
    }

    /// Python `isinstance(node, DrawableSubgraphNode)` (`drawable.py:249,282`).
    pub fn as_subgraph(&self) -> Option<&DrawableSubgraphNode> {
        match self {
            Self::Subgraph(node) => Some(node),
            Self::Node(_) => None,
        }
    }
}

impl From<DrawableNode> for DrawableGraphNode {
    fn from(node: DrawableNode) -> Self {
        Self::Node(node)
    }
}

impl From<DrawableSubgraphNode> for DrawableGraphNode {
    fn from(node: DrawableSubgraphNode) -> Self {
        Self::Subgraph(node)
    }
}

/// Python `DrawableGraph` (`drawable_graph.py:10-16`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DrawableGraph {
    /// Python `nodes` — insertion-ordered (see the module divergences).
    pub nodes: IndexMap<String, DrawableGraphNode>,
    /// Python `edges` — insertion-ordered; the renderer emits links in this
    /// order (`drawable.py:321`).
    pub edges: Vec<DrawableEdge>,
    /// Python `start_nodes` — ids (divergence 2).
    pub start_nodes: Vec<String>,
    /// Python `end_nodes` — ids.
    pub end_nodes: Vec<String>,
    /// Python `break_nodes` — ids.
    pub break_nodes: Vec<String>,
}
