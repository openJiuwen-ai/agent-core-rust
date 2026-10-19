//! Sub-workflow component — Rust port of
//! `openjiuwen/core/workflow/components/flow/workflow_comp.py` (v0.1.19,
//! 95 lines). C33.
//!
//! | Python (workflow_comp.py) | Rust | Note |
//! |---|---|---|
//! | `SUB_WORKFLOW_COMPONENT` (15) | [`SUB_WORKFLOW_COMPONENT`] | verbatim |
//! | `SubWorkflowStreamState` (18-52) | [`SubWorkflowStreamState`] | the frame cache `cache_stream=True` fills |
//! | `SubWorkflowComponent.__init__` (56-62) | [`SubWorkflowComponent::new`] | the `sub_workflow is None` guard has no Rust analogue (see divergences) |
//! | `invoke` (64-72) | [`ComponentExecutable::invoke`] | cached-stream short circuit, then `Workflow::invoke_sub` |
//! | `stream` (74-79) | [`ComponentExecutable::stream`] | `Workflow::stream_sub` + per-frame `accumulate` (see divergences: the frames are collected eagerly) |
//! | `get_stream_output` (81-85) | [`SubWorkflowComponent::get_stream_output`] + the `stream_output` probe | the vertex's `hasattr(executable, "get_stream_output")` probe (vertex.py:625) |
//! | `graph_invoker` (87-88) | [`ComponentExecutable::graph_invoker`] | `true` — the vertex wraps inputs into `{INPUTS_KEY, CONFIG_KEY}` (vertex.py:129-146), which is exactly what `invoke`/`stream` unwrap |
//! | `component_type` (90-91) | [`ComponentExecutable::component_type`] | `"sub_workflow"` |
//! | `sub_workflow` property (93-95) | [`SubWorkflowComponent::sub_workflow`] | returns the lock, not the workflow (see divergences) |
//!
//! # Divergences from Python (documented)
//!
//! - **The `sub_workflow is None` guard is gone.** Python's ctor raises
//!   `COMPONENT_SUB_WORKFLOW_PARAM_INVALID` (`workflow_comp.py:58-59`); a Rust
//!   `Workflow` value cannot be null, so [`SubWorkflowComponent::new`] takes it
//!   directly and that error code has no production site in the port. The
//!   Python case that exercised it — `test_add_component` builds a workflow
//!   that contains *itself* (`tests/.../test_sub_workflow_comp.py:49-57`) —
//!   is likewise unrepresentable: Rust's ownership forbids a `Workflow` from
//!   holding a component that owns it. The nesting-depth half of the same
//!   concern is ported (`test_sub_invoke`).
//! - **The sub-workflow lives behind `Arc<tokio::sync::Mutex<Workflow>>`.**
//!   `invoke_sub`/`stream_sub` need `&mut self` while
//!   [`ComponentExecutable`] hands out `&self`, and the guard must survive the
//!   `await` inside those calls — a `std::sync::Mutex` guard would make the
//!   future `!Send`. `tokio::sync::Mutex`'s guard is `Send` (the same choice
//!   `context_engine` documents). `subscript`-style sharing is preserved:
//!   [`Clone`] clones the `Arc`s, so every `to_executable()` clone drives the
//!   **same** sub-workflow and the **same** cache, as Python's single object
//!   does.
//! - **`stream` collects the sub-workflow's frames eagerly.** Python's
//!   `_sub_stream` is a lazy async generator whose frames are yielded as the
//!   sub-workflow's stream queue delivers them; Rust's `Workflow::stream_sub`
//!   is callback-based (C28), so [`ComponentExecutable::stream`] runs the
//!   sub-workflow to completion, accumulating into the cache on the way, and
//!   then replays the frames as a `GraphStream`. Same frames, same order —
//!   only the production timing moves. (The crate's sub-workflow stream
//!   surface is callback-based by design; the other stream components build
//!   their frames eagerly too.)
//! - **`build_final_result` can fail.** Python's
//!   `merged[key] = merged[key] + value` (`workflow_comp.py:44`) raises
//!   `TypeError` when `+` is undefined for the pair; Rust returns
//!   `WORKFLOW_COMPONENT_EXECUTION_ERROR` carrying the same
//!   `unsupported operand type(s) …` text. The `+` itself is the expression
//!   dialect's [`python_values::add`](crate::workflow::components::condition::python_values)
//!   (numbers add, strings/lists concatenate), so the two ports of Python `+`
//!   cannot drift. The vertex probe can only return `Option`, so on that one
//!   path the failure is logged and the cached output skipped (`stream_output`
//!   docs).
//! - **`sub_workflow` hands back the lock**, not the workflow: Python's
//!   property is a plain read of the held object, which Rust cannot lend out
//!   of a mutex. Callers lock (`SubWorkflowComponent::sub_workflow().lock().await`).

