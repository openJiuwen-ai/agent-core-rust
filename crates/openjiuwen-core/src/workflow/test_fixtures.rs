//! Shared `#[cfg(test)]` fixtures for the `workflow` module's test suites.
//!
//! Two test modules build on the same `mock_nodes.py` ports — the facade's unit
//! tests (`workflow/workflow.rs`'s `mod tests`) and the Python-parity e2e suite
//! (`workflow/parity_tests.rs`) — so the fixtures live here instead of in either
//! one. Each fixture's own doc names the `mock_nodes.py` line it mirrors.
//!
//! Not `pub`: a `pub(crate)` module reachable only as
//! `crate::workflow::test_fixtures`, declared `#[cfg(test)]` in
//! `workflow/mod.rs`. Fixtures move here as the suites that share them grow;
//! module-private helpers stay next to the tests that use them.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;

use serde_json::{json, Map, Value};

use crate::common::constants::INTERACTION;
use crate::common::exception::{build_error, build_error_with_kv, BaseError, StatusCode};
use std::sync::Mutex;

use crate::graph::executable::{Executable, GraphStream, InputValue};
use crate::graph::graph::EdgeSource;
use crate::session::internal::{BaseSession, WorkflowSession};
use crate::session::node_session_api::NodeSessionApi;
use crate::session::stream::OutputSchema;
use crate::workflow::base::WorkflowCard;
use crate::workflow::components::{ComponentComposable, ComponentExecutable};
use crate::workflow::engine::AddWorkflowCompArgs;
use crate::workflow::workflow::Workflow;

/// The identity pass-through shared by `mock_nodes.py`'s `MockStartNode`,
/// `MockEndNode` and `Node1` — all three override `invoke` with
/// `return inputs`. Their Python bases (`Start`/`End`) arrive with the
/// component library (C31/C32); nothing in these tests needs more than an
/// `[INVOKE]`-ability composable (the same default the engine applies to a
/// spec-less registration).
#[derive(Clone)]
pub(crate) struct IdentityNode;

#[async_trait::async_trait]
impl ComponentExecutable for IdentityNode {
    async fn invoke(
        &self,
        inputs: Value,
        _session: NodeSessionApi,
        _ctx: Option<&Value>,
    ) -> Result<Value, BaseError> {
        Ok(inputs)
    }
}

impl ComponentComposable for IdentityNode {
    fn to_executable(&self) -> Arc<dyn Executable> {
        Arc::new(self.clone())
    }
}
/// Stand-in for Python's carrier `create_workflow_session()`
/// (`session/workflow.py:50`) — the port has no carrier type (module
/// divergences), so a bare [`WorkflowSession`] with a fresh UUID
/// (Python `str(uuid.uuid4())`) carries the only surface the invoke paths
/// read.
pub(crate) fn create_workflow_session() -> Arc<dyn BaseSession> {
    Arc::new(WorkflowSession::new(
        None,
        None,
        Some(&uuid::Uuid::new_v4().to_string()),
        None,
        None,
    ))
}

/// `create_workflow_session(session_id=...)` — the same carrier keyed to a
/// caller-chosen id, which is what makes two consecutive runs share a
/// checkpoint (the in-memory checkpointer's stores are keyed by it).
pub(crate) fn create_workflow_session_with_id(session_id: &str) -> Arc<dyn BaseSession> {
    Arc::new(WorkflowSession::new(
        None,
        None,
        Some(session_id),
        None,
        None,
    ))
}
/// `mock_nodes.py:81` `StreamNode` — emits each of `datas` as a **custom**
/// stream frame and then returns its inputs unchanged.
///
/// Python paces the frames with a 5 ms `asyncio.sleep` so a live consumer
/// can interleave (its own comment notes the pacing is never asserted on,
/// only the chunks and their order). The Rust test collects chunks in the
/// sink inside the same task, so emission order already *is* the delivery
/// order and the sleep would only slow the suite down.
#[derive(Clone)]
pub(crate) struct StreamNode {
    pub(crate) datas: Vec<Value>,
}

#[async_trait::async_trait]
impl ComponentExecutable for StreamNode {
    async fn invoke(
        &self,
        inputs: Value,
        session: NodeSessionApi,
        _ctx: Option<&Value>,
    ) -> Result<Value, BaseError> {
        for data in &self.datas {
            let frame = data.as_object().cloned().unwrap_or_default();
            session.write_custom_stream(frame)?;
        }
        Ok(inputs)
    }
}

