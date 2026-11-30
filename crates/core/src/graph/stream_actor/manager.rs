//! Concrete actor manager (Python `manager.py`, 179 lines).
//!
//! # Layout (Python → Rust)
//!
//! | Python | Rust | Notes |
//! |---|---|---|
//! | `StreamTransform` (17-25) | [`super::StreamTransform`] | landed with C17 |
//! | `__init__` (27-63) | [`StreamActorManager::new`] + [`build_reverse_graph`] | eager typed errors |
//! | `sub_workflow_stream` (66-70) | [`StreamActorManager::sub_workflow_stream`] | trait impl |
//! | `active_produce_ability` (72-74) | [`StreamActorManager::active_produce_ability`] | private |
//! | `stream_transform` property (73-74) | [`StreamActorManager::stream_transform`] | |
//! | `mark_producer_done` (76-80) | [`StreamActorManager::mark_producer_done`] | workflow state |
//! | `should_sanitize_stream_source` (82-104) | [`StreamActorManager::should_sanitize_stream_source`] | + [`split_source_key`] |
//! | `_group_has_active_alternative` (154-160) | [`StreamActorManager::group_has_active_alternative`] | |
//! | `produce` (106-120) | [`StreamActorManager::produce`] | `{producer_id: content}` wrap |
//! | `end_message` (122-123) | [`StreamActorManager::end_message`] | `"END_{pid}"` sentinel |
//! | `consume` (125-139) | [`StreamActorManager::consume`] | finished-producer replay |
//! | `_get_actor` (141-143) | [`StreamActorManager::get_actor`] | typed KeyError |
//! | `shutdown` (145-147) | [`StreamActorManager::shutdown`] | fire-and-forget |
//! | `_build_reverse_graph` (175-190) | [`build_reverse_graph`] | |
//!
//! # How it fits together
//!
//! The manager owns one [`StreamActor`] per stream consumer (built from the
//! reversed `stream_edges`), plus the producer bookkeeping the actors cannot
//! see: which producers are still active
//! (`active_producer_ids`), which abilities each producer can stream
//! (`producer_abilities`), and the declared CNF `stream_source_groups`.
//! Producers push through [`ActorManager::produce`] (the vertex's
//! `_post_stream`/`_process_chunk`), consumers pull through
//! [`ActorManager::consume`] (the vertex's `_pre_stream` parks one generator
//! per `${ref}` leaf). When a producer finishes without its consumer ever
//! starting, `consume` replays end frames so parked generators can finish.
//!
//! # Divergences (documented)
//!
//! - **Eager typed construction errors.** Python lets a consumer missing from
//!   the `StreamGraph` (an `AttributeError` on the first `send`) or a node
//!   missing from `comp_configs` (a `KeyError` mid-construction) crash lazily;
//!   [`StreamActorManager::new`] returns a typed
//!   `GRAPH_STREAM_ACTOR_EXECUTION_ERROR` at build time.
//! - **Session held as `Weak`.** The session owns the manager and the manager
//!   references the session back (Python breaks the cycle with cyclic GC).
//!   A dead upgrade short-circuits the state-writing paths with a warn
//!   (unreachable while the session owns the manager).
//! - **Sync `shutdown`.** Python's `shutdown` awaits each actor; the
//!   session-facing trait is sync (C17), so actors shut down fire-and-forget
//!   on the current tokio handle. Outside a runtime the call warns and does
//!   nothing.
//! - **`await_completion` is a no-op** — the trait grew it for the session
//!   surface (C17); `manager.py` has no counterpart.
//! - **`_split_source_key`'s `ValueError`** (unknown ability name) becomes
//!   `None`; a malformed source key reads as no-match in
//!   `should_sanitize_stream_source` instead of raising (the keys are always
//!   built from valid abilities, so the branch is defensive only).
//! - **Ordering.** `consumer_dict` iterates consumers in sorted order
//!   (`BTreeMap`; Python dict insertion order — only the `consume` replay
//!   order could observe the difference, and replaying is order-neutral).
//!   Producer lists keep the declared edge order (`produce` visits consumers
//!   in it, as Python does).
//! - **Sub-workflow stream halves.** Python's `AsyncStreamQueue` is one
//!   object; Rust's wraps only the sender side, so the manager keeps the
//!   receiver ([`StreamActorManager::take_sub_workflow_stream_receiver`]) for
//!   the workflow port (C28) that drains it.
//! - **`consume` does not await the generator.** C18 made
//!   [`StreamActor::generator`] sync (Python's `await` returns instantly);
//!   only the compensation's `end_message`s are awaited here.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex as StdMutex, Weak};

use async_trait::async_trait;
use indexmap::IndexMap;
use serde_json::{json, Map, Value};
use tokio::sync::mpsc;

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::graph::executable::InputValue;
use crate::graph::io::ComponentAbility;
use crate::graph::stream_topology::StreamTopology;
use crate::session::constants::STREAM_INPUT_GEN_TIMEOUT_KEY;
use crate::session::internal::BaseSession;
use crate::session::stream::OutputSchema;
use crate::session::stream_actor_lifecycle::StreamActorLifecycle;
use crate::session::stream_emitter::AsyncStreamQueue;