use std::sync::{Arc, Mutex, MutexGuard};

use async_trait::async_trait;
use serde_json::{json, Map, Value};

use crate::common::constants::{CONFIG_KEY, INPUTS_KEY};
use crate::common::exception::{build_error_with_kv, BaseError, StatusCode};
use crate::graph::executable::{Executable, GraphStream};
use crate::session::internal::BaseSession;
use crate::session::node_session_api::NodeSessionApi;
use crate::workflow::components::component::{
    ComponentComposable, ComponentExecutable, WorkflowComponent,
};
use crate::workflow::components::condition::python_values;
use crate::workflow::workflow::Workflow;

/// Python `SUB_WORKFLOW_COMPONENT` (`workflow_comp.py:15`).
pub const SUB_WORKFLOW_COMPONENT: &str = "sub_workflow";

// ---- SubWorkflowStreamState (workflow_comp.py:18-52) ----

/// Python `SubWorkflowStreamState` (`workflow_comp.py:18`) — the frame cache
/// [`SubWorkflowComponent`] fills when `cache_stream=True`, so the batch side
/// of a stream+batch fan-out can read the merged result.
///
/// The merge itself is lazy in Python (frames accumulate, `build_final_result`
/// folds them on read); the fold is a left fold over the frames in arrival
/// order, so [`Self::build_final_result`] reproduces it exactly.
#[derive(Debug, Default)]
pub struct SubWorkflowStreamState {
    /// Python `_accumulated_outputs` (`workflow_comp.py:22`).
    accumulated_outputs: Vec<Value>,
}

impl SubWorkflowStreamState {
    /// Python `__init__` (`workflow_comp.py:21-22`).
    pub fn new() -> Self {
        Self {
            accumulated_outputs: Vec::new(),
        }
    }

    /// Python `accumulate` (`workflow_comp.py:24-26`).
    pub fn accumulate(&mut self, output: Value) {
        self.accumulated_outputs.push(output);
    }

    /// Python `build_final_result` (`workflow_comp.py:28-48`): merge every
    /// accumulated dict frame into one dict, unwrapping the nested
    /// `{'output': {...}}` shape, and **folding** repeated keys with Python
    /// `+` (strings and lists concatenate, numbers add).
    pub fn build_final_result(&self) -> Result<Map<String, Value>, BaseError> {
        let mut merged: Map<String, Value> = Map::new();
        for output in &self.accumulated_outputs {
            // `inner = output.get('output', output)`; a non-dict frame is
            // skipped outright (`workflow_comp.py:38-41`).
            let inner = match output {
                Value::Object(object) => object.get("output").unwrap_or(output),
                _ => continue,
            };
            let Value::Object(inner) = inner else {
                continue;
            };
            for (key, value) in inner {
                match merged.get(key) {
                    // `merged[key] = merged[key] + value` (workflow_comp.py:44).
                    Some(existing) => {
                        let folded = python_add(existing, value)?;
                        merged.insert(key.clone(), folded);
                    }
                    None => {
                        merged.insert(key.clone(), value.clone());
                    }
                }
            }
        }
        Ok(merged)
    }

    /// Python `clear` (`workflow_comp.py:50-52`).
    pub fn clear(&mut self) {
        self.accumulated_outputs.clear();
    }
}

/// Python's `merged[key] + value` (`workflow_comp.py:44`) — the shared Python
/// `+` of the expression dialect, mapped onto this component's error code for
/// the pairs Python rejects with `TypeError`.
fn python_add(a: &Value, b: &Value) -> Result<Value, BaseError> {
    python_values::add(a, b).map_err(|failure| {
        let reason = match failure {
            python_values::PyFailure::Exception(message)
            | python_values::PyFailure::GuardError(message) => message,
        };
        build_error_with_kv(
            StatusCode::WorkflowComponentExecutionError,
            "",
            &[
                ("comp", json!(SUB_WORKFLOW_COMPONENT)),
                ("ability", json!("stream")),
                ("reason", json!(reason)),
                // The fold runs off the component's own cache; no workflow id
                // is in scope here (`SubWorkflowStreamState` holds frames
                // only). Python's TypeError carries none either.
                ("workflow", json!("")),
            ],
        )
    })
}

// ---- SubWorkflowComponent (workflow_comp.py:55-95) ----

