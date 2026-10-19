//! `to_mermaid` — the text half of Rust port of
//! `openjiuwen/core/graph/visualization/drawable.py` (v0.1.19).
//!
//! The data half ([`super::drawable`]) builds the `DrawableGraph`; this module
//! turns it into Mermaid flowchart source. Upstream splits the work over
//! `Drawable.to_mermaid` (`drawable.py:126-128`), the `_MermaidDiagram` helper
//! class (`drawable.py:143-356`) and the third-party `mermaid` package
//! (`mermaid-py` 0.8.3, `flowchart/`), whose `FlowChart.script` the tests
//! compare byte-for-byte.
//!
//! ```text
//! Python (drawable.py)                          Rust
//! Drawable.to_mermaid 126-128                    Drawable::to_mermaid (drawable.rs)
//! _MERMAID_AVAILABLE guard 11-18                 (no dependency at all — divergence 1)
//! _MermaidDiagram.__init__ 230-232               MermaidDiagram::new
//! _MermaidDiagram._NodeIdGenerator 164-172       IdGenerator::new("node")
//! _MermaidDiagram._LinkIdGenerator 174-182       IdGenerator::new("link")
//! _MermaidDiagram._SubGraphNode 184-190          MermaidSubgraph
//! _MermaidDiagram._ExtendLink 192-228            MermaidLink (+ render)
//! _MermaidDiagram.to_mermaid 234-262             to_mermaid / render
//! _MermaidDiagram._gen_mermaid_node 276-314      project_subgraph
//! _MermaidDiagram._gen_mermaid_links 317-356     gen_links
//! _MermaidDiagram.to_mermaid_png/svg 265-274     — (not ported — divergence 2)
//! mermaid.flowchart.FlowChart 26-90              render (the script assembly)
//! mermaid.flowchart.Node 60-125                  MermaidNode (+ render)
//! mermaid.flowchart.Link 50-96                   MermaidLink (+ render)
//! mermaid.utils.text_to_snake_case 45-60         — (no-op here — divergence 3)
//! ```
//!
//! # Divergences from Python
//!
//! 1. **No `mermaid` package, no availability gate.** Python imports the
//!    third-party package at module load and swaps in a stub class raising
//!    `ImportError` from every entry point when it is missing
//!    (`drawable.py:11-18,143-159`). The port's rendering is plain string
//!    formatting, so there is nothing to guard — matching the package-wide
//!    decision recorded in [`super`] (design §10.1).
//! 2. **PNG/SVG are not ported.** `to_mermaid_png`/`to_mermaid_svg`
//!    (`drawable.py:130-136,265-274`) round-trip through `mermaid.ink`, a
//!    network service; the port never calls it (design §10.1), so
//!    [`Drawable::to_mermaid`] is the only entry point and
//!    `Workflow::draw` drops Python's `output_format` kwarg.
//! 3. **`text_to_snake_case` is a no-op and is not replicated.** Its only
//!    argument upstream is the *generated* id (`node_N`/`link_N`,
//!    `node.py:84`), which it lowercases into itself; the rendered label is
//!    `content`, which upstream does **not** touch (`node.py:85`), so a
//!    mixed-case component id survives verbatim in both implementations.
//! 4. **`_ExtendLink`'s message guard collapses into `Link`'s.** The upstream
//!    subclass re-reads the raw parameter when `self.message` is already
//!    `|`-wrapped (`drawable.py:208-209`); with `mermaid-py` 0.8.3,
//!    `Link.__init__` stores the message unwrapped (`link.py:79`), so the
//!    condition is never true and one [`MermaidLink`] covers both.
//! 5. **`title`/`enable_animation` type checks are unrepresentable.** Python
//!    raises `DRAWABLE_GRAPH_TO_MERMAID_INVALID` for a non-`str` title, a
//!    non-`bool`/negative-int `expand_subgraph` and a non-`bool`
//!    `enable_animation` (`drawable.py:237-243`); `&str` and `bool` make two of
//!    those statically impossible, and [`ExpandSubgraph`] keeps the third —
//!    see [`ExpandSubgraph::validate`].
//! 6. **`get_node_by_id`'s sentinel is unreachable.** Upstream returns the
//!    literal string `"invalid node id"` when a registered start/end/break id
//!    is missing from the projected tables (`drawable.py:296-302`); both
//!    registrations (`drawable.py:85-102`) and the out-degree discovery
//!    (`drawable.py:61-70`) only ever record ids that are in `nodes`, so the
//!    branch cannot be taken. The port returns the id itself
//!    ([`project_subgraph`]) rather than reproducing the sentinel.
//! 7. **Hands are constants.** `_gen_mermaid_links` never passes `head_left`/
//!    `head_right`, so every link uses `LINK_HEADS["none"]`/`["arrow"]`
//!    (`link.py:29-35,71-74`) — `""` and `">"`. Both are inlined in
//!    [`MermaidLink::render`] instead of being modelled.
//! 8. **`properties` is an ordered `Vec`, not a dict.** Upstream's only key is
//!    the animation flag (`drawable.py:333-334`); a `Vec<(String, String)>`
//!    keeps the rendering order deterministic without a map type.

use indexmap::IndexMap;
use serde_json::json;

use crate::common::exception::{build_error_with_kv, BaseError, StatusCode};

use super::drawable_graph::DrawableGraph;
use super::drawable_subgraph_node::DrawableSubgraphNode;

/// Python `expand_subgraph: int | bool` (`drawable.py:234`) — how deep the
/// renderer descends into subgraph nodes.
///
/// Python's `False`/`True` and `0`/`n` are two spellings of one parameter, and
/// the renderer reads them differently: a `bool` is passed down unchanged
/// while a positive `int` is decremented at every level (`drawable.py:251-254`).
/// Those are the two variants.
///
/// The negative-`int` arm of Python's guard is representable here — that is the
/// point of keeping the `int` spelling as its own variant — while the
/// non-`bool`/non-`int` arms (`""`, `"true"`, `{}`, `[]` …) are not, since the
/// parameter is typed (divergence 5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExpandSubgraph {
    /// Python's `bool` spelling — never decremented.
    Bool(bool),
    /// Python's `int` spelling — decremented once per expanded level.
    Level(i64),
}

impl Default for ExpandSubgraph {
    /// `expand_subgraph=False` — Python's default (`drawable.py:234`).
    fn default() -> Self {
        Self::Bool(false)
    }
}

impl ExpandSubgraph {
    /// Python truthiness of the parameter (`if expand_subgraph and ...`,
    /// `drawable.py:249`): `True`/a positive int expand, `False`/`0` do not.
    pub fn is_truthy(self) -> bool {
        match self {
            Self::Bool(enabled) => enabled,
            Self::Level(level) => level > 0,
        }
    }

    /// The value handed to the next level down (`drawable.py:251-254`): a
    /// `bool` is passed through, a positive int is decremented (so `1` expands
    /// one level and `0` stops).
    fn nested(self) -> Self {
        match self {
            Self::Bool(enabled) => Self::Bool(enabled),
            Self::Level(level) => Self::Level(level.saturating_sub(1)),
        }
    }

    /// Python's second type guard (`drawable.py:239-241`): an `int` must not be
    /// negative. The other two guards (non-`str` title, non-`bool` flags) are
    /// unrepresentable — see divergence 5.
    ///
    /// The `reason` string is upstream's verbatim (it says `bool` because the
    /// two accepted spellings share one message).
    fn validate(self) -> Result<(), BaseError> {
        match self {
            Self::Level(level) if level < 0 => Err(build_error_with_kv(
                StatusCode::DrawableGraphToMermaidInvalid,
                "",
                &[("reason", json!("'expand_subgraph' type is not bool"))],
            )),
            _ => Ok(()),
        }
    }
}

impl From<bool> for ExpandSubgraph {
    fn from(enabled: bool) -> Self {
        Self::Bool(enabled)
    }
}

impl From<i64> for ExpandSubgraph {
    fn from(level: i64) -> Self {
        Self::Level(level)
    }
}

/// Python `NODE_SHAPES` lookup for the two spellings the drawable layer uses
/// (`drawable.py:255-258,287-290` — `normal`/`round-edge`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NodeShape {
    /// Python `normal` — `NODE_SHAPES["normal"]` (`node.py:23`).
    Normal,
    /// Python `round-edge` — `NODE_SHAPES["round-edge"]` (`node.py:24`).
    RoundEdge,
}

impl NodeShape {
    /// The `(start, end)` bracket pair (`node.py:23-24`).
    fn brackets(self) -> (&'static str, &'static str) {
        match self {
            Self::Normal => ("[", "]"),
            Self::RoundEdge => ("(", ")"),
        }
    }
}

/// Python `mermaid.flowchart.Node` (`node.py:46`), restricted to the fields the
/// drawable layer populates.
///
/// A node with sub-nodes renders as a `subgraph` block, not as a single line —
/// upstream branches on `len(self.sub_nodes)` in `Node.__str__`
/// (`node.py:100-125`), and [`super::drawable::Drawable`]'s loop and
/// sub-workflow arms are the only producers of sub-nodes.
#[derive(Clone, Debug, PartialEq)]
struct MermaidNode {
    /// The generated id (`node_N`), *not* the component id — upstream's `id_`.
    id: String,
    /// The component id, rendered inside the brackets — upstream's `content`
    /// (`node.py:85`).
    content: String,
    /// Upstream's `shape`; irrelevant for a subgraph block.
    shape: NodeShape,
    /// Upstream's `sub_nodes`; empty renders a plain node line.
    sub_nodes: Vec<MermaidNode>,
}

impl MermaidNode {
    /// A plain node (upstream's `Node(id_=..., content=..., shape=...)`).
    fn plain(id: String, content: String, shape: NodeShape) -> Self {
        Self {
            id,
            content,
            shape,
            sub_nodes: Vec::new(),
        }
    }