use super::{not_sub_graph_error, ActorManager, StreamActor, StreamCb, StreamGraph, StreamTransform};

/// The workflow-state key `mark_producer_done` appends to (Python's inline
/// `"finished_stream_nodes"` literal, manager.py:77-80).
const FINISHED_STREAM_NODES_KEY: &str = "finished_stream_nodes";

/// Python `ActorManager` (manager.py:27-170) — the concrete
/// [`ActorManager`] over a reversed stream graph.
///
/// Named `StreamActorManager` (not `ActorManager`) because the C17 trait took
/// the Python class's name for the interface (design §5.4).
pub struct StreamActorManager {
    /// Python `_stream_edges` — producer id → consumer ids (declared order).
    stream_edges: IndexMap<String, Vec<String>>,
    /// Python `_streams` — one actor per stream consumer.
    streams: HashMap<String, Arc<StreamActor>>,
    /// Python `_active_producer_ids` — producers that already streamed, and
    /// the abilities they streamed with.
    active_producer_ids: StdMutex<HashMap<String, HashSet<ComponentAbility>>>,
    /// Python `_consumer_dict = _build_reverse_graph(stream_edges)` —
    /// consumer id → producer ids.
    consumer_dict: BTreeMap<String, Vec<String>>,
    /// Python `_producer_abilities` — every stream-out ability each producer
    /// declares (across all consumers it feeds).
    producer_abilities: HashMap<String, HashSet<ComponentAbility>>,
    /// Python `_stream_source_groups` — consumer id → CNF source groups
    /// (`"{pid}-{ability}"` keys).
    stream_source_groups: HashMap<String, Vec<HashSet<String>>>,
    /// Python `_workflow_session` — `Weak` (module docs: the session owns the
    /// manager; Python breaks the reference cycle with cyclic GC).
    workflow_session: Weak<dyn BaseSession>,
    sub_graph: bool,
    /// Python `AsyncStreamQueue(maxsize=10*1024)`, sub-graphs only.
    sub_workflow_stream: Option<AsyncStreamQueue>,
    /// The sub-workflow stream's receiver half — Python's queue object is
    /// both ends; Rust's queue wraps the sender only. The workflow port
    /// (C28) drains this.
    sub_workflow_stream_rx: StdMutex<Option<mpsc::Receiver<OutputSchema>>>,
}

impl StreamActorManager {
    /// Python `__init__` (manager.py:27-63): reverse the stream edges, then
    /// per consumer — intersect its abilities with stream-in
    /// ({COLLECT, TRANSFORM}), collect every producer's stream-out abilities
    /// ({STREAM, TRANSFORM}) into `producer_abilities` and the
    /// `"{producer_id}-{ability.name}"` source-key set, resolve the source
    /// groups (declared groups, else one singleton group per sorted key),
    /// and build the [`StreamActor`].
    ///
    /// `stream_generator_timeout` comes from the session env config
    /// (`STREAM_INPUT_GEN_TIMEOUT_KEY`, builtin default −1 = no timeout).
    /// Python re-reads the env per consumer inside the loop; the value is
    /// identical, so it is read once.
    pub fn new(
        spec: &dyn StreamTopology,
        graph: &StreamGraph,
        sub_graph: bool,
        session: &Arc<dyn BaseSession>,
    ) -> Result<Self, BaseError> {
        let stream_edges = spec.stream_edges().clone();
        let consumer_dict = build_reverse_graph(&stream_edges);
        let timeout = session
            .config()
            .get_env(STREAM_INPUT_GEN_TIMEOUT_KEY)
            .and_then(|v| v.as_f64())
            .unwrap_or(-1.0);

        let mut streams = HashMap::new();
        let mut producer_abilities: HashMap<String, HashSet<ComponentAbility>> = HashMap::new();
        let mut stream_source_groups: HashMap<String, Vec<HashSet<String>>> = HashMap::new();

        for (consumer_id, producer_ids) in &consumer_dict {
            let consumer_abilities = spec.node_abilities(consumer_id).ok_or_else(|| {
                build_error(
                    StatusCode::GraphStreamActorExecutionError,
                    format!("no component config for stream node [{}]", consumer_id),
                )
            })?;
            let consumer_stream_ability: Vec<ComponentAbility> = consumer_abilities
                .iter()
                .copied()
                .filter(|a| a.is_stream_ability())
                .collect();

            // The source-key set — BTreeSet keeps `sorted(sources)`'s order
            // for the default groups below.
            let mut sources = BTreeSet::new();
            for producer_id in producer_ids {
                let producer_abilities_entry = producer_abilities
                    .entry(producer_id.clone())
                    .or_default();
                let abilities = spec.node_abilities(producer_id).ok_or_else(|| {
                    build_error(
                        StatusCode::GraphStreamActorExecutionError,
                        format!("no component config for stream node [{}]", producer_id),
                    )
                })?;
                for &ability in abilities {
                    if matches!(
                        ability,
                        ComponentAbility::Stream | ComponentAbility::Transform
                    ) {
                        producer_abilities_entry.insert(ability);
                        sources.insert(format!("{}-{}", producer_id, ability.name()));
                    }
                }
            }

            // Declared groups, else one singleton group per sorted source key.
            // Python stores a filtered copy (`if group`) while passing the
            // unfiltered list to the actor; the processor drops empty groups
            // itself (base.py:161-168), so both see the same groups.
            let declared = spec.stream_source_groups().get(consumer_id);
            let source_groups: Vec<Vec<String>> = match declared {
                Some(groups) if !groups.is_empty() => groups.clone(),
                _ => sources.into_iter().map(|key| vec![key]).collect(),
            };
            stream_source_groups.insert(
                consumer_id.clone(),
                source_groups
                    .iter()
                    .filter(|group| !group.is_empty())
                    .map(|group| group.iter().cloned().collect())
                    .collect(),
            );

            // Python `graph.get_node(consumer_id)` AttributeErrors on the
            // first send — eager typed error here (module docs).
            let vertex = graph.get_node(consumer_id).ok_or_else(|| {
                build_error(
                    StatusCode::GraphStreamActorExecutionError,
                    format!(
                        "stream consumer [{}] is not registered in the stream graph",
                        consumer_id
                    ),
                )
            })?;
            streams.insert(
                consumer_id.clone(),
                Arc::new(StreamActor::new(
                    consumer_id.clone(),
                    vertex,
                    consumer_stream_ability,
                    source_groups,
                    timeout,
                )),
            );
        }

        let (sub_workflow_stream, sub_workflow_stream_rx) = if sub_graph {
            let (tx, rx) = mpsc::channel(10 * 1024);
            (
                Some(AsyncStreamQueue::new(tx, Arc::new(AtomicBool::new(false)))),
                Some(rx),
            )
        } else {
            (None, None)
        };

        Ok(Self {
            stream_edges,
            streams,
            active_producer_ids: StdMutex::new(HashMap::new()),
            consumer_dict,
            producer_abilities,
            stream_source_groups,
            workflow_session: Arc::downgrade(session),
            sub_graph,
            sub_workflow_stream,
            sub_workflow_stream_rx: StdMutex::new(sub_workflow_stream_rx),
        })
    }

