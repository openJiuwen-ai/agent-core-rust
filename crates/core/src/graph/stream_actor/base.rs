//! The stream-actor engine: consumers, actors, and chunk processors.
//!
//! Ported from `openjiuwen/core/graph/stream_actor/base.py` (v0.1.19, 327
//! lines) — design §6.2, commit C18 (stage 4). Python has no unit tests for
//! this module (`test_workflow_with_comp_stream.py` is integration-level);
//! everything here is Rust-native coverage.
//!
//! # Layout of the Python file
//!
//! | Python (base.py) | here | notes |
//! |---|---|---|
//! | `StreamConsumer` (18-29) | [`StreamConsumer`] | the vertex implements it (C19, vertex.py:718-798) |
//! | `StreamGraph` (32-41) | [`StreamGraph`] | node-id → consumer registry |
//! | `StreamPayload` (44-47) | [`StreamPayload`] | one inbound frame |
//! | `StreamActor` (50-157) | [`StreamActor`] | `send`'s discard cascade + task lifecycle |
//! | `StreamProcessor` (160-313) | [`StreamProcessor`] | queue → per-path routing state machine |
//! | `_is_end_message`/`_get_producer_id` (316-327) | `is_end_message`/`get_producer_id` | module free functions |
//! | `dict_utils.{extract_leaf_nodes,format_path,rebuild_dict}` | the private walk in [`StreamProcessor::generator`] | see the schema-walk divergence |
//!
//! # How it fits together
//!
//! The manager (C19, `manager.rs`) constructs one [`StreamActor`] per
//! stream consumer and calls [`StreamActor::send`] per produced chunk;
//! [`StreamActor::generator`] parks a chunk stream at every `${ref}` leaf of
//! the consumer's inputs schema (the C17 `InputValue::Map`/`Array` tree).
//! Each spawned [`StreamProcessor::run`] drains the actor's inbound queue and
//! routes values into the per-path queues those streams read from.
//!
//! # Divergences (documented)
//!
//! - **Message frames are `serde_json::Value`** — Python's single-key
//!   `{producer_id: content}` dict. The design sketch (§6.2) said
//!   `BTreeMap<String, Value>`; every consumer of the frame (`get_producer_id`,
//!   `get_value_by_nested_path`) is `Value`-typed, so the port keeps one
//!   representation.
//! - **`Value::Null` routing guard**: Python's `get_value_by_nested_path`
//!   conflates "missing" with "present but null" (`value is not None` skips
//!   both); the Rust helper returns `Some(Null)` for the latter, so [`StreamProcessor::run`]
//!   skips nulls explicitly.
//! - **Task bookkeeping as error slots**: Python's `_task_error`
//!   `asyncio.Future` and `_task.exception()` become two
//!   `Arc<Mutex<Option<BaseError>>>` slots; a restart resets both (Python
//!   replaces the task/future objects). Future *cancellation* in `shutdown`
//!   has no slot equivalent — a pending slot is simply absent.
//! - **Handled vs raised errors**: Python's `stream_call` reports failures
//!   through `done_callback` and returns normally; the Rust trait keeps that
//!   convention (the [`DoneCallback`] path maps to `_task_error`, which
//!   discards) — an `Err` *return* maps to Python's task-raised exception,
//!   which only warns (base.py:76-79) and does **not** discard.
//! - **Concurrency**: Python's send is atomic between the task check and the
//!   assignment (no await in between, single event loop); Rust serializes the
//!   start decision under the task mutex so concurrent producers cannot
//!   double-spawn `stream_call`.
//! - **Malformed frames end the run loop** (error log). Python raises inside
//!   the run task; the exception surfaces only at `shutdown`'s gather — the
//!   observable outcome (routing stops) is the same.
//! - **`generator`/`receive` are sync**: Python declares them `async` but
//!   nothing on the path can suspend (unbounded queues, instant returns).
//! - **Schema walk**: Python round-trips `extract_leaf_nodes` →
//!   `rebuild_dict`; the port walks the schema recursively. The observable
//!   quirks are preserved — falsy leaves (`null`/`false`/`0`/`""`/empty
//!   containers) contribute nothing (extract_leaf_nodes' `if not data`), and
//!   surviving array siblings Null-pad the holes (rebuild_dict's padding).
//!   Two Python *bugs* are not reproduced: a top-level array schema loses the
//!   list reference in `rebuild_dict` and returns `{}`, and a top-level
//!   scalar schema crashes with `IndexError`; the walk returns the natural
//!   structure instead.
//! - **Channel close**: `asyncio.Queue` has no close — a parked generator
//!   whose producer vanished blocks forever (unless the timeout fires);
//!   dropping the Rust processor (or its senders) ends those streams.
//! - **`processor_queues` is a `BTreeMap`** (Python dict, insertion order):
//!   iteration order only affects log/close interleaving, never outcomes.
//!   Registering a queue while `run` iterates would raise `RuntimeError` in
//!   Python; the Rust side locks.
//! - **`KeyError` → typed error**: `generator` with an ability the actor was
//!   not built for raises `KeyError` in Python; here it is
//!   `GRAPH_STREAM_ACTOR_EXECUTION_ERROR`.
//! - **Python's `sources` union field is write-only** (base.py:166, never
//!   read) — omitted. `run`'s `ability` parameter is equally dead in Python;
//!   kept (`_ability`) for spawn-loop parity.
//! - **`is_end_message` is strict**: Python's `_is_end_message` calls the
//!   strict `_get_producer_id` (multi-key frames raise); the port returns the
//!   typed error rather than the lenient `bool` sketched in design §6.2.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Duration;

use async_stream::stream;
use async_trait::async_trait;
use indexmap::IndexMap;
use serde_json::Value;
use tokio::sync::mpsc;
use tokio::sync::{Mutex as TokioMutex, Notify};

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::graph::executable::InputValue;
use crate::graph::io::ComponentAbility;
use crate::session::utils::{extract_origin_key, get_value_by_nested_path};

use super::StreamCb;

// ---- StreamConsumer (base.py:18-29) ----

/// The error hook a consumer fires from inside `stream_call` (Python
/// `done_callback`, base.py:20; stored by `StreamActor::_error_callback`,
/// base.py:110-112). `Some` only — Python's `if error:` guard.
pub type DoneCallback = Arc<dyn Fn(BaseError) + Send + Sync>;

/// Python `StreamConsumer` (base.py:18-29) — the consumer half of the
/// stream-actor contract; the vertex implements it with its streaming
/// strategies (C19, vertex.py:718-798).
#[async_trait]
pub trait StreamConsumer: Send + Sync {
    /// Python `stream_call(event, done_callback)` — the node's streaming
    /// phase. MUST fire `event` (`notify_one`) once ready to receive; the
    /// actor blocks on that before spawning its processors (base.py:94).
    ///
    /// Handled errors go through `done_callback` (Python calls it and returns
    /// normally); an `Err` return is the Rust escape hatch for catastrophic
    /// paths and maps to Python's task-raised exception (warn-only in
    /// `send`).
    async fn stream_call(&self, event: Arc<Notify>, done_callback: DoneCallback) -> Result<(), BaseError>;

    /// Python `should_handle_message` — `false` makes the actor discard every
    /// chunk (`send`'s first guard, base.py:69-74).
    fn should_handle_message(&self) -> bool;

    /// Python `is_done` — the synchronous phase finished; an actor (re)start
    /// requires `first_frame && is_done()` (base.py:86-90).
    fn is_done(&self) -> bool;
}

// ---- StreamGraph (base.py:32-41) ----

/// Python `StreamGraph` (base.py:32-41) — the node-id → consumer registry the
/// manager reads consumers from (`graph.get_node(consumer_id)`).
pub struct StreamGraph {
    stream_nodes: BTreeMap<String, Arc<dyn StreamConsumer>>,
}

impl Default for StreamGraph {
    fn default() -> Self {
        Self::new()
    }
}