/// Python `SubWorkflowComponent` (`workflow_comp.py:55`) — a workflow that
/// runs inside another one's graph as a single node.
///
/// `graph_invoker() == true` makes the vertex wrap the node's inputs into
/// `{INPUTS_KEY: …, CONFIG_KEY: …}`; the sub-workflow's own `inputs` and
/// `config` come out of that envelope, exactly as Python reads them
/// (`workflow_comp.py:71-72, 75-76`).
#[derive(Clone)]
pub struct SubWorkflowComponent {
    /// Python `_sub_workflow` (`workflow_comp.py:60`). Behind a `tokio` mutex
    /// because `invoke_sub`/`stream_sub` need `&mut Workflow` across an
    /// `await` (see the module divergences).
    sub_workflow: Arc<tokio::sync::Mutex<Workflow>>,
    /// Python `_cache_stream` (`workflow_comp.py:61`).
    cache_stream: bool,
    /// Python `_stream_state` (`workflow_comp.py:62`).
    stream_state: Arc<Mutex<SubWorkflowStreamState>>,
}

impl SubWorkflowComponent {
    /// Python `__init__(sub_workflow, *, cache_stream=False)`
    /// (`workflow_comp.py:56-62`).
    ///
    /// Upstream's `sub_workflow is None` guard has no Rust analogue — see the
    /// module divergences.
    pub fn new(sub_workflow: Workflow, cache_stream: bool) -> Self {
        Self {
            sub_workflow: Arc::new(tokio::sync::Mutex::new(sub_workflow)),
            cache_stream,
            stream_state: Arc::new(Mutex::new(SubWorkflowStreamState::new())),
        }
    }

    /// Python's `sub_workflow` property (`workflow_comp.py:93-95`) — the lock
    /// holding the sub-workflow (see the module divergences).
    pub fn sub_workflow(&self) -> &tokio::sync::Mutex<Workflow> {
        &self.sub_workflow
    }

    /// `self._cache_stream`.
    pub fn cache_stream(&self) -> bool {
        self.cache_stream
    }

    /// Python `get_stream_output` (`workflow_comp.py:81-85`): the merged cache
    /// when `cache_stream` is on, `None` otherwise. (An empty cache is
    /// `Some({})` — `{}` is not `None`, which is what makes the batch edge
    /// read `{'output': {}}` before any frame arrived.)
    pub fn get_stream_output(&self) -> Result<Option<Value>, BaseError> {
        if !self.cache_stream {
            return Ok(None);
        }
        let state = self.lock_state();
        Ok(Some(Value::Object(state.build_final_result()?)))
    }

    fn lock_state(&self) -> MutexGuard<'_, SubWorkflowStreamState> {
        self.stream_state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

#[async_trait]
impl ComponentExecutable for SubWorkflowComponent {
    /// Python `invoke` (`workflow_comp.py:64-72`): with `cache_stream` on and
    /// a cached result present, return it instead of re-running the
    /// sub-workflow; otherwise hand the envelope's `inputs`/`config` to
    /// `Workflow::invoke_sub` (`is_sub=True`).
    async fn invoke(
        &self,
        inputs: Value,
        session: NodeSessionApi,
        ctx: Option<&Value>,
    ) -> Result<Value, BaseError> {
        if self.cache_stream {
            if let Some(cached) = self.get_stream_output()? {
                return Ok(json!({ "output": cached }));
            }
        }
        let sub_inputs = inputs.get(INPUTS_KEY).cloned().unwrap_or(Value::Null);
        let config = inputs.get(CONFIG_KEY).cloned();
        // Python passes the raw `Session`; `Arc<dyn BaseSession>` is the C14
        // executable surface's shape (`NodeSessionApi` borrows the node
        // session it was built over).
        let base: Arc<dyn BaseSession> = Arc::new(session.inner().clone());
        let mut sub_workflow = self.sub_workflow.lock().await;
        sub_workflow
            .invoke_sub(sub_inputs, base, ctx.cloned(), config)
            .await
    }

