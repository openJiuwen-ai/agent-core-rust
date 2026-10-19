//! Pregel node-task execution pool.
//!
//! Ported from Python `openjiuwen.core.graph.pregel.task` (v0.1.19):
//! `TaskExecutorPool` + `NodeTask`.
//!
//! ## Python → Rust mapping
//!
//! | Python | Rust | Note |
//! |---|---|---|
//! | `running_tasks: Dict[asyncio.Task, PregelNode]` | `HashMap<String, JoinHandle>` | `JoinHandle` is not `Hash/Eq`; node names are unique within a super-step (active nodes come from the ready set), so the name is a safe key |
//! | `asyncio.wait(FIRST_EXCEPTION)` | drain loop over `FuturesUnordered` | first real error triggers cancellation; draining continues (cancelled tasks end `Err(GraphError::Cancelled)`) |
//! | `GraphInterrupt` **returned** by `NodeTask.run` | `Ok(NodeOutcome::Interrupted)` | an interrupt does **not** cancel siblings (Python: `wait` only wakes on a raised exception; a returned interrupt completes normally) |
//! | exception → `PendingNode.exception=[exc]` | [`PendingError`] (pure data) | `kind` = StatusCode name for `GraphError::Execution`, else `""` |
//!
//! ## Cancellation model (D4)
//!
//! Python cancels sibling tasks with `Task.cancel()`; `CancelledError` is
//! raised at the next await point and **catchable** by the node. Rust instead
//! arms a [`CancellationToken`]: [`NodeTask`] wraps the node body (function +
//! router dispatch + event emission) in a `select!` against the token, so a
//! cancel drops the body future and the task ends `Err(GraphError::Cancelled)`
//! — recorded by `wait_all` as `__error__` (Python commits
//! `CancelledError` the same way, cf. `test_pool_runtime_exception`).
//!
//! A node therefore cannot "catch" its own cancellation the way Python's
//! `fn_a2_slow` does; the recorded failure replaces it. Finer-grained
//! cooperation (checking the token inside a long node) lands with Vertex,
//! which receives the token through the execution surface.

use std::collections::HashMap;
use std::sync::Arc;

use async_trait::async_trait;
use futures::stream::{FuturesUnordered, StreamExt};
use indexmap::IndexMap;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use super::base::{NodeCtx, NodeFn, NodeOutcome, PregelNode};
use super::config::PregelConfig;
use super::constants::{NS_SEPARATOR, TASK_STATUS_ERROR, TASK_STATUS_INTERRUPT};
use super::message::Message;
use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::graph::error::{GraphError, Interrupt};
use crate::graph::hooks::{self, events, EventPayload};
use crate::graph::store::base::{PendingError, PendingNode};

// ---- TaskExecutorPool ----

/// Runs one super-step's node tasks (Python `TaskExecutorPool`).
///
/// Python's `succeed_messages` / `failed` are public attributes the engine
/// drains after `wait_all`; the same fields are `pub` here for that consumer.
pub struct TaskExecutorPool {
    config: PregelConfig,
    pub succeed_messages: Vec<Message>,
    /// Python `failed: Dict[str, PendingNode]` — first failure per node wins
    /// (`commit_failure` inserts only when absent).
    pub failed: IndexMap<String, PendingNode>,
    running_tasks: HashMap<String, JoinHandle<Result<NodeOutcome, GraphError>>>,
    cancel: CancellationToken,
}

impl TaskExecutorPool {
    pub fn new(config: PregelConfig) -> Self {
        Self {
            config,
            succeed_messages: Vec::new(),
            failed: IndexMap::new(),
            running_tasks: HashMap::new(),
            cancel: CancellationToken::new(),
        }
    }

    /// Spawn a node's execution task (Python `submit(node, version)`).
    pub fn submit(&mut self, node: Arc<PregelNode>, version: i64) {
        let name = node.name.clone();
        let token = self.cancel.clone();
        let config = self.config.clone();
        let handle =
            tokio::spawn(async move { NodeTask::new(node, config, version, token).run().await });
        self.running_tasks.insert(name, handle);
    }

    /// Record a failed node — first failure per name wins
    /// (Python `_commit_failure`).
    fn commit_failure(&mut self, name: &str, status: &str, error: PendingError) {
        if !self.failed.contains_key(name) {
            self.failed.insert(
                name.to_string(),
                PendingNode {
                    node_name: name.to_string(),
                    status: status.to_string(),
                    exception: vec![error],
                },
            );
        }
    }