impl StreamGraph {
    pub fn new() -> Self {
        Self {
            stream_nodes: BTreeMap::new(),
        }
    }

    /// Python `add_stream_consumer` — first registration wins (the
    /// `if node_id not in ...` guard, base.py:36-38).
    pub fn add_stream_consumer(&mut self, consumer: Arc<dyn StreamConsumer>, node_id: &str) {
        self.stream_nodes.entry(node_id.to_string()).or_insert(consumer);
    }

    /// Python `get_node` (base.py:40-41).
    pub fn get_node(&self, node_id: &str) -> Option<Arc<dyn StreamConsumer>> {
        self.stream_nodes.get(node_id).cloned()
    }
}

// ---- StreamPayload (base.py:44-47) ----

/// Python `StreamPayload` (base.py:44-47) — one frame on an actor's inbound
/// queue. `message` is the single-key `{producer_id: content}` frame; the
/// ability participates in the source key (`"{pid}-{ability}"`).
#[derive(Clone, Debug)]
pub struct StreamPayload {
    pub message: Value,
    pub source_ability: ComponentAbility,
}

// ---- StreamActor (base.py:50-157) ----

/// Python `StreamActor` (base.py:50-157) — one consumer node's actor: owns
/// the consumer's `stream_call` task, one [`StreamProcessor`] per stream
/// ability, and the discard cascade of [`StreamActor::send`].
pub struct StreamActor {
    node_id: String,
    vertex: Arc<dyn StreamConsumer>,
    /// Python `_processors` — one processor per stream ability, each with its
    /// own source groups and queues. `Arc` so spawned `run` tasks own theirs.
    processors: HashMap<ComponentAbility, Arc<StreamProcessor>>,
    /// Python `_task` — the running `stream_call` task. `None` or finished →
    /// `send` may restart it.
    task: StdMutex<Option<tokio::task::JoinHandle<()>>>,
    /// Python `_task_error` future's exception slot — filled by the done
    /// callback; a set error makes `send` discard (base.py:80-85).
    task_error: Arc<StdMutex<Option<BaseError>>>,
    /// Python `_task.exception()` — the outcome of an `Err` *return* from
    /// `stream_call` (warn-only in `send`, base.py:76-79).
    task_exception: Arc<StdMutex<Option<BaseError>>>,
    /// Python `_running_tasks` — the processor `run` tasks.
    running_tasks: StdMutex<Vec<tokio::task::JoinHandle<()>>>,
}

impl StreamActor {
    /// Python `__init__` (base.py:51-62): one [`StreamProcessor`] per
    /// ability, each seeded with a copy of `source_groups`
    /// (`"{pid}-{ability}"` keys, see manager.py:46).
    pub fn new(
        node_id: String,
        vertex: Arc<dyn StreamConsumer>,
        abilities: Vec<ComponentAbility>,
        source_groups: Vec<Vec<String>>,
        stream_generator_timeout: f64,
    ) -> Self {
        let processors = abilities
            .into_iter()
            .map(|ability| {
                (
                    ability,
                    Arc::new(StreamProcessor::new(
                        node_id.clone(),
                        source_groups.clone(),
                        stream_generator_timeout,
                    )),
                )
            })
            .collect();
        Self {
            node_id,
            vertex,
            processors,
            task: StdMutex::new(None),
            task_error: Arc::new(StdMutex::new(None)),
            task_exception: Arc::new(StdMutex::new(None)),
            running_tasks: StdMutex::new(Vec::new()),
        }
    }

    /// Python `send` (base.py:64-103) — the discard cascade, then fan-out.
    ///
    /// Discards (in order): a consumer that cannot handle messages; an error
    /// the consumer reported through the done callback; a non-first frame
    /// (or a not-yet-done consumer) when the actor task needs a (re)start. A
    /// *returned* `Err` from a previous `stream_call` only warns. When the
    /// actor (re)starts: spawn `stream_call`, wait for its readiness event,
    /// then spawn one `run` per processor; finally push the payload into
    /// every processor's queue (Python awaits an unbounded put — same
    /// instant).
    pub async fn send(
        &self,
        message: Value,
        source_ability: ComponentAbility,
        first_frame: bool,
        producer_id: &str,
    ) -> Result<(), BaseError> {
        if !self.vertex.should_handle_message() {
            log::warn!(
                target: "openjiuwen::graph",
                "Discard chunk send from [{}], {}[{}] unable to handle",
                producer_id,
                self.node_id,
                source_ability.name()
            );
            return Ok(());
        }
        let started = {
            let mut task_slot = self.task.lock().expect("task lock");
            let needs_start = task_slot
                .as_ref()
                .map_or(true, |handle| handle.is_finished());
            if !needs_start {
                None
            } else {
                if let Some(error) = self
                    .task_exception
                    .lock()
                    .expect("task_exception lock")
                    .as_ref()
                {
                    // Python only warns here — the chunk is still delivered.
                    log::warn!(
                        target: "openjiuwen::graph",
                        "Exception occurred while sending chunk of node [{}]: {}",
                        self.node_id,
                        error
                    );
                }
                if let Some(error) = self.task_error.lock().expect("task_error lock").as_ref() {
                    log::warn!(
                        target: "openjiuwen::graph",
                        "Discard chunk send from [{}], {}[{}] occur exception: {}",
                        producer_id,
                        self.node_id,
                        source_ability.name(),
                        error
                    );
                    return Ok(());
                }
                if !first_frame || !self.vertex.is_done() {
                    log::warn!(
                        target: "openjiuwen::graph",
                        "Discard chunk send from [{}], {}[{}] vertex is done",
                        producer_id,
                        self.node_id,
                        source_ability.name()
                    );
                    return Ok(());
                }
                // Fresh task/future (Python replaces both objects).
                *self.task_error.lock().expect("task_error lock") = None;
                *self.task_exception.lock().expect("task_exception lock") = None;
                let event = Arc::new(Notify::new());
                let vertex = Arc::clone(&self.vertex);
                let error_slot = Arc::clone(&self.task_error);
                let exception_slot = Arc::clone(&self.task_exception);
                let node_id = self.node_id.clone();
                let done_callback: DoneCallback = Arc::new(move |error| {
                    // Python `_error_callback` (base.py:110-112).
                    *error_slot.lock().expect("task_error lock") = Some(error);
                });
                let ready = Arc::clone(&event);
                *task_slot = Some(tokio::spawn(async move {
                    if let Err(error) = vertex.stream_call(ready, done_callback).await {
                        log::error!(
                            target: "openjiuwen::graph",
                            "Stream call of node [{}] failed: {}",
                            node_id,
                            error
                        );
                        *exception_slot.lock().expect("task_exception lock") = Some(error);
                    }
                }));
                Some(event)
            }
        };
        if let Some(event) = started {
            // Python `await event.wait()` — readiness signalled from inside
            // `stream_call`.
            event.notified().await;
            log::debug!(
                target: "openjiuwen::graph",
                "Stream actor task node [{}] started",
                self.node_id
            );
            // Processors only start once the consumer is ready
            // (base.py:98-100).
            let mut running = self.running_tasks.lock().expect("running_tasks lock");
            for (&ability, processor) in &self.processors {
                let processor = Arc::clone(processor);
                running.push(tokio::spawn(async move {
                    processor.run(ability).await;
                }));
            }
        }
        log::debug!(
            target: "openjiuwen::graph",
            "Send chunk from [{}] to {}[{}]",
            producer_id,
            self.node_id,
            source_ability.name()
        );
        for processor in self.processors.values() {
            processor.receive(StreamPayload {
                message: message.clone(),
                source_ability,
            });
        }
        Ok(())
    }