    /// Python `stream` (`workflow_comp.py:74-79`): every frame the
    /// sub-workflow streams is accumulated into the cache (when enabled) and
    /// handed on.
    async fn stream(
        &self,
        inputs: Value,
        session: NodeSessionApi,
        ctx: Option<&Value>,
    ) -> Result<GraphStream<Value>, BaseError> {
        let sub_inputs = inputs.get(INPUTS_KEY).cloned().unwrap_or(Value::Null);
        let config = inputs.get(CONFIG_KEY).cloned();
        let base: Arc<dyn BaseSession> = Arc::new(session.inner().clone());

        let mut frames: Vec<Value> = Vec::new();
        {
            let mut sub_workflow = self.sub_workflow.lock().await;
            let cache_stream = self.cache_stream;
            sub_workflow
                .stream_sub(sub_inputs, base, ctx.cloned(), config, |frame: Value| {
                    if cache_stream {
                        self.lock_state().accumulate(frame.clone());
                    }
                    frames.push(frame);
                })
                .await?;
        }
        Ok(Box::pin(futures::stream::iter(
            frames.into_iter().map(Ok).collect::<Vec<_>>(),
        )))
    }

    /// Python `graph_invoker` (`workflow_comp.py:87-88`).
    fn graph_invoker(&self) -> bool {
        true
    }

    /// Python `component_type` (`workflow_comp.py:90-91`).
    fn component_type(&self) -> &str {
        SUB_WORKFLOW_COMPONENT
    }

    /// Python's `hasattr(executable, "get_stream_output")` probe
    /// (vertex.py:625): the vertex writes the merged cache into the node's
    /// outputs, which is how the batch side of a stream+batch fan-out reads
    /// `${<node>.output}`.
    ///
    /// The probe returns `Option`, so the one failure `build_final_result` can
    /// report (Python's `TypeError` on an undefined `+`) is logged and the
    /// write skipped rather than propagated — Python's would escape the
    /// vertex as a `TypeError`. Documented divergence; unreachable for the
    /// frame pairs a real sub-workflow produces.
    fn stream_output(&self) -> Option<Value> {
        match self.get_stream_output() {
            Ok(value) => value,
            Err(err) => {
                log::warn!(
                    target: "openjiuwen::workflow",
                    "Sub-workflow stream cache merge failed, cached output skipped: {}",
                    err
                );
                None
            }
        }
    }
}

impl ComponentComposable for SubWorkflowComponent {
    fn to_executable(&self) -> Arc<dyn Executable> {
        Arc::new(self.clone())
    }

    /// Python `isinstance(component, SubWorkflowComponent)`
    /// (`drawable.py:74`).
    fn as_sub_workflow_component(&self) -> Option<&SubWorkflowComponent> {
        Some(self)
    }
}

impl WorkflowComponent for SubWorkflowComponent {}

#[cfg(test)]
mod tests {
    use super::*;

    use async_stream::stream;
    use futures::StreamExt;

    use crate::graph::executable::InputValue;
    use crate::graph::EdgeSource;
    use crate::session::internal::WorkflowSession;
    use crate::session::stream::{OutputSchema, StreamMode};
    use crate::workflow::base::WorkflowCard;
    use crate::workflow::components::flow::{End, Start};
    use crate::workflow::config::WorkflowConfig;
    use crate::workflow::engine::AddWorkflowCompArgs;

    // ---- SubWorkflowStreamState (workflow_comp.py:18-52) ----

    fn frame(inner: Value) -> Value {
        json!({ "output": inner })
    }

    #[test]
    fn build_final_result_is_empty_until_a_frame_arrives() {
        let state = SubWorkflowStreamState::new();
        assert!(state.build_final_result().expect("merge").is_empty());
    }

    #[test]
    fn build_final_result_unwraps_the_output_key() {
        // `inner = output.get('output', output)` (workflow_comp.py:40) — a
        // frame without `output` is merged as-is.
        let mut state = SubWorkflowStreamState::new();
        state.accumulate(frame(json!({"out": "a"})));
        state.accumulate(json!({"bare": 1}));
        let merged = state.build_final_result().expect("merge");
        assert_eq!(merged.get("out"), Some(&json!("a")));
        assert_eq!(merged.get("bare"), Some(&json!(1)));
    }

    #[test]
    fn build_final_result_skips_non_dict_frames() {
        // `isinstance(output, dict)` / `isinstance(inner, dict)` gates
        // (workflow_comp.py:38/41) — `1` and `{'output': 1}` contribute
        // nothing.
        let mut state = SubWorkflowStreamState::new();
        state.accumulate(json!(1));
        state.accumulate(frame(json!(1)));
        state.accumulate(Value::Null);
        assert!(state.build_final_result().expect("merge").is_empty());
    }

