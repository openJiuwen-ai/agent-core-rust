//! `DrawableEdge` — Rust port of `openjiuwen/core/graph/visualization/drawable_edge.py`
//! (v0.1.19, 26 lines).
//!
//! ```text
//! Python (drawable_edge.py)     Rust (this file)
//! Stringifiable 7-11            — (see divergence 1)
//! DrawableEdge 14-20            DrawableEdge
//! DrawableBranchRouter 23-26    re-exported from graph::pregel::router
//! ```
//!
//! # Divergences from Python
//!
//! - **`Stringifiable` (7-11) has no Rust twin.** The protocol exists only to
//!   type the `data` field's `__str__`; Rust renders the message where the edge
//!   is created, so `data` is a plain `Option<String>`. The renderer's
//!   `f'|"{message}"|'` interpolation therefore cannot fail at draw time.
//! - **`DrawableBranchRouter` is declared in the graph layer**
//!   ([`crate::graph::pregel::router::DrawableBranchRouter`]) and re-exported
//!   here so this module's surface still matches the Python file. The move is
//!   forced by the probing rule: the visualizer obtains the pair through
//!   [`Selector::drawable_branch_targets`](crate::graph::pregel::router::Selector::drawable_branch_targets),
//!   and `crate::graph` must not name a `crate::workflow` type
//!   (`arch_graph_independence`). It is the same shape as Python's class
//!   (`targets` + `datas`, insertion-ordered).

/// Python `DrawableBranchRouter` (`drawable_edge.py:23-26`) — re-exported from
/// its graph-layer home. See the module divergences.
pub use crate::graph::pregel::router::DrawableBranchRouter;

/// Python `DrawableEdge` (`drawable_edge.py:14-20`) — one drawn connection.
///
/// `target` is optional because the conditional-edge path builds an edge per
/// branch target *without* passing `target` (`drawable.py:122-124`), leaving
/// Python's default `None` in place; the other two constructors always pass it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DrawableEdge {
    /// Python `source`.
    pub source: String,
    /// Python `target` — `None` on the fanned-out conditional edges (see the
    /// struct docs).
    pub target: Option<String>,
    /// Python `data` — the branch label the renderer prints as
    /// `|"<label>"|`; see divergence 1 for why it is a `String` here.
    pub data: Option<String>,
    /// Python `conditional`.
    pub conditional: bool,
    /// Python `streaming`.
    pub streaming: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_the_python_default_argument_list() {
        let edge = DrawableEdge {
            source: "a".to_string(),
            ..Default::default()
        };
        assert_eq!(edge.target, None);
        assert_eq!(edge.data, None);
        assert!(!edge.conditional);
        assert!(!edge.streaming);
    }
}
