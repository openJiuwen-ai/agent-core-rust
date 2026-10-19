//! Pregel engine: the super-step loop and the runnable graph.
//!
//! Ported from Python `openjiuwen.core.graph.pregel.engine` (v0.1.19):
//! `PregelLoop` (init / run_step / _save_state_on_error) + `Pregel` (run).
//!
//! ## Python → Rust mapping
//!
//! | Python | Rust | Note |
//! |---|---|---|
//! | `PregelLoop(graph, config)` holding the live graph | [`PregelLoop`] holding **cloned** pieces | `run(&self)` cannot produce an `Arc<Pregel>`, so the loop clones nodes / initial / after_step / saver and builds its channel manager from [`Channel::clone_box`] copies |
//! | channels shared across runs | fresh clone per run | Python's loop mutates the graph's live channels, persisting state between runs of one `Pregel`; Rust runs are hermetic — cross-run continuity is the store's job (resume restores channel state explicitly) |
//! | `after_step` sync **or** coroutine (`iscoroutinefunction`) | [`AfterStep`] — one async shape | the closure reads the loop synchronously, then returns the async remainder |
//! | `except Exception` → wrap into `PREGEL_GRAPH_SUPER_STEP_EXECUTION_ERROR` | closed [`GraphError`] enum | every Rust error is typed; the wrap fires for `Execution` carrying the **generic** `StatusCode::Error` — the raw-exception stand-in established in C10 (`task.rs`). Typed `BaseError`s re-raise untouched, like Python's `isinstance(e, BaseError)` branch |
//! | `asyncio.CancelledError` bypasses `except Exception` (BaseException) | defensive `Err(Cancelled)` arm | `wait_all` never surfaces `Cancelled` as its error (C10 records cancellations instead), so the arm cannot fire today — kept for boundary parity |
//! | `_save_state_on_error` lets a save failure replace the graph error | save error logged and swallowed | design-doc decision: the graph's own error must survive |
//!
//! ## Checkpointing model
//!
//! **Only the error path writes a checkpoint** — a super-step that completes
//! normally never persists (Python parity, at-least-once semantics). Resume
//! state is keyed by namespace; a nested graph's namespace is
//! `{parent_ns}:{node}:{version}` (see `task.rs`).

use std::sync::Arc;

use futures::future::BoxFuture;
use indexmap::IndexMap;
use serde_json::Value;

use super::base::{Channel, PregelNode};
use super::channels::ChannelManager;
use super::config::PregelConfig;
use super::constants::{END, START};
use super::message::Message;
use super::task::TaskExecutorPool;
use crate::common::exception::{build_error, StatusCode};
use crate::graph::error::{GraphError, Interrupt};
use crate::graph::hooks::{self, events, EventPayload};
use crate::graph::store::{create_state, GraphState, PendingNode, Store};

/// Python truthiness for optional config strings: `None` **and** `""` are
/// falsy (e.g. `if config.get(SESSION_ID) and ...`).
fn non_empty(opt: &Option<String>) -> bool {
    opt.as_deref().is_some_and(|s| !s.is_empty())
}

/// After-step callback (Python accepts a sync function or a coroutine).
///
/// The closure runs synchronously against the loop — typically recording
/// `step` / `active_nodes` — and returns the async remainder.
pub type AfterStep = Arc<dyn Fn(&PregelLoop) -> BoxFuture<'static, ()> + Send + Sync>;

/// `Pregel::run`'s result (Python returns `{}` or `{"__interrupt__": value}`).
#[derive(Debug)]
pub enum PregelRunOutcome {
    /// Normal completion — Python `run()` returns `{}`.
    Completed,
    /// Top-level interrupt — Python returns `{"__interrupt__": e.value}`.
    /// A nested (non-top-level) graph re-raises instead; see [`Pregel::run`].
    Interrupted(Vec<Interrupt>),
}

// ---- Pregel ----

/// A runnable Pregel graph (Python `Pregel`).
///
/// Field-by-field parity with Python's constructor
/// (`nodes` / `channels` / `initial=START` / `store=None` / `after_step=None`).
pub struct Pregel {
    pub nodes: IndexMap<String, Arc<PregelNode>>,
    /// key: node name → its channels (Python keeps a flat `List[Channel]`).
    pub channels: Vec<Box<dyn Channel>>,
    pub initial: String,
    pub store: Option<Arc<dyn Store>>,
    pub after_step: Option<AfterStep>,
}

impl Pregel {
    /// `Pregel(nodes, channels)` — the rest defaults (initial = `__start__`).
    pub fn new(nodes: IndexMap<String, Arc<PregelNode>>, channels: Vec<Box<dyn Channel>>) -> Self {
        Self {
            nodes,
            channels,
            initial: START.to_string(),
            store: None,
            after_step: None,
        }
    }

    /// Run the graph (Python `Pregel.run`, engine.py:231-286).
    ///
    /// - normal → [`PregelRunOutcome::Completed`];
    /// - interrupt at **top level** → [`PregelRunOutcome::Interrupted`]
    ///   (Python returns `{"__interrupt__": value}`); a nested graph
    ///   (`parent_ns` set) re-raises `GraphError::Interrupt` so the outer
    ///   node task carries it;
    /// - any other error propagates as `Err`.
    pub async fn run(&self, config: Option<PregelConfig>) -> Result<PregelRunOutcome, GraphError> {
        let mut inner = config.unwrap_or_default().create_inner();
        // Python: `is_top_level = not inner_config.get(PARENT_NS)` — absent or
        // empty means top level, and the top level promotes its own ns to
        // parent_ns so subgraph descent has a base.
        let is_top_level = !non_empty(&inner.parent_ns);
        if is_top_level {
            if let Some(ns) = inner.ns.clone() {
                inner.parent_ns = Some(ns);
            }
        }

        log::info!(
            target: "openjiuwen::graph",
            "Pregel graph engine execution started, session_id='{}', graph_id='{}', is_top_level={is_top_level}",
            inner.session_id.as_deref().unwrap_or(""),
            inner.ns.as_deref().unwrap_or("")
        );

        let mut loop_ = PregelLoop::new(self, inner.clone());
        if let Err(e) = loop_.init().await {
            // Python's try-block only handles GraphInterrupt, which init cannot
            // produce — every init error (e.g. a bad flush target) propagates
            // untouched, without LOOP_FINISHED.
            return Err(e);
        }
        emit_loop_started(&inner).await;

        let mut overall: Result<(), GraphError> = Ok(());
        loop {
            match loop_.run_step().await {
                Ok(true) => continue,
                Ok(false) => break,
                Err(e) => {
                    overall = Err(e);
                    break;
                }
            }
        }

        match overall {
            Ok(()) => {
                emit_loop_finished(&inner, loop_.step).await;
                log::info!(
                    target: "openjiuwen::graph",
                    "Pregel graph engine execution completed, session_id='{}', graph_id='{}', total_steps={}",
                    inner.session_id.as_deref().unwrap_or(""),
                    inner.ns.as_deref().unwrap_or(""),
                    loop_.step
                );
                Ok(PregelRunOutcome::Completed)
            }
            Err(GraphError::Interrupt(vs)) => {
                // LOOP_FINISHED and the completion log fire on the interrupt
                // path too (engine.py:270-282).
                emit_loop_finished(&inner, loop_.step).await;
                log::info!(
                    target: "openjiuwen::graph",
                    "Pregel graph engine execution interrupted, session_id='{}', graph_id='{}', total_steps={}",
                    inner.session_id.as_deref().unwrap_or(""),
                    inner.ns.as_deref().unwrap_or(""),
                    loop_.step
                );
                if is_top_level {
                    Ok(PregelRunOutcome::Interrupted(vs))
                } else {
                    Err(GraphError::Interrupt(vs))
                }
            }
            Err(e) => Err(e),
        }
    }
}