impl ComponentComposable for StreamNode {
    fn to_executable(&self) -> Arc<dyn Executable> {
        Arc::new(self.clone())
    }
}
/// `mock_nodes.py:182` `StreamCompNode` — batch in, **stream out**: for
/// each `i` in `1..=2` it yields `{"value": i * inputs["value"]}`.
///
/// Python's `None` input yields the bare int `1` instead; the Rust stream
/// signature always receives a `Value`, so that branch is unreachable in
/// the ported cases and is not reproduced (documented divergence).
#[derive(Clone)]
pub(crate) struct StreamCompNode;

#[async_trait::async_trait]
impl ComponentExecutable for StreamCompNode {
    async fn stream(
        &self,
        inputs: Value,
        _session: NodeSessionApi,
        _ctx: Option<&Value>,
    ) -> Result<GraphStream<Value>, BaseError> {
        let base = inputs.get("value").and_then(Value::as_i64).unwrap_or(0);
        let frames: Vec<Value> = (1..3).map(|i| json!({"value": i * base})).collect();
        Ok(Box::pin(futures::stream::iter(
            frames.into_iter().map(Ok::<_, BaseError>),
        )))
    }
}

impl ComponentComposable for StreamCompNode {
    fn to_executable(&self) -> Arc<dyn Executable> {
        Arc::new(self.clone())
    }
}
/// `mock_nodes.py:196` `CollectCompNode` — **stream in**, batch out: it
/// drains the `value` leaf of its stream input, sums the chunks (skipping
/// `None`) and returns `{"value": sum}`.
#[derive(Clone)]
pub(crate) struct CollectCompNode;

#[async_trait::async_trait]
impl ComponentExecutable for CollectCompNode {
    async fn collect(
        &self,
        inputs: InputValue,
        _session: NodeSessionApi,
        _ctx: Option<&Value>,
    ) -> Result<Value, BaseError> {
        let InputValue::Map(mut leaves) = inputs else {
            return Ok(json!({"value": 0}));
        };
        let Some(InputValue::Stream(mut source)) = leaves.remove("value") else {
            return Ok(json!({"value": 0}));
        };
        let mut result = 0i64;
        while let Some(item) = futures::StreamExt::next(&mut source).await {
            let chunk = item?;
            // The chunk is the raw `${a.value}` extraction — a JSON number
            // here; Python's `value is None: continue` guard maps to the
            // skipped arm.
            if let Some(n) = chunk.as_i64() {
                result += n;
            }
        }
        Ok(json!({"value": result}))
    }
}

impl ComponentComposable for CollectCompNode {
    fn to_executable(&self) -> Arc<dyn Executable> {
        Arc::new(self.clone())
    }
}
/// `mock_nodes.py:222` `TransformCompNode` — **stream in, stream out**: it
/// re-wraps every chunk of its `value` leaf as `{"value": chunk}`.
///
/// Python's `try/except` around the per-chunk `yield` is a no-op guard
/// (nothing inside the `try` can raise) and its outer `except: raise`
/// simply propagates — both are type-excluded in the Rust port.
#[derive(Clone)]
pub(crate) struct TransformCompNode;

#[async_trait::async_trait]
impl ComponentExecutable for TransformCompNode {
    async fn transform(
        &self,
        inputs: InputValue,
        _session: NodeSessionApi,
        _ctx: Option<&Value>,
    ) -> Result<GraphStream<Value>, BaseError> {
        // The fixture only ever sees the stream-map shape the engine
        // builds, so the two "not a map" / "no value leaf" arms are
        // unreachable; they return an execution error rather than
        // panicking (no-panic rule).
        let InputValue::Map(mut leaves) = inputs else {
            return Err(build_error_with_kv(
                StatusCode::WorkflowComponentExecutionError,
                "",
                &[("reason", json!("transform inputs must be a map"))],
            ));
        };
        let Some(InputValue::Stream(source)) = leaves.remove("value") else {
            return Err(build_error_with_kv(
                StatusCode::WorkflowComponentExecutionError,
                "",
                &[("reason", json!("transform inputs need a 'value' stream"))],
            ));
        };
        Ok(Box::pin(futures::StreamExt::map(source, |item| {
            item.map(|chunk| json!({"value": chunk}))
        })))
    }
}