    /// Python `generator` (base.py:105-108) — delegate to the ability's
    /// processor. Python is `async def` but returns instantly (no awaits on
    /// the path); the port makes that explicit. Python raises `KeyError` for
    /// an unknown ability — here a typed error.
    pub fn generator(
        &self,
        ability: ComponentAbility,
        schema: Option<&Value>,
        cb: Option<StreamCb>,
    ) -> Result<InputValue, BaseError> {
        let processor = self.processors.get(&ability).ok_or_else(|| {
            build_error(
                StatusCode::GraphStreamActorExecutionError,
                format!(
                    "no stream processor for ability [{}] on node [{}]",
                    ability.name(),
                    self.node_id
                ),
            )
        })?;
        Ok(processor.generator(schema, cb))
    }

    /// Python `shutdown` (base.py:114-157) — abort the `stream_call` task and
    /// every processor `run` task, then clear the slots. An error already in
    /// the `task_error` slot stays (Python keeps a resolved future and only
    /// cancels a pending one; a pending slot is simply `None` here).
    pub async fn shutdown(&self) {
        log::debug!(
            target: "openjiuwen::graph",
            "Begin to shutdown stream actor task for {}",
            self.node_id
        );
        // Bind the take first: a `MutexGuard` held in the `if let`
        // scrutinee would live across the await below (non-Send — the
        // manager spawns this future, C19).
        let task_handle = self.task.lock().expect("task lock").take();
        if let Some(handle) = task_handle {
            handle.abort();
            if let Err(join_error) = handle.await {
                log::debug!(
                    target: "openjiuwen::graph",
                    "Cancel stream actor task for {} with error: {}",
                    self.node_id,
                    join_error
                );
            } else {
                log::debug!(
                    target: "openjiuwen::graph",
                    "Cancel stream actor task for {}",
                    self.node_id
                );
            }
        }
        if let Some(error) = self.task_error.lock().expect("task_error lock").as_ref() {
            // Python logs "No need cancel ... with exception" for a resolved
            // future; the slot keeps the error for any later `send`.
            log::debug!(
                target: "openjiuwen::graph",
                "No need cancel stream actor error task for {} with exception: {}",
                self.node_id,
                error
            );
        }
        let running: Vec<_> = self
            .running_tasks
            .lock()
            .expect("running_tasks lock")
            .drain(..)
            .collect();
        for task in &running {
            task.abort();
        }
        for task in running {
            if let Err(join_error) = task.await {
                log::debug!(
                    target: "openjiuwen::graph",
                    "Cancel stream actor running task for {} with error: {}",
                    self.node_id,
                    join_error
                );
            }
        }
        log::debug!(
            target: "openjiuwen::graph",
            "Succeed to shutdown stream actor task for {}",
            self.node_id
        );
    }
}

// ---- StreamProcessor (base.py:160-313) ----

/// One item on a per-path generator queue: a routed chunk, or the close
/// sentinel (Python `session.EndFrame(source_id)`, base.py:213/222/229 — a
/// distinct class; the session crate's existing `EndFrame` is the Java-parity
/// marker, hence this private enum).
#[derive(Debug, Clone)]
enum QueueItem {
    Chunk(Value),
    End(String),
}

/// Python `StreamProcessor` (base.py:160-313) — the queue → per-path routing
/// state machine. One instance per (node, stream ability), created by
/// [`StreamActor::new`].
pub struct StreamProcessor {
    node_id: String,
    /// The inbound queue (`send` → `receive` → `run`).
    queue_tx: mpsc::UnboundedSender<StreamPayload>,
    /// Shared with spawned `run` tasks (a restart spawns another `run` on the
    /// same queue — Python relies on GC liveness instead).
    queue_rx: Arc<TokioMutex<mpsc::UnboundedReceiver<StreamPayload>>>,
    /// Python `processor_queues: dict[str, list[asyncio.Queue]]` — the
    /// per-path generator queues, registered lazily by `generator`.
    processor_queues: StdMutex<BTreeMap<String, Vec<mpsc::UnboundedSender<QueueItem>>>>,
    /// Python `source_groups: list[set[str]]` — `"{pid}-{ability}"` keys;
    /// empty groups dropped (base.py:165).
    source_groups: Vec<HashSet<String>>,
    /// Python `source_ids` — the producer ids extracted from the group keys
    /// (declared sources never time out, base.py:308-313).
    source_ids: HashSet<String>,
    /// Python `_timeout` — `stream_generator_timeout` when positive, else no
    /// timeout (base.py:168).
    timeout: Option<Duration>,
}

impl StreamProcessor {
    /// Python `__init__` (base.py:161-168). Python's `sources` union field is
    /// write-only there — omitted.
    pub fn new(node_id: String, source_groups: Vec<Vec<String>>, stream_generator_timeout: f64) -> Self {
        let source_groups: Vec<HashSet<String>> = source_groups
            .into_iter()
            .filter(|group| !group.is_empty())
            .map(|group| group.into_iter().collect())
            .collect();
        let source_ids = source_groups
            .iter()
            .flatten()
            .map(|key| producer_id_from_source_key(key).to_string())
            .collect();
        let timeout = if stream_generator_timeout > 0.0 {
            Some(Duration::from_secs_f64(stream_generator_timeout))
        } else {
            None
        };
        let (queue_tx, queue_rx) = mpsc::unbounded_channel();
        Self {
            node_id,
            queue_tx,
            queue_rx: Arc::new(TokioMutex::new(queue_rx)),
            processor_queues: StdMutex::new(BTreeMap::new()),
            source_groups,
            source_ids,
            timeout,
        }
    }

    /// Python `run` (base.py:170-195) — drain the inbound queue and route:
    /// end frames close queues (per-source, then all when every group has a
    /// finished member); data frames close an OR-group's inactive sources and
    /// push the path-extracted value into every queue registered for a
    /// matching path. The loop ends once every source group is finished.
    ///
    /// `ability` is dead in Python too (the spawn loop passes it for
    /// symmetry); kept for parity.
    pub async fn run(&self, _ability: ComponentAbility) {
        let mut handle_map: HashSet<String> = HashSet::new();
        let mut source_path_map: HashMap<String, HashSet<String>> = HashMap::new();
        loop {
            let payload = self.queue_rx.lock().await.recv().await;
            let Some(payload) = payload else {
                // The processor itself is gone (no sender can exist while
                // `&self` does) — unreachable in practice.
                break;
            };
            let source_key = match unique_source_key(&payload) {
                Ok(key) => key,
                Err(error) => {
                    // Python raises inside the task; the exception only
                    // surfaces at shutdown's gather (module docs).
                    log::error!(
                        target: "openjiuwen::graph",
                        "Stream processor of node [{}] received an invalid message: {}",
                        self.node_id,
                        error
                    );
                    break;
                }
            };
            let message = payload.message;
            match is_end_message(&message) {
                Ok(true) => {
                    let source_id = match get_producer_id(&message) {
                        Ok(id) => id,
                        Err(error) => {
                            log::error!(
                                target: "openjiuwen::graph",
                                "Stream processor of node [{}] received an invalid end frame: {}",
                                self.node_id,
                                error
                            );
                            break;
                        }
                    };
                    handle_map.insert(source_key.clone());
                    self.close_queues_for_source_key(source_id, &source_key, &source_path_map);
                    if self.all_source_groups_finished(&handle_map) {
                        self.close_all_queues(source_id);
                    }
                }
                Ok(false) => {
                    self.close_inactive_group_sources(&source_key);
                    {
                        let queues = self.processor_queues.lock().expect("processor_queues lock");
                        for (path, senders) in queues.iter() {
                            let origin_path = extract_origin_key(path);
                            if let Some(value) = get_value_by_nested_path(&origin_path, &message) {
                                // Python conflates missing with null
                                // (`value is not None`); the Rust helper
                                // distinguishes (module docs).
                                if value.is_null() {
                                    continue;
                                }
                                source_path_map
                                    .entry(source_key.clone())
                                    .or_default()
                                    .insert(path.clone());
                                for sender in senders {
                                    let _ = sender.send(QueueItem::Chunk(value.clone()));
                                }
                            }
                        }
                    }
                }
                Err(error) => {
                    log::error!(
                        target: "openjiuwen::graph",
                        "Stream processor of node [{}] received an invalid message: {}",
                        self.node_id,
                        error
                    );
                    break;
                }
            }
            if self.all_source_groups_finished(&handle_map) {
                break;
            }
        }
    }

