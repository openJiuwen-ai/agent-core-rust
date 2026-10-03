//! Branch router — Rust port of
//! `openjiuwen/core/workflow/components/flow/branch_router.py`
//! (v0.1.19, 112 lines).
//!
//! A branch router is the [`Selector`] a conditional edge consults. It holds an
//! ordered list of [`Branch`]es, evaluates each against the current session and
//! answers with the **first** branch whose condition is true. Three jobs ride
//! along with that:
//!
//! - it is the trace point for the decision (`report_trace` →
//!   `TracerWorkflowUtils.trace_component_*`, `branch_router.py:94-108`),
//! - it is the source of the branch-target set (`all_targets`,
//!   `branch_router.py:74-81`) that the workflow layer registers for CNF
//!   barrier resolution (`_workflow.py:272-278` → [`Selector::branch_targets`]),
//! - and it owns the session the conditions read (`set_session`,
//!   `branch_router.py:83-90`; `set_session` is called by
//!   [`BranchComponent::invoke`](super::branch_comp::BranchComponent)).
//!
//! # Divergences from Python
//!
//! - **`Union[str, Callable, Condition]` → [`BranchCondition`]**: Python
//!   dispatches with `isinstance` inside `Branch.__init__`
//!   (`branch_router.py:24-31`); Rust's enum makes the three shapes exhaustive
//!   at the type level. `BranchRouter::add_branch` therefore keeps Python's
//!   signature (`condition`, `target`, `branch_id`) with the union spelled out
//!   as an enum argument.
//! - **`Branch`'s `ValueError("branch condition type does not meet the
//!   requirements")` is unreachable** (`branch_router.py:30-31`), and with it
//!   the `except ValueError` → `COMPONENT_BRANCH_PARAM_INVALID` re-wrap in
//!   `add_branch` (`branch_router.py:65-68`). The one failure `Branch::new`
//!   keeps is [`ExpressionCondition::new`]'s length guard — which Python lets
//!   escape unwrapped, because `EXPRESSION_EVAL_ERROR` is not a `ValueError`.
//! - **The router's own `condition is None or target is None` guard**
//!   (`branch_router.py:53-56`) has no Rust twin: neither argument is optional.
//!   Python's emptiness guards (`if not condition` / `if not target`) live on
//!   [`BranchComponent::add_branch`](super::branch_comp::BranchComponent::add_branch),
//!   which is where upstream keeps them too.
//! - **The router is a shared handle, not a shared object.** Python's
//!   `BranchComponent` hands *the same* router object to the graph
//!   (`router()` → `add_conditional_edges`) and to its own executable
//!   (`invoke` → `set_session`), so the session written at invoke time is the
//!   one `__call__` reads. Rust cannot lend `&self` back as an `Arc<Self>`, so
//!   the state sits behind an `Arc<Mutex<_>>`; `BranchRouter: Clone` copies the
//!   *handle* and every clone sees the same branches and session.
//! - **An unset session is a typed error.** Python reads
//!   `self._session.state()` and dies on `AttributeError: 'NoneType' …` when
//!   `set_session` never ran; Rust answers `COMPONENT_BRANCH_EXECUTION_ERROR`
//!   with a reason instead of mirroring an interpreter crash.
//! - **`_drawable_branch_router`** (`branch_router.py:47-49`,
//!   `WORKFLOW_DRAWABLE`): the gate is read once in [`BranchRouter::new`],
//!   through the shared [`workflow_drawable_enabled`] (the engine reads the
//!   same variable at its own construction, `_workflow.py:153`), and the
//!   accumulated pairs are handed back
//!   through [`Selector::drawable_branch_targets`] (C37) rather than through a
//!   live object reference. The label for a `str` condition is the
//!   [`ExpressionCondition`]'s raw text — Python reads the same `str` back
//!   directly.
//!
//! # The session handoff (design §8.5)
//!
//! Python's `set_session` unwraps the user-side `Session` through `_inner` and
//! takes a `BaseSession` as-is; anything else is a `ValueError`
//! (`branch_router.py:83-90`). With the two session types collapsed into one
//! `Arc<dyn BaseSession>` there is a single assignment. `BranchComponent::invoke`
//! builds that `Arc` from its `NodeSessionApi`'s inner [`NodeSession`] — a clone
//! whose `state` is the shared `Arc<dyn State>` (`session/internal.rs:236-296`),
//! so the conditions read exactly the state the engine wrote.
//!
//! There is a **second** caller, for the router used as a *conditional edge*
//! rather than as a node: `_workflow.py:273` hands it the workflow's
//! `ProxySession` at `add_conditional_connection` time, filled at compile
//! (`:306`). The port carries no proxy — the graph hands the compiled session
//! to every registered router itself, through
//! [`Selector::set_session`] (`graph.rs::compile`); this type's `Selector` impl
//! forwards that to the same inherent setter. Timing divergence documented on
//! the trait method.
//!
//! [`NodeSession`]: crate::session::internal::NodeSession

