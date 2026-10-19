//! Vertex — the per-node execution wrapper (Python `graph/vertex.py`).
//!
//! A [`Vertex`] owns one node's component ([`Executable`]) and drives its
//! batch-in execution through the pregel engine: it is simultaneously the
//! node's [`NodeFn`] (Python `__call__`, wired as `PregelNode.func`) and an
//! [`AsyncAtomicNode`] (Python's other base class).
//!
//! # Scope (design §11.7.2 — C15/C16/C17 are parts 1-3 of 3)
//!
//! | Python (`vertex.py`, v0.1.19) | Rust | Phase |
//! |---|---|---|
//! | `__init__` (67-85), `init` (87-112) | [`Vertex::new`]/[`Vertex::uninitialized`] + [`Vertex::init`] | C15 |
//! | `__call__` (364-416) | [`NodeFn`] impl | C15 |
//! | `_atomic_invoke` (418-419) | [`AsyncAtomicNode::atomic_invoke_impl`] impl | C15 |
//! | `call` (660-709) | [`Vertex::call`] | C15; `mark_producer_done` (705-706) wired in C17 |
//! | `_run_executable` INVOKE strategy (129-146, 200-236) | [`Vertex::run_executable`] | C15 |
//! | `_run_executable_with_retry` (238-287) | [`Vertex::run_executable_with_retry`] — full loop | C16 |
//! | `_build_timeout_error` (289-330) | [`Vertex::build_timeout_error`] | C16 |
//! | `_run_error_recovery` (332-362) | [`Vertex::run_error_recovery`] | C16 |
//! | `_pre_invoke`/`_post_invoke` (421-432, 542-567) | [`Vertex::pre_invoke`]/[`Vertex::post_invoke`] — full, incl. End sanitize + mix-mode extend + `_clear_interactive` | C17 |
//! | `_mark_node_executed`/`_is_component_executed` (530-540) | same | C15 |
//! | trace helpers (809-866) | begin / inputs / outputs / done / error / inner-error / stream-output | C16 + C17 |
//! | `is_done`/`_stream_called`/`_stream_abilities`/`should_handle_message`/`reset` (711-716, 800-807, 868-876) | same | C15 |
//! | STREAM/COLLECT/TRANSFORM strategies (148-191) | [`Vertex::run_ability_strategy`] arms | C17 |
//! | `_sanitize_*` family (434-528) | [`Vertex::sanitize_end_node_inputs`] + `sanitize_node`/`sanitize_stream_node`/`blank_unexecuted_leaf` | C17 |
//! | `_pre_stream`/`_post_stream`/`_process_chunk` (569-654) | [`Vertex::pre_stream`]/[`Vertex::post_stream`]/[`Vertex::process_chunk`] | C17 |
//! | `_clear_interactive` (655-658) | [`Vertex::clear_interactive`] | C17 |
//! | `stream_call` (718-798) | [`Vertex`]'s [`StreamConsumer`] impl + per-ability gate events | C19 |
//!
//! # C17 notes
//!
//! The stream input map is *not* io state: Python's `StreamProcessor`
//! (`stream_actor/base.py:240-290`) builds it via `rebuild_dict` with a parked
//! `AsyncGenerator` at each `${ref}` leaf and constants elsewhere, and the
//! COLLECT/TRANSFORM strategies sanitize that map (vertex.py:172-176/185-189).
//! Rust models it as [`InputValue`] extended with `Map`/`Array` variants
//! (batch io-state values stay plain `Value`s — only the null-leaf branch of
//! `_sanitize_leaf` is live over them).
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
//!   cannot carry callables, so every real config takes the schema-projection
//!   path. In C17's `pre_stream`/`post_stream` the same split applies
//!   (vertex.py:575/599-603): a non-dict stream schema *is* Python's defined
//!   transformer — object schemas take the default (schema) transformer and
//!   the rest pass chunks through; the programmatic
//!   [`StreamTransform::get_by_defined_transformer`](crate::graph::stream_actor::StreamTransform)
//!   exists for callers holding real closures.
//! - `_stream_done` (`asyncio.Future`) is a held-open oneshot pair carrying
//!   `Result<bool, GraphError>` (the error keeps its control-flow class — an
//!   interrupting COLLECT re-raises as an interrupt at the awaiting `call`,
//!   Python's `set_result(exception)` + `raise result`). `stream_call` (C19)
//!   re-arms the pair under the receiver lock together with the
//!   `_stream_call_count` increment (Python's event loop makes the two
//!   statements atomic) and resolves its own generation's sender in the
//!   `finally` — an aborted `stream_call` drops the sender, and a waiting
//!   `call()` proceeds on the dropped-receiver branch (Python's cancelled path
//!   resolves `True`; same observable outcome). `reset` drops both halves
//!   (Python cancels + replaces). A resolved receiver consumed by an earlier
//!   `call()` re-awaits as done (Python re-awaits the same resolved Future).
//! - **C17 sanitize family** (vertex.py:434-528): Python's `_sanitize_leaf`
//!   has two live branches — `value is None` (batch) and
//!   `isinstance(value, AsyncGenerator)` (stream-in map). Batch sanitize over
//!   `Value` can only hit the null branch (io-state values are plain dicts);
//!   the generator branch lives in `sanitize_stream_node` over `InputValue`.
//!   Python's `_sanitize_node` is `async` only to `await value.aclose()` dead
//!   generators; Rust is sync — replacing a `Stream` leaf drops the boxed
//!   stream, cancelling it.
//! - **C17 missing manager**: `_pre_stream`/`_post_stream`/`_process_chunk`
//!   reach `self._session.actor_manager()` with no None guard (Python
//!   `AttributeError`s on `None.consume`); Rust reuses `stream_call`'s typed
//!   `GRAPH_VERTEX_STREAM_CALL_ERROR` "queue manager is not initialized".
//!   Since the β inversion (2026-10-08, design doc §5.3) the vertex reads its
//!   **own** `actor_manager` field — the handle `compile` injected — because
//!   the session now stores only the narrow `StreamActorLifecycle` port; the
//!   None semantics are unchanged (the session lookup that used to answer is
//!   what the injected handle replaces).
//! - **C17 `should_sanitize_stream_source`**: the trait default (`false` =
//!   source not known inactive) replaces Python's `getattr(...) is None`
//!   no-attribute fallback — only duck-typed Python mocks ever hit it (see
//!   the `stream_actor` module docs).
//! - **C17 sub-workflow frames**: the queue is `OutputSchema`-typed, so data
//!   frames ride in `payload` with an empty `type` and the end sentinel uses
//!   `type = END_FRAME` (wire convention; module docs of
//!   [`stream_actor`](crate::graph::stream_actor)). Python's
//!   `isinstance(message, StreamSchemas)` passthrough becomes a wire-shape
//!   check (`type` string + `index` u64 + `payload` key); CustomSchema and
//!   TraceSchema shapes land with their components (C26).
//! - **C17 event plumbing → landed in C19**: the COLLECT/TRANSFORM strategies
//!   fire the per-ability gate `Notify` after `_pre_stream` (vertex.py:159/179)
//!   and [`Vertex::run_executable`]'s tail fires it on every exit path
//!   (Python's `finally: event.set()`); `Notify`'s stored permit makes
//!   double-fires harmless, subsuming Python's `if not event.is_set()` guard.
//!   `mark_producer_done` (vertex.py:705-706) has been wired since the
//!   [`ActorManager`](crate::graph::stream_actor::ActorManager) trait grew its
//!   full surface in C17 (design §5.4).
//! - **C19 `stream_call` gather**: Python spawns one task per ability, gates
//!   each on `await e.wait()` (serial pre_stream, concurrent bodies), then
//!   `gather(return_exceptions=True)` and raises the first `Exception`. Rust
//!   drives the ability futures in a local `FuturesUnordered` (no `'static`
//!   requirement — the future borrows the vertex) and `tokio::select!`s each
//!   gate wait against set progress; results are indexed by ability because
//!   `gather` preserves task order for the first-exception pick while
//!   `FuturesUnordered` yields completion order. The first `Err` is reported
//!   through both the done callback and `stream_done`. Python's `except
//!   CancelledError` three-bucket logging is unportable under tokio abort —
//!   dropping the set cancels in-flight abilities, and the aborted
//!   `stream_call` skips its `finally` (module docs of
//!   [`stream_actor::base`](crate::graph::stream_actor::base)).
//! - **C19 error split**: Python hands the same exception object to
//!   `error_callback` and `stream_done.set_result`; `BaseError` is not
//!   `Clone`, so the future carries the original and the callback gets a
//!   rebuilt copy (status+message+params; the actor's slot only reads
//!   presence and `Display`).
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

use std::collections::{BTreeSet, HashMap};
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use futures::stream::FuturesUnordered;
use futures::StreamExt;
use serde_json::{json, Map, Value};
use tokio::sync::{oneshot, Notify};

use crate::common::constants::{CONFIG_KEY, END_NODE_STREAM, INPUTS_KEY, INTERACTIVE_INPUT};
use crate::common::exception::{build_error, build_error_with_params, BaseError, StatusCode};
use crate::graph::error::{GraphError, GraphInterrupt};
use crate::graph::executable::{AsyncAtomicNode, Executable, GraphStream, InputValue};
use crate::graph::hooks::{self, events};
use crate::graph::io::{ComponentAbility, NodeSpec};
use crate::graph::pregel::base::{NodeCtx, NodeFn};
use crate::graph::stream_actor::{
    end_frame, ActorManager, DoneCallback, StreamCb, StreamConsumer, StreamTransform,
};
use crate::session::constants::COMP_STREAM_CALL_TIMEOUT_KEY;
use crate::session::internal::{BaseSession, BaseTraceAdapter, NodeSession};
use crate::session::stream::OutputSchema;
use crate::session::tracer::workflow_utils::{
    trace, trace_component_begin, trace_component_done, trace_component_inputs,
    trace_component_outputs, trace_component_stream_input, trace_component_stream_output,
    trace_error, trace_interrupt,
};
use crate::session::utils::{extract_origin_key, get_by_schema, is_ref_path};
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

/// Python `_collect_ref_source_ids` (vertex.py:33-62) — every component id
/// referenced by a schema's `${comp_id...}` leaf strings (the leading segment
/// of each origin key).
fn collect_ref_source_ids(schema: &Value) -> BTreeSet<String> {
    fn walk(obj: &Value, ids: &mut BTreeSet<String>) {
        match obj {
            Value::Object(map) => {
                for v in map.values() {
                    walk(v, ids);
                }
            }
            Value::Array(items) => {
                for item in items {
                    walk(item, ids);
                }
            }
            Value::String(s) if is_ref_path(s) => {
                let origin = extract_origin_key(s);
                if !origin.is_empty() {
                    if let Some(first) = origin.split('.').next() {
                        ids.insert(first.to_string());
                    }
                }
            }
            _ => {}
        }
    }
    let mut ids = BTreeSet::new();
    walk(schema, &mut ids);
    ids
}

/// Python's `isinstance(message, StreamSchemas)`
/// (`OutputSchema | CustomSchema | TraceSchema`, vertex.py:636) relies on
/// live-type knowledge; Rust chunks are `Value`s, so the passthrough
/// recognises the `OutputSchema` wire shape (`type` string + `index` number
/// + `payload`). The `CustomSchema`/`TraceSchema` passthrough shapes land
/// with the component phase (C26).
fn is_output_schema_shape(v: &Value) -> bool {
    let Some(obj) = v.as_object() else {
        return false;
    };
    obj.get("type").map(|t| t.is_string()).unwrap_or(false)
        && obj.get("index").map(|i| i.is_u64()).unwrap_or(false)
        && obj.contains_key("payload")
}

