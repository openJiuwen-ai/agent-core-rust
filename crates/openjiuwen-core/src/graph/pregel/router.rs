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
//! | a session-aware `router(session)` (`_workflow.py:280-285`) | [`SessionFnSelector`] | the caller picks the adapter instead of `inspect.signature` sniffing a `session` parameter |
//! | `router.set_session(session)` (`_workflow.py:273`, `:306`) | [`Selector::set_session`] | no `ProxySession`: the graph hands the compiled session to its routers (timing divergence on the method) |
//! | `visualization.DrawableBranchRouter` | [`DrawableBranchRouter`] | visualizer probe payload — lives here, not in `workflow`, see below |
//!
//! [`DrawableBranchRouter`] is Python's `graph/visualization/drawable_edge.py:23-26`
//! dataclass. It is declared in this module because
//! [`Selector::drawable_branch_targets`] names it in its signature and
//! `crate::graph` must not name a `crate::workflow` type (the
//! `arch_graph_independence` gate — the same reason `workflow` re-homes the
//! rest of the visualization package to `workflow/visualization/`).
//!
//! Python's `ConditionalRouter.dispatch` wraps a bare `str` result in a list and
//! leaves anything else to iteration. The Rust [`Selector`] returns
//! `Vec<String>` directly, so that shape is the implementor's responsibility —
//! see the divergence note on [`ConditionalRouter`].

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use serde_json::json;

use super::base::IRouter;
use super::message::Message;
use crate::common::exception::{build_error_with_kv, BaseError, StatusCode};
use crate::session::internal::BaseSession;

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
/// names, so the selector takes no arguments and is always async. A selector
/// that needs state should capture it; one that needs the **session** takes it
/// through [`Selector::set_session`] — see [`SessionFnSelector`] for the
/// closure form of Python's `router(session)`.
#[async_trait]
pub trait Selector: Send + Sync {
    /// Python `selector(output=None) -> str | list[str]`, normalised to a list.
    async fn select(&self) -> Result<Vec<String>, BaseError>;

    /// Python `router.set_session(session)` (`_workflow.py:273`, the
    /// `BranchRouter` arm) and the `RouterSession(self._session)` injection the
    /// plain-callable arm performs (`_workflow.py:283`) — one probe covering
    /// both, called by [`PregelGraph::compile`](crate::graph::PregelGraph)
    /// right before it builds.
    ///
    /// **Timing divergence.** Python creates a `ProxySession` at construction
    /// and fills it in `BaseWorkflow.compile` (`_workflow.py:306`
    /// `self._session.set_session(session)`), so a router object can be
    /// *registered* long before the session exists and still route with it.
    /// Rust cannot hand out an `Arc<dyn BaseSession>` before the compile, so
    /// the session goes straight to the registered routers **at the compile**
    /// — the earliest moment it exists, and still strictly before any router
    /// can run (routers only run inside a compiled graph). Same observable
    /// behaviour; no proxy type, no `None`-stub hole.
    ///
    /// Default: no-op — a selector that needs no session (e.g. [`FnSelector`])
    /// ignores the hand-off.
    fn set_session(&self, _session: Arc<dyn BaseSession>) {}

    /// Python `isinstance(router, BranchRouter)` + the `.all_targets` read
    /// (`_workflow.py:272-278`) — the promoted-instanceof probe for the
    /// branch topology. `None` for plain selectors; the branch router
    /// (components/flow, C30) overrides with its full target set so the
    /// workflow layer can register CNF branch targets when it has more than
    /// one. C27.
    fn branch_targets(&self) -> Option<std::collections::HashSet<String>> {
        None
    }

    /// Python `isinstance(data, BranchRouter)` + the
    /// `.get_drawable_branch_router()` read (`drawable.py:115-118`) — the
    /// visualizer's promoted-instanceof probe. `None` for plain selectors.
    ///
    /// The Python original also accepts a bare callable and reflects its
    /// `Literal[...]` return annotation (`_get_targets`, `drawable.py:29-43`);
    /// Rust has no runtime annotations, so a selector that wants branch edges
    /// drawn declares them here (design §10.1). The branch router
    /// (components/flow, C30) overrides with the pairs accumulated by
    /// `add_branch`. C37.
    fn drawable_branch_targets(&self) -> Option<DrawableBranchRouter> {
        None
    }
}