impl ComponentComposable for TransformCompNode {
    fn to_executable(&self) -> Arc<dyn Executable> {
        Arc::new(self.clone())
    }
}
/// `mock_nodes.py:324` `ComputeComponent2` (executor at `:332`) — the four-
/// ability test component: `a + b` computed as a batch (`invoke`) or
/// announced field-by-field (`stream`), with a `collect` that sums the
/// `result` leaves of its stream inputs and a `transform` that re-emits
/// every stream leaf as one-key frames.
///
/// Faithful to Python:
/// - `invoke` → `{"result": int(a) + int(b)}`.
/// - `stream` → the **scalar** arm only: `{"a": a}`, `{"op": "+"}`,
///   `{"b": b}`, `{"result": a + b}`. Python's list arm (iterate `inputs.a`,
///   emitting `b`/`op` first) is exercised by other cases and is left out
///   until they are ported.
/// - `collect` → Python's `_iter_collect_field` with the `data_key ==
///   "result"` filter: only `result` leaves contribute, a non-map leaf is
///   treated as `result`; returns `{"result_collect": sum}`.
/// - `transform` → Python's `_iter_transform_field`: each leaf's chunks
///   become one-key frames (`{data_key: chunk}`, or `{source_key: chunk}`
///   for a non-map leaf).
///
/// Divergence (documented): Python runs the per-leaf collectors as
/// concurrent tasks and yields in `asyncio.as_completed` order; the Rust
/// fixture drains the leaves sequentially and emits their frames in
/// declaration order. With single-chunk leaves — every ported case so far —
/// the two orders coincide.
#[derive(Clone)]
pub(crate) struct ComputeComponent2;

#[async_trait::async_trait]
impl ComponentExecutable for ComputeComponent2 {
    async fn invoke(
        &self,
        inputs: Value,
        _session: NodeSessionApi,
        _ctx: Option<&Value>,
    ) -> Result<Value, BaseError> {
        let a = inputs.get("a").and_then(Value::as_i64).unwrap_or(0);
        let b = inputs.get("b").and_then(Value::as_i64).unwrap_or(0);
        Ok(json!({"result": a + b}))
    }

    async fn stream(
        &self,
        inputs: Value,
        _session: NodeSessionApi,
        _ctx: Option<&Value>,
    ) -> Result<GraphStream<Value>, BaseError> {
        let a = inputs.get("a").and_then(Value::as_i64).unwrap_or(0);
        let b = inputs.get("b").and_then(Value::as_i64).unwrap_or(0);
        let frames = vec![
            json!({"a": a}),
            json!({"op": "+"}),
            json!({"b": b}),
            json!({"result": a + b}),
        ];
        Ok(Box::pin(futures::stream::iter(
            frames.into_iter().map(Ok::<_, BaseError>),
        )))
    }

    async fn collect(
        &self,
        inputs: InputValue,
        _session: NodeSessionApi,
        _ctx: Option<&Value>,
    ) -> Result<Value, BaseError> {
        let InputValue::Map(leaves) = inputs else {
            return Ok(json!({"result_collect": 0}));
        };
        let mut total = 0i64;
        let mut iter = leaves.into_iter();
        while let Some((_source_key, obj)) = iter.next() {
            match obj {
                InputValue::Map(inner) => {
                    let mut inner = inner.into_iter();
                    while let Some((data_key, leaf)) = inner.next() {
                        if data_key == "result" {
                            if let InputValue::Stream(mut source) = leaf {
                                while let Some(item) = futures::StreamExt::next(&mut source).await {
                                    if let Some(n) = item?.as_i64() {
                                        total += n;
                                    }
                                }
                            }
                        }
                    }
                }
                InputValue::Stream(mut source) => {
                    while let Some(item) = futures::StreamExt::next(&mut source).await {
                        if let Some(n) = item?.as_i64() {
                            total += n;
                        }
                    }
                }
                InputValue::Value(_) | InputValue::Array(_) => {}
            }
        }
        Ok(json!({"result_collect": total}))
    }

    async fn transform(
        &self,
        inputs: InputValue,
        _session: NodeSessionApi,
        _ctx: Option<&Value>,
    ) -> Result<GraphStream<Value>, BaseError> {
        let InputValue::Map(leaves) = inputs else {
            return Err(build_error_with_kv(
                StatusCode::WorkflowComponentExecutionError,
                "",
                &[("reason", json!("transform inputs must be a map"))],
            ));
        };
        let mut frames: Vec<Value> = Vec::new();
        let mut iter = leaves.into_iter();
        while let Some((source_key, obj)) = iter.next() {
            match obj {
                InputValue::Map(inner) => {
                    let mut inner = inner.into_iter();
                    while let Some((data_key, leaf)) = inner.next() {
                        if let InputValue::Stream(mut source) = leaf {
                            while let Some(item) = futures::StreamExt::next(&mut source).await {
                                let mut frame = serde_json::Map::new();
                                frame.insert(data_key.clone(), item?);
                                frames.push(Value::Object(frame));
                            }
                        }
                    }
                }
                InputValue::Stream(mut source) => {
                    while let Some(item) = futures::StreamExt::next(&mut source).await {
                        let mut frame = serde_json::Map::new();
                        frame.insert(source_key.clone(), item?);
                        frames.push(Value::Object(frame));
                    }
                }
                InputValue::Value(_) | InputValue::Array(_) => {}
            }
        }
        Ok(Box::pin(futures::stream::iter(
            frames.into_iter().map(Ok::<_, BaseError>),
        )))
    }
}

