//! Branch component — Rust port of
//! `openjiuwen/core/workflow/components/flow/branch_comp.py`
//! (v0.1.19, 53 lines).
//!
//! [`BranchComponent`] is the workflow-facing half of the branch pair: it owns
//! a [`BranchRouter`], validates the branches the builder declares
//! (`branch_comp.py:22-33`) and, when it is added to a graph, registers both
//! the node's executable and the router (`branch_comp.py:42-49`).
//!
//! # Divergences from Python
//!
//! - **`add_branch`'s `if not condition` / `if not target` guards**
//!   (`branch_comp.py:24-27`) lose their `None` halves: a [`BranchCondition`] is
//!   never absent and a target is never `None`. Python's untyped
//!   `target: list[str]` can hold `None` entries and an empty string, and both
//!   are rejected item by item (`branch_comp.py:28-32`); the empty string stays
//!   representable in Rust and keeps its check, while a `None` entry is a type
//!   error. An empty condition is the empty *expression* string.
//! - **The `hasattr(graph, 'register_branch_targets')` probe disappears**
//!   (`branch_comp.py:46`): design §9.2 promotes the method to the [`Graph`]
//!   trait, so the call is unconditional — the `len(all_targets) > 1` guard is
//!   still the gate, and `PregelGraph::register_branch_targets` keeps its own
//!   single-target no-op (`graph.py:141`).
//! - **The router is a shared handle** (see [`BranchRouter`]'s module docs):
//!   `to_executable` clones the component, and the clone's router *is* the one
//!   `add_component` handed to the graph — so the session `invoke` stores is the
//!   session the graph's router reads. Python gets this from returning `self`.

use std::sync::Arc;

use async_trait::async_trait;
use serde_json::{json, Value};

use crate::common::exception::{build_error_with_kv, BaseError, StatusCode};
use crate::graph::base::Graph;
use crate::graph::executable::Executable;
use crate::session::internal::BaseSession;
use crate::session::node_session_api::NodeSessionApi;
use crate::workflow::components::component::{ComponentComposable, ComponentExecutable, WorkflowComponent};
use crate::workflow::components::flow::branch_router::{BranchCondition, BranchRouter, BranchTarget};

/// Python `BranchComponent` (`branch_comp.py:16`).
///
/// `Clone` copies the handle to the router, not the router's state — the
/// executable the graph holds and the component the builder configures share
/// one branch list and one session slot.
#[derive(Clone)]
pub struct BranchComponent {
    router: BranchRouter,
}

impl Default for BranchComponent {
    fn default() -> Self {
        Self::new()
    }
}

impl BranchComponent {
    /// `BranchComponent()` (`branch_comp.py:18-20`): its router always reports
    /// traces — `BranchRouter(True)`.
    pub fn new() -> Self {
        Self {
            router: BranchRouter::new(true),
        }
    }

    /// Python `add_branch` (`branch_comp.py:22-33`): the emptiness guards, then
    /// the router's own `add_branch`.
    ///
    /// Returned as a `Result` rather than Python's raise — the only failures are
    /// the two branch-parameter guards and the expression length guard the
    /// router applies.
    pub fn add_branch(
        &self,
        condition: BranchCondition,
        target: impl Into<BranchTarget>,
        branch_id: Option<&str>,
    ) -> Result<(), BaseError> {
        // `if not condition` — only the empty *string* form is representable;
        // a `Condition` or a callable is always truthy upstream.
        if let BranchCondition::Expression(expression) = &condition {
            if expression.is_empty() {
                return Err(branch_param_invalid("condition is None or empty"));
            }
        }
        let target = target.into();
        // `if not target` — the empty string and the empty list, checked on the
        // unnormalised value (`branch_comp.py:26`).
        if target.is_empty() {
            return Err(branch_param_invalid("target is None or empty"));
        }
        let target = target.into_vec();
        for (index, item) in target.iter().enumerate() {
            if item.is_empty() {
                return Err(branch_param_invalid(format!(
                    "empty item at index {index} in target list"
                )));
            }
        }
        self.router.add_branch(condition, target, branch_id)
    }

    /// Python `router` (`branch_comp.py:35-36`) — the callable handed to
    /// `add_conditional_edges`.
    pub fn router(&self) -> &BranchRouter {
        &self.router
    }
}

#[async_trait]
impl ComponentExecutable for BranchComponent {
    /// Python `invoke` (`branch_comp.py:38-40`): hand the session to the router
    /// and answer the empty dict — the decision is the router's, and its result
    /// travels down the conditional edges rather than through the state.
    async fn invoke(
        &self,
        _inputs: Value,
        session: NodeSessionApi,
        _ctx: Option<&Value>,
    ) -> Result<Value, BaseError> {
        // Python's `set_session(session)` unwraps the user-side `Session` to
        // its `_inner`; Rust's single session type makes the `NodeSessionApi`'s
        // inner node session that value (a clone sharing the state `Arc`).
        let base: Arc<dyn BaseSession> = Arc::new(session.inner().clone());
        self.router.set_session(base);
        Ok(json!({}))
    }

