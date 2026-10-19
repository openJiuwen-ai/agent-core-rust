//! Pregel graph builder (Python `openjiuwen.core.graph.pregel.builder`).
//!
//! ## Python → Rust mapping
//!
//! | Python | Rust | Note |
//! |---|---|---|
//! | `add_edge` isinstance 三分支 (`str`/`list`/`set` × `str`/`list`) | [`EdgeStart`] / [`EdgeEnd`] enums + [`From`] impls | 类型判别交给枚举与模式匹配 |
//! | `self.nodes[x].routers.append(...)` 原地修改 | builder 存**裸** [`PregelNode`]（非 `Arc`），`build()` 才包 `Arc` | Python 直接改节点;Rust 的 `Arc<PregelNode>` 不可变，物化推迟到 build |
//! | 未知节点 → `KeyError` 崩溃 | `Err(PREGEL_GRAPH_EDGE_INVALID)` | 无 panic 规则;且先全量校验再落地——Python 在 KeyError 时留下半装配的 builder |
//! | `build(store=None, after_step_callback=None)` | [`build`](PregelBuilder::build) 消费 self | Python 可重复 build（Pregel 拿走的是同一个 dict 的引用）;Rust 所有权下 build 是一次性交接 |
//! | `add_node` 重名 | 同 Python:替换节点 + 再追加一个重复 trigger channel | 上游 builder 的既有行为，原样保留 |
//! | 哨兵节点体 `lambda: None` | [`NoopNode`] | |
//!
//! barrier 构造（对齐 `builder.py:26-46`）:每个 [`BarrierSource`] 转成一个
//! AND 组;`Single(s)` → `{s}`,`Or(v)` → `v` 的集合;建 [`BarrierChannel`] 后给
//! **每个** sender 挂 `BarrierRouter([barrier.key])`（OR 组内任一节点运行都会发
//! BarrierMessage）。

use std::collections::HashSet;
use std::sync::Arc;

use async_trait::async_trait;
use indexmap::IndexMap;

use super::base::{Channel, IRouter, NodeCtx, NodeFn, PregelNode};
use super::channels::{BarrierChannel, TriggerChannel};
use super::constants::{END, START};
use super::engine::{AfterStep, Pregel};
use super::router::{BarrierRouter, ConditionalRouter, Selector, StaticRouter};
use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::graph::error::GraphError;
use crate::graph::store::Store;

// ---- edge description ----

/// One item of a barrier's source list (Python: `str` or `set[str]`).
///
/// CNF semantics (see [`BarrierChannel`]): a `Single` sender forms a singleton
/// group; an `Or` group is satisfied when **any** of its members has sent.
#[derive(Clone, Debug)]
pub enum BarrierSource {
    /// Python bare `str` item → singleton group `{item}`.
    Single(String),
    /// Python `set`/`frozenset` item — several senders, any one satisfies.
    Or(Vec<String>),
}

impl From<&str> for BarrierSource {
    fn from(s: &str) -> Self {
        BarrierSource::Single(s.to_string())
    }
}

/// `add_edge`'s start side (Python: `str | list[str | set[str]]`).
#[derive(Clone, Debug)]
pub enum EdgeStart {
    /// Python `str` — one source node.
    Node(String),
    /// Python `list[str | set[str]]` — barrier CNF groups (N-to-1).
    Barrier(Vec<BarrierSource>),
}

impl From<&str> for EdgeStart {
    fn from(s: &str) -> Self {
        EdgeStart::Node(s.to_string())
    }
}

impl From<Vec<BarrierSource>> for EdgeStart {
    fn from(sources: Vec<BarrierSource>) -> Self {
        EdgeStart::Barrier(sources)
    }
}

/// `add_edge`'s end side (Python: `str | list[str]`).
#[derive(Clone, Debug)]
pub enum EdgeEnd {
    /// Python `str` — one target node.
    Node(String),
    /// Python `list[str]` — fan-out targets (1-to-N).
    Nodes(Vec<String>),
}

impl From<&str> for EdgeEnd {
    fn from(s: &str) -> Self {
        EdgeEnd::Node(s.to_string())
    }
}

impl<const N: usize> From<[&str; N]> for EdgeEnd {
    fn from(targets: [&str; N]) -> Self {
        EdgeEnd::Nodes(targets.iter().map(|t| t.to_string()).collect())
    }
}

// ---- sentinel node body ----

/// The sentinel nodes' no-op body (Python `lambda: None`).
struct NoopNode;

#[async_trait]
impl NodeFn for NoopNode {
    async fn call(&self, _ctx: NodeCtx<'_>) -> Result<(), GraphError> {
        Ok(())
    }
}