    /// Python `Node.__str__` (`node.py:100-125`) with an empty style set and
    /// the default `href="#"`:
    ///
    /// - plain: `{id}{start}"{content}"{end}`
    /// - subgraph: `subgraph {id} ["{content}"]` + `\tdirection
    ///   {direction}` + the children (`\n`-joined, each prefixed with a tab) +
    ///   `end`
    ///
    /// The subgraph body's closing `end` carries no indentation: upstream joins
    /// the parts with `\n` and only the *children* get a `\t`
    /// (`node.py:103-110`).
    fn render(&self) -> String {
        if self.sub_nodes.is_empty() {
            let (start, end) = self.shape.brackets();
            return format!("{}{}\"{}\"{}", self.id, start, self.content, end);
        }
        let children = self
            .sub_nodes
            .iter()
            .map(|child| format!("\t{}", child.render()))
            .collect::<Vec<_>>()
            .join("\n");
        // `Direction.TOP_TO_BOTTOM` is the only direction the drawable layer
        // passes (`drawable.py:311`).
        format!(
            "subgraph {} [\"{}\"]\n\tdirection TB\n{}\nend",
            self.id, self.content, children
        )
    }
}

/// Python `LINK_SHAPES` (`link.py:5-10`) — the three the drawable layer picks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LinkShape {
    /// `LinkShape.NORMAL` — a plain edge (`link.py:7`).
    Normal,
    /// `LinkShape.DOTTED` — a conditional edge (`link.py:8`).
    Dotted,
    /// `LinkShape.THICK` — a streaming edge (`link.py:9`).
    Thick,
}

impl LinkShape {
    /// The operator between the two node ids (`link.py:5-9`).
    fn text(self) -> &'static str {
        match self {
            Self::Normal => "--",
            Self::Dotted => "-.-",
            Self::Thick => "==",
        }
    }
}

/// Python `_MermaidDiagram._ExtendLink` (`drawable.py:192-228`), i.e. a
/// `mermaid.flowchart.Link` (`link.py:50`) carrying the two extras the
/// drawable layer adds for animated streaming edges: an id and a property bag.
#[derive(Clone, Debug, PartialEq, Eq)]
struct MermaidLink {
    /// Upstream's `origin.id_` — a `node_N`.
    origin: String,
    /// Upstream's `end.id_` — a `node_N`.
    end: String,
    /// Upstream's `shape`.
    shape: LinkShape,
    /// Upstream's `message`: the branch label for a conditional edge, empty
    /// otherwise (`drawable.py:336`).
    message: String,
    /// Upstream's `id_`: empty unless this is an animated streaming edge
    /// (`drawable.py:332`).
    id: String,
    /// Upstream's `properties`: the animation flag, in order
    /// (`drawable.py:334`).
    properties: Vec<(String, String)>,
}

impl MermaidLink {
    /// The fan-out in [`MermaidDiagram::gen_links`] builds one link per
    /// `(source, target)` pair, all sharing the same shape/message/id — so the
    /// parameters are borrowed rather than consumed.
    fn new(
        origin: &str,
        end: &str,
        shape: LinkShape,
        message: &str,
        id: &str,
        properties: &[(String, String)],
    ) -> Self {
        Self {
            origin: origin.to_string(),
            end: end.to_string(),
            shape,
            message: message.to_string(),
            id: id.to_string(),
            properties: properties.to_vec(),
        }
    }

    /// Python `_ExtendLink.__str__` (`drawable.py:210-228`) with the heads
    /// inlined (divergence 7):
    ///
    /// `{origin} {tag}{shape}>|"{message}"| {end}` plus, when the link has
    /// properties, a second line `{tag}{{k: v, ...}}` — the continuation line
    /// is *not* indented by the caller, which only tabs the link's first line
    /// (`flowchart/__init__.py:86-87`).
    fn render(&self) -> String {
        let tag = if self.id.is_empty() {
            String::new()
        } else {
            format!("{}@", self.id)
        };
        let properties = if self.properties.is_empty() {
            String::new()
        } else {
            format!(
                "\n{}{{{}}}",
                tag,
                self.properties
                    .iter()
                    .map(|(key, value)| format!("{key}: {value}"))
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        };
        let message = if self.message.is_empty() {
            String::new()
        } else {
            format!("|\"{}\"|", self.message)
        };
        let head_left = "";
        let head_right = ">";
        let shape = self.shape.text();
        let origin = &self.origin;
        let end = &self.end;
        format!("{origin} {tag}{head_left}{shape}{head_right}{message} {end}{properties}")
    }
}

/// Python `_MermaidDiagram._SubGraphNode` (`drawable.py:184-190`) — a projected
/// subgraph: its own `subgraph` block node plus the links and the entry/exit
/// sets the parent needs to rewire.
#[derive(Clone, Debug, PartialEq)]
struct MermaidSubgraph {
    /// Upstream's `node` — the `subgraph ...` block.
    node: MermaidNode,
    /// Upstream's `subgraph_links` — emitted after every top-level link.
    links: Vec<MermaidLink>,
    /// Upstream's `subgraph_start_nodes` — rendered ids (the *nested* nodes'
    /// `node_N`).
    start_nodes: Vec<String>,
    /// Upstream's `subgraph_end_nodes`.
    end_nodes: Vec<String>,
    /// Upstream's `subgraph_break_nodes` — the loop-break exits.
    break_nodes: Vec<String>,
}

/// Python `_NodeIdGenerator`/`_LinkIdGenerator` (`drawable.py:164-182`) — one
/// 1-based counter per prefix.
#[derive(Debug)]
struct IdGenerator {
    prefix: &'static str,
    counter: u64,
}

impl IdGenerator {
    fn new(prefix: &'static str) -> Self {
        Self { prefix, counter: 0 }
    }

    /// Upstream's `next()`: pre-increment, then `"_".join([prefix, str(n)])`.
    fn next(&mut self) -> String {
        self.counter += 1;
        format!("{}_{}", self.prefix, self.counter)
    }
}

/// The two projected tables of one graph level, keyed by component id (Python
/// keeps them as two parallel dicts — `drawable.py:246-247`).
#[derive(Debug, Default)]
struct ProjectedGraph {
    /// Upstream's `mermaid_nodes`.
    nodes: IndexMap<String, MermaidNode>,
    /// Upstream's `subgraph_mermaid_nodes`.
    subgraphs: IndexMap<String, MermaidSubgraph>,
}

/// Python `_MermaidDiagram` (`drawable.py:163`) — the id generators plus the
/// per-call projection/rendering state.
#[derive(Debug)]
struct MermaidDiagram {
    node_ids: IdGenerator,
    link_ids: IdGenerator,
}

impl MermaidDiagram {
    /// Python `__init__` (`drawable.py:230-232`).
    fn new() -> Self {
        Self {
            node_ids: IdGenerator::new("node"),
            link_ids: IdGenerator::new("link"),
        }
    }

    /// Python `_MermaidDiagram.to_mermaid` (`drawable.py:234-262`) — validate,
    /// project, render.
    fn render(
        &mut self,
        graph: &DrawableGraph,
        title: &str,
        expand_subgraph: ExpandSubgraph,
        enable_animation: bool,
    ) -> String {
        let projected = self.project_graph(graph, expand_subgraph, enable_animation);
        let links = self.gen_links(graph, &projected, enable_animation);
        // `FlowChart._build_script` (`graph.py:53-59`): the front-matter block
        // (no `config`, so nothing between the two) then `\nflowchart {TB}`;
        // then `flowchart/__init__.py:80-88` tabs every node and link and adds
        // one trailing newline. There is no styles set, so no `style` lines.
        let mut script = format!("---\ntitle: {title}\n---");
        script.push_str("\nflowchart TB");
        for node in projected.nodes.values() {
            script.push_str("\n\t");
            script.push_str(&node.render());
        }
        // `nodes = [...mermaid_nodes.values()] + [...subgraph_mermaid_nodes
        // .values()]` (`drawable.py:260`): plain nodes first, then the
        // subgraphs, whatever the insertion order interleaved them in.
        for subgraph in projected.subgraphs.values() {
            script.push_str("\n\t");
            script.push_str(&subgraph.node.render());
        }
        for link in &links {
            script.push_str("\n\t");
            script.push_str(&link.render());
        }
        script.push('\n');
        script
    }

    /// The node loop shared by `to_mermaid` (`drawable.py:248-258`) and
    /// `_gen_mermaid_node` (`drawable.py:279-291`) — upstream duplicates the
    /// body verbatim; the port keeps one copy.
    ///
    /// A subgraph node is recursed into *before* it is stored, so the ids of its
    /// children (and of its links) are allocated before its own — which is why
    /// an expanded subgraph's block id follows its children's ids.
    fn project_graph(
        &mut self,
        graph: &DrawableGraph,
        expand_subgraph: ExpandSubgraph,
        enable_animation: bool,
    ) -> ProjectedGraph {
        let mut projected = ProjectedGraph::default();
        for (id, node) in &graph.nodes {
            match node.as_subgraph() {
                Some(subgraph) if expand_subgraph.is_truthy() => {
                    let nested =
                        self.project_subgraph(subgraph, expand_subgraph.nested(), enable_animation);
                    projected.subgraphs.insert(id.clone(), nested);
                }
                _ => {
                    // `if node in graph.start_nodes or node in graph.end_nodes`
                    // (`drawable.py:256-257`) — a membership test, not an
                    // index, so a node registered twice keeps one shape.
                    let shape = if graph.start_nodes.contains(id) || graph.end_nodes.contains(id) {
                        NodeShape::RoundEdge
                    } else {
                        NodeShape::Normal
                    };
                    let mermaid_id = self.node_ids.next();
                    projected.nodes.insert(
                        id.clone(),
                        MermaidNode::plain(mermaid_id, id.clone(), shape),
                    );
                }
            }
        }
        projected
    }

