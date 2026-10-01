//! Pregel base abstractions: channels, routers, nodes.
//!
//! Ported from Python `openjiuwen.core.graph.pregel.base` (v0.1.19).
//!
//! ## Python → Rust mapping
//!
//! | Python | Rust | Note |
//! |---|---|---|
//! | `Channel` ABC | [`Channel`] trait | Python annotates `accept -> None` but every impl returns `bool` and `ChannelManager.flush` relies on it — **the impls are authoritative**: this trait returns `bool` |
//! | `IRouter` ABC (`async def dispatch`) | [`IRouter`] `#[async_trait]` | |
//! | `PregelNode.func: Callable` | [`NodeFn`] trait object | Python injects `config`/`state` via `inspect.signature`; Rust uses a fixed signature |
//! | *(none)* | [`NodeOutcome`] | Python signals success/failure by return-value-vs-exception; Rust returns a `Result` whose `Ok` is this |
//! | `Channel.snapshot() -> Any` | [`ChannelSnapshot`] enum | Python returns a bare list; Rust types it |

use std::collections::HashSet;

use async_trait::async_trait;

use super::config::PregelConfig;
use super::message::Message;
use crate::common::exception::BaseError;
use crate::graph::error::{GraphError, Interrupt};

// ---- ChannelSnapshot ----

/// A channel's persisted state.
///
/// Python `Channel.snapshot()` returns a bare `list` whose meaning depends on
/// the channel type (a list of `Message` for `TriggerChannel`, a list of sender
/// ids for `BarrierChannel`). Rust makes the distinction explicit so
/// `GraphState.channel_values` is self-describing.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ChannelSnapshot {
    /// Python `TriggerChannel.snapshot()` — `list[TriggerMessage]`.
    Trigger { messages: Vec<Message> },
    /// Python `BarrierChannel.snapshot()` — `list[str]` of received senders.
    Barrier { received: Vec<String> },
}

impl ChannelSnapshot {
    /// True when there is nothing to persist.
    ///
    /// Aligns with Python `ChannelManager.snapshot`, which keeps a node only when
    /// some channel state is non-empty (`state is not None and state != [] and
    /// state != {}`).
    pub fn is_empty(&self) -> bool {
        match self {
            ChannelSnapshot::Trigger { messages } => messages.is_empty(),
            ChannelSnapshot::Barrier { received } => received.is_empty(),
        }
    }
}

// ---- Channel ----

/// A Pregel channel (Python `Channel` ABC).
///
/// `accept` returns whether the channel's readiness state changed — Python's
/// ABC mis-annotates it as `-> None`, but all three impls return `bool` and
/// `ChannelManager.flush` depends on it (see the module docs).
pub trait Channel: Send + Sync {
    /// Routing key (Python `Channel.key`). Defaults to the node name for
    /// `TriggerChannel`; `BarrierChannel` overrides with a content-addressed key.
    fn key(&self) -> &str;

    /// Node this channel feeds (Python `Channel.node_name`).
    fn node_name(&self) -> &str;

    /// Whether the channel has enough to activate its node (Python `is_ready`).
    fn is_ready(&self) -> bool;

    /// Offer a message; return whether readiness may have changed
    /// (Python `accept`, whose impls return `bool`).
    fn accept(&mut self, msg: &Message) -> bool;

    /// Clear buffered state (Python `consume`).
    fn consume(&mut self);

    /// Persist current state (Python `snapshot`).
    fn snapshot(&self) -> ChannelSnapshot;

    /// Restore from a snapshot (Python `restore`).
    fn restore(&mut self, snapshot: &ChannelSnapshot);

    /// Clone into a fresh boxed channel (Rust-only; no Python counterpart).
    ///
    /// Python's `PregelLoop` takes the graph's **live** channel list, so channel
    /// state persists across runs of the same `Pregel`. Rust's `Pregel::run`
    /// takes `&self` and cannot move the channels out, so the loop clones them
    /// via this method instead — every run starts from the state the graph was
    /// **built** with. Equivalent for every observable path: a run either
    /// restores channel state from a checkpoint (resume) or starts from the
    /// initial trigger (fresh), and cross-run continuity is the store's job,
    /// not the channel's.
    fn clone_box(&self) -> Box<dyn Channel>;
}

// ---- IRouter ----

/// Routes a just-executed node's output to downstream messages
/// (Python `IRouter`).
#[async_trait]
pub trait IRouter: Send + Sync {
    /// Python `IRouter.dispatch(source_node) -> list[Message]`.
    async fn dispatch(&self, source_node: &str) -> Result<Vec<Message>, BaseError>;
}

// ---- Node function ----

/// The context passed to a node's function.
///
/// Python's `NodeTask` inspects the callable's signature and injects `config`
/// and/or `state` by parameter **name** (`inspect.signature`), falling back to a
/// positional guess. Rust has no runtime parameter names, so the signature is
/// fixed: every node receives this context. Nodes that need nothing ignore it.
#[derive(Debug)]
pub struct NodeCtx<'a> {
    /// The node's config, with `ns` / `parent_ns` already descended into this
    /// node and `version` — i.e. Python's `InnerPregelConfig` after `NodeTask`
    /// rewrote the namespace.
    pub config: &'a PregelConfig,
    /// This node's name.
    pub node_name: &'a str,
    /// This node's execution version (Python `NodeTask.version`) — the loop
    /// iteration count, starting at 1.
    pub version: i64,
}

