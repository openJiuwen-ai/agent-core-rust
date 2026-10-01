//! Vertex — the per-node execution wrapper (Python `graph/vertex.py`).
//!
//! A [`Vertex`] owns one node's component ([`Executable`]) and drives its
//! batch-in execution through the pregel engine: it is simultaneously the
//! node's [`NodeFn`] (Python `__call__`, wired as `PregelNode.func`) and an
//! [`AsyncAtomicNode`] (Python's other base class).
//!
//! # Scope (design §11.7.2 — C15 is part 1 of 3)
//!
//! | Python (`vertex.py`, v0.1.19) | Rust | Phase |
//! |---|---|---|
//! | `__init__` (67-85), `init` (87-112) | [`Vertex::new`]/[`Vertex::uninitialized`] + [`Vertex::init`] | C15 |
//! | `__call__` (364-416) | [`NodeFn`] impl | C15 |
//! | `_atomic_invoke` (418-419) | [`AsyncAtomicNode::atomic_invoke_impl`] impl | C15 |
//! | `call` (660-709) | [`Vertex::call`] | C15 (`mark_producer_done` → phase 4, C19) |
//! | `_run_executable` INVOKE strategy (129-146, 200-236) | [`Vertex::run_executable`] | C15 |
//! | `_run_executable_with_retry` (238-287) | [`Vertex::run_executable_with_retry`] — full loop | C16 |
//! | `_build_timeout_error` (289-330) | [`Vertex::build_timeout_error`] | C16 |
//! | `_run_error_recovery` (332-362) | [`Vertex::run_error_recovery`] | C16 |
//! | `_pre_invoke`/`_post_invoke` minimal (421-432, 542-567) | schema-dict path only | C15 (sanitize / mix-mode extend / `_clear_interactive` → C17) |
//! | `_mark_node_executed`/`_is_component_executed` (530-540) | same | C15 |
//! | trace helpers (809-866) | begin / inputs / outputs / done / error / inner-error | C16 (stream variants → C18) |
//! | `is_done`/`_stream_called`/`_stream_abilities`/`should_handle_message`/`reset` (711-716, 800-807, 868-876) | same | C15 |
//! | `stream_call` (718-798) | — | C18 |
//! | `_pre_stream`/`_post_stream`/`_process_chunk` (569-654) | — | C17/C18 |
//! | `_sanitize_*` family (434-528) | — | C17 |
//!
//! # Divergences (documented)
//!
//! - **Interior mutability**: Python mutates plain attributes (`_call_count`,
//!   `_is_started` Events, …) on a `self` the engine shares across asyncio
//!   tasks; Rust's [`NodeFn`] takes `&self` behind an `Arc`, so every mutable
//!   field is an `Atomic*`/`Mutex` (mirroring the single-threaded asyncio
//!   semantics under `Ordering::SeqCst`).
//! - `is_end_node` is a public Python attribute the graph assembler assigns
//!   (`vertex.is_end_node = True`); Rust spells that
//!   [`set_end_node`](Vertex::set_end_node) + [`is_end_node`](Vertex::is_end_node).
//! - `_source_id` (vertex.py:83) is initialised but never read anywhere in
//!   Python — not ported.
//! - `init` without an executable: Python raises `AttributeError` on
//!   `None.skip_trace()`; the typed form returns `false` (the crash cannot
//!   happen).
//! - `NodeSpec` parse failure maps to `node_config = None` (Python validates
//!   the config at load time, so a malformed spec never reaches the vertex).
//! - Non-object `inputs_schema`/`outputs_schema` (Python: a live transformer
//!   object) is unrepresentable through `serde_json::Value`; JSON configs
//!   cannot carry callables, so the projection path handles every real config
//!   (the `get_inputs_by_transformer` state method exists for programmatic
//!   callers and lands with C17's full `pre_invoke`).
//! - `_stream_done` (`asyncio.Future`) is a held-open oneshot pair: the sender
//!   is kept so an unconsumed receiver stays pending exactly like a Future
//!   nobody resolved. `stream_call` (C18) replaces the pair and resolves it in
//!   its `finally`; `reset` drops both halves (Python cancels + replaces).
//!   A resolved receiver consumed by an earlier `call()` re-awaits as done
//!   (Python re-awaits the same resolved Future).
//! - `mark_producer_done` (vertex.py:705-706) needs the full
//!   [`ActorManager`](crate::graph::stream_actor::ActorManager) streaming
//!   surface, which lands in phase 4 (C19); omitted here, restored there.
//! - Python's `NODE_EXECUTED` payload carries `state` — but `NodeTask` passes
//!   `state=None` (pregel/task.py:150-151), so `inputs` is `null` here too;
//!   `NodeCtx` needs no state field.
//! - Python `__call__` returns `{"source_node_id": [node_id]}`; the Rust
//!   `NodeFn` contract routes via routers, so the return value is dropped.
//! - `NODE_ERROR`'s `error` payload: Python passes the live exception; Rust
//!   serialises `{code, message}` (`BaseError` is not `Clone`).
//! - `__trace_error__`'s `BaseError` form rebuilds the traced copy from
//!   status+message (`BaseError` is not `Clone`); the interrupt form routes
//!   through `trace_interrupt` (the `__trace_error__`/`GraphInterrupt`
//!   bullet below).
//! - `Vertex`'s error `node_id`/`timeout` kwargs ride in
//!   `BaseError::params` (`build_error_with_params`); Python threads them as
//!   `build_error` kwargs.
//! - `run_executable`'s generic-`Exception` wrap
//!   (`WORKFLOW_COMPONENT_EXECUTION_ERROR`, vertex.py:223-233) is
//!   unrepresentable — Rust `on_*` signatures cannot raise foreign exceptions;
//!   the `GraphError::Execution` arm keeps the logging, `Interrupt` keeps the
//!   info-log + re-raise, and `Cancelled`/`RecursionLimit` (no Python
//!   counterpart raised by `on_*`) propagate as ordinary errors. The retry
//!   tests therefore stand "plain exception" stubs in with an error that
//!   already carries `WORKFLOW_COMPONENT_EXECUTION_ERROR` — the status the
//!   Python wrap would have produced.
//! - **Retry-loop error mapping** (vertex.py:246-285): `GraphInterrupt` is
//!   never retried (re-raised) and [`GraphError::Cancelled`] likewise escapes
//!   unretried — Python's `CancelledError` is a `BaseException`, uncaught by
//!   `except (BaseError, Exception)`. [`GraphError::RecursionLimit`] falls
//!   into the generic retry arm because Python's `RecursionError` *is* an
//!   `Exception` subclass.
//! - **Timeout inner-error trace**: on a retried timeout Python traces the
//!   bare `asyncio.TimeoutError` (`str()` is the empty string); Rust has no
//!   exception object and traces the wrapped `WORKFLOW_EXECUTION_TIMEOUT`
//!   error instead — richer, and the only representable form.
//! - **Hooks query protocol** (`_build_timeout_error`/`_run_error_recovery`):
//!   Python passes the live error/session objects as `trigger_until` kwargs
//!   and expects a live `BaseError`/recovery payload back. `EventPayload` is
//!   JSON: the error serialises as `{code, message}` (the `NODE_ERROR` shape)
//!   and the unrepresentable `session`/`cause` kwargs are omitted; a
//!   `component_timeout_error` handler's answer supplies the custom error's
//!   **message** (the status stays the framework default). The full
//!   custom-error protocol lands with the phase-7 Runner bridge.
//! - `__trace_error__` receives any Python exception and the tracer records
//!   interrupts as an INTERRUPTED span (`trace_interrupt`); a multi-interrupt
//!   [`GraphError::Interrupt`] collapses to its first value there — the
//!   tracer's wrapper is single-valued (a Java-port limitation).
//! - `__call__` on an uninitialized vertex: Python would `AttributeError` on
//!   `None.post_commit()` (and again inside the except block); the typed form
//!   returns the same `GRAPH_VERTEX_EXECUTION_ERROR` "node is not initialized"
//!   the `call` path raises.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use serde_json::{json, Map, Value};
use tokio::sync::oneshot;

use crate::common::constants::{CONFIG_KEY, INPUTS_KEY};
use crate::common::exception::{build_error, build_error_with_params, BaseError, StatusCode};
use crate::graph::error::{GraphError, GraphInterrupt};
use crate::graph::executable::{AsyncAtomicNode, Executable};
use crate::graph::hooks::{self, events};
use crate::graph::io::{ComponentAbility, NodeSpec};
use crate::graph::pregel::base::{NodeCtx, NodeFn};
use crate::session::constants::COMP_STREAM_CALL_TIMEOUT_KEY;
use crate::session::internal::{BaseSession, BaseTraceAdapter, NodeSession};
use crate::session::tracer::workflow_utils::{
    trace, trace_component_begin, trace_component_done, trace_component_inputs,
    trace_component_outputs, trace_error, trace_interrupt,
};
use crate::session::utils::get_by_schema;
use crate::store::checkpoint::CheckpointSession;

/// Python `SUB_WORKFLOW_COMPONENT` (vertex.py:30) — components that get their
/// own workflow span manager after inputs are traced.
const SUB_WORKFLOW_COMPONENT: &str = "sub_workflow";

/// Python's `executed_nodes` workflow-state key (vertex.py:532/537).
const EXECUTED_NODES_KEY: &str = "executed_nodes";

/// Python `build_error(status, reason=..., node_id=..., ...)` — the reason is
/// the message, the rest ride in `params`.
fn vertex_error(status: StatusCode, reason: &str, params: &[(&str, Value)]) -> GraphError {
    let mut map = HashMap::new();
    for (k, v) in params {
        map.insert((*k).to_string(), v.clone());
    }
    GraphError::Execution(build_error_with_params(status, reason.to_string(), map))
}