impl ComponentComposable for ComputeComponent2 {
    fn to_executable(&self) -> Arc<dyn Executable> {
        Arc::new(self.clone())
    }
}

// ---- mock_nodes.py:60/:71 — `wait_for_all` 的计数与延时夹具 ----

/// `mock_nodes.py:60` `CountNode` — counts its own runs and returns
/// `{"count": n}`. The count *is* the assertion for the `wait_for_all`
/// case: a fan-in that fires once reports 1, one that re-fires per parent
/// reports more. Python's `self.node_id` is only ever read inside a
/// `logger.info`, so the port drops the field.
#[derive(Clone)]
pub(crate) struct CountNode {
    pub(crate) times: Arc<AtomicUsize>,
}

impl CountNode {
    pub(crate) fn new() -> Self {
        Self {
            times: Arc::new(AtomicUsize::new(0)),
        }
    }
}

#[async_trait::async_trait]
impl ComponentExecutable for CountNode {
    async fn invoke(
        &self,
        _inputs: Value,
        _session: NodeSessionApi,
        _ctx: Option<&Value>,
    ) -> Result<Value, BaseError> {
        let count = self.times.fetch_add(1, Ordering::AcqRel) + 1;
        Ok(json!({"count": count}))
    }
}

impl ComponentComposable for CountNode {
    fn to_executable(&self) -> Arc<dyn Executable> {
        Arc::new(self.clone())
    }
}

/// `mock_nodes.py:71` `SlowNode` — sleeps `_wait` seconds, then passes its
/// inputs through. The sleep is what makes the `wait_for_all` case
/// observable: it holds `a1` pending long enough for `b`/`c`/`d` to
/// complete first, so `collect` sees its parents arrive in two waves.
#[derive(Clone)]
pub(crate) struct SlowNode {
    pub(crate) wait: std::time::Duration,
}

#[async_trait::async_trait]
impl ComponentExecutable for SlowNode {
    async fn invoke(
        &self,
        inputs: Value,
        _session: NodeSessionApi,
        _ctx: Option<&Value>,
    ) -> Result<Value, BaseError> {
        tokio::time::sleep(self.wait).await;
        Ok(inputs)
    }
}

impl ComponentComposable for SlowNode {
    fn to_executable(&self) -> Arc<dyn Executable> {
        Arc::new(self.clone())
    }
}

/// `start -> a`, `start`/`a`/`end` 全部注册（`a -> end` 留给各用例）——
/// `test_workflow.py:1171/1200` 的构图，三个节点都是 identity mock。

pub(crate) fn identity_workflow() -> Workflow {
    let node = IdentityNode;
    let mut wf = Workflow::new(WorkflowCard::default());
    wf.set_start_comp("start", &node, None, None, None)
        .expect("set start");
    wf.add_workflow_comp("a", &node, AddWorkflowCompArgs::default())
        .expect("add a");
    wf.set_end_comp("end", &node, None, None, None, None, None, None)
        .expect("set end");
    wf
}

// -----------------------------------------------------------------------
// test_workflow_with_interrupt.py — the checkpoint/interaction fixtures
// (tests/unit_tests/core/workflow/mock_nodes.py:108-160)
// -----------------------------------------------------------------------

/// `mock_nodes.py:108` `MockStartNode4Cp` — a `Start` that counts its runs
/// and seeds the global `"a"` exactly once. A second run of the same node
/// raises `"value is not None"`, which is how Python's cases assert that a
/// resumed workflow does **not** re-run the start node.
#[derive(Clone)]
pub(crate) struct StartNode4Cp {
    pub(crate) runtime: Arc<AtomicUsize>,
}

impl StartNode4Cp {
    pub(crate) fn new() -> Self {
        Self {
            runtime: Arc::new(AtomicUsize::new(0)),
        }
    }
    pub(crate) fn runtime(&self) -> usize {
        self.runtime.load(Ordering::Acquire)
    }
}

#[async_trait::async_trait]
impl ComponentExecutable for StartNode4Cp {
    async fn invoke(
        &self,
        inputs: Value,
        session: NodeSessionApi,
        _ctx: Option<&Value>,
    ) -> Result<Value, BaseError> {
        self.runtime.fetch_add(1, Ordering::AcqRel);
        // Python `if value is not None: raise Exception("value is not None")`
        // — a projection that produced a null still counts as "not None"
        // only when the key is absent, so nullness is the test.
        if session
            .get_global_state(&json!("a"))
            .is_some_and(|v| !v.is_null())
        {
            return Err(build_error(StatusCode::Error, "value is not None"));
        }
        let mut update = Map::new();
        update.insert("a".to_string(), json!(10));
        session.update_global_state(update);
        Ok(inputs)
    }
}