use std::collections::HashSet;
use std::sync::{Arc, Mutex, MutexGuard};

use async_trait::async_trait;
use serde_json::{json, Value};

use crate::common::exception::{build_error_with_kv, BaseError, StatusCode};
use crate::graph::pregel::router::{DrawableBranchRouter, Selector};
use crate::session::internal::{BaseSession, BaseTraceAdapter};
use crate::session::tracer::workflow_utils::{
    trace_component_begin, trace_component_done, trace_component_inputs, trace_component_outputs,
};
use crate::workflow::base::workflow_drawable_enabled;
use crate::workflow::components::condition::{Condition, ExpressionCondition, FuncCondition};

// ---- BranchCondition (branch_router.py:20) ----

/// Python's `Union[str, Callable[[], bool], Condition]` condition argument
/// (`branch_router.py:20`), dispatched three ways (design §9.2).
///
/// The `Func` arm stands in for a Python callable: the Rust port needs the
/// closure to be `Send + Sync` and already bool-valued — Python applies
/// truthiness to whatever it returns, and [`FuncCondition`] is where the port
/// pins that down (see its docs).
pub enum BranchCondition {
    /// A `Condition` instance, used as-is.
    Condition(Arc<dyn Condition>),
    /// A string expression → [`ExpressionCondition`] (`expression.py:29`).
    Expression(String),
    /// A zero-argument callable → [`FuncCondition`] (`condition.py:35`).
    Func(Arc<dyn Fn() -> bool + Send + Sync>),
}

// ---- Branch (branch_router.py:19-38) ----

/// Python `Branch` (`branch_router.py:19`) — one conditional edge: a condition
/// plus the targets taken when it answers true.
#[derive(Clone)]
pub struct Branch {
    /// Python `self.branch_id` — the label the trace records; `None` when the
    /// caller did not name the branch (Python's default `branch_id=None`).
    pub branch_id: Option<String>,
    /// The pre-built predicate. Python stores it as `self._condition`; Rust
    /// keeps it private and exposes [`Branch::evaluate`] / [`Branch::trace_info`].
    condition: Arc<dyn Condition>,
    /// Python `self.target` — always a list (the router normalises a bare
    /// string), never empty when built through [`BranchRouter::add_branch`].
    pub target: Vec<String>,
}

impl Branch {
    /// `Branch(condition, target, branch_id)` (`branch_router.py:20-32`), with
    /// the `isinstance` dispatch replaced by [`BranchCondition`]. The only
    /// failure is the expression length guard inside
    /// [`ExpressionCondition::new`].
    pub fn new(
        condition: BranchCondition,
        target: Vec<String>,
        branch_id: Option<String>,
    ) -> Result<Self, BaseError> {
        let condition: Arc<dyn Condition> = match condition {
            BranchCondition::Condition(condition) => condition,
            BranchCondition::Expression(expression) => {
                Arc::new(ExpressionCondition::new(expression)?)
            }
            BranchCondition::Func(func) => Arc::new(FuncCondition::new(func)),
        };
        Ok(Self {
            branch_id,
            condition,
            target,
        })
    }

    /// Python `evaluate` (`branch_router.py:34`): `self._condition(session)`,
    /// i.e. [`Condition::call`] — which for an [`ExpressionCondition`] has no
    /// `_atomic_invoke` side effects (`expression.py:61-64` overrides
    /// `__call__`), while the base class commits the component state.
    pub fn evaluate(&self, session: Arc<dyn BaseSession>) -> Result<bool, BaseError> {
        self.condition.call(session)
    }