    #[test]
    fn build_final_result_folds_repeated_keys_with_python_plus() {
        // `merged[key] = merged[key] + value` (workflow_comp.py:44) — Python
        // `+`: strings concatenate, lists concatenate, numbers add.
        let mut state = SubWorkflowStreamState::new();
        for value in ["stream_1", "stream_2", "stream_3"] {
            state.accumulate(frame(json!({"out": value})));
        }
        assert_eq!(
            state.build_final_result().expect("merge").get("out"),
            Some(&json!("stream_1stream_2stream_3"))
        );

        let mut state = SubWorkflowStreamState::new();
        state.accumulate(frame(json!({"out": [1, 2]})));
        state.accumulate(frame(json!({"out": [3]})));
        assert_eq!(
            state.build_final_result().expect("merge").get("out"),
            Some(&json!([1, 2, 3]))
        );

        let mut state = SubWorkflowStreamState::new();
        state.accumulate(frame(json!({"n": 1})));
        state.accumulate(frame(json!({"n": 2})));
        assert_eq!(
            state.build_final_result().expect("merge").get("n"),
            Some(&json!(3))
        );
    }

    #[test]
    fn build_final_result_reports_an_undefined_plus() {
        // Python raises `TypeError` on `'a' + {'b': 1}`; the port maps the
        // expression dialect's failure onto WORKFLOW_COMPONENT_EXECUTION_ERROR
        // carrying the same text.
        let mut state = SubWorkflowStreamState::new();
        state.accumulate(frame(json!({"out": "a"})));
        state.accumulate(frame(json!({"out": {"b": 1}})));
        let err = state.build_final_result().expect_err("undefined `+`");
        assert_eq!(
            err.code(),
            StatusCode::WorkflowComponentExecutionError.code()
        );
        let msg = err.to_string();
        assert!(
            msg.contains("unsupported operand type(s) for +: 'str' and 'dict'"),
            "{msg}"
        );
    }

    #[test]
    fn clear_drops_every_accumulated_frame() {
        let mut state = SubWorkflowStreamState::new();
        state.accumulate(frame(json!({"out": "a"})));
        state.clear();
        assert!(state.build_final_result().expect("merge").is_empty());
    }

    // ---- SubWorkflowComponent (workflow_comp.py:55-95) ----

    fn linear_sub_workflow() -> Workflow {
        let mut sub = Workflow::new(WorkflowCard::default());
        sub.set_start_comp("start", &Start, Some(json!({})), None, None)
            .expect("set start");
        sub.set_end_comp("end", &End::default(), None, None, None, None, None, None)
            .expect("set end");
        sub.add_connection(EdgeSource::Single("start".into()), "end")
            .expect("start -> end");
        sub
    }

    /// The two probes live on [`ComponentExecutable`] *and* on the blanket
    /// [`Executable`](crate::graph::executable::Executable) impl, so tests
    /// name the trait explicitly.
    fn probe_stream_output(component: &SubWorkflowComponent) -> Option<Value> {
        ComponentExecutable::stream_output(component)
    }

    #[test]
    fn get_stream_output_requires_cache_stream() {
        // `if self._cache_stream: return …; return None` (workflow_comp.py:83-85).
        let off = SubWorkflowComponent::new(linear_sub_workflow(), false);
        assert_eq!(off.get_stream_output().expect("no cache"), None);
        // `stream_output()` (the vertex probe) is `None` for the same reason,
        // so nothing is written into the node's outputs.
        assert_eq!(probe_stream_output(&off), None);

        let on = SubWorkflowComponent::new(linear_sub_workflow(), true);
        // An empty cache is `{}`, NOT `None` — `{'output': {}}` is what the
        // batch side reads before the first frame.
        assert_eq!(on.get_stream_output().expect("cache"), Some(json!({})));
        assert_eq!(probe_stream_output(&on), Some(json!({})));
    }

    #[test]
    fn probes_and_component_type_match_python() {
        let comp = SubWorkflowComponent::new(linear_sub_workflow(), false);
        // `isinstance(component, SubWorkflowComponent)` (`drawable.py:74`) —
        // the visualizer nests the inner graph through this probe.
        assert!(comp.as_sub_workflow_component().is_some());
        assert!(ComponentExecutable::graph_invoker(&comp));
        assert_eq!(
            ComponentExecutable::component_type(&comp),
            SUB_WORKFLOW_COMPONENT
        );
        assert_eq!(ComponentExecutable::component_type(&comp), "sub_workflow");
        // `to_executable` clones the shared handles: the same sub-workflow,
        // the same cache.
        let executable = comp.to_executable();
        assert!(Arc::strong_count(&comp.sub_workflow) >= 2);
        drop(executable);
    }

    // ---- e2e (test_sub_workflow_comp.py) ----