    /// Wait for every task, with Python `wait_all`'s FIRST_EXCEPTION semantics.
    ///
    /// Walks the tasks in completion order:
    /// - success → collect routed messages;
    /// - interrupt → commit `__interrupt__`, remember the first, **no cancel**
    ///   (siblings keep running, Python parity);
    /// - real error → commit `__error__`, remember the first, arm the cancel
    ///   token (Python cancels the pending set);
    /// - cancelled / panicked task → commit `__error__` (Python commits
    ///   `CancelledError`); a cancellation never becomes `first_err`.
    ///
    /// Priority on return: real error > interrupt (Python parity).
    pub async fn wait_all(&mut self) -> Result<(), GraphError> {
        if self.running_tasks.is_empty() {
            return Ok(());
        }

        let mut first_err: Option<GraphError> = None;
        let mut interrupt: Option<Vec<Interrupt>> = None;

        let mut inflight: FuturesUnordered<_> = self
            .running_tasks
            .drain()
            .map(|(name, handle)| async move { (name, handle.await) })
            .collect();

        while let Some((name, joined)) = inflight.next().await {
            match joined {
                Ok(Ok(NodeOutcome::Messages(msgs))) => self.succeed_messages.extend(msgs),
                Ok(Ok(NodeOutcome::Interrupted(v))) => {
                    self.commit_failure(
                        &name,
                        TASK_STATUS_INTERRUPT,
                        PendingError {
                            kind: String::new(),
                            message: GraphError::Interrupt(v.clone()).to_string(),
                        },
                    );
                    if interrupt.is_none() {
                        interrupt = Some(v);
                    }
                }
                Ok(Err(GraphError::Cancelled)) => {
                    // Cancelled via the pool's token: Python records
                    // `asyncio.CancelledError` as `__error__`, but a
                    // cancellation is not the error wait_all re-raises.
                    self.commit_failure(
                        &name,
                        TASK_STATUS_ERROR,
                        PendingError {
                            kind: String::new(),
                            message: "task cancelled".to_string(),
                        },
                    );
                }
                Ok(Err(e)) => {
                    let kind = match &e {
                        GraphError::Execution(be) => be.status().name().to_string(),
                        _ => String::new(),
                    };
                    self.commit_failure(
                        &name,
                        TASK_STATUS_ERROR,
                        PendingError {
                            kind,
                            message: e.to_string(),
                        },
                    );
                    if first_err.is_none() {
                        first_err = Some(e);
                        self.cancel.cancel();
                    }
                }
                Err(join_err) => {
                    // A panicked task is Python's raw (non-typed) exception:
                    // wrap it at this boundary, mirroring run_step's
                    // PREGEL_GRAPH_SUPER_STEP_EXECUTION_ERROR wrap.
                    self.commit_failure(
                        &name,
                        TASK_STATUS_ERROR,
                        PendingError {
                            kind: String::new(),
                            message: format!("task panicked: {join_err}"),
                        },
                    );
                    if first_err.is_none() {
                        first_err = Some(GraphError::Execution(build_error(
                            StatusCode::PregelGraphSuperStepExecutionError,
                            format!("node task failed: {join_err}"),
                        )));
                        self.cancel.cancel();
                    }
                }
            }
        }

        if let Some(e) = first_err {
            return Err(e);
        }
        if let Some(v) = interrupt {
            return Err(GraphError::Interrupt(v));
        }
        Ok(())
    }

    /// Reset between super-steps (Python `clear`).
    ///
    /// Also re-arms the cancel token: unlike asyncio tasks (one-shot), a
    /// cancelled [`CancellationToken`] stays cancelled, so a pooled reuse
    /// would insta-cancel the next super-step's tasks.
    pub fn clear(&mut self) {
        self.succeed_messages.clear();
        self.failed.clear();
        self.running_tasks.clear();
        self.cancel = CancellationToken::new();
    }

    /// Cancel everything still running and record each task as
    /// `__error__` (Python `cancel_all`).
    ///
    /// Results of tasks that already succeeded are dropped, matching Python
    /// (it commits every remaining task as `CancelledError` regardless).
    pub async fn cancel_all(&mut self) {
        self.cancel.cancel();
        // Drain into an owned vec first: the Drain iterator borrows
        // `self.running_tasks`, which would clash with `commit_failure`'s
        // `&mut self` inside the loop.
        let drained: Vec<_> = self.running_tasks.drain().collect();
        for (name, handle) in drained {
            let _ = handle.await;
            self.commit_failure(
                &name,
                TASK_STATUS_ERROR,
                PendingError {
                    kind: String::new(),
                    message: "task cancelled".to_string(),
                },
            );
        }
    }
}