/// Python truthiness for the config-schema checks (`if outputs_schema:`).
fn py_truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().map(|f| f != 0.0).unwrap_or(true),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

/// The per-node execution wrapper (Python `Vertex`, vertex.py:65).
pub struct Vertex {
    node_id: String,
    executable: Option<Arc<dyn Executable>>,
    /// Python `_context` — the `context` kwarg of `init`.
    context: Mutex<Option<Value>>,
    /// Python `_session: NodeSession`.
    session: Mutex<Option<Arc<NodeSession>>>,
    /// Python `_stream_called_timeout` (10 at construction — vertex.py:72;
    /// `init` overwrites it from the env config, builtin default -1).
    stream_called_timeout: Mutex<f64>,
    /// The held-open halves of Python's `_stream_done` Future (module docs).
    stream_done_tx: Mutex<Option<oneshot::Sender<Result<bool, BaseError>>>>,
    stream_done_rx: Mutex<Option<oneshot::Receiver<Result<bool, BaseError>>>>,
    /// Python `Future.done()` — whether the current `stream_done` resolved.
    stream_done_resolved: AtomicBool,
    call_count: AtomicI64,
    stream_call_count: AtomicI64,
    /// Python public attribute `is_end_node`.
    end_node: AtomicBool,
    /// Python `_is_started` Event — `trace_component_begin` already fired.
    is_started: AtomicBool,
    /// Python `_is_call_started` Event — `trace_component_inputs` already
    /// fired (read by `__trace_component_stream_input_send__`, C18).
    is_call_started: AtomicBool,
    node_config: Mutex<Option<NodeSpec>>,
    component_ability: Mutex<Vec<ComponentAbility>>,
    has_stream_call: AtomicBool,
    has_call: AtomicBool,
    /// Python `_is_first_init`.
    is_first_init: AtomicBool,
}

impl Vertex {
    /// Python `Vertex(node_id, executable)`.
    pub fn new(node_id: impl Into<String>, executable: Arc<dyn Executable>) -> Self {
        Self::build(node_id.into(), Some(executable))
    }

    /// Python's `executable=None` default — `Vertex(node_id)`.
    pub fn uninitialized(node_id: impl Into<String>) -> Self {
        Self::build(node_id.into(), None)
    }

    fn build(node_id: String, executable: Option<Arc<dyn Executable>>) -> Self {
        let (tx, rx) = oneshot::channel();
        Self {
            node_id,
            executable,
            context: Mutex::new(None),
            session: Mutex::new(None),
            stream_called_timeout: Mutex::new(10.0),
            stream_done_tx: Mutex::new(Some(tx)),
            stream_done_rx: Mutex::new(Some(rx)),
            stream_done_resolved: AtomicBool::new(false),
            call_count: AtomicI64::new(0),
            stream_call_count: AtomicI64::new(0),
            end_node: AtomicBool::new(false),
            is_started: AtomicBool::new(false),
            is_call_started: AtomicBool::new(false),
            node_config: Mutex::new(None),
            component_ability: Mutex::new(Vec::new()),
            has_stream_call: AtomicBool::new(false),
            has_call: AtomicBool::new(false),
            is_first_init: AtomicBool::new(true),
        }
    }

    pub fn node_id(&self) -> &str {
        &self.node_id
    }

    pub fn executable(&self) -> Option<Arc<dyn Executable>> {
        self.executable.clone()
    }

    /// Python public attribute `is_end_node`.
    pub fn is_end_node(&self) -> bool {
        self.end_node.load(Ordering::SeqCst)
    }

    /// Python `vertex.is_end_node = value` (assigned by the graph assembler).
    pub fn set_end_node(&self, value: bool) {
        self.end_node.store(value, Ordering::SeqCst);
    }