impl ComponentComposable for StartNode4Cp {
    fn to_executable(&self) -> Arc<dyn Executable> {
        Arc::new(self.clone())
    }
}

/// `mock_nodes.py:151` `InteractiveNode4Cp` — two `session.interact` calls,
/// returning the second. The first call is the one that suspends the graph
/// (Python's `GraphInterrupt` escaping `_run_executable`).
#[derive(Clone)]
pub(crate) struct InteractiveNode4Cp;

#[async_trait::async_trait]
impl ComponentExecutable for InteractiveNode4Cp {
    async fn invoke(
        &self,
        _inputs: Value,
        session: NodeSessionApi,
        _ctx: Option<&Value>,
    ) -> Result<Value, BaseError> {
        session
            .interact(json!("Please enter any key"))
            .map_err(|error| BaseError::from(&error))?;
        session
            .interact(json!("Please enter any key"))
            .map_err(|error| BaseError::from(&error))
    }
}

impl ComponentComposable for InteractiveNode4Cp {
    fn to_executable(&self) -> Arc<dyn Executable> {
        Arc::new(self.clone())
    }
}

/// `mock_nodes.py:162` `InteractiveNode4StreamCp` — one `interact`, then the
/// answer re-emitted as a stream frame: Python
/// `write_stream(OutputSchema(type="output", index=0, payload=(node_id,
/// result)))`, a **tuple** payload (the port's `json!([node_id, result])`).
/// The node's default ability is `INVOKE` — `write_stream` is legal there
/// (unlike `interact` in a stream-only ability), it just needs the output
/// writer the streaming session installs.
#[derive(Clone)]
pub(crate) struct InteractiveNode4StreamCp {
    pub(crate) node_id: String,
}

#[async_trait::async_trait]
impl ComponentExecutable for InteractiveNode4StreamCp {
    async fn invoke(
        &self,
        _inputs: Value,
        session: NodeSessionApi,
        _ctx: Option<&Value>,
    ) -> Result<Value, BaseError> {
        let result = session
            .interact(json!("Please enter any key"))
            .map_err(|error| BaseError::from(&error))?;
        session.write_stream(OutputSchema::new(
            "output",
            0,
            json!([self.node_id, result.clone()]),
        ))?;
        Ok(result)
    }
}

impl ComponentComposable for InteractiveNode4StreamCp {
    fn to_executable(&self) -> Arc<dyn Executable> {
        Arc::new(self.clone())
    }
}

/// `mock_nodes.py:172` `InteractiveNode4Collect` — the same `interact` as
/// [`InteractiveNode4Cp`], but reached through the `COLLECT` ability.
/// Python's `Session.interact` guards on `self._stream_mode`
/// (`node.py:43-46`) and raises `COMP_SESSION_INTERACT_ERROR`, which is what
/// `test_collect_node_interactive_workflow` asserts; the port's guard is the
/// same `NodeSessionApi` flag (see `component.rs`'s
/// `collect`/`transform` → mode `true`).
#[derive(Clone)]
pub(crate) struct InteractiveNode4Collect;

#[async_trait::async_trait]
impl ComponentExecutable for InteractiveNode4Collect {
    async fn collect(
        &self,
        _inputs: crate::graph::executable::InputValue,
        session: NodeSessionApi,
        _ctx: Option<&Value>,
    ) -> Result<Value, BaseError> {
        session
            .interact(json!("Please enter any key"))
            .map_err(|error| BaseError::from(&error))
    }
}

impl ComponentComposable for InteractiveNode4Collect {
    fn to_executable(&self) -> Arc<dyn Executable> {
        Arc::new(self.clone())
    }
}

/// `mock_nodes.py:308` `MockStreamNode` — `stream` yields its inputs
/// verbatim (one frame). The upstream half of the STREAM → COLLECT pair
/// `test_collect_node_interactive_workflow` builds.
#[derive(Clone)]
pub(crate) struct MockStreamNode;

/// `mock_nodes.py:274` `CommonNode` — identity on `invoke`, and a `stream`
/// that yields that same value once. Used for both the start node and the
/// branch target in `test_workflow_with_branch` (`:745`), and as the end
/// node there too (Python's `MockStartNode`/`MockEndNode` are both
/// identity components).
#[derive(Clone)]
pub(crate) struct CommonNode;

