//! `DrawableNode` — Rust port of `openjiuwen/core/graph/visualization/drawable_node.py`
//! (v0.1.19, 10 lines).
//!
//! ```text
//! Python (drawable_node.py)   Rust (this file)
//! DrawableNode 7-10           DrawableNode
//!   id: str 9                   id: String
//!   name: Optional[str] 10      name: Option<String>
//!   metadata: Optional[dict] 10 metadata: Option<Map<String, Value>>
//! ```

use serde_json::{Map, Value};

/// Python `DrawableNode` (`drawable_node.py:7-10`) — the visualization-side
/// projection of one graph node: an id plus two optional labels.
///
/// # Divergences from Python
///
/// - **Positional construction.** Python's `DrawableNode(node_id)` fills the
///   two optional fields from their defaults; Rust has no default arguments,
///   so [`DrawableNode::new`] takes the id and the two fields stay at `None`.
/// - **`dict[str, Any]` metadata** is typed `Map<String, Value>` (the crate's
///   default `serde_json::Map` spelling).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DrawableNode {
    /// Python `id`.
    pub id: String,
    /// Python `name`.
    pub name: Option<String>,
    /// Python `metadata`.
    pub metadata: Option<Map<String, Value>>,
}

impl DrawableNode {
    /// Python `DrawableNode(node_id)` — the only construction the drawable
    /// builder uses (`drawable.py:78,81`).
    pub fn new(id: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name: None,
            metadata: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_fills_only_the_id() {
        let node = DrawableNode::new("start");
        assert_eq!(node.id, "start");
        assert_eq!(node.name, None);
        assert_eq!(node.metadata, None);
    }
}