/// Python `DrawableBranchRouter` (`drawable_edge.py:23-26`) — the ordered
/// branch-target list and the parallel label list the visualizer prints on the
/// conditional edges.
///
/// Python builds it incrementally inside `BranchRouter.add_branch`
/// (`branch_router.py:58-64`) and hands the finished object to `Drawable`;
/// Rust reads it back through [`Selector::drawable_branch_targets`], so the
/// probe returns a snapshot. See the module docs for why the type lives in the
/// graph layer.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DrawableBranchRouter {
    /// Python `targets` — one entry per (`branch`, `target`) pair, in
    /// registration order (a multi-target branch contributes one entry each).
    pub targets: Vec<String>,
    /// Python `datas` — the label for the same index: the branch id, or the
    /// condition string when the condition was a `str`
    /// (`branch_router.py:59-61`).
    pub datas: Vec<String>,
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

/// Adapter for a **session-aware** router closure — Python's
/// `_workflow.py:280-285` wrapper.
///
/// Python lets the caller write `def router(session): ...`, sniffs the
/// `session` parameter out of `inspect.signature`, and calls the body with
/// `RouterSession(self._session)`. Rust has no runtime parameter names, so the
/// caller selects the adapter explicitly: taking [`SessionFnSelector`] *is* the
/// declaration that the body wants the session, exactly as before the port's
/// other `inspect`-free seams ([`Selector`] module docs).
///
/// The session arrives through [`Selector::set_session`] at compile time (see
/// the timing divergence there) and is held behind a `Mutex` because
/// `set_session` takes `&self` while the regression suite re-points one
/// selector across runs.
pub struct SessionFnSelector<F> {
    body: F,
    session: Mutex<Option<Arc<dyn BaseSession>>>,
}

impl<F> SessionFnSelector<F>
where
    F: Fn(&dyn BaseSession) -> Vec<String> + Send + Sync,
{
    /// Wrap a `Fn(&dyn BaseSession) -> Vec<String>` body.
    pub fn new(body: F) -> Self {
        Self {
            body,
            session: Mutex::new(None),
        }
    }
}

#[async_trait]
impl<F> Selector for SessionFnSelector<F>
where
    F: Fn(&dyn BaseSession) -> Vec<String> + Send + Sync,
{
    async fn select(&self) -> Result<Vec<String>, BaseError> {
        // No `await` while the guard lives: `body` is synchronous, and a
        // `std::sync` guard must not cross an await point in a `Send` future
        // (the `BranchRouter::select` convention).
        let session = self.session.lock().map_err(|_| session_not_set_error())?;
        let session = session.as_ref().ok_or_else(session_not_set_error)?;
        Ok((self.body)(session.as_ref()))
    }

    fn set_session(&self, session: Arc<dyn BaseSession>) {
        if let Ok(mut slot) = self.session.lock() {
            *slot = Some(session);
        }
    }
}

/// Python `self._session` before `compile` ran is a `ProxySession` with no
/// stub — reading it is an `AttributeError: 'NoneType' object has no attribute
/// …`. Rust answers a typed error instead (no-panic rule), the same one the
/// branch router raises for its unset session.
fn session_not_set_error() -> BaseError {
    build_error_with_kv(
        StatusCode::ComponentBranchExecutionError,
        "",
        &[("reason", json!("router session is not set"))],
    )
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
    use crate::session::internal::WorkflowSession;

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

    /// `Selector::set_session` — the hand-off the graph performs at compile
    /// (`_workflow.py:306`). Before it the selector answers a typed error where
    /// Python's stub-less `ProxySession` dies on `None.state`; after it the
    /// body reads the very session the graph handed over.
    #[tokio::test]
    async fn session_selector_reads_the_handed_session() {
        let selector = SessionFnSelector::new(|session: &dyn BaseSession| {
            vec![session.session_id().to_string()]
        });

        let err = selector.select().await.expect_err("no session yet");
        assert_eq!(err.code(), StatusCode::ComponentBranchExecutionError.code());

        selector.set_session(Arc::new(WorkflowSession::new(
            None,
            None,
            Some("s-1"),
            None,
            None,
        )));
        assert_eq!(
            selector.select().await.expect("select"),
            vec!["s-1".to_string()]
        );

        // A second compile re-points it (one workflow, several sessions) —
        // Python's `ProxySession.set_session` overwrites its stub the same way.
        selector.set_session(Arc::new(WorkflowSession::new(
            None,
            None,
            Some("s-2"),
            None,
            None,
        )));
        assert_eq!(
            selector.select().await.expect("select"),
            vec!["s-2".to_string()]
        );
    }

    /// The default is a no-op: a selector that needs no session (`FnSelector`)
    /// ignores the hand-off instead of failing on it.
    #[tokio::test]
    async fn plain_selector_ignores_the_session_hand_off() {
        let selector = FnSelector(|| vec!["z".into()]);
        selector.set_session(Arc::new(WorkflowSession::new(
            None,
            None,
            Some("s-1"),
            None,
            None,
        )));
        assert_eq!(
            selector.select().await.expect("select"),
            vec!["z".to_string()]
        );
    }
}