// ---- builder ----

/// Graph assembly DSL (Python `PregelBuilder`).
///
/// `new()` pre-registers the `__start__` / `__end__` sentinel nodes with their
/// trigger channels; `add_edge(START, x)` appends a router **onto the
/// `__start__` node**, which is what makes `build()`'s default `initial`
/// (START) runnable. `build()` materialises the immutable [`Pregel`].
pub struct PregelBuilder {
    /// Plain nodes (not `Arc`-wrapped): edges keep appending routers, which
    /// Python does by mutating `node.routers` in place.
    nodes: IndexMap<String, PregelNode>,
    channels: Vec<Box<dyn Channel>>,
}

impl Default for PregelBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for PregelBuilder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PregelBuilder")
            .field("nodes", &self.nodes.keys().collect::<Vec<_>>())
            .field("channels", &self.channels.len())
            .finish()
    }
}

impl PregelBuilder {
    /// Pre-register the START / END no-op nodes (Python `__init__`,
    /// builder.py:18-19).
    pub fn new() -> Self {
        let mut builder = Self {
            nodes: IndexMap::new(),
            channels: Vec::new(),
        };
        builder.add_node(START, Arc::new(NoopNode));
        builder.add_node(END, Arc::new(NoopNode));
        builder
    }

    /// Register a node and its trigger channel (Python `add_node`; the optional
    /// `routers` argument collapses — edges and branches attach routers).
    ///
    /// Re-adding an existing name replaces the node **and appends another
    /// trigger channel**, mirroring Python (an upstream quirk, kept as-is).
    pub fn add_node(&mut self, name: impl Into<String>, func: Arc<dyn NodeFn>) -> &mut Self {
        let name = name.into();
        self.channels
            .push(Box::new(TriggerChannel::new(name.clone())));
        self.nodes
            .insert(name.clone(), PregelNode::new(name, func, Vec::new()));
        self
    }

    /// Connect nodes (Python `add_edge`, builder.py:22-56), three branches:
    ///
    /// - `(Barrier(sources), Node(end))` — N-to-1: build the CNF barrier and
    ///   attach a `BarrierRouter` to every sender;
    /// - `(Node(start), Nodes(targets))` — 1-to-N fan-out `StaticRouter`;
    /// - `(Node(start), Node(end))` — 1-to-1 `StaticRouter([end])`;
    /// - anything else — `Err(PREGEL_GRAPH_EDGE_INVALID)` (Python `ValueError`).
    pub fn add_edge(&mut self, start: EdgeStart, end: EdgeEnd) -> Result<&mut Self, BaseError> {
        match (start, end) {
            (EdgeStart::Barrier(sources), EdgeEnd::Node(end_name)) => {
                let groups: Vec<HashSet<String>> =
                    sources.iter().map(barrier_group).collect();
                let senders: Vec<String> =
                    sources.iter().flat_map(barrier_senders).collect();
                // Validate every sender before touching state — Python crashes
                // mid-way on KeyError and leaves a half-assembled builder.
                for sender in &senders {
                    if !self.nodes.contains_key(sender) {
                        return Err(edge_invalid(format!(
                            "barrier source node '{sender}' not found"
                        )));
                    }
                }
                let barrier = BarrierChannel::new(end_name, groups);
                let key = barrier.key().to_string();
                self.channels.push(Box::new(barrier));
                for sender in &senders {
                    self.attach_router(
                        sender,
                        Arc::new(BarrierRouter::new(vec![key.clone()])),
                    )?;
                }
            }
            (EdgeStart::Node(start_name), EdgeEnd::Nodes(targets)) => {
                self.attach_router(&start_name, Arc::new(StaticRouter::new(targets)))?;
            }
            (EdgeStart::Node(start_name), EdgeEnd::Node(target)) => {
                self.attach_router(
                    &start_name,
                    Arc::new(StaticRouter::new(vec![target])),
                )?;
            }
            (EdgeStart::Barrier(_), EdgeEnd::Nodes(_)) => {
                return Err(edge_invalid(
                    "unsupported edge format: a barrier source needs a single target node",
                ));
            }
        }
        Ok(self)
    }

    /// Attach a conditional router to `src` (Python `add_branch`).
    ///
    /// Returns `Err` for an unknown source — Python raises `KeyError` here.
    pub fn add_branch(
        &mut self,
        src: &str,
        selector: Arc<dyn Selector>,
    ) -> Result<&mut Self, BaseError> {
        self.attach_router(src, Arc::new(ConditionalRouter::new(selector)))?;
        Ok(self)
    }