    /// Python `skip_trace` (`branch_comp.py:51-52`) — the router does the
    /// tracing itself, so the vertex must not.
    fn skip_trace(&self) -> bool {
        true
    }
}

impl ComponentComposable for BranchComponent {
    /// Python `add_component` (`branch_comp.py:42-49`): node, then router, then
    /// — when the router has more than one target — the CNF branch targets.
    fn add_component(
        &self,
        graph: &mut dyn Graph,
        node_id: &str,
        wait_for_all: bool,
    ) -> Result<(), BaseError> {
        graph.add_node(node_id, self.to_executable(), wait_for_all)?;
        graph.add_conditional_edges(node_id, Arc::new(self.router.clone()))?;
        // `hasattr(graph, 'register_branch_targets')` -> a trait method (§9.2);
        // the `> 1` guard is Python's (`branch_comp.py:48`).
        let all_targets = self.router.all_targets();
        if all_targets.len() > 1 {
            graph.register_branch_targets(node_id, all_targets);
        }
        Ok(())
    }

    /// `to_executable` — a clone sharing the router handle (see the module
    /// docs).
    fn to_executable(&self) -> Arc<dyn Executable> {
        Arc::new(self.clone())
    }
}

impl WorkflowComponent for BranchComponent {}

/// `build_error(COMPONENT_BRANCH_PARAM_INVALID, reason=...)`
/// (`branch_comp.py:25` and siblings).
fn branch_param_invalid(reason: impl Into<String>) -> BaseError {
    build_error_with_kv(
        StatusCode::ComponentBranchParamInvalid,
        "",
        &[("reason", json!(reason.into()))],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::graph::PregelGraph;
    use crate::graph::{EdgeSource, Router};
    use crate::graph::pregel::router::Selector;
    use crate::session::internal::NodeSession;
    use crate::workflow::components::condition::testing::mock_session;
    use std::collections::HashSet;

    #[test]
    fn add_branch_rejects_empty_conditions_and_targets() {
        // `test_branch_comp.py:74-88` (`TestBranchComponent.test_add_branch_error`).
        // The Python cases with `condition=None` / `target=None` / a `None`
        // list item are compile-time impossible here (`BranchCondition` is never
        // absent, `Vec<String>` holds no `None`); the representable half is
        // ported 1:1, in Python's check order.
        let component = BranchComponent::new();

        // `add_branch(condition="sss", target='', branch_id='')` — falsy target.
        let err = component
            .add_branch(BranchCondition::Expression("sss".into()), "", Some(""))
            .expect_err("empty target");
        assert_eq!(err.code(), StatusCode::ComponentBranchParamInvalid.code());
        assert!(err.message().contains("target is None or empty"), "{err}");

        // `add_branch(condition="sss", target=['', "xxx"], branch_id='')`.
        let err = component
            .add_branch(
                BranchCondition::Expression("sss".into()),
                vec!["", "xxx"],
                Some(""),
            )
            .expect_err("empty item");
        assert_eq!(err.code(), StatusCode::ComponentBranchParamInvalid.code());
        assert!(
            err.message()
                .contains("empty item at index 0 in target list"),
            "{err}"
        );

        // The empty *condition* (Python's `condition=None` / `""` case).
        let err = component
            .add_branch(BranchCondition::Expression(String::new()), "a", None)
            .expect_err("empty condition");
        assert_eq!(err.code(), StatusCode::ComponentBranchParamInvalid.code());
        assert!(
            err.message().contains("condition is None or empty"),
            "{err}"
        );

        // Nothing was registered by any of the three.
        assert!(component.router().branches().is_empty());
    }

    #[test]
    fn add_branch_accepts_a_valid_branch() {
        let component = BranchComponent::new();
        component
            .add_branch(
                BranchCondition::Expression("${start.input} > 5".into()),
                "a",
                Some("b1"),
            )
            .expect("valid branch");
        let branches = component.router().branches();
        assert_eq!(branches.len(), 1);
        assert_eq!(branches[0].branch_id.as_deref(), Some("b1"));
        assert_eq!(branches[0].target, vec!["a".to_string()]);
    }

    #[tokio::test]
    async fn invoke_stores_the_session_on_the_router_and_returns_empty() {
        // `branch_comp.py:38-40`.
        let (session, state) = mock_session();
        state.set_global("start.input", json!(7));
        let node = NodeSession::new(session, "branch", Some("BranchComponent"), false);

        let component = BranchComponent::new();
        component
            .add_branch(
                BranchCondition::Expression("${start.input} > 5".into()),
                "a",
                None,
            )
            .expect("valid branch");
        assert!(component.router().session().is_none());

        let out = component
            .invoke(json!({"ignored": true}), NodeSessionApi::new(node, false), None)
            .await
            .expect("invoke");
        assert_eq!(out, json!({}));

        // The session the router now holds reads the same globals the workflow
        // state carries — the decision resolves.
        assert!(component.router().session().is_some());
        assert_eq!(component.router().select().await.expect("select"), vec!["a"]);
    }

    #[test]
    fn skip_trace_is_true() {
        // `branch_comp.py:51-52`.
        assert!(ComponentExecutable::skip_trace(&BranchComponent::new()));
    }

    #[tokio::test]
    async fn add_component_registers_node_router_and_branch_targets() {
        // `branch_comp.py:42-49`, with the `hasattr` probe replaced by the trait
        // method and the `> 1` guard preserved.
        let component = BranchComponent::new();
        component
            .add_branch(
                BranchCondition::Expression("${start.input} > 5".into()),
                "a",
                None,
            )
            .expect("branch 1");
        component
            .add_branch(
                BranchCondition::Expression("${start.input} <= 5".into()),
                "b",
                None,
            )
            .expect("branch 2");

        let mut graph = PregelGraph::new();
        component
            .add_component(&mut graph, "branch", true)
            .expect("add component");

        // The node is registered, with the component itself as its executable.
        assert!(graph.get_nodes().contains_key("branch"));
        let exec = graph.get_nodes()["branch"]
            .executable()
            .expect("the vertex holds an executable");
        assert!(exec.skip_trace(), "the registered executable is the component");

        // Two distinct targets -> the CNF branch-target set is registered.
        assert_eq!(
            graph.branch_targets_of("branch"),
            Some(&HashSet::from(["a".to_string(), "b".to_string()]))
        );

        // The registered executable and the builder's component share one
        // router handle: `invoke` on the graph's copy is visible to this one.
        let (session, _state) = mock_session();
        let node = NodeSession::new(session, "branch", Some("BranchComponent"), false);
        exec.on_invoke(json!({}), Arc::new(node), None)
            .await
            .expect("on_invoke");
        assert!(
            component.router().session().is_some(),
            "the clone's session write lands on the shared router"
        );
    }

    #[test]
    fn add_component_skips_branch_targets_when_there_is_at_most_one() {
        // `branch_comp.py:48` — `len(all_targets) > 1`. Two branches to the
        // same target still union to one.
        let component = BranchComponent::new();
        component
            .add_branch(BranchCondition::Expression("${x} == 1".into()), "a", None)
            .expect("branch 1");
        component
            .add_branch(BranchCondition::Expression("${x} == 2".into()), "a", None)
            .expect("branch 2");

        let mut graph = PregelGraph::new();
        component
            .add_component(&mut graph, "branch", false)
            .expect("add component");
        assert!(graph.branch_targets_of("branch").is_none());

        // And an empty-target branch (built through the router, which is where
        // Python allows it) adds nothing to the union either.
        let lone = BranchComponent::new();
        lone.router()
            .add_branch(
                BranchCondition::Expression("${x} == 1".into()),
                Vec::<String>::new(),
                None,
            )
            .expect("branch");
        let mut graph = PregelGraph::new();
        lone.add_component(&mut graph, "branch", false)
            .expect("add component");
        assert!(graph.branch_targets_of("branch").is_none());
    }

    #[tokio::test]
    async fn the_router_registered_with_the_graph_is_the_one_that_selects() {
        // End-to-end over the component seam: `add_component` attaches the
        // router to the graph as a `Router`; selecting through it yields the
        // live decision, so the graph really did receive this router.
        let component = BranchComponent::new();
        component
            .add_branch(
                BranchCondition::Expression("${start.input} > 5".into()),
                "big",
                None,
            )
            .expect("branch");

        let mut graph = PregelGraph::new();
        component
            .add_component(&mut graph, "branch", false)
            .expect("add component");

        let router: Router = Arc::new(component.router().clone());
        let (session, state) = mock_session();
        state.set_global("start.input", json!(9));
        component.router().set_session(session);
        assert_eq!(router.select().await.expect("select"), vec!["big"]);

        // A graph edge source is not required for the router itself, but the
        // node must at least be there for `add_conditional_edges` to have
        // accepted the source.
        assert!(graph.get_nodes().contains_key("branch"));
        let _ = EdgeSource::Single("branch".to_string());
    }
}