#[async_trait::async_trait]
impl ComponentExecutable for CommonNode {
    async fn invoke(
        &self,
        inputs: Value,
        _session: NodeSessionApi,
        _ctx: Option<&Value>,
    ) -> Result<Value, BaseError> {
        Ok(inputs)
    }

    async fn stream(
        &self,
        inputs: Value,
        _session: NodeSessionApi,
        _ctx: Option<&Value>,
    ) -> Result<GraphStream<Value>, BaseError> {
        let frames: Vec<Result<Value, BaseError>> = vec![Ok(inputs)];
        Ok(Box::pin(futures::stream::iter(frames)))
    }
}

impl ComponentComposable for CommonNode {
    fn to_executable(&self) -> Arc<dyn Executable> {
        Arc::new(self.clone())
    }
}

/// `mock_nodes.py:287` `AddTenNode` — `{"result": source + 10}`. Python's
/// `check_map` arm (an assertion helper) is not exercised by
/// `test_workflow_with_branch`, so the port keeps only the arithmetic.
#[derive(Clone)]
pub(crate) struct AddTenNode;

#[async_trait::async_trait]
impl ComponentExecutable for AddTenNode {
    async fn invoke(
        &self,
        inputs: Value,
        _session: NodeSessionApi,
        _ctx: Option<&Value>,
    ) -> Result<Value, BaseError> {
        let source = inputs.get("source").and_then(Value::as_i64).unwrap_or(0);
        Ok(json!({"result": source + 10}))
    }
}

impl ComponentComposable for AddTenNode {
    fn to_executable(&self) -> Arc<dyn Executable> {
        Arc::new(self.clone())
    }
}

/// `mock_nodes.py:136` `AddTenNode4Cp` — `{"result": source + 10}`, but it
/// raises `"inner error: <source>"` on every *other* call: the flag flips
/// to `false` when it raises and back to `true` when it returns, so a
/// resume finds the same node ready to succeed and the run after that
/// finds it ready to raise again. That alternation is what walks
/// `test_workflow_with_loop`'s `user_var` 1 → 11 → 21 → 31 across four
/// invokes.
#[derive(Clone)]
pub(crate) struct AddTenNode4Cp {
    pub(crate) node_id: String,
    pub(crate) raise_exception: Arc<AtomicBool>,
}

impl AddTenNode4Cp {
    pub(crate) fn new(node_id: &str) -> Self {
        Self {
            node_id: node_id.to_string(),
            raise_exception: Arc::new(AtomicBool::new(true)),
        }
    }
}