/// A node's execution body (Python's `PregelNode.func` callable).
///
/// Python allows sync or async callables (`asyncio.iscoroutinefunction` branch);
/// Rust is always async. Python's `NodeTask` catches `GraphInterrupt` internally
/// and returns it as a value; Rust instead returns `Err(GraphError::Interrupt)`.
#[async_trait]
pub trait NodeFn: Send + Sync {
    async fn call(&self, ctx: NodeCtx<'_>) -> Result<(), GraphError>;
}

/// What a node produced this super-step (Python `NodeTask.run`'s return shape).
///
/// Python returns either a `list[Message]` (success) or a `GraphInterrupt`
/// (interrupt); other exceptions propagate. The Rust engine keeps that split:
/// `Ok(NodeOutcome)` covers both success and interrupt (so sibling tasks keep
/// running), while a genuine failure is `Err(GraphError)`.
#[derive(Debug)]
pub enum NodeOutcome {
    /// Routed messages for the next super-step.
    Messages(Vec<Message>),
    /// One or more interrupts raised by this node.
    Interrupted(Vec<Interrupt>),
}

// ---- PregelNode ----

/// A node in the Pregel graph (Python `PregelNode`).
pub struct PregelNode {
    /// Node name (also its key in the graph's node map).
    pub name: String,
    /// Execution body.
    pub func: std::sync::Arc<dyn NodeFn>,
    /// Routers consulted after `func` returns.
    pub routers: Vec<std::sync::Arc<dyn IRouter>>,
}

impl PregelNode {
    pub fn new(
        name: impl Into<String>,
        func: std::sync::Arc<dyn NodeFn>,
        routers: Vec<std::sync::Arc<dyn IRouter>>,
    ) -> Self {
        Self {
            name: name.into(),
            func,
            routers,
        }
    }
}

impl std::fmt::Debug for PregelNode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PregelNode")
            .field("name", &self.name)
            .field("routers", &self.routers.len())
            .finish()
    }
}

/// Convenience: collect the union of senders across barrier groups.
///
/// Used by `BarrierChannel`'s content-addressed key derivation; kept here next
/// to the channel contract so the key shape and the groups stay in one place.
pub fn flatten_groups(groups: &[HashSet<String>]) -> HashSet<String> {
    let mut out = HashSet::new();
    for g in groups {
        out.extend(g.iter().cloned());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    struct NoopNode;
    #[async_trait]
    impl NodeFn for NoopNode {
        async fn call(&self, _ctx: NodeCtx<'_>) -> Result<(), GraphError> {
            Ok(())
        }
    }

    struct NoopRouter;
    #[async_trait]
    impl IRouter for NoopRouter {
        async fn dispatch(&self, source_node: &str) -> Result<Vec<Message>, BaseError> {
            Ok(vec![Message::trigger(source_node, "next")])
        }
    }

    #[test]
    fn pregel_node_trait_objects_are_holdable() {
        let node = PregelNode::new(
            "n",
            Arc::new(NoopNode),
            vec![Arc::new(NoopRouter)],
        );
        assert_eq!(node.name, "n");
        assert_eq!(node.routers.len(), 1);
        let _: Arc<dyn NodeFn> = node.func.clone();
        let _: Arc<dyn IRouter> = node.routers[0].clone();
    }

    #[tokio::test]
    async fn node_fn_receives_ctx() {
        struct CtxProbe;
        #[async_trait]
        impl NodeFn for CtxProbe {
            async fn call(&self, ctx: NodeCtx<'_>) -> Result<(), GraphError> {
                assert_eq!(ctx.node_name, "probe");
                assert_eq!(ctx.version, 3);
                assert!(ctx.config.ns.is_some());
                Ok(())
            }
        }
        let cfg = PregelConfig {
            ns: Some("wf".into()),
            ..Default::default()
        };
        CtxProbe
            .call(NodeCtx {
                config: &cfg,
                node_name: "probe",
                version: 3,
            })
            .await
            .expect("node ok");
    }

    #[tokio::test]
    async fn router_dispatch_is_async() {
        let msgs = NoopRouter.dispatch("a").await.expect("dispatch ok");
        assert_eq!(msgs.len(), 1);
        assert_eq!(msgs[0].sender(), "a");
        assert_eq!(msgs[0].target(), "next");
    }

    #[test]
    fn channel_snapshot_emptiness() {
        assert!(ChannelSnapshot::Trigger { messages: vec![] }.is_empty());
        assert!(!ChannelSnapshot::Trigger {
            messages: vec![Message::trigger("a", "b")]
        }
        .is_empty());
        assert!(ChannelSnapshot::Barrier { received: vec![] }.is_empty());
        assert!(!ChannelSnapshot::Barrier {
            received: vec!["a".into()]
        }
        .is_empty());
    }

    #[test]
    fn flatten_groups_unions_members() {
        let groups = vec![
            HashSet::from(["a".to_string(), "b".to_string()]),
            HashSet::from(["c".to_string()]),
        ];
        let all = flatten_groups(&groups);
        assert_eq!(all.len(), 3);
        assert!(all.contains("a") && all.contains("b") && all.contains("c"));
    }
}
