//! Callback component — a workflow node whose body is supplied by the host.
//!
//! **Rust-only file: Python has no counterpart.** Python's components are
//! Python objects, so its FFI layers (`agent-core`'s C/C++/Java bindings) can
//! hand a host-side callable straight to `add_workflow_comp`. Rust cannot: the
//! node contract ([`ComponentExecutable`] / [`ComponentComposable`], and the
//! [`Executable`] surface they blanket-impl) names types that are
//! crate-private by design — `NodeSessionApi`, `Arc<dyn BaseSession>`,
//! `GraphStream` — so **no crate outside `openjiuwen-core` can implement a
//! component**. Before this file the external FFI layers therefore could not
//! register *any* node with the real engine and had to run their graphs on a
//! private executor (see `crates/openjiuwen-capi/src/workflow.rs`'s
//! pre-C38.2 comment: "the actual workflow execution engine is not part of the
//! Rust core yet").
//!
//! [`CallbackComponent`] is that seam: it is the one concrete component whose
//! body is opaque to core, so a host binding only has to implement
//! [`WorkflowNodeBody`] — a one-method trait over two public types
//! ([`Value`] and [`BaseError`]) — and wrap it. Nothing else about the node
//! contract becomes public.
//!
//! # Contract
//!
//! The body sees exactly what a host node can act on: the node's resolved
//! `inputs` (the upstream value after the engine's schema projection and the
//! `{"input": …, "_config": …}` decoration the caller chose to apply) and
//! nothing else — no session, no context. That is deliberate: handing the
//! session over would re-open the public-surface problem this file closes. A
//! host that needs per-node side channels (the capi's per-node event stream,
//! its node-output bookkeeping) closes over them in its own `WorkflowNodeBody`
//! implementation.
//!
//! # Divergences from Python
//!
//! - **No Python counterpart**: this is a Rust-only seam, not a port. The
//!   upstream file list for `workflow/components/` has no such module; TSV has
//!   no row for it (the table is keyed on a Python source file).
//! - **The body is invoked as the *only* ability** — [`ComponentExecutable`]'s
//!   `invoke` — so a `CallbackComponent` node always registers with the
//!   `INVOKE` ability (the engine's ability auto-completion adds exactly that;
//!   see [`crate::workflow::engine::auto_complete_abilities`]). `stream` /
//!   `collect` / `transform` keep the trait's "not implemented" defaults,
//!   which is the same shape as [`Start`](crate::workflow::Start) and
//!   [`End`](crate::workflow::End) for the abilities they do not use.
//! - **`Clone` shares the body** (`Arc`), so `to_executable` is the
//!   `Arc::new(self.clone())` shape the self-executable components use —
//!   the engine may hold several handles to the same node body, and they must
//!   be the same body.

use std::sync::Arc;

use async_trait::async_trait;
use serde_json::Value;

use crate::common::exception::BaseError;
use crate::graph::executable::Executable;
use crate::session::node_session_api::NodeSessionApi;
use crate::workflow::components::component::{
    ComponentComposable, ComponentExecutable, WorkflowComponent,
};

/// The body of a [`CallbackComponent`] — the one method a host binding
/// implements to put its own node on the engine.
///
/// # Contract
///
/// `run` receives the node's resolved inputs and returns the node's output.
/// The engine treats the returned [`Value`] exactly as it treats a native
/// component's `invoke` result: it is the payload committed to the node's
/// state, the input of the node's successors, and (for the end node) the run's
/// result.
///
/// # Errors
///
/// Any [`BaseError`] aborts the run. The engine wraps it the same way it wraps
/// a native component's failure, so a host error surfaces as an ordinary node
/// failure — not as a panic.
#[async_trait]
pub trait WorkflowNodeBody: Send + Sync {
    /// Run the node body over `inputs`.
    async fn run(&self, inputs: Value) -> Result<Value, BaseError>;
}

/// A workflow node backed by a host [`WorkflowNodeBody`].
///
/// See the module docs for why this type exists and what it deliberately does
/// not expose.
#[derive(Clone)]
pub struct CallbackComponent {
    body: Arc<dyn WorkflowNodeBody>,
}