    /// Python `trace_info` (`branch_router.py:37`) — forwarded verbatim to the
    /// condition (`""` for the base class, the function name for a
    /// [`FuncCondition`], the `{bool_expression, inputs}` object for an
    /// expression).
    pub fn trace_info(&self, session: Option<&dyn BaseSession>) -> Value {
        self.condition.trace_info(session)
    }
}

// ---- BranchTarget (branch_router.py:51) ----

/// Python's `Union[str, list[str]]` target argument (`branch_router.py:51`):
/// a bare string is normalised to a one-element list (`branch_router.py:57`).
///
/// The `From` impls let call sites read like the Python ones —
/// `add_branch(cond, "a", None)` / `add_branch(cond, vec!["a", "b"], None)`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BranchTarget {
    /// A single target id.
    One(String),
    /// Several target ids.
    Many(Vec<String>),
}

impl BranchTarget {
    /// Python's `not target` on the *unnormalised* argument
    /// (`branch_comp.py:26`): true for `""` and for `[]`, false for any list
    /// with at least one element — including a list whose only element is `""`,
    /// which is the separate per-item check (`branch_comp.py:28-32`).
    pub fn is_empty(&self) -> bool {
        match self {
            BranchTarget::One(target) => target.is_empty(),
            BranchTarget::Many(targets) => targets.is_empty(),
        }
    }

    /// The normalised target list.
    pub fn into_vec(self) -> Vec<String> {
        match self {
            BranchTarget::One(target) => vec![target],
            BranchTarget::Many(targets) => targets,
        }
    }
}

impl From<&str> for BranchTarget {
    fn from(target: &str) -> Self {
        BranchTarget::One(target.to_string())
    }
}

impl From<String> for BranchTarget {
    fn from(target: String) -> Self {
        BranchTarget::One(target)
    }
}

impl From<Vec<String>> for BranchTarget {
    fn from(targets: Vec<String>) -> Self {
        BranchTarget::Many(targets)
    }
}

impl From<Vec<&str>> for BranchTarget {
    fn from(targets: Vec<&str>) -> Self {
        BranchTarget::Many(targets.into_iter().map(|t| t.to_string()).collect())
    }
}

// ---- BranchRouter (branch_router.py:41-112) ----

/// The mutable half of a router, behind one lock: `add_branch` (configuration,
/// before the run) and `set_session` (per invocation) both take `&self`, and
/// [`Selector::select`] needs a snapshot that outlives the lock.
#[derive(Default)]
struct RouterState {
    branches: Vec<Branch>,
    session: Option<Arc<dyn BaseSession>>,
    /// Python `self._drawable_branch_router` (`branch_router.py:47-49`) — the
    /// visualizer's label pairs, accumulated by [`BranchRouter::add_branch`]
    /// and read back through
    /// [`Selector::drawable_branch_targets`]. `None` when
    /// `WORKFLOW_DRAWABLE` was off at construction (Python's env read happens
    /// in `__init__` too).
    drawable_branch_router: Option<DrawableBranchRouter>,
}

/// Python `BranchRouter` (`branch_router.py:41`).
///
/// `Clone` copies the **handle** (see the module docs' shared-handle
/// divergence): every clone sees the same branches and the same session, which
/// is what makes `router()`-for-the-graph and `to_executable()`-for-the-engine
/// agree on the session `invoke` stored.
#[derive(Clone)]
pub struct BranchRouter {
    state: Arc<Mutex<RouterState>>,
    /// Python `self.report_trace` — `False` for a bare `BranchRouter()`, `True`
    /// for the one [`BranchComponent`](super::branch_comp::BranchComponent)
    /// owns (`branch_comp.py:20`).
    report_trace: bool,
}

impl Default for BranchRouter {
    /// `BranchRouter()` — the Python default `report_trace=False`
    /// (`branch_router.py:42`).
    fn default() -> Self {
        Self::new(false)
    }
}