// ---- NodeTask ----

/// One node's execution within a super-step (Python `NodeTask`).
pub struct NodeTask {
    node: Arc<PregelNode>,
    config: PregelConfig,
    version: i64,
    cancel: CancellationToken,
}

impl NodeTask {
    pub fn new(
        node: Arc<PregelNode>,
        config: PregelConfig,
        version: i64,
        cancel: CancellationToken,
    ) -> Self {
        Self {
            node,
            config,
            version,
            cancel,
        }
    }

    /// Execute the node and route its output (Python `NodeTask.run`).
    ///
    /// Success yields the routed messages; an interrupt from the node body is
    /// normalized into `Ok(NodeOutcome::Interrupted)` (Python catches
    /// `GraphInterrupt` and returns it); any other error propagates and
    /// cancels the pool's siblings via `wait_all`.
    pub async fn run(self) -> Result<NodeOutcome, GraphError> {
        // 1. Node config: create_inner_config, then descend the namespace —
        //    `f"{parent_ns}:{node_name}:{version}"` (Python task.py:143-146).
        //    The version is this node's execution count (starts at 1), so a
        //    retried node runs under a fresh namespace.
        let mut inner = self.config.clone().create_inner();
        if let Some(parent_ns) = inner.parent_ns.clone() {
            if !parent_ns.is_empty() {
                let new_full_ns = format!(
                    "{parent_ns}{NS_SEPARATOR}{}{NS_SEPARATOR}{}",
                    self.node.name, self.version
                );
                inner.ns = Some(new_full_ns.clone());
                inner.parent_ns = Some(new_full_ns);
            }
        }

        let node = self.node.clone();
        let token = self.cancel.clone();

        // 2. Node body under cancellation: function call, router dispatch and
        //    event emission all sit inside the Python try-block, so a cancel
        //    may strike any of them — drop the body wholesale on cancel.
        let body = async {
            let ctx = NodeCtx {
                config: &inner,
                node_name: &node.name,
                version: self.version,
            };
            node.func.call(ctx).await?;

            let mut msgs: Vec<Message> = Vec::new();
            for router in &node.routers {
                let dispatched: Vec<Message> = router.dispatch(&node.name).await?;
                msgs.extend(dispatched);
            }

            // Python task.py:162-168 — one EDGE_TRAVERSED per routed message,
            // graph_id taken from the (unrewritten) task config.
            if !msgs.is_empty() {
                let graph_id = self.config.ns.clone().unwrap_or_default();
                for msg in &msgs {
                    let mut payload = EventPayload::new();
                    payload.insert(
                        "source_node".to_string(),
                        serde_json::Value::String(msg.sender().to_string()),
                    );
                    payload.insert(
                        "target_node".to_string(),
                        serde_json::Value::String(msg.target().to_string()),
                    );
                    payload.insert(
                        "graph_id".to_string(),
                        serde_json::Value::String(graph_id.clone()),
                    );
                    hooks::emit(events::EDGE_TRAVERSED, payload).await;
                }
            }
            Ok(msgs)
        };

        let routed = tokio::select! {
            _ = token.cancelled() => Err(GraphError::Cancelled),
            r = body => r,
        };

        match routed {
            Ok(msgs) => Ok(NodeOutcome::Messages(msgs)),
            // Python task.py:172-174 — cast the interrupt exception into a
            // return value so siblings are not cancelled.
            Err(GraphError::Interrupt(v)) => Ok(NodeOutcome::Interrupted(v)),
            Err(e) => Err(e),
        }
    }
}