/// Python's `str()` for the JSON scalars a loop variable can hold — the
/// `"inner error: " + str(inputs["source"])` half of the mock above.
pub(crate) fn python_str(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

#[async_trait::async_trait]
impl ComponentExecutable for AddTenNode4Cp {
    async fn invoke(
        &self,
        inputs: Value,
        session: NodeSessionApi,
        _ctx: Option<&Value>,
    ) -> Result<Value, BaseError> {
        let source = inputs.get("source").cloned().unwrap_or(Value::Null);
        if self.raise_exception.swap(false, Ordering::AcqRel) {
            // Python raises a plain `Exception("inner error: <source>")`;
            // the vertex's generic-`Exception` arm wraps it into
            // `WORKFLOW_COMPONENT_EXECUTION_ERROR` naming the component and
            // its workflow (vertex.py:223-233) — the same documented
            // divergence as `Node4Cp` above.
            return Err(build_error_with_kv(
                StatusCode::WorkflowComponentExecutionError,
                "",
                &[
                    ("comp", json!(self.node_id)),
                    ("ability", json!("invoke")),
                    (
                        "reason",
                        json!(format!("inner error: {}", python_str(&source))),
                    ),
                    ("workflow", json!(session.workflow_id())),
                ],
            ));
        }
        self.raise_exception.store(true, Ordering::Release);
        Ok(json!({"result": source.as_i64().unwrap_or(0) + 10}))
    }
}

impl ComponentComposable for AddTenNode4Cp {
    fn to_executable(&self) -> Arc<dyn Executable> {
        Arc::new(self.clone())
    }
}

#[async_trait::async_trait]
impl ComponentExecutable for MockStreamNode {
    async fn invoke(
        &self,
        inputs: Value,
        _session: NodeSessionApi,
        _ctx: Option<&Value>,
    ) -> Result<Value, BaseError> {
        Ok(inputs)
    }

    async fn stream(
        &self,
        inputs: Value,
        _session: NodeSessionApi,
        _ctx: Option<&Value>,
    ) -> Result<GraphStream<Value>, BaseError> {
        let frames: Vec<Result<Value, BaseError>> = vec![Ok(inputs)];
        Ok(Box::pin(futures::stream::iter(frames)))
    }
}

impl ComponentComposable for MockStreamNode {
    fn to_executable(&self) -> Arc<dyn Executable> {
        Arc::new(self.clone())
    }
}

/// `mock_nodes.py:126` `Node4Cp` — counts its runs and raises `"value < 20"`
/// whenever the seeded global `"a"` is below 20. `StartNode4Cp` sets `a` to
/// 10, so this node always raises; the mock exists to drive the
/// error→save→resume path.
#[derive(Clone)]
pub(crate) struct Node4Cp {
    pub(crate) node_id: String,
    pub(crate) runtime: Arc<AtomicUsize>,
}

impl Node4Cp {
    pub(crate) fn new(node_id: &str) -> Self {
        Self {
            node_id: node_id.to_string(),
            runtime: Arc::new(AtomicUsize::new(0)),
        }
    }
    pub(crate) fn runtime(&self) -> usize {
        self.runtime.load(Ordering::Acquire)
    }
}

#[async_trait::async_trait]
impl ComponentExecutable for Node4Cp {
    async fn invoke(
        &self,
        inputs: Value,
        session: NodeSessionApi,
        _ctx: Option<&Value>,
    ) -> Result<Value, BaseError> {
        self.runtime.fetch_add(1, Ordering::AcqRel);
        let value = session.get_global_state(&json!("a")).unwrap_or(Value::Null);
        if value.as_i64().unwrap_or(0) < 20 {
            // Python raises a plain `Exception("value < 20")`, which the
            // vertex's generic-`Exception` arm wraps into
            // `WORKFLOW_COMPONENT_EXECUTION_ERROR` (vertex.py:223-233).
            // Rust `on_invoke` cannot raise a foreign exception, so the
            // mock stands in with exactly that wrapped error — the
            // documented divergence (vertex.rs module docs). The workflow
            // name is read off the session (`NodeSession.get_workflow_id`)
            // rather than pinned, which is what lets the same mock run
            // *inside a sub-workflow* and still name the graph Python
            // would name (`test_workflow_with_interrupt.py:132`).
            return Err(build_error_with_kv(
                StatusCode::WorkflowComponentExecutionError,
                "",
                &[
                    ("comp", json!(self.node_id)),
                    ("ability", json!("invoke")),
                    ("reason", json!("value < 20")),
                    ("workflow", json!(session.workflow_id())),
                ],
            ));
        }
        Ok(inputs)
    }
}

impl ComponentComposable for Node4Cp {
    fn to_executable(&self) -> Arc<dyn Executable> {
        Arc::new(self.clone())
    }
}

/// One INTERACTION chunk — Python spells it
/// `OutputSchema(type=INTERACTION, index=idx, payload=InteractionOutput(
/// id=node_id, value="Please enter any key"))`. The `id` is the node whose
/// `interact` wrote it (the suspended run's own node id), so the
/// single-node fixtures below pin it to `"a"` and the concurrent case
/// pairs one per suspended node.
pub(crate) fn interaction_event(node_id: &str, index: u32) -> Value {
    json!({
        "type": INTERACTION,
        "index": index,
        "payload": {"id": node_id, "value": "Please enter any key"},
    })
}

/// The suspended-run result of the single-interactive-node fixtures:
/// `[OutputSchema(type=INTERACTION, index=idx, payload=InteractionOutput(
/// id="a", value="Please enter any key"))]` — the INTERACTION chunk `a`'s
/// `interact` wrote before interrupting.
pub(crate) fn interaction_chunk(index: u32) -> Value {
    json!([interaction_event("a", index)])
}

/// Python's `sorted(res.result, key=lambda x: x.payload.id)` — the
/// concurrent cases compare a multi-node interaction result
/// order-insensitively (the two nodes race in one super-step, so which
/// chunk the engine emits first is not part of the contract).
pub(crate) fn sorted_by_interaction_id(value: &Value) -> Vec<Value> {
    let mut items: Vec<Value> = value.as_array().cloned().unwrap_or_default();
    items.sort_by_key(|item| {
        item.get("payload")
            .and_then(|p| p.get("id"))
            .and_then(|id| id.as_str())
            .unwrap_or("")
            .to_string()
    });
    items
}

/// The `start -> a -> end` graph `test_simple_interactive_workflow` builds
/// (`test_workflow_with_interrupt.py:573-588`): `start` seeds the global,
/// `a` is the interactive node, `end` is the identity `MockEndNode`.
pub(crate) fn interactive_workflow<A: ComponentComposable>(
    start: &StartNode4Cp,
    interactive: &A,
) -> Workflow {
    interactive_workflow_with(
        start,
        interactive,
        "test_simple_interactive_workflow",
        json!({"result": "${a.aa}"}),
    )
}

/// The same graph with the card id and the end component's `inputs_schema`
/// spelled out. The resume-family cases in `test_workflow_with_interrupt.py`
/// vary both: `:780`/`:824` keep `${a.aa}` (the interaction answer bound to
/// `a`), while `:873`/`:921`/`:970` project the whole `a` output with
/// `${a}` — the case whose third invoke returns the raw payload verbatim.
pub(crate) fn interactive_workflow_with<A: ComponentComposable>(
    start: &StartNode4Cp,
    interactive: &A,
    card_id: &str,
    end_schema: Value,
) -> Workflow {
    let mut wf = Workflow::new(WorkflowCard {
        id: card_id.to_string(),
        ..Default::default()
    });
    wf.set_start_comp(
        "start",
        start,
        Some(json!({"a": "${inputs.a}", "b": "${inputs.b}", "c": 1, "d": [1, 2, 3]})),
        None,
        None,
    )
    .expect("set start");
    wf.add_workflow_comp(
        "a",
        interactive,
        AddWorkflowCompArgs {
            inputs_schema: Some(json!({"aa": "${start.a}", "ac": "${start.c}"})),
            ..Default::default()
        },
    )
    .expect("add a");
    wf.set_end_comp(
        "end",
        &IdentityNode,
        Some(end_schema),
        None,
        None,
        None,
        None,
        None,
    )
    .expect("set end");
    wf.add_connection(EdgeSource::Single("start".to_string()), "a")
        .expect("start -> a");
    wf.add_connection(EdgeSource::Single("a".to_string()), "end")
        .expect("a -> end");
    wf
}

/// The `start -> a -> end` graph `test_simple_workflow` builds
/// (`test_workflow_with_interrupt.py:115-136` `create_simple_workflow`):
/// same wiring as [`interactive_workflow`] but `a` is a plain [`Node4Cp`]
/// that raises instead of suspending. The card id is `simple_workflow`,
/// which the error message carries.
pub(crate) fn simple_checkpoint_workflow(start: &StartNode4Cp, node: &Node4Cp) -> Workflow {
    let mut wf = Workflow::new(WorkflowCard {
        id: "simple_workflow".to_string(),
        ..Default::default()
    });
    wf.set_start_comp(
        "start",
        start,
        Some(json!({"a": "${inputs.a}", "b": "${inputs.b}", "c": 1, "d": [1, 2, 3]})),
        None,
        None,
    )
    .expect("set start");
    wf.add_workflow_comp(
        "a",
        node,
        AddWorkflowCompArgs {
            inputs_schema: Some(json!({"aa": "${start.a}", "ac": "${start.c}"})),
            ..Default::default()
        },
    )
    .expect("add a");
    wf.set_end_comp(
        "end",
        &IdentityNode,
        Some(json!({"result": "${a.aa}"})),
        None,
        None,
        None,
        None,
        None,
    )
    .expect("set end");
    wf.add_connection(EdgeSource::Single("start".to_string()), "a")
        .expect("start -> a");
    wf.add_connection(EdgeSource::Single("a".to_string()), "end")
        .expect("a -> end");
    wf
}

/// `create_workflow_session(session_id=..., envs={...})` — the same carrier
/// with config envs planted on it. `test_workflow_with_interrupt.py:1157`
/// uses it for `FORCE_DEL_WORKFLOW_STATE_KEY`, which
/// `pre_workflow_execute` reads to clear a lingering checkpoint instead of
/// erroring (`inmemory.py:48-60`).
pub(crate) fn create_workflow_session_with_envs(
    session_id: &str,
    envs: &[(&str, Value)],
) -> Arc<dyn BaseSession> {
    let session: Arc<dyn BaseSession> = Arc::new(WorkflowSession::new(
        None,
        None,
        Some(session_id),
        None,
        None,
    ));
    for (key, value) in envs {
        session.config().set_env(key, value.clone());
    }
    session
}

/// Run a workflow through `stream` and collect every chunk, mirroring
/// Python's `async for chunk in flow.stream(...)` in the branch case.
pub(crate) async fn stream_chunks(wf: &mut Workflow, inputs: Value) -> Vec<OutputSchema> {
    let chunks: Arc<Mutex<Vec<OutputSchema>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = chunks.clone();
    wf.stream(
        inputs,
        create_workflow_session(),
        None,
        None,
        move |chunk| {
            sink.lock().expect("lock").push(chunk);
        },
    )
    .await
    .expect("stream");
    let collected = chunks.lock().expect("lock").clone();
    collected
}
