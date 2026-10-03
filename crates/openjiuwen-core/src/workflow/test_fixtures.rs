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

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use serde_json::{json, Value};

use crate::common::exception::{build_error_with_kv, BaseError, StatusCode};
use crate::graph::executable::{Executable, GraphStream, InputValue};
use crate::session::internal::{BaseSession, WorkflowSession};
use crate::session::node_session_api::NodeSessionApi;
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