impl BranchRouter {
    /// `BranchRouter(report_trace)` (`branch_router.py:42`).
    pub fn new(report_trace: bool) -> Self {
        Self {
            state: Arc::new(Mutex::new(RouterState {
                // Python `os.environ.get(WORKFLOW_DRAWABLE, "false") == "true"`
                // (`branch_router.py:48-49`), read once at construction.
                drawable_branch_router: workflow_drawable_enabled()
                    .then(DrawableBranchRouter::default),
                ..RouterState::default()
            })),
            report_trace,
        }
    }

    /// `self.report_trace`.
    pub fn report_trace(&self) -> bool {
        self.report_trace
    }

    /// Locking that cannot fail: a poisoned router is still a readable one (the
    /// only writer is `add_branch`/`set_session`, neither of which can panic
    /// between the lock and the unlock with the guard held).
    fn lock(&self) -> MutexGuard<'_, RouterState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Python `add_branch` (`branch_router.py:51-68`) — normalise the target,
    /// build the [`Branch`], append it, and record the visualizer's label
    /// pairs.
    ///
    /// The `_drawable_branch_router` bookkeeping (`branch_router.py:58-64`) is
    /// written **before** the branch is built, exactly as upstream (a
    /// `Branch::new` failure leaves the labels appended — Python's `except
    /// ValueError` re-wrap happens after the append too).
    pub fn add_branch(
        &self,
        condition: BranchCondition,
        target: impl Into<BranchTarget>,
        branch_id: Option<&str>,
    ) -> Result<(), BaseError> {
        let target = target.into().into_vec();
        let mut state = self.lock();
        if let Some(drawable) = state.drawable_branch_router.as_mut() {
            // Python: `branch_data = branch_id if branch_id else ""`, then
            // overridden by the condition string when the condition was a
            // `str` (branch_router.py:59-61).
            let label = match &condition {
                BranchCondition::Expression(expression) => expression.clone(),
                _ => branch_id.unwrap_or("").to_string(),
            };
            for item in &target {
                drawable.targets.push(item.clone());
                drawable.datas.push(label.clone());
            }
        }
        let branch = Branch::new(condition, target, branch_id.map(|id| id.to_string()))?;
        state.branches.push(branch);
        Ok(())
    }

    /// Python `get_drawable_branch_router` (`branch_router.py:71-72`) — the
    /// snapshot the visualizer reads through
    /// [`Selector::drawable_branch_targets`]. `None` when the env gate was off
    /// at construction.
    pub fn get_drawable_branch_router(&self) -> Option<DrawableBranchRouter> {
        self.lock().drawable_branch_router.clone()
    }

    /// Python `.all_targets` (`branch_router.py:74-81`) — the union of every
    /// branch's targets, i.e. the mutually exclusive set the CNF barrier
    /// resolution consumes. Empty targets contribute nothing.
    pub fn all_targets(&self) -> HashSet<String> {
        let state = self.lock();
        let mut targets = HashSet::new();
        for branch in &state.branches {
            if !branch.target.is_empty() {
                targets.extend(branch.target.iter().cloned());
            }
        }
        targets
    }

    /// Python `set_session` (`branch_router.py:83-90`), with the
    /// `Session`/`BaseSession` `isinstance` split collapsed (design §8.5).
    pub fn set_session(&self, session: Arc<dyn BaseSession>) {
        self.lock().session = Some(session);
    }

    /// The session `set_session` stored — the Rust twin of reading
    /// `self._session`.
    pub fn session(&self) -> Option<Arc<dyn BaseSession>> {
        self.lock().session.clone()
    }

    /// The branches, in insertion order (`self._branches`).
    pub fn branches(&self) -> Vec<Branch> {
        self.lock().branches.clone()
    }
}