impl CallbackComponent {
    /// Wrap `body` as a workflow node.
    pub fn new(body: Arc<dyn WorkflowNodeBody>) -> Self {
        Self { body }
    }

    /// The wrapped body (a shared handle — cloning it does not clone the
    /// body's state).
    pub fn body(&self) -> &Arc<dyn WorkflowNodeBody> {
        &self.body
    }
}

impl std::fmt::Debug for CallbackComponent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CallbackComponent").finish_non_exhaustive()
    }
}

#[async_trait]
impl ComponentExecutable for CallbackComponent {
    /// The node's only ability: hand `inputs` to the host body.
    ///
    /// The session and context a native component would read are not forwarded
    /// (see the module docs); `run` gets `inputs` alone.
    async fn invoke(
        &self,
        inputs: Value,
        _session: NodeSessionApi,
        _ctx: Option<&Value>,
    ) -> Result<Value, BaseError> {
        self.body.run(inputs).await
    }
}

impl ComponentComposable for CallbackComponent {
    /// `to_executable` — `CallbackComponent` is its own executable (the
    /// `Arc::new(self.clone())` shape; the clone shares the body).
    fn to_executable(&self) -> Arc<dyn Executable> {
        Arc::new(self.clone())
    }
}

impl WorkflowComponent for CallbackComponent {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::EdgeSource;
    use crate::session::internal::{BaseSession, NodeSession, WorkflowSession};
    use crate::workflow::components::condition::testing::mock_session;
    use crate::workflow::components::flow::Start;
    use crate::workflow::engine::AddWorkflowCompArgs;
    use crate::workflow::{Workflow, WorkflowCard, WorkflowExecutionState};

    /// A body that records every input it saw and returns a fixed output.
    struct RecordingBody {
        seen: std::sync::Mutex<Vec<Value>>,
        output: Value,
    }

    #[async_trait]
    impl WorkflowNodeBody for RecordingBody {
        async fn run(&self, inputs: Value) -> Result<Value, BaseError> {
            self.seen.lock().expect("seen").push(inputs);
            Ok(self.output.clone())
        }
    }

    /// A body that fails — the error must travel out of `invoke` unwrapped by
    /// this layer.
    struct FailingBody;

    #[async_trait]
    impl WorkflowNodeBody for FailingBody {
        async fn run(&self, _inputs: Value) -> Result<Value, BaseError> {
            Err(crate::common::exception::build_error(
                crate::common::exception::StatusCode::Error,
                "body failed",
            ))
        }
    }

    fn node_api() -> NodeSessionApi {
        let (session, _state) = mock_session();
        NodeSessionApi::new(
            NodeSession::new(session, "cb", Some("Callback"), false),
            false,
        )
    }

    #[tokio::test]
    async fn invoke_forwards_inputs_to_the_body_and_returns_its_output() {
        let body = Arc::new(RecordingBody {
            seen: std::sync::Mutex::new(Vec::new()),
            output: serde_json::json!({"done": true}),
        });
        let component = CallbackComponent::new(body.clone());
        let out = component
            .invoke(serde_json::json!({"n": 1}), node_api(), None)
            .await
            .expect("invoke");
        assert_eq!(out, serde_json::json!({"done": true}));
        assert_eq!(body.seen.lock().expect("seen").len(), 1);
        assert_eq!(
            body.seen.lock().expect("seen")[0],
            serde_json::json!({"n": 1})
        );
    }

    #[tokio::test]
    async fn a_failing_body_returns_the_error() {
        let component = CallbackComponent::new(Arc::new(FailingBody));
        let error = component
            .invoke(serde_json::json!({}), node_api(), None)
            .await
            .expect_err("must fail");
        assert!(error.message().contains("body failed"), "{error}");
    }