async fn emit_loop_started(config: &PregelConfig) {
    let mut payload = EventPayload::new();
    payload.insert(
        "graph_id".to_string(),
        config.ns.clone().map(Value::String).unwrap_or(Value::Null),
    );
    hooks::emit(events::LOOP_STARTED, payload).await;
}

async fn emit_loop_finished(config: &PregelConfig, total_steps: i64) {
    let mut payload = EventPayload::new();
    payload.insert(
        "graph_id".to_string(),
        config.ns.clone().map(Value::String).unwrap_or(Value::Null),
    );
    payload.insert("total_steps".to_string(), Value::from(total_steps));
    hooks::emit(events::LOOP_FINISHED, payload).await;
}

// ---- PregelLoop ----

/// One execution of a graph: the super-step loop (Python `PregelLoop`).
///
/// Holds cloned pieces of the [`Pregel`] it runs (see the module docs) plus
/// the mutable loop state: step counter, channel manager, executor, retry
/// queue and per-node execution versions.
pub struct PregelLoop {
    nodes: IndexMap<String, Arc<PregelNode>>,
    manager: ChannelManager,
    step: i64,
    max_step: i64,
    config: PregelConfig,
    saver: Option<Arc<dyn Store>>,
    active_nodes: Vec<String>,
    executor: Option<TaskExecutorPool>,
    /// Failed/interrupted nodes restored from a checkpoint; scheduled first in
    /// the next super-step (Python `_retry_pending_nodes`).
    retry_pending_nodes: IndexMap<String, PendingNode>,
    /// Execution count per node (Python `defaultdict(int)`); the version feeds
    /// the subgraph namespace `{parent_ns}:{node}:{version}`.
    node_version: IndexMap<String, i64>,
    initial: String,
    after_step: Option<AfterStep>,
}

/// Python `_is_resume`: a fetched state resumes the loop when anything is
/// still pending (failed nodes, unflushed buffer, or live channel state).
fn is_resume_state(state: &GraphState) -> bool {
    !state.pending_node.is_empty()
        || !state.pending_buffer.is_empty()
        || !state.channel_values.is_empty()
}

impl PregelLoop {
    pub fn new(graph: &Pregel, config: PregelConfig) -> Self {
        Self {
            nodes: graph.nodes.clone(),
            // Fresh channel copies each run — see the module docs.
            manager: ChannelManager::new(
                graph.channels.iter().map(|c| c.clone_box()).collect(),
            ),
            step: 0,
            max_step: 0,
            config,
            saver: graph.store.clone(),
            active_nodes: Vec::new(),
            executor: None,
            retry_pending_nodes: IndexMap::new(),
            node_version: IndexMap::new(),
            initial: graph.initial.clone(),
            after_step: graph.after_step.clone(),
        }
    }

    /// Step counter (Python `loop.step`, read by after_step callbacks).
    pub fn step(&self) -> i64 {
        self.step
    }

    /// Nodes scheduled for the current super-step (Python `loop.active_nodes`).
    pub fn active_nodes(&self) -> &[String] {
        &self.active_nodes
    }

    /// This loop's config (Python `loop.config`).
    pub fn config(&self) -> &PregelConfig {
        &self.config
    }

    /// Prepare the first super-step (Python `init`, engine.py:39-62).
    ///
    /// Resume when a checkpoint exists and holds pending work: restore channel
    /// state, node versions and the step (the recursion budget resets relative
    /// to it), re-buffer unflushed messages and queue the failed nodes for
    /// retry. Otherwise buffer the initial trigger — the initial node messages
    /// itself — and flush.
    pub async fn init(&mut self) -> Result<(), GraphError> {
        self.executor = Some(TaskExecutorPool::new(self.config.clone()));
        self.max_step = self.config.limit() as i64;

        let mut state: Option<GraphState> = None;
        if non_empty(&self.config.session_id) && non_empty(&self.config.ns) {
            if let Some(saver) = self.saver.clone() {
                let sid = self.config.session_id.clone().expect("checked non-empty");
                let ns = self.config.ns.clone().expect("checked non-empty");
                state = saver.get(&sid, &ns).await?;
            }
        }

        match state {
            Some(s) if is_resume_state(&s) => {
                self.manager.restore(&s.channel_values);
                self.node_version = s.node_version;
                self.step = s.step;
                self.max_step = s.step + self.config.limit() as i64;
                for msg in s.pending_buffer {
                    self.manager.buffer_message(msg);
                }
                if !s.pending_node.is_empty() {
                    self.retry_pending_nodes = s.pending_node;
                }
            }
            _ => {
                // Fresh run: the initial node triggers itself.
                let initial = self.initial.clone();
                self.manager
                    .buffer_message(Message::trigger(initial.clone(), initial));
                self.manager.flush()?;
            }
        }
        Ok(())
    }

    /// Advance one super-step, checkpointing on error (Python `run_step`).
    ///
    /// Error policy (engine.py:64-97): log non-interrupt failures, persist the
    /// error state, then re-raise. `GraphInterrupt` / `RecursionError` /
    /// typed `BaseError`s re-raise untouched; the generic `StatusCode::Error`
    /// (raw-exception stand-in, cf. `task.rs`) wraps into
    /// `PREGEL_GRAPH_SUPER_STEP_EXECUTION_ERROR`.
    pub async fn run_step(&mut self) -> Result<bool, GraphError> {
        match self.run_step_inner().await {
            Ok(v) => Ok(v),
            Err(e) => {
                if !e.is_interrupt() {
                    log::error!(
                        target: "openjiuwen::graph",
                        "Failed to run graph super-step[{}], session_id='{}', graph_id='{}', active_nodes='{:?}', error='{e}'",
                        self.step,
                        self.config.session_id.as_deref().unwrap_or(""),
                        self.config.ns.as_deref().unwrap_or(""),
                        self.active_nodes
                    );
                }
                self.save_state_on_error().await;
                match e {
                    GraphError::Interrupt(_)
                    | GraphError::Cancelled
                    | GraphError::RecursionLimit { .. } => Err(e),
                    GraphError::Execution(be) => {
                        if be.status() == StatusCode::Error {
                            Err(GraphError::Execution(build_error(
                                StatusCode::PregelGraphSuperStepExecutionError,
                                be.message().to_string(),
                            )))
                        } else {
                            Err(GraphError::Execution(be))
                        }
                    }
                }
            }
        }
    }