    /// Materialise the runnable graph (Python `build`). Consumes the builder:
    /// Python hands the same dicts to every `Pregel`, but under Rust ownership
    /// the graph is a one-shot handover. `initial` stays the builder default
    /// (START) — Python's `build` never passes it either.
    pub fn build(self, store: Option<Arc<dyn Store>>, after_step: Option<AfterStep>) -> Pregel {
        Pregel {
            nodes: self
                .nodes
                .into_iter()
                .map(|(name, node)| (name, Arc::new(node)))
                .collect(),
            channels: self.channels,
            initial: START.to_string(),
            store,
            after_step,
        }
    }

    fn attach_router(&mut self, node: &str, router: Arc<dyn IRouter>) -> Result<(), BaseError> {
        let Some(entry) = self.nodes.get_mut(node) else {
            return Err(edge_invalid(format!(
                "edge references unknown node '{node}'"
            )));
        };
        entry.routers.push(router);
        Ok(())
    }
}

fn edge_invalid(message: impl Into<String>) -> BaseError {
    build_error(StatusCode::PregelGraphEdgeInvalid, message)
}

/// `BarrierSource` → one AND-group (Python `{item}` / `set(item)`).
fn barrier_group(source: &BarrierSource) -> HashSet<String> {
    match source {
        BarrierSource::Single(s) => HashSet::from([s.clone()]),
        BarrierSource::Or(members) => members.iter().cloned().collect(),
    }
}