/// The per-node execution wrapper (Python `Vertex`, vertex.py:65).
pub struct Vertex {
    node_id: String,
    executable: Option<Arc<dyn Executable>>,
    /// Python `_context` — the `context` kwarg of `init`.
    context: Mutex<Option<Value>>,
    /// Python `_session: NodeSession`.
    session: Mutex<Option<Arc<NodeSession>>>,
    /// The stream actor manager, injected at [`Vertex::init`] (design doc
    /// §5.3, 2026-10-08). Python reaches it as
    /// `self._session.actor_manager()`; the session now stores only the
    /// narrow `StreamActorLifecycle` port, so the wide handle travels to the
    /// vertex as a compile-time parameter instead.
    actor_manager: Mutex<Option<Arc<dyn ActorManager>>>,
    /// Python `_stream_called_timeout` (10 at construction — vertex.py:72;
    /// `init` overwrites it from the env config, builtin default -1).
    stream_called_timeout: Mutex<f64>,
    /// The held-open halves of Python's `_stream_done` Future (module docs).
    /// The payload keeps the error's control-flow class — the awaiting `call`
    /// re-raises interrupts as interrupts (Python `set_result` + `raise`).
    stream_done_tx: Mutex<Option<oneshot::Sender<Result<bool, GraphError>>>>,
    stream_done_rx: Mutex<Option<oneshot::Receiver<Result<bool, GraphError>>>>,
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
            actor_manager: Mutex::new(None),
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
    pub fn init(
        &self,
        session: Arc<dyn BaseSession>,
        context: Option<Value>,
        actor_manager: Option<Arc<dyn ActorManager>>,
    ) -> bool {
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
        if let Ok(mut g) = self.actor_manager.lock() {
            *g = actor_manager;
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

    /// Python's direct `vertex._node_config = <spec>` assignment — the one
    /// write site outside [`Vertex::init`] (`_workflow.py:86-101`,
    /// `execute_single_component` builds an ad-hoc `SimpleNodeConfig` and
    /// attaches it after `init`). Rust keeps the field private (docs: the
    /// parse path is `init`'s), so the assignment becomes a setter.
    ///
    /// Note the Python ordering quirk this preserves: the ability list read by
    /// `init` (from the session's registered node config, default
    /// `[INVOKE]`) is **not** re-read here — replacing `node_config` after
    /// `init` only changes what the *call* paths consult (`max_retries`,
    /// `timeout`, `io_configs`, `exception_config`).
    pub fn set_node_config(&self, config: NodeSpec) {
        if let Ok(mut g) = self.node_config.lock() {
            *g = Some(config);
        }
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
        // (the session half only proves `init` ran; the manager is the
        // vertex's own field since the β inversion)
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
                .run_executable_with_retry(ability, is_subgraph, config.as_ref(), None)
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
                        Ok(Err(e)) => return Err(e),
                        // Sender dropped without resolving — the aborted
                        // `stream_call` path (shutdown); a waiting `call`
                        // proceeds, as Python's cancelled path (resolved
                        // `True`) does (module docs).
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
        // Python 705-706: mark this producer finished for stream consumers.
        if let Some(actor_manager) = self.actor_manager() {
            actor_manager.mark_producer_done(&self.node_id);
        }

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
    ///
    /// `event` is `stream_call`'s per-ability gate (vertex.py:241) — fired
    /// inside [`Vertex::run_executable`]; `call` passes `None`.
    async fn run_executable_with_retry(
        &self,
        ability: ComponentAbility,
        is_subgraph: bool,
        config: Option<&Value>,
        event: Option<&Arc<Notify>>,
    ) -> Result<bool, GraphError> {
        let max_retries = self.node_config_value(|c| Some(c.max_retries)).unwrap_or(0);
        let timeout = self.node_config_value(|c| Some(c.timeout)).unwrap_or(-1.0);

        if max_retries < 0 {
            return self.run_executable(ability, is_subgraph, config, event).await;
        }

        for attempt in 0..=(max_retries as usize) {
            let outcome = if timeout < 0.0 {
                self.run_executable(ability, is_subgraph, config, event).await
            } else {
                match tokio::time::timeout(
                    std::time::Duration::from_secs_f64(timeout),
                    self.run_executable(ability, is_subgraph, config, event),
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
    /// ability strategy, log by outcome. The `finally: event.set()` tail
    /// (vertex.py:233-235) fires `event` on every exit path — the strategy
    /// already fired it early on the collect/transform arms; `Notify`'s
    /// stored permit makes the double-fire harmless (subsumes Python's
    /// `if not event.is_set()` guard).
    async fn run_executable(
        &self,
        ability: ComponentAbility,
        is_subgraph: bool,
        config: Option<&Value>,
        event: Option<&Arc<Notify>>,
    ) -> Result<bool, GraphError> {
        let outcome = self
            .run_ability_strategy(ability, is_subgraph, config, event)
            .await;
        let result = match outcome {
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
        };
        // Python's `finally` (vertex.py:233-235) — the gate fires on every
        // exit path.
        if let Some(event) = event {
            event.notify_one();
        }
        result
    }

    /// The strategy dispatch inside Python `_run_executable`'s try block.
    async fn run_ability_strategy(
        &self,
        ability: ComponentAbility,
        is_subgraph: bool,
        config: Option<&Value>,
        event: Option<&Arc<Notify>>,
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
            // Python `stream_strategy` (vertex.py:148-160).
            ComponentAbility::Stream => {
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
                let result_iter = executable
                    .on_stream(batch_inputs, base, ctx.as_ref())
                    .await?;
                self.post_stream(result_iter, ComponentAbility::Stream)
                    .await?;
                Ok(())
            }
            // Python `collect_strategy` (vertex.py:157-175). `set_event()`
            // right after `_pre_stream` (vertex.py:159) is `stream_call`'s
            // per-ability gate: this ability's generators are parked, the
            // next one may start.
            ComponentAbility::Collect => {
                let mut collect_iter = self.pre_stream(ComponentAbility::Collect).await?;
                if let Some(event) = event {
                    event.notify_one();
                }
                // Sanitize End node COLLECT inputs from unexecuted branch
                // components (vertex.py:163-168).
                if self.is_end_node() {
                    if let InputValue::Map(_) = collect_iter {
                        let stream_schema = self.node_config_value(|c| {
                            c.stream_io_configs
                                .as_ref()
                                .and_then(|io| io.inputs_schema.clone())
                        });
                        if let Some(schema) = stream_schema.filter(|s| s.is_object()) {
                            self.sanitize_stream_node(&session, &mut collect_iter, &schema);
                        }
                    }
                }
                let base: Arc<dyn BaseSession> = session;
                let ctx = self
                    .context
                    .lock()
                    .ok()
                    .and_then(|g| g.clone());
                let batch_output = executable
                    .on_collect(collect_iter, base, ctx.as_ref())
                    .await?;
                let results = self.post_invoke(batch_output).await?;
                log::debug!(
                    target: "openjiuwen::graph",
                    "Post-process inputs for [{}] ability [{}], outputs={:?}, is_subgraph={}",
                    self.node_id,
                    ability.name(),
                    results,
                    is_subgraph
                );
                Ok(())
            }
            // Python `transform_strategy` (vertex.py:176-191). Same
            // `set_event()` right after `_pre_stream` (vertex.py:179).
            ComponentAbility::Transform => {
                let mut transform_iter = self.pre_stream(ComponentAbility::Transform).await?;
                if let Some(event) = event {
                    event.notify_one();
                }
                // Sanitize End node TRANSFORM inputs from unexecuted branch
                // components (vertex.py:180-185).
                if self.is_end_node() {
                    if let InputValue::Map(_) = transform_iter {
                        let stream_schema = self.node_config_value(|c| {
                            c.stream_io_configs
                                .as_ref()
                                .and_then(|io| io.inputs_schema.clone())
                        });
                        if let Some(schema) = stream_schema.filter(|s| s.is_object()) {
                            self.sanitize_stream_node(&session, &mut transform_iter, &schema);
                        }
                    }
                }
                let base: Arc<dyn BaseSession> = session;
                let ctx = self
                    .context
                    .lock()
                    .ok()
                    .and_then(|g| g.clone());
                let output_iter = executable
                    .on_transform(transform_iter, base, ctx.as_ref())
                    .await?;
                self.post_stream(output_iter, ComponentAbility::Transform)
                    .await?;
                Ok(())
            }
        }
    }

    /// Python `_pre_invoke` (vertex.py:421-432): trace begin, read inputs by
    /// schema (the transformer branch is unrepresentable through Value —
    /// module docs), End-node sanitise (429-430), trace inputs.
    async fn pre_invoke(&self) -> Result<Value, GraphError> {
        self.trace_component_begin().await;
        let (session, executable) = self.require_init()?;
        let inputs_schema = self
            .node_config_value(|c| c.io_configs.as_ref().and_then(|io| io.inputs_schema.clone()));
        // Python: `get_inputs(schema) if schema is not None else None`.
        let mut inputs = match &inputs_schema {
            Some(schema) if !schema.is_null() => session
                .state()
                .get_inputs(schema)
                .unwrap_or(Value::Null),
            _ => Value::Null,
        };
        // Python 429-430: End nodes sanitise batch inputs (blank unexecuted
        // branches + mix-mode template adjustment).
        if self.is_end_node() && inputs.is_object() {
            if let Some(schema) = inputs_schema.as_ref().filter(|s| s.is_object()) {
                self.sanitize_end_node_inputs(&session, &*executable, &mut inputs, schema);
            }
        }
        self.trace_component_inputs(inputs.clone()).await;
        Ok(inputs)
    }

    /// Python `_post_invoke` (vertex.py:542-567): project by outputs schema
    /// (dropping null-valued keys on non-End nodes), End mix-mode output
    /// list-wrap + in-place extend against the previous outputs ("need
    /// refactor merge state" upstream), `set_outputs`, trace outputs,
    /// `_clear_interactive`.
    async fn post_invoke(&self, results: Value) -> Result<Value, GraphError> {
        let (session, _executable) = self.require_init()?;
        let outputs_schema = self
            .node_config_value(|c| c.io_configs.as_ref().and_then(|io| io.outputs_schema.clone()));
        let mut results = match &outputs_schema {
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
        // Python 550-561: End mix mode — wrap a non-list `output` into a
        // list, then extend it in place with the previous outputs (new
        // frames first, old appended).
        let id_end_mix_mode = self.is_end_node() && self.has_call() && self.has_stream_call();
        if py_truthy(&results) && results.is_object() && id_end_mix_mode {
            if let Some(obj) = results.as_object_mut() {
                if let Some(outputs) = obj.get("output").cloned() {
                    if py_truthy(&outputs) && !outputs.is_array() {
                        obj.insert("output".into(), Value::Array(vec![outputs]));
                    }
                }
            }
            let old_outputs = session
                .state()
                .get_outputs(Some(&self.node_id))
                .unwrap_or(Value::Null);
            let old_list = old_outputs
                .as_object()
                .and_then(|o| o.get("output"))
                .and_then(|v| v.as_array().cloned());
            if let Some(old_list) = old_list {
                if let Some(new_list) = results
                    .as_object_mut()
                    .and_then(|o| o.get_mut("output"))
                    .and_then(|v| v.as_array_mut())
                {
                    new_list.extend(old_list);
                }
            }
        }
        // Python 563-564: `if results is not None`.
        if !results.is_null() {
            session.state().set_outputs(results.clone());
        }
        self.trace_component_outputs(results.clone()).await;
        self.clear_interactive(&session)?;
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

    // ---- End-node input sanitisation (vertex.py:438-528) ----

    /// Python `_sanitize_end_node_inputs` (vertex.py:438-467): blank values
    /// from unexecuted branch components, and in mix mode (batch + stream
    /// sources expected) zero the template's data-source count when *all*
    /// stream-side sources never executed, so the template renderer skips
    /// its wait loop entirely.
    fn sanitize_end_node_inputs(
        &self,
        session: &NodeSession,
        executable: &dyn Executable,
        inputs: &mut Value,
        inputs_schema: &Value,
    ) {
        // Python: `template = getattr(self._executable, '_template', None)`;
        // `template is None` -> nothing to adjust.
        if executable.template_data_source_count().is_none() {
            return;
        }
        self.sanitize_node(session, inputs, inputs_schema);
        if !(self.has_call() && self.has_stream_call()) {
            return;
        }
        let stream_schema = self.node_config_value(|c| {
            c.stream_io_configs
                .as_ref()
                .and_then(|io| io.inputs_schema.clone())
        });
        // Python: `isinstance(stream_schema, dict) and stream_schema`.
        let Some(stream_schema) = stream_schema.filter(|s| s.is_object() && py_truthy(s)) else {
            return;
        };
        let stream_src_ids = collect_ref_source_ids(&stream_schema);
        if !stream_src_ids.is_empty()
            && !stream_src_ids
                .iter()
                .any(|sid| self.is_component_executed(session, sid))
        {
            executable.set_data_source_count(0);
        }
    }

    /// Python `_sanitize_node` (vertex.py:492-514) over **batch** inputs
    /// (`Value` leaves): recursive dict/list traversal keyed by the schema's
    /// ref paths. Only the null-leaf branch of `_sanitize_leaf` is live here
    /// — io-state values cannot be streams (module docs).
    fn sanitize_node(&self, session: &NodeSession, inputs: &mut Value, schema: &Value) {
        match (inputs, schema) {
            (Value::Object(input_map), Value::Object(schema_map)) => {
                for (key, value) in input_map.iter_mut() {
                    // Python: `schema_value = inputs_schema.get(key, "")`.
                    let schema_value = schema_map
                        .get(key)
                        .cloned()
                        .unwrap_or(Value::String(String::new()));
                    match value {
                        Value::Object(_) if schema_value.is_object() => {
                            self.sanitize_node(session, value, &schema_value)
                        }
                        Value::Array(_) if schema_value.is_array() => {
                            self.sanitize_node(session, value, &schema_value)
                        }
                        _ => {
                            if self.blank_unexecuted_leaf(session, value.is_null(), false, &schema_value)
                            {
                                *value = Value::String(String::new());
                            }
                        }
                    }
                }
            }
            (Value::Array(items), Value::Array(schema_items)) => {
                // Python: `range(min(len(inputs), len(inputs_schema)))`.
                for (value, schema_value) in
                    items.iter_mut().zip(schema_items.iter())
                {
                    match value {
                        Value::Object(_) | Value::Array(_) => {
                            self.sanitize_node(session, value, schema_value)
                        }
                        _ => {
                            if self
                                .blank_unexecuted_leaf(session, value.is_null(), false, schema_value)
                            {
                                *value = Value::String(String::new());
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }

    /// Python `_sanitize_node` over **stream-in** inputs
    /// ([`InputValue`] leaves with parked streams, vertex.py:172-176/185-189
    /// call sites): same traversal, full `_sanitize_leaf` behaviour — dead
    /// streams are dropped (Python `await value.aclose()`; dropping the
    /// boxed stream cancels it), still-pending streams are kept.
    fn sanitize_stream_node(
        &self,
        session: &NodeSession,
        inputs: &mut InputValue,
        schema: &Value,
    ) {
        match (inputs, schema) {
            (InputValue::Map(input_map), Value::Object(schema_map)) => {
                for (key, value) in input_map.iter_mut() {
                    let schema_value = schema_map
                        .get(key)
                        .cloned()
                        .unwrap_or(Value::String(String::new()));
                    match value {
                        InputValue::Map(_) if schema_value.is_object() => {
                            self.sanitize_stream_node(session, value, &schema_value)
                        }
                        InputValue::Array(_) if schema_value.is_array() => {
                            self.sanitize_stream_node(session, value, &schema_value)
                        }
                        InputValue::Value(v) => {
                            if self.blank_unexecuted_leaf(session, v.is_null(), false, &schema_value)
                            {
                                *value = InputValue::Value(Value::String(String::new()));
                            }
                        }
                        InputValue::Stream(_) => {
                            if self.blank_unexecuted_leaf(session, true, true, &schema_value) {
                                *value = InputValue::Value(Value::String(String::new()));
                            }
                        }
                        // Nested map/array against a mismatched schema leaf:
                        // Python's `_sanitize_leaf` keeps a non-None,
                        // non-generator value — kept here too.
                        InputValue::Map(_) | InputValue::Array(_) => {}
                    }
                }
            }
            (InputValue::Array(items), Value::Array(schema_items)) => {
                for (value, schema_value) in items.iter_mut().zip(schema_items.iter()) {
                    match value {
                        InputValue::Map(_) | InputValue::Array(_) => {
                            self.sanitize_stream_node(session, value, schema_value)
                        }
                        InputValue::Value(v) => {
                            if self.blank_unexecuted_leaf(session, v.is_null(), false, schema_value)
                            {
                                *value = InputValue::Value(Value::String(String::new()));
                            }
                        }
                        InputValue::Stream(_) => {
                            if self.blank_unexecuted_leaf(session, true, true, schema_value) {
                                *value = InputValue::Value(Value::String(String::new()));
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }

    /// Python `_sanitize_leaf`'s decision core (vertex.py:516-528): a null
    /// or stream leaf whose ref-path source component never executed becomes
    /// `""`. `proceed` is Python's `value is None or isinstance(value,
    /// AsyncGenerator)` guard; `is_stream` gates the still-pending check
    /// (stream sources may simply be late).
    fn blank_unexecuted_leaf(
        &self,
        session: &NodeSession,
        proceed: bool,
        is_stream: bool,
        ref_path: &Value,
    ) -> bool {
        if !proceed {
            return false;
        }
        let Some(path) = ref_path.as_str() else {
            return false;
        };
        if !is_ref_path(path) {
            return false;
        }
        let origin_key = extract_origin_key(path);
        if origin_key.is_empty() {
            return false;
        }
        let comp_id = origin_key.split('.').next().unwrap_or("");
        if self.is_component_executed(session, comp_id) {
            return false;
        }
        if is_stream && self.is_stream_source_still_pending(session, comp_id) {
            return false;
        }
        true
    }

    /// Python `_is_component_executed` (vertex.py:530-533).
    fn is_component_executed(&self, session: &NodeSession, comp_id: &str) -> bool {
        session
            .state()
            .get_workflow(&Value::String(EXECUTED_NODES_KEY.to_string()))
            .and_then(|v| v.as_array().cloned())
            .unwrap_or_default()
            .iter()
            .any(|v| v.as_str() == Some(comp_id))
    }

    /// Python `_is_stream_source_still_pending` (vertex.py:521-528): the
    /// actor manager's probe decides whether an unexecuted stream source
    /// may still deliver (keep the leaf) or is known inactive (blank it).
    ///
    /// Python reads the manager off `node_session`; the vertex field replaces
    /// that (β inversion), so the parameter is kept only for the Python
    /// signature's shape.
    fn is_stream_source_still_pending(&self, _session: &NodeSession, comp_id: &str) -> bool {
        let Some(actor_manager) = self.actor_manager() else {
            return false;
        };
        !actor_manager
            .should_sanitize_stream_source(&self.node_id, comp_id)
    }

    /// Python `_clear_interactive` (vertex.py:655-658): null the interactive
    /// input marker once the node consumed it.
    fn clear_interactive(&self, session: &NodeSession) -> Result<(), GraphError> {
        let key = Value::String(INTERACTIVE_INPUT.to_string());
        if session
            .state()
            .get(&key)
            .map(|v| py_truthy(&v))
            .unwrap_or(false)
        {
            let mut data = Map::new();
            data.insert(INTERACTIVE_INPUT.to_string(), Value::Null);
            session.state().update(data).map_err(GraphError::Execution)?;
        }
        Ok(())
    }

    // ---- stream-in / stream-out pipeline (vertex.py:569-654) ----

    /// Python `_pre_stream` (vertex.py:569-588): trace begin, then the actor
    /// manager builds the stream input map for this consumer.
    async fn pre_stream(&self, ability: ComponentAbility) -> Result<InputValue, GraphError> {
        self.trace_component_begin().await;
        let (session, executable) = self.require_init()?;
        // Python crashes with `AttributeError` on a missing manager; the
        // typed form reuses `stream_call`'s "queue manager is not
        // initialized" error.
        let actor_manager = self.actor_manager().ok_or_else(|| {
            vertex_error(
                StatusCode::GraphVertexStreamCallError,
                "queue manager is not initialized",
                &[("node_id", json!(self.node_id))],
            )
        })?;
        let inputs_schema = self
            .node_config_value(|c| {
                c.stream_io_configs
                    .as_ref()
                    .and_then(|io| io.inputs_schema.clone())
            })
            // Python: `if not isinstance(inputs_schema, dict): None` (a
            // non-dict schema is a live transformer — unrepresentable,
            // module docs).
            .filter(|s| s.is_object());
        // Python gates on tracer *presence* here (`self._session.tracer()`),
        // unlike `_trace_enable`'s handler-validity gate.
        let enable_trace = session.tracer().is_some() && !executable.skip_trace();
        let node_id = self.node_id.clone();
        let cb: StreamCb = Arc::new(move |chunk| {
            let session = Arc::clone(&session);
            let node_id = node_id.clone();
            Box::pin(async move {
                log::debug!(
                    target: "openjiuwen::graph",
                    "Consume chunk of {}[{}]",
                    node_id,
                    ability.name()
                );
                if enable_trace {
                    let adapter = BaseTraceAdapter::new(&*session);
                    trace_component_stream_input(&adapter, chunk, false);
                }
            })
        });
        actor_manager
            .consume(&self.node_id, ability, inputs_schema.as_ref(), Some(cb))
            .await
            .map_err(GraphError::Execution)
    }

    /// Python `_post_stream` (vertex.py:590-628): transform each chunk by
    /// the stream outputs schema, process it (write/forward), send the end
    /// frame, clear the interactive marker, and publish the component's
    /// stream output if it exposes one.
    async fn post_stream(
        &self,
        results_iter: GraphStream<Value>,
        ability: ComponentAbility,
    ) -> Result<(), GraphError> {
        let (session, executable) = self.require_init()?;
        let is_end_node = self.is_end_node();
        let is_sub_graph = !session.parent_id().is_empty();
        let output_schema = self.node_config_value(|c| {
            c.stream_io_configs
                .as_ref()
                .and_then(|io| io.outputs_schema.clone())
        });
        // Python: a non-dict schema *is* the defined transformer — live
        // callables are unrepresentable through `Value`, so object schemas
        // take the default (schema) transformer and the rest pass chunks
        // through (module docs).
        let default_schema = output_schema.filter(|s| s.is_object());
        let mut end_stream_index: u64 = 0;
        let mut results_iter = results_iter;
        while let Some(item) = results_iter.next().await {
            let chunk = item.map_err(GraphError::Execution)?;
            let message = match &default_schema {
                Some(schema) if py_truthy(schema) => {
                    StreamTransform::get_by_default_transformer(&chunk, schema)
                }
                _ => chunk,
            };
            log::debug!(
                target: "openjiuwen::graph",
                "Produce chunk[{}] from [{}] ability [{}], is_end_node={}, is_sub_graph={}",
                end_stream_index,
                self.node_id,
                ability.name(),
                is_end_node,
                is_sub_graph
            );
            self.process_chunk(message, is_end_node, end_stream_index, is_sub_graph, ability)
                .await?;
            end_stream_index += 1;
        }
        // The end frame: sub-graph End nodes seal the aggregate stream,
        // everyone else tells the manager this producer is done.
        let actor_manager = self.actor_manager().ok_or_else(|| {
            vertex_error(
                StatusCode::GraphVertexStreamCallError,
                "queue manager is not initialized",
                &[("node_id", json!(self.node_id))],
            )
        })?;
        if is_end_node && is_sub_graph {
            let queue = actor_manager
                .sub_workflow_stream()
                .map_err(GraphError::Execution)?;
            queue
                .send(end_frame())
                .await
                .map_err(GraphError::Execution)?;
        } else {
            actor_manager
                .end_message(&self.node_id, ability)
                .await
                .map_err(GraphError::Execution)?;
        }
        log::debug!(
            target: "openjiuwen::graph",
            "Produce 'END_FRAME' chunk of [{}] ability [{}], is_end_node={}, is_sub_graph={}",
            self.node_id,
            ability.name(),
            is_end_node,
            is_sub_graph
        );
        self.clear_interactive(&session)?;
        // Python: `hasattr(executable, "get_stream_output")` probe (e.g.
        // LLM, SubWorkflowComponent) — `result is not None` gates the write.
        if let Some(result) = executable.stream_output() {
            if !result.is_null() {
                session.state().set_outputs(result);
            }
        }
        Ok(())
    }

    /// Python `_process_chunk` (vertex.py:630-654): route one transformed
    /// chunk — root End nodes frame it onto the output writer, sub-graph End
    /// nodes forward the payload to the sub-workflow stream, everything else
    /// goes to the actor manager's consumers.
    async fn process_chunk(
        &self,
        message: Value,
        is_end_node: bool,
        end_stream_index: u64,
        is_sub_graph: bool,
        ability: ComponentAbility,
    ) -> Result<(), GraphError> {
        let (session, _executable) = self.require_init()?;
        if is_end_node && !is_sub_graph {
            // Python: `StreamSchemas` passthrough, else the END_NODE_STREAM
            // frame (the `OutputSchema` wire shape).
            let message_stream_data = if is_output_schema_shape(&message) {
                message
            } else {
                json!({
                    "type": END_NODE_STREAM,
                    "index": end_stream_index,
                    "payload": message,
                })
            };
            self.trace_component_stream_output(message_stream_data.clone())
                .await;
            if let Some(writer) = session
                .stream_writer_manager()
                .and_then(|mgr| mgr.get_output_writer())
            {
                if let Some(map) = message_stream_data.as_object() {
                    writer
                        .write(OutputSchema::from_map(map))
                        .await
                        .map_err(GraphError::Execution)?;
                }
            }
        } else if is_end_node && is_sub_graph {
            // Python: `message.payload if isinstance(message, OutputSchema)
            // else message` — bare payloads ride the sub-workflow stream.
            let message_stream_data = if is_output_schema_shape(&message) {
                message
                    .as_object()
                    .and_then(|o| o.get("payload"))
                    .cloned()
                    .unwrap_or(Value::Null)
            } else {
                message
            };
            self.trace_component_stream_output(message_stream_data.clone())
                .await;
            let actor_manager = self.actor_manager().ok_or_else(|| {
                vertex_error(
                    StatusCode::GraphVertexStreamCallError,
                    "queue manager is not initialized",
                    &[("node_id", json!(self.node_id))],
                )
            })?;
            let queue = actor_manager
                .sub_workflow_stream()
                .map_err(GraphError::Execution)?;
            // Data-frame wrap (module docs' wire convention).
            queue
                .send(OutputSchema::new("", 0, message_stream_data))
                .await
                .map_err(GraphError::Execution)?;
        } else {
            let first_frame = end_stream_index == 0;
            self.trace_component_stream_output(message.clone()).await;
            let actor_manager = self.actor_manager().ok_or_else(|| {
                vertex_error(
                    StatusCode::GraphVertexStreamCallError,
                    "queue manager is not initialized",
                    &[("node_id", json!(self.node_id))],
                )
            })?;
            actor_manager
                .produce(&self.node_id, message, ability, first_frame)
                .await
                .map_err(GraphError::Execution)?;
        }
        Ok(())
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

    /// Python `__trace_component_stream_output__` (vertex.py:827-830).
    async fn trace_component_stream_output(&self, chunk: Value) {
        if !self.trace_enable() {
            return;
        }
        if let Some(session) = self.node_session() {
            let adapter = BaseTraceAdapter::new(&*session);
            trace_component_stream_output(&adapter, chunk);
        }
    }

    /// Python `__trace_component_stream_input_send__` (vertex.py:862-866):
    /// fire the closing `send=True` stream-input frame once the stream phase
    /// ends — but only when no batch-in call traced its own inputs (either
    /// the node has no batch-in ability at all, or one already started).
    async fn trace_component_stream_input_send(&self) {
        if !self.trace_enable() {
            return;
        }
        if !self.has_call() || self.is_call_started.load(Ordering::SeqCst) {
            if let Some(session) = self.node_session() {
                let adapter = BaseTraceAdapter::new(&*session);
                trace_component_stream_input(&adapter, Value::Object(Map::new()), true);
            }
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

    /// The manager injected at `init` (see the field). `None` where no
    /// manager was handed to `compile` — the missing-manager semantics match
    /// the previous per-session lookup site by site.
    fn actor_manager(&self) -> Option<Arc<dyn ActorManager>> {
        self.actor_manager.lock().ok().and_then(|g| g.clone())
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

// ---- StreamConsumer (Python `stream_call`, vertex.py:718-798) ----

/// Python `stream_call`'s uninitialized-manager error (vertex.py:724-727):
/// `build_error(GRAPH_VERTEX_STREAM_CALL_ERROR, reason="queue manager is
/// not initialized", node_id=...)` — the reason is the message, `node_id`
/// rides in `params` (the `vertex_error` convention).
fn uninitialized_actor_manager_error(node_id: &str) -> BaseError {
    let mut params = HashMap::new();
    params.insert("node_id".to_string(), json!(node_id));
    build_error_with_params(
        StatusCode::GraphVertexStreamCallError,
        "queue manager is not initialized",
        params,
    )
}

/// `stream_call`'s `error_callback` handoff (vertex.py:753): the stream-done
/// channel keeps the original [`GraphError`] (interrupt class preserved for
/// the awaiting `call`), the callback gets a rebuilt [`BaseError`] —
/// `BaseError` is not `Clone` (module docs, C19 error split). `Execution`
/// copies status+message+params; the non-`BaseError` classes surface as a
/// `GRAPH_VERTEX_STREAM_CALL_ERROR` carrying their string form.
fn graph_error_to_base(e: &GraphError) -> BaseError {
    match e {
        GraphError::Execution(be) => build_error_with_params(
            be.status(),
            be.message().to_string(),
            be.params().clone(),
        ),
        other => build_error(StatusCode::GraphVertexStreamCallError, other.to_string()),
    }
}

#[async_trait]
impl StreamConsumer for Vertex {
    /// Python `stream_call` (vertex.py:718-798) — the node's streaming
    /// phase, spawned by `StreamActor::send` (C18).
    ///
    /// Count increment + stream-done re-arm form one critical section under
    /// the rx lock — Python's event loop made the two statements atomic
    /// against `call`'s `_stream_done` take. The fresh sender stays local to
    /// this future: an aborted `stream_call` drops it, so a waiting `call`
    /// takes the recv-dropped no-op branch — the same observable outcome as
    /// Python's cancelled path resolving `True` (module docs).
    ///
    /// Per-ability gating (vertex.py:737-739): each ability runs
    /// `run_executable_with_retry` with its own [`Notify`] gate and the loop
    /// blocks on it before starting the next ability — `_pre_stream`
    /// registration is serial while the ability bodies run concurrently
    /// (Python `create_task` + `await e.wait()`; here a
    /// [`FuturesUnordered`] polled alongside the gate, module docs C19).
    async fn stream_call(
        &self,
        event: Arc<Notify>,
        done_callback: DoneCallback,
    ) -> Result<(), BaseError> {
        log::debug!(
            target: "openjiuwen::graph",
            "Begin to call stream-in node [{}]",
            self.node_id
        );
        // `self._stream_call_count += 1; self._stream_done = asyncio.Future()`
        // (vertex.py:721-722) — the rx lock is the atomicity boundary.
        let tx = {
            let mut rx_guard = self.stream_done_rx.lock().expect("stream_done_rx lock");
            self.stream_call_count.fetch_add(1, Ordering::SeqCst);
            let (tx, rx) = oneshot::channel();
            *rx_guard = Some(rx);
            tx
        };
        // Python 723-732: the missing-manager guard sits *before* the try, so
        // its `return` skips the `finally` (no trace frame) — but it does
        // resolve the future, which `stream_done.done()` observes.
        if self.actor_manager().is_none() {
            let error = GraphError::Execution(uninitialized_actor_manager_error(&self.node_id));
            // Python resolves the future with the error object itself (not a
            // raise); `call` re-raises it off the channel.
            let _ = tx.send(Err(error));
            // Python 728-731 — the unclosed-brace message is upstream's,
            // reproduced verbatim.
            log::warn!(
                target: "openjiuwen::graph",
                "Failed to call stream-in node [{}, actor_manager is missing",
                self.node_id
            );
            done_callback(uninitialized_actor_manager_error(&self.node_id));
            self.stream_done_resolved.store(true, Ordering::SeqCst);
            return Ok(());
        }
        let call_abilities = self.stream_abilities();
        // Gather results are indexed by ability: Python's `gather` preserves
        // task order when picking the first exception, while
        // `FuturesUnordered` yields completion order — the index restores
        // upstream's semantics.
        let mut results: Vec<Option<Result<bool, GraphError>>> =
            call_abilities.iter().map(|_| None).collect();
        let mut tasks: FuturesUnordered<
            Pin<Box<dyn Future<Output = (usize, Result<bool, GraphError>)> + Send + '_>>,
        > = FuturesUnordered::new();
        for (idx, ability) in call_abilities.into_iter().enumerate() {
            // `e = asyncio.Event(); task = create_task(...); await e.wait()`
            // (vertex.py:737-739). The gate fires inside `run_executable`
            // (strategy arm after `_pre_stream`, or the `finally` tail on
            // every other exit path), so a task can never complete without
            // having fired its gate.
            let gate = Arc::new(Notify::new());
            let task_gate = Arc::clone(&gate);
            tasks.push(Box::pin(async move {
                let res = self
                    .run_executable_with_retry(ability, false, None, Some(&task_gate))
                    .await;
                (idx, res)
            }));
            let notified = gate.notified();
            tokio::pin!(notified);
            loop {
                tokio::select! {
                    _ = &mut notified => break,
                    // A future that completed before its gate was awaited is
                    // drained here instead of dangling (`None` = this was the
                    // last task; its gate already fired or it wouldn't be
                    // done).
                    item = tasks.next() => match item {
                        Some((i, res)) => results[i] = Some(res),
                        None => break,
                    },
                }
            }
        }
        // `event.set()` (vertex.py:740) — the outer readiness event; the
        // actor spawns its processors off this.
        event.notify_one();
        // `await asyncio.gather(*tasks, return_exceptions=True)` — the
        // remaining ability bodies finish concurrently and are drained in
        // completion order (their indices carry the task order).
        while let Some((i, res)) = tasks.next().await {
            results[i] = Some(res);
        }
        // `for result in results: if isinstance(result, Exception): raise
        // result` — first exception in ability (task) order wins.
        let error = results.into_iter().flatten().find_map(|r| r.err());
        match &error {
            None => log::debug!(
                target: "openjiuwen::graph",
                "Succeed to call stream-in node [{}]",
                self.node_id
            ),
            Some(e) => {
                log::error!(
                    target: "openjiuwen::graph",
                    "Failed to call stream-in node [{}]: {}",
                    self.node_id,
                    e
                );
                done_callback(graph_error_to_base(e));
            }
        }
        // `finally` (vertex.py:796-798): resolve the future (`error if error
        // else True`), then the closing stream-input trace frame.
        self.stream_done_resolved.store(true, Ordering::SeqCst);
        let _ = tx.send(match error {
            Some(e) => Err(e),
            None => Ok(true),
        });
        self.trace_component_stream_input_send().await;
        Ok(())
    }

    /// Python `should_handle_message` (vertex.py:805-807) — delegate to the
    /// inherent probe.
    fn should_handle_message(&self) -> bool {
        Vertex::should_handle_message(self)
    }

    /// Python `is_done` (vertex.py:711-713) — delegate to the inherent probe.
    fn is_done(&self) -> bool {
        Vertex::is_done(self)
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
    use crate::common::constants::END_FRAME;
    use crate::graph::error::Interrupt;
    use crate::graph::pregel::config::PregelConfig;
    use crate::graph::stream_actor::{not_sub_graph_error, ActorManager};
    use crate::graph::stream_actor::{StreamActorManager, StreamGraph};
    use crate::graph::stream_topology::StreamTopology;
    use crate::session::callback::CallbackManager;
    use crate::session::internal::{SubWorkflowSession, WorkflowSession};
    use crate::session::state_traits::{InMemoryState, State, WorkflowCommitState};
    use crate::session::stream::StreamMode;
    use crate::session::stream_actor_lifecycle::StreamActorLifecycle;
    use crate::session::stream_emitter::StreamWriterManager;
    use crate::session::stream_emitter::{AsyncStreamQueue, StreamEmitter, StreamWriter};
    use crate::session::tracer::tracer::Tracer;
    use indexmap::IndexMap;
    use tokio::sync::mpsc;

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
        /// Python `getattr(exe, "_template", None) is not None` — the C17
        /// sanitize gate (only template-bearing components get adjusted).
        has_template: bool,
        mix_set: AtomicBool,
        invoked: Mutex<Vec<Value>>,
        /// `set_data_source_count` calls (the mix-mode zeroing probe).
        data_source_counts: Mutex<Vec<usize>>,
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
                has_template: false,
                mix_set: AtomicBool::new(false),
                invoked: Mutex::new(Vec::new()),
                data_source_counts: Mutex::new(Vec::new()),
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
        // C17 sanitize probes: `Some` only for template-bearing components
        // (Python `_template` attribute presence); `set_data_source_count`
        // records for the mix-mode assertion.
        fn template_data_source_count(&self) -> Option<usize> {
            self.has_template.then_some(2)
        }
        fn set_data_source_count(&self, n: usize) {
            self.data_source_counts.lock().expect("lock").push(n);
        }
    }

    /// `_make_session`'s builder (un-Arc'd — the Java-parity setters need
    /// `&mut` before the session is shared).
    fn build_session(node_id: &str, spec: Value) -> WorkflowSession {
        let state = Arc::new(InMemoryState::create_empty());
        let session = WorkflowSession::new(Some("test_wf"), None, None, Some(state), None);
        session
            .config()
            .add_workflow_config(
                "test_wf",
                json!({"card": {"name": "test"}, "spec": {"comp_configs": {node_id: spec}}}),
            )
            .expect("add_workflow_config");
        session
    }

    /// `_make_session`: a real `WorkflowSession` whose config carries the
    /// node's spec (Python: WorkflowConfig + WorkflowSpec + NodeSpec).
    fn make_session(node_id: &str, spec: Value) -> Arc<WorkflowSession> {
        Arc::new(build_session(node_id, spec))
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
        assert!(vertex.init(session, None, None));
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
        assert!(vertex.init(session, None, None));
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
        assert!(vertex.init(session, None, None));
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
        assert!(!vertex.init(session, None, None));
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
    async fn call_errors_when_stream_ability_not_implemented() {
        // A STREAM-declared vertex whose component never implemented
        // `on_stream` surfaces the `Executable` default's not-implemented
        // error (executable.py's NotImplementedError contract; the C15-era
        // "not ported yet" strategy arm is gone — C17 wired the strategies).
        let exe = StubExecutable::echo();
        let vertex = make_vertex(
            "n9",
            json!({"abilities": ["stream"], "max_retries": 0}),
            exe.clone(),
        );
        let err = vertex.call(None)
            .await
            .expect_err("on_stream not implemented");
        assert!(
            err.to_string().contains("does not implement the on_stream method"),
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

    // =====================================================================
    // C17 — sanitize family / End mix-mode / stream pipeline
    // (native Rust coverage; vertex.py has no unit tests for this surface)
    // =====================================================================

    // ---- C17 fixtures ----

    /// Render an [`InputValue`] tree for assertions (streams are not `Clone`
    /// — they summarize as `"<stream>"`).
    fn summarize_input(v: &InputValue) -> Value {
        match v {
            InputValue::Value(x) => x.clone(),
            InputValue::Stream(_) => json!("<stream>"),
            InputValue::Map(m) => Value::Object(
                m.iter()
                    .map(|(k, v)| (k.clone(), summarize_input(v)))
                    .collect(),
            ),
            InputValue::Array(a) => Value::Array(a.iter().map(summarize_input).collect()),
        }
    }

    /// An [`InputValue`] map (Python's `rebuild_dict` shape: generator-or-
    /// constant values keyed by the schema's leaves).
    fn iv_map(entries: Vec<(&str, InputValue)>) -> InputValue {
        InputValue::Map(entries.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
    }

    /// A finite chunk stream parked at a map leaf (Python's `AsyncGenerator`).
    fn const_stream(values: Vec<Value>) -> InputValue {
        InputValue::Stream(Box::pin(futures::stream::iter(
            values.into_iter().map(Ok::<_, BaseError>),
        )))
    }

    /// A finite stream for `on_stream`/`on_transform` returns.
    fn value_stream(values: Vec<Value>) -> GraphStream<Value> {
        Box::pin(futures::stream::iter(
            values.into_iter().map(Ok::<_, BaseError>),
        ))
    }

    /// A streaming-aware stub (the `on_stream`/`on_collect`/`on_transform`
    /// halves `StubExecutable` leaves to the trait defaults).
    struct StreamStub {
        /// `on_stream` batch inputs (Value — the batch-in side).
        streamed: Mutex<Vec<Value>>,
        /// Summarized `on_collect`/`on_transform` inputs (InputValue side).
        collected: Mutex<Vec<Value>>,
        collect_fn: Box<dyn Fn(InputValue) -> Result<Value, GraphError> + Send + Sync>,
        transform_chunks: Vec<Value>,
        stream_chunks: Vec<Value>,
        stream_out: Option<Value>,
        /// C19 hooks: sleep inside `on_collect` before recording (the
        /// slow-body stand-in for the gate-ordering test), an optional
        /// `on_transform` failure (taken once), and opt-in draining of the
        /// collect map's stream leaves (the e2e chunk-content probe).
        collect_delay_ms: Option<u64>,
        transform_err: Mutex<Option<GraphError>>,
        drain_collect: bool,
        drained: Mutex<Vec<Value>>,
    }

    impl StreamStub {
        fn new() -> Self {
            Self {
                streamed: Mutex::new(Vec::new()),
                collected: Mutex::new(Vec::new()),
                collect_fn: Box::new(|_| Ok(Value::Null)),
                transform_chunks: Vec::new(),
                stream_chunks: Vec::new(),
                collect_delay_ms: None,
                transform_err: Mutex::new(None),
                drain_collect: false,
                drained: Mutex::new(Vec::new()),
                stream_out: None,
            }
        }
        fn with_collect(
            f: impl Fn(InputValue) -> Result<Value, GraphError> + Send + Sync + 'static,
        ) -> Self {
            let mut s = Self::new();
            s.collect_fn = Box::new(f);
            s
        }
        fn streamed(&self) -> Vec<Value> {
            self.streamed.lock().expect("lock").clone()
        }
        fn collected(&self) -> Vec<Value> {
            self.collected.lock().expect("lock").clone()
        }
        fn drained(&self) -> Vec<Value> {
            self.drained.lock().expect("lock").clone()
        }
    }

    /// Drain an [`InputValue`]'s stream leaves into plain JSON (arrays of
    /// chunks) — the e2e probe for what actually flowed through a parked
    /// generator. Boxed: the walk recurses.
    fn drain_input(v: InputValue) -> Pin<Box<dyn Future<Output = Value> + Send>> {
        Box::pin(async move {
            match v {
                InputValue::Value(x) => x,
                InputValue::Stream(mut s) => {
                    let mut items = Vec::new();
                    while let Some(item) = s.next().await {
                        items.push(item.expect("stream item"));
                    }
                    Value::Array(items)
                }
                InputValue::Map(m) => {
                    let mut out = Map::new();
                    for (k, leaf) in m {
                        out.insert(k, drain_input(leaf).await);
                    }
                    Value::Object(out)
                }
                InputValue::Array(a) => {
                    let mut items = Vec::new();
                    for leaf in a {
                        items.push(drain_input(leaf).await);
                    }
                    Value::Array(items)
                }
            }
        })
    }

    #[async_trait]
    impl Executable for StreamStub {
        async fn on_stream(
            &self,
            inputs: Value,
            _session: Arc<dyn BaseSession>,
            _ctx: Option<&Value>,
        ) -> Result<GraphStream<Value>, GraphError> {
            self.streamed.lock().expect("lock").push(inputs);
            Ok(value_stream(self.stream_chunks.clone()))
        }
        async fn on_collect(
            &self,
            inputs: InputValue,
            _session: Arc<dyn BaseSession>,
            _ctx: Option<&Value>,
        ) -> Result<Value, GraphError> {
            if let Some(ms) = self.collect_delay_ms {
                tokio::time::sleep(std::time::Duration::from_millis(ms)).await;
            }
            self.collected.lock().expect("lock").push(summarize_input(&inputs));
            if self.drain_collect {
                let drained = drain_input(inputs).await;
                self.drained.lock().expect("lock").push(drained);
                return Ok(Value::Null);
            }
            (self.collect_fn)(inputs)
        }
        async fn on_transform(
            &self,
            inputs: InputValue,
            _session: Arc<dyn BaseSession>,
            _ctx: Option<&Value>,
        ) -> Result<GraphStream<Value>, GraphError> {
            self.collected.lock().expect("lock").push(summarize_input(&inputs));
            if let Some(e) = self.transform_err.lock().expect("lock").take() {
                return Err(e);
            }
            Ok(value_stream(self.transform_chunks.clone()))
        }
        fn stream_output(&self) -> Option<Value> {
            self.stream_out.clone()
        }
        fn class_name(&self) -> &str {
            "StreamStub"
        }
    }

    /// Recording [`ActorManager`] double: `consume` replays `make_consume`,
    /// `sub_workflow_stream` fronts a real mpsc channel (or the Python
    /// non-sub-graph error), everything else appends to a Vec.
    struct MockActorManager {
        make_consume: Box<dyn Fn() -> InputValue + Send + Sync>,
        /// `should_sanitize_stream_source`'s answer per producer id (source
        /// known inactive).
        sanitize_verdict: Box<dyn Fn(&str) -> bool + Send + Sync>,
        consumed: Mutex<Vec<(String, &'static str, Option<Value>)>>,
        /// (producer_id, chunk, first_frame)
        produced: Mutex<Vec<(String, Value, bool)>>,
        end_messages: Mutex<Vec<(String, &'static str)>>,
        marked_done: Mutex<Vec<String>>,
        sanitize_probes: Mutex<Vec<(String, String)>>,
        sub_sender: Option<mpsc::Sender<OutputSchema>>,
        sub_closed: Arc<std::sync::atomic::AtomicBool>,
    }

    impl MockActorManager {
        fn new(make_consume: Box<dyn Fn() -> InputValue + Send + Sync>) -> Self {
            Self {
                make_consume,
                sanitize_verdict: Box::new(|_| false),
                consumed: Mutex::new(Vec::new()),
                produced: Mutex::new(Vec::new()),
                end_messages: Mutex::new(Vec::new()),
                marked_done: Mutex::new(Vec::new()),
                sanitize_probes: Mutex::new(Vec::new()),
                sub_sender: None,
                sub_closed: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            }
        }
        /// Set the per-producer "known inactive" verdict (default: never).
        fn marking_source_inactive(
            mut self,
            f: impl Fn(&str) -> bool + Send + Sync + 'static,
        ) -> Self {
            self.sanitize_verdict = Box::new(f);
            self
        }
        /// A sub-graph manager: `sub_workflow_stream` fronts `tx`.
        fn with_sub_channel(mut self, tx: mpsc::Sender<OutputSchema>) -> Self {
            self.sub_sender = Some(tx);
            self
        }
        fn consumed(&self) -> Vec<(String, &'static str, Option<Value>)> {
            self.consumed.lock().expect("lock").clone()
        }
        fn produced(&self) -> Vec<(String, Value, bool)> {
            self.produced.lock().expect("lock").clone()
        }
        fn end_messages(&self) -> Vec<(String, &'static str)> {
            self.end_messages.lock().expect("lock").clone()
        }
        fn marked_done(&self) -> Vec<String> {
            self.marked_done.lock().expect("lock").clone()
        }
        fn sanitize_probes(&self) -> Vec<(String, String)> {
            self.sanitize_probes.lock().expect("lock").clone()
        }
    }

    impl StreamActorLifecycle for MockActorManager {
        fn shutdown(&self) {}
    }

    #[async_trait]
    impl ActorManager for MockActorManager {
        fn await_completion(&self) {}
        fn sub_workflow_stream(&self) -> Result<AsyncStreamQueue, BaseError> {
            match &self.sub_sender {
                Some(tx) => Ok(AsyncStreamQueue::new(tx.clone(), self.sub_closed.clone())),
                None => Err(not_sub_graph_error()),
            }
        }
        fn mark_producer_done(&self, producer_id: &str) {
            self.marked_done.lock().expect("lock").push(producer_id.to_string());
        }
        async fn produce(
            &self,
            producer_id: &str,
            content: Value,
            _ability: ComponentAbility,
            first_frame: bool,
        ) -> Result<(), BaseError> {
            self.produced
                .lock()
                .expect("lock")
                .push((producer_id.to_string(), content, first_frame));
            Ok(())
        }
        async fn end_message(
            &self,
            producer_id: &str,
            ability: ComponentAbility,
        ) -> Result<(), BaseError> {
            self.end_messages
                .lock()
                .expect("lock")
                .push((producer_id.to_string(), ability.name()));
            Ok(())
        }
        async fn consume(
            &self,
            consumer_id: &str,
            ability: ComponentAbility,
            schema: Option<&Value>,
            _cb: Option<StreamCb>,
        ) -> Result<InputValue, BaseError> {
            self.consumed
                .lock()
                .expect("lock")
                .push((consumer_id.to_string(), ability.name(), schema.cloned()));
            Ok((self.make_consume)())
        }
        fn should_sanitize_stream_source(&self, consumer_id: &str, producer_id: &str) -> bool {
            self.sanitize_probes
                .lock()
                .expect("lock")
                .push((consumer_id.to_string(), producer_id.to_string()));
            (self.sanitize_verdict)(producer_id)
        }
    }

    /// `make_session` over a caller-built state (partitions staged through
    /// `InMemoryState::create`); un-Arc'd for the `&mut` setters.
    fn build_session_with_state(
        node_id: &str,
        spec: Value,
        state: Arc<WorkflowCommitState>,
    ) -> WorkflowSession {
        let session = WorkflowSession::new(Some("test_wf"), None, None, Some(state), None);
        session
            .config()
            .add_workflow_config(
                "test_wf",
                json!({"card": {"name": "test"}, "spec": {"comp_configs": {node_id: spec}}}),
            )
            .expect("add_workflow_config");
        session
    }

    /// `make_vertex` over a caller-built session (actor-manager / writer
    /// wiring that must precede `init`). `am` is the handle `compile` injects
    /// (the vertex's own field since the β inversion).
    fn make_vertex_on(
        node_id: &str,
        session: Arc<dyn BaseSession>,
        executable: Arc<dyn Executable>,
        am: Option<Arc<dyn ActorManager>>,
    ) -> Vertex {
        let vertex = Vertex::new(node_id, executable);
        assert!(vertex.init(session, None, am));
        vertex
    }

    /// A root vertex whose workflow session carries a mock actor manager. The
    /// manager rides both channels the production wiring uses: the session's
    /// `set_actor_manager` (the narrow lifecycle port) and the handle `init`
    /// injects (the wide one the vertex reads).
    fn make_stream_vertex(
        node_id: &str,
        spec: Value,
        executable: Arc<dyn Executable>,
        am: Arc<MockActorManager>,
    ) -> Vertex {
        let mut session = build_session(node_id, spec);
        session.set_actor_manager(am.clone());
        make_vertex_on(node_id, Arc::new(session), executable, Some(am))
    }

    /// A sub-graph vertex: `init` over a NodeSession parent, so the vertex
    /// session inherits a non-empty `parent_id` (Python `is_sub_graph`).
    fn make_sub_graph_vertex(
        node_id: &str,
        spec: Value,
        executable: Arc<dyn Executable>,
        am: Arc<MockActorManager>,
    ) -> Vertex {
        let mut session = build_session(node_id, spec);
        session.set_actor_manager(am.clone());
        let outer: Arc<dyn BaseSession> = Arc::new(NodeSession::with_id(Arc::new(session), "outer"));
        make_vertex_on(node_id, outer, executable, Some(am))
    }

    /// Stage `executed_nodes` in the (shared) workflow partition.
    fn stage_executed(vertex: &Vertex, ids: &[&str]) {
        let session = vertex.node_session().expect("session");
        let mut data = Map::new();
        data.insert(
            EXECUTED_NODES_KEY.to_string(),
            Value::Array(ids.iter().map(|s| json!(s)).collect()),
        );
        session.state().update_and_commit_workflow_state(data);
    }

    // ---- _collect_ref_source_ids (vertex.py:33-62) ----

    #[test]
    fn collect_ref_source_ids_walks_nested_refs() {
        let schema = json!({
            "a": "${n1.output}",
            "b": {"c": ["${n2.output}", "constant"], "d": "${n3.x.y}"},
            "e": "not a ref",
            "f": {"g": {"h": "${n4.out}"}}
        });
        let ids = collect_ref_source_ids(&schema);
        assert_eq!(
            ids,
            BTreeSet::from(["n1".to_string(), "n2".to_string(), "n3".to_string(), "n4".to_string()])
        );
    }

    // ---- _sanitize_node over batch inputs (vertex.py:492-514) ----

    #[tokio::test]
    async fn sanitize_node_blanks_only_unexecuted_ref_nulls() {
        let exe = StubExecutable::echo();
        let vertex = make_vertex("end_node", invoke_spec(), exe);
        let session = vertex.node_session().expect("session");
        let inputs = json!({
            "gone": null,          // unexecuted ref source -> ""
            "kept_executed": null, // executed source -> null kept
            "kept_const": 1,       // non-null leaf -> kept
            "kept_no_ref": null,   // null but schema not a ref -> kept
            "nested": {"deep": null}
        });
        let schema = json!({
            "gone": "${s1.x}",
            "kept_executed": "${s2.y}",
            "kept_const": "${s3.z}",
            "kept_no_ref": "constant",
            "nested": {"deep": "${s4.w}"}
        });
        stage_executed(&vertex, &["s2", "s3"]);
        let mut inputs = inputs;
        vertex.sanitize_node(&session, &mut inputs, &schema);
        assert_eq!(
            inputs,
            json!({
                "gone": "",
                "kept_executed": null,
                "kept_const": 1,
                "kept_no_ref": null,
                "nested": {"deep": ""}
            })
        );
    }

    #[test]
    fn sanitize_node_zips_lists_at_min_length() {
        let exe = StubExecutable::echo();
        let vertex = make_vertex("end_node", invoke_spec(), exe);
        let session = vertex.node_session().expect("session");
        // schema list longer than inputs (extra ignored), nested arrays
        // against array schemas recurse, mismatched shapes keep the leaf.
        let mut inputs = json!([
            {"a": null},
            {"a": null},
            {"b": 5}
        ]);
        let schema = json!([
            {"a": "${s1.x}"},
            {"a": "${s2.x}"},
            {"a": "${s3.x}"},
            {"a": "${s4.x}"}
        ]);
        vertex.sanitize_node(&session, &mut inputs, &schema);
        assert_eq!(inputs, json!([{"a": ""}, {"a": ""}, {"b": 5}]));
    }

    // ---- _sanitize_node over stream-in inputs (vertex.py:172-176/185-189) ----

    #[tokio::test]
    async fn sanitize_stream_node_blanks_dead_streams_keeps_pending() {
        // s1: unexecuted, manager says known-inactive -> dropped ("").
        // s2: unexecuted, manager says still pending -> kept.
        // s3: executed -> kept. s4: constant non-null -> kept.
        // s5: null constant, unexecuted ref -> "".
        let am = Arc::new(
            MockActorManager::new(Box::new(|| InputValue::Value(Value::Null)))
                .marking_source_inactive(|p| p == "s1"),
        );
        let spec = json!({"io_configs": {}, "abilities": ["collect"], "max_retries": 0});
        let exe = Arc::new(StreamStub::new());
        let vertex = make_stream_vertex("end_node", spec, exe, am.clone());
        let session = vertex.node_session().expect("session");
        let mut inputs = iv_map(vec![
            ("dead", const_stream(vec![json!("x")])),
            ("pending", const_stream(vec![json!("y")])),
            ("executed", const_stream(vec![json!("z")])),
            ("const", InputValue::Value(json!(7))),
            ("null_const", InputValue::Value(Value::Null)),
        ]);
        let schema = json!({
            "dead": "${s1.out}",
            "pending": "${s2.out}",
            "executed": "${s3.out}",
            "const": "${s4.out}",
            "null_const": "${s5.out}"
        });
        stage_executed(&vertex, &["s3"]);
        vertex.sanitize_stream_node(&session, &mut inputs, &schema);
        assert_eq!(
            summarize_input(&inputs),
            json!({
                "dead": "",
                "pending": "<stream>",
                "executed": "<stream>",
                "const": 7,
                "null_const": ""
            })
        );
        // both verdicts consulted the manager for (node, source)
        assert_eq!(
            am.sanitize_probes()
                .into_iter()
                .map(|(c, p)| (c, p))
                .collect::<Vec<_>>(),
            vec![
                ("end_node".to_string(), "s1".to_string()),
                ("end_node".to_string(), "s2".to_string()),
            ]
        );
    }

    #[test]
    fn sanitize_stream_node_without_manager_treats_sources_inactive() {
        // No actor manager: pending = false, so an unexecuted stream source is
        // blanked (the C17 no-manager branch).
        let exe = StubExecutable::echo();
        let vertex = make_vertex("end_node", invoke_spec(), exe);
        let session = vertex.node_session().expect("session");
        let mut inputs = iv_map(vec![("a", const_stream(vec![json!(1)]))]);
        let schema = json!({"a": "${s1.out}"});
        vertex.sanitize_stream_node(&session, &mut inputs, &schema);
        assert_eq!(summarize_input(&inputs), json!({"a": ""}));
    }

    // ---- _sanitize_end_node_inputs (vertex.py:438-467) ----

    #[tokio::test]
    async fn sanitize_end_node_inputs_without_template_is_noop() {
        let mut stub = StubExecutable::with_fn(|inputs| Ok(inputs));
        stub.has_template = false;
        let exe = stub.arc();
        let spec = json!({
            "io_configs": {"inputs_schema": {"a": "${s1.x}"}},
            "stream_io_configs": {"inputs_schema": {"t": "${s2.out}"}},
            "abilities": ["invoke", "collect"],
            "max_retries": 0
        });
        let vertex = make_vertex("end_node", spec, exe.clone());
        let session = vertex.node_session().expect("session");
        let mut inputs = json!({"a": null});
        let schema = json!({"a": "${s1.x}"});
        vertex.sanitize_end_node_inputs(&session, &*exe, &mut inputs, &schema);
        assert_eq!(inputs, json!({"a": null})); // untouched
        assert!(exe.data_source_counts.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn sanitize_end_node_inputs_mix_mode_zeroes_data_source_count() {
        let mut stub = StubExecutable::with_fn(|inputs| Ok(inputs));
        stub.has_template = true;
        let exe = stub.arc();
        let spec = json!({
            "io_configs": {"inputs_schema": {"a": "${s1.x}"}},
            "stream_io_configs": {"inputs_schema": {"t": "${s2.out}"}},
            "abilities": ["invoke", "collect"],
            "max_retries": 0
        });
        let vertex = make_vertex("end_node", spec, exe.clone());
        let session = vertex.node_session().expect("session");
        let mut inputs = json!({"a": null});
        let schema = json!({"a": "${s1.x}"});
        // neither s1 (batch) nor s2 (stream) executed -> template count zeroed
        vertex.sanitize_end_node_inputs(&session, &*exe, &mut inputs, &schema);
        assert_eq!(inputs, json!({"a": ""})); // batch blanking still ran
        assert_eq!(*exe.data_source_counts.lock().unwrap(), vec![0]);
    }

    #[tokio::test]
    async fn sanitize_end_node_inputs_executed_stream_source_keeps_count() {
        let mut stub = StubExecutable::with_fn(|inputs| Ok(inputs));
        stub.has_template = true;
        let exe = stub.arc();
        let spec = json!({
            "io_configs": {"inputs_schema": {"a": "${s1.x}"}},
            "stream_io_configs": {"inputs_schema": {"t": "${s2.out}"}},
            "abilities": ["invoke", "collect"],
            "max_retries": 0
        });
        let vertex = make_vertex("end_node", spec, exe.clone());
        stage_executed(&vertex, &["s2"]);
        let session = vertex.node_session().expect("session");
        let mut inputs = json!({"a": null});
        let schema = json!({"a": "${s1.x}"});
        vertex.sanitize_end_node_inputs(&session, &*exe, &mut inputs, &schema);
        assert_eq!(*exe.data_source_counts.lock().unwrap(), Vec::<usize>::new());
    }

    #[tokio::test]
    async fn sanitize_end_node_inputs_non_mix_mode_skips_count_adjustment() {
        let mut stub = StubExecutable::with_fn(|inputs| Ok(inputs));
        stub.has_template = true;
        let exe = stub.arc();
        // invoke only -> has_stream_call false -> not mix mode
        let spec = json!({
            "io_configs": {"inputs_schema": {"a": "${s1.x}"}},
            "stream_io_configs": {"inputs_schema": {"t": "${s2.out}"}},
            "abilities": ["invoke"],
            "max_retries": 0
        });
        let vertex = make_vertex("end_node", spec, exe.clone());
        let session = vertex.node_session().expect("session");
        let mut inputs = json!({"a": null});
        let schema = json!({"a": "${s1.x}"});
        vertex.sanitize_end_node_inputs(&session, &*exe, &mut inputs, &schema);
        // sanitize_node ran (unexecuted ref blanked), count untouched
        assert_eq!(inputs, json!({"a": ""}));
        assert!(exe.data_source_counts.lock().unwrap().is_empty());
    }

    // ---- _post_invoke End mix-mode extend (vertex.py:550-561) ----

    #[tokio::test]
    async fn post_invoke_end_mix_mode_wraps_and_extends_old_last() {
        // End node with batch + stream abilities: the first call wraps the
        // non-list output; the second call wraps its own frame and appends
        // the previous outputs AFTER it (new first, old appended).
        let counter = Arc::new(AtomicI64::new(0));
        let exe = Arc::new(StubExecutable::with_fn(move |_| {
            let n = counter.fetch_add(1, Ordering::SeqCst);
            if n == 0 {
                Ok(json!({"output": {"a": 1}}))
            } else {
                Ok(json!({"output": {"b": 2}}))
            }
        }));
        let spec = json!({"io_configs": {}, "abilities": ["invoke", "collect"], "max_retries": 0});
        let vertex = make_vertex("end_node", spec, exe);
        vertex.set_end_node(true);

        // NodeFn path so each call's set_outputs is committed (atomic invoke).
        NodeFn::call(&vertex, node_ctx()).await.expect("first call");
        let session = vertex.node_session().expect("session");
        assert_eq!(
            session.state().get_outputs(Some("end_node")),
            Some(json!({"output": [{"a": 1}]}))
        );

        NodeFn::call(&vertex, node_ctx()).await.expect("second call");
        assert_eq!(
            session.state().get_outputs(Some("end_node")),
            Some(json!({"output": [{"b": 2}, {"a": 1}]}))
        );
    }

    #[tokio::test]
    async fn post_invoke_end_node_without_mix_mode_neither_wraps_nor_extends() {
        let exe = StubExecutable::with_fn(|_| Ok(json!({"output": {"a": 1}}))).arc();
        let spec = json!({"io_configs": {}, "abilities": ["invoke"], "max_retries": 0});
        let vertex = make_vertex("end_node", spec, exe);
        vertex.set_end_node(true);
        let ctx = node_ctx();
        NodeFn::call(&vertex, ctx).await.expect("call");
        let session = vertex.node_session().expect("session");
        // no stream ability -> not mix mode: the object output passes through
        assert_eq!(
            session.state().get_outputs(Some("end_node")),
            Some(json!({"output": {"a": 1}}))
        );
    }

    // ---- _clear_interactive (vertex.py:655-658) ----

    #[tokio::test]
    async fn clear_interactive_nulls_truthy_marker_only() {
        let exe = StubExecutable::echo();
        let vertex = make_vertex("end_node", invoke_spec(), exe);
        let session = vertex.node_session().expect("session");
        // stage a truthy marker in the (shared) comp partition and commit it
        let mut data = Map::new();
        data.insert(INTERACTIVE_INPUT.to_string(), json!({"question": "continue?"}));
        session.state().update(data).expect("stage");
        session.state().commit_cmp();
        assert!(session
            .state()
            .get(&json!(INTERACTIVE_INPUT))
            .is_some());

        vertex.clear_interactive(&session).expect("clear");
        let dump = session.state().dump();
        // the null write is buffered under the node id (committed on flush)
        assert_eq!(
            dump["comp_state_updates"]["end_node"][0]["end_node"][INTERACTIVE_INPUT],
            json!(null)
        );

        // absent marker -> no write at all
        let vertex2 = make_vertex("end_node2", invoke_spec(), StubExecutable::echo());
        let session2 = vertex2.node_session().expect("session");
        vertex2.clear_interactive(&session2).expect("clear");
        let dump2 = session2.state().dump();
        assert!(dump2["comp_state_updates"].as_object().unwrap().is_empty());
    }

    // ---- _pre_stream (vertex.py:569-588) ----

    #[tokio::test]
    async fn pre_stream_consumes_with_schema_through_manager() {
        let am = Arc::new(MockActorManager::new(Box::new(|| {
            iv_map(vec![("text", const_stream(vec![json!("x")]))])
        })));
        let spec = json!({
            "io_configs": {},
            "stream_io_configs": {"inputs_schema": {"text": "${s1.out}"}},
            "abilities": ["collect"],
            "max_retries": 0
        });
        let exe = Arc::new(StreamStub::new());
        let vertex = make_stream_vertex("n1", spec, exe, am.clone());
        let inputs = vertex
            .pre_stream(ComponentAbility::Collect)
            .await
            .expect("pre_stream");
        assert_eq!(
            summarize_input(&inputs),
            json!({"text": "<stream>"})
        );
        assert_eq!(
            am.consumed(),
            vec![(
                "n1".to_string(),
                "collect",
                Some(json!({"text": "${s1.out}"}))
            )]
        );
    }

    #[tokio::test]
    async fn pre_stream_without_manager_errors_typed() {
        // Python crashes with AttributeError; Rust reuses stream_call's typed
        // "queue manager is not initialized" error (module docs).
        let spec = json!({"io_configs": {}, "abilities": ["collect"], "max_retries": 0});
        let exe = Arc::new(StreamStub::new());
        let vertex = make_vertex_on("n1", make_session("n1", spec), exe, None);
        let err = match vertex.pre_stream(ComponentAbility::Collect).await {
            Ok(_) => panic!("expected the no-manager error"),
            Err(e) => e,
        };
        let GraphError::Execution(e) = &err else {
            panic!("expected Execution error, got {err:?}")
        };
        assert_eq!(e.status(), StatusCode::GraphVertexStreamCallError);
        assert!(e.message().contains("queue manager is not initialized"), "{e:?}");
    }

    // ---- _post_stream non-End (vertex.py:590-628) ----

    #[tokio::test]
    async fn post_stream_non_end_produces_chunks_then_end_message() {
        let am = Arc::new(MockActorManager::new(Box::new(|| InputValue::Value(Value::Null))));
        let io_state = serde_json::Map::from_iter([(
            "src".to_string(),
            json!({"a": 42}),
        )]);
        let state = Arc::new(InMemoryState::create(Some(io_state), None, None, None, None));
        let spec = json!({
            "io_configs": {"inputs_schema": {"q": "${src.a}"}},
            "stream_io_configs": {"outputs_schema": {"out": "${a}"}},
            "abilities": ["stream"],
            "max_retries": 0
        });
        let mut stub = StreamStub::new();
        stub.stream_chunks = vec![json!({"a": 1}), json!({"a": 2})];
        let exe = Arc::new(stub);
        let mut wf = build_session_with_state("n1", spec, state);
        let am_wide: Arc<dyn ActorManager> = am.clone();
        wf.set_actor_manager(am.clone());
        let vertex = make_vertex_on("n1", Arc::new(wf), exe.clone(), Some(am_wide));

        vertex.call(None).await.expect("call");
        // pre_invoke projected the staged io inputs into on_stream
        assert_eq!(exe.streamed(), vec![json!({"q": 42})]);
        // chunks projected by the stream outputs schema, first_frame on index 0
        assert_eq!(
            am.produced(),
            vec![
                ("n1".to_string(), json!({"out": 1}), true),
                ("n1".to_string(), json!({"out": 2}), false),
            ]
        );
        // the tail is end_message (non-End node), plus call()'s bookkeeping
        assert_eq!(am.end_messages(), vec![("n1".to_string(), "stream")]);
        assert_eq!(am.marked_done(), vec!["n1".to_string()]);
    }

    #[tokio::test]
    async fn transform_strategy_streams_chunks_and_publishes_output() {
        let am = Arc::new(MockActorManager::new(Box::new(|| {
            iv_map(vec![("text", const_stream(vec![json!("x")]))])
        })));
        let spec = json!({"io_configs": {}, "abilities": ["transform"], "max_retries": 0});
        let mut stub = StreamStub::new();
        stub.transform_chunks = vec![json!({"t": 1})];
        stub.stream_out = Some(json!({"final": true}));
        let exe = Arc::new(stub);
        let vertex = make_stream_vertex("n1", spec, exe.clone(), am.clone());

        vertex
            .run_ability_strategy(ComponentAbility::Transform, false, None, None)
            .await
            .expect("transform");
        // on_transform received the consumed map, chunks produced to consumers
        assert_eq!(exe.collected(), vec![json!({"text": "<stream>"})]);
        assert_eq!(
            am.produced(),
            vec![("n1".to_string(), json!({"t": 1}), true)]
        );
        assert_eq!(am.end_messages(), vec![("n1".to_string(), "transform")]);
        // stream_output published into the node's outputs (the strategy call
        // buffers like the engine's per-node run; commit to read it back)
        let session = vertex.node_session().expect("session");
        session.state().commit_cmp();
        assert_eq!(session.state().get_outputs(None), Some(json!({"final": true})));
    }

    // ---- _post_stream End + sub-graph (vertex.py:596-612, 644-650) ----

    #[tokio::test]
    async fn post_stream_end_sub_graph_forwards_payloads_then_end_frame() {
        let (tx, mut rx) = mpsc::channel(8);
        let am = Arc::new(
            MockActorManager::new(Box::new(|| InputValue::Value(Value::Null)))
                .with_sub_channel(tx),
        );
        let spec = json!({"io_configs": {}, "abilities": ["transform"], "max_retries": 0});
        let mut stub = StreamStub::new();
        stub.transform_chunks = vec![json!({"a": 1}), json!({"a": 2})];
        let exe = Arc::new(stub);
        let vertex = make_sub_graph_vertex("end_node", spec, exe, am.clone());
        vertex.set_end_node(true);

        vertex
            .run_ability_strategy(ComponentAbility::Transform, false, None, None)
            .await
            .expect("transform");
        // data frames ride in payload with an empty type (wire convention),
        // the end sentinel carries END_FRAME as its type
        let f1 = rx.recv().await.expect("frame 1");
        assert_eq!(f1.type_, "");
        assert_eq!(f1.payload, json!({"a": 1}));
        let f2 = rx.recv().await.expect("frame 2");
        assert_eq!(f2.type_, "");
        assert_eq!(f2.payload, json!({"a": 2}));
        let end = rx.recv().await.expect("end frame");
        assert_eq!(end.type_, END_FRAME);
        assert_eq!(end.payload, Value::Null);
        // the sub-graph End path never calls end_message
        assert!(am.end_messages().is_empty());
        assert!(am.marked_done().is_empty());
    }

    // ---- _process_chunk End + root (vertex.py:630-641) ----

    #[tokio::test]
    async fn process_chunk_end_root_frames_to_output_writer() {
        let exe = StubExecutable::echo();
        let spec = json!({"io_configs": {}, "abilities": ["collect"], "max_retries": 0});
        // session with an output writer whose emitter fronts our receiver
        let swm = Arc::new(StreamWriterManager::new(None));
        let (emitter, mut rx) = StreamEmitter::new();
        swm.add_writer(
            StreamMode::Output,
            StreamWriter::new(StreamMode::Output, Arc::new(emitter)),
        );
        let mut session = WorkflowSession::new(Some("test_wf"), None, None, None, None);
        session
            .config()
            .add_workflow_config(
                "test_wf",
                json!({"card": {"name": "test"}, "spec": {"comp_configs": {"end_node": spec}}}),
            )
            .expect("add_workflow_config");
        session.set_stream_writer_manager(swm);
        let session = Arc::new(session);
        let vertex = make_vertex_on("end_node", session, exe, None);
        vertex.set_end_node(true);

        // a bare chunk is framed as END_NODE_STREAM with its index
        vertex
            .process_chunk(json!({"x": 1}), true, 0, false, ComponentAbility::Collect)
            .await
            .expect("chunk 1");
        let frame = rx.recv().await.expect("frame 1");
        assert_eq!(frame.type_, END_NODE_STREAM);
        assert_eq!(frame.index, 0);
        assert_eq!(frame.payload, json!({"x": 1}));

        // a chunk already in the OutputSchema wire shape passes through
        vertex
            .process_chunk(
                json!({"type": "custom", "index": 5, "payload": "keep"}),
                true,
                3,
                false,
                ComponentAbility::Collect,
            )
            .await
            .expect("chunk 2");
        let frame = rx.recv().await.expect("frame 2");
        assert_eq!(frame.type_, "custom");
        assert_eq!(frame.index, 5);
        assert_eq!(frame.payload, json!("keep"));
    }

    // ---- collect strategy end-to-end with End sanitize (vertex.py:163-176) ----

    #[tokio::test]
    async fn collect_strategy_sanitizes_end_node_stream_inputs() {
        // End COLLECT: the consumed map's dead stream source is dropped before
        // on_collect sees it (the manager marks s1 known-inactive).
        let am = Arc::new(
            MockActorManager::new(Box::new(|| {
                iv_map(vec![("text", const_stream(vec![json!("x")]))])
            }))
            .marking_source_inactive(|_| true),
        );
        let spec = json!({
            "io_configs": {},
            "stream_io_configs": {"inputs_schema": {"text": "${s1.out}"}},
            "abilities": ["collect"],
            "max_retries": 0
        });
        let exe = Arc::new(StreamStub::with_collect(|iv| Ok(summarize_input(&iv))));
        let vertex = make_stream_vertex("end_node", spec, exe.clone(), am.clone());
        vertex.set_end_node(true);

        vertex
            .run_ability_strategy(ComponentAbility::Collect, false, None, None)
            .await
            .expect("collect");
        // the stream leaf was replaced by "" before on_collect
        assert_eq!(exe.collected(), vec![json!({"text": ""})]);
        // the pending verdict consulted the manager for (end_node, s1)
        assert_eq!(
            am.sanitize_probes(),
            vec![("end_node".to_string(), "s1".to_string())]
        );
        // on_collect's result went through post_invoke into the outputs
        // (buffered by the direct strategy call; commit to read it back)
        let session = vertex.node_session().expect("session");
        session.state().commit_cmp();
        assert_eq!(session.state().get_outputs(None), Some(json!({"text": ""})));
    }

    // ---- stream_call (vertex.py:718-798, C19) ----

    /// A `DoneCallback` that captures the error it receives.
    fn capture_cb() -> (Arc<Mutex<Option<BaseError>>>, DoneCallback) {
        let slot: Arc<Mutex<Option<BaseError>>> = Arc::new(Mutex::new(None));
        let sink = Arc::clone(&slot);
        (
            slot,
            Arc::new(move |e| {
                *sink.lock().expect("lock") = Some(e);
            }),
        )
    }

    /// Take the vertex's armed stream-done receiver (post-`stream_call`).
    fn take_stream_done_rx(
        vertex: &Vertex,
    ) -> oneshot::Receiver<Result<bool, GraphError>> {
        vertex
            .stream_done_rx
            .lock()
            .expect("stream_done_rx lock")
            .take()
            .expect("armed receiver")
    }

    #[tokio::test]
    async fn stream_call_without_manager_resolves_error_and_fires_callback() {
        // Python 723-732: the early return sits before the try — the future
        // resolves with the error object, the callback fires, and the outer
        // event is never set.
        let spec = json!({"io_configs": {}, "abilities": ["collect"], "max_retries": 0});
        let exe = Arc::new(StreamStub::new());
        let vertex = make_vertex_on("n1", make_session("n1", spec), exe, None);
        let (captured, done_callback) = capture_cb();

        let event = Arc::new(Notify::new());
        vertex
            .stream_call(Arc::clone(&event), done_callback)
            .await
            .expect("stream_call never raises");

        let captured = captured.lock().expect("lock").take().expect("callback fired");
        assert_eq!(captured.status(), StatusCode::GraphVertexStreamCallError);
        assert_eq!(captured.message(), "queue manager is not initialized");
        assert_eq!(captured.params().get("node_id"), Some(&json!("n1")));
        // The future resolved with the error itself (Python set_result(error)).
        match take_stream_done_rx(&vertex).await {
            Ok(Err(GraphError::Execution(be))) => {
                assert_eq!(be.status(), StatusCode::GraphVertexStreamCallError);
                assert_eq!(be.message(), "queue manager is not initialized");
            }
            other => panic!("expected the execution error, got {other:?}"),
        }
        assert!(vertex.stream_done_resolved.load(Ordering::SeqCst));
        assert_eq!(vertex.stream_call_count.load(Ordering::SeqCst), 1);
        // The early return skips event.set() (vertex.py:740 is inside the try).
        tokio::time::timeout(std::time::Duration::from_millis(50), event.notified())
            .await
            .expect_err("the outer event must not fire");
    }

    #[tokio::test]
    async fn stream_call_collect_roundtrip_resolves_true() {
        let am = Arc::new(MockActorManager::new(Box::new(|| {
            iv_map(vec![("text", const_stream(vec![json!("x")]))])
        })));
        let spec = json!({
            "io_configs": {},
            "stream_io_configs": {"inputs_schema": {"text": "${s1.out}"}},
            "abilities": ["collect"],
            "max_retries": 0
        });
        let exe = Arc::new(StreamStub::with_collect(|_| Ok(json!({"ok": 1}))));
        let vertex = make_stream_vertex("n1", spec, exe.clone(), am.clone());
        let (captured, done_callback) = capture_cb();

        vertex
            .stream_call(Arc::new(Notify::new()), done_callback)
            .await
            .expect("stream_call");

        assert!(captured.lock().expect("lock").is_none());
        match take_stream_done_rx(&vertex).await {
            Ok(Ok(true)) => {}
            other => panic!("expected the resolved Ok(true), got {other:?}"),
        }
        // The collect ability ran through pre_stream (one consume) and
        // on_collect.
        assert_eq!(exe.collected(), vec![json!({"text": "<stream>"})]);
        assert_eq!(am.consumed().len(), 1);
        assert!(vertex.stream_called());
    }

    #[tokio::test]
    async fn stream_call_gates_each_ability_then_fires_outer_event_before_bodies() {
        // Two stream abilities: pre_stream registration is serial (the second
        // consume only starts after the first gate fired) while bodies run
        // concurrently (the slow collect body finishes after the outer event
        // and after transform's pre_stream).
        let log: Arc<Mutex<Vec<&'static str>>> = Arc::new(Mutex::new(Vec::new()));
        let consume_log = Arc::clone(&log);
        let am = Arc::new(MockActorManager::new(Box::new(move || {
            consume_log.lock().expect("lock").push("consume");
            iv_map(vec![("text", const_stream(vec![json!("x")]))])
        })));
        let body_log = Arc::clone(&log);
        let mut stub = StreamStub::with_collect(move |_| {
            body_log.lock().expect("lock").push("collect_body");
            Ok(Value::Null)
        });
        stub.collect_delay_ms = Some(50);
        let exe = Arc::new(stub);
        let spec = json!({
            "io_configs": {},
            "stream_io_configs": {"inputs_schema": {"text": "${s1.out}"}},
            "abilities": ["collect", "transform"],
            "max_retries": 0
        });
        let vertex = make_stream_vertex("n1", spec, exe, am);
        let (captured, done_callback) = capture_cb();

        let event = Arc::new(Notify::new());
        let watched = Arc::clone(&event);
        let watcher_log = Arc::clone(&log);
        let watcher =
            tokio::spawn(async move {
                watched.notified().await;
                watcher_log.lock().expect("lock").push("outer_event");
            });
        vertex.stream_call(event, done_callback).await.expect("stream_call");
        watcher.await.expect("watcher");

        assert_eq!(*log.lock().expect("lock"), vec!["consume", "consume", "outer_event", "collect_body"]);
        assert!(captured.lock().expect("lock").is_none());
    }

    #[tokio::test]
    async fn stream_call_reports_first_error_in_ability_order() {
        // Both stream abilities fail; the slower collect is first in ability
        // order, so it wins over the fast transform failure (gather's task
        // order, not completion order — the C19 index tagging).
        let am = Arc::new(MockActorManager::new(Box::new(|| {
            iv_map(vec![("text", const_stream(vec![json!("x")]))])
        })));
        let mut stub = StreamStub::with_collect(|_| {
            Err(GraphError::Execution(build_error(
                StatusCode::WorkflowComponentExecutionError,
                "collect boom",
            )))
        });
        stub.collect_delay_ms = Some(50);
        *stub.transform_err.lock().expect("lock") = Some(GraphError::Execution(
            build_error(StatusCode::WorkflowComponentExecutionError, "transform boom"),
        ));
        let exe = Arc::new(stub);
        let spec = json!({
            "io_configs": {},
            "stream_io_configs": {"inputs_schema": {"text": "${s1.out}"}},
            "abilities": ["collect", "transform"],
            "max_retries": 0
        });
        let vertex = make_stream_vertex("n1", spec, exe, am);
        let (captured, done_callback) = capture_cb();

        vertex
            .stream_call(Arc::new(Notify::new()), done_callback)
            .await
            .expect("stream_call itself returns Ok");

        let captured = captured.lock().expect("lock").take().expect("callback fired");
        assert_eq!(captured.message(), "collect boom");
        match take_stream_done_rx(&vertex).await {
            Ok(Err(GraphError::Execution(be))) => assert_eq!(be.message(), "collect boom"),
            other => panic!("expected the execution error, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn call_receives_the_stream_error_from_stream_call() {
        // call()'s step 3 awaits the stream-done future and re-raises the
        // resolved error (Python `raise result`, vertex.py:704).
        let am = Arc::new(MockActorManager::new(Box::new(|| {
            iv_map(vec![("text", const_stream(vec![json!("x")]))])
        })));
        let spec = json!({
            "io_configs": {},
            "stream_io_configs": {"inputs_schema": {"text": "${s1.out}"}},
            "abilities": ["collect"],
            "max_retries": 0
        });
        let exe = Arc::new(StreamStub::with_collect(|_| {
            Err(GraphError::Execution(build_error(
                StatusCode::WorkflowComponentExecutionError,
                "collect boom",
            )))
        }));
        let vertex = Arc::new(make_stream_vertex("n1", spec, exe, am));
        let (_captured, done_callback) = capture_cb();

        let streamer = Arc::clone(&vertex);
        let task = tokio::spawn(async move {
            streamer
                .stream_call(Arc::new(Notify::new()), done_callback)
                .await
        });
        // call() must observe the armed generation — wait for the count
        // increment (the first statement pair under the rx lock).
        while vertex.stream_call_count.load(Ordering::SeqCst) == 0 {
            tokio::task::yield_now().await;
        }

        let err = match vertex.call(None).await {
            Ok(()) => panic!("expected the stream error at call"),
            Err(e) => e,
        };
        let GraphError::Execution(be) = &err else {
            panic!("expected Execution error, got {err:?}")
        };
        assert_eq!(be.message(), "collect boom");
        task.await.expect("join").expect("stream_call");
    }

    /// Field-based [`StreamTopology`] double (the manager tests' `Topo`).
    struct VTopo {
        edges: IndexMap<String, Vec<String>>,
        abilities: HashMap<String, Vec<ComponentAbility>>,
        groups: IndexMap<String, Vec<Vec<String>>>,
    }

    impl VTopo {
        fn new() -> Self {
            Self {
                edges: IndexMap::new(),
                abilities: HashMap::new(),
                groups: IndexMap::new(),
            }
        }
    }

    impl StreamTopology for VTopo {
        fn stream_edges(&self) -> &IndexMap<String, Vec<String>> {
            &self.edges
        }
        fn node_abilities(&self, node_id: &str) -> Option<&[ComponentAbility]> {
            self.abilities.get(node_id).map(|v| v.as_slice())
        }
        fn stream_source_groups(&self) -> &IndexMap<String, Vec<Vec<String>>> {
            &self.groups
        }
    }

    #[tokio::test]
    async fn stream_actor_manager_drives_a_real_vertex_stream_call() {
        // Full loop over the concrete manager (C19): produce → actor.send →
        // spawn stream_call → pre_stream parks the generator → chunk + end
        // route through the processor → on_collect drains → stream_done
        // resolves → the awaiting call() proceeds.
        let mut topo = VTopo::new();
        topo.edges.insert("p".to_string(), vec!["c".to_string()]);
        topo.abilities.insert(
            "p".to_string(),
            vec![ComponentAbility::Stream, ComponentAbility::Invoke],
        );
        topo.abilities
            .insert("c".to_string(), vec![ComponentAbility::Collect]);

        let spec = json!({
            "io_configs": {},
            "stream_io_configs": {"inputs_schema": {"text": "${p.text}"}},
            "abilities": ["collect"],
            "max_retries": 0
        });
        let mut stub = StreamStub::with_collect(|_| Ok(Value::Null));
        stub.drain_collect = true;
        let stub = Arc::new(stub);
        let exe: Arc<dyn Executable> = stub.clone();

        // Wire the manager through a SubWorkflowSession: WorkflowSession's
        // `set_actor_manager` needs `&mut` (blocked by the manager's own
        // Weak keeping `Arc::get_mut` unavailable), while SubWorkflowSession
        // keeps an interior-mutability slot (the `&self` setter, internal.rs).
        let wf: Arc<dyn BaseSession> = Arc::new(build_session("c", spec));
        let sub = Arc::new(SubWorkflowSession::new(wf.clone(), "c", None, "test_wf"));
        let vertex = Arc::new(Vertex::new("c", exe.clone()));
        let mut graph = StreamGraph::new();
        let consumer: Arc<dyn StreamConsumer> = vertex.clone();
        graph.add_stream_consumer(consumer, "c");
        let manager = {
            let base: Arc<dyn BaseSession> = sub.clone();
            Arc::new(StreamActorManager::new(&topo, &graph, false, &base).expect("manager"))
            // `base` drops here — the manager kept only a Weak.
        };
        sub.set_actor_manager(manager.clone());
        let am: Arc<dyn ActorManager> = manager.clone();
        assert!(vertex.init(sub, None, Some(am)));

        // First frame starts the actor: send awaits the readiness event that
        // stream_call fires only after pre_stream parked the generator.
        manager
            .produce("p", json!({"text": "hi"}), ComponentAbility::Stream, true)
            .await
            .expect("produce");

        // call() observes the armed generation (count already 1 — send's
        // readiness wait guarantees the arming happened).
        assert_eq!(vertex.stream_call_count.load(Ordering::SeqCst), 1);
        let caller = Arc::clone(&vertex);
        let call_task = tokio::spawn(async move { caller.call(None).await });

        // End of the producer's stream closes the parked generator; the
        // collect body then finishes and resolves stream_done.
        manager
            .end_message("p", ComponentAbility::Stream)
            .await
            .expect("end message");

        call_task.await.expect("join").expect("call");
        // The routed chunk reached the parked generator leaf.
        assert_eq!(stub.drained(), vec![json!({"text": ["hi"]})]);
    }
}