    /// Snapshot of the component abilities (Python `_component_ability`).
    pub fn component_ability(&self) -> Vec<ComponentAbility> {
        self.component_ability
            .lock()
            .ok()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    /// Whether any stream-in ability is declared (Python `_has_stream_call`).
    pub fn has_stream_call(&self) -> bool {
        self.has_stream_call.load(Ordering::SeqCst)
    }

    /// Whether any batch-in ability is declared (Python `_has_call`; read by
    /// the C17 mix-mode logic and the C18 stream-input send gate).
    pub fn has_call(&self) -> bool {
        self.has_call.load(Ordering::SeqCst)
    }

    // ---- init (vertex.py:87-112) ----

    /// Bind the vertex to a session and read its node spec (Python `init`).
    ///
    /// Mirrors the Python field order: NodeSession → context → stream
    /// timeout → node config → abilities → stream flags → first-init log →
    /// `set_mix` → clear `is_started`.
    pub fn init(&self, session: Arc<dyn BaseSession>, context: Option<Value>) -> bool {
        let Some(executable) = self.executable.clone() else {
            // Python: AttributeError on None.skip_trace(); typed form (docs).
            return false;
        };
        let node_session = Arc::new(NodeSession::new(
            session.clone(),
            &self.node_id,
            Some(executable.class_name()),
            executable.skip_trace(),
        ));
        let stream_called_timeout = session
            .config()
            .get_env(COMP_STREAM_CALL_TIMEOUT_KEY)
            .and_then(|v| v.as_f64())
            .unwrap_or(-1.0);
        let node_config = node_session
            .node_config()
            .and_then(|v| serde_json::from_value::<NodeSpec>(v).ok());
        let abilities = node_config
            .as_ref()
            .map(|c| c.abilities.clone())
            .filter(|a| !a.is_empty())
            .unwrap_or_else(|| vec![ComponentAbility::Invoke]);

        if let Ok(mut g) = self.session.lock() {
            *g = Some(node_session);
        }
        if let Ok(mut g) = self.context.lock() {
            *g = context;
        }
        if let Ok(mut g) = self.stream_called_timeout.lock() {
            *g = stream_called_timeout;
        }
        if let Ok(mut g) = self.node_config.lock() {
            *g = node_config;
        }
        if let Ok(mut g) = self.component_ability.lock() {
            *g = abilities;
        }

        let stream_abilities = self.stream_abilities();
        self.has_stream_call
            .store(!stream_abilities.is_empty(), Ordering::SeqCst);
        self.has_call.store(
            self.component_ability().len() > stream_abilities.len(),
            Ordering::SeqCst,
        );

        if self.is_first_init.swap(false, Ordering::SeqCst) {
            let names: Vec<&str> = self.component_ability().iter().map(|a| a.name()).collect();
            log::debug!(
                target: "openjiuwen::graph",
                "Initialized node [{}], abilities is {:?}",
                self.node_id,
                names
            );
        }
        let has_stream_inputs = self.has_stream_call()
            && self
                .node_config_value(|c| {
                    c.stream_io_configs
                        .as_ref()
                        .map(|io| io.inputs_schema.is_some())
                })
                .unwrap_or(false);
        if has_stream_inputs {
            // Python gates on `hasattr(executable, "set_mix")`; the Rust trait
            // always has the probe (default no-op) — call unconditionally.
            executable.set_mix();
        }
        self.is_started.store(false, Ordering::SeqCst);
        true
    }

    // ---- state probes (vertex.py:711-716, 800-807) ----

    /// Python `_stream_abilities` (vertex.py:800-803).
    fn stream_abilities(&self) -> Vec<ComponentAbility> {
        self.component_ability()
            .into_iter()
            .filter(|a| a.is_stream_ability())
            .collect()
    }

    /// Python `should_handle_message` (vertex.py:805-807) — whether this
    /// vertex consumes stream messages (the `StreamConsumer` half, C18).
    pub fn should_handle_message(&self) -> bool {
        !self.stream_abilities().is_empty()
    }

    /// Python `is_done` (vertex.py:711-713).
    pub fn is_done(&self) -> bool {
        let call = self.call_count.load(Ordering::SeqCst);
        let stream = self.stream_call_count.load(Ordering::SeqCst);
        call == stream || call == stream + 1
    }

    /// Python `_stream_called` (vertex.py:715-716).
    pub fn stream_called(&self) -> bool {
        self.stream_call_count.load(Ordering::SeqCst) == self.call_count.load(Ordering::SeqCst) + 1
    }

    /// Python `reset` (vertex.py:868-876). Python is `async` only to await
    /// the cancelled Future — bookkeeping the oneshot drop subsumes, so this
    /// is sync: zero the counters, replace the stream-done pair, clear the
    /// resolved flag.
    pub fn reset(&self) {
        self.call_count.store(0, Ordering::SeqCst);
        self.stream_call_count.store(0, Ordering::SeqCst);
        let (tx, rx) = oneshot::channel();
        if let Ok(mut g) = self.stream_done_rx.lock() {
            *g = Some(rx);
        }
        if let Ok(mut g) = self.stream_done_tx.lock() {
            *g = Some(tx);
        }
        self.stream_done_resolved.store(false, Ordering::SeqCst);
    }

    // ---- call (vertex.py:660-709) ----

    /// Execute the node's batch-in abilities, then wait for its stream-in
    /// half (Python `call`).
    pub async fn call(&self, config: Option<Value>) -> Result<(), GraphError> {
        // 1. check whether init node or not
        let (_session, executable) = self.require_init()?;
        // 2. begin to execute node 'batch-in' abilities
        let is_subgraph = executable.graph_invoker();
        let call_ability: Vec<ComponentAbility> = self
            .component_ability()
            .into_iter()
            .filter(|a| a.is_call_ability())
            .collect();
        let mut current_ability: Option<ComponentAbility> = None;
        let mut failure: Option<GraphError> = None;
        for &ability in &call_ability {
            current_ability = Some(ability);
            if let Err(e) = self
                .run_executable_with_retry(ability, is_subgraph, config.as_ref())
                .await
            {
                failure = Some(e);
                break;
            }
        }
        if failure.is_none() && call_ability.is_empty() {
            self.trace_component_begin().await;
        }
        if let Some(e) = failure {
            // Python `except ExecutionError` (the recoverable BaseError class
            // ≡ `BaseError::Execution`); other errors propagate unlogged.
            if let GraphError::Execution(be) = &e {
                log::error!(
                    target: "openjiuwen::graph",
                    "Node ability call failed, node_id={}, ability={}, error_message={}",
                    self.node_id,
                    current_ability.map(|a| a.name()).unwrap_or("None"),
                    be.message()
                );
            }
            return Err(e);
        }

        // 3. wait for the node's 'stream-in' abilities to finish
        if self.stream_called() {
            let stream_timeout = {
                let t = self
                    .stream_called_timeout
                    .lock()
                    .ok()
                    .map(|g| *g)
                    .unwrap_or(-1.0);
                // Python: `timeout if (timeout and timeout > 0) else None`
                if t > 0.0 {
                    Some(t)
                } else {
                    None
                }
            };
            // A receiver consumed by an earlier call() re-awaits as done.
            let rx = self.stream_done_rx.lock().ok().and_then(|mut g| g.take());
            match rx {
                Some(mut rx) => {
                    let waited = match stream_timeout {
                        Some(secs) => match tokio::time::timeout(
                            std::time::Duration::from_secs_f64(secs),
                            &mut rx,
                        )
                        .await
                        {
                            Ok(res) => res,
                            Err(_elapsed) => {
                                return Err(vertex_error(
                                    StatusCode::GraphVertexStreamCallTimeout,
                                    "stream-in abilities did not finish in time",
                                    &[
                                        ("timeout", json!(stream_timeout)),
                                        ("node_id", json!(self.node_id)),
                                    ],
                                ))
                            }
                        },
                        None => rx.await,
                    };
                    self.stream_done_resolved.store(true, Ordering::SeqCst);
                    match waited {
                        // Python: `if isinstance(result, Exception): raise result`
                        Ok(Ok(true)) => {}
                        Ok(Ok(false)) => {}
                        Ok(Err(e)) => return Err(GraphError::Execution(e)),
                        // Sender dropped without resolving — unreachable while
                        // the vertex holds its sender (module docs).
                        Err(_recv_dropped) => {}
                    }
                }
                None => {}
            }
        } else if self.has_stream_call() && !self.is_end_node() {
            // raise error when has stream call but no stream data in
            return Err(vertex_error(
                StatusCode::GraphVertexStreamCallError,
                "no stream data in",
                &[("node_id", json!(self.node_id))],
            ));
        }
        // Python: `actor_manager().mark_producer_done(node_id)` — restored
        // with the ActorManager streaming surface (phase 4, C19).

        // 4. streaming output sends an end tracer frame with empty outputs.
        self.trace_component_done().await;
        Ok(())
    }

    // ---- execution core ----

    /// Python `_run_executable_with_retry` (vertex.py:238-287) — the full
    /// loop.
    ///
    /// `max_retries` comes from the node spec (0 without one); a negative
    /// budget means "execute once, no retry" (the direct arm, vertex.py:243).
    /// Inside the loop a positive `timeout` wraps each attempt
    /// (`asyncio.wait_for` → `tokio::time::timeout`); a timeout wraps into a
    /// `WORKFLOW_EXECUTION_TIMEOUT` [`BaseError`] so the workflow-level
    /// timeout handler cannot capture it (vertex.py:256-260), and is retried
    /// like any other failure. Each retried failure logs a warning and traces
    /// the inner error ([`Vertex::trace_inner_error`]); an exhausted budget
    /// goes to [`Vertex::run_error_recovery`].
    ///
    /// Error-class mapping (module docs): interrupts and cancellation escape
    /// unretried (Python's `except GraphInterrupt: raise` and
    /// `CancelledError`-is-`BaseException`); everything else — including
    /// [`GraphError::RecursionLimit`], whose Python counterpart
    /// `RecursionError` is an `Exception` subclass — takes the generic arm.
    async fn run_executable_with_retry(
        &self,
        ability: ComponentAbility,
        is_subgraph: bool,
        config: Option<&Value>,
    ) -> Result<bool, GraphError> {
        let max_retries = self.node_config_value(|c| Some(c.max_retries)).unwrap_or(0);
        let timeout = self.node_config_value(|c| Some(c.timeout)).unwrap_or(-1.0);

        if max_retries < 0 {
            return self.run_executable(ability, is_subgraph, config).await;
        }

        for attempt in 0..=(max_retries as usize) {
            let outcome = if timeout < 0.0 {
                self.run_executable(ability, is_subgraph, config).await
            } else {
                match tokio::time::timeout(
                    std::time::Duration::from_secs_f64(timeout),
                    self.run_executable(ability, is_subgraph, config),
                )
                .await
                {
                    Ok(res) => res,
                    Err(_elapsed) => {
                        // Wrap as a BaseError to prevent capture by the
                        // workflow-level timeout handler (vertex.py:257).
                        let wrapped =
                            GraphError::Execution(self.build_timeout_error(timeout).await);
                        if (attempt as i32) < max_retries {
                            log::warn!(
                                target: "openjiuwen::graph",
                                "Node [{}] ability [{}] timed out on attempt {}/{}, will retry",
                                self.node_id,
                                ability.name(),
                                attempt + 1,
                                max_retries + 1
                            );
                            // Python traces the bare TimeoutError; Rust traces
                            // the wrapped error (module docs).
                            self.trace_inner_error(&wrapped).await;
                            continue;
                        }
                        // All retries exhausted → error recovery
                        return self.run_error_recovery(ability, wrapped).await;
                    }
                }
            };
            match outcome {
                Ok(done) => return Ok(done),
                // Never retried: GraphInterrupt (vertex.py:254-255) and
                // cancellation (CancelledError is a BaseException).
                Err(err @ (GraphError::Interrupt(_) | GraphError::Cancelled)) => return Err(err),
                Err(e) => {
                    if (attempt as i32) < max_retries {
                        log::warn!(
                            target: "openjiuwen::graph",
                            "Node [{}] ability [{}] failed on attempt {}/{}, will retry: {}",
                            self.node_id,
                            ability.name(),
                            attempt + 1,
                            max_retries + 1,
                            e
                        );
                        self.trace_inner_error(&e).await;
                        continue;
                    }
                    // All retries exhausted → error recovery
                    return self.run_error_recovery(ability, e).await;
                }
            }
        }
        // Python's trailing `return False` — every loop path returns, so this
        // is unreachable; kept for shape parity.
        Ok(false)
    }

    /// Python `_build_timeout_error` (vertex.py:289-330): ask the callback
    /// framework for a custom timeout error first, else build the default
    /// `WORKFLOW_EXECUTION_TIMEOUT`.
    ///
    /// Python hands the live `asyncio.TimeoutError` (`cause`) and the session
    /// to the handler and expects a live `BaseError` back. `EventPayload` is
    /// JSON, so the protocol here is: a handler answering with a Value
    /// supplies the custom error's **message** (string form; the status stays
    /// the framework default), and the unrepresentable `cause`/`session`
    /// kwargs are omitted (module docs).
    async fn build_timeout_error(&self, timeout: f64) -> BaseError {
        let exception_config = self
            .node_config_value(|c| c.exception_config.clone())
            .and_then(|c| serde_json::to_value(&c).ok())
            .unwrap_or(Value::Null);
        let mut payload = Map::new();
        payload.insert("timeout".to_string(), json!(timeout));
        payload.insert("node_id".to_string(), json!(self.node_id));
        payload.insert("exception_config".to_string(), exception_config);
        if let Some(custom) = hooks::query(events::COMPONENT_TIMEOUT_ERROR, payload).await {
            let message = match &custom {
                Value::String(s) => s.clone(),
                Value::Object(o) => o
                    .get("message")
                    .and_then(|m| m.as_str())
                    .map(str::to_string)
                    .unwrap_or_else(|| custom.to_string()),
                other => other.to_string(),
            };
            return build_error(StatusCode::WorkflowExecutionTimeout, message);
        }
        // Python: msg=None → the template renders against the kwargs params
        // (`timeout`/`node_id`; the `cause` exception object is
        // unrepresentable). An empty message selects the rendered form.
        let params: HashMap<String, Value> = [
            ("timeout", json!(timeout)),
            ("node_id", json!(self.node_id)),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect();
        build_error_with_params(StatusCode::WorkflowExecutionTimeout, String::new(), params)
    }

    /// Python `_run_error_recovery` (vertex.py:332-362) — the path after the
    /// retry budget is exhausted.
    ///
    /// STREAM/TRANSFORM output is not recoverable (re-raise). INVOKE/COLLECT
    /// query the callback framework's `component_error_recovery` handlers: a
    /// handler result is fed through [`Vertex::post_invoke`] and absorbed
    /// (`Ok(true)`); no framework, no handler, or a `None` answer re-raises
    /// (Python's `raise error` tail). Handler exceptions are swallowed by the
    /// hooks port itself (Python wraps the trigger in `try/except`).
    async fn run_error_recovery(
        &self,
        ability: ComponentAbility,
        error: GraphError,
    ) -> Result<bool, GraphError> {
        // STREAM / TRANSFORM: streaming output is not recoverable
        if !matches!(ability, ComponentAbility::Invoke | ComponentAbility::Collect) {
            return Err(error);
        }
        // Read exception config from node spec (set at workflow build time).
        let exception_config = self
            .node_config_value(|c| c.exception_config.clone())
            .and_then(|c| serde_json::to_value(&c).ok())
            .unwrap_or(Value::Null);
        // Python passes the live error/session; the payload serialises the
        // error (`{code, message}` — the NODE_ERROR shape) and omits the
        // session (module docs).
        let error_data = match &error {
            GraphError::Execution(be) => json!({"code": be.code(), "message": be.message()}),
            other => json!({"message": other.to_string()}),
        };
        let mut payload = Map::new();
        payload.insert("error".to_string(), error_data);
        payload.insert("node_id".to_string(), json!(self.node_id));
        payload.insert("ability".to_string(), json!(ability.name()));
        payload.insert("exception_config".to_string(), exception_config);
        if let Some(result) = hooks::query(events::COMPONENT_ERROR_RECOVERY, payload).await {
            self.post_invoke(result).await?;
            return Ok(true);
        }
        // No framework / no handler / handler returned None → raise
        Err(error)
    }

    /// Python `_run_executable` (vertex.py:114-236): mark executed, run the
    /// ability strategy, log by outcome.
    async fn run_executable(
        &self,
        ability: ComponentAbility,
        is_subgraph: bool,
        config: Option<&Value>,
    ) -> Result<bool, GraphError> {
        let outcome = self.run_ability_strategy(ability, is_subgraph, config).await;
        match outcome {
            Ok(()) => {
                log::debug!(
                    target: "openjiuwen::graph",
                    "Succeed to call node [{}] ability [{}]",
                    self.node_id,
                    ability.name()
                );
                Ok(true)
            }
            // Python re-raises GraphInterrupt after an info log (206-212).
            Err(GraphError::Interrupt(err)) => {
                log::info!(
                    target: "openjiuwen::graph",
                    "Interrupt to call node [{}] ability [{}]",
                    self.node_id,
                    ability.name()
                );
                Err(GraphError::Interrupt(err))
            }
            // Python logs + re-raises BaseError (213-222).
            Err(GraphError::Execution(e)) => {
                log::error!(
                    target: "openjiuwen::graph",
                    "Failed to call node [{}] ability [{}], error_code={}, error_msg={}",
                    self.node_id,
                    ability.name(),
                    e.code(),
                    e.message()
                );
                Err(GraphError::Execution(e))
            }
            Err(other) => Err(other),
        }
    }

    /// The strategy dispatch inside Python `_run_executable`'s try block.
    async fn run_ability_strategy(
        &self,
        ability: ComponentAbility,
        is_subgraph: bool,
        config: Option<&Value>,
    ) -> Result<(), GraphError> {
        let (session, executable) = self.require_init()?;
        self.mark_node_executed(&session);
        log::debug!(
            target: "openjiuwen::graph",
            "Begin to call node [{}] ability [{}]",
            self.node_id,
            ability.name()
        );
        match ability {
            // Python `invoke_strategy` (vertex.py:129-146).
            ComponentAbility::Invoke => {
                let mut batch_inputs = self.pre_invoke().await?;
                log::debug!(
                    target: "openjiuwen::graph",
                    "Prepare inputs for [{}] ability [{}], inputs={:?}, is_subgraph={}",
                    self.node_id,
                    ability.name(),
                    batch_inputs,
                    is_subgraph
                );
                if is_subgraph {
                    batch_inputs = json!({
                        INPUTS_KEY: batch_inputs,
                        CONFIG_KEY: config.cloned().unwrap_or(Value::Null),
                    });
                }
                let base: Arc<dyn BaseSession> = session;
                let ctx = self
                    .context
                    .lock()
                    .ok()
                    .and_then(|g| g.clone());
                let results = executable
                    .on_invoke(batch_inputs, base, ctx.as_ref())
                    .await?;
                let results = self.post_invoke(results).await?;
                log::debug!(
                    target: "openjiuwen::graph",
                    "Post-process results for [{}] ability [{}], outputs={:?}, is_subgraph={}",
                    self.node_id,
                    ability.name(),
                    results,
                    is_subgraph
                );
                Ok(())
            }
            // STREAM/COLLECT/TRANSFORM need `_pre_stream`/`_post_stream`
            // (actor-manager streaming) — C17/C18.
            ability => Err(GraphError::Execution(build_error(
                StatusCode::Error,
                format!(
                    "Component ability '{}' is not ported yet: it lands with the \
                     streaming phases (C17/C18) of the vertex port.",
                    ability.name()
                ),
            ))),
        }
    }

    /// Python `_pre_invoke` (vertex.py:421-432) — C15 minimal form: trace
    /// begin, read inputs by schema, trace inputs. The End-node sanitise
    /// branch (429-430) lands in C17.
    async fn pre_invoke(&self) -> Result<Value, GraphError> {
        self.trace_component_begin().await;
        let (session, _executable) = self.require_init()?;
        let inputs_schema = self
            .node_config_value(|c| c.io_configs.as_ref().and_then(|io| io.inputs_schema.clone()));
        // Python: `get_inputs(schema) if schema is not None else None` (the
        // transformer branch is unrepresentable through Value — module docs).
        let inputs = match &inputs_schema {
            Some(schema) if !schema.is_null() => session
                .state()
                .get_inputs(schema)
                .unwrap_or(Value::Null),
            _ => Value::Null,
        };
        self.trace_component_inputs(inputs.clone()).await;
        Ok(inputs)
    }

    /// Python `_post_invoke` (vertex.py:542-567) — C15 minimal form: project
    /// by outputs schema (dropping null-valued keys on non-End nodes),
    /// `set_outputs`, trace outputs. The End mix-mode list-wrap/extend
    /// (552-561) and `_clear_interactive` (566) land in C17.
    async fn post_invoke(&self, results: Value) -> Result<Value, GraphError> {
        let (session, _executable) = self.require_init()?;
        let outputs_schema = self
            .node_config_value(|c| c.io_configs.as_ref().and_then(|io| io.outputs_schema.clone()));
        let results = match &outputs_schema {
            Some(schema) if py_truthy(schema) => {
                let mut projected = get_by_schema(schema, &results).unwrap_or(Value::Null);
                // Python 548-549: non-End nodes drop None-valued outputs
                // (values from unexecuted branch components).
                if !self.is_end_node() {
                    if let Some(obj) = projected.as_object_mut() {
                        obj.retain(|_, v| !v.is_null());
                    }
                }
                projected
            }
            _ => results,
        };
        // (End mix-mode extend → C17.)
        if !results.is_null() {
            session.state().set_outputs(results.clone());
        }
        self.trace_component_outputs(results.clone()).await;
        Ok(results)
    }

    // ---- executed-node bookkeeping (vertex.py:530-540) ----

    /// Python `_mark_node_executed` (vertex.py:535-540).
    fn mark_node_executed(&self, session: &NodeSession) {
        let state = session.state();
        let mut executed = state
            .get_workflow(&Value::String(EXECUTED_NODES_KEY.to_string()))
            .and_then(|v| v.as_array().cloned())
            .unwrap_or_default();
        if executed.iter().any(|v| v.as_str() == Some(self.node_id.as_str())) {
            return;
        }
        executed.push(Value::String(self.node_id.clone()));
        let mut data = Map::new();
        data.insert(EXECUTED_NODES_KEY.to_string(), Value::Array(executed));
        state.update_and_commit_workflow_state(data);
    }

    // ---- tracing (vertex.py:809-866) ----

    /// Python `_trace_enable` (vertex.py:809-811).
    fn trace_enable(&self) -> bool {
        let Some(session) = self.node_session() else {
            return false;
        };
        let Some(executable) = self.executable.clone() else {
            return false;
        };
        session
            .tracer()
            .map(|t| t.workflow_handler_valid())
            .unwrap_or(false)
            && !executable.skip_trace()
    }

    /// Python `__trace_component_begin__` (vertex.py:827-832).
    async fn trace_component_begin(&self) {
        if !self.trace_enable() {
            return;
        }
        if !self.is_started.swap(true, Ordering::SeqCst) {
            if let Some(session) = self.node_session() {
                let adapter = BaseTraceAdapter::new(&*session);
                trace_component_begin(&adapter, Vec::new());
            }
        }
    }

    /// Python `__trace_component_inputs__` (vertex.py:813-820).
    async fn trace_component_inputs(&self, inputs: Value) {
        if !self.trace_enable() {
            return;
        }
        self.is_call_started.store(true, Ordering::SeqCst);
        // Python: `need_send = (not has_stream_call) or stream_done.done()`.
        let need_send =
            !self.has_stream_call() || self.stream_done_resolved.load(Ordering::SeqCst);
        if let Some(session) = self.node_session() {
            let adapter = BaseTraceAdapter::new(&*session);
            trace_component_inputs(&adapter, inputs, need_send);
            if let Some(executable) = self.executable.clone() {
                if executable.component_type() == SUB_WORKFLOW_COMPONENT {
                    if let Some(tracer) = session.tracer() {
                        tracer.register_workflow_span_manager(session.executable_id());
                    }
                }
            }
        }
    }

    /// Python `__trace_component_outputs__` (vertex.py:822-825).
    async fn trace_component_outputs(&self, outputs: Value) {
        if !self.trace_enable() {
            return;
        }
        if let Some(session) = self.node_session() {
            let adapter = BaseTraceAdapter::new(&*session);
            trace_component_outputs(&adapter, outputs);
        }
    }

    /// Python `__trace_component_done__` (vertex.py:834-837).
    async fn trace_component_done(&self) {
        if !self.trace_enable() {
            return;
        }
        if let Some(session) = self.node_session() {
            let adapter = BaseTraceAdapter::new(&*session);
            trace_component_done(&adapter);
        }
    }

    /// Python `__trace_error__` (vertex.py:844-847). Python's `__call__`
    /// hands every `Exception` here — including `GraphInterrupt` (an
    /// `Exception` subclass), which the tracer records as an INTERRUPTED
    /// span rather than an error.
    async fn trace_error(&self, error: &GraphError) {
        if !self.trace_enable() {
            return;
        }
        let Some(session) = self.node_session() else {
            return;
        };
        match error {
            // `BaseError` is not `Clone`; the traced copy is rebuilt from
            // status+message (the fields the trace span records).
            GraphError::Execution(be) => {
                let copy = build_error(be.status(), be.message().to_string());
                let adapter = BaseTraceAdapter::new(&*session);
                trace_error(&adapter, copy);
            }
            // A multi-interrupt collapses to its first value — the tracer's
            // wrapper is single-valued (module docs).
            GraphError::Interrupt(interrupts) => {
                let signal = interrupts
                    .first()
                    .map(|i| GraphInterrupt::with_value(i.clone()))
                    .unwrap_or_default();
                let adapter = BaseTraceAdapter::new(&*session);
                trace_interrupt(&adapter, &signal);
            }
            _ => {}
        }
    }

    /// Python `__trace_inner_error__` (vertex.py:849-860): record a retryable
    /// failure on the component span — `inner_error` plus `current_time`, and
    /// no `end_time` (the span stays open across retries).
    async fn trace_inner_error(&self, error: &GraphError) {
        if !self.trace_enable() {
            return;
        }
        let inner_error_info = match error {
            // Python's BaseError arm: the error's own code/message.
            GraphError::Execution(be) => {
                json!({"error_code": be.code(), "message": be.message()})
            }
            // Python's plain-Exception arm substitutes
            // WORKFLOW_COMPONENT_EXECUTION_ERROR + str(e). Rust's typed
            // surface has no foreign exceptions, so this arm fires only for
            // the engine's own control-flow errors.
            other => json!({
                "error_code": StatusCode::WorkflowComponentExecutionError.code(),
                "message": other.to_string(),
            }),
        };
        let Some(session) = self.node_session() else {
            return;
        };
        let data = json!({
            "inner_error": inner_error_info,
            // Python `datetime.now(timezone.utc).isoformat()` — microsecond
            // precision, explicit +00:00 offset.
            "current_time": chrono::Utc::now()
                .to_rfc3339_opts(chrono::SecondsFormat::Micros, false),
        });
        let adapter = BaseTraceAdapter::new(&*session);
        trace(&adapter, data);
    }

    // ---- small helpers ----

    fn node_session(&self) -> Option<Arc<NodeSession>> {
        self.session.lock().ok().and_then(|g| g.clone())
    }

    /// Python's None-check pair from `call` (vertex.py:662), as a `Result`.
    fn require_init(&self) -> Result<(Arc<NodeSession>, Arc<dyn Executable>), GraphError> {
        match self.initialized() {
            Some(pair) => Ok(pair),
            None => Err(vertex_error(
                StatusCode::GraphVertexExecutionError,
                "node is not initialized",
                &[("node_id", json!(self.node_id))],
            )),
        }
    }

    fn initialized(&self) -> Option<(Arc<NodeSession>, Arc<dyn Executable>)> {
        let session = self.node_session()?;
        let executable = self.executable.clone()?;
        Some((session, executable))
    }

    /// Read a field off the parsed node spec (None when absent/unparsed).
    fn node_config_value<T>(&self, f: impl FnOnce(&NodeSpec) -> Option<T>) -> Option<T> {
        self.node_config
            .lock()
            .ok()
            .and_then(|g| g.as_ref().and_then(|c| f(c)))
    }

    /// Python's `__call__` body (vertex.py:364-412) without the `finally`.
    async fn call_node(&self, ctx: &NodeCtx<'_>) -> Result<(), GraphError> {
        log::debug!(
            target: "openjiuwen::graph",
            "Begin to call batch-in node [{}]",
            self.node_id
        );
        // NodeTask passes `state=None` (pregel/task.py:150-151), so the
        // NODE_EXECUTED `inputs` field is null in Python too (module docs).
        let config = serde_json::to_value(ctx.config).ok();
        let run: Result<(), GraphError> = match self.initialized() {
            Some((session, executable)) => {
                if executable.post_commit() {
                    // Python: `await self.atomic_invoke(config=config, session=…)`.
                    let mut kwargs = Map::new();
                    kwargs.insert(
                        "config".to_string(),
                        config.clone().unwrap_or(Value::Null),
                    );
                    let base: Arc<dyn BaseSession> = session;
                    AsyncAtomicNode::atomic_invoke(self, Some(base), &kwargs)
                        .await
                        .map(|_| ())
                } else {
                    self.call(config.clone()).await
                }
            }
            None => Err(vertex_error(
                StatusCode::GraphVertexExecutionError,
                "node is not initialized",
                &[("node_id", json!(self.node_id))],
            )),
        };
        let graph_id = self
            .node_session()
            .map(|ns| ns.workflow_id().to_string())
            .unwrap_or_default();
        match run {
            Ok(()) => {
                let node_output = self.node_session().and_then(|ns| {
                    ns.state().get(&Value::String(self.node_id.clone()))
                });
                let abilities: Vec<&str> =
                    self.component_ability().iter().map(|a| a.name()).collect();
                let mut payload = Map::new();
                payload.insert("node_id".to_string(), json!(self.node_id));
                payload.insert("ability".to_string(), json!(abilities));
                payload.insert("graph_id".to_string(), json!(graph_id));
                payload.insert("inputs".to_string(), Value::Null);
                payload.insert("outputs".to_string(), node_output.unwrap_or(Value::Null));
                hooks::emit(events::NODE_EXECUTED, payload).await;
                // Python returns {"source_node_id": [node_id]}; the Rust
                // NodeFn routes via routers (module docs).
                Ok(())
            }
            Err(e) => {
                self.trace_error(&e).await;
                match &e {
                    GraphError::Execution(be) => log::error!(
                        target: "openjiuwen::graph",
                        "Failed to call batch-in node [{}], error_code={}, error_msg={}",
                        self.node_id,
                        be.code(),
                        be.message()
                    ),
                    GraphError::Interrupt(_) => log::info!(
                        target: "openjiuwen::graph",
                        "Interrupt to call batch-in node [{}]",
                        self.node_id
                    ),
                    other => log::error!(
                        target: "openjiuwen::graph",
                        "Failed to call batch-in node [{}]: {}",
                        self.node_id,
                        other
                    ),
                }
                if !e.is_interrupt() {
                    let mut payload = Map::new();
                    payload.insert("node_id".to_string(), json!(self.node_id));
                    payload.insert("graph_id".to_string(), json!(graph_id));
                    // Python passes the live exception; Rust serialises it.
                    let err_data = match &e {
                        GraphError::Execution(be) => {
                            json!({"code": be.code(), "message": be.message()})
                        }
                        other => json!({"message": other.to_string()}),
                    };
                    payload.insert("error".to_string(), err_data);
                    hooks::emit(events::NODE_ERROR, payload).await;
                }
                Err(e)
            }
        }
    }
}

// ---- NodeFn (Python `__call__` as the pregel node body) ----

#[async_trait]
impl NodeFn for Vertex {
    /// Python `__call__` (vertex.py:364-416). The `finally` block
    /// (`_call_count += 1`, clear both Events) runs on every path.
    async fn call(&self, ctx: NodeCtx<'_>) -> Result<(), GraphError> {
        let result = self.call_node(&ctx).await;
        self.call_count.fetch_add(1, Ordering::SeqCst);
        self.is_started.store(false, Ordering::SeqCst);
        self.is_call_started.store(false, Ordering::SeqCst);
        result
    }
}

// ---- AsyncAtomicNode (Python `_atomic_invoke`) ----

#[async_trait]
impl AsyncAtomicNode for Vertex {
    /// Python `_atomic_invoke` (vertex.py:418-419):
    /// `return await self.call(kwargs.get("config", None))` — the wrapped
    /// `call` returns None, so this yields `null`.
    async fn atomic_invoke_impl(
        &self,
        _session: Arc<dyn BaseSession>,
        kwargs: &Map<String, Value>,
    ) -> Result<Value, GraphError> {
        self.call(kwargs.get("config").cloned()).await?;
        Ok(Value::Null)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::error::Interrupt;
    use crate::graph::pregel::config::PregelConfig;
    use crate::session::callback::CallbackManager;
    use crate::session::internal::WorkflowSession;
    use crate::session::state_traits::InMemoryState;
    use crate::session::stream_emitter::StreamWriterManager;
    use crate::session::tracer::tracer::Tracer;

    // ---- fixtures (test_vertex_retry.py:_StubExecutable / _make_session) ----

    /// Records every `on_invoke` payload (the Python stub's AsyncMock).
    /// `delay_secs` sleeps inside `on_invoke` before the payload fn runs —
    /// the timeout-path stand-in for a slow component (the entry is recorded
    /// before the sleep, so a timeout-cancelled attempt still counts).
    struct StubExecutable {
        invoke_fn: Box<dyn Fn(Value) -> Result<Value, GraphError> + Send + Sync>,
        skip_trace: bool,
        graph_invoker: bool,
        post_commit: bool,
        component_type: &'static str,
        delay_secs: Option<f64>,
        mix_set: AtomicBool,
        invoked: Mutex<Vec<Value>>,
    }

    impl StubExecutable {
        fn echo() -> Arc<Self> {
            Arc::new(Self::with_fn(|inputs| Ok(inputs)))
        }
        fn with_fn(
            f: impl Fn(Value) -> Result<Value, GraphError> + Send + Sync + 'static,
        ) -> Self {
            Self {
                invoke_fn: Box::new(f),
                skip_trace: false,
                graph_invoker: false,
                post_commit: true,
                component_type: "",
                delay_secs: None,
                mix_set: AtomicBool::new(false),
                invoked: Mutex::new(Vec::new()),
            }
        }
        fn arc(self) -> Arc<Self> {
            Arc::new(self)
        }
        fn invoked(&self) -> Vec<Value> {
            self.invoked.lock().expect("lock").clone()
        }
    }

    #[async_trait]
    impl Executable for StubExecutable {
        async fn on_invoke(
            &self,
            inputs: Value,
            _session: Arc<dyn BaseSession>,
            _ctx: Option<&Value>,
        ) -> Result<Value, GraphError> {
            self.invoked.lock().expect("lock").push(inputs.clone());
            if let Some(secs) = self.delay_secs {
                tokio::time::sleep(std::time::Duration::from_secs_f64(secs)).await;
            }
            (self.invoke_fn)(inputs)
        }
        fn skip_trace(&self) -> bool {
            self.skip_trace
        }
        fn graph_invoker(&self) -> bool {
            self.graph_invoker
        }
        fn post_commit(&self) -> bool {
            self.post_commit
        }
        fn component_type(&self) -> &str {
            self.component_type
        }
        fn class_name(&self) -> &str {
            "StubExecutable"
        }
        fn set_mix(&self) {
            self.mix_set.store(true, Ordering::SeqCst);
        }
    }

    /// `_make_session`: a real `WorkflowSession` whose config carries the
    /// node's spec (Python: WorkflowConfig + WorkflowSpec + NodeSpec).
    fn make_session(node_id: &str, spec: Value) -> Arc<WorkflowSession> {
        let state = Arc::new(InMemoryState::create_empty());
        let session = Arc::new(WorkflowSession::new(
            Some("test_wf"),
            None,
            None,
            Some(state),
            None,
        ));
        session
            .config()
            .add_workflow_config(
                "test_wf",
                json!({"card": {"name": "test"}, "spec": {"comp_configs": {node_id: spec}}}),
            )
            .expect("add_workflow_config");
        session
    }

    /// The Python fixture's default spec: empty io configs, INVOKE, retries 0.
    fn invoke_spec() -> Value {
        json!({"io_configs": {}, "abilities": ["invoke"], "max_retries": 0})
    }

    /// `_make_vertex`'s spec with a parameterised retry budget.
    fn retry_spec(max_retries: i32) -> Value {
        json!({"io_configs": {}, "abilities": ["invoke"], "max_retries": max_retries})
    }

    /// Python's `_flaky_invoke` — fails the first `fail_before` attempts with
    /// a `WORKFLOW_COMPONENT_EXECUTION_ERROR` (the "RuntimeError" stand-in —
    /// the status Python's `_run_executable` wrap produces; module docs),
    /// then succeeds.
    fn flaky(fail_before: i64, reason: &'static str) -> StubExecutable {
        let counter = Arc::new(AtomicI64::new(0));
        StubExecutable::with_fn(move |_| {
            let n = counter.fetch_add(1, Ordering::SeqCst) + 1;
            if n < fail_before {
                Err(GraphError::Execution(build_error(
                    StatusCode::WorkflowComponentExecutionError,
                    reason,
                )))
            } else {
                Ok(json!({"result": "ok"}))
            }
        })
    }

    /// Python's `AsyncMock(side_effect=...)` — every attempt fails.
    fn always_fails(reason: &'static str) -> StubExecutable {
        StubExecutable::with_fn(move |_| {
            Err(GraphError::Execution(build_error(
                StatusCode::WorkflowComponentExecutionError,
                reason,
            )))
        })
    }

    fn make_vertex(node_id: &str, spec: Value, executable: Arc<StubExecutable>) -> Vertex {
        let vertex = Vertex::new(node_id, executable);
        let session: Arc<dyn BaseSession> = make_session(node_id, spec);
        assert!(vertex.init(session, None));
        vertex
    }

    /// A `NodeCtx` over a leaked default `PregelConfig` (NodeCtx borrows its
    /// config; the tests don't care about its contents).
    fn node_ctx() -> NodeCtx<'static> {
        let config: &'static PregelConfig = Box::leak(Box::new(PregelConfig::default()));
        NodeCtx {
            config,
            node_name: "test_node",
            version: 1,
        }
    }

    /// The Python tests' `session.set_tracer(MagicMock())` equivalent: a real
    /// `Tracer` (root workflow handler registered by `init`, so
    /// `workflow_handler_valid()` holds) wired onto the session before
    /// `init`. The Python tests mock `TracerWorkflowUtils`; the Rust tests
    /// let the real utils run and assert on the recorded span instead.
    fn make_traced_vertex(
        node_id: &str,
        spec: Value,
        executable: Arc<StubExecutable>,
    ) -> (Vertex, Arc<Tracer>) {
        let cm = Arc::new(CallbackManager::new());
        let swm = Arc::new(StreamWriterManager::new(None));
        let tracer = Arc::new(Tracer::new());
        tracer.init(Arc::clone(&swm), Arc::clone(&cm));
        let state = Arc::new(InMemoryState::create_empty());
        let mut session = WorkflowSession::new(Some("test_wf"), None, None, Some(state), Some(cm));
        session.set_tracer(Arc::clone(&tracer));
        let session = Arc::new(session);
        session
            .config()
            .add_workflow_config(
                "test_wf",
                json!({"card": {"name": "test"}, "spec": {"comp_configs": {node_id: spec}}}),
            )
            .expect("add_workflow_config");
        let vertex = Vertex::new(node_id, executable);
        assert!(vertex.init(session, None));
        (vertex, tracer)
    }

    /// The component span a traced vertex records (NodeSession over a root
    /// WorkflowSession: `executable_id = node_id`, `parent_id = ""`).
    fn component_span(tracer: &Tracer, node_id: &str) -> crate::session::tracer::span::TraceWorkflowSpan {
        tracer
            .get_workflow_span(node_id, "")
            .expect("component span recorded")
    }

    /// The `on_invoke_data` entries carrying an `inner_error` record (what
    /// the Python tests read off the mocked `TracerWorkflowUtils.trace`).
    fn inner_error_records(span: &crate::session::tracer::span::TraceWorkflowSpan) -> Vec<Value> {
        span.base
            .on_invoke_data
            .as_ref()
            .map(|list| {
                list.iter()
                    .filter(|d| d.get("inner_error").is_some())
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }

    // ---- init (vertex.py:87-112) ----

    #[test]
    fn init_reads_node_spec_abilities_and_stream_flags() {
        let exe = StubExecutable::echo();
        let vertex = make_vertex(
            "n1",
            json!({
                "io_configs": {"inputs_schema": {"q": "${src.out}"}},
                "abilities": [["invoke", "batch in, batch out"]],
                "max_retries": 2,
                "timeout": 1.5,
            }),
            exe.clone(),
        );
        assert_eq!(
            vertex.component_ability(),
            vec![ComponentAbility::Invoke]
        );
        assert!(vertex.has_call());
        assert!(!vertex.has_stream_call());
        assert!(!vertex.should_handle_message());
    }

    #[test]
    fn init_without_config_defaults_to_invoke() {
        let exe = StubExecutable::echo();
        // No workflow config for this node at all → default [INVOKE].
        let vertex = Vertex::new("n2", exe.clone());
        let session: Arc<dyn BaseSession> = make_session("other_node", invoke_spec());
        assert!(vertex.init(session, None));
        assert_eq!(
            vertex.component_ability(),
            vec![ComponentAbility::Invoke]
        );
    }

    #[test]
    fn init_collect_only_marks_stream_vertex() {
        let exe = StubExecutable::echo();
        let vertex = make_vertex(
            "n3",
            json!({"abilities": ["collect"], "max_retries": 0}),
            exe.clone(),
        );
        assert!(vertex.has_stream_call());
        assert!(!vertex.has_call());
        assert!(vertex.should_handle_message());
        assert_eq!(vertex.stream_abilities(), vec![ComponentAbility::Collect]);
    }

    #[test]
    fn init_without_executable_returns_false() {
        // Python: executable=None → init raises AttributeError; typed false.
        let vertex = Vertex::uninitialized("n4");
        let session: Arc<dyn BaseSession> = make_session("n4", invoke_spec());
        assert!(!vertex.init(session, None));
    }

    #[test]
    fn init_sets_mix_when_stream_inputs_present() {
        let exe = StubExecutable::echo();
        let _vertex = make_vertex(
            "n5",
            json!({
                "abilities": ["invoke", "collect"],
                "stream_io_configs": {"inputs_schema": {"s": "${src.out}"}},
            }),
            exe.clone(),
        );
        assert!(exe.mix_set.load(Ordering::SeqCst));
        // and not when there is no stream inputs schema:
        let exe2 = StubExecutable::echo();
        let _vertex2 = make_vertex(
            "n5b",
            json!({"abilities": ["invoke", "collect"]}),
            exe2.clone(),
        );
        assert!(!exe2.mix_set.load(Ordering::SeqCst));
    }

    // ---- counters (vertex.py:711-716) ----

    #[test]
    fn is_done_and_stream_called_arithmetic() {
        let exe = StubExecutable::echo();
        let vertex = make_vertex("n6", invoke_spec(), exe);
        // 0/0: call == stream → done, not stream_called
        assert!(vertex.is_done());
        assert!(!vertex.stream_called());
        // 1/0: call == stream + 1 → still done
        vertex.call_count.fetch_add(1, Ordering::SeqCst);
        assert!(vertex.is_done());
        assert!(!vertex.stream_called());
        // 1/2: stream == call + 1 → stream_called
        vertex.stream_call_count.fetch_add(2, Ordering::SeqCst);
        assert!(vertex.stream_called());
        assert!(!vertex.is_done());
    }

    #[test]
    fn reset_zeroes_counters_and_replaces_stream_done() {
        let exe = StubExecutable::echo();
        let vertex = make_vertex("n7", invoke_spec(), exe);
        vertex.call_count.store(3, Ordering::SeqCst);
        vertex.stream_call_count.store(2, Ordering::SeqCst);
        vertex.reset();
        assert!(vertex.is_done()); // 0 == 0
        assert!(!vertex.stream_called());
        assert!(!vertex.stream_done_resolved.load(Ordering::SeqCst));
    }

    // ---- call (vertex.py:660-709) ----

    #[tokio::test]
    async fn call_errors_when_not_initialized() {
        // port of test_call_raises_when_not_initialized
        let vertex = Vertex::uninitialized("uninit_node");
        let err = vertex.call(None).await.expect_err("not initialized");
        let GraphError::Execution(e) = &err else {
            panic!("expected Execution error, got {err:?}")
        };
        assert_eq!(e.status(), StatusCode::GraphVertexExecutionError);
        assert!(e.message().contains("node is not initialized"), "{e}");
    }

    #[tokio::test]
    async fn call_invoke_smoke_sets_outputs_and_executed_nodes() {
        let exe = StubExecutable::with_fn(|_| Ok(json!({"output": "hi"}))).arc();
        let vertex = make_vertex("test_node", invoke_spec(), exe.clone());
        // Through NodeFn (Python `vertex(state, config)`): post_commit →
        // atomic_invoke → commit_cmp, which is what makes the buffered
        // set_outputs visible (both ports buffer in `update_by_id`).
        let ctx = node_ctx();
        NodeFn::call(&vertex, ctx).await.expect("node call");
        // on_invoke ran once, with null inputs (no inputs_schema)
        assert_eq!(exe.invoked(), vec![Value::Null]);
        let session = vertex.node_session().expect("session");
        // executed_nodes recorded in the shared workflow partition
        // (Python `_mark_node_executed` / `_is_component_executed`)
        let executed = session
            .state()
            .get_workflow(&Value::String(EXECUTED_NODES_KEY.to_string()));
        assert_eq!(executed, Some(json!(["test_node"])));
        // outputs landed in the io partition
        let outputs = session.state().get_outputs(None);
        assert_eq!(outputs, Some(json!({"output": "hi"})));
        // trace done reached (no tracer wired → helpers no-op)
    }

    #[tokio::test]
    async fn call_collect_only_end_node_ok_non_end_errors() {
        let spec = json!({"abilities": ["collect"], "max_retries": 0});
        // End node: empty call-ability list → trace begin only → Ok
        let exe = StubExecutable::echo();
        let vertex = make_vertex("n8", spec.clone(), exe.clone());
        vertex.set_end_node(true);
        vertex.call(None).await.expect("end node collect-only ok");
        assert!(exe.invoked().is_empty()); // no batch ability ran

        // Non-End: has stream call but no stream data in → error
        let exe2 = StubExecutable::echo();
        let vertex2 = make_vertex("n8b", spec, exe2);
        let err = vertex2.call(None).await.expect_err("no stream data in");
        let GraphError::Execution(e) = &err else {
            panic!("expected Execution error, got {err:?}")
        };
        assert_eq!(e.status(), StatusCode::GraphVertexStreamCallError);
        assert!(e.message().contains("no stream data in"), "{e}");
    }

    #[tokio::test]
    async fn call_errors_when_ability_not_ported() {
        // A STREAM-declared vertex hits the C17/C18 not-yet-ported arm.
        let exe = StubExecutable::echo();
        let vertex = make_vertex(
            "n9",
            json!({"abilities": ["stream"], "max_retries": 0}),
            exe.clone(),
        );
        let err = vertex.call(None).await.expect_err("stream not ported");
        assert!(
            err.to_string().contains("not ported yet"),
            "{err}"
        );
    }

    // ---- retry / timeout / recovery (vertex.py:238-362; test_vertex_retry.py) ----

    #[tokio::test]
    async fn call_succeeds_without_retry() {
        // port of test_call_succeeds_without_retry
        let exe = StubExecutable::with_fn(|_| Ok(json!({"result": "ok"}))).arc();
        let vertex = make_vertex("test_node", retry_spec(0), exe.clone());
        vertex.call(None).await.expect("call");
        assert_eq!(exe.invoked().len(), 1);
    }

    #[tokio::test]
    async fn call_retries_on_exception_and_succeeds() {
        // port of test_call_retries_on_exception_and_succeeds
        let exe = flaky(3, "transient failure").arc();
        let vertex = make_vertex("test_node", retry_spec(2), exe.clone());
        vertex.call(None).await.expect("call");
        assert_eq!(exe.invoked().len(), 3);
    }

    #[tokio::test]
    async fn call_retries_exhausted_raises() {
        // port of test_call_retries_exhausted_raises — the propagated error
        // carries WORKFLOW_COMPONENT_EXECUTION_ERROR (Python's wrap produces
        // it; the Rust stand-in raises it directly — module docs), and both
        // budgeted attempts ran before the raise.
        let exe = always_fails("persistent failure").arc();
        let vertex = make_vertex("test_node", retry_spec(1), exe.clone());
        let err = vertex.call(None).await.expect_err("exhausted");
        let GraphError::Execution(e) = &err else {
            panic!("expected Execution error, got {err:?}")
        };
        assert_eq!(
            e.code(),
            StatusCode::WorkflowComponentExecutionError.code()
        );
        assert_eq!(exe.invoked().len(), 2);
    }

    #[tokio::test]
    async fn call_no_retry_when_max_retries_zero() {
        // port of test_call_no_retry_when_max_retries_zero
        let exe = always_fails("fail").arc();
        let vertex = make_vertex("test_node", retry_spec(0), exe.clone());
        let err = vertex.call(None).await.expect_err("no retry");
        assert!(err.to_string().contains("fail"), "{err}");
        assert_eq!(exe.invoked().len(), 1);
    }

    #[tokio::test]
    async fn call_base_error_retried() {
        // port of test_call_base_error_retried — a BaseError retries like any
        // other failure and the vertex still succeeds.
        let exe = flaky(2, "retryable").arc();
        let vertex = make_vertex("test_node", retry_spec(2), exe.clone());
        vertex.call(None).await.expect("call");
        assert_eq!(exe.invoked().len(), 2);
    }

    #[tokio::test]
    async fn call_timeout_wraps_and_retries_to_recovery() {
        // Rust-side bonus (no Python counterpart in test_vertex_retry.py — a
        // real-clock asyncio.wait_for test is too slow there): a slow
        // component under a per-node timeout wraps into
        // WORKFLOW_EXECUTION_TIMEOUT, retries once, then exhausts into
        // recovery (no handler installed → re-raise).
        let mut stub = StubExecutable::with_fn(|_| Ok(json!({"result": "ok"})));
        stub.delay_secs = Some(30.0);
        let exe = stub.arc();
        let (vertex, tracer) = make_traced_vertex(
            "test_node",
            json!({"io_configs": {}, "abilities": ["invoke"], "max_retries": 1, "timeout": 0.1}),
            exe.clone(),
        );
        let err = vertex.call(None).await.expect_err("timeout");
        let GraphError::Execution(e) = &err else {
            panic!("expected Execution error, got {err:?}")
        };
        assert_eq!(e.status(), StatusCode::WorkflowExecutionTimeout);
        // both attempts entered on_invoke (entries are recorded before the
        // sleep, so a timeout-cancelled attempt still counts)
        assert_eq!(exe.invoked().len(), 2);
        // the retried (first) attempt traced its inner error — the *wrapped*
        // error (module docs: Python traces the bare TimeoutError). The
        // exhausted attempt goes straight to recovery without a trace
        // (vertex.py:271-272), so one record for max_retries=1.
        let span = component_span(&tracer, "test_node");
        let inner = inner_error_records(&span);
        assert_eq!(inner.len(), 1);
        for d in &inner {
            assert_eq!(
                d["inner_error"]["error_code"],
                json!(StatusCode::WorkflowExecutionTimeout.code())
            );
        }
    }

    #[tokio::test]
    async fn inner_error_traced_on_retry_with_runtime_error() {
        // port of test_inner_error_traced_on_retry_with_runtime_error — the
        // Python tests read the mocked TracerWorkflowUtils.trace; the Rust
        // port asserts on the recorded component span.
        let exe = flaky(3, "transient failure").arc();
        let (vertex, tracer) = make_traced_vertex("test_node", retry_spec(2), exe.clone());
        vertex.call(None).await.expect("call");
        let span = component_span(&tracer, "test_node");
        let inner = inner_error_records(&span);
        assert_eq!(inner.len(), 2);
        for d in &inner {
            assert_eq!(
                d["inner_error"]["error_code"],
                json!(StatusCode::WorkflowComponentExecutionError.code())
            );
            assert!(d["inner_error"]["message"]
                .as_str()
                .expect("message string")
                .contains("transient failure"));
            assert!(d.get("current_time").is_some());
        }
    }

    #[tokio::test]
    async fn inner_error_traced_on_retry_with_base_error() {
        // port of test_inner_error_traced_on_retry_with_base_error
        let exe = flaky(2, "retryable").arc();
        let (vertex, tracer) = make_traced_vertex("test_node", retry_spec(2), exe.clone());
        vertex.call(None).await.expect("call");
        let span = component_span(&tracer, "test_node");
        let inner = inner_error_records(&span);
        assert_eq!(inner.len(), 1);
        let d = &inner[0];
        assert_eq!(
            d["inner_error"]["error_code"],
            json!(StatusCode::WorkflowComponentExecutionError.code())
        );
        assert!(d["inner_error"]["message"]
            .as_str()
            .expect("message string")
            .contains("retryable"));
    }

    #[tokio::test]
    async fn inner_error_current_time_recorded_without_end_time() {
        // port of test_inner_error_current_time_recorded_without_end_time
        let exe = flaky(3, "transient failure").arc();
        let (vertex, tracer) = make_traced_vertex("test_node", retry_spec(2), exe.clone());
        vertex.call(None).await.expect("call");
        let span = component_span(&tracer, "test_node");
        let inner = inner_error_records(&span);
        assert!(!inner.is_empty());
        for d in &inner {
            assert!(d.get("current_time").is_some());
            // the span stays open across retries — no end_time in the record
            assert!(d.get("end_time").is_none());
        }
    }

    #[tokio::test]
    async fn graph_interrupt_no_inner_error_traced() {
        // port of test_graph_interrupt_no_inner_error_traced — via `call()`
        // (the `__call__` trace_error path is never entered, matching the
        // Python test's entry point).
        let exe = StubExecutable::with_fn(|_| {
            Err(GraphError::Interrupt(vec![Interrupt::new(json!(
                "wait_user_inputs"
            ))]))
        })
        .arc();
        let (vertex, tracer) = make_traced_vertex("test_node", retry_spec(3), exe.clone());
        let err = vertex.call(None).await.expect_err("interrupt propagates");
        assert!(err.is_interrupt());
        assert_eq!(exe.invoked().len(), 1);
        let span = component_span(&tracer, "test_node");
        // no inner_error record; trace_error not called (no span error)
        assert!(inner_error_records(&span).is_empty());
        assert!(span.base.error.is_none());
    }

    #[tokio::test]
    async fn no_inner_error_traced_when_skip_trace() {
        // port of test_no_inner_error_traced_when_skip_trace — skip_trace
        // disables every trace helper, so no span is ever created.
        let mut stub = flaky(3, "transient failure");
        stub.skip_trace = true;
        let (vertex, tracer) = make_traced_vertex("test_node", retry_spec(2), stub.arc());
        vertex.call(None).await.expect("call");
        assert!(tracer.get_workflow_span("test_node", "").is_none());
    }

    /// The Python tests' `vertex({"source_node_id": []}, None)` shape: a
    /// non-post-commit stub through the NodeFn entry (where `__trace_error__`
    /// fires), with a tracer wired.
    async fn run_node_fn_traced(
        spec: Value,
        stub: StubExecutable,
    ) -> (Result<(), GraphError>, Arc<Tracer>) {
        let (vertex, tracer) = make_traced_vertex("test_node", spec, stub.arc());
        let ctx = node_ctx();
        let result = NodeFn::call(&vertex, ctx).await;
        (result, tracer)
    }

    #[tokio::test]
    async fn trace_error_recorded_when_max_retries_gt_zero() {
        // port of test_trace_error_no_inner_error_when_max_retries_gt_zero —
        // trace_error fires once the retries are exhausted (the Rust
        // signature has no inner_error side-channel; the Python test asserts
        // that kwarg's absence).
        let mut stub = always_fails("persistent failure");
        stub.post_commit = false;
        let (result, tracer) = run_node_fn_traced(retry_spec(1), stub).await;
        assert!(result.is_err());
        let span = component_span(&tracer, "test_node");
        assert!(span.base.error.is_some());
    }

    #[tokio::test]
    async fn trace_error_recorded_when_max_retries_zero() {
        // port of test_trace_error_no_inner_error_when_max_retries_zero
        let mut stub = always_fails("fail");
        stub.post_commit = false;
        let (result, tracer) = run_node_fn_traced(retry_spec(0), stub).await;
        assert!(result.is_err());
        let span = component_span(&tracer, "test_node");
        assert!(span.base.error.is_some());
    }

    #[tokio::test]
    async fn trace_error_recorded_with_base_error() {
        // port of test_trace_error_no_inner_error_with_base_error (the Rust
        // stand-in raises the BaseError form directly)
        let mut stub = always_fails("base error");
        stub.post_commit = false;
        let (result, tracer) = run_node_fn_traced(retry_spec(1), stub).await;
        assert!(result.is_err());
        let span = component_span(&tracer, "test_node");
        assert!(span.base.error.is_some());
    }

    #[tokio::test]
    async fn trace_error_not_recorded_when_retry_succeeds() {
        // port of test_trace_error_not_called_when_retry_succeeds
        let mut stub = flaky(2, "transient failure");
        stub.post_commit = false;
        let (result, tracer) = run_node_fn_traced(retry_spec(2), stub).await;
        result.expect("retry succeeds");
        let span = component_span(&tracer, "test_node");
        assert!(span.base.error.is_none());
    }

    // ---- NodeFn / __call__ (vertex.py:364-416) ----

    #[tokio::test]
    async fn node_fn_post_commit_drives_atomic_path() {
        let exe = StubExecutable::with_fn(|_| Ok(json!({"ok": 1}))).arc();
        let vertex = make_vertex("test_node", invoke_spec(), exe.clone());
        assert!(exe.post_commit());
        let ctx = node_ctx();
        NodeFn::call(&vertex, ctx).await.expect("node call");
        assert_eq!(exe.invoked().len(), 1);
        // finally: call_count incremented
        assert_eq!(vertex.call_count.load(Ordering::SeqCst), 1);
        assert!(vertex.is_done());
    }

    #[tokio::test]
    async fn node_fn_non_post_commit_calls_directly() {
        let mut stub = StubExecutable::with_fn(|_| Ok(json!({"ok": 1})));
        stub.post_commit = false;
        let exe = stub.arc();
        let vertex = make_vertex("test_node", invoke_spec(), exe.clone());
        let ctx = node_ctx();
        NodeFn::call(&vertex, ctx).await.expect("node call");
        assert_eq!(exe.invoked().len(), 1);
        assert_eq!(vertex.call_count.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn node_fn_error_increments_count_and_propagates() {
        let exe = StubExecutable::with_fn(|_| {
            Err(GraphError::Execution(build_error(
                StatusCode::Error,
                "boom",
            )))
        })
        .arc();
        let vertex = make_vertex("test_node", invoke_spec(), exe.clone());
        let ctx = node_ctx();
        let err = NodeFn::call(&vertex, ctx)
            .await
            .expect_err("error propagates");
        assert!(err.to_string().contains("boom"), "{err}");
        assert_eq!(exe.invoked().len(), 1);
        assert_eq!(vertex.call_count.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn node_fn_interrupt_propagates_and_counts() {
        // port of test_graph_interrupt_not_retried, through the NodeFn entry
        // (subsumes Python's `call()`-only form; the `__call__` finally
        // bookkeeping is asserted too).
        let exe = StubExecutable::with_fn(|_| {
            Err(GraphError::Interrupt(vec![Interrupt::new(json!(
                "wait_user_inputs"
            ))]))
        })
        .arc();
        // max_retries=3: the loop must still give up after ONE attempt.
        let vertex = make_vertex(
            "test_node",
            json!({"io_configs": {}, "abilities": ["invoke"], "max_retries": 3}),
            exe.clone(),
        );
        let ctx = node_ctx();
        let err = NodeFn::call(&vertex, ctx)
            .await
            .expect_err("interrupt propagates");
        assert!(err.is_interrupt());
        assert_eq!(exe.invoked().len(), 1);
        assert_eq!(vertex.call_count.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn node_fn_uninitialized_errors_typed() {
        // Python would AttributeError; Rust returns the typed vertex error.
        let vertex = Vertex::uninitialized("uninit_node");
        let ctx = node_ctx();
        let err = NodeFn::call(&vertex, ctx)
            .await
            .expect_err("uninitialized");
        let GraphError::Execution(e) = &err else {
            panic!("expected Execution error, got {err:?}")
        };
        assert_eq!(e.status(), StatusCode::GraphVertexExecutionError);
    }

    // ---- invoke strategy details ----

    #[tokio::test]
    async fn subgraph_invoker_receives_inputs_config_envelope() {
        let mut stub = StubExecutable::with_fn(|inputs| Ok(inputs));
        stub.graph_invoker = true;
        let exe = stub.arc();
        let vertex = make_vertex("test_node", invoke_spec(), exe.clone());
        vertex
            .call(Some(json!({"ns": "wf:node:1"})))
            .await
            .expect("call");
        // envelope: {inputs: null, config: {...}} (INPUTS_KEY/CONFIG_KEY)
        assert_eq!(
            exe.invoked(),
            vec![json!({"inputs": null, "config": {"ns": "wf:node:1"}})]
        );
    }

    #[tokio::test]
    async fn post_invoke_projects_outputs_schema_and_drops_nulls() {
        let spec = json!({
            "io_configs": {
                "outputs_schema": {"kept": "${a}", "dropped": "${b}"}
            },
            "abilities": ["invoke"],
            "max_retries": 0
        });
        let exe = StubExecutable::with_fn(|_| Ok(json!({"a": 1, "b": null}))).arc();
        let vertex = make_vertex("n10", spec, exe.clone());
        // NodeFn path so the buffered set_outputs is committed (atomic invoke).
        let ctx = node_ctx();
        NodeFn::call(&vertex, ctx).await.expect("node call");
        // non-End node: null-valued projected keys are dropped
        let session = vertex.node_session().expect("session");
        assert_eq!(session.state().get_outputs(None), Some(json!({"kept": 1})));
    }

    // ---- error params (build_error kwargs parity) ----

    #[tokio::test]
    async fn vertex_errors_carry_node_id_param() {
        let vertex = Vertex::uninitialized("uninit_node");
        let err = vertex.call(None).await.expect_err("not initialized");
        let GraphError::Execution(e) = &err else {
            panic!("expected Execution error, got {err:?}")
        };
        assert_eq!(e.params().get("node_id"), Some(&json!("uninit_node")));
    }
}
