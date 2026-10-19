//! Start component — Rust port of
//! `openjiuwen/core/workflow/components/flow/start_comp.py` (v0.1.19, 14 lines).
//!
//! [`Start`] is the workflow's entry node. Python's whole body is
//! `async def invoke(self, inputs, session, context): return inputs`
//! (`start_comp.py:14`) — the inputs schema declared on `set_start_comp` has
//! already been resolved into `inputs` by the vertex, so the node only has to
//! hand them on. `Start` overrides no probe (`skip_trace` / `component_type`
//! stay at the [`ComponentExecutable`] defaults), exactly like upstream.
//!
//! # Divergences from Python
//!
//! - Python's `__init__` only calls `super().__init__()` (`start_comp.py:11-12`)
//!   and `ComponentExecutable.__init__` is object-init; the Rust unit struct
//!   has no `new` to write (use [`Start`] itself,
//!   [`Default`] is derived for struct-literal contexts).

use std::sync::Arc;

use async_trait::async_trait;
use serde_json::Value;

use crate::common::exception::BaseError;
use crate::graph::executable::Executable;
use crate::session::node_session_api::NodeSessionApi;
use crate::workflow::components::component::{ComponentComposable, ComponentExecutable, WorkflowComponent};

/// Python `Start` (`start_comp.py:10`) — the pass-through entry node.
#[derive(Clone, Copy, Debug, Default)]
pub struct Start;

#[async_trait]
impl ComponentExecutable for Start {
    /// Python `invoke` (`start_comp.py:14`): hand the resolved inputs straight
    /// back out as the node's output.
    async fn invoke(
        &self,
        inputs: Value,
        _session: NodeSessionApi,
        _ctx: Option<&Value>,
    ) -> Result<Value, BaseError> {
        Ok(inputs)
    }
}

impl ComponentComposable for Start {
    /// `to_executable` — `Start` is its own executable, so this is the
    /// `Arc::new(self.clone())` shape (see [`ComponentComposable`]'s docs).
    fn to_executable(&self) -> Arc<dyn Executable> {
        Arc::new(*self)
    }
}

impl WorkflowComponent for Start {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::internal::NodeSession;
    use crate::workflow::components::condition::testing::mock_session;

    /// A `NodeSessionApi` over the shared test double — what the `on_*` hooks
    /// build from the engine's `Arc<dyn BaseSession>`.
    fn node_api() -> NodeSessionApi {
        let (session, _state) = mock_session();
        NodeSessionApi::new(NodeSession::new(session, "start", Some("Start"), false), false)
    }

    #[tokio::test]
    async fn start_invoke_is_a_passthrough() {
        // start_comp.py:14 — `return inputs`, whatever they are.
        let start = Start;
        let inputs = serde_json::json!({"input": "aaa", "n": 1});
        let out = start
            .invoke(inputs.clone(), node_api(), None)
            .await
            .expect("invoke");
        assert_eq!(out, inputs);

        // The empty case is not special-cased either.
        let out = start
            .invoke(serde_json::json!({}), node_api(), None)
            .await
            .expect("invoke");
        assert_eq!(out, serde_json::json!({}));
    }

    #[tokio::test]
    async fn start_executable_forwards_through_the_blanket_executable_impl() {
        // `to_executable` -> the component itself; the engine then reaches the
        // ability through the blanket `Executable` impl (component.rs:323).
        let exec = Start.to_executable();
        let (session, _state) = mock_session();
        let node: Arc<dyn crate::session::internal::BaseSession> =
            Arc::new(NodeSession::new(session, "start", Some("Start"), false));
        let out = exec
            .on_invoke(serde_json::json!({"a": 1}), node, None)
            .await
            .expect("on_invoke");
        assert_eq!(out, serde_json::json!({"a": 1}));
    }

    #[test]
    fn start_keeps_the_default_probes() {
        // Python's `Start` overrides no probe (start_comp.py has no
        // `skip_trace` / `component_type`).
        assert!(!ComponentExecutable::skip_trace(&Start));
        assert!(!ComponentExecutable::graph_invoker(&Start));
        assert_eq!(ComponentExecutable::component_type(&Start), "");
    }
}