/// Adapter from a synchronous closure to [`NodeFn`] (test helper; production
/// nodes implement [`NodeFn`] directly).
pub struct SyncNodeFn<F>(pub F)
where
    F: Fn(&NodeCtx<'_>) -> Result<(), GraphError> + Send + Sync;

#[async_trait]
impl<F> NodeFn for SyncNodeFn<F>
where
    F: Fn(&NodeCtx<'_>) -> Result<(), GraphError> + Send + Sync,
{
    async fn call(&self, ctx: NodeCtx<'_>) -> Result<(), GraphError> {
        (self.0)(&ctx)
    }
}

/// Keep the import surface honest for external users of the error type.
#[allow(unused)]
fn _assert_error_surface(_: BaseError) {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::error::Interrupt as InterruptValue;
    use serde_json::json;
    use std::time::Duration;

    // ---- fixtures (Python test_task.py node functions) ----

    /// `task_a_slow` — sleeps, then passes (config ns asserted, Python parity).
    struct SlowNode {
        ms: u64,
    }

    #[async_trait]
    impl NodeFn for SlowNode {
        async fn call(&self, ctx: NodeCtx<'_>) -> Result<(), GraphError> {
            tokio::time::sleep(Duration::from_millis(self.ms)).await;
            assert_eq!(ctx.config.ns.as_deref(), Some("root:A:1"));
            Ok(())
        }
    }

    /// `task_b_value_error` — sleeps, then fails like Python's raw ValueError.
    struct ValueErrorNode {
        ms: u64,
    }

    #[async_trait]
    impl NodeFn for ValueErrorNode {
        async fn call(&self, ctx: NodeCtx<'_>) -> Result<(), GraphError> {
            tokio::time::sleep(Duration::from_millis(self.ms)).await;
            assert_eq!(ctx.config.ns.as_deref(), Some("root:B:1"));
            Err(GraphError::Execution(build_error(
                StatusCode::Error,
                "Simulated Runtime Error in B",
            )))
        }
    }

    /// `task_b_interrupt` — sleeps, then raises GraphInterrupt.
    struct InterruptNode {
        ms: u64,
    }

    #[async_trait]
    impl NodeFn for InterruptNode {
        async fn call(&self, ctx: NodeCtx<'_>) -> Result<(), GraphError> {
            tokio::time::sleep(Duration::from_millis(self.ms)).await;
            assert_eq!(ctx.config.ns.as_deref(), Some("root:B:1"));
            Err(GraphError::Interrupt(vec![InterruptValue::new(json!(
                "B_Interrupt"
            ))]))
        }
    }

    /// `task_c_fast` — instant success.
    struct FastNode;

    #[async_trait]
    impl NodeFn for FastNode {
        async fn call(&self, ctx: NodeCtx<'_>) -> Result<(), GraphError> {
            assert_eq!(ctx.config.ns.as_deref(), Some("root:C:1"));
            Ok(())
        }
    }

    fn pool_config() -> PregelConfig {
        // Python: {'ns': 'root', 'session_id': ..., PARENT_NS: NS}
        PregelConfig {
            ns: Some("root".into()),
            session_id: Some("test_conv".into()),
            parent_ns: Some("root".into()),
            ..Default::default()
        }
    }

    // ---- Python test_task.py::test_pool_runtime_exception ----

    #[tokio::test]
    async fn pool_runtime_exception() {
        // B fails first -> A cancelled, C succeeds.
        let pool_cfg = pool_config();
        let mut pool = TaskExecutorPool::new(pool_cfg);

        pool.submit(
            Arc::new(PregelNode::new(
                "A",
                Arc::new(SlowNode { ms: 400 }),
                vec![Arc::new(super::super::router::StaticRouter::new(vec![
                    "Target_A".into(),
                ]))],
            )),
            1,
        );
        pool.submit(
            Arc::new(PregelNode::new(
                "B",
                Arc::new(ValueErrorNode { ms: 100 }),
                vec![Arc::new(super::super::router::StaticRouter::new(vec![
                    "Target_B".into(),
                ]))],
            )),
            1,
        );
        pool.submit(
            Arc::new(PregelNode::new(
                "C",
                Arc::new(FastNode),
                vec![Arc::new(super::super::router::StaticRouter::new(vec![
                    "Target_C".into(),
                ]))],
            )),
            1,
        );

        let result = pool.wait_all().await;
        let err = result.expect_err("B's runtime error must propagate");
        match &err {
            GraphError::Execution(be) => {
                assert!(be.message().contains("Simulated Runtime Error in B"));
            }
            other => panic!("expected Execution error, got {other:?}"),
        }

        // 1. B failed, recorded as __error__
        let b = pool.failed.get("B").expect("B in failed");
        assert_eq!(b.status, TASK_STATUS_ERROR);
        assert!(b.exception[0].message.contains("Simulated Runtime Error in B"));

        // 2. A cancelled, recorded as __error__ (Python CancelledError)
        let a = pool.failed.get("A").expect("A in failed");
        assert_eq!(a.status, TASK_STATUS_ERROR);
        assert_eq!(a.exception[0].message, "task cancelled");

        // 3. C succeeded, its routed message collected
        assert!(!pool.failed.contains_key("C"));
        assert_eq!(pool.succeed_messages.len(), 1);
        assert_eq!(pool.succeed_messages[0].sender(), "C");
        assert_eq!(pool.succeed_messages[0].target(), "Target_C");
    }

    // ---- Python test_task.py::test_pool_interrupt_exception ----

    #[tokio::test]
    async fn pool_interrupt_exception() {
        // B interrupts (a *returned* interrupt) -> siblings are NOT cancelled.
        let pool_cfg = pool_config();
        let mut pool = TaskExecutorPool::new(pool_cfg);

        pool.submit(
            Arc::new(PregelNode::new(
                "A",
                Arc::new(SlowNode { ms: 200 }),
                vec![Arc::new(super::super::router::StaticRouter::new(vec![
                    "Target_A".into(),
                ]))],
            )),
            1,
        );
        pool.submit(
            Arc::new(PregelNode::new(
                "B",
                Arc::new(InterruptNode { ms: 50 }),
                vec![Arc::new(super::super::router::StaticRouter::new(vec![
                    "Target_B".into(),
                ]))],
            )),
            1,
        );
        pool.submit(
            Arc::new(PregelNode::new(
                "C",
                Arc::new(FastNode),
                vec![Arc::new(super::super::router::StaticRouter::new(vec![
                    "Target_C".into(),
                ]))],
            )),
            1,
        );

        let result = pool.wait_all().await;
        match result {
            Err(GraphError::Interrupt(vs)) => {
                assert_eq!(vs.len(), 1);
                assert_eq!(vs[0].value(), &json!("B_Interrupt"));
            }
            other => panic!("expected Interrupt error, got {other:?}"),
        }

        // 1. B interrupted, recorded as __interrupt__
        let b = pool.failed.get("B").expect("B in failed");
        assert_eq!(b.status, TASK_STATUS_INTERRUPT);

        // 2. A and C both completed — no cancellation on interrupt
        assert!(!pool.failed.contains_key("A"));
        assert!(!pool.failed.contains_key("C"));
        assert_eq!(pool.succeed_messages.len(), 2);
        let senders: Vec<&str> = pool
            .succeed_messages
            .iter()
            .map(|m| m.sender())
            .collect();
        assert_eq!(senders.len(), 2);
        assert!(senders.contains(&"A") && senders.contains(&"C"));
    }

    // ---- extra pool semantics ----

    #[tokio::test]
    async fn clear_rearms_cancel_token() {
        // After a cancelled wait_all, clear() must let the pool run again —
        // a CancellationToken stays cancelled, so it is swapped for a fresh one.
        let mut pool = TaskExecutorPool::new(pool_config());
        pool.submit(
            Arc::new(PregelNode::new(
                "A",
                Arc::new(SlowNode { ms: 500 }),
                vec![],
            )),
            1,
        );
        pool.cancel_all().await;
        assert!(pool.failed.contains_key("A"));

        pool.clear();
        assert!(pool.failed.is_empty());
        pool.submit(
            Arc::new(PregelNode::new(
                "C",
                Arc::new(FastNode),
                vec![Arc::new(super::super::router::StaticRouter::new(vec![
                    "Target_C".into(),
                ]))],
            )),
            1,
        );
        pool.wait_all().await.expect("pool usable after clear");
        assert_eq!(pool.succeed_messages.len(), 1);
    }

    #[tokio::test]
    async fn first_failure_wins_per_node() {
        // commit_failure only records the first failure of a node
        // (Python `if name not in self.failed`).
        let mut pool = TaskExecutorPool::new(pool_config());
        pool.commit_failure(
            "X",
            TASK_STATUS_ERROR,
            PendingError {
                kind: String::new(),
                message: "first".into(),
            },
        );
        pool.commit_failure(
            "X",
            TASK_STATUS_INTERRUPT,
            PendingError {
                kind: String::new(),
                message: "second".into(),
            },
        );
        let x = pool.failed.get("X").expect("X");
        assert_eq!(x.status, TASK_STATUS_ERROR);
        assert_eq!(x.exception[0].message, "first");
    }
}