    /// Python `active_produce_ability` (manager.py:72-74) — record that
    /// `producer_id` streamed with `ability`.
    fn active_produce_ability(&self, producer_id: &str, ability: ComponentAbility) {
        self.active_producer_ids
            .lock()
            .expect("active_producer_ids lock")
            .entry(producer_id.to_string())
            .or_default()
            .insert(ability);
    }

    /// Python `_get_actor` (manager.py:141-143) — Python KeyError; typed.
    fn get_actor(&self, consumer_id: &str) -> Result<Arc<StreamActor>, BaseError> {
        self.streams.get(consumer_id).cloned().ok_or_else(|| {
            build_error(
                StatusCode::GraphStreamActorExecutionError,
                format!("no stream actor for consumer [{}]", consumer_id),
            )
        })
    }

    /// Python `stream_transform` property (manager.py:73-74). Rust call sites
    /// use [`StreamTransform`]'s associated functions directly; the accessor
    /// mirrors the Python surface.
    pub fn stream_transform(&self) -> StreamTransform {
        StreamTransform
    }

    /// The sub-workflow stream's receiver half (module docs) — `None` for
    /// non-sub-graph managers or once taken.
    pub fn take_sub_workflow_stream_receiver(&self) -> Option<mpsc::Receiver<OutputSchema>> {
        self.sub_workflow_stream_rx
            .lock()
            .expect("sub_workflow_stream_rx lock")
            .take()
    }

    /// Python `should_sanitize_stream_source`'s helper
    /// `_group_has_active_alternative` (manager.py:154-160): another member
    /// of the OR-group is still streaming.
    fn group_has_active_alternative(&self, group: &HashSet<String>, producer_id: &str) -> bool {
        let active = self.active_producer_ids.lock().expect("active_producer_ids lock");
        group.iter().any(|source_key| {
            match split_source_key(source_key) {
                Some((group_producer_id, ability)) => {
                    group_producer_id != producer_id
                        && active
                            .get(group_producer_id)
                            .map(|abilities| abilities.contains(&ability))
                            .unwrap_or(false)
                }
                // Python's `_split_source_key` raises here (module docs);
                // a malformed key cannot witness an alternative.
                None => false,
            }
        })
    }
}

/// Python `shutdown` (manager.py:145-147) — `for actor in
/// self._streams.values(): await actor.shutdown()`. The trait surface is
/// sync (C17), so the shutdowns spawn fire-and-forget on the current handle
/// (module docs).
///
/// Lives on the session-facing supertrait
/// ([`StreamActorLifecycle`](crate::session::stream_actor_lifecycle::StreamActorLifecycle))
/// rather than on [`ActorManager`] — the session holds the narrow view and
/// calls exactly this method (design doc §5.3, 2026-10-08).
impl StreamActorLifecycle for StreamActorManager {
    fn shutdown(&self) {
        match tokio::runtime::Handle::try_current() {
            Ok(handle) => {
                for actor in self.streams.values() {
                    let actor = Arc::clone(actor);
                    handle.spawn(async move {
                        actor.shutdown().await;
                    });
                }
            }
            Err(_) => {
                log::warn!(
                    target: "openjiuwen::graph",
                    "StreamActorManager shutdown outside a tokio runtime; [{}] stream actor(s) not shut down",
                    self.streams.len()
                );
            }
        }
    }
}