#[async_trait]
impl Selector for BranchRouter {
    /// Python `__call__` (`branch_router.py:92-112`): trace the decision when
    /// asked to, evaluate the branches in order, and answer the first target
    /// list — or `COMPONENT_BRANCH_EXECUTION_ERROR` when none matched.
    async fn select(&self) -> Result<Vec<String>, BaseError> {
        // Snapshot under the lock and release it before the first `await`:
        // `Branch::evaluate` is synchronous, but the trace calls are not, and a
        // `std::sync` guard must not cross an await point in a `Send` future.
        let (session, branches) = {
            let state = self.lock();
            (state.session.clone(), state.branches.clone())
        };
        let session = session.ok_or_else(unset_session_error)?;
        let adapter = BaseTraceAdapter::new(session.as_ref());

        if self.report_trace {
            // `branch_router.py:95-102` — one entry per branch, carrying the
            // branch id and whatever the condition reports about itself.
            let traced: Vec<Value> = branches
                .iter()
                .map(|branch| {
                    json!({
                        "branch_id": branch.branch_id,
                        "condition": branch.trace_info(Some(session.as_ref())),
                    })
                })
                .collect();
            trace_component_begin(&adapter, Vec::new());
            trace_component_inputs(&adapter, json!({"branches": traced}), true);
        }

        for branch in &branches {
            if branch.evaluate(session.clone())? {
                if self.report_trace {
                    trace_component_outputs(&adapter, json!({"branch_id": branch.branch_id}));
                    trace_component_done(&adapter);
                }
                return Ok(branch.target.clone());
            }
        }
        Err(build_error_with_kv(
            StatusCode::ComponentBranchExecutionError,
            "",
            &[(
                "reason",
                json!("branch meeting the condition was not found"),
            )],
        ))
    }

    /// Python `_workflow.py:273` `router.set_session(self._session)` — the
    /// graph hands the compiled session to its routers (`graph.rs::compile`);
    /// this forwards the hand-off to the inherent setter the component-side
    /// callers (`BranchComponent::invoke`) also use.
    fn set_session(&self, session: Arc<dyn BaseSession>) {
        BranchRouter::set_session(self, session);
    }

    /// The promoted `isinstance(router, BranchRouter)` + `.all_targets` probe
    /// (`_workflow.py:272-278`) — C27 declared it, this is the override.
    fn branch_targets(&self) -> Option<HashSet<String>> {
        Some(self.all_targets())
    }

    /// The promoted `isinstance(data, BranchRouter)` probe (`drawable.py:115`)
    /// — C37 declared it, this is the override. `None` when the router was
    /// built with `WORKFLOW_DRAWABLE` off, exactly as Python's `None`
    /// `_drawable_branch_router` makes the visualizer fall back to
    /// `_get_targets`.
    fn drawable_branch_targets(&self) -> Option<DrawableBranchRouter> {
        self.get_drawable_branch_router()
    }
}