    /// Python `receive` (base.py:245-246) — an unbounded put, hence sync: the
    /// receiver lives in `queue_rx` (a field), so the send cannot fail while
    /// this processor exists.
    pub fn receive(&self, payload: StreamPayload) {
        let _ = self.queue_tx.send(payload);
    }

    /// Python `generator` (base.py:248-260) — rebuild the schema with a
    /// parked chunk stream at every `${ref}` leaf; constants pass through.
    /// Falsy schema → the empty map (Python `if not schema: return {}`).
    pub fn generator(&self, schema: Option<&Value>, cb: Option<StreamCb>) -> InputValue {
        let Some(schema) = schema else {
            return InputValue::Map(IndexMap::new());
        };
        self.build_stream_input(schema, &mut Vec::new(), &cb)
            .unwrap_or(InputValue::Map(IndexMap::new()))
    }

    /// The `extract_leaf_nodes` → `_create_generator` → `rebuild_dict`
    /// pipeline (base.py:248-260) as one recursive walk (module docs:
    /// falsy-leaf drop and array Null-padding preserved, Python's
    /// rebuild bugs not). `None` = the subtree contributed no leaf.
    fn build_stream_input(
        &self,
        schema: &Value,
        path: &mut Vec<String>,
        cb: &Option<StreamCb>,
    ) -> Option<InputValue> {
        match schema {
            Value::Object(map) => {
                let mut built = IndexMap::new();
                for (key, value) in map {
                    path.push(key.clone());
                    if let Some(input) = self.build_stream_input(value, path, cb) {
                        built.insert(key.clone(), input);
                    }
                    path.pop();
                }
                (!built.is_empty()).then(|| InputValue::Map(built))
            }
            Value::Array(items) => {
                let mut built = Vec::with_capacity(items.len());
                let mut any = false;
                for (index, item) in items.iter().enumerate() {
                    path.push(format!("[{index}]"));
                    let input = self.build_stream_input(item, path, cb);
                    path.pop();
                    match input {
                        Some(input) => {
                            any = true;
                            built.push(input);
                        }
                        // rebuild_dict pads dropped siblings with None.
                        None => built.push(InputValue::Value(Value::Null)),
                    }
                }
                any.then(|| InputValue::Array(built))
            }
            leaf => {
                if python_falsy(leaf) {
                    return None;
                }
                let r_path = match leaf.as_str() {
                    Some(s) if s.contains('$') => s,
                    _ => return Some(InputValue::Value(leaf.clone())),
                };
                let k_path = format_path(path);
                Some(self.create_generator(k_path, r_path.to_string(), cb))
            }
        }
    }

    /// Python `_create_generator` (base.py:262-306) — register a queue for
    /// `r_path` and park a stream on it. A declared source never times out;
    /// an undeclared leaf gives up after `timeout` (absent/`<= 0` → never).
    /// The callback receives `{k_path: chunk}` after the chunk was yielded
    /// (base.py:301-303).
    fn create_generator(&self, k_path: String, r_path: String, cb: &Option<StreamCb>) -> InputValue {
        let (sender, mut receiver) = mpsc::unbounded_channel::<QueueItem>();
        self.processor_queues
            .lock()
            .expect("processor_queues lock")
            .entry(r_path.clone())
            .or_default()
            .push(sender);
        let timeout = if self.path_has_declared_source(&r_path) {
            None
        } else {
            self.timeout
        };
        let node_id = self.node_id.clone();
        let cb = cb.clone();
        let chunks = stream! {
            loop {
                let item = match timeout {
                    Some(duration) => match tokio::time::timeout(duration, receiver.recv()).await {
                        Ok(item) => item,
                        Err(_elapsed) => {
                            log::warn!(
                                target: "openjiuwen::graph",
                                "Receive chunk timeout {}s of [{}.{}]",
                                duration.as_secs_f64(),
                                node_id,
                                k_path
                            );
                            break;
                        }
                    },
                    None => receiver.recv().await,
                };
                let Some(item) = item else {
                    // Python's queue has no close and would block forever;
                    // channel close ends the stream instead (module docs).
                    break;
                };
                match item {
                    QueueItem::End(source_id) => {
                        log::debug!(
                            target: "openjiuwen::graph",
                            "Receive EndFrame chunk of [{}.{}] from [{}]",
                            node_id,
                            k_path,
                            source_id
                        );
                        break;
                    }
                    QueueItem::Chunk(message) => {
                        log::debug!(
                            target: "openjiuwen::graph",
                            "Receive chunk of [{}.{}]",
                            node_id,
                            k_path
                        );
                        yield Ok(message.clone());
                        if let Some(cb) = cb.as_ref() {
                            let mut frame = serde_json::Map::new();
                            frame.insert(k_path.clone(), message.clone());
                            cb(Value::Object(frame)).await;
                        }
                    }
                }
            }
        };
        InputValue::Stream(Box::pin(chunks))
    }

    /// Python `_all_source_groups_finished` (base.py:197-200) — every group
    /// has at least one finished member. No groups → never finished (the
    /// `run` loop only ends by shutdown or channel close).
    fn all_source_groups_finished(&self, handled: &HashSet<String>) -> bool {
        !self.source_groups.is_empty()
            && self
                .source_groups
                .iter()
                .all(|group| group.iter().any(|key| handled.contains(key)))
    }

    /// Python `_close_inactive_group_sources` (base.py:202-207) — an OR
    /// group (len > 1) closes its other members once one goes active.
    fn close_inactive_group_sources(&self, active_source_key: &str) {
        for group in &self.source_groups {
            if !group.contains(active_source_key) || group.len() <= 1 {
                continue;
            }
            for inactive in group {
                if inactive == active_source_key {
                    continue;
                }
                self.close_queues_for_source(producer_id_from_source_key(inactive));
            }
        }
    }

    /// Python `_close_queues_for_source` (base.py:209-213) — EndFrame every
    /// queue whose path belongs to `source_id` (prefix match).
    fn close_queues_for_source(&self, source_id: &str) {
        let queues = self.processor_queues.lock().expect("processor_queues lock");
        for (path, senders) in queues.iter() {
            if Self::is_value_from_source(&extract_origin_key(path), source_id) {
                for sender in senders {
                    let _ = sender.send(QueueItem::End(source_id.to_string()));
                }
            }
        }
    }

    /// Python `_close_queues_for_source_key` (base.py:215-222) — close only
    /// the paths this source actually fed (`source_path_map`); a source that
    /// ends without ever feeding a declared path closes nothing here
    /// (Python parity — the all-finished close, or the manager's
    /// finished-producer replay, covers the common cases).
    fn close_queues_for_source_key(
        &self,
        source_id: &str,
        source_key: &str,
        source_path_map: &HashMap<String, HashSet<String>>,
    ) {
        let Some(handled_paths) = source_path_map.get(source_key) else {
            return;
        };
        let queues = self.processor_queues.lock().expect("processor_queues lock");
        for path in handled_paths {
            if let Some(senders) = queues.get(path) {
                for sender in senders {
                    let _ = sender.send(QueueItem::End(source_id.to_string()));
                }
            }
        }
    }

    /// Python `_close_all_queues` (base.py:224-229).
    fn close_all_queues(&self, source_id: &str) {
        let queues = self.processor_queues.lock().expect("processor_queues lock");
        for senders in queues.values() {
            for sender in senders {
                let _ = sender.send(QueueItem::End(source_id.to_string()));
            }
        }
    }