/// Every sender a `BarrierSource` contributes a router to.
fn barrier_senders(source: &BarrierSource) -> Vec<String> {
    match source {
        BarrierSource::Single(s) => vec![s.clone()],
        BarrierSource::Or(members) => members.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::pregel::engine::PregelLoop;
    use crate::graph::pregel::router::FnSelector;

    type Trace = Arc<std::sync::Mutex<Vec<Vec<String>>>>;

    fn trace_logger(trace: &Trace) -> AfterStep {
        let trace = trace.clone();
        Arc::new(move |loop_: &PregelLoop| {
            trace
                .lock()
                .expect("lock")
                .push(loop_.active_nodes().to_vec());
            Box::pin(async {})
        })
    }

    fn flat(trace: &Trace) -> Vec<String> {
        trace.lock().expect("lock").concat()
    }

    fn sorted_step(trace: &Trace, idx: usize) -> Vec<String> {
        let mut v = trace.lock().expect("lock")[idx].clone();
        v.sort();
        v
    }

    struct PassNode;

    #[async_trait]
    impl NodeFn for PassNode {
        async fn call(&self, _ctx: NodeCtx<'_>) -> Result<(), GraphError> {
            Ok(())
        }
    }

    // ---- test_pregel.py::PregelBuilder basics ----

    #[test]
    fn new_pre_registers_sentinels() {
        let builder = PregelBuilder::new();
        assert_eq!(
            builder.nodes.keys().map(|n| n.as_str()).collect::<Vec<_>>(),
            vec![START, END],
            "sentinels come first, like Python's __init__"
        );
        assert_eq!(builder.channels.len(), 2);

        let graph = builder.build(None, None);
        assert_eq!(graph.initial, START, "build() never overrides initial");
        assert_eq!(graph.nodes.len(), 2);
        assert!(graph.store.is_none() && graph.after_step.is_none());
    }

    // ---- builder fixtures of the three parametrized Python tests ----

    /// Python `basic_nodes_and_channels_builder` — the builder variant must
    /// produce the same execution trace as the direct construction
    /// (`test_barrier_wait_for_all` runs both fixtures through the same
    /// assertions; here the trace equals engine.rs's direct-variant test).
    #[tokio::test]
    async fn builder_barrier_wait_for_all_matches_direct() {
        let trace: Trace = Arc::default();
        let mut builder = PregelBuilder::new();
        for name in ["start", "a", "b", "c", "d", "a1", "collect", "end"] {
            builder.add_node(name, Arc::new(PassNode));
        }
        builder
            .add_edge("start".into(), ["a", "b", "c", "d"].into())
            .expect("fan-out edge");
        builder.add_edge("a".into(), "a1".into()).expect("static edge");
        builder
            .add_edge(
                ["a1", "b", "c", "d"]
                    .into_iter()
                    .map(BarrierSource::from)
                    .collect::<Vec<_>>()
                    .into(),
                "collect".into(),
            )
            .expect("barrier edge");
        builder
            .add_edge("collect".into(), "end".into())
            .expect("static edge");

        let mut app = builder.build(None, Some(trace_logger(&trace)));
        // The Python test also overrides initial to "start" over the builder
        // output, skipping the __start__ sentinel step.
        app.initial = "start".into();
        app.run(None).await.expect("run completes");

        let entries = trace.lock().expect("lock").clone();
        assert_eq!(entries.len(), 5, "steps: {entries:?}");
        assert_eq!(entries[0], ["start"]);
        assert_eq!(entries[1], ["a", "b", "c", "d"]);
        assert_eq!(entries[2], ["a1"]);
        assert_eq!(entries[3], ["collect"]);
        assert_eq!(entries[4], ["end"]);
    }

    /// Python `conditional_routing_builder` — `add_branch` equivalent of the
    /// direct fixture (`test_conditional_routing`).
    #[tokio::test]
    async fn builder_conditional_routing_matches_direct() {
        let trace: Trace = Arc::default();
        let mut builder = PregelBuilder::new();
        for name in ["A", "D", "E"] {
            builder.add_node(name, Arc::new(PassNode));
        }
        builder
            .add_branch("A", Arc::new(FnSelector(|| vec!["D".to_string()])))
            .expect("branch");

        let mut app = builder.build(None, Some(trace_logger(&trace)));
        app.initial = "A".into();
        app.run(None).await.expect("run completes");

        let entries = trace.lock().expect("lock").clone();
        assert_eq!(entries.len(), 2, "steps: {entries:?}");
        assert_eq!(entries[0], ["A"]);
        assert_eq!(entries[1], ["D"]);
        assert!(!flat(&trace).contains(&"E".to_string()));
    }

    /// Python `multi_routing_builder` — eleven nodes, three barriers
    /// (`test_multi_routing`; trace sets must equal the direct variant's).
    #[tokio::test]
    async fn builder_multi_routing_matches_direct() {
        let trace: Trace = Arc::default();
        let mut builder = PregelBuilder::new();
        for name in ["START", "A", "B", "C", "X", "Y", "D", "E", "F", "G", "END"] {
            builder.add_node(name, Arc::new(PassNode));
        }
        builder
            .add_edge("START".into(), ["A", "B", "C", "X"].into())
            .expect("fan-out edge");
        builder.add_edge("A".into(), "G".into()).expect("static edge");
        builder
            .add_branch("A", Arc::new(FnSelector(|| vec!["E".to_string()])))
            .expect("branch");
        builder
            .add_edge(
                ["A", "B", "C"]
                    .into_iter()
                    .map(BarrierSource::from)
                    .collect::<Vec<_>>()
                    .into(),
                "D".into(),
            )
            .expect("barrier A&B&C -> D");
        builder
            .add_edge(
                ["A", "Y"]
                    .into_iter()
                    .map(BarrierSource::from)
                    .collect::<Vec<_>>()
                    .into(),
                "D".into(),
            )
            .expect("barrier A&Y -> D");
        builder.add_edge("X".into(), "Y".into()).expect("static edge");
        builder.add_edge("Y".into(), "D".into()).expect("static edge");
        builder
            .add_edge(
                ["D", "E", "G"]
                    .into_iter()
                    .map(BarrierSource::from)
                    .collect::<Vec<_>>()
                    .into(),
                "END".into(),
            )
            .expect("barrier D&E&G -> END");
        builder.add_edge("F".into(), "END".into()).expect("static edge");

        let mut app = builder.build(None, Some(trace_logger(&trace)));
        app.initial = "START".into();
        app.run(None).await.expect("run completes");

        let entries = trace.lock().expect("lock").clone();
        assert_eq!(entries.len(), 4, "steps: {entries:?}");
        assert_eq!(entries[0], ["START"]);
        assert_eq!(sorted_step(&trace, 1), ["A", "B", "C", "X"]);
        assert_eq!(sorted_step(&trace, 2), ["D", "E", "G", "Y"]);
        assert_eq!(sorted_step(&trace, 3), ["D", "END"]);
    }

    // ---- start sentinel wiring ----

    /// `add_edge(START, x)` puts the router on the `__start__` node, so a
    /// default-initial run begins at the sentinel and walks into the graph —
    /// the wiring the nested fixtures of engine.rs relied on.
    #[tokio::test]
    async fn build_default_initial_wires_start_sentinel() {
        let trace: Trace = Arc::default();
        let mut builder = PregelBuilder::new();
        builder.add_node("first", Arc::new(PassNode));
        builder.add_node("last", Arc::new(PassNode));
        builder
            .add_edge(START.into(), "first".into())
            .expect("start edge");
        builder
            .add_edge("first".into(), "last".into())
            .expect("static edge");

        let app = builder.build(None, Some(trace_logger(&trace)));
        app.run(None).await.expect("completes");

        let entries = trace.lock().expect("lock").clone();
        assert_eq!(entries.len(), 3, "steps: {entries:?}");
        assert_eq!(entries[0], [START]);
        assert_eq!(entries[1], ["first"]);
        assert_eq!(entries[2], ["last"]);
    }

    // ---- CNF groups ----

    /// `Or` groups (Python `set` items) satisfy on any member; every AND-group
    /// must still be satisfied before the barrier fires.
    #[tokio::test]
    async fn or_group_barrier_semantics() {
        // (a | b) AND c -> d : 'a' (not 'b', never run) satisfies the Or group,
        // 'c' satisfies its own — d fires.
        let trace: Trace = Arc::default();
        let mut builder = PregelBuilder::new();
        for name in ["s", "a", "b", "c", "d"] {
            builder.add_node(name, Arc::new(PassNode));
        }
        builder
            .add_edge("s".into(), ["a", "c"].into())
            .expect("fan-out edge");
        builder
            .add_edge(
                vec![
                    BarrierSource::Or(vec!["a".to_string(), "b".to_string()]),
                    BarrierSource::Single("c".to_string()),
                ]
                .into(),
                "d".into(),
            )
            .expect("barrier edge");
        let mut app = builder.build(None, Some(trace_logger(&trace)));
        app.initial = "s".into();
        app.run(None).await.expect("completes");
        assert!(
            flat(&trace).contains(&"d".to_string()),
            "Or group satisfied by 'a', AND group by 'c': {trace:?}"
        );

        // a AND c -> d with only 'a' triggered: the c group stays unsatisfied,
        // so d must never run.
        let trace: Trace = Arc::default();
        let mut builder = PregelBuilder::new();
        for name in ["s", "a", "c", "d"] {
            builder.add_node(name, Arc::new(PassNode));
        }
        builder.add_edge("s".into(), "a".into()).expect("edge");
        builder
            .add_edge(
                ["a", "c"]
                    .into_iter()
                    .map(BarrierSource::from)
                    .collect::<Vec<_>>()
                    .into(),
                "d".into(),
            )
            .expect("barrier edge");
        let mut app = builder.build(None, Some(trace_logger(&trace)));
        app.initial = "s".into();
        app.run(None).await.expect("completes");
        assert!(
            !flat(&trace).contains(&"d".to_string()),
            "'c' group unsatisfied, d must stay dormant: {trace:?}"
        );
    }

    // ---- error paths ----

    #[test]
    fn add_edge_and_branch_reject_unknown_nodes_and_unsupported_combos() {
        let mut builder = PregelBuilder::new();
        builder.add_node("a", Arc::new(PassNode));
        builder.add_node("b", Arc::new(PassNode));

        // unknown source (single-static)
        let err = builder
            .add_edge("ghost".into(), "a".into())
            .expect_err("unknown source");
        assert_eq!(err.status(), StatusCode::PregelGraphEdgeInvalid);
        assert!(err.message().contains("ghost"));

        // unknown source (multi-static)
        let err = builder
            .add_edge("ghost".into(), ["a"].into())
            .expect_err("unknown source");
        assert_eq!(err.status(), StatusCode::PregelGraphEdgeInvalid);

        // unknown barrier sender — validated before anything is assembled
        let err = builder
            .add_edge(
                vec![
                    BarrierSource::Single("a".to_string()),
                    BarrierSource::Single("phantom".to_string()),
                ]
                .into(),
                "b".into(),
            )
            .expect_err("unknown barrier sender");
        assert_eq!(err.status(), StatusCode::PregelGraphEdgeInvalid);
        assert!(err.message().contains("phantom"));

        // unsupported combo: barrier source with multiple targets
        let err = builder
            .add_edge(
                vec![BarrierSource::Single("a".to_string())].into(),
                ["b"].into(),
            )
            .expect_err("unsupported combo");
        assert_eq!(err.status(), StatusCode::PregelGraphEdgeInvalid);

        // unknown branch source (Python: KeyError)
        let err = builder
            .add_branch("ghost", Arc::new(FnSelector(|| vec!["b".to_string()])))
            .expect_err("unknown branch source");
        assert_eq!(err.status(), StatusCode::PregelGraphEdgeInvalid);

        // nothing from the failed edges leaked: exactly one router attached,
        // and no barrier channel was pushed.
        builder
            .add_edge("a".into(), "b".into())
            .expect("valid edge works after the errors");
        let graph = builder.build(None, None);
        let a = graph.nodes.get("a").expect("node a");
        assert_eq!(a.routers.len(), 1);
        // 2 sentinel + 2 node triggers, nothing else.
        assert_eq!(graph.channels.len(), 4);
    }
}