/// [`Selector::select`] with no session: Python dies on `None.state`; the port
/// reports the same status a failed dispatch uses, for the same reason.
fn unset_session_error() -> BaseError {
    build_error_with_kv(
        StatusCode::ComponentBranchExecutionError,
        "",
        &[("reason", json!("branch router session is not set"))],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workflow::components::condition::testing::mock_session;
    use crate::workflow::components::condition::AlwaysTrue;

    /// A session whose global reads are scripted (`state.get_global(path)`).
    fn session_with(globals: &[(&str, Value)]) -> Arc<dyn BaseSession> {
        let (session, state) = mock_session();
        for (path, value) in globals {
            state.set_global(path, value.clone());
        }
        session
    }

    #[tokio::test]
    async fn branch_dispatches_each_condition_shape() {
        // The three arms of `branch_router.py:24-31`.
        let session = session_with(&[("start.input", json!(7))]);

        // `str` -> ExpressionCondition.
        let router = BranchRouter::default();
        router.set_session(session.clone());
        router
            .add_branch(
                BranchCondition::Expression("${start.input} > 5".to_string()),
                "big",
                None,
            )
            .expect("add branch");
        assert_eq!(router.select().await.expect("select"), vec!["big"]);

        // `Condition` instance -> used as-is (here: the always-true double).
        let router = BranchRouter::default();
        router.set_session(session.clone());
        router
            .add_branch(
                BranchCondition::Condition(Arc::new(AlwaysTrue)),
                "any",
                None,
            )
            .expect("add branch");
        assert_eq!(router.select().await.expect("select"), vec!["any"]);

        // `Callable` -> FuncCondition.
        let router = BranchRouter::default();
        router.set_session(session);
        router
            .add_branch(BranchCondition::Func(Arc::new(|| true)), "called", None)
            .expect("add branch");
        assert_eq!(router.select().await.expect("select"), vec!["called"]);
    }

    #[tokio::test]
    async fn the_first_matching_branch_wins() {
        // `branch_router.py:103-108` — the loop returns on the first hit.
        let session = session_with(&[("start.input", json!(7))]);
        let router = BranchRouter::default();
        router.set_session(session);

        router
            .add_branch(
                BranchCondition::Expression("${start.input} > 100".to_string()),
                "never",
                Some("first"),
            )
            .expect("add branch");
        router
            .add_branch(
                BranchCondition::Expression("${start.input} > 5".to_string()),
                "hit",
                Some("second"),
            )
            .expect("add branch");
        router
            .add_branch(
                BranchCondition::Condition(Arc::new(AlwaysTrue)),
                "later",
                None,
            )
            .expect("add branch");

        assert_eq!(router.select().await.expect("select"), vec!["hit"]);
    }

    #[tokio::test]
    async fn no_matching_branch_is_an_execution_error() {
        // `branch_router.py:109-112`.
        let session = session_with(&[("start.input", json!(1))]);
        let router = BranchRouter::default();
        router.set_session(session);
        router
            .add_branch(
                BranchCondition::Expression("${start.input} > 5".to_string()),
                "big",
                None,
            )
            .expect("add branch");

        let err = router.select().await.expect_err("no branch matched");
        assert_eq!(err.code(), StatusCode::ComponentBranchExecutionError.code());
        assert!(err
            .to_string()
            .contains("branch meeting the condition was not found"));
    }

    #[tokio::test]
    async fn a_bare_string_target_becomes_a_one_element_list() {
        // `branch_router.py:57` — `[target] if isinstance(target, str) else target`.
        let router = BranchRouter::default();
        router.set_session(session_with(&[]));
        router
            .add_branch(
                BranchCondition::Condition(Arc::new(AlwaysTrue)),
                "only",
                None,
            )
            .expect("add branch");
        assert_eq!(router.branches()[0].target, vec!["only".to_string()]);
        assert_eq!(router.select().await.expect("select"), vec!["only"]);
    }

    #[tokio::test]
    async fn a_multi_target_branch_fans_out() {
        let router = BranchRouter::default();
        router.set_session(session_with(&[]));
        router
            .add_branch(
                BranchCondition::Condition(Arc::new(AlwaysTrue)),
                vec!["a", "b"],
                None,
            )
            .expect("add branch");
        assert_eq!(router.select().await.expect("select"), vec!["a", "b"]);
    }

    #[test]
    fn all_targets_unions_every_branch() {
        // `branch_router.py:74-81`. Empty target lists contribute nothing.
        let router = BranchRouter::default();
        router
            .add_branch(BranchCondition::Condition(Arc::new(AlwaysTrue)), "a", None)
            .expect("add branch");
        router
            .add_branch(
                BranchCondition::Condition(Arc::new(AlwaysTrue)),
                vec!["b", "a"],
                None,
            )
            .expect("add branch");
        router
            .add_branch(
                BranchCondition::Condition(Arc::new(AlwaysTrue)),
                Vec::<String>::new(),
                None,
            )
            .expect("add branch");
        assert_eq!(
            router.all_targets(),
            HashSet::from(["a".to_string(), "b".to_string()])
        );
    }

    #[test]
    fn the_selector_probe_reports_the_branch_targets() {
        // `_workflow.py:272-278` — C27's promoted probe, overridden here.
        let router = BranchRouter::default();
        assert!(router.branch_targets().expect("some").is_empty());
        router
            .add_branch(BranchCondition::Condition(Arc::new(AlwaysTrue)), "t1", None)
            .expect("add branch");
        assert_eq!(
            router.branch_targets().expect("some"),
            HashSet::from(["t1".to_string()])
        );
    }

    #[test]
    fn the_drawable_branch_router_records_pairs_only_under_the_gate() {
        // `branch_router.py:47-49,58-64`: the gate is read at construction
        // (`__init__`), one `(target, label)` pair per target. The label is
        // the branch id — `""` when unnamed — unless the condition was a
        // `str`, which overrides it with its own text (`:60-61`).
        let _guard = crate::workflow::base::drawable_env_guard();
        let router = {
            let _env = crate::workflow::base::DrawableEnvVar::on();
            let router = BranchRouter::default();
            router
                .add_branch(
                    BranchCondition::Expression("state.x > 1".into()),
                    "t1",
                    Some("b1"),
                )
                .expect("expression branch");
            router
                .add_branch(BranchCondition::Condition(Arc::new(AlwaysTrue)), "t2", None)
                .expect("condition branch");
            router
        };
        let probe = router
            .drawable_branch_targets()
            .expect("the gate was on at construction");
        assert_eq!(probe.targets, vec!["t1".to_string(), "t2".to_string()]);
        assert_eq!(probe.datas, vec!["state.x > 1".to_string(), String::new()]);

        // A router built while the gate was off reports nothing — the
        // visualizer then draws no branch edges for it.
        let silent = {
            let _env = crate::workflow::base::DrawableEnvVar::off();
            BranchRouter::default()
        };
        assert!(silent.drawable_branch_targets().is_none());
    }

    #[tokio::test]
    async fn select_without_a_session_is_a_typed_error() {
        // Divergence: Python raises `AttributeError` on `None.state`; the port
        // answers the dispatch-failure status instead.
        let router = BranchRouter::default();
        router
            .add_branch(BranchCondition::Condition(Arc::new(AlwaysTrue)), "a", None)
            .expect("add branch");
        let err = router.select().await.expect_err("no session");
        assert_eq!(err.code(), StatusCode::ComponentBranchExecutionError.code());
        assert!(err.to_string().contains("branch router session is not set"));
    }

    #[tokio::test]
    async fn clones_share_the_branches_and_the_session() {
        // The shared-handle divergence: the graph's router and the component's
        // executable router are clones of one handle, so `set_session` on one
        // is visible to the other.
        let router = BranchRouter::default();
        let for_the_graph = router.clone();
        router
            .add_branch(BranchCondition::Condition(Arc::new(AlwaysTrue)), "a", None)
            .expect("add branch");
        router.set_session(session_with(&[]));
        assert_eq!(for_the_graph.select().await.expect("select"), vec!["a"]);
    }

    #[tokio::test]
    async fn report_trace_records_the_decision_without_a_tracer() {
        // `branch_router.py:94-108` with `report_trace=True`: the trace calls
        // run, find no tracer on the test session, and fall through — the
        // selection is unchanged.
        let router = BranchRouter::new(true);
        assert!(router.report_trace());
        router.set_session(session_with(&[("start.input", json!(7))]));
        router
            .add_branch(
                BranchCondition::Expression("${start.input} > 5".to_string()),
                "big",
                Some("b1"),
            )
            .expect("add branch");
        assert_eq!(router.select().await.expect("select"), vec!["big"]);
    }

    #[test]
    fn branch_trace_info_forwards_to_the_condition() {
        // `branch_router.py:37-38`.
        let branch = Branch::new(
            BranchCondition::Expression("${x} > 1".to_string()),
            vec!["t".to_string()],
            Some("b1".to_string()),
        )
        .expect("branch");
        assert_eq!(branch.branch_id.as_deref(), Some("b1"));
        let (session, state) = mock_session();
        state.set_global("x", json!(2));
        let traced = branch.trace_info(Some(session.as_ref()));
        assert_eq!(traced["bool_expression"], json!("${x} > 1"));
        assert_eq!(traced["inputs"]["${x}"], json!(2));
    }

    #[test]
    fn an_overlong_expression_fails_when_the_branch_is_built() {
        // `ExpressionCondition(condition)` runs the length guard inside
        // `Branch.__init__` (`expression.py:36-40`); Python lets it escape past
        // the `except ValueError` re-wrap (`branch_router.py:65-68`).
        let router = BranchRouter::default();
        let long = "1".repeat(5_001);
        let err = router
            .add_branch(BranchCondition::Expression(long), "a", None)
            .expect_err("length guard");
        assert_eq!(err.code(), StatusCode::ExpressionEvalError.code());
        // Nothing was appended.
        assert!(router.branches().is_empty());
    }
}
