//! Pregel routers.
//!
//! Ported from Python `openjiuwen.core.graph.pregel.router` (v0.1.19):
//! `StaticRouter` / `ConditionalRouter` / `BarrierRouter`.
//!
//! ## Python → Rust mapping
//!
//! | Python | Rust | Note |
//! |---|---|---|
//! | `StaticRouter(targets)` | [`StaticRouter`] | 1→N fan-out |
//! | `BarrierRouter(targets)` | [`BarrierRouter`] | emits `BarrierMessage` to a barrier channel key |
//! | `ConditionalRouter(selector)` | [`ConditionalRouter`] + [`Selector`] | Python introspects the selector with `inspect.signature` to decide whether to pass `state`; Rust uses a fixed no-arg selector |
//!
//! Python's `ConditionalRouter.dispatch` wraps a bare `str` result in a list and
//! leaves anything else to iteration. The Rust [`Selector`] returns
//! `Vec<String>` directly, so that shape is the implementor's responsibility —
//! see the divergence note on [`ConditionalRouter`].

use std::sync::Arc;

use async_trait::async_trait;

use super::base::IRouter;
use super::message::Message;
use crate::common::exception::BaseError;

// ---- StaticRouter ----

/// Fan-out router: emit a trigger for every target (Python `StaticRouter`).
#[derive(Debug, Clone)]
pub struct StaticRouter {
    targets: Vec<String>,
}

impl StaticRouter {
    pub fn new(targets: Vec<String>) -> Self {
        Self { targets }
    }

    pub fn targets(&self) -> &[String] {
        &self.targets
    }
}

#[async_trait]
impl IRouter for StaticRouter {
    async fn dispatch(&self, source_node: &str) -> Result<Vec<Message>, BaseError> {
        Ok(self
            .targets
            .iter()
            .map(|t| Message::trigger(source_node, t.clone()))
            .collect())
    }
}

// ---- BarrierRouter ----

/// Barrier fan-in router: emit a `BarrierMessage` carrying the sender identity
/// to each barrier channel key (Python `BarrierRouter`).
///
/// The targets are channel keys (`"barrier:a&b->n"`), not node names — this is
/// what makes the barrier channel content-addressable.
#[derive(Debug, Clone)]
pub struct BarrierRouter {
    targets: Vec<String>,
}

impl BarrierRouter {
    pub fn new(targets: Vec<String>) -> Self {
        Self { targets }
    }

    pub fn targets(&self) -> &[String] {
        &self.targets
    }
}

#[async_trait]
impl IRouter for BarrierRouter {
    async fn dispatch(&self, source_node: &str) -> Result<Vec<Message>, BaseError> {
        Ok(self
            .targets
            .iter()
            .map(|t| Message::barrier(source_node, t.clone()))
            .collect())
    }
}

// ---- ConditionalRouter ----

/// A branch selector (Python's `SelectorProtocol`).
///
/// Python calls `selector(**kwargs)` where `state` is passed only if the
/// callable declares it (via `inspect.signature`), and the selector may be sync
/// or async (`asyncio.iscoroutinefunction`). Rust has no runtime parameter
/// names, so the selector takes no arguments and is always async. A selector that
/// needs state should capture it.
#[async_trait]
pub trait Selector: Send + Sync {
    /// Python `selector(output=None) -> str | list[str]`, normalised to a list.
    async fn select(&self) -> Result<Vec<String>, BaseError>;

    /// Python `isinstance(router, BranchRouter)` + the `.all_targets` read
    /// (`_workflow.py:272-278`) — the promoted-instanceof probe for the
    /// branch topology. `None` for plain selectors; the branch router
    /// (components/flow, C30) overrides with its full target set so the
    /// workflow layer can register CNF branch targets when it has more than
    /// one. C27.
    fn branch_targets(&self) -> Option<std::collections::HashSet<String>> {
        None
    }
}

/// Adapter for a plain `Fn() -> Vec<String>` closure.
pub struct FnSelector<F>(pub F)
where
    F: Fn() -> Vec<String> + Send + Sync;

#[async_trait]
impl<F> Selector for FnSelector<F>
where
    F: Fn() -> Vec<String> + Send + Sync,
{
    async fn select(&self) -> Result<Vec<String>, BaseError> {
        Ok((self.0)())
    }
}

/// Route to targets chosen by a selector (Python `ConditionalRouter`).
pub struct ConditionalRouter {
    selector: Arc<dyn Selector>,
}

impl ConditionalRouter {
    pub fn new(selector: Arc<dyn Selector>) -> Self {
        Self { selector }
    }
}

#[async_trait]
impl IRouter for ConditionalRouter {
    async fn dispatch(&self, source_node: &str) -> Result<Vec<Message>, BaseError> {
        let targets = self.selector.select().await?;
        Ok(targets
            .into_iter()
            .map(|t| Message::trigger(source_node, t))
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn static_router_fans_out() {
        let r = StaticRouter::new(vec!["b".into(), "c".into()]);
        let msgs = r.dispatch("a").await.expect("dispatch");
        assert_eq!(msgs.len(), 2);
        assert!(msgs.iter().all(|m| m.is_trigger()));
        assert_eq!(msgs[0].sender(), "a");
        assert_eq!(msgs[0].target(), "b");
        assert_eq!(msgs[1].target(), "c");
    }

    #[tokio::test]
    async fn barrier_router_emits_barrier_messages_to_keys() {
        let r = BarrierRouter::new(vec!["barrier:a&b->n".into()]);
        let msgs = r.dispatch("a").await.expect("dispatch");
        assert_eq!(msgs.len(), 1);
        assert!(msgs[0].is_barrier(), "must be a BarrierMessage");
        assert_eq!(msgs[0].sender(), "a");
        assert_eq!(msgs[0].target(), "barrier:a&b->n");
    }

    #[tokio::test]
    async fn conditional_router_uses_selector() {
        let sel = Arc::new(FnSelector(|| vec!["x".into(), "y".into()]));
        let r = ConditionalRouter::new(sel);
        let msgs = r.dispatch("src").await.expect("dispatch");
        assert_eq!(msgs.len(), 2);
        assert_eq!(msgs[0].target(), "x");
        assert_eq!(msgs[1].target(), "y");
    }

    #[tokio::test]
    async fn conditional_router_empty_selection_yields_no_messages() {
        // Python iterates the selector result; an empty selection fans out to
        // nothing (no error).
        let sel = Arc::new(FnSelector(Vec::new));
        let r = ConditionalRouter::new(sel);
        let msgs = r.dispatch("src").await.expect("dispatch");
        assert!(msgs.is_empty());
    }

    #[tokio::test]
    async fn routers_are_holdable_as_trait_objects() {
        let _: Arc<dyn IRouter> = Arc::new(StaticRouter::new(vec!["t".into()]));
        let _: Arc<dyn IRouter> = Arc::new(BarrierRouter::new(vec!["k".into()]));
        let _: Arc<dyn IRouter> = Arc::new(ConditionalRouter::new(Arc::new(FnSelector(|| {
            vec!["z".into()]
        }))));
    }
}