    /// `to_executable` yields a handle whose invocation reaches the *same*
    /// body — the engine may hold several handles to one node.
    #[tokio::test]
    async fn to_executable_shares_the_body() {
        let body = Arc::new(RecordingBody {
            seen: std::sync::Mutex::new(Vec::new()),
            output: Value::Null,
        });
        let component = CallbackComponent::new(body.clone());
        let executable = component.to_executable();
        let (session, _state) = mock_session();
        let node_session: Arc<dyn crate::session::internal::BaseSession> =
            Arc::new(NodeSession::new(session, "cb", Some("Callback"), false));
        executable
            .on_invoke(serde_json::json!({"k": "v"}), node_session, None)
            .await
            .expect("on_invoke");
        assert_eq!(
            body.seen.lock().expect("seen")[0],
            serde_json::json!({"k": "v"})
        );
    }

    /// The ability surface stays at the trait defaults: only `invoke` is
    /// implemented, so the other three report "not implemented" rather than
    /// silently succeeding.
    #[tokio::test]
    async fn only_invoke_is_implemented() {
        let component = CallbackComponent::new(Arc::new(FailingBody));
        let result =
            ComponentExecutable::stream(&component, serde_json::json!({}), node_api(), None).await;
        let error = match result {
            Err(error) => error,
            Ok(_) => panic!("stream must not be implemented"),
        };
        assert!(error.message().contains("stream"), "{error}");
    }

    /// The seam's whole point: a `CallbackComponent` is an ordinary node on
    /// the **real engine** — it schedules between a native component (`Start`)
    /// and can itself be the workflow's end node, whose output the run carries.
    ///
    /// The schemas are not decoration: on this engine a node with no
    /// `inputs_schema` receives `Null` (`graph/vertex.rs`, `pre_invoke` —
    /// Python `vertex.py:421-432`), and upstream data is read through the
    /// schema's `${comp_id.path}` leaves. A host binding therefore declares
    /// one per node, exactly like the capi's adapters do.
    #[tokio::test]
    async fn runs_on_the_real_engine_next_to_native_components() {
        let body = Arc::new(RecordingBody {
            seen: std::sync::Mutex::new(Vec::new()),
            output: serde_json::json!({"tagged": true}),
        });
        let node = CallbackComponent::new(body.clone());
        let end = CallbackComponent::new(Arc::new(IdentityBody));

        let mut card = WorkflowCard::default();
        card.id = "callback-wf".to_string();
        let mut workflow = Workflow::new(card);
        workflow
            .set_start_comp(
                "start",
                &Start,
                Some(serde_json::json!({"q": "${q}"})),
                None,
                None,
            )
            .expect("start");
        workflow
            .add_workflow_comp(
                "cb",
                &node,
                AddWorkflowCompArgs {
                    inputs_schema: Some(serde_json::json!({"q": "${start.q}"})),
                    ..Default::default()
                },
            )
            .expect("callback node");
        workflow
            .set_end_comp(
                "end",
                &end,
                Some(serde_json::json!({"tagged": "${cb.tagged}"})),
                None,
                None,
                None,
                None,
                None,
            )
            .expect("end");
        workflow
            .add_connection(EdgeSource::Single("start".to_string()), "cb")
            .expect("start->cb");
        workflow
            .add_connection(EdgeSource::Single("cb".to_string()), "end")
            .expect("cb->end");

        let session: Arc<dyn BaseSession> = Arc::new(WorkflowSession::new(
            None,
            None,
            Some("cb-outer"),
            None,
            None,
        ));
        let output = workflow
            .invoke(serde_json::json!({"q": 1}), session, None)
            .await
            .expect("invoke");

        assert_eq!(output.state, WorkflowExecutionState::Completed);
        // The end node's output (the identity body's return) is the run's
        // result.
        assert_eq!(output.result, serde_json::json!({"tagged": true}));
        // The middle body saw the workflow input — through native `Start`,
        // which is a pass-through.
        assert_eq!(
            body.seen.lock().expect("seen")[0],
            serde_json::json!({"q": 1})
        );
    }

    /// A body that returns its inputs unchanged — the host-side spelling of
    /// `Start`, used to prove a callback node can be the end node.
    struct IdentityBody;

    #[async_trait]
    impl WorkflowNodeBody for IdentityBody {
        async fn run(&self, inputs: Value) -> Result<Value, BaseError> {
            Ok(inputs)
        }
    }
}