    /// `create_workflow_session()` — a bare session with a fresh UUID (the
    /// same stand-in the workflow.rs / end_comp.rs tests use).
    fn e2e_session() -> Arc<dyn BaseSession> {
        Arc::new(WorkflowSession::new(
            None,
            None,
            Some(&uuid::Uuid::new_v4().to_string()),
            None,
            None,
        ))
    }

    /// `flow.stream(..., stream_modes=[BaseStreamMode.OUTPUT])` collected into
    /// a `Vec` (the crate's stream surface is callback-based).
    async fn e2e_chunks(
        flow: &mut Workflow,
        inputs: Value,
        session: Arc<dyn BaseSession>,
    ) -> Vec<OutputSchema> {
        let chunks: Arc<Mutex<Vec<OutputSchema>>> = Arc::new(Mutex::new(Vec::new()));
        let sink = chunks.clone();
        flow.stream(
            inputs,
            session,
            None,
            Some(vec![StreamMode::Output]),
            move |chunk| {
                sink.lock().expect("lock").push(chunk);
            },
        )
        .await
        .expect("stream");
        let out = chunks.lock().expect("lock").clone();
        out
    }

    /// Python `for index in inputs.get("value")` (test_sub_workflow_comp.py:28)
    /// — a string iterates per character, a list per element, anything else is
    /// not iterable.
    fn python_iter(value: &Value) -> Vec<Value> {
        match value {
            Value::String(text) => text.chars().map(|c| json!(c.to_string())).collect(),
            Value::Array(items) => items.clone(),
            _ => Vec::new(),
        }
    }

    /// Python `"stream_{}".format(index)` — a str formats as itself, other
    /// scalars via their JSON text.
    fn display(value: &Value) -> String {
        match value {
            Value::String(text) => text.clone(),
            other => other.to_string(),
        }
    }

    /// `test_sub_workflow_comp.py:20-34`'s `CustomStream`: `invoke` wraps the
    /// inputs, `stream` walks `inputs["value"]`, `transform` maps each upstream
    /// frame.
    #[derive(Clone, Copy)]
    struct CustomStream;

    #[async_trait]
    impl ComponentExecutable for CustomStream {
        async fn invoke(
            &self,
            inputs: Value,
            _session: NodeSessionApi,
            _ctx: Option<&Value>,
        ) -> Result<Value, BaseError> {
            Ok(json!({"custom_output": inputs}))
        }

        async fn stream(
            &self,
            inputs: Value,
            _session: NodeSessionApi,
            _ctx: Option<&Value>,
        ) -> Result<GraphStream<Value>, BaseError> {
            let frames: Vec<Result<Value, BaseError>> = if inputs.is_null() {
                vec![Ok(json!(1))]
            } else {
                python_iter(&inputs.get("value").cloned().unwrap_or(Value::Null))
                    .into_iter()
                    .map(|item| Ok(json!({"value": format!("stream_{}", display(&item))})))
                    .collect()
            };
            Ok(Box::pin(futures::stream::iter(frames)))
        }

        async fn transform(
            &self,
            inputs: InputValue,
            _session: NodeSessionApi,
            _ctx: Option<&Value>,
        ) -> Result<GraphStream<Value>, BaseError> {
            let leaf = match inputs {
                InputValue::Map(mut map) => map.remove("value"),
                _ => None,
            };
            match leaf {
                Some(InputValue::Stream(mut source)) => Ok(Box::pin(stream! {
                    while let Some(item) = source.next().await {
                        let item = item?;
                        yield Ok(json!({"value": format!("transform_{}", display(&item))}));
                    }
                })),
                // Not a stream leaf: Python's `async for` over a non-async
                // iterable fails; an empty stream is the port's no-panic shape.
                _ => Ok(Box::pin(futures::stream::empty())),
            }
        }
    }

    impl ComponentComposable for CustomStream {
        fn to_executable(&self) -> Arc<dyn Executable> {
            Arc::new(*self)
        }
    }

    /// `test_sub_workflow_comp.py:37-45`'s `BatchConsumerComponent` — records
    /// what the batch edge handed it (Python's class attribute becomes a test
    /// static), so the assertions can read it after the run.
    static LAST_INVOKED_INPUTS: Mutex<Option<Value>> = Mutex::new(None);

    #[derive(Clone, Copy)]
    struct BatchConsumer;

    #[async_trait]
    impl ComponentExecutable for BatchConsumer {
        async fn invoke(
            &self,
            inputs: Value,
            _session: NodeSessionApi,
            _ctx: Option<&Value>,
        ) -> Result<Value, BaseError> {
            *LAST_INVOKED_INPUTS
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(inputs.clone());
            let result = inputs.get("result").cloned().unwrap_or(Value::Null);
            Ok(json!({"consumed_result": result}))
        }
    }