    /// Python `_gen_mermaid_node` (`drawable.py:276-314`).
    fn project_subgraph(
        &mut self,
        node: &DrawableSubgraphNode,
        expand_subgraph: ExpandSubgraph,
        enable_animation: bool,
    ) -> MermaidSubgraph {
        // Python reads `node.subgraph` unguarded (`drawable.py:278`); the
        // `Option` mirrors the dataclass field and has no `None` in this path
        // (see `drawable_subgraph_node`'s divergences), so an absent subgraph
        // projects the empty graph rather than panicking.
        let empty = DrawableGraph::default();
        let graph = node.subgraph.as_deref().unwrap_or(&empty);
        let projected = self.project_graph(graph, expand_subgraph, enable_animation);
        let links = self.gen_links(graph, &projected, enable_animation);

        // Python's `get_node_by_id` (`drawable.py:296-302`) over the *rendered*
        // id — divergence 6 for the unreachable miss branch.
        let rendered_id = |id: &str| -> String {
            if let Some(node) = projected.nodes.get(id) {
                node.id.clone()
            } else if let Some(subgraph) = projected.subgraphs.get(id) {
                subgraph.node.id.clone()
            } else {
                id.to_string()
            }
        };
        let start_nodes = graph.start_nodes.iter().map(|id| rendered_id(id)).collect();
        let end_nodes = graph.end_nodes.iter().map(|id| rendered_id(id)).collect();
        let break_nodes = graph.break_nodes.iter().map(|id| rendered_id(id)).collect();

        // `sub_nodes` (`drawable.py:307-308`) — plain nodes first, then the
        // nested subgraph blocks.
        let mut sub_nodes: Vec<MermaidNode> = projected.nodes.values().cloned().collect();
        sub_nodes.extend(projected.subgraphs.values().map(|sub| sub.node.clone()));

        let id = self.node_ids.next();
        MermaidSubgraph {
            node: MermaidNode {
                id,
                content: node.id().to_string(),
                shape: NodeShape::Normal,
                sub_nodes,
            },
            links,
            start_nodes,
            end_nodes,
            break_nodes,
        }
    }