    /// The five-phase super-step (Python `_run_step`, engine.py:99-172).
    async fn run_step_inner(&mut self) -> Result<bool, GraphError> {
        log::debug!(
            target: "openjiuwen::graph",
            "Start to run graph super-step[{}], session_id='{}', graph_id='{}', active_nodes='{:?}'",
            self.step,
            self.config.session_id.as_deref().unwrap_or(""),
            self.config.ns.as_deref().unwrap_or(""),
            self.active_nodes
        );

        // 1. Determine this round's tasks.
        if !self.retry_pending_nodes.is_empty() {
            // Retry the checkpointed failures. NOTE: no version bump — a
            // retried node reuses its subgraph namespace so its nested
            // checkpoint is found again.
            self.active_nodes = self.retry_pending_nodes.keys().cloned().collect();
            self.retry_pending_nodes.clear();
        } else {
            let ready_nodes = self.manager.get_ready_nodes();
            self.active_nodes = Vec::new();
            for n in ready_nodes {
                if self.nodes.contains_key(&n) && n != END {
                    self.active_nodes.push(n.clone());
                    *self.node_version.entry(n).or_insert(0) += 1;
                }
            }
        }

        // 2. Idle detection: nothing runnable — done when the buffer is also
        // empty, otherwise flush-only (still consumes a recursion step).
        if self.active_nodes.is_empty() {
            if self.manager.is_empty() {
                return Ok(false);
            }
            self.manager.flush()?;
            self.step += 1;
            return Ok(true);
        }

        // 3. Recursion limit — before consuming or scheduling (Python raises
        // RecursionError here; the checkpoint keeps this step's channel state).
        if self.step > self.max_step {
            return Err(GraphError::RecursionLimit {
                current: self.step as usize,
                max: self.max_step as usize,
            });
        }

        // 4. Consume the nodes' channels, then submit them.
        for name in &self.active_nodes {
            self.manager.consume(name);
        }
        for name in &self.active_nodes {
            let Some(node) = self.nodes.get(name) else {
                // Python would KeyError here and the run_step handler would
                // wrap it; keep the typed equivalent.
                return Err(self.structural_error(format!(
                    "active node '{name}' not found in graph"
                )));
            };
            let Some(&version) = self.node_version.get(name) else {
                return Err(self.structural_error(format!(
                    "node '{name}' has no version recorded"
                )));
            };
            let Some(executor) = self.executor.as_mut() else {
                return Err(self.structural_error("executor missing — init() not called"));
            };
            executor.submit(node.clone(), version);
        }

        // 5. Wait for the pool, then merge its output into the channels.
        {
            let Some(executor) = self.executor.as_mut() else {
                return Err(self.structural_error("executor missing — init() not called"));
            };
            match executor.wait_all().await {
                Err(GraphError::Cancelled) => {
                    // Python: cancel_all + re-raise (outer cancellation). The
                    // pool never surfaces Cancelled as its own error (C10), so
                    // this arm is defensive boundary parity.
                    executor.cancel_all().await;
                    return Err(GraphError::Cancelled);
                }
                other => other?,
            }
            // Succeed messages that were never flushed stay available for
            // save_state_on_error when a later step fails.
            for msg in std::mem::take(&mut executor.succeed_messages) {
                self.manager.buffer_message(msg);
            }
        }
        self.manager.flush()?;
        if let Some(executor) = self.executor.as_mut() {
            executor.clear();
        }

        // after_step — only after a fully successful step, before the bump.
        if let Some(callback) = &self.after_step {
            callback(self).await;
        }
        self.step += 1;
        Ok(true)
    }

    fn structural_error(&self, message: impl Into<String>) -> GraphError {
        GraphError::Execution(build_error(
            StatusCode::PregelGraphSuperStepExecutionError,
            message,
        ))
    }