#[async_trait]
impl ActorManager for StreamActorManager {
    /// No Python counterpart (module docs) — the session-facing trait grew it
    /// in C17; fire-and-forget shutdown leaves nothing to block on.
    fn await_completion(&self) {}

    /// Python `sub_workflow_stream` (manager.py:66-70) — the flag gates
    /// first, as upstream; the queue is present exactly when the flag is set
    /// (construction invariant), so the `ok_or_else` is the no-panic escape
    /// hatch rather than a second live branch.
    fn sub_workflow_stream(&self) -> Result<AsyncStreamQueue, BaseError> {
        if !self.sub_graph {
            return Err(not_sub_graph_error());
        }
        self.sub_workflow_stream
            .clone()
            .ok_or_else(not_sub_graph_error)
    }

    /// Python `mark_producer_done` (manager.py:76-80) — append `producer_id`
    /// to the workflow state's `finished_stream_nodes` (idempotent).
    fn mark_producer_done(&self, producer_id: &str) {
        let Some(session) = self.workflow_session.upgrade() else {
            log::warn!(
                target: "openjiuwen::graph",
                "mark_producer_done [{}] after the session is gone",
                producer_id
            );
            return;
        };
        // Python: `get_workflow_state(...) or []`, append if missing, commit.
        let current = session
            .state()
            .get_workflow(&Value::String(FINISHED_STREAM_NODES_KEY.to_string()));
        let mut nodes: Vec<Value> = match current {
            Some(Value::Array(items)) => items,
            _ => Vec::new(),
        };
        let entry = Value::String(producer_id.to_string());
        if !nodes.contains(&entry) {
            nodes.push(entry);
        }
        let mut data = Map::new();
        data.insert(FINISHED_STREAM_NODES_KEY.to_string(), Value::Array(nodes));
        session.state().update_and_commit_workflow_state(data);
    }

    /// Python `produce` (manager.py:106-120) — mark the ability active, then
    /// forward `{producer_id: content}` to each consumer's actor. A producer
    /// with no (or an empty) consumer list discards with a debug log.
    async fn produce(
        &self,
        producer_id: &str,
        content: Value,
        ability: ComponentAbility,
        first_frame: bool,
    ) -> Result<(), BaseError> {
        self.active_produce_ability(producer_id, ability);
        match self.stream_edges.get(producer_id) {
            Some(consumer_ids) if !consumer_ids.is_empty() => {
                for consumer_id in consumer_ids {
                    let actor = self.get_actor(consumer_id)?;
                    let message = json!({producer_id: content.clone()});
                    actor
                        .send(message, ability, first_frame, producer_id)
                        .await?;
                }
                Ok(())
            }
            _ => {
                log::debug!(
                    target: "openjiuwen::graph",
                    "Discard chunk send from [{}] to none consumer",
                    producer_id
                );
                Ok(())
            }
        }
    }

    /// Python `end_message` (manager.py:122-123) — the `"END_{producer_id}"`
    /// string sentinel through `produce` (not the session `EndFrame`; the
    /// two coexist — design §6.1).
    async fn end_message(
        &self,
        producer_id: &str,
        ability: ComponentAbility,
    ) -> Result<(), BaseError> {
        let end_content = Value::String(format!("END_{}", producer_id));
        self.produce(producer_id, end_content, ability, false).await
    }