    /// Python `is_value_from_source` (base.py:231-233, public staticmethod):
    /// the path *is* the source id or nests under it.
    pub fn is_value_from_source(path: &str, source_id: &str) -> bool {
        path == source_id || path.starts_with(&format!("{source_id}."))
    }

    /// Python `_path_has_declared_source` (base.py:308-313) — the path's
    /// first segment is a known producer.
    fn path_has_declared_source(&self, r_path: &str) -> bool {
        let origin_key = extract_origin_key(r_path);
        if origin_key.is_empty() {
            return false;
        }
        let source_id = origin_key.split('.').next().unwrap_or_default();
        self.source_ids.contains(source_id)
    }
}

// ---- module free functions (base.py:316-327) ----

/// Python `_is_end_message` (base.py:316-320) — the single-key frame whose
/// content is the `"END_{producer_id}"` string sentinel. Multi-key frames
/// error (Python's `_get_producer_id` raises inside).
fn is_end_message(message: &Value) -> Result<bool, BaseError> {
    let producer_id = get_producer_id(message)?;
    Ok(
        matches!(message.get(producer_id), Some(Value::String(content)) if content.starts_with("END_")),
    )
}

/// Python `_get_producer_id` (base.py:324-327) — the single key of the
/// message frame. Python raises `ValueError("message is invalid")`; the port
/// returns the typed `GRAPH_STREAM_ACTOR_EXECUTION_ERROR`.
fn get_producer_id(message: &Value) -> Result<&str, BaseError> {
    let invalid = || {
        build_error(
            StatusCode::GraphStreamActorExecutionError,
            "message is invalid",
        )
    };
    let Some(map) = message.as_object() else {
        return Err(invalid());
    };
    if map.len() != 1 {
        return Err(invalid());
    }
    Ok(map.keys().next().expect("length checked").as_str())
}

/// Python `_get_unique_source_key` (base.py:235-239) —
/// `"{producer_id}-{ability.name}"`.
fn unique_source_key(payload: &StreamPayload) -> Result<String, BaseError> {
    Ok(format!(
        "{}-{}",
        get_producer_id(&payload.message)?,
        payload.source_ability.name()
    ))
}

/// Python `_producer_id_from_source_key` (base.py:241-243) — strip the
/// trailing `-ability`; a key without a dash is its own producer id.
fn producer_id_from_source_key(source_key: &str) -> &str {
    source_key
        .rsplit_once('-')
        .map_or(source_key, |(producer_id, _)| producer_id)
}

/// Python `dict_utils.format_path` — dict keys dot-joined, list indices
/// (`"[i]"`) appended bare.
fn format_path(path: &[String]) -> String {
    let mut formatted = String::new();
    for key in path {
        if formatted.is_empty() || key.starts_with('[') {
            formatted.push_str(key);
        } else {
            formatted.push('.');
            formatted.push_str(key);
        }
    }
    formatted
}