    /// Python `_gen_mermaid_links` (`drawable.py:317-356`) — one pass over the
    /// edges' `elif` chain, then every subgraph's own links appended.
    fn gen_links(
        &mut self,
        graph: &DrawableGraph,
        projected: &ProjectedGraph,
        enable_animation: bool,
    ) -> Vec<MermaidLink> {
        let mut links = Vec::new();
        for edge in &graph.edges {
            // The shape is decided by two independent flags, and streaming
            // wins: `conditional` is applied first, then overwritten
            // (`drawable.py:326-330`).
            let mut shape = if edge.conditional {
                LinkShape::Dotted
            } else {
                LinkShape::Normal
            };
            let mut message = String::new();
            let mut id = String::new();
            let mut properties: Vec<(String, String)> = Vec::new();
            if edge.streaming {
                shape = LinkShape::Thick;
                if enable_animation {
                    id = self.link_ids.next();
                    properties.push(("animate".to_string(), "true".to_string()));
                }
            }
            // `if edge.conditional and edge.data` (`drawable.py:336`) — the
            // empty label is dropped, so "no data" and `""` render alike.
            if edge.conditional {
                if let Some(data) = edge.data.as_deref().filter(|data| !data.is_empty()) {
                    message = data.to_string();
                }
            }

            let target = edge.target.as_deref();
            let source_node = projected.nodes.get(&edge.source);
            let source_subgraph = projected.subgraphs.get(&edge.source);
            let target_node = target.and_then(|id| projected.nodes.get(id));
            let target_subgraph = target.and_then(|id| projected.subgraphs.get(id));
            // The fan-out always carries the same shape/message/id, so one
            // closure builds every link of the edge.
            let push = |origin: &str, end: &str, links: &mut Vec<MermaidLink>| {
                links.push(MermaidLink::new(
                    origin,
                    end,
                    shape,
                    &message,
                    &id,
                    &properties,
                ));
            };
            if let (Some(origin), Some(end)) = (source_node, target_node) {
                push(&origin.id, &end.id, &mut links);
            } else if let (Some(origin), Some(subgraph)) = (source_node, target_subgraph) {
                // Into a subgraph: every entry node is a target
                // (`drawable.py:341-344`).
                for start in &subgraph.start_nodes {
                    push(&origin.id, start, &mut links);
                }
            } else if let (Some(subgraph), Some(end)) = (source_subgraph, target_node) {
                // Out of a subgraph: every exit *and* every loop break
                // (`drawable.py:345-350`, as two loops in that order).
                for origin in subgraph.end_nodes.iter().chain(subgraph.break_nodes.iter()) {
                    push(origin, &end.id, &mut links);
                }
            } else if let (Some(origin), Some(target_subgraph)) = (source_subgraph, target_subgraph)
            {
                // Subgraph to subgraph: exits of the one to entries of the
                // other (`drawable.py:351-354`).
                for start in &origin.end_nodes {
                    for end in &target_subgraph.start_nodes {
                        push(start, end, &mut links);
                    }
                }
            }
            // A `None` target (`drawable.py:113-121`'s loop arm preserves it)
            // matches no arm, so it contributes no link.
        }
        for subgraph in projected.subgraphs.values() {
            links.extend(subgraph.links.iter().cloned());
        }
        links
    }
}

/// Python `Drawable.to_mermaid` (`drawable.py:126-128`) at the graph level:
/// project a [`DrawableGraph`] into Mermaid flowchart source.
///
/// The `Drawable` method itself stays next to the state it locks
/// (`drawable.rs`, where `DrawableState` is visible) and delegates here, so
/// this free function only needs the graph.
///
/// Upstream's `title`/`enable_animation` type guards have no Rust counterpart
/// (divergence 5); [`ExpandSubgraph::validate`] keeps the one that does.
pub fn to_mermaid(
    graph: &DrawableGraph,
    title: &str,
    expand_subgraph: ExpandSubgraph,
    enable_animation: bool,
) -> Result<String, BaseError> {
    expand_subgraph.validate()?;
    Ok(MermaidDiagram::new().render(graph, title, expand_subgraph, enable_animation))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use async_trait::async_trait;
    use serde_json::{json, Value};

    use crate::graph::executable::Executable;
    use crate::graph::pregel::router::{FnSelector, Selector};
    use crate::graph::EdgeSource;
    use crate::session::node_session_api::NodeSessionApi;
    use crate::tools::tool_card::{Tool, ToolCard};
    use crate::workflow::base::{drawable_env_guard, DrawableEnvVar, WorkflowCard};
    use crate::workflow::components::{
        BranchComponent, BranchCondition, BranchRouter, ComponentAbility, ComponentComposable,
        ComponentExecutable, IntentDetectionCompConfig, IntentDetectionComponent,
        IntermediateLoopVarCallback, LLMCompConfig, LLMComponent, LoopComponent, LoopGroup,
        LoopSetVariableComponent, OutputCallback, Start, SubWorkflowComponent, ToolComponent,
        ToolComponentConfig,
    };
    use crate::workflow::engine::AddWorkflowCompArgs;
    use crate::workflow::visualization::drawable::Drawable;
    use crate::workflow::visualization::drawable_edge::DrawableEdge;
    use crate::workflow::visualization::drawable_graph::{DrawableGraph, DrawableGraphNode};
    use crate::workflow::visualization::drawable_subgraph_node::DrawableSubgraphNode;
    use crate::workflow::visualization::{DrawableBranchRouter, DrawableNode};
    use crate::workflow::workflow::Workflow;

    use super::*;

    // =====================================================================
    // A: the renderer on hand-built graphs
    // =====================================================================
    //
    // These need no `Workflow` and no `WORKFLOW_DRAWABLE` gate: the renderer is
    // a pure function of the graph.

    #[test]
    fn id_generators_count_from_one_per_prefix() {
        let mut nodes = IdGenerator::new("node");
        let mut links = IdGenerator::new("link");
        // Upstream pre-increments, so the first id is `_1` — never `_0`
        // (`drawable.py:170-172,180-182`).
        assert_eq!(nodes.next(), "node_1");
        assert_eq!(nodes.next(), "node_2");
        assert_eq!(links.next(), "link_1");
        assert_eq!(nodes.next(), "node_3");
        assert_eq!(links.next(), "link_2");
    }

    #[test]
    fn an_empty_graph_renders_only_the_front_matter() {
        let script = to_mermaid(
            &DrawableGraph::default(),
            "",
            ExpandSubgraph::Bool(false),
            false,
        )
        .expect("render");
        // `FlowChart._build_script` always writes the title line, even empty
        // (`graph.py:53-55`) — hence the trailing space — and the orientation
        // defaults to `TB` (`flowchart/__init__.py:38,76`).
        assert_eq!(script, "---\ntitle: \n---\nflowchart TB\n");
    }

    #[test]
    fn node_shapes_follow_start_and_end_membership() {
        let graph = DrawableGraph {
            nodes: [
                ("a".to_string(), DrawableNode::new("a").into()),
                ("b".to_string(), DrawableNode::new("b").into()),
                ("c".to_string(), DrawableNode::new("c").into()),
            ]
            .into_iter()
            .collect(),
            start_nodes: vec!["a".to_string()],
            end_nodes: vec!["b".to_string()],
            ..Default::default()
        };
        let script = to_mermaid(&graph, "", ExpandSubgraph::Bool(false), false).expect("render");
        assert!(script.contains("\tnode_1(\"a\")\n"), "{script}");
        assert!(script.contains("\tnode_2(\"b\")\n"), "{script}");
        // Not registered as an end: the plain bracket shape.
        assert!(script.contains("\tnode_3[\"c\"]\n"), "{script}");
    }

    #[test]
    fn link_shapes_come_from_the_conditional_and_streaming_flags() {
        let graph = DrawableGraph {
            nodes: [
                ("a".to_string(), DrawableNode::new("a").into()),
                ("b".to_string(), DrawableNode::new("b").into()),
                ("c".to_string(), DrawableNode::new("c").into()),
                ("d".to_string(), DrawableNode::new("d").into()),
                ("e".to_string(), DrawableNode::new("e").into()),
            ]
            .into_iter()
            .collect(),
            edges: vec![
                edge("a", Some("b"), None, false, false),
                // A conditional edge with a label.
                edge("b", Some("c"), Some("${x} <= 10"), true, false),
                // …and one without: the `|"…"|` part is dropped entirely,
                // it is not rendered as an empty label (`link.py:86`).
                edge("c", Some("d"), None, true, false),
                // Both flags: streaming wins the shape, the label stays
                // (`drawable.py:326-336`).
                edge("d", Some("e"), Some("label"), true, true),
            ],
            ..Default::default()
        };
        let script = to_mermaid(&graph, "", ExpandSubgraph::Bool(false), false).expect("render");
        assert!(script.contains("\tnode_1 --> node_2\n"), "{script}");
        assert!(
            script.contains("\tnode_2 -.->|\"${x} <= 10\"| node_3\n"),
            "{script}"
        );
        assert!(script.contains("\tnode_3 -.-> node_4\n"), "{script}");
        assert!(
            script.contains("\tnode_4 ==>|\"label\"| node_5\n"),
            "{script}"
        );
    }

    #[test]
    fn an_animated_streaming_edge_gets_an_id_and_a_property_line() {
        let graph = DrawableGraph {
            nodes: [
                ("a".to_string(), DrawableNode::new("a").into()),
                ("b".to_string(), DrawableNode::new("b").into()),
            ]
            .into_iter()
            .collect(),
            edges: vec![edge("a", Some("b"), None, false, true)],
            ..Default::default()
        };
        let animated = to_mermaid(&graph, "", ExpandSubgraph::Bool(false), true).expect("render");
        // The id tags the link inline *and* prefixes the properties block, and
        // the block is a continuation line with no indentation of its own
        // (`drawable.py:210-228`, `flowchart/__init__.py:86-87`).
        assert!(
            animated.contains("\tnode_1 link_1@==> node_2\nlink_1@{animate: true}\n"),
            "{animated}"
        );
        // `enable_animation=False` renders the same edge with no id at all.
        let plain = to_mermaid(&graph, "", ExpandSubgraph::Bool(false), false).expect("render");
        assert!(plain.contains("\tnode_1 ==> node_2\n"), "{plain}");
        assert!(!plain.contains("link_1"), "{plain}");
    }

    #[test]
    fn a_fanned_out_edge_shares_one_link_id() {
        // Upstream allocates the link id once per *edge* and reuses it for
        // every link the fan-out produces (`drawable.py:331-333` sits before
        // the `elif` chain), so two links carry `link_1@`.
        let mut inner = DrawableGraph::default();
        inner
            .nodes
            .insert("x".to_string(), DrawableNode::new("x").into());
        inner
            .nodes
            .insert("y".to_string(), DrawableNode::new("y").into());
        inner.start_nodes = vec!["x".to_string(), "y".to_string()];
        let graph = DrawableGraph {
            nodes: [
                ("a".to_string(), DrawableNode::new("a").into()),
                (
                    "s".to_string(),
                    DrawableGraphNode::from(DrawableSubgraphNode::new("s", Some(Box::new(inner)))),
                ),
            ]
            .into_iter()
            .collect(),
            edges: vec![edge("a", Some("s"), None, false, true)],
            ..Default::default()
        };
        let script = to_mermaid(&graph, "", ExpandSubgraph::Bool(true), true).expect("render");
        // Ids: `a` → node_1, then the subgraph recurses (`x` → node_2,
        // `y` → node_3) before taking node_4 for itself.
        assert!(script.contains("\tsubgraph node_4 [\"s\"]\n"), "{script}");
        assert!(script.contains("\tnode_1 link_1@==> node_2\n"), "{script}");
        assert!(script.contains("\tnode_1 link_1@==> node_3\n"), "{script}");
        assert!(!script.contains("link_2@"), "{script}");
    }

    #[test]
    fn a_negative_expand_level_is_rejected() {
        // `test_visualize_workflow_exception`'s `expand_subgraph` arm, minus the
        // spellings Rust cannot express (`""`, `"true"`, `{}`, `[]` — see the
        // module divergences). Upstream raises here regardless of the gate
        // (`drawable.py:239-241`), and so does the port.
        let error = Drawable::new()
            .to_mermaid("", ExpandSubgraph::Level(-1), false)
            .unwrap_err();
        assert_eq!(error.status(), StatusCode::DrawableGraphToMermaidInvalid);
        assert_eq!(error.status().name(), "DRAWABLE_GRAPH_TO_MERMAID_INVALID");
        // `0` and `False` are the accepted falsy spellings.
        assert!(Drawable::new()
            .to_mermaid("", ExpandSubgraph::Level(0), false)
            .is_ok());
    }

    #[test]
    fn expand_subgraph_truthiness_and_nesting_match_python() {
        assert!(!ExpandSubgraph::Bool(false).is_truthy());
        assert!(ExpandSubgraph::Bool(true).is_truthy());
        assert!(!ExpandSubgraph::Level(0).is_truthy());
        assert!(ExpandSubgraph::Level(1).is_truthy());
        assert_eq!(ExpandSubgraph::default(), ExpandSubgraph::Bool(false));
        // A bool is passed down unchanged; a positive int is decremented, so
        // `Level(1)` expands exactly one level and `Level(2)` two
        // (`drawable.py:251-254`).
        assert_eq!(
            ExpandSubgraph::Bool(true).nested(),
            ExpandSubgraph::Bool(true)
        );
        assert_eq!(ExpandSubgraph::Level(2).nested(), ExpandSubgraph::Level(1));
        assert_eq!(ExpandSubgraph::Level(1).nested(), ExpandSubgraph::Level(0));
    }

    #[test]
    fn the_gate_off_path_returns_the_empty_string_without_validating() {
        let _guard = drawable_env_guard();
        let _env = DrawableEnvVar::off();
        let flow = Workflow::new(WorkflowCard::default());
        // `_workflow.py:317-321` short-circuits before any validation, so even
        // a negative level renders as `""` here (the gate-on path raises).
        let script = flow
            .draw("unused", ExpandSubgraph::Level(-1), false)
            .expect("no drawable, no error");
        assert_eq!(script, "");
        assert!(flow.internal().drawable().is_none());
    }

    #[test]
    fn selector_probe_is_the_only_branch_label_source() {
        // A selector that declares nothing draws unlabelled conditional edges
        // (`_get_targets` is gone — `Selector::drawable_branch_targets`).
        let selector = FnSelector(|| vec!["target".to_string()]);
        assert!(selector.drawable_branch_targets().is_none());
    }

    // =====================================================================
    // B: the 13 golden cases of
    // `tests/unit_tests/core/component/test_visualize_workflow.py`
    // =====================================================================
    //
    // Every case asserts the *exact* script the Python test asserts
    // (`textwrap.dedent(...).lstrip()` — i.e. the front matter first, one
    // trailing newline), which is what pins the `mermaid-py` 0.8.3 rendering.
    //
    // The flows are only ever *drawn*, never run, so the component instances
    // the Python cases pull from `mock_nodes.py` reduce to one pass-through
    // stub per node: the drawable records the node's id and, for a loop or a
    // sub-workflow, the component's own inner graph — never the executable's
    // behaviour. The components whose drawable behaviour *is* under test
    // (`BranchComponent`, `BranchRouter`, `IntentDetectionComponent`,
    // `SubWorkflowComponent`, `LoopComponent`, `ToolComponent`, `LLMComponent`)
    // are the real ones.

    /// A node that returns its inputs — `Node1`/`MockStartNode`/`MockEndNode`/
    /// `CommonNode`/`AddTenNode` as far as drawing is concerned.
    #[derive(Clone)]
    struct StubNode;

    #[async_trait]
    impl ComponentExecutable for StubNode {
        async fn invoke(
            &self,
            inputs: Value,
            _session: NodeSessionApi,
            _ctx: Option<&Value>,
        ) -> Result<Value, BaseError> {
            Ok(inputs)
        }
    }

    impl ComponentComposable for StubNode {
        fn to_executable(&self) -> Arc<dyn Executable> {
            Arc::new(self.clone())
        }
    }

    /// The `RestfulApi`/`RestfulApiCard` pair of the upstream intent case. Two
    /// divergences meet here: `ToolComponent` receives the tool through
    /// `bind_tool` (C36.1's explicit injection) instead of looking it up in
    /// `Runner.resource_mgr`, and `RestfulApi` is crate-private, which is why
    /// the `isinstance(tool, RestfulApi)` probe overrides `is_restful_api`
    /// rather than lending the type out (`tool_card.rs:132-144`). It stays
    /// `false` here; the probe only picks the result dialect
    /// (`tool_comp.py:92`), and this stub is never invoked.
    struct StubTool {
        card: ToolCard,
    }

    #[async_trait]
    impl Tool for StubTool {
        fn card(&self) -> &ToolCard {
            &self.card
        }

        async fn invoke_inner(&self, _inputs: Value) -> Result<Value, BaseError> {
            Ok(json!({}))
        }
    }

    /// A plain data edge (`drawable_edge.rs`).
    fn edge(
        source: &str,
        target: Option<&str>,
        data: Option<&str>,
        conditional: bool,
        streaming: bool,
    ) -> DrawableEdge {
        DrawableEdge {
            source: source.to_string(),
            target: target.map(str::to_string),
            data: data.map(str::to_string),
            conditional,
            streaming,
        }
    }

    /// `inputs_schema`-only args — what most of the golden cases pass.
    fn with_inputs(inputs: Value) -> AddWorkflowCompArgs {
        AddWorkflowCompArgs {
            inputs_schema: Some(inputs),
            ..Default::default()
        }
    }

    /// `flow.draw(title, expand_subgraph)` — Python's `enable_animation`
    /// default.
    fn draw(flow: &Workflow, title: &str, expand_subgraph: ExpandSubgraph) -> String {
        flow.draw(title, expand_subgraph, false).expect("draw")
    }

    /// `Workflow()` — the plain constructor (`card=None`).
    fn workflow() -> Workflow {
        Workflow::new(WorkflowCard::default())
    }

    /// `set_end_comp(id, node, inputs_schema=...)` with every other kwarg
    /// defaulted.
    fn set_end(flow: &mut Workflow, id: &str, inputs: Value) {
        flow.set_end_comp(id, &StubNode, Some(inputs), None, None, None, None, None)
            .expect("set end");
    }

    /// The `start -> a -> end` case (`test_visualize_simple_workflow`).
    #[test]
    fn simple_workflow_renders_the_python_golden() {
        let _guard = drawable_env_guard();
        let _env = DrawableEnvVar::on();
        let mut flow = workflow();
        flow.set_start_comp(
            "start",
            &Start,
            Some(json!({"a": "${a}", "b": "${b}", "c": 1, "d": [1, 2, 3]})),
            None,
            None,
        )
        .expect("set start");
        flow.add_workflow_comp(
            "a",
            &StubNode,
            with_inputs(json!({"aa": "${start.a}", "ac": "${start.c}"})),
        )
        .expect("add a");
        set_end(&mut flow, "end", json!({"result": "${a.aa}"}));
        flow.add_connection(EdgeSource::Single("start".into()), "a")
            .expect("start -> a");
        flow.add_connection(EdgeSource::Single("a".into()), "end")
            .expect("a -> end");

        assert_eq!(
            draw(&flow, "jiuwen workflow", ExpandSubgraph::Bool(false)),
            concat!(
                "---\n",
                "title: jiuwen workflow\n",
                "---\n",
                "flowchart TB\n",
                "\tnode_1(\"start\")\n",
                "\tnode_2[\"a\"]\n",
                "\tnode_3(\"end\")\n",
                "\tnode_1 --> node_2\n",
                "\tnode_2 --> node_3\n",
            )
        );
    }

    /// `start -> a ---> b -> end` (`test_visualize_simple_stream_workflow`).
    #[test]
    fn stream_workflow_renders_the_python_golden() {
        let _guard = drawable_env_guard();
        let _env = DrawableEnvVar::on();
        let mut flow = stream_flow();

        assert_eq!(
            draw(&flow, "jiuwen workflow", ExpandSubgraph::Bool(false)),
            concat!(
                "---\n",
                "title: jiuwen workflow\n",
                "---\n",
                "flowchart TB\n",
                "\tnode_1(\"start\")\n",
                "\tnode_2[\"a\"]\n",
                "\tnode_3[\"b\"]\n",
                "\tnode_4(\"end\")\n",
                "\tnode_1 --> node_2\n",
                "\tnode_2 ==> node_3\n",
                "\tnode_3 --> node_4\n",
            )
        );
    }

    /// The same flow with `enable_animation=True`
    /// (`test_visualize_simple_stream_workflow_animation`): the streaming edge
    /// gains `link_1@` and a properties continuation line.
    #[test]
    fn stream_workflow_animation_renders_the_python_golden() {
        let _guard = drawable_env_guard();
        let _env = DrawableEnvVar::on();
        let flow = stream_flow();

        assert_eq!(
            flow.draw("jiuwen workflow", ExpandSubgraph::Bool(false), true)
                .expect("draw"),
            concat!(
                "---\n",
                "title: jiuwen workflow\n",
                "---\n",
                "flowchart TB\n",
                "\tnode_1(\"start\")\n",
                "\tnode_2[\"a\"]\n",
                "\tnode_3[\"b\"]\n",
                "\tnode_4(\"end\")\n",
                "\tnode_1 --> node_2\n",
                "\tnode_2 link_1@==> node_3\n",
                "link_1@{animate: true}\n",
                "\tnode_3 --> node_4\n",
            )
        );
    }

    /// `stream_flow()` — the shared fixture of the two streaming cases
    /// (`test_visualize_simple_stream_workflow.py:68-92`). The component
    /// abilities come along for parity with the Python call, though only the
    /// `add_stream_connection` below reaches the drawable.
    fn stream_flow() -> Workflow {
        let mut flow = workflow();
        flow.set_start_comp("start", &Start, Some(json!({"a": "${a}"})), None, None)
            .expect("set start");
        flow.add_workflow_comp(
            "a",
            &StubNode,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"value": "${start.a}"})),
                comp_ability: Some(vec![ComponentAbility::Stream]),
                wait_for_all: Some(true),
                ..Default::default()
            },
        )
        .expect("add a");
        flow.add_workflow_comp(
            "b",
            &StubNode,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"value": "${a.value}"})),
                stream_inputs_schema: Some(json!({"value1": "${a.value}"})),
                comp_ability: Some(vec![ComponentAbility::Collect]),
                wait_for_all: Some(true),
                ..Default::default()
            },
        )
        .expect("add b");
        set_end(&mut flow, "end", json!({"result1": "${b.value}"}));
        flow.add_connection(EdgeSource::Single("start".into()), "a")
            .expect("start -> a");
        flow.add_stream_connection("a", "b").expect("a ==> b");
        flow.add_connection(EdgeSource::Single("b".into()), "end")
            .expect("b -> end");
        flow
    }

    /// `start -> sw[a,b] -> end` (`test_visualize_workflow_with_branch_comp`):
    /// the branch component's labels come from its `add_branch` conditions, and
    /// the whole diagram has no title.
    #[test]
    fn branch_component_renders_the_python_golden() {
        let _guard = drawable_env_guard();
        let _env = DrawableEnvVar::on();
        let mut flow = workflow();
        flow.set_start_comp("start", &Start, None, None, None)
            .expect("set start");
        set_end(
            &mut flow,
            "end",
            json!({"a": "${a.result}", "b": "${b.result}"}),
        );

        let sw = BranchComponent::new();
        sw.add_branch(
            BranchCondition::Expression("${a} <= 10".into()),
            vec!["b"],
            Some("1"),
        )
        .expect("branch 1");
        sw.add_branch(
            BranchCondition::Expression("${a} > 10".into()),
            vec!["a"],
            Some("2"),
        )
        .expect("branch 2");
        flow.add_workflow_comp("sw", &sw, AddWorkflowCompArgs::default())
            .expect("add sw");

        flow.add_workflow_comp("a", &StubNode, with_inputs(json!({"result": "${a}"})))
            .expect("add a");
        flow.add_workflow_comp("b", &StubNode, with_inputs(json!({"source": "${a}"})))
            .expect("add b");
        flow.add_connection(EdgeSource::Single("start".into()), "sw")
            .expect("start -> sw");
        flow.add_connection(EdgeSource::Single("a".into()), "end")
            .expect("a -> end");
        flow.add_connection(EdgeSource::Single("b".into()), "end")
            .expect("b -> end");

        assert_eq!(
            draw(&flow, "", ExpandSubgraph::Bool(false)),
            concat!(
                "---\n",
                // The empty title still emits the line, with its trailing
                // space (`graph.py:53`).
                "title: \n",
                "---\n",
                "flowchart TB\n",
                "\tnode_1(\"start\")\n",
                "\tnode_2(\"end\")\n",
                "\tnode_3[\"sw\"]\n",
                "\tnode_4[\"a\"]\n",
                "\tnode_5[\"b\"]\n",
                "\tnode_3 -.->|\"${a} <= 10\"| node_5\n",
                "\tnode_3 -.->|\"${a} > 10\"| node_4\n",
                "\tnode_1 --> node_3\n",
                "\tnode_4 --> node_2\n",
                "\tnode_5 --> node_2\n",
            )
        );
    }

    /// `start -> condition[a,b] -> end` with a `BranchRouter`
    /// (`test_visualize_workflow_with_branch_router`): the labels are the
    /// branch conditions, and the edges are registered when the conditional
    /// connection is added — before the target nodes exist.
    #[test]
    fn branch_router_renders_the_python_golden() {
        let _guard = drawable_env_guard();
        let _env = DrawableEnvVar::on();
        let mut flow = workflow();
        flow.set_start_comp(
            "start",
            &Start,
            Some(json!({"a": "${a}", "b": "${b}", "c": 1, "d": [1, 2, 3]})),
            None,
            None,
        )
        .expect("set start");

        let router = BranchRouter::new(false);
        router
            .add_branch(
                BranchCondition::Expression("${start.a} is not None".into()),
                "a",
                None,
            )
            .expect("branch a");
        router
            .add_branch(
                BranchCondition::Expression("${start.b} is not None".into()),
                "b",
                None,
            )
            .expect("branch b");
        flow.add_conditional_connection("start", Arc::new(router))
            .expect("conditional edge");

        flow.add_workflow_comp(
            "a",
            &StubNode,
            with_inputs(json!({"a": "${start.a}", "b": "${start.c}"})),
        )
        .expect("add a");
        flow.add_workflow_comp("b", &StubNode, with_inputs(json!({"b": "${start.b}"})))
            .expect("add b");
        set_end(
            &mut flow,
            "end",
            json!({"result1": "${a.a}", "result2": "${b.b}"}),
        );
        flow.add_connection(EdgeSource::Single("a".into()), "end")
            .expect("a -> end");
        flow.add_connection(EdgeSource::Single("b".into()), "end")
            .expect("b -> end");

        assert_eq!(
            draw(&flow, "jiuwen workflow", ExpandSubgraph::Bool(false)),
            concat!(
                "---\n",
                "title: jiuwen workflow\n",
                "---\n",
                "flowchart TB\n",
                "\tnode_1(\"start\")\n",
                "\tnode_2[\"a\"]\n",
                "\tnode_3[\"b\"]\n",
                "\tnode_4(\"end\")\n",
                "\tnode_1 -.->|\"${start.a} is not None\"| node_2\n",
                "\tnode_1 -.->|\"${start.b} is not None\"| node_3\n",
                "\tnode_2 --> node_4\n",
                "\tnode_3 --> node_4\n",
            )
        );
    }

    /// The same shape with a target list but no labels
    /// (`test_visualize_workflow_with_condition`): the conditional edges render
    /// bare.
    ///
    /// Python passes a plain function whose return annotation is
    /// `Literal["a", "b"]`, which `_get_targets` reflects (`drawable.py:29-43`);
    /// Rust has no runtime annotations, so [`DeclaredSelector`] declares the two
    /// targets through the probe instead — the same topology and the same empty
    /// labels (`drawable.rs`, divergence 3).
    #[test]
    fn condition_router_renders_the_python_golden() {
        let _guard = drawable_env_guard();
        let _env = DrawableEnvVar::on();
        let mut flow = workflow();
        flow.set_start_comp(
            "start",
            &Start,
            Some(json!({"a": "${a}", "b": "${b}", "c": 1, "d": [1, 2, 3]})),
            None,
            None,
        )
        .expect("set start");
        flow.add_conditional_connection("start", Arc::new(DeclaredSelector::new(&["a", "b"])))
            .expect("conditional edge");
        flow.add_workflow_comp(
            "a",
            &StubNode,
            with_inputs(json!({"a": "${start.a}", "b": "${start.c}"})),
        )
        .expect("add a");
        flow.add_workflow_comp("b", &StubNode, with_inputs(json!({"b": "${start.b}"})))
            .expect("add b");
        set_end(
            &mut flow,
            "end",
            json!({"result1": "${a.a}", "result2": "${b.b}"}),
        );
        flow.add_connection(EdgeSource::Single("a".into()), "end")
            .expect("a -> end");
        flow.add_connection(EdgeSource::Single("b".into()), "end")
            .expect("b -> end");

        assert_eq!(
            draw(&flow, "jiuwen workflow", ExpandSubgraph::Bool(false)),
            concat!(
                "---\n",
                "title: jiuwen workflow\n",
                "---\n",
                "flowchart TB\n",
                "\tnode_1(\"start\")\n",
                "\tnode_2[\"a\"]\n",
                "\tnode_3[\"b\"]\n",
                "\tnode_4(\"end\")\n",
                "\tnode_1 -.-> node_2\n",
                "\tnode_1 -.-> node_3\n",
                "\tnode_2 --> node_4\n",
                "\tnode_3 --> node_4\n",
            )
        );
    }

    /// `start -> a -> (sub_start -> sub_a -> sub_end) -> end`
    /// (`test_visualize_sub_workflow`), collapsed and expanded: collapsing
    /// draws the sub-workflow component as one node, expanding recurses into
    /// its own shadow graph (whose ids are allocated before the block's).
    #[test]
    fn sub_workflow_renders_the_python_golden() {
        let _guard = drawable_env_guard();
        let _env = DrawableEnvVar::on();
        let flow = sub_workflow_flow();

        assert_eq!(
            draw(&flow, "jiuwen workflow", ExpandSubgraph::Bool(false)),
            concat!(
                "---\n",
                "title: jiuwen workflow\n",
                "---\n",
                "flowchart TB\n",
                "\tnode_1(\"start\")\n",
                "\tnode_2[\"a\"]\n",
                "\tnode_3[\"sub_flow\"]\n",
                "\tnode_4(\"end\")\n",
                "\tnode_1 --> node_2\n",
                "\tnode_2 --> node_3\n",
                "\tnode_3 --> node_4\n",
            )
        );

        assert_eq!(
            draw(&flow, "jiuwen workflow", ExpandSubgraph::Bool(true)),
            concat!(
                "---\n",
                "title: jiuwen workflow\n",
                "---\n",
                "flowchart TB\n",
                "\tnode_1(\"start\")\n",
                "\tnode_2[\"a\"]\n",
                // The subgraph's children take 3..5, its own block id is 6,
                // and the *outer* `end` node — added after it — gets 7.
                "\tnode_7(\"end\")\n",
                "\tsubgraph node_6 [\"sub_flow\"]\n",
                "\tdirection TB\n",
                "\tnode_3(\"sub_start\")\n",
                "\tnode_4[\"sub_a\"]\n",
                "\tnode_5(\"sub_end\")\n",
                "end\n",
                "\tnode_1 --> node_2\n",
                // Into the subgraph: its entry node.
                "\tnode_2 --> node_3\n",
                // Out of it: its exit node.
                "\tnode_5 --> node_7\n",
                // The subgraph's own links come last.
                "\tnode_3 --> node_4\n",
                "\tnode_4 --> node_5\n",
            )
        );
    }

    /// `sub_workflow_flow()` — `test_visualize_sub_workflow`'s fixture.
    fn sub_workflow_flow() -> Workflow {
        let mut sub_flow = workflow();
        sub_flow
            .set_start_comp(
                "sub_start",
                &Start,
                Some(json!({"a": "${a}", "b": "${b}", "c": 1, "d": [1, 2, 3]})),
                None,
                None,
            )
            .expect("sub start");
        sub_flow
            .add_workflow_comp(
                "sub_a",
                &StubNode,
                with_inputs(json!({"aa": "${start.a}", "ac": "${start.c}"})),
            )
            .expect("sub a");
        set_end(&mut sub_flow, "sub_end", json!({"result": "${a.aa}"}));
        sub_flow
            .add_connection(EdgeSource::Single("sub_start".into()), "sub_a")
            .expect("sub edge 1");
        sub_flow
            .add_connection(EdgeSource::Single("sub_a".into()), "sub_end")
            .expect("sub edge 2");

        let mut flow = workflow();
        flow.set_start_comp(
            "start",
            &Start,
            Some(json!({"a": "${a}", "b": "${b}", "c": 1, "d": [1, 2, 3]})),
            None,
            None,
        )
        .expect("set start");
        flow.add_workflow_comp(
            "a",
            &StubNode,
            with_inputs(json!({"aa": "${start.a}", "ac": "${start.c}"})),
        )
        .expect("add a");
        flow.add_workflow_comp(
            "sub_flow",
            &SubWorkflowComponent::new(sub_flow, false),
            AddWorkflowCompArgs::default(),
        )
        .expect("add sub_flow");
        set_end(&mut flow, "end", json!({"result": "${a.aa}"}));
        flow.add_connection(EdgeSource::Single("start".into()), "a")
            .expect("start -> a");
        flow.add_connection(EdgeSource::Single("a".into()), "sub_flow")
            .expect("a -> sub_flow");
        flow.add_connection(EdgeSource::Single("sub_flow".into()), "end")
            .expect("sub_flow -> end");
        flow
    }

    /// The two-layer nesting (`test_visualize_multi_layer_sub_workflow`): the
    /// same flow drawn at every expansion depth, including `True` (all levels,
    /// same as `2` here).
    #[test]
    fn multi_layer_sub_workflow_renders_the_python_golden() {
        let _guard = drawable_env_guard();
        let _env = DrawableEnvVar::on();
        let flow = nested_sub_workflow_flow();

        let collapsed = concat!(
            "---\n",
            "title: jiuwen workflow\n",
            "---\n",
            "flowchart TB\n",
            "\tnode_1(\"start\")\n",
            "\tnode_2[\"a\"]\n",
            "\tnode_3[\"sub_flow\"]\n",
            "\tnode_4(\"end\")\n",
            "\tnode_1 --> node_2\n",
            "\tnode_2 --> node_3\n",
            "\tnode_3 --> node_4\n",
        );
        assert_eq!(
            draw(&flow, "jiuwen workflow", ExpandSubgraph::Bool(false)),
            collapsed
        );

        // One level: the inner sub-workflow stays collapsed as `node_5`.
        let one_level = concat!(
            "---\n",
            "title: jiuwen workflow\n",
            "---\n",
            "flowchart TB\n",
            "\tnode_1(\"start\")\n",
            "\tnode_2[\"a\"]\n",
            "\tnode_8(\"end\")\n",
            "\tsubgraph node_7 [\"sub_flow\"]\n",
            "\tdirection TB\n",
            "\tnode_3(\"sub_start\")\n",
            "\tnode_4[\"sub_a\"]\n",
            "\tnode_5[\"sub_sub_flow\"]\n",
            "\tnode_6(\"sub_end\")\n",
            "end\n",
            "\tnode_1 --> node_2\n",
            "\tnode_2 --> node_3\n",
            "\tnode_6 --> node_8\n",
            "\tnode_3 --> node_4\n",
            "\tnode_4 --> node_5\n",
            "\tnode_5 --> node_6\n",
        );
        assert_eq!(
            draw(&flow, "jiuwen workflow", ExpandSubgraph::Level(1)),
            one_level
        );

        // Two levels (and `True`, which is unbounded): the nested block is
        // inlined and its `end` shares the closing line pattern — one `end`
        // per block, no indentation.
        let two_levels = concat!(
            "---\n",
            "title: jiuwen workflow\n",
            "---\n",
            "flowchart TB\n",
            "\tnode_1(\"start\")\n",
            "\tnode_2[\"a\"]\n",
            "\tnode_11(\"end\")\n",
            "\tsubgraph node_10 [\"sub_flow\"]\n",
            "\tdirection TB\n",
            "\tnode_3(\"sub_start\")\n",
            "\tnode_4[\"sub_a\"]\n",
            "\tnode_9(\"sub_end\")\n",
            "\tsubgraph node_8 [\"sub_sub_flow\"]\n",
            "\tdirection TB\n",
            "\tnode_5(\"sub_sub_start\")\n",
            "\tnode_6[\"sub_sub_a\"]\n",
            "\tnode_7(\"sub_sub_end\")\n",
            "end\n",
            "end\n",
            "\tnode_1 --> node_2\n",
            "\tnode_2 --> node_3\n",
            "\tnode_9 --> node_11\n",
            "\tnode_3 --> node_4\n",
            "\tnode_4 --> node_5\n",
            "\tnode_7 --> node_9\n",
            "\tnode_5 --> node_6\n",
            "\tnode_6 --> node_7\n",
        );
        assert_eq!(
            draw(&flow, "jiuwen workflow", ExpandSubgraph::Level(2)),
            two_levels
        );
        assert_eq!(
            draw(&flow, "jiuwen workflow", ExpandSubgraph::Bool(true)),
            two_levels
        );
    }

    /// `nested_sub_workflow_flow()` —
    /// `test_visualize_multi_layer_sub_workflow`'s fixture: an outer flow whose
    /// `sub_flow` itself holds a `sub_sub_flow`.
    fn nested_sub_workflow_flow() -> Workflow {
        let mut leaf = workflow();
        leaf.set_start_comp(
            "sub_sub_start",
            &Start,
            Some(json!({"a": "${a}", "b": "${b}", "c": 1, "d": [1, 2, 3]})),
            None,
            None,
        )
        .expect("leaf start");
        leaf.add_workflow_comp(
            "sub_sub_a",
            &StubNode,
            with_inputs(json!({"aa": "${start.a}", "ac": "${start.c}"})),
        )
        .expect("leaf a");
        set_end(&mut leaf, "sub_sub_end", json!({"result": "${a.aa}"}));
        leaf.add_connection(EdgeSource::Single("sub_sub_start".into()), "sub_sub_a")
            .expect("leaf edge 1");
        leaf.add_connection(EdgeSource::Single("sub_sub_a".into()), "sub_sub_end")
            .expect("leaf edge 2");

        let mut sub_flow = workflow();
        sub_flow
            .set_start_comp(
                "sub_start",
                &Start,
                Some(json!({"a": "${a}", "b": "${b}", "c": 1, "d": [1, 2, 3]})),
                None,
                None,
            )
            .expect("sub start");
        sub_flow
            .add_workflow_comp(
                "sub_a",
                &StubNode,
                with_inputs(json!({"aa": "${start.a}", "ac": "${start.c}"})),
            )
            .expect("sub a");
        sub_flow
            .add_workflow_comp(
                "sub_sub_flow",
                &SubWorkflowComponent::new(leaf, false),
                AddWorkflowCompArgs::default(),
            )
            .expect("sub sub_flow");
        set_end(&mut sub_flow, "sub_end", json!({"result": "${a.aa}"}));
        sub_flow
            .add_connection(EdgeSource::Single("sub_start".into()), "sub_a")
            .expect("sub edge 1");
        sub_flow
            .add_connection(EdgeSource::Single("sub_a".into()), "sub_sub_flow")
            .expect("sub edge 2");
        sub_flow
            .add_connection(EdgeSource::Single("sub_sub_flow".into()), "sub_end")
            .expect("sub edge 3");

        let mut flow = workflow();
        flow.set_start_comp(
            "start",
            &Start,
            Some(json!({"a": "${a}", "b": "${b}", "c": 1, "d": [1, 2, 3]})),
            None,
            None,
        )
        .expect("set start");
        flow.add_workflow_comp(
            "a",
            &StubNode,
            with_inputs(json!({"aa": "${start.a}", "ac": "${start.c}"})),
        )
        .expect("add a");
        flow.add_workflow_comp(
            "sub_flow",
            &SubWorkflowComponent::new(sub_flow, false),
            AddWorkflowCompArgs::default(),
        )
        .expect("add sub_flow");
        set_end(&mut flow, "end", json!({"result": "${a.aa}"}));
        flow.add_connection(EdgeSource::Single("start".into()), "a")
            .expect("start -> a");
        flow.add_connection(EdgeSource::Single("a".into()), "sub_flow")
            .expect("a -> sub_flow");
        flow.add_connection(EdgeSource::Single("sub_flow".into()), "end")
            .expect("sub_flow -> end");
        flow
    }

    /// `s -> a -> (1 -> 2 -> 3) -> b -> e` with a loop
    /// (`test_visualize_workflow_with_advanced_loop`).
    ///
    /// The Python case adds an `AdvancedLoopComponent` to the flow directly;
    /// the port cannot — that class is an internal detail of
    /// [`LoopComponent::invoke`](crate::workflow::components::flow::LoopComponent),
    /// never `ComponentComposable` (`drawable.rs`, divergence 2) — so the
    /// golden goes through the `LoopComponent` that wraps the *same*
    /// `LoopGroup`. The rendered graph is the group's own shadow graph either
    /// way, so the assertion is unchanged; the case's two loop callbacks take
    /// no part in drawing and are left out.
    #[test]
    fn advanced_loop_renders_the_python_golden() {
        let _guard = drawable_env_guard();
        let _env = DrawableEnvVar::on();
        let mut group = LoopGroup::new();
        group
            .add_workflow_comp("1", &StubNode, with_inputs(json!({"source": "${l.index}"})))
            .expect("loop 1");
        group
            .add_workflow_comp(
                "2",
                &StubNode,
                with_inputs(json!({"source": "${l.intermediate_loop_var.user_var}"})),
            )
            .expect("loop 2");
        group
            .add_workflow_comp(
                "3",
                &LoopSetVariableComponent::new(
                    json!({"${l.intermediate_loop_var.user_var}": "${2.result}"})
                        .as_object()
                        .cloned()
                        .unwrap_or_default(),
                )
                .expect("set variable"),
                AddWorkflowCompArgs::default(),
            )
            .expect("loop 3");
        group.start_nodes(["1"]).expect("loop start");
        group.end_nodes(["3"]).expect("loop end");
        group
            .add_connection(EdgeSource::Single("1".into()), "2")
            .expect("1 -> 2");
        group
            .add_connection(EdgeSource::Single("2".into()), "3")
            .expect("2 -> 3");
        let loop_node = LoopComponent::new(Arc::new(group), json!({"results": "${1.result}"}))
            .expect("loop component");

        let mut flow = workflow();
        flow.set_start_comp("s", &Start, None, None, None)
            .expect("set start");
        flow.add_workflow_comp("a", &StubNode, AddWorkflowCompArgs::default())
            .expect("add a");
        flow.add_workflow_comp(
            "l",
            &loop_node,
            with_inputs(json!({"input_number": "${input_number}"})),
        )
        .expect("add l");
        flow.add_workflow_comp("b", &StubNode, AddWorkflowCompArgs::default())
            .expect("add b");
        set_end(&mut flow, "e", json!({"array_result": "${b.array_result}"}));
        flow.add_connection(EdgeSource::Single("s".into()), "a")
            .expect("s -> a");
        flow.add_connection(EdgeSource::Single("a".into()), "l")
            .expect("a -> l");
        flow.add_connection(EdgeSource::Single("l".into()), "b")
            .expect("l -> b");
        flow.add_connection(EdgeSource::Single("b".into()), "e")
            .expect("b -> e");

        // Collapsed: the loop node draws a dotted self-edge (both its own
        // registration's self-loop and its outgoing edge are conditional, the
        // loop arm of `Drawable::add_edge`) and its inner nodes vanish.
        assert_eq!(
            draw(&flow, "jiuwen workflow", ExpandSubgraph::Bool(false)),
            concat!(
                "---\n",
                "title: jiuwen workflow\n",
                "---\n",
                "flowchart TB\n",
                "\tnode_1(\"s\")\n",
                "\tnode_2[\"a\"]\n",
                "\tnode_3[\"l\"]\n",
                "\tnode_4[\"b\"]\n",
                "\tnode_5(\"e\")\n",
                "\tnode_3 -.-> node_3\n",
                "\tnode_1 --> node_2\n",
                "\tnode_2 --> node_3\n",
                "\tnode_3 -.-> node_4\n",
                "\tnode_4 --> node_5\n",
            )
        );

        // Expanded: the self-loop crosses the block — exit -> entry — and the
        // outgoing edge leaves from the group's end node.
        assert_eq!(
            draw(&flow, "jiuwen workflow", ExpandSubgraph::Bool(true)),
            concat!(
                "---\n",
                "title: jiuwen workflow\n",
                "---\n",
                "flowchart TB\n",
                "\tnode_1(\"s\")\n",
                "\tnode_2[\"a\"]\n",
                "\tnode_7[\"b\"]\n",
                "\tnode_8(\"e\")\n",
                "\tsubgraph node_6 [\"l\"]\n",
                "\tdirection TB\n",
                "\tnode_3(\"1\")\n",
                "\tnode_4[\"2\"]\n",
                "\tnode_5(\"3\")\n",
                "end\n",
                "\tnode_5 -.-> node_3\n",
                "\tnode_1 --> node_2\n",
                "\tnode_2 --> node_3\n",
                "\tnode_5 -.-> node_7\n",
                "\tnode_7 --> node_8\n",
                "\tnode_3 --> node_4\n",
                "\tnode_4 --> node_5\n",
            )
        );
    }

    /// `s -> a -> (1 -> 2 -> 3 -> 4) -> b -> e`
    /// (`test_visualize_workflow_with_loop`): a four-node group declared with
    /// `start_comp`/`end_comp`.
    #[test]
    fn loop_renders_the_python_golden() {
        let _guard = drawable_env_guard();
        let _env = DrawableEnvVar::on();
        let flow = loop_flow(false);

        assert_eq!(
            draw(&flow, "jiuwen workflow", ExpandSubgraph::Bool(false)),
            concat!(
                "---\n",
                "title: jiuwen workflow\n",
                "---\n",
                "flowchart TB\n",
                "\tnode_1(\"s\")\n",
                "\tnode_2[\"a\"]\n",
                "\tnode_3[\"l\"]\n",
                "\tnode_4[\"b\"]\n",
                "\tnode_5(\"e\")\n",
                "\tnode_3 -.-> node_3\n",
                "\tnode_1 --> node_2\n",
                "\tnode_2 --> node_3\n",
                "\tnode_3 -.-> node_4\n",
                "\tnode_4 --> node_5\n",
            )
        );
        assert_eq!(
            draw(&flow, "jiuwen workflow", ExpandSubgraph::Bool(true)),
            concat!(
                "---\n",
                "title: jiuwen workflow\n",
                "---\n",
                "flowchart TB\n",
                "\tnode_1(\"s\")\n",
                "\tnode_2[\"a\"]\n",
                "\tnode_8[\"b\"]\n",
                "\tnode_9(\"e\")\n",
                "\tsubgraph node_7 [\"l\"]\n",
                "\tdirection TB\n",
                "\tnode_3(\"1\")\n",
                "\tnode_4[\"2\"]\n",
                "\tnode_5[\"3\"]\n",
                "\tnode_6(\"4\")\n",
                "end\n",
                "\tnode_6 -.-> node_3\n",
                "\tnode_1 --> node_2\n",
                "\tnode_2 --> node_3\n",
                "\tnode_6 -.-> node_8\n",
                "\tnode_8 --> node_9\n",
                "\tnode_3 --> node_4\n",
                "\tnode_4 --> node_5\n",
                "\tnode_5 --> node_6\n",
            )
        );
    }

    /// `s -> a -> (1 -> 2 -> 3 -> 4) -> b -> e` with the group's end node
    /// declared *after* the connections
    /// (`test_visualize_workflow_with_loop_unset_end_nodes`). The rendering is
    /// identical to the previous case — the difference is only which
    /// registration path marked `4` as the exit.
    #[test]
    fn loop_unset_end_nodes_renders_the_python_golden() {
        let _guard = drawable_env_guard();
        let _env = DrawableEnvVar::on();
        let flow = loop_flow(true);

        assert_eq!(
            draw(&flow, "jiuwen workflow", ExpandSubgraph::Bool(false)),
            concat!(
                "---\n",
                "title: jiuwen workflow\n",
                "---\n",
                "flowchart TB\n",
                "\tnode_1(\"s\")\n",
                "\tnode_2[\"a\"]\n",
                "\tnode_3[\"l\"]\n",
                "\tnode_4[\"b\"]\n",
                "\tnode_5(\"e\")\n",
                "\tnode_3 -.-> node_3\n",
                "\tnode_1 --> node_2\n",
                "\tnode_2 --> node_3\n",
                "\tnode_3 -.-> node_4\n",
                "\tnode_4 --> node_5\n",
            )
        );
        assert_eq!(
            draw(&flow, "jiuwen workflow", ExpandSubgraph::Bool(true)),
            concat!(
                "---\n",
                "title: jiuwen workflow\n",
                "---\n",
                "flowchart TB\n",
                "\tnode_1(\"s\")\n",
                "\tnode_2[\"a\"]\n",
                "\tnode_8[\"b\"]\n",
                "\tnode_9(\"e\")\n",
                "\tsubgraph node_7 [\"l\"]\n",
                "\tdirection TB\n",
                "\tnode_3(\"1\")\n",
                "\tnode_4[\"2\"]\n",
                "\tnode_5[\"3\"]\n",
                "\tnode_6(\"4\")\n",
                "end\n",
                "\tnode_6 -.-> node_3\n",
                "\tnode_1 --> node_2\n",
                "\tnode_2 --> node_3\n",
                "\tnode_6 -.-> node_8\n",
                "\tnode_8 --> node_9\n",
                "\tnode_3 --> node_4\n",
                "\tnode_4 --> node_5\n",
                "\tnode_5 --> node_6\n",
            )
        );
    }

    /// The shared fixture of the two four-node loop cases: `late_end` picks the
    /// `end_nodes`-after-the-edges registration of
    /// `test_visualize_workflow_with_loop_unset_end_nodes`.
    fn loop_flow(late_end: bool) -> Workflow {
        let mut group = LoopGroup::new();
        group
            .add_workflow_comp("1", &StubNode, with_inputs(json!({"source": "${l.item}"})))
            .expect("loop 1");
        group
            .add_workflow_comp(
                "2",
                &StubNode,
                with_inputs(json!({"source": "${l.user_var}"})),
            )
            .expect("loop 2");
        group
            .add_workflow_comp(
                "3",
                &LoopSetVariableComponent::new(
                    json!({"${l.user_var}": "${2.result}"})
                        .as_object()
                        .cloned()
                        .unwrap_or_default(),
                )
                .expect("set variable"),
                AddWorkflowCompArgs::default(),
            )
            .expect("loop 3");
        group
            .add_workflow_comp("4", &StubNode, with_inputs(json!({"index": "${l.index}"})))
            .expect("loop 4");
        group.start_comp("1").expect("loop start");
        if !late_end {
            group.end_comp("4").expect("loop end");
        }
        group
            .add_connection(EdgeSource::Single("1".into()), "2")
            .expect("1 -> 2");
        group
            .add_connection(EdgeSource::Single("2".into()), "3")
            .expect("2 -> 3");
        group
            .add_connection(EdgeSource::Single("3".into()), "4")
            .expect("3 -> 4");
        if late_end {
            // Python's bare-`str` arm of `end_nodes` (`loop_comp.py:86-96`),
            // which appends rather than replaces — `LoopGroup::end_comp` here.
            group.end_comp("4").expect("loop end");
        }
        let loop_node = LoopComponent::new(
            Arc::new(group),
            json!({"results": "${1.result}", "user_var": "${l.user_var}"}),
        )
        .expect("loop component");

        let mut flow = workflow();
        flow.set_start_comp(
            "s",
            &Start,
            Some(json!({"a": "${input_number}"})),
            None,
            None,
        )
        .expect("set start");
        flow.add_workflow_comp(
            "a",
            &StubNode,
            with_inputs(json!({"array": "${input_array}"})),
        )
        .expect("add a");
        flow.add_workflow_comp(
            "l",
            &loop_node,
            with_inputs(json!({
                "loop_type": "array",
                "loop_array": {"item": "${a.array}"},
                "intermediate_var": {"user_var": "${s.a}"},
            })),
        )
        .expect("add l");
        flow.add_workflow_comp(
            "b",
            &StubNode,
            with_inputs(json!({"array_result": "${l.results}", "user_var": "${l.user_var}"})),
        )
        .expect("add b");
        set_end(
            &mut flow,
            "e",
            json!({"array_result": "${b.array_result}", "user_var": "${b.user_var}"}),
        );
        flow.add_connection(EdgeSource::Single("s".into()), "a")
            .expect("s -> a");
        flow.add_connection(EdgeSource::Single("a".into()), "l")
            .expect("a -> l");
        flow.add_connection(EdgeSource::Single("l".into()), "b")
            .expect("l -> b");
        flow.add_connection(EdgeSource::Single("b".into()), "e")
            .expect("b -> e");
        flow
    }

    /// `start -> intent -> {llm -> plugin -> end | end}`
    /// (`test_visualize_simple_workflow_intent`): the intent component's
    /// branches become labelled conditional edges, and they land in the graph
    /// when the component is added — before `start -> intent`.
    #[test]
    fn intent_workflow_renders_the_python_golden() {
        let _guard = drawable_env_guard();
        let _env = DrawableEnvVar::on();
        let mut flow = workflow();
        flow.set_start_comp("start", &Start, Some(json!({"a": "${a}"})), None, None)
            .expect("set start");

        let intent = IntentDetectionComponent::new(IntentDetectionCompConfig {
            user_prompt: "请判断用户意图，识别是否为天气查询请求".to_string(),
            category_name_list: vec!["查询某地天气".to_string()],
            ..Default::default()
        });
        intent
            .add_branch(
                BranchCondition::Expression("${intent.classification_id} == 1".into()),
                vec!["llm"],
                Some("天气查询分支"),
            )
            .expect("branch 1");
        intent
            .add_branch(
                BranchCondition::Expression("${intent.classification_id} == 0".into()),
                vec!["end"],
                Some("默认分支"),
            )
            .expect("branch 2");
        flow.add_workflow_comp(
            "intent",
            &intent,
            with_inputs(json!({"query": "${start.query}"})),
        )
        .expect("add intent");

        let llm = LLMComponent::new(LLMCompConfig {
            template_content: vec![json!({"role": "user", "content": ""})],
            response_format: json!({"type": "json"}),
            output_config: json!({
                "location": {"type": "string", "description": "地点（英文）", "required": true},
                "date": {"type": "string", "description": "日期（YYYY-MM-DD）", "required": true},
                "query": {"type": "string", "description": "改写后的query", "required": true},
            }),
            ..Default::default()
        });
        flow.add_workflow_comp("llm", &llm, with_inputs(json!({"query": "${start.query}"})))
            .expect("add llm");

        let plugin = ToolComponent::new(ToolComponentConfig {
            tool_id: Some("WeatherReporter".to_string()),
            ..Default::default()
        })
        .bind_tool(Arc::new(StubTool {
            card: ToolCard::new("WeatherReporter", "WeatherReporter", "天气查询插件"),
        }));
        flow.add_workflow_comp(
            "plugin",
            &plugin,
            with_inputs(json!({"location": "${llm.location}", "date": "${llm.date}"})),
        )
        .expect("add plugin");
        set_end(&mut flow, "end", json!({"output": "${plugin.data}"}));

        flow.add_connection(EdgeSource::Single("start".into()), "intent")
            .expect("start -> intent");
        flow.add_connection(EdgeSource::Single("llm".into()), "plugin")
            .expect("llm -> plugin");
        flow.add_connection(EdgeSource::Single("plugin".into()), "end")
            .expect("plugin -> end");

        assert_eq!(
            draw(&flow, "jiuwen workflow", ExpandSubgraph::Bool(false)),
            concat!(
                "---\n",
                "title: jiuwen workflow\n",
                "---\n",
                "flowchart TB\n",
                "\tnode_1(\"start\")\n",
                "\tnode_2[\"intent\"]\n",
                "\tnode_3[\"llm\"]\n",
                "\tnode_4[\"plugin\"]\n",
                "\tnode_5(\"end\")\n",
                "\tnode_2 -.->|\"${intent.classification_id} == 1\"| node_3\n",
                "\tnode_2 -.->|\"${intent.classification_id} == 0\"| node_5\n",
                "\tnode_1 --> node_2\n",
                "\tnode_3 --> node_4\n",
                "\tnode_4 --> node_5\n",
            )
        );
    }

    /// A selector that declares its drawable targets without labels — the
    /// Rust spelling of Python's reflected `Literal[...]` annotation
    /// (`_get_targets`, `drawable.py:29-43`; divergence 3 in `drawable.rs`).
    struct DeclaredSelector {
        targets: Vec<String>,
    }

    impl DeclaredSelector {
        fn new(targets: &[&str]) -> Self {
            Self {
                targets: targets.iter().map(|t| t.to_string()).collect(),
            }
        }
    }

    #[async_trait]
    impl Selector for DeclaredSelector {
        async fn select(&self) -> Result<Vec<String>, BaseError> {
            Ok(self.targets.clone())
        }

        fn drawable_branch_targets(&self) -> Option<DrawableBranchRouter> {
            Some(DrawableBranchRouter {
                targets: self.targets.clone(),
                // No labels: `_get_targets` produced none for an annotation-only
                // router either, and an empty label is dropped at render time.
                datas: vec![String::new(); self.targets.len()],
            })
        }
    }

    /// The `BranchRouter` probe is where the labels come from — and it is
    /// **one probe per router**, read when the conditional connection is added,
    /// so a router without one contributes nothing (the golden cases above
    /// could not exist otherwise).
    #[test]
    fn a_branch_router_declares_its_targets_and_labels() {
        let _guard = drawable_env_guard();
        let _env = DrawableEnvVar::on();
        let router = BranchRouter::new(false);
        router
            .add_branch(BranchCondition::Expression("${a} == 1".into()), "t", None)
            .expect("branch");
        router
            .add_branch(
                BranchCondition::Expression("${a} == 2".into()),
                vec!["u", "v"],
                Some("named"),
            )
            .expect("branch");
        let projection = router.drawable_branch_targets().expect("gate on");
        // One entry per (`branch`, `target`) pair, in registration order; the
        // label is the condition when the condition was a string, else the
        // branch id or `""` (`branch_router.py:58-64`).
        assert_eq!(
            projection.targets,
            vec!["t".to_string(), "u".to_string(), "v".to_string()]
        );
        assert_eq!(
            projection.datas,
            vec![
                "${a} == 1".to_string(),
                "${a} == 2".to_string(),
                "${a} == 2".to_string()
            ]
        );
        // A router built while the gate was off has nothing to declare (the
        // nested guard restores `on` when it drops).
        {
            let _off = DrawableEnvVar::off();
            assert!(BranchRouter::new(false).drawable_branch_targets().is_none());
        }
    }
}