    /// Persist the error state (Python `_save_state_on_error`, engine.py:174-206).
    ///
    /// Silent without session/ns/store; the snapshot keeps the manager's
    /// buffer, the executor's unflushed successes and its failure map, plus
    /// channel state and node versions. A failing save is logged and
    /// swallowed so the graph's own error survives (design-doc decision).
    async fn save_state_on_error(&mut self) {
        log::debug!(
            target: "openjiuwen::graph",
            "Failed to run graph super-step[{}], caused by save state, session_id='{}', graph_id='{}', active_nodes='{:?}'",
            self.step,
            self.config.session_id.as_deref().unwrap_or(""),
            self.config.ns.as_deref().unwrap_or(""),
            self.active_nodes
        );
        let (Some(session_id), Some(ns), Some(saver)) = (
            self.config.session_id.clone(),
            self.config.ns.clone(),
            self.saver.clone(),
        ) else {
            return;
        };
        if session_id.is_empty() || ns.is_empty() {
            return;
        }
        // Python aliases the manager buffer and extends it with the executor's
        // unflushed successes; the manager is dead after the error, so a
        // clone-and-take is the equivalent snapshot.
        let mut pending_buffer: Vec<Message> = self.manager.buffer().to_vec();
        let mut pending_node = IndexMap::new();
        if let Some(executor) = self.executor.as_mut() {
            pending_buffer.append(&mut executor.succeed_messages);
            pending_node = executor.failed.clone();
        }
        let state = create_state(
            ns.clone(),
            self.step,
            self.manager.snapshot(),
            Some(pending_buffer),
            Some(pending_node),
            Some(self.node_version.clone()),
        );
        if let Err(e) = saver.save(&session_id, &ns, &state).await {
            log::error!(
                target: "openjiuwen::graph",
                "Failed to save graph state on error, session_id='{session_id}', graph_id='{ns}', error='{e}'"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::exception::BaseError;
    use crate::graph::pregel::base::{IRouter, NodeCtx, NodeFn};
    use crate::graph::pregel::channels::{BarrierChannel, TriggerChannel};
    use crate::graph::pregel::router::{
        BarrierRouter, ConditionalRouter, Selector, StaticRouter,
    };
    use async_trait::async_trait;
    use std::collections::{HashMap, HashSet};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    // ---- shared test store (Python uses the checkpointer's graph store) ----

    /// In-memory async `Store`; `delete(Some(prefix))` cascades by namespace
    /// prefix (the contract test 7's cleanup assertions rely on).
    #[derive(Default)]
    struct MemStore {
        map: std::sync::Mutex<HashMap<(String, String), GraphState>>,
    }

    impl MemStore {
        fn new() -> Arc<Self> {
            Arc::new(Self::default())
        }
    }

    #[async_trait]
    impl Store for MemStore {
        async fn get(&self, session_id: &str, ns: &str) -> Result<Option<GraphState>, BaseError> {
            Ok(self
                .map
                .lock()
                .expect("lock")
                .get(&(session_id.to_string(), ns.to_string()))
                .cloned())
        }

        async fn save(&self, session_id: &str, ns: &str, state: &GraphState) -> Result<(), BaseError> {
            self.map
                .lock()
                .expect("lock")
                .insert((session_id.to_string(), ns.to_string()), state.clone());
            Ok(())
        }

        async fn delete(&self, session_id: &str, ns: Option<&str>) -> Result<(), BaseError> {
            self.map.lock().expect("lock").retain(|(s, n), _| {
                if s != session_id {
                    return true;
                }
                match ns {
                    None => false,
                    Some(prefix) => !n.starts_with(prefix),
                }
            });
            Ok(())
        }
    }

    // ---- after_step trace ----

    #[derive(Clone, Debug, PartialEq)]
    struct TraceEntry {
        step: i64,
        active_nodes: Vec<String>,
        ns: Option<String>,
    }

    type Trace = Arc<std::sync::Mutex<Vec<TraceEntry>>>;

    fn trace_logger(trace: &Trace) -> AfterStep {
        let trace = trace.clone();
        Arc::new(move |loop_: &PregelLoop| {
            trace.lock().expect("lock").push(TraceEntry {
                step: loop_.step(),
                active_nodes: loop_.active_nodes().to_vec(),
                ns: loop_.config().ns.clone(),
            });
            Box::pin(async {})
        })
    }

    fn flat(trace: &Trace) -> Vec<String> {
        trace
            .lock()
            .expect("lock")
            .iter()
            .flat_map(|t| t.active_nodes.clone())
            .collect()
    }

    fn last_active(trace: &Trace) -> Vec<String> {
        trace
            .lock()
            .expect("lock")
            .last()
            .expect("trace non-empty")
            .active_nodes
            .clone()
    }

    fn sorted(names: &[String]) -> Vec<String> {
        let mut v = names.to_vec();
        v.sort();
        v
    }

    // ---- node functions ----

    /// `fn_pass` — node return values are discarded upstream, so a pass node
    /// is just `Ok(())`.
    struct PassNode;

    #[async_trait]
    impl NodeFn for PassNode {
        async fn call(&self, _ctx: NodeCtx<'_>) -> Result<(), GraphError> {
            Ok(())
        }
    }

    /// `fn_slow` — sleeps then passes.
    struct SlowNode {
        ms: u64,
    }

    #[async_trait]
    impl NodeFn for SlowNode {
        async fn call(&self, _ctx: NodeCtx<'_>) -> Result<(), GraphError> {
            tokio::time::sleep(Duration::from_millis(self.ms)).await;
            Ok(())
        }
    }

    /// `fn_a1_fail` — sleeps, then fails like Python's **raw** RuntimeError
    /// (the generic `StatusCode::Error` stand-in; the engine wraps it into
    /// `PREGEL_GRAPH_SUPER_STEP_EXECUTION_ERROR` at the run_step boundary).
    struct RawFailNode {
        ms: u64,
        message: &'static str,
    }

    #[async_trait]
    impl NodeFn for RawFailNode {
        async fn call(&self, _ctx: NodeCtx<'_>) -> Result<(), GraphError> {
            tokio::time::sleep(Duration::from_millis(self.ms)).await;
            Err(GraphError::Execution(build_error(
                StatusCode::Error,
                self.message,
            )))
        }
    }

    /// `fn_a_interrupt` / `fn_b_interrupt` — calls 1,2 interrupt; odd calls
    /// ≥3 pass; even calls interrupt again.
    struct InterruptTwiceNode {
        ms: u64,
        counter: Arc<AtomicUsize>,
        label: &'static str,
    }

    #[async_trait]
    impl NodeFn for InterruptTwiceNode {
        async fn call(&self, _ctx: NodeCtx<'_>) -> Result<(), GraphError> {
            let call = self.counter.fetch_add(1, Ordering::SeqCst) + 1;
            tokio::time::sleep(Duration::from_millis(self.ms)).await;
            if call <= 2 || call % 2 == 0 {
                Err(GraphError::Interrupt(vec![Interrupt::new(Value::String(
                    self.label.to_string(),
                ))]))
            } else {
                Ok(())
            }
        }
    }

    /// `RunInner` — a nested subgraph: runs the inner `Pregel` with the node's
    /// (namespace-rewritten) task config. A nested interrupt re-raises out of
    /// the inner `run` and is caught by `NodeTask` as a returned interrupt.
    struct RunInner {
        app: Arc<Pregel>,
    }

    #[async_trait]
    impl NodeFn for RunInner {
        async fn call(&self, ctx: NodeCtx<'_>) -> Result<(), GraphError> {
            match self.app.run(Some(ctx.config.clone())).await? {
                PregelRunOutcome::Completed => Ok(()),
                PregelRunOutcome::Interrupted(vs) => Err(GraphError::Interrupt(vs)),
            }
        }
    }

    /// `fn_condition` — the node function half; its return value is discarded,
    /// it only shares the counter with the selector.
    struct ConditionNodeFn {
        counter: Arc<AtomicUsize>,
    }

    #[async_trait]
    impl NodeFn for ConditionNodeFn {
        async fn call(&self, _ctx: NodeCtx<'_>) -> Result<(), GraphError> {
            self.counter.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
    }

    /// The selector half of `fn_condition` — bumps the shared counter and
    /// picks `body` until the 4th check, then `end1`.
    struct ConditionSelector {
        counter: Arc<AtomicUsize>,
    }

    #[async_trait]
    impl Selector for ConditionSelector {
        async fn select(&self) -> Result<Vec<String>, BaseError> {
            let count = self.counter.fetch_add(1, Ordering::SeqCst) + 1;
            if count < 4 {
                Ok(vec!["body".to_string()])
            } else {
                Ok(vec!["end1".to_string()])
            }
        }
    }

    /// `pick_target` — a constant conditional target.
    struct PickTarget(&'static str);

    #[async_trait]
    impl Selector for PickTarget {
        async fn select(&self) -> Result<Vec<String>, BaseError> {
            Ok(vec![self.0.to_string()])
        }
    }

    // ---- construction helpers (replicate PregelBuilder output) ----

    fn groups(items: &[&[&str]]) -> Vec<HashSet<String>> {
        items
            .iter()
            .map(|g| g.iter().map(|s| s.to_string()).collect())
            .collect()
    }

    fn trig(name: &str) -> Box<dyn Channel> {
        Box::new(TriggerChannel::new(name))
    }

    /// (barrier channel, router key) — tests read the content-addressed key
    /// the same way Python reads `barrier.key`.
    fn barrier(node_name: &str, expected: Vec<HashSet<String>>) -> (Box<dyn Channel>, String) {
        let ch = BarrierChannel::new(node_name, expected);
        let key = ch.key().to_string();
        (Box::new(ch), key)
    }

    /// `PregelBuilder.add_node` — inserts the node and appends its trigger
    /// channel (builder fixtures, tests 4-7).
    fn add_node(
        nodes: &mut IndexMap<String, Arc<PregelNode>>,
        channels: &mut Vec<Box<dyn Channel>>,
        name: &str,
        func: Arc<dyn NodeFn>,
        routers: Vec<Arc<dyn IRouter>>,
    ) {
        nodes.insert(
            name.to_string(),
            Arc::new(PregelNode::new(name, func, routers)),
        );
        channels.push(trig(name));
    }

    /// Insert a node only — for the direct-construction fixtures (tests 1-3),
    /// whose channel lists are written out explicitly like the Python ones.
    fn put_node(
        nodes: &mut IndexMap<String, Arc<PregelNode>>,
        name: &str,
        func: Arc<dyn NodeFn>,
        routers: Vec<Arc<dyn IRouter>>,
    ) {
        nodes.insert(
            name.to_string(),
            Arc::new(PregelNode::new(name, func, routers)),
        );
    }

    /// `PregelBuilder.__init__` adds `__start__` / `__end__` nodes and their
    /// trigger channels first (builder.py:18-19). `add_edge(START, x)` appends
    /// a router to the `__start__` node — passed in here since the fixtures
    /// build nodes immutably; `None` when the fixture has no START edge (the
    /// graph uses a custom `initial` instead).
    fn add_sentinels(
        nodes: &mut IndexMap<String, Arc<PregelNode>>,
        channels: &mut Vec<Box<dyn Channel>>,
        start_router: Option<Arc<dyn IRouter>>,
    ) {
        let start_routers = match start_router {
            Some(router) => vec![router],
            None => vec![],
        };
        add_node(nodes, channels, START, Arc::new(PassNode), start_routers);
        add_node(nodes, channels, END, Arc::new(PassNode), vec![]);
    }

    fn static_router(targets: &[&str]) -> Arc<dyn IRouter> {
        Arc::new(StaticRouter::new(
            targets.iter().map(|t| t.to_string()).collect(),
        ))
    }

    fn barrier_router(key: &str) -> Arc<dyn IRouter> {
        Arc::new(BarrierRouter::new(vec![key.to_string()]))
    }

    // ---- test_pregel.py::test_barrier_wait_for_all (direct fixture) ----

    #[tokio::test]
    async fn barrier_wait_for_all() {
        // start -> a -> a1 --\
        //         b --------\
        //         c ---------\-> collect -> end
        //         d --------/
        let (collect_barrier, collect_key) =
            barrier("collect", groups(&[&["a1"], &["b"], &["c"], &["d"]]));
        assert_eq!(collect_key, "barrier:a1&b&c&d->collect");

        let mut nodes = IndexMap::new();
        let channels: Vec<Box<dyn Channel>> = vec![
            trig("start"),
            trig("a"),
            trig("b"),
            trig("c"),
            trig("d"),
            trig("a1"),
            trig("end"),
            collect_barrier,
        ];

        put_node(&mut nodes, "start", Arc::new(PassNode), vec![static_router(&["a", "b", "c", "d"])]);
        put_node(&mut nodes, "a", Arc::new(PassNode), vec![static_router(&["a1"])]);
        for name in ["b", "c", "d", "a1"] {
            put_node(&mut nodes, name, Arc::new(PassNode), vec![barrier_router(&collect_key)]);
        }
        put_node(&mut nodes, "collect", Arc::new(PassNode), vec![static_router(&["end"])]);
        put_node(&mut nodes, "end", Arc::new(PassNode), vec![]);

        let trace: Trace = Arc::default();
        let mut app = Pregel::new(nodes, channels);
        app.initial = "start".into();
        app.after_step = Some(trace_logger(&trace));

        app.run(None).await.expect("run completes");

        let entries = trace.lock().expect("lock").clone();
        assert_eq!(entries.len(), 5, "steps: {entries:?}");
        assert_eq!(entries[0].active_nodes, ["start"]);
        assert_eq!(entries[1].active_nodes, ["a", "b", "c", "d"]);
        assert_eq!(entries[2].active_nodes, ["a1"]);
        assert_eq!(entries[3].active_nodes, ["collect"]);
        assert_eq!(entries[4].active_nodes, ["end"]);
    }

    // ---- test_pregel.py::test_conditional_routing (direct fixture) ----

    #[tokio::test]
    async fn conditional_routing() {
        let mut nodes = IndexMap::new();
        let channels: Vec<Box<dyn Channel>> = vec![trig("A"), trig("D"), trig("E")];

        nodes.insert(
            "A".into(),
            Arc::new(PregelNode::new(
                "A",
                Arc::new(PassNode),
                vec![Arc::new(ConditionalRouter::new(Arc::new(PickTarget("D"))))],
            )),
        );
        nodes.insert(
            "D".into(),
            Arc::new(PregelNode::new("D", Arc::new(PassNode), vec![static_router(&[])])),
        );
        nodes.insert(
            "E".into(),
            Arc::new(PregelNode::new("E", Arc::new(PassNode), vec![static_router(&[])])),
        );

        let trace: Trace = Arc::default();
        let mut app = Pregel::new(nodes, channels);
        app.initial = "A".into();
        app.after_step = Some(trace_logger(&trace));

        app.run(None).await.expect("run completes");

        let entries = trace.lock().expect("lock").clone();
        assert_eq!(entries.len(), 2, "steps: {entries:?}");
        assert_eq!(entries[0].active_nodes, ["A"]);
        assert_eq!(entries[1].active_nodes, ["D"]);
        // E never activated — the selector picked D.
        assert!(!flat(&trace).contains(&"E".to_string()));
    }

    // ---- test_pregel.py::test_multi_routing (direct fixture) ----

    #[tokio::test]
    async fn multi_routing() {
        let (abc_to_d, abc_key) = barrier("D", groups(&[&["A"], &["B"], &["C"]]));
        let (ay_to_d, ay_key) = barrier("D", groups(&[&["A"], &["Y"]]));
        let (deg_to_end, deg_key) = barrier("END", groups(&[&["D"], &["E"], &["G"]]));
        assert_eq!(abc_key, "barrier:A&B&C->D");
        assert_eq!(ay_key, "barrier:A&Y->D");
        assert_eq!(deg_key, "barrier:D&E&G->END");

        let mut nodes = IndexMap::new();
        let channels: Vec<Box<dyn Channel>> = vec![
            trig("START"),
            trig("A"),
            trig("B"),
            trig("C"),
            trig("X"),
            trig("Y"),
            trig("E"),
            trig("F"),
            trig("G"),
            trig("D"),
            trig("END"),
            // "D" carries two barriers besides its trigger; "END" one.
            abc_to_d,
            ay_to_d,
            deg_to_end,
        ];

        put_node(&mut nodes, "START", Arc::new(PassNode), vec![static_router(&["A", "B", "C", "X"])]);
        put_node(
            &mut nodes,
            "A",
            Arc::new(PassNode),
            vec![
                static_router(&["G"]),
                Arc::new(ConditionalRouter::new(Arc::new(PickTarget("E")))),
                barrier_router(&abc_key),
                barrier_router(&ay_key),
            ],
        );
        put_node(&mut nodes, "B", Arc::new(PassNode), vec![barrier_router(&abc_key)]);
        put_node(&mut nodes, "C", Arc::new(PassNode), vec![barrier_router(&abc_key)]);
        put_node(&mut nodes, "X", Arc::new(PassNode), vec![static_router(&["Y"]), barrier_router(&ay_key)]);
        put_node(&mut nodes, "Y", Arc::new(PassNode), vec![static_router(&["D"])]);
        put_node(&mut nodes, "D", Arc::new(PassNode), vec![barrier_router(&deg_key)]);
        put_node(&mut nodes, "E", Arc::new(PassNode), vec![barrier_router(&deg_key)]);
        put_node(&mut nodes, "F", Arc::new(PassNode), vec![static_router(&["END"])]);
        put_node(&mut nodes, "G", Arc::new(PassNode), vec![barrier_router(&deg_key)]);
        put_node(&mut nodes, "END", Arc::new(PassNode), vec![]);

        let trace: Trace = Arc::default();
        let mut app = Pregel::new(nodes, channels);
        app.initial = "START".into();
        app.after_step = Some(trace_logger(&trace));

        app.run(None).await.expect("run completes");

        let entries = trace.lock().expect("lock").clone();
        assert_eq!(entries.len(), 4, "steps: {entries:?}");
        assert_eq!(entries[0].active_nodes, ["START"]);
        assert_eq!(sorted(&entries[1].active_nodes), ["A", "B", "C", "X"]);
        assert_eq!(sorted(&entries[2].active_nodes), ["D", "E", "G", "Y"]);
        assert_eq!(sorted(&entries[3].active_nodes), ["D", "END"]);
    }

    // ---- test_pregel.py::test_subgraph_with_exception ----

    /// Inner graph of the exception fixture: start1 -> (a1, a2, a3) -> end1,
    /// where a1 fails (raw), a2 is slow, a3 is fast. Python's `inner_logger`
    /// only debug-logs, so the inner app carries no after_step.
    fn exception_inner_app(store: Arc<MemStore>) -> Arc<Pregel> {
        let (end1_barrier, end1_key) = barrier("end1", groups(&[&["a1"], &["a2"], &["a3"]]));

        let mut nodes = IndexMap::new();
        let mut channels: Vec<Box<dyn Channel>> = vec![];
        add_sentinels(&mut nodes, &mut channels, None);
        add_node(&mut nodes, &mut channels, "start1", Arc::new(PassNode), vec![static_router(&["a1", "a2", "a3"])]);
        add_node(&mut nodes, &mut channels, "a1", Arc::new(RawFailNode { ms: 200, message: "a1 exception" }), vec![barrier_router(&end1_key)]);
        add_node(&mut nodes, &mut channels, "a2", Arc::new(SlowNode { ms: 1000 }), vec![barrier_router(&end1_key)]);
        add_node(&mut nodes, &mut channels, "a3", Arc::new(PassNode), vec![barrier_router(&end1_key)]);
        add_node(&mut nodes, &mut channels, "end1", Arc::new(PassNode), vec![static_router(&[])]);
        channels.push(end1_barrier);

        Arc::new(Pregel {
            nodes,
            channels,
            initial: "start1".into(),
            store: Some(store),
            after_step: None,
        })
    }

    #[tokio::test]
    async fn subgraph_with_exception() {
        let store = MemStore::new();
        let trace: Trace = Arc::default();

        let inner_app = exception_inner_app(store.clone());

        // Outer: start -> a (nested subgraph) -> end.
        let mut nodes = IndexMap::new();
        let mut channels: Vec<Box<dyn Channel>> = vec![];
        add_sentinels(&mut nodes, &mut channels, None);
        add_node(&mut nodes, &mut channels, "start", Arc::new(PassNode), vec![static_router(&["a"])]);
        add_node(
            &mut nodes,
            &mut channels,
            "a",
            Arc::new(RunInner { app: inner_app.clone() }),
            vec![static_router(&["end"])],
        );
        add_node(&mut nodes, &mut channels, "end", Arc::new(PassNode), vec![static_router(&[])]);

        let graph = Pregel {
            nodes,
            channels,
            initial: "start".into(),
            store: Some(store.clone()),
            after_step: Some(trace_logger(&trace)),
        };

        let config = || PregelConfig {
            session_id: Some("test_parallel_fail".to_string()),
            ns: Some("start-a-end".to_string()),
            ..Default::default()
        };

        // ---- Invoke 1 (Failure): the inner raw error wraps at the inner
        // run_step boundary and propagates through the outer node.
        let err = graph.run(Some(config())).await.expect_err("a1 failure propagates");
        let GraphError::Execution(be) = &err else {
            panic!("expected Execution error, got {err:?}")
        };
        assert_eq!(be.status(), StatusCode::PregelGraphSuperStepExecutionError);
        assert!(be.message().contains("a1 exception"));

        let checkpoint = store
            .get("test_parallel_fail", "start-a-end")
            .await
            .expect("get")
            .expect("outer checkpoint saved");
        assert!(checkpoint.pending_node.contains_key("a"));

        let inner_cp = store
            .get("test_parallel_fail", "start-a-end:a:1")
            .await
            .expect("get")
            .expect("inner checkpoint saved");
        assert!(inner_cp.pending_node.contains_key("a1"));
        // Divergence: Python's a2 catches the cancellation and succeeds (so it
        // only lands in pending_buffer); Rust records the cancelled task as an
        // error, so a2 appears in pending_node as well. a3 completed in both.
        assert!(inner_cp.pending_node.contains_key("a2"));
        assert!(!inner_cp.pending_node.contains_key("a3"));

        // ---- Invoke 2 (Resume): a1 fails again; no after_step anywhere.
        trace.lock().expect("lock").clear();
        let err = graph.run(Some(config())).await.expect_err("fails again");
        let GraphError::Execution(be) = &err else {
            panic!("expected Execution error, got {err:?}")
        };
        assert_eq!(be.status(), StatusCode::PregelGraphSuperStepExecutionError);
        assert!(be.message().contains("a1 exception"));
        assert!(
            trace.lock().expect("lock").is_empty(),
            "retry step failed before after_step"
        );

        // ---- Invoke 3/4 (No sessionId): fresh runs, first step is [start].
        for _ in 0..2 {
            trace.lock().expect("lock").clear();
            let err = graph
                .run(Some(PregelConfig::default()))
                .await
                .expect_err("stateless run still fails");
            let GraphError::Execution(be) = &err else {
                panic!("expected Execution error, got {err:?}")
            };
            assert_eq!(be.status(), StatusCode::PregelGraphSuperStepExecutionError);
            assert!(be.message().contains("a1 exception"));
            let entries = trace.lock().expect("lock").clone();
            assert!(!entries.is_empty());
            assert_eq!(entries[0].active_nodes, ["start"]);
        }
    }

    // ---- test_pregel.py::test_recursion_limit_recovery ----

    /// Inner graph of the recursion fixture: __start__ -> start1 -> a1 -> b1
    /// -> c1 -> end1 -> __end__ (linear, builder defaults).
    fn linear_inner_app(store: Arc<MemStore>, trace: &Trace) -> Arc<Pregel> {
        let mut nodes = IndexMap::new();
        let mut channels: Vec<Box<dyn Channel>> = vec![];
        add_sentinels(&mut nodes, &mut channels, Some(static_router(&["start1"])));
        add_node(&mut nodes, &mut channels, "start1", Arc::new(PassNode), vec![static_router(&["a1"])]);
        add_node(&mut nodes, &mut channels, "a1", Arc::new(PassNode), vec![static_router(&["b1"])]);
        add_node(&mut nodes, &mut channels, "b1", Arc::new(PassNode), vec![static_router(&["c1"])]);
        add_node(&mut nodes, &mut channels, "c1", Arc::new(PassNode), vec![static_router(&["end1"])]);
        add_node(&mut nodes, &mut channels, "end1", Arc::new(PassNode), vec![static_router(&[END])]);

        Arc::new(Pregel {
            nodes,
            channels,
            initial: START.to_string(),
            store: Some(store),
            after_step: Some(trace_logger(trace)),
        })
    }

    #[tokio::test]
    async fn recursion_limit_recovery() {
        let store = MemStore::new();
        let trace: Trace = Arc::default();

        let inner_app = linear_inner_app(store.clone(), &trace);

        // Outer: __start__ -> start -> a -> b -> c (subgraph) -> d -> end -> __end__.
        let mut nodes = IndexMap::new();
        let mut channels: Vec<Box<dyn Channel>> = vec![];
        add_sentinels(&mut nodes, &mut channels, Some(static_router(&["start"])));
        add_node(&mut nodes, &mut channels, "start", Arc::new(PassNode), vec![static_router(&["a"])]);
        add_node(&mut nodes, &mut channels, "a", Arc::new(PassNode), vec![static_router(&["b"])]);
        add_node(&mut nodes, &mut channels, "b", Arc::new(PassNode), vec![static_router(&["c"])]);
        add_node(
            &mut nodes,
            &mut channels,
            "c",
            Arc::new(RunInner { app: inner_app.clone() }),
            vec![static_router(&["d"])],
        );
        add_node(&mut nodes, &mut channels, "d", Arc::new(PassNode), vec![static_router(&["end"])]);
        add_node(&mut nodes, &mut channels, "end", Arc::new(PassNode), vec![static_router(&[END])]);

        let graph = Pregel {
            nodes,
            channels,
            initial: START.to_string(),
            store: Some(store.clone()),
            after_step: Some(trace_logger(&trace)),
        };

        let config = PregelConfig {
            session_id: Some("test_recursion_limit_nested".to_string()),
            ns: Some("outer-linear-test".to_string()),
            recursion_limit: Some(3),
            parent_ns: None,
        };

        // ---- Invoke 1: the limit hits at outer step 4, before node c runs.
        let err = graph.run(Some(config.clone())).await.expect_err("recursion limit");
        let GraphError::RecursionLimit { max, .. } = &err else {
            panic!("expected RecursionLimit, got {err:?}")
        };
        assert_eq!(*max, 3);
        assert!(err.to_string().contains("Recursion limit of 3 reached"));
        assert_eq!(last_active(&trace), ["b"]);

        let checkpoint = store
            .get("test_recursion_limit_nested", "outer-linear-test")
            .await
            .expect("get")
            .expect("checkpoint saved");
        assert_eq!(checkpoint.step, 4);
        assert!(checkpoint.pending_node.is_empty());

        // ---- Invoke 2: c runs the inner graph, which hits its own limit
        // after b1; the inner steps are recorded via the shared trace.
        trace.lock().expect("lock").clear();
        let err = graph.run(Some(config.clone())).await.expect_err("inner recursion limit");
        assert!(matches!(err, GraphError::RecursionLimit { .. }));
        assert!(err.to_string().contains("Recursion limit of 3 reached"));
        assert_eq!(last_active(&trace), ["b1"]);

        // ---- Invoke 3: the inner graph resumes at c1 and everything finishes.
        trace.lock().expect("lock").clear();
        graph.run(Some(config.clone())).await.expect("completes");
        assert_eq!(last_active(&trace), ["end"]);
    }

    // ---- test_pregel.py::test_subgraph_with_interrupt ----

    #[tokio::test]
    async fn subgraph_with_interrupt() {
        let store = MemStore::new();
        let trace: Trace = Arc::default();

        // Inner: start1 -> (a1, a2, a3) -> end1; a1 interrupts twice then
        // passes, a2 is slow, a3 fast.
        let (end1_barrier, end1_key) = barrier("end1", groups(&[&["a1"], &["a2"], &["a3"]]));
        let a1_counter = Arc::new(AtomicUsize::new(0));
        let mut inner_nodes = IndexMap::new();
        let mut inner_channels: Vec<Box<dyn Channel>> = vec![];
        add_sentinels(&mut inner_nodes, &mut inner_channels, None);
        add_node(&mut inner_nodes, &mut inner_channels, "start1", Arc::new(PassNode), vec![static_router(&["a1", "a2", "a3"])]);
        add_node(
            &mut inner_nodes,
            &mut inner_channels,
            "a1",
            Arc::new(InterruptTwiceNode { ms: 200, counter: a1_counter.clone(), label: "a1_Interrupt" }),
            vec![barrier_router(&end1_key)],
        );
        add_node(&mut inner_nodes, &mut inner_channels, "a2", Arc::new(SlowNode { ms: 1000 }), vec![barrier_router(&end1_key)]);
        add_node(&mut inner_nodes, &mut inner_channels, "a3", Arc::new(PassNode), vec![barrier_router(&end1_key)]);
        add_node(&mut inner_nodes, &mut inner_channels, "end1", Arc::new(PassNode), vec![static_router(&[])]);
        inner_channels.push(end1_barrier);

        let inner_app = Arc::new(Pregel {
            nodes: inner_nodes,
            channels: inner_channels,
            initial: "start1".into(),
            store: Some(store.clone()),
            after_step: Some(trace_logger(&trace)),
        });

        // Outer: start -> (a, b) -> end (barrier); b interrupts twice then
        // passes; initial "start" (the test constructs Pregel directly).
        let (end_barrier, end_key) = barrier("end", groups(&[&["a"], &["b"]]));
        let b_counter = Arc::new(AtomicUsize::new(0));
        let mut nodes = IndexMap::new();
        let mut channels: Vec<Box<dyn Channel>> = vec![];
        add_sentinels(&mut nodes, &mut channels, None);
        add_node(&mut nodes, &mut channels, "start", Arc::new(PassNode), vec![static_router(&["a", "b"])]);
        add_node(
            &mut nodes,
            &mut channels,
            "a",
            Arc::new(RunInner { app: inner_app.clone() }),
            vec![barrier_router(&end_key)],
        );
        add_node(
            &mut nodes,
            &mut channels,
            "b",
            Arc::new(InterruptTwiceNode { ms: 100, counter: b_counter.clone(), label: "b_Interrupt" }),
            vec![barrier_router(&end_key)],
        );
        // No `end -> END` edge in this fixture — end is the last hop.
        add_node(&mut nodes, &mut channels, "end", Arc::new(PassNode), vec![]);
        channels.push(end_barrier);

        let graph = Pregel {
            nodes,
            channels,
            initial: "start".into(),
            store: Some(store.clone()),
            after_step: Some(trace_logger(&trace)),
        };

        let config = PregelConfig {
            session_id: Some("test_parallel_interrupt".to_string()),
            ns: Some("start-a-end".to_string()),
            ..Default::default()
        };

        // ---- Invoke 1 (Interrupt): both a (via the inner a1) and b interrupt;
        // a2/a3 are NOT cancelled and complete.
        let result = graph.run(Some(config.clone())).await.expect("run ok");
        assert!(matches!(&result, PregelRunOutcome::Interrupted(_)));

        let checkpoint = store
            .get("test_parallel_interrupt", "start-a-end")
            .await
            .expect("get")
            .expect("outer checkpoint");
        assert!(checkpoint.pending_node.contains_key("a"));
        assert!(checkpoint.pending_node.contains_key("b"));

        let inner_cp = store
            .get("test_parallel_interrupt", "start-a-end:a:1")
            .await
            .expect("get")
            .expect("inner checkpoint");
        assert!(inner_cp.pending_node.contains_key("a1"));
        assert!(!inner_cp.pending_node.contains_key("a2"));
        assert!(!inner_cp.pending_node.contains_key("a3"));

        // ---- Invoke 2 (a1 and b interrupt again): no after_step anywhere.
        trace.lock().expect("lock").clear();
        let result = graph.run(Some(config.clone())).await.expect("run ok");
        assert!(matches!(&result, PregelRunOutcome::Interrupted(_)));
        assert!(trace.lock().expect("lock").is_empty());

        let checkpoint = store
            .get("test_parallel_interrupt", "start-a-end")
            .await
            .expect("get")
            .expect("outer checkpoint");
        assert!(checkpoint.pending_node.contains_key("a"));
        assert!(checkpoint.pending_node.contains_key("b"));
        let inner_cp = store
            .get("test_parallel_interrupt", "start-a-end:a:1")
            .await
            .expect("get")
            .expect("inner checkpoint");
        assert!(inner_cp.pending_node.contains_key("a1"));
        assert!(!inner_cp.pending_node.contains_key("a2"));
        assert!(!inner_cp.pending_node.contains_key("a3"));

        // ---- Invoke 3 (Resume to End): everything completes.
        trace.lock().expect("lock").clear();
        graph.run(Some(config.clone())).await.expect("completes");
        let names = flat(&trace);
        for expected in ["end", "end1", "a", "b"] {
            assert!(
                names.contains(&expected.to_string()),
                "{expected} missing from trace: {names:?}"
            );
        }
    }

    // ---- test_pregel.py::test_nested_loop_with_inner_parallel ----

    #[tokio::test]
    async fn nested_loop_with_inner_parallel() {
        let store = MemStore::new();
        let trace: Trace = Arc::default();
        let logger = trace_logger(&trace);

        // --- body subgraph: __start__ -> start3 -> (a, b, c) -> end3 -> __end__
        let (end3_barrier, end3_key) = barrier("end3", groups(&[&["a"], &["b"], &["c"]]));
        let a_counter = Arc::new(AtomicUsize::new(0));
        let b_counter = Arc::new(AtomicUsize::new(0));
        let mut body_nodes = IndexMap::new();
        let mut body_channels: Vec<Box<dyn Channel>> = vec![];
        add_sentinels(&mut body_nodes, &mut body_channels, Some(static_router(&["start3"])));
        add_node(&mut body_nodes, &mut body_channels, "start3", Arc::new(PassNode), vec![static_router(&["a", "b", "c"])]);
        add_node(
            &mut body_nodes,
            &mut body_channels,
            "a",
            Arc::new(InterruptTwiceNode { ms: 100, counter: a_counter.clone(), label: "a_interrupt" }),
            vec![barrier_router(&end3_key)],
        );
        add_node(
            &mut body_nodes,
            &mut body_channels,
            "b",
            Arc::new(InterruptTwiceNode { ms: 100, counter: b_counter.clone(), label: "b_interrupt" }),
            vec![barrier_router(&end3_key)],
        );
        add_node(&mut body_nodes, &mut body_channels, "c", Arc::new(PassNode), vec![barrier_router(&end3_key)]);
        add_node(&mut body_nodes, &mut body_channels, "end3", Arc::new(PassNode), vec![static_router(&[END])]);
        body_channels.push(end3_barrier);

        let body_app = Arc::new(Pregel {
            nodes: body_nodes,
            channels: body_channels,
            initial: START.to_string(),
            store: Some(store.clone()),
            after_step: Some(logger.clone()),
        });

        // --- loop subgraph: __start__ -> start1 -> body -> condition -> end1
        //     (condition branches back to body or out to end1)
        let condition_counter = Arc::new(AtomicUsize::new(0));
        let mut loop_nodes = IndexMap::new();
        let mut loop_channels: Vec<Box<dyn Channel>> = vec![];
        add_sentinels(&mut loop_nodes, &mut loop_channels, Some(static_router(&["start1"])));
        add_node(&mut loop_nodes, &mut loop_channels, "start1", Arc::new(PassNode), vec![static_router(&["body"])]);
        add_node(
            &mut loop_nodes,
            &mut loop_channels,
            "body",
            Arc::new(RunInner { app: body_app.clone() }),
            vec![static_router(&["condition"])],
        );
        add_node(
            &mut loop_nodes,
            &mut loop_channels,
            "condition",
            Arc::new(ConditionNodeFn { counter: condition_counter.clone() }),
            vec![Arc::new(ConditionalRouter::new(Arc::new(ConditionSelector {
                counter: condition_counter.clone(),
            })))],
        );
        add_node(&mut loop_nodes, &mut loop_channels, "end1", Arc::new(PassNode), vec![static_router(&[END])]);

        let loop_app = Arc::new(Pregel {
            nodes: loop_nodes,
            channels: loop_channels,
            initial: START.to_string(),
            store: Some(store.clone()),
            after_step: Some(logger.clone()),
        });

        // --- outer: __start__ -> start -> loop -> end -> __end__
        let mut nodes = IndexMap::new();
        let mut channels: Vec<Box<dyn Channel>> = vec![];
        add_sentinels(&mut nodes, &mut channels, Some(static_router(&["start"])));
        add_node(&mut nodes, &mut channels, "start", Arc::new(PassNode), vec![static_router(&["loop"])]);
        add_node(
            &mut nodes,
            &mut channels,
            "loop",
            Arc::new(RunInner { app: loop_app.clone() }),
            vec![static_router(&["end"])],
        );
        add_node(&mut nodes, &mut channels, "end", Arc::new(PassNode), vec![static_router(&[END])]);

        let graph = Pregel {
            nodes,
            channels,
            initial: START.to_string(),
            store: Some(store.clone()),
            after_step: Some(logger.clone()),
        };

        let config = PregelConfig {
            session_id: Some("test_loop_interrupt".to_string()),
            ns: Some("start-loop-end".to_string()),
            ..Default::default()
        };
        let ns = "start-loop-end";

        // ---- Invoke 1: a/b interrupt in body iteration 1.
        let result = graph.run(Some(config.clone())).await.expect("run ok");
        assert!(matches!(&result, PregelRunOutcome::Interrupted(_)));

        let outer_state = store.get("test_loop_interrupt", ns).await.expect("get").expect("outer");
        assert!(outer_state.pending_node.contains_key("loop"));
        let loop_state = store
            .get("test_loop_interrupt", &format!("{ns}:loop:1"))
            .await
            .expect("get")
            .expect("loop checkpoint");
        assert!(loop_state.pending_node.contains_key("body"));
        let body_state = store
            .get("test_loop_interrupt", &format!("{ns}:loop:1:body:1"))
            .await
            .expect("get")
            .expect("body checkpoint");
        assert!(body_state.pending_node.contains_key("a"));
        assert!(body_state.pending_node.contains_key("b"));
        assert_eq!(body_state.pending_buffer[0].sender(), "c");

        // ---- Invoke 2: a/b interrupt again; c is not re-run.
        trace.lock().expect("lock").clear();
        let result = graph.run(Some(config.clone())).await.expect("run ok");
        assert!(matches!(&result, PregelRunOutcome::Interrupted(_)));
        assert!(!flat(&trace).contains(&"c".to_string()));

        let loop_state = store
            .get("test_loop_interrupt", &format!("{ns}:loop:1"))
            .await
            .expect("get")
            .expect("loop checkpoint");
        assert!(loop_state.pending_node.contains_key("body"));
        let body_state = store
            .get("test_loop_interrupt", &format!("{ns}:loop:1:body:1"))
            .await
            .expect("get")
            .expect("body checkpoint");
        assert!(body_state.pending_node.contains_key("a"));
        assert!(body_state.pending_node.contains_key("b"));
        assert_eq!(body_state.pending_buffer[0].sender(), "c");

        // ---- Invoke 3: body:1 completes, condition loops to a fresh body:2,
        // whose a/b interrupt again (even call).
        trace.lock().expect("lock").clear();
        let result = graph.run(Some(config.clone())).await.expect("run ok");
        assert!(matches!(&result, PregelRunOutcome::Interrupted(_)));

        let names = flat(&trace);
        for expected in ["a", "b", "start3"] {
            assert!(
                names.contains(&expected.to_string()),
                "{expected} missing from trace: {names:?}"
            );
        }
        let body_state = store
            .get("test_loop_interrupt", &format!("{ns}:loop:1:body:2"))
            .await
            .expect("get")
            .expect("body:2 checkpoint");
        assert!(body_state.pending_node.contains_key("a"));
        assert!(body_state.pending_node.contains_key("b"));
        assert_eq!(body_state.pending_buffer[0].sender(), "c");

        // ---- Invoke 4: body:2 resumes, the condition selector reaches its
        // 4th check and routes to end1 — the whole loop completes.
        trace.lock().expect("lock").clear();
        let result = graph.run(Some(config.clone())).await.expect("run ok");
        assert!(matches!(&result, PregelRunOutcome::Completed));

        let names = flat(&trace);
        for expected in ["end3", "end1", "end"] {
            assert!(
                names.contains(&expected.to_string()),
                "{expected} missing from trace: {names:?}"
            );
        }

        // ---- prefix delete cascades through every nested namespace.
        store
            .delete("test_loop_interrupt", Some(ns))
            .await
            .expect("delete");
        for deleted in [
            format!("{ns}:loop:1:body:2"),
            format!("{ns}:loop:1:body:1"),
            format!("{ns}:loop:1"),
            ns.to_string(),
        ] {
            assert!(
                store
                    .get("test_loop_interrupt", &deleted)
                    .await
                    .expect("get")
                    .is_none(),
                "{deleted} should be deleted"
            );
        }
    }

    // ---- engine-specific extra checks ----

    /// Engine-level semantics the seven ported cases only cover indirectly:
    /// the Completed outcome on a store-less minimal graph, and the
    /// top-level-interrupt-as-value contract (with `save_state_on_error` a
    /// no-op because no store is configured).
    #[tokio::test]
    async fn run_without_store_completes_and_returns_top_level_interrupt_as_value() {
        let mut nodes = IndexMap::new();
        let channels: Vec<Box<dyn Channel>> = vec![trig("solo")];
        put_node(&mut nodes, "solo", Arc::new(PassNode), vec![]);

        let mut app = Pregel::new(nodes, channels);
        app.initial = "solo".into();
        let outcome = app.run(None).await.expect("completes");
        assert!(matches!(outcome, PregelRunOutcome::Completed));

        let mut nodes = IndexMap::new();
        let channels: Vec<Box<dyn Channel>> = vec![trig("boom")];
        put_node(
            &mut nodes,
            "boom",
            Arc::new(InterruptTwiceNode {
                ms: 0,
                counter: Arc::new(AtomicUsize::new(0)),
                label: "boom",
            }),
            vec![],
        );
        let mut app = Pregel::new(nodes, channels);
        app.initial = "boom".into();
        let outcome = app.run(None).await.expect("top-level interrupt is a value");
        assert!(matches!(outcome, PregelRunOutcome::Interrupted(_)));
    }
}