/// Python truthiness for the leaf drop (`extract_leaf_nodes`'s
/// `if not data: return []`): `null`/`false`/`0`/`0.0`/`""` — empty
/// containers are handled by the walk itself.
fn python_falsy(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::Bool(false) => true,
        Value::Number(number) => number.as_f64() == Some(0.0),
        Value::String(text) => text.is_empty(),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::StreamExt;
    use serde_json::json;

    /// Drain a parked generator stream with a hard test budget.
    async fn drain(input: InputValue) -> Vec<Value> {
        let InputValue::Stream(mut stream) = input else {
            panic!("expected a parked stream");
        };
        let mut out = Vec::new();
        loop {
            match tokio::time::timeout(Duration::from_secs(2), stream.next()).await {
                Err(_elapsed) => panic!("drain timed out waiting for a stream item"),
                Ok(None) => break,
                Ok(Some(item)) => out.push(item.expect("stream item")),
            }
        }
        out
    }

    // ---- Test doubles ----

    struct StubConsumer {
        should_handle: bool,
        done: bool,
        /// What `stream_call` does after firing the readiness event.
        behavior: StubBehavior,
        stream_calls: StdMutex<usize>,
        reported: StdMutex<Vec<String>>,
    }

    enum StubBehavior {
        /// Pend forever (a long-running streaming phase).
        Pend,
        /// Return immediately — reporting the reason through the done
        /// callback first (Python's handled-error path).
        Finish(Option<&'static str>),
        /// Return `Err` without the callback (Python's task-raised
        /// exception).
        Raise,
    }

    impl StubConsumer {
        fn new(should_handle: bool, done: bool, behavior: StubBehavior) -> Arc<Self> {
            Arc::new(Self {
                should_handle,
                done,
                behavior,
                stream_calls: StdMutex::new(0),
                reported: StdMutex::new(Vec::new()),
            })
        }
    }

    #[async_trait]
    impl StreamConsumer for StubConsumer {
        async fn stream_call(
            &self,
            event: Arc<Notify>,
            done_callback: DoneCallback,
        ) -> Result<(), BaseError> {
            *self.stream_calls.lock().unwrap() += 1;
            event.notify_one();
            match &self.behavior {
                StubBehavior::Pend => {
                    std::future::pending::<()>().await;
                    Ok(())
                }
                StubBehavior::Finish(reason) => {
                    if let Some(reason) = reason {
                        self.reported.lock().unwrap().push((*reason).to_string());
                        done_callback(build_error(
                            StatusCode::GraphStreamActorExecutionError,
                            *reason,
                        ));
                    }
                    Ok(())
                }
                StubBehavior::Raise => Err(build_error(
                    StatusCode::GraphStreamActorExecutionError,
                    "raised",
                )),
            }
        }

        fn should_handle_message(&self) -> bool {
            self.should_handle
        }

        fn is_done(&self) -> bool {
            self.done
        }
    }

    async fn wait_until_task_finished(actor: &StreamActor) {
        for _ in 0..200 {
            let finished = actor
                .task
                .lock()
                .unwrap()
                .as_ref()
                .map_or(true, |handle| handle.is_finished());
            if finished {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("stream_call task did not finish in time");
    }

    // ---- StreamGraph ----

    #[test]
    fn stream_graph_first_registration_wins() {
        let first: Arc<dyn StreamConsumer> = StubConsumer::new(true, true, StubBehavior::Pend);
        let second: Arc<dyn StreamConsumer> = StubConsumer::new(false, false, StubBehavior::Pend);
        let mut graph = StreamGraph::new();
        graph.add_stream_consumer(Arc::clone(&first), "n1");
        graph.add_stream_consumer(second, "n1");
        graph.add_stream_consumer(Arc::clone(&first), "n2");
        assert!(graph.get_node("n1").is_some());
        assert!(graph.get_node("missing").is_none());
        // n1 kept the first consumer (should_handle still true).
        let n1 = graph.get_node("n1").unwrap();
        assert!(n1.should_handle_message());
        // n2 holds the same consumer.
        assert!(graph.get_node("n2").unwrap().should_handle_message());
    }

    // ---- frame helpers ----

    #[test]
    fn end_message_detection() {
        assert!(is_end_message(&json!({"s1": "END_s1"})).unwrap());
        assert!(is_end_message(&json!({"s1": "END_whatever"})).unwrap());
        assert!(!is_end_message(&json!({"s1": "chunk"})).unwrap());
        assert!(!is_end_message(&json!({"s1": 42})).unwrap());
        // "ENDING_s1" does not start with "END_".
        assert!(!is_end_message(&json!({"s1": "ENDING_s1"})).unwrap());
        // Multi-key frames are invalid (Python raises inside).
        assert!(is_end_message(&json!({"s1": "END_s1", "s2": 1})).is_err());
        assert!(is_end_message(&json!("scalar")).is_err());
    }

    #[test]
    fn producer_id_requires_single_key_frame() {
        assert_eq!(get_producer_id(&json!({"s1": 1})).unwrap(), "s1");
        assert!(get_producer_id(&json!({"s1": 1, "s2": 2})).is_err());
        assert!(get_producer_id(&json!([1, 2])).is_err());
        assert!(get_producer_id(&json!("s1")).is_err());
    }

    #[test]
    fn source_key_helpers() {
        let payload = StreamPayload {
            message: json!({"s1": 1}),
            source_ability: ComponentAbility::Stream,
        };
        assert_eq!(unique_source_key(&payload).unwrap(), "s1-stream");
        assert_eq!(producer_id_from_source_key("s1-stream"), "s1");
        // Only the last dash splits (producer ids may contain dashes).
        assert_eq!(producer_id_from_source_key("n-1-stream"), "n-1");
        // Only the last dash splits; a dashless key is its own producer id
        // (Python `"nodash".rsplit("-", 1)[0]` → "nodash").
        assert_eq!(producer_id_from_source_key("nodash"), "nodash");
    }

    #[test]
    fn is_value_from_source_matches_prefix() {
        assert!(StreamProcessor::is_value_from_source("s1", "s1"));
        assert!(StreamProcessor::is_value_from_source("s1.out.a", "s1"));
        assert!(!StreamProcessor::is_value_from_source("s10.out.a", "s1"));
        assert!(!StreamProcessor::is_value_from_source("s2.out.a", "s1"));
    }

    // ---- StreamProcessor::generator (schema walk) ----

    fn processor(groups: &[&[&str]], timeout: f64) -> StreamProcessor {
        let groups: Vec<Vec<String>> = groups
            .iter()
            .map(|group| group.iter().map(|key| key.to_string()).collect())
            .collect();
        StreamProcessor::new("n1".to_string(), groups, timeout)
    }

    #[test]
    fn generator_walks_schema_into_input_map() {
        let p = processor(&[&["s1-stream"]], 0.0);
        let schema = json!({
            "text": "${s1.output.text}",
            "const": 1,
            "dropped": null,
            "flag": true,
            "nested": {"x": "${s1.x}"},
            "arr": ["${s1.a}", 0],
        });
        let InputValue::Map(mut map) = p.generator(Some(&schema), None) else {
            panic!("expected a map");
        };
        // Falsy leaves drop; survivors keep shape (6 keys − the null leaf).
        assert_eq!(map.len(), 5, "the null leaf must drop");
        assert!(matches!(map["text"], InputValue::Stream(_)));
        assert!(matches!(&map["const"], InputValue::Value(v) if v == &json!(1)));
        assert!(matches!(&map["flag"], InputValue::Value(v) if v == &json!(true)));
        let nested = map.remove("nested").unwrap();
        let InputValue::Map(nested) = nested else {
            panic!("nested must be a map");
        };
        assert!(matches!(nested["x"], InputValue::Stream(_)));
        let arr = map.remove("arr").unwrap();
        let InputValue::Array(items) = arr else {
            panic!("arr must be an array");
        };
        assert!(matches!(items[0], InputValue::Stream(_)));
        // Dropped falsy sibling is Null-padded (rebuild_dict parity).
        assert!(matches!(&items[1], InputValue::Value(v) if v == &json!(null)));
        assert!(p.processor_queues.lock().unwrap().len() >= 3);
    }

    #[test]
    fn generator_empty_or_missing_schema_is_empty_map() {
        let p = processor(&[&["s1-stream"]], 0.0);
        assert!(matches!(p.generator(None, None), InputValue::Map(_)));
        let empty = p.generator(Some(&json!({})), None);
        assert!(matches!(empty, InputValue::Map(m) if m.is_empty()));
    }

    #[test]
    fn generator_non_string_and_dollarless_leaves_stay_constants() {
        let p = processor(&[&["s1-stream"]], 0.0);
        let schema = json!({"n": 5, "no_ref": "plain", "list": [1, 2]});
        let InputValue::Map(mut map) = p.generator(Some(&schema), None) else {
            panic!("expected a map");
        };
        assert!(matches!(&map["n"], InputValue::Value(v) if v == &json!(5)));
        assert!(matches!(&map["no_ref"], InputValue::Value(v) if v == &json!("plain")));
        let list = map.remove("list").unwrap();
        let InputValue::Array(items) = list else {
            panic!("list must be an array");
        };
        assert!(matches!(&items[0], InputValue::Value(v) if v == &json!(1)));
        assert!(matches!(&items[1], InputValue::Value(v) if v == &json!(2)));
        // Nothing was registered.
        assert!(p.processor_queues.lock().unwrap().is_empty());
    }

    // ---- StreamProcessor::run (routing state machine) ----

    #[tokio::test]
    async fn run_routes_values_and_ends_on_end_frame() {
        let p = Arc::new(processor(&[&["s1-stream"]], 0.0));
        let schema = json!({"a": "${s1.out.a}", "b": "${s1.out.b}"});
        let (a, b) = {
            let InputValue::Map(mut map) = p.generator(Some(&schema), None) else {
                panic!("expected a map")
            };
            (map.remove("a").unwrap(), map.remove("b").unwrap())
        };
        let runner = tokio::spawn({
            let p = Arc::clone(&p);
            async move {
                p.run(ComponentAbility::Collect).await;
            }
        });
        p.receive(StreamPayload {
            message: json!({"s1": {"out": {"a": 1, "b": 2}}}),
            source_ability: ComponentAbility::Stream,
        });
        p.receive(StreamPayload {
            message: json!({"s1": "END_s1"}),
            source_ability: ComponentAbility::Stream,
        });
        let a_items = drain(a).await;
        let b_items = drain(b).await;
        assert_eq!(a_items, vec![json!(1)]);
        assert_eq!(b_items, vec![json!(2)]);
        // The end frame finished every group → the run loop exits.
        tokio::time::timeout(Duration::from_secs(2), runner)
            .await
            .expect("run exits after all groups finished")
            .expect("run task joins");
    }

    #[tokio::test]
    async fn run_skips_null_and_missing_paths() {
        let p = Arc::new(processor(&[&["s1-stream"]], 0.0));
        let schema = json!({"a": "${s1.a}", "b": "${s1.b}"});
        let (a, b) = {
            let InputValue::Map(mut map) = p.generator(Some(&schema), None) else {
                panic!("expected a map")
            };
            (map.remove("a").unwrap(), map.remove("b").unwrap())
        };
        let runner = tokio::spawn({
            let p = Arc::clone(&p);
            async move {
                p.run(ComponentAbility::Collect).await;
            }
        });
        // `a` present but null (Python conflates with missing); `b` missing.
        p.receive(StreamPayload {
            message: json!({"s1": {"a": null}}),
            source_ability: ComponentAbility::Stream,
        });
        p.receive(StreamPayload {
            message: json!({"s1": "END_s1"}),
            source_ability: ComponentAbility::Stream,
        });
        assert_eq!(drain(a).await, Vec::<Value>::new());
        assert_eq!(drain(b).await, Vec::<Value>::new());
        tokio::time::timeout(Duration::from_secs(2), runner)
            .await
            .expect("run exits")
            .expect("run task joins");
    }

    #[tokio::test]
    async fn run_closes_inactive_or_group_sources() {
        // OR group: once s1 feeds data, s2's queues close.
        let p = Arc::new(processor(&[&["s1-stream", "s2-stream"]], 0.0));
        let schema = json!({"from_s1": "${s1.a}", "from_s2": "${s2.a}"});
        let (s1_stream, s2_stream) = {
            let InputValue::Map(mut map) = p.generator(Some(&schema), None) else {
                panic!("expected a map")
            };
            (
                map.remove("from_s1").unwrap(),
                map.remove("from_s2").unwrap(),
            )
        };
        let runner = tokio::spawn({
            let p = Arc::clone(&p);
            async move {
                p.run(ComponentAbility::Collect).await;
            }
        });
        p.receive(StreamPayload {
            message: json!({"s1": {"a": "v1"}}),
            source_ability: ComponentAbility::Stream,
        });
        // s2 never sends data; its queue closes on s1's first chunk.
        assert_eq!(drain(s2_stream).await, Vec::<Value>::new());
        p.receive(StreamPayload {
            message: json!({"s1": "END_s1"}),
            source_ability: ComponentAbility::Stream,
        });
        assert_eq!(drain(s1_stream).await, vec![json!("v1")]);
        // Group {s1-stream, s2-stream} has a finished member → done.
        tokio::time::timeout(Duration::from_secs(2), runner)
            .await
            .expect("run exits")
            .expect("run task joins");
    }

    #[tokio::test]
    async fn run_requires_every_group_finished() {
        // Two single-source groups (AND): both must end.
        let p = Arc::new(processor(&[&["s1-stream"], &["s2-stream"]], 0.0));
        let schema = json!({"a": "${s1.a}", "b": "${s2.a}"});
        let (s1_stream, s2_stream) = {
            let InputValue::Map(mut map) = p.generator(Some(&schema), None) else {
                panic!("expected a map")
            };
            (map.remove("a").unwrap(), map.remove("b").unwrap())
        };
        let runner = tokio::spawn({
            let p = Arc::clone(&p);
            async move {
                p.run(ComponentAbility::Collect).await;
            }
        });
        // s1 ends without ever feeding a path — nothing closes for it, and
        // group 1 alone does not finish the run loop.
        p.receive(StreamPayload {
            message: json!({"s1": "END_s1"}),
            source_ability: ComponentAbility::Stream,
        });
        // Feed s2 data + end to finish group 2.
        p.receive(StreamPayload {
            message: json!({"s2": {"a": "late"}}),
            source_ability: ComponentAbility::Stream,
        });
        p.receive(StreamPayload {
            message: json!({"s2": "END_s2"}),
            source_ability: ComponentAbility::Stream,
        });
        // s2's stream got the late chunk; close_all_queues (both groups
        // finished) ends it.
        assert_eq!(drain(s2_stream).await, vec![json!("late")]);
        tokio::time::timeout(Duration::from_secs(2), runner)
            .await
            .expect("run exits after both groups")
            .expect("run task joins");
        // s1's stream ended via close_all_queues too.
        drop(s1_stream);
    }

    #[tokio::test]
    async fn undeclared_source_times_out_declared_does_not() {
        // Declared source (s1 in source_ids): no timeout — the stream stays
        // open until an EndFrame arrives.
        let p = Arc::new(processor(&[&["s1-stream"]], 5.0));
        let schema = json!({"a": "${s1.a}"});
        let declared = {
            let InputValue::Map(mut map) = p.generator(Some(&schema), None) else {
                panic!("expected a map")
            };
            map.remove("a").unwrap()
        };
        let runner = tokio::spawn({
            let p = Arc::clone(&p);
            async move {
                p.run(ComponentAbility::Collect).await;
            }
        });
        p.receive(StreamPayload {
            message: json!({"s1": {"a": "ok"}}),
            source_ability: ComponentAbility::Stream,
        });
        p.receive(StreamPayload {
            message: json!({"s1": "END_s1"}),
            source_ability: ComponentAbility::Stream,
        });
        // Delivered well inside the 5s timeout; the decisive half is below.
        assert_eq!(drain(declared).await, vec![json!("ok")]);
        tokio::time::timeout(Duration::from_secs(2), runner)
            .await
            .expect("run exits")
            .expect("run task joins");

        // Undeclared source: the configured timeout ends the stream.
        let p2 = processor(&[&["s1-stream"]], 0.05);
        let schema = json!({"x": "${unknown.a}"});
        let undeclared = {
            let InputValue::Map(mut map) = p2.generator(Some(&schema), None) else {
                panic!("expected a map")
            };
            map.remove("x").unwrap()
        };
        let items = drain(undeclared).await;
        assert!(items.is_empty());
    }

    #[test]
    fn timeout_normalization() {
        assert!(processor(&[&["s1-stream"]], 0.0).timeout.is_none());
        assert!(processor(&[&["s1-stream"]], -1.0).timeout.is_none());
        assert_eq!(
            processor(&[&["s1-stream"]], 1.5).timeout,
            Some(Duration::from_secs_f64(1.5))
        );
    }

    #[test]
    fn all_source_groups_finished_semantics() {
        let p = processor(&[], 0.0);
        assert!(!p.all_source_groups_finished(&HashSet::new()));

        let p = processor(&[&["s1-stream"], &["s2-stream"]], 0.0);
        let mut handled = HashSet::new();
        assert!(!p.all_source_groups_finished(&handled));
        handled.insert("s1-stream".to_string());
        assert!(!p.all_source_groups_finished(&handled));
        handled.insert("s2-stream".to_string());
        assert!(p.all_source_groups_finished(&handled));

        // OR group: one member suffices.
        let p = processor(&[&["s1-stream", "s2-stream"]], 0.0);
        let handled = HashSet::from(["s2-stream".to_string()]);
        assert!(p.all_source_groups_finished(&handled));
    }

    #[test]
    fn empty_groups_are_dropped_at_construction() {
        let p = processor(&[&[], &["s1-stream"]], 0.0);
        assert_eq!(p.source_groups.len(), 1);
        assert_eq!(p.source_ids, HashSet::from(["s1".to_string()]));
    }

    // ---- StreamActor ----

    fn actor(
        consumer: Arc<dyn StreamConsumer>,
        abilities: &[ComponentAbility],
        groups: &[&[&str]],
    ) -> StreamActor {
        let groups: Vec<Vec<String>> = groups
            .iter()
            .map(|group| group.iter().map(|key| key.to_string()).collect())
            .collect();
        StreamActor::new(
            "end_node".to_string(),
            consumer,
            abilities.to_vec(),
            groups,
            0.0,
        )
    }

    #[tokio::test]
    async fn actor_send_pipelines_chunks_into_generator() {
        let consumer = StubConsumer::new(true, true, StubBehavior::Pend);
        let actor = actor(
            Arc::clone(&consumer) as Arc<dyn StreamConsumer>,
            &[ComponentAbility::Collect],
            &[&["s1-stream"]],
        );
        let schema = json!({"text": "${s1.output.text}"});
        // Park the generator before the first frame.
        let input = {
            let value = actor
                .generator(ComponentAbility::Collect, Some(&schema), None)
                .unwrap();
            let InputValue::Map(mut map) = value else {
                panic!("expected a map")
            };
            map.remove("text").unwrap()
        };

        actor
            .send(json!({"s1": {"output": {"text": "hello"}}}), ComponentAbility::Stream, true, "s1")
            .await
            .unwrap();
        actor
            .send(json!({"s1": "END_s1"}), ComponentAbility::Stream, false, "s1")
            .await
            .unwrap();
        assert_eq!(drain(input).await, vec![json!("hello")]);
        actor.shutdown().await;
    }

    #[tokio::test]
    async fn actor_send_discards_when_consumer_cannot_handle() {
        let consumer = StubConsumer::new(false, true, StubBehavior::Pend);
        let actor = actor(
            Arc::clone(&consumer) as Arc<dyn StreamConsumer>,
            &[ComponentAbility::Collect],
            &[&["s1-stream"]],
        );
        actor
            .send(json!({"s1": 1}), ComponentAbility::Stream, true, "s1")
            .await
            .unwrap();
        assert_eq!(*consumer.stream_calls.lock().unwrap(), 0);
        actor.shutdown().await;
    }

    #[tokio::test]
    async fn actor_restarts_only_on_first_frame_when_done() {
        let consumer = StubConsumer::new(true, true, StubBehavior::Finish(None));
        let actor = actor(
            Arc::clone(&consumer) as Arc<dyn StreamConsumer>,
            &[ComponentAbility::Collect],
            &[&["s1-stream"]],
        );
        // First frame + done consumer → starts.
        actor
            .send(json!({"s1": 1}), ComponentAbility::Stream, true, "s1")
            .await
            .unwrap();
        wait_until_task_finished(&actor).await;
        // Task finished; a non-first frame must NOT restart.
        actor
            .send(json!({"s1": 2}), ComponentAbility::Stream, false, "s1")
            .await
            .unwrap();
        assert_eq!(*consumer.stream_calls.lock().unwrap(), 1);
        // First frame + done → restarts.
        actor
            .send(json!({"s1": 3}), ComponentAbility::Stream, true, "s1")
            .await
            .unwrap();
        assert_eq!(*consumer.stream_calls.lock().unwrap(), 2);
        actor.shutdown().await;
    }

    #[tokio::test]
    async fn actor_send_discards_after_reported_error() {
        let consumer = StubConsumer::new(true, true, StubBehavior::Finish(Some("consumer failed")));
        let actor = actor(
            Arc::clone(&consumer) as Arc<dyn StreamConsumer>,
            &[ComponentAbility::Collect],
            &[&["s1-stream"]],
        );
        actor
            .send(json!({"s1": 1}), ComponentAbility::Stream, true, "s1")
            .await
            .unwrap();
        wait_until_task_finished(&actor).await;
        // The done callback reported an error → later sends discard.
        actor
            .send(json!({"s1": 2}), ComponentAbility::Stream, true, "s1")
            .await
            .unwrap();
        assert_eq!(*consumer.stream_calls.lock().unwrap(), 1);
        assert_eq!(consumer.reported.lock().unwrap().len(), 1);
        actor.shutdown().await;
    }

    #[tokio::test]
    async fn actor_raised_error_only_warns_and_restarts() {
        let consumer = StubConsumer::new(true, true, StubBehavior::Raise);
        let actor = actor(
            Arc::clone(&consumer) as Arc<dyn StreamConsumer>,
            &[ComponentAbility::Collect],
            &[&["s1-stream"]],
        );
        actor
            .send(json!({"s1": 1}), ComponentAbility::Stream, true, "s1")
            .await
            .unwrap();
        wait_until_task_finished(&actor).await;
        // A raised task exception does NOT discard (base.py:76-79 warns only).
        actor
            .send(json!({"s1": 2}), ComponentAbility::Stream, true, "s1")
            .await
            .unwrap();
        assert_eq!(*consumer.stream_calls.lock().unwrap(), 2);
        actor.shutdown().await;
    }

    #[tokio::test]
    async fn actor_running_task_receives_without_restart() {
        let consumer = StubConsumer::new(true, true, StubBehavior::Pend);
        let actor = actor(
            Arc::clone(&consumer) as Arc<dyn StreamConsumer>,
            &[ComponentAbility::Collect],
            &[&["s1-stream"]],
        );
        actor
            .send(json!({"s1": 1}), ComponentAbility::Stream, true, "s1")
            .await
            .unwrap();
        // Task still running → the second send must not restart it.
        actor
            .send(json!({"s1": 2}), ComponentAbility::Stream, false, "s1")
            .await
            .unwrap();
        assert_eq!(*consumer.stream_calls.lock().unwrap(), 1);
        assert_eq!(actor.running_tasks.lock().unwrap().len(), 1);
        actor.shutdown().await;
    }

    #[tokio::test]
    async fn actor_send_feeds_every_ability_processor() {
        let consumer = StubConsumer::new(true, true, StubBehavior::Pend);
        let actor = actor(
            Arc::clone(&consumer) as Arc<dyn StreamConsumer>,
            &[ComponentAbility::Collect, ComponentAbility::Transform],
            &[&["s1-stream"]],
        );
        let schema = json!({"a": "${s1.a}"});
        let collect_input = {
            let value = actor
                .generator(ComponentAbility::Collect, Some(&schema), None)
                .unwrap();
            let InputValue::Map(mut map) = value else {
                panic!("expected a map")
            };
            map.remove("a").unwrap()
        };
        let transform_input = {
            let value = actor
                .generator(ComponentAbility::Transform, Some(&schema), None)
                .unwrap();
            let InputValue::Map(mut map) = value else {
                panic!("expected a map")
            };
            map.remove("a").unwrap()
        };
        actor
            .send(json!({"s1": {"a": "v"}}), ComponentAbility::Stream, true, "s1")
            .await
            .unwrap();
        actor
            .send(json!({"s1": "END_s1"}), ComponentAbility::Stream, false, "s1")
            .await
            .unwrap();
        assert_eq!(drain(collect_input).await, vec![json!("v")]);
        assert_eq!(drain(transform_input).await, vec![json!("v")]);
        actor.shutdown().await;
    }

    #[tokio::test]
    async fn actor_generator_unknown_ability_errors() {
        let consumer = StubConsumer::new(true, true, StubBehavior::Pend);
        let actor = actor(
            Arc::clone(&consumer) as Arc<dyn StreamConsumer>,
            &[ComponentAbility::Collect],
            &[&["s1-stream"]],
        );
        // InputValue is not Debug — match instead of unwrap_err.
        let error = match actor.generator(ComponentAbility::Transform, Some(&json!({})), None) {
            Ok(_) => panic!("expected an error for an unknown ability"),
            Err(error) => error,
        };
        assert_eq!(error.code(), StatusCode::GraphStreamActorExecutionError.code());
        actor.shutdown().await;
    }

    #[tokio::test]
    async fn actor_shutdown_aborts_and_clears() {
        let consumer = StubConsumer::new(true, true, StubBehavior::Pend);
        let actor = actor(
            Arc::clone(&consumer) as Arc<dyn StreamConsumer>,
            &[ComponentAbility::Collect],
            &[&["s1-stream"]],
        );
        actor
            .send(json!({"s1": 1}), ComponentAbility::Stream, true, "s1")
            .await
            .unwrap();
        assert!(actor.task.lock().unwrap().is_some());
        assert_eq!(actor.running_tasks.lock().unwrap().len(), 1);
        actor.shutdown().await;
        assert!(actor.task.lock().unwrap().is_none());
        assert!(actor.running_tasks.lock().unwrap().is_empty());
        // Idempotent.
        actor.shutdown().await;
    }

    #[tokio::test]
    async fn actor_end_to_end_with_callback() {
        // The per-chunk callback receives {k_path: chunk} after each yield.
        let consumer = StubConsumer::new(true, true, StubBehavior::Pend);
        let actor = actor(
            Arc::clone(&consumer) as Arc<dyn StreamConsumer>,
            &[ComponentAbility::Collect],
            &[&["s1-stream"]],
        );
        let seen: Arc<StdMutex<Vec<Value>>> = Arc::new(StdMutex::new(Vec::new()));
        let cb_seen = Arc::clone(&seen);
        let cb: StreamCb = Arc::new(move |chunk| {
            let seen = Arc::clone(&cb_seen);
            Box::pin(async move {
                seen.lock().unwrap().push(chunk);
            })
        });
        let schema = json!({"text": "${s1.output.text}"});
        let input = {
            let value = actor
                .generator(ComponentAbility::Collect, Some(&schema), Some(cb))
                .unwrap();
            let InputValue::Map(mut map) = value else {
                panic!("expected a map")
            };
            map.remove("text").unwrap()
        };
        actor
            .send(json!({"s1": {"output": {"text": "one"}}}), ComponentAbility::Stream, true, "s1")
            .await
            .unwrap();
        actor
            .send(json!({"s1": {"output": {"text": "two"}}}), ComponentAbility::Stream, false, "s1")
            .await
            .unwrap();
        actor
            .send(json!({"s1": "END_s1"}), ComponentAbility::Stream, false, "s1")
            .await
            .unwrap();
        assert_eq!(
            drain(input).await,
            vec![json!("one"), json!("two")]
        );
        let seen = seen.lock().unwrap().clone();
        assert_eq!(
            seen,
            vec![
                json!({"text": "one"}),
                json!({"text": "two"}),
            ]
        );
        actor.shutdown().await;
    }
}