    /// Python `consume` (manager.py:125-139) — park the consumer's stream
    /// input map, then replay end frames for producers that already finished
    /// without ever activating an ability (their consumer's generators would
    /// hang otherwise).
    async fn consume(
        &self,
        consumer_id: &str,
        ability: ComponentAbility,
        schema: Option<&Value>,
        cb: Option<StreamCb>,
    ) -> Result<InputValue, BaseError> {
        let actor = self.get_actor(consumer_id)?;
        // Python `await actor.generator(...)` — C18's port is sync.
        let consume_iter = actor.generator(ability, schema, cb)?;

        let producer_ids = self
            .consumer_dict
            .get(consumer_id)
            .cloned()
            .unwrap_or_default();
        let finished: Vec<String> = self
            .workflow_session
            .upgrade()
            .map(|session| {
                session
                    .state()
                    .get_workflow(&Value::String(FINISHED_STREAM_NODES_KEY.to_string()))
                    .and_then(|v| v.as_array().cloned())
                    .unwrap_or_default()
                    .into_iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();

        for producer_id in &producer_ids {
            if !finished.contains(producer_id) {
                continue;
            }
            let all_abilities = self
                .producer_abilities
                .get(producer_id)
                .cloned()
                .unwrap_or_default();
            let active = self
                .active_producer_ids
                .lock()
                .expect("active_producer_ids lock")
                .get(producer_id)
                .cloned()
                .unwrap_or_default();
            if active.is_empty() {
                for ability in all_abilities {
                    self.end_message(producer_id, ability).await?;
                    self.active_produce_ability(producer_id, ability);
                }
            }
        }
        Ok(consume_iter)
    }

    /// Python `should_sanitize_stream_source` (manager.py:82-104): is this
    /// stream source known to be inactive for this run?
    ///
    /// No matching group → `true` (the source never declared). A matching
    /// single-source group → `false` — an AND dependency that may simply be
    /// late must stay open. A matching OR-group with another member still
    /// streaming → `true`.
    fn should_sanitize_stream_source(&self, consumer_id: &str, producer_id: &str) -> bool {
        let groups = self
            .stream_source_groups
            .get(consumer_id)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let matched: Vec<&HashSet<String>> = groups
            .iter()
            .filter(|group| {
                group
                    .iter()
                    .any(|key| source_key_matches_producer(key, producer_id))
            })
            .collect();
        if matched.is_empty() {
            return true;
        }
        for group in matched {
            // A single-source group is an AND dependency. It may simply be
            // late, so it must stay open until that producer sends its end
            // frame.
            if group.len() == 1 {
                return false;
            }
            if self.group_has_active_alternative(group, producer_id) {
                return true;
            }
        }
        false
    }
}

/// Python `_split_source_key` (manager.py:165-171) — `rsplit("-", 1)` plus an
/// ability lookup. Python raises `ValueError` on an unknown ability name;
/// here `None` (module docs). A dashless key is its own producer id with no
/// ability — also `None`.
fn split_source_key(source_key: &str) -> Option<(&str, ComponentAbility)> {
    let (producer_id, ability_name) = source_key.rsplit_once('-')?;
    let ability = serde_json::from_value::<ComponentAbility>(Value::String(
        ability_name.to_string(),
    ))
    .ok()?;
    Some((producer_id, ability))
}

/// Python `_source_key_matches_producer` (manager.py:162-163).
fn source_key_matches_producer(source_key: &str, producer_id: &str) -> bool {
    split_source_key(source_key)
        .map(|(key_producer_id, _)| key_producer_id == producer_id)
        .unwrap_or(false)
}

/// Python `_build_reverse_graph` (manager.py:175-190) — consumer id → the
/// producers feeding it, in declared edge order. Consumers iterate sorted
/// (`BTreeMap`; module docs).
fn build_reverse_graph(
    stream_edges: &IndexMap<String, Vec<String>>,
) -> BTreeMap<String, Vec<String>> {
    let mut reverse_graph = BTreeMap::new();
    for (source, targets) in stream_edges {
        for target in targets {
            reverse_graph
                .entry(target.clone())
                .or_insert_with(Vec::new)
                .push(source.clone());
        }
    }
    reverse_graph
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::stream_actor::DoneCallback;
    use crate::graph::stream_actor::StreamConsumer;
    use crate::session::internal::WorkflowSession;
    use crate::session::state_traits::InMemoryState;
    use futures::StreamExt;
    use std::time::Duration;
    use tokio::sync::Notify;

    // ---- Test doubles ----

    /// The minimal [`StreamTopology`] — plain fields.
    struct Topo {
        edges: IndexMap<String, Vec<String>>,
        abilities: HashMap<String, Vec<ComponentAbility>>,
        groups: IndexMap<String, Vec<Vec<String>>>,
    }

    impl Topo {
        fn new() -> Self {
            Self {
                edges: IndexMap::new(),
                abilities: HashMap::new(),
                groups: IndexMap::new(),
            }
        }
    }

    impl StreamTopology for Topo {
        fn stream_edges(&self) -> &IndexMap<String, Vec<String>> {
            &self.edges
        }
        fn node_abilities(&self, node_id: &str) -> Option<&[ComponentAbility]> {
            self.abilities.get(node_id).map(Vec::as_slice)
        }
        fn stream_source_groups(&self) -> &IndexMap<String, Vec<Vec<String>>> {
            &self.groups
        }
    }

    /// A consumer that starts (fires the readiness event) then pends — the
    /// actor task stays alive so later frames route (base.rs's StubBehavior).
    struct PendConsumer;

    #[async_trait]
    impl StreamConsumer for PendConsumer {
        async fn stream_call(
            &self,
            event: Arc<Notify>,
            _done_callback: DoneCallback,
        ) -> Result<(), BaseError> {
            event.notify_one();
            std::future::pending::<()>().await;
            Ok(())
        }
        fn should_handle_message(&self) -> bool {
            true
        }
        fn is_done(&self) -> bool {
            true
        }
    }

    async fn drained(input: InputValue) -> Vec<Value> {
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

    /// A workflow session with an empty state — the manager's config/state
    /// surface (config env defaults −1 = no generator timeout).
    fn make_session() -> Arc<WorkflowSession> {
        let state = Arc::new(InMemoryState::create_empty());
        Arc::new(WorkflowSession::new(
            Some("test_wf"),
            None,
            None,
            Some(state),
            None,
        ))
    }

    /// Build a manager over a `PendConsumer` graph (helper for the routing
    /// tests).
    fn manager_with(topo: &Topo) -> (Arc<StreamActorManager>, Arc<WorkflowSession>) {
        let session = make_session();
        let mut graph = StreamGraph::new();
        let consumers: Vec<&String> = topo.edges.values().flatten().collect();
        for consumer_id in consumers {
            graph.add_stream_consumer(Arc::new(PendConsumer), consumer_id);
        }
        let base: Arc<dyn BaseSession> = session.clone();
        let manager = StreamActorManager::new(topo, &graph, false, &base).expect("manager");
        (Arc::new(manager), session)
    }

    fn topo_p_to_c() -> Topo {
        let mut topo = Topo::new();
        topo.edges.insert("p".to_string(), vec!["c".to_string()]);
        topo.abilities.insert(
            "p".to_string(),
            vec![ComponentAbility::Stream, ComponentAbility::Invoke],
        );
        topo.abilities
            .insert("c".to_string(), vec![ComponentAbility::Collect]);
        topo
    }

    // ---- construction (manager.py:27-63) ----

    #[tokio::test]
    async fn construction_builds_reverse_graph_and_source_keys() {
        let mut topo = Topo::new();
        topo.edges.insert("p1".to_string(), vec!["c1".to_string(), "c2".to_string()]);
        topo.edges.insert("p2".to_string(), vec!["c1".to_string()]);
        topo.abilities.insert(
            "p1".to_string(),
            vec![ComponentAbility::Invoke, ComponentAbility::Stream],
        );
        topo.abilities
            .insert("p2".to_string(), vec![ComponentAbility::Transform]);
        topo.abilities.insert(
            "c1".to_string(),
            vec![ComponentAbility::Collect, ComponentAbility::Transform],
        );
        topo.abilities
            .insert("c2".to_string(), vec![ComponentAbility::Collect]);

        let (manager, _session) = manager_with(&topo);

        // Reverse graph (declared edge order inside each list).
        assert_eq!(
            manager.consumer_dict,
            BTreeMap::from([
                ("c1".to_string(), vec!["p1".to_string(), "p2".to_string()]),
                ("c2".to_string(), vec!["p1".to_string()]),
            ])
        );
        // Stream-out abilities per producer (INVOKE filtered out).
        assert_eq!(
            manager.producer_abilities.get("p1").unwrap(),
            &HashSet::from([ComponentAbility::Stream])
        );
        assert_eq!(
            manager.producer_abilities.get("p2").unwrap(),
            &HashSet::from([ComponentAbility::Transform])
        );
        // One actor per consumer.
        assert_eq!(manager.streams.len(), 2);
        assert!(manager.streams.contains_key("c1"));
        assert!(manager.streams.contains_key("c2"));
        // Default source groups: one singleton group per sorted source key.
        assert_eq!(
            manager.stream_source_groups.get("c1").unwrap(),
            &vec![
                HashSet::from(["p1-stream".to_string()]),
                HashSet::from(["p2-transform".to_string()])
            ]
        );
        assert_eq!(
            manager.stream_source_groups.get("c2").unwrap(),
            &vec![HashSet::from(["p1-stream".to_string()])]
        );
    }

    #[tokio::test]
    async fn construction_declared_groups_replace_default() {
        let mut topo = topo_p_to_c();
        topo.groups.insert(
            "c".to_string(),
            vec![vec!["p-stream".to_string(), "q-transform".to_string()]],
        );
        let (manager, _session) = manager_with(&topo);
        assert_eq!(
            manager.stream_source_groups.get("c").unwrap(),
            &vec![HashSet::from([
                "p-stream".to_string(),
                "q-transform".to_string()
            ])]
        );
    }

    #[tokio::test]
    async fn construction_empty_declared_groups_fall_back_to_default() {
        // Python `if not source_groups` — an empty list is falsy.
        let mut topo = topo_p_to_c();
        topo.groups.insert("c".to_string(), Vec::new());
        let (manager, _session) = manager_with(&topo);
        assert_eq!(
            manager.stream_source_groups.get("c").unwrap(),
            &vec![HashSet::from(["p-stream".to_string()])]
        );
    }

    #[tokio::test]
    async fn construction_missing_graph_consumer_errors() {
        // Edges name "c" as a consumer, but the StreamGraph registers someone
        // else entirely.
        let topo = topo_p_to_c();
        let session = make_session();
        let mut graph = StreamGraph::new();
        graph.add_stream_consumer(Arc::new(PendConsumer), "someone_else");
        let base: Arc<dyn BaseSession> = session.clone();
        let err = match StreamActorManager::new(&topo, &graph, false, &base) {
            Ok(_) => panic!("expected the missing-consumer construction error"),
            Err(e) => e,
        };
        assert_eq!(err.status(), StatusCode::GraphStreamActorExecutionError);
        assert!(
            err.message().contains("stream consumer [c] is not registered"),
            "{err}"
        );
    }

    #[tokio::test]
    async fn construction_missing_node_abilities_errors() {
        let mut topo = topo_p_to_c();
        topo.abilities.remove("p");
        let session = make_session();
        let mut graph = StreamGraph::new();
        graph.add_stream_consumer(Arc::new(PendConsumer), "c");
        let base: Arc<dyn BaseSession> = session.clone();
        let err = match StreamActorManager::new(&topo, &graph, false, &base) {
            Ok(_) => panic!("expected the missing-abilities construction error"),
            Err(e) => e,
        };
        assert_eq!(err.status(), StatusCode::GraphStreamActorExecutionError);
        assert!(
            err.message().contains("no component config for stream node [p]"),
            "{err}"
        );
    }

    // ---- produce / end_message (manager.py:106-123) ----

    #[tokio::test]
    async fn produce_routes_chunks_and_end_to_consumer_streams() {
        let topo = topo_p_to_c();
        let (manager, _session) = manager_with(&topo);

        // Park the generator before the first frame (the real flow parks
        // inside `stream_call`'s pre_stream, which fires the readiness event
        // only after registering).
        let schema = json!({"text": "${p.text}"});
        let input = manager
            .consume("c", ComponentAbility::Collect, Some(&schema), None)
            .await
            .expect("consume");
        let InputValue::Map(mut map) = input else {
            panic!("expected a map");
        };
        let text = map.remove("text").expect("text stream");

        manager
            .produce("p", json!({"text": "hi"}), ComponentAbility::Stream, true)
            .await
            .expect("produce");
        manager
            .end_message("p", ComponentAbility::Stream)
            .await
            .expect("end message");

        assert_eq!(drained(text).await, vec![json!("hi")]);
        // `produce` marks the ability active before sending (Python 108).
        assert_eq!(
            manager
                .active_producer_ids
                .lock()
                .expect("lock")
                .get("p")
                .unwrap(),
            &HashSet::from([ComponentAbility::Stream])
        );
    }

    #[tokio::test]
    async fn produce_without_consumers_marks_active_and_discards() {
        let mut topo = Topo::new();
        topo.edges.insert("lonely".to_string(), Vec::new());
        topo.abilities
            .insert("lonely".to_string(), vec![ComponentAbility::Stream]);
        // No consumer → no actor needed; construction iterates the (empty)
        // reverse graph.
        let session = make_session();
        let graph = StreamGraph::new();
        let base: Arc<dyn BaseSession> = session.clone();
        let manager = StreamActorManager::new(&topo, &graph, false, &base).expect("manager");

        manager
            .produce("lonely", json!({"a": 1}), ComponentAbility::Stream, true)
            .await
            .expect("discard path is Ok");
        assert_eq!(
            manager
                .active_producer_ids
                .lock()
                .expect("lock")
                .get("lonely")
                .unwrap(),
            &HashSet::from([ComponentAbility::Stream])
        );
    }

    // ---- consume compensation (manager.py:126-139) ----

    #[tokio::test]
    async fn consume_replays_end_for_finished_inactive_producers() {
        let mut topo = Topo::new();
        topo.edges.insert("p1".to_string(), vec!["c".to_string()]);
        topo.edges.insert("p2".to_string(), vec!["c".to_string()]);
        topo.abilities.insert(
            "p1".to_string(),
            vec![ComponentAbility::Stream],
        );
        topo.abilities.insert(
            "p2".to_string(),
            vec![ComponentAbility::Stream, ComponentAbility::Transform],
        );
        topo.abilities
            .insert("c".to_string(), vec![ComponentAbility::Collect]);
        let (manager, _session) = manager_with(&topo);

        // p2 finished without ever producing (no active abilities).
        manager.mark_producer_done("p2");
        let schema = json!({"a": "${p1.a}", "b": "${p2.b}"});
        manager
            .consume("c", ComponentAbility::Collect, Some(&schema), None)
            .await
            .expect("consume");

        // Every one of p2's abilities got an end message replayed and marked
        // active (the frame itself is discarded — the actor never started,
        // matching Python's `first_frame=False` discard).
        assert_eq!(
            manager
                .active_producer_ids
                .lock()
                .expect("lock")
                .get("p2")
                .unwrap(),
            &HashSet::from([ComponentAbility::Stream, ComponentAbility::Transform])
        );
        // p1 is not finished → untouched.
        assert!(!manager
            .active_producer_ids
            .lock()
            .expect("lock")
            .contains_key("p1"));
    }

    #[tokio::test]
    async fn consume_skips_compensation_for_active_producers() {
        let mut topo = Topo::new();
        topo.edges.insert("p1".to_string(), vec!["c".to_string()]);
        topo.edges.insert("p2".to_string(), vec!["c".to_string()]);
        topo.abilities
            .insert("p1".to_string(), vec![ComponentAbility::Stream]);
        topo.abilities.insert(
            "p2".to_string(),
            vec![ComponentAbility::Stream, ComponentAbility::Transform],
        );
        topo.abilities
            .insert("c".to_string(), vec![ComponentAbility::Collect]);
        let (manager, _session) = manager_with(&topo);

        manager.mark_producer_done("p2");
        // p2 already streamed with STREAM — active → no replay (TRANSFORM
        // stays unmarked).
        manager.active_produce_ability("p2", ComponentAbility::Stream);
        let schema = json!({"a": "${p1.a}"});
        manager
            .consume("c", ComponentAbility::Collect, Some(&schema), None)
            .await
            .expect("consume");
        assert_eq!(
            manager
                .active_producer_ids
                .lock()
                .expect("lock")
                .get("p2")
                .unwrap(),
            &HashSet::from([ComponentAbility::Stream])
        );
    }

    // ---- mark_producer_done (manager.py:76-80) ----

    #[tokio::test]
    async fn mark_producer_done_appends_once_to_workflow_state() {
        let topo = topo_p_to_c();
        let (manager, session) = manager_with(&topo);
        manager.mark_producer_done("p");
        manager.mark_producer_done("p");
        manager.mark_producer_done("other");
        let finished = session
            .state()
            .get_workflow(&Value::String(FINISHED_STREAM_NODES_KEY.to_string()));
        assert_eq!(finished, Some(json!(["p", "other"])));
    }

    // ---- should_sanitize_stream_source (manager.py:82-104) ----

    #[tokio::test]
    async fn should_sanitize_no_matched_group_is_true() {
        let mut topo = Topo::new();
        topo.edges.insert("p1".to_string(), vec!["c".to_string()]);
        topo.abilities
            .insert("p1".to_string(), vec![ComponentAbility::Stream]);
        topo.abilities
            .insert("c".to_string(), vec![ComponentAbility::Collect]);
        let (manager, _session) = manager_with(&topo);
        // Unknown consumer → no groups → sanitize.
        assert!(manager.should_sanitize_stream_source("unknown", "p1"));
        // Producer outside every group → no matched group → sanitize.
        assert!(manager.should_sanitize_stream_source("c", "someone_else"));
    }

    #[tokio::test]
    async fn should_sanitize_single_source_group_stays_open() {
        let mut topo = Topo::new();
        topo.edges.insert("p1".to_string(), vec!["c".to_string()]);
        topo.abilities
            .insert("p1".to_string(), vec![ComponentAbility::Stream]);
        topo.abilities
            .insert("c".to_string(), vec![ComponentAbility::Collect]);
        let (manager, _session) = manager_with(&topo);
        // Default singleton group is an AND dependency — may just be late.
        assert!(!manager.should_sanitize_stream_source("c", "p1"));
    }

    #[tokio::test]
    async fn should_sanitize_or_group_follows_active_alternative() {
        let mut topo = Topo::new();
        topo.edges.insert("p1".to_string(), vec!["c".to_string()]);
        topo.edges.insert("p2".to_string(), vec!["c".to_string()]);
        topo.abilities
            .insert("p1".to_string(), vec![ComponentAbility::Stream]);
        topo.abilities
            .insert("p2".to_string(), vec![ComponentAbility::Transform]);
        topo.abilities
            .insert("c".to_string(), vec![ComponentAbility::Collect]);
        // One OR-group over p1's STREAM source and p2's TRANSFORM source.
        topo.groups.insert(
            "c".to_string(),
            vec![vec!["p1-stream".to_string(), "p2-transform".to_string()]],
        );
        let (manager, _session) = manager_with(&topo);

        // No alternative active yet → keep the source open.
        assert!(!manager.should_sanitize_stream_source("c", "p1"));
        // p2 active with an ability the group does not reference → still open.
        manager.active_produce_ability("p2", ComponentAbility::Stream);
        assert!(!manager.should_sanitize_stream_source("c", "p1"));
        // p2 streams with the group's ability → p1's source is replaceable.
        manager.active_produce_ability("p2", ComponentAbility::Transform);
        assert!(manager.should_sanitize_stream_source("c", "p1"));
    }

    // ---- sub_workflow_stream (manager.py:66-70) ----

    #[tokio::test]
    async fn sub_workflow_stream_requires_sub_graph() {
        let topo = topo_p_to_c();
        let (manager, _session) = manager_with(&topo);
        let err = match manager.sub_workflow_stream() {
            Ok(_) => panic!("expected the non-sub-graph error"),
            Err(e) => e,
        };
        assert_eq!(err.status(), StatusCode::GraphStreamActorExecutionError);
        assert!(err.message().contains("only sub graph"), "{err}");
    }

    #[tokio::test]
    async fn sub_workflow_stream_shares_the_channel_with_its_receiver() {
        let topo = topo_p_to_c();
        let session = make_session();
        let mut graph = StreamGraph::new();
        graph.add_stream_consumer(Arc::new(PendConsumer), "c");
        let base: Arc<dyn BaseSession> = session.clone();
        let manager =
            StreamActorManager::new(&topo, &graph, true, &base).expect("sub-graph manager");

        let queue = manager.sub_workflow_stream().expect("sub graph queue");
        let mut receiver = manager
            .take_sub_workflow_stream_receiver()
            .expect("receiver half");
        queue
            .send(crate::session::stream::OutputSchema::new(
                "test",
                0,
                json!({"chunk": 1}),
            ))
            .await
            .expect("send");
        let frame = tokio::time::timeout(Duration::from_secs(2), receiver.recv())
            .await
            .expect("recv")
            .expect("frame");
        assert_eq!(frame.payload, json!({"chunk": 1}));
        // The receiver is taken — a second take is None.
        assert!(manager.take_sub_workflow_stream_receiver().is_none());
    }

    // ---- helpers (manager.py:154-190) ----

    #[test]
    fn split_source_key_parses_and_rejects() {
        assert_eq!(
            split_source_key("p-stream"),
            Some(("p", ComponentAbility::Stream))
        );
        assert_eq!(
            split_source_key("n-1-transform"),
            Some(("n-1", ComponentAbility::Transform))
        );
        // Dashless key (rsplit gives no pair) and unknown ability (Python
        // ValueError → None, module docs).
        assert_eq!(split_source_key("nodash"), None);
        assert_eq!(split_source_key("p-unknown"), None);
    }

    #[test]
    fn shutdown_outside_runtime_warns_without_panicking() {
        let topo = topo_p_to_c();
        // Construction never spawns; a plain #[test] has no runtime.
        let (manager, _session) = manager_with(&topo);
        // No runtime on this thread — the warn path, not a panic.
        manager.shutdown();
    }
}