    impl ComponentComposable for BatchConsumer {
        fn to_executable(&self) -> Arc<dyn Executable> {
            Arc::new(*self)
        }
    }

    fn last_invoked_inputs() -> Value {
        LAST_INVOKED_INPUTS
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
            .expect("the batch consumer must have run")
    }

    fn reset_last_invoked_inputs() {
        *LAST_INVOKED_INPUTS
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
    }

    /// `test_sub_workflow_comp.py:59-71`'s `create_nesting_workflow`: `depth`
    /// sub-workflows, each an invocation of the next.
    fn create_nesting_workflow(sub_workflow_depth: usize, max_nesting_depth: i32) -> Workflow {
        let mut config = WorkflowConfig::new(WorkflowCard::default());
        config.set_workflow_max_nesting_depth(max_nesting_depth);
        let mut workflow = Workflow::from_config(config);
        workflow
            .set_start_comp("start", &Start, None, None, None)
            .expect("set start");
        if sub_workflow_depth > 0 {
            let sub = create_nesting_workflow(sub_workflow_depth - 1, max_nesting_depth);
            let comp = SubWorkflowComponent::new(sub, false);
            workflow
                .add_workflow_comp(
                    &format!("sub{sub_workflow_depth}"),
                    &comp,
                    AddWorkflowCompArgs::default(),
                )
                .expect("add sub");
        }
        workflow
            .set_end_comp("end", &End::default(), None, None, None, None, None, None)
            .expect("set end");
        let sub_id = format!("sub{sub_workflow_depth}");
        if sub_workflow_depth > 0 {
            workflow
                .add_connection(EdgeSource::Single("start".into()), &sub_id)
                .expect("start -> sub");
            workflow
                .add_connection(EdgeSource::Single(sub_id), "end")
                .expect("sub -> end");
        } else {
            workflow
                .add_connection(EdgeSource::Single("start".into()), "end")
                .expect("start -> end");
        }
        workflow
    }

    #[tokio::test]
    async fn e2e_sub_invoke_enforces_the_nesting_depth() {
        // test_sub_workflow_comp.py:73-85.
        let mut too_deep = create_nesting_workflow(3, 1);
        let err = too_deep
            .invoke(json!({}), e2e_session(), None)
            .await
            .err()
            .expect("nesting over the limit must error");
        assert!(
            err.to_string()
                .contains("workflow nesting hierarchy is too big, must <= 1"),
            "{err}"
        );

        // Within the limit (3 deep, max 3) and the degenerate depth 0 run.
        let mut within = create_nesting_workflow(3, 3);
        within
            .invoke(json!({}), e2e_session(), None)
            .await
            .expect("depth 3 within the limit");

        let mut flat = create_nesting_workflow(0, 0);
        flat.invoke(json!({}), e2e_session(), None)
            .await
            .expect("depth 0");
    }

    /// The `Start -> CustomStream -> CustomStream -> End` sub-workflow of
    /// `test_sub_workflow_comp.py:88-96` (bulk + two stream edges).
    fn streaming_sub_workflow() -> Workflow {
        let mut sub = Workflow::new(WorkflowCard::default());
        sub.set_start_comp("sub_start", &Start, None, None, None)
            .expect("set sub start");
        sub.add_workflow_comp(
            "custom",
            &CustomStream,
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"value": "123"})),
                ..Default::default()
            },
        )
        .expect("add custom");
        sub.add_workflow_comp(
            "custom1",
            &CustomStream,
            AddWorkflowCompArgs {
                stream_inputs_schema: Some(json!({"value": "${custom.value}"})),
                ..Default::default()
            },
        )
        .expect("add custom1");
        sub.set_end_comp(
            "sub_end",
            &End::default(),
            None,
            None,
            Some(json!({"out": "${custom1.value}"})),
            None,
            Some("streaming"),
            None,
        )
        .expect("set sub end");
        sub.add_connection(EdgeSource::Single("sub_start".into()), "custom")
            .expect("sub_start -> custom");
        sub.add_stream_connection("custom", "custom1")
            .expect("custom =stream> custom1");
        sub.add_stream_connection("custom1", "sub_end")
            .expect("custom1 =stream> sub_end");
        sub
    }

    fn expected_frames() -> Vec<(&'static str, u32, Value)> {
        // test_sub_workflow_comp.py:107-110.
        (0..3)
            .map(|index| {
                (
                    "end node stream",
                    index,
                    json!({"output": {"result": format!("transform_stream_{}", index + 1)}}),
                )
            })
            .collect()
    }

    #[tokio::test]
    async fn e2e_sub_workflow_streams_into_the_outer_end() {
        // test_sub_workflow_comp.py:87-116.
        let mut main_workflow = Workflow::new(WorkflowCard::default());
        let sub_comp = SubWorkflowComponent::new(streaming_sub_workflow(), false);
        main_workflow
            .set_start_comp("start", &Start, Some(json!({})), None, None)
            .expect("set start");
        main_workflow
            .add_workflow_comp(
                "sub_workflow_comp",
                &sub_comp,
                AddWorkflowCompArgs {
                    inputs_schema: Some(json!({})),
                    ..Default::default()
                },
            )
            .expect("add sub_workflow_comp");
        main_workflow
            .set_end_comp(
                "end",
                &End::default(),
                None,
                None,
                Some(json!({"result": "${sub_workflow_comp.output.out}"})),
                None,
                Some("streaming"),
                None,
            )
            .expect("set end");
        main_workflow
            .add_connection(EdgeSource::Single("start".into()), "sub_workflow_comp")
            .expect("start -> sub_workflow_comp");
        main_workflow
            .add_stream_connection("sub_workflow_comp", "end")
            .expect("sub_workflow_comp =stream> end");

        let chunks = e2e_chunks(&mut main_workflow, json!({}), e2e_session()).await;
        let frames: Vec<(&str, u32, Value)> = chunks
            .iter()
            .map(|c| (c.type_.as_str(), c.index, c.payload.clone()))
            .collect();
        assert_eq!(frames, expected_frames());
    }

    #[tokio::test]
    async fn e2e_cached_stream_feeds_the_batch_edge() {
        // test_sub_workflow_comp.py:177-227 — a stream edge to `end` plus a
        // batch edge through `batch_consumer`; `cache_stream=True` is what
        // makes the merged frames readable as
        // `${sub_workflow_comp.output}`.
        reset_last_invoked_inputs();
        let mut main_workflow = Workflow::new(WorkflowCard::default());
        let sub_comp = SubWorkflowComponent::new(streaming_sub_workflow(), true);
        main_workflow
            .set_start_comp("start", &Start, Some(json!({})), None, None)
            .expect("set start");
        main_workflow
            .add_workflow_comp(
                "sub_workflow_comp",
                &sub_comp,
                AddWorkflowCompArgs {
                    inputs_schema: Some(json!({})),
                    ..Default::default()
                },
            )
            .expect("add sub_workflow_comp");
        main_workflow
            .set_end_comp(
                "end",
                &End::default(),
                None,
                None,
                Some(json!({"result": "${sub_workflow_comp.output.out}"})),
                None,
                Some("streaming"),
                None,
            )
            .expect("set end");
        main_workflow
            .add_workflow_comp(
                "batch_consumer",
                &BatchConsumer,
                AddWorkflowCompArgs {
                    inputs_schema: Some(json!({"result": "${sub_workflow_comp.output}"})),
                    ..Default::default()
                },
            )
            .expect("add batch_consumer");
        main_workflow
            .add_connection(EdgeSource::Single("start".into()), "sub_workflow_comp")
            .expect("start -> sub_workflow_comp");
        main_workflow
            .add_connection(
                EdgeSource::Single("sub_workflow_comp".into()),
                "batch_consumer",
            )
            .expect("sub_workflow_comp -> batch_consumer");
        main_workflow
            .add_connection(EdgeSource::Single("batch_consumer".into()), "end")
            .expect("batch_consumer -> end");
        main_workflow
            .add_stream_connection("sub_workflow_comp", "end")
            .expect("sub_workflow_comp =stream> end");

        let chunks = e2e_chunks(&mut main_workflow, json!({}), e2e_session()).await;
        let frames: Vec<(&str, u32, Value)> = chunks
            .iter()
            .map(|c| (c.type_.as_str(), c.index, c.payload.clone()))
            .collect();
        assert_eq!(frames, expected_frames());

        // The batch consumer saw the merged cache: three frames folded into
        // one string (test_sub_workflow_comp.py:169-175).
        let inputs = last_invoked_inputs();
        let result = inputs.get("result").expect("`result` resolved");
        assert!(result.is_object(), "{result}");
        assert_eq!(
            result.get("out"),
            Some(&json!(
                "transform_stream_1transform_stream_2transform_stream_3"
            ))
        );
    }
}
