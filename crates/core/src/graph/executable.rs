//! Executable surface: the graph layer's component contract.
//!
//! Ported from Python `openjiuwen.core.graph.{executable, base, atomic_node}`
//! (v0.1.19):
//!
//! | Python | Rust | Note |
//! |---|---|---|
//! | `executable.py:13` `Executable[Input, Output]` | [`Executable`] | non-generic: payloads are `serde_json::Value` — Python's `GeneralExecutor = Executable[dict, dict]` shape baked in |
//! | `executable.py:14-48` four `on_*` defaults raising `NotImplementedError` | same defaults returning `Err` | raw-exception → `StatusCode::Error` (crate convention); class name via `std::any::type_name` (full path, not the bare Python class name) |
//! | `executable.py:50-60` `skip_trace`/`graph_invoker`/`post_commit`/`component_type` | same defaults | |
//! | `base.py:12` `ExecutableGraph` | [`ExecutableGraph`] | `invoke` unwraps `INPUTS_KEY`/`CONFIG_KEY`; abstract `_invoke` keeps the Python name |
//! | `base.py:33` `Router` alias | [`Router`] | = `Arc<dyn Selector>` (the pregel abstraction, normalised to `Vec<String>`) |
//! | `base.py:39` `Graph` ABC | [`crate::graph::base::Graph`] (C26) | initially left unported (superseded by [`crate::graph::pregel::builder::PregelBuilder`] (C09) and the C20 `PregelGraph`); pulled forward to `base.rs` when `workflow::components::ComponentComposable::add_component` needed the construction seam |
//! | `atomic_node.py:25/38` `AtomicNode` / `AsyncAtomicNode` | [`AtomicNode`] / [`AsyncAtomicNode`] | kwargs → typed `session` + `&Map` payload (see trait docs) |
//! | design §2.2 `GraphNodeState` | — **not ported** | Python v0.1.19 has no such type; design line "GraphNodeState.merge()" is marked Java-only dead code |
//!
//! # `InputValue` (pulled forward from C17)
//!
//! Python passes an `AsyncGenerator` **or** a plain dict into `on_collect` /
//! `on_transform` (vertex sanitisation can replace the stream with a dict).
//! Rust makes the shape explicit: [`InputValue`]. The design sketch listed it
//! under C17, but the [`Executable`] signatures need it from day one; C17
//! added the [`InputValue::Map`]/[`InputValue::Array`] variants for the
//! stream input map (mixed generator/constant leaves, the enum's own docs).
//!
//! # Divergences (documented)
//!
//! - **C15 revision of the C14 signatures**: every fallible method returns
//!   `Result<_, GraphError>` (not `BaseError`). Python's `on_*` bodies raise
//!   anything — `BaseError` subclasses *and* `GraphInterrupt` (components
//!   call the interaction layer, which raises it for human-in-the-loop) — and a
//!   plain `BaseError` return type cannot *name* the interrupt.
//!   `GraphError::Execution(BaseError)` is the ordinary-error path
//!   (`From<BaseError>` keeps `?` working); `GraphError::Interrupt` is the
//!   interrupt path (matches the design's own retry sketch §5.5, which matches
//!   on `GraphError::Interrupt`). The `ComponentExecutable` ability methods
//!   still return `Result<_, BaseError>` (the C14 signature), so an interrupt
//!   reaching one of those **rides the error's source** and `From<BaseError>`
//!   lifts it back out — see `graph::error`'s `InterruptCause`.
//! - `ExecutableGraph.stream`/`collect`/`transform` are `pass` bodies in
//!   Python (silent `None`). Not ported as silent no-ops — the inherited
//!   [`Executable`] defaults surface a loud not-implemented error instead.
//!   (`interrupt`'s `pass` **is** a representable no-op and stays one.)
//! - `atomic_node._validate_session_and_state`: the `session is None` check is
//!   kept verbatim; the two `isinstance` checks are subsumed by static typing
//!   (`&Arc<dyn BaseSession>` is always a `BaseSession`), and "state is not
//!   CommitState" maps to `State::commit_cmp`'s default no-op — the same
//!   silent-skip the crate's session layer already chose for the identical
//!   Java `instanceof` gate.
//! - `set_mix` / `set_data_source_count` take `&self` (not the design sketch's
//!   `&mut self`): the engine holds `Arc<dyn Executable>`, so impls that need
//!   the flag use interior mutability. Called once at vertex init.
//! - `ExecutableGraph::invoke` on a non-object `inputs`: Python's `.get` on a
//!   non-dict raises `AttributeError`; Rust reads `None` from `as_object()`.

use std::pin::Pin;
use std::sync::Arc;

use async_trait::async_trait;
use futures::Stream;
use indexmap::IndexMap;
use serde_json::{Map, Value};

use crate::common::constants::{CONFIG_KEY, INPUTS_KEY};
use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::graph::error::GraphError;
use crate::graph::pregel::router::Selector;
use crate::session::internal::BaseSession;

// ---- GraphStream / InputValue ----

/// Graph/workflow's boxed async stream (design §1.2): same shape as
/// `operator::operator_stream::BoxStream`, its own name for the narrower
/// graph-domain semantics.
pub type GraphStream<T> = Pin<Box<dyn Stream<Item = Result<T, BaseError>> + Send>>;

/// The input of `on_collect` / `on_transform`: a streaming source, or a plain
/// value after End-node sanitisation replaced the stream (Python: an
/// `AsyncGenerator` or a `dict`, told apart by `isinstance`). No `Debug`:
/// the stream variant holds a boxed stream.
///
/// Python's `on_collect`/`on_transform` actually receive the stream input
/// *map* `StreamProcessor.generator` builds (`base.py:248-264`): the stream
/// schema's nested shape with a parked `AsyncGenerator` at each `${ref}` leaf
/// and constants elsewhere — a nested structure whose leaves are "stream or
/// value". [`InputValue`] expresses exactly that: the [`InputValue::Map`] /
/// [`InputValue::Array`] variants carry the nested shape and every leaf is
/// itself an `InputValue` (a leaf that is neither map nor array).
pub enum InputValue {
    /// A plain (sanitised) payload — Python passed a `dict` / constant.
    Value(Value),
    /// A streaming source — Python passed an `AsyncIterator`/`AsyncGenerator`.
    Stream(GraphStream<Value>),
    /// A nested object leaf — Python's `rebuild_dict` dict with
    /// generator-or-constant values. `IndexMap` (not `serde_json::Map`): the
    /// json map's iterators are hard-wired to `Value` leaves. Insertion-ordered
    /// because Python's dict is — the schema's key order is observable (a
    /// streaming `End` emits one frame per leaf, in declaration order).
    Map(IndexMap<String, InputValue>),
    /// A nested array leaf.
    Array(Vec<InputValue>),
}

// ---- Executable (executable.py) ----

/// A graph component (Python `Executable`, `executable.py:13`).
///
/// The four `on_*` methods default to a not-implemented error so a component
/// can implement only the abilities it declares (Python raises
/// `NotImplementedError` from the same defaults). The probe methods replace
/// Python's `hasattr`/`getattr` capability detection (design §5.4).
#[async_trait]
pub trait Executable: Send + Sync {
    /// Batch in, batch out (Python `on_invoke`, "inference logic").
    async fn on_invoke(
        &self,
        _inputs: Value,
        _session: Arc<dyn BaseSession>,
        _ctx: Option<&Value>,
    ) -> Result<Value, GraphError> {
        Err(not_implemented::<Self>(
            "on_invoke",
            "inference",
            "async fn on_invoke(&self, inputs: Value, session: Arc<dyn BaseSession>, ctx: Option<&Value>) -> Result<Value, GraphError>",
        ))
    }

    /// Batch in, stream out (Python `on_stream`, "streaming logic").
    async fn on_stream(
        &self,
        _inputs: Value,
        _session: Arc<dyn BaseSession>,
        _ctx: Option<&Value>,
    ) -> Result<GraphStream<Value>, GraphError> {
        Err(not_implemented::<Self>(
            "on_stream",
            "streaming",
            "async fn on_stream(&self, inputs: Value, session: Arc<dyn BaseSession>, ctx: Option<&Value>) -> Result<GraphStream<Value>, GraphError>",
        ))
    }

    /// Stream in, batch out (Python `on_collect`, "collection logic").
    async fn on_collect(
        &self,
        _inputs: InputValue,
        _session: Arc<dyn BaseSession>,
        _ctx: Option<&Value>,
    ) -> Result<Value, GraphError> {
        Err(not_implemented::<Self>(
            "on_collect",
            "collection",
            "async fn on_collect(&self, inputs: InputValue, session: Arc<dyn BaseSession>, ctx: Option<&Value>) -> Result<Value, GraphError>",
        ))
    }

    /// Stream in, stream out (Python `on_transform`, "transformation logic").
    async fn on_transform(
        &self,
        _inputs: InputValue,
        _session: Arc<dyn BaseSession>,
        _ctx: Option<&Value>,
    ) -> Result<GraphStream<Value>, GraphError> {
        Err(not_implemented::<Self>(
            "on_transform",
            "transformation",
            "async fn on_transform(&self, inputs: InputValue, session: Arc<dyn BaseSession>, ctx: Option<&Value>) -> Result<GraphStream<Value>, GraphError>",
        ))
    }

    /// Python `skip_trace` (`executable.py:50`).
    fn skip_trace(&self) -> bool {
        false
    }

    /// Python `graph_invoker` (`executable.py:53`) — true for subgraph
    /// invokers (the vertex wraps inputs into `{INPUTS_KEY, CONFIG_KEY}`).
    fn graph_invoker(&self) -> bool {
        false
    }

    /// Python `post_commit` (`executable.py:56`) — whether `atomic_invoke`
    /// (state commit) drives this executable.
    fn post_commit(&self) -> bool {
        true
    }

    /// Python `component_type` (`executable.py:59`).
    fn component_type(&self) -> &str {
        ""
    }

    /// Python `type(executable).__name__` (vertex.py:88 — the node type the
    /// `NodeSession` records for trace metadata). Rust holds `dyn Executable`
    /// so the concrete name cannot be read reflectively; overriding impls
    /// return their class name (default `""`).
    fn class_name(&self) -> &str {
        ""
    }

    // ---- capability probes (design §5.4; Python hasattr/getattr) ----

    /// Python `hasattr(executable, "set_mix")` + call (vertex.py:109) —
    /// switch the End component into mixed-stream mode. `&self` because the
    /// engine holds a shared `Arc<dyn Executable>`; overriding impls keep the
    /// flag in interior mutability.
    fn set_mix(&self) {}

    /// Python `hasattr(executable, "get_stream_output")` (vertex.py:625).
    fn stream_output(&self) -> Option<Value> {
        None
    }

    /// Python `getattr(executable, '_template', None)` (vertex.py:447) — the
    /// template's data-source count, if this executable is template-driven.
    fn template_data_source_count(&self) -> Option<usize> {
        None
    }

    /// Companion setter for [`Executable::template_data_source_count`].
    fn set_data_source_count(&self, _n: usize) {}
}

/// The shared tail of the four Python not-implemented messages
/// (`executable.py:14-48`), with the class name spelled by
/// `std::any::type_name` (full path — Rust has no bare class name) and the
/// required-implementation line adapted to the Rust signature.
fn not_implemented<T: ?Sized>(method: &str, what: &str, rust_sig: &str) -> GraphError {
    GraphError::Execution(build_error(
        StatusCode::Error,
        format!(
            "Component '{}' does not implement the {method} method. \
             Please override this method in the subclass to provide {what} logic. \
             Required implementation: {rust_sig}",
            std::any::type_name::<T>(),
        ),
    ))
}

// ---- Router (base.py:33) ----

/// Python `Router` — a callable producing one or many next node ids. The Rust
/// equivalent is the pregel [`Selector`] trait (async, normalised to
/// `Vec<String>`); the alias keeps the upstream name for graph-layer call
/// sites (C20 `PregelGraph::add_conditional_edges`).
pub type Router = Arc<dyn Selector>;

// ---- ExecutableGraph (base.py:12) ----

/// A compiled, runnable graph (Python `ExecutableGraph`, `base.py:12`).
///
/// `invoke` is the public entry: it unwraps `INPUTS_KEY`/`CONFIG_KEY` from the
/// payload envelope and delegates to [`ExecutableGraph::_invoke`] (the
/// abstract engine entry — `CompiledGraph` implements it in the graph-root
/// phase). Python's `pass` bodies for `stream`/`collect`/`transform` are not
/// ported (see module docs); `interrupt`'s no-op is.
#[async_trait]
pub trait ExecutableGraph: Executable {
    /// Python `invoke` (base.py:13).
    ///
    /// Python's `inputs.get(KEY)` conflates an absent key with a null value
    /// (the main-workflow envelope sends `CONFIG_KEY: None` explicitly,
    /// workflow.py:527), so a JSON `null` normalizes to `None` here too
    /// (C22 fix — the first consumer, `CompiledGraph`, hit the difference).
    async fn invoke(
        &self,
        inputs: Value,
        session: Arc<dyn BaseSession>,
    ) -> Result<Value, GraphError> {
        let envelope = |key: &str| {
            inputs
                .as_object()
                .and_then(|m| m.get(key))
                .and_then(|v| if v.is_null() { None } else { Some(v.clone()) })
        };
        self._invoke(envelope(INPUTS_KEY), session, envelope(CONFIG_KEY))
            .await
    }

    /// Python abstract `_invoke` (base.py:29) — keeps the upstream name.
    async fn _invoke(
        &self,
        inputs: Option<Value>,
        session: Arc<dyn BaseSession>,
        config: Option<Value>,
    ) -> Result<Value, GraphError>;

    /// Python `interrupt` (base.py:25) — no-op hook.
    async fn interrupt(&self, _message: Value) {}
}

// ---- AtomicNode / AsyncAtomicNode (atomic_node.py) ----

/// Python `_validate_session_and_state` (atomic_node.py:13) — the
/// session-presence half. The isinstance halves are subsumed by static typing
/// (module docs).
fn validate_session(
    session: Option<Arc<dyn BaseSession>>,
) -> Result<Arc<dyn BaseSession>, GraphError> {
    session.ok_or_else(|| {
        GraphError::Execution(build_error(
            StatusCode::GraphStateCommitError,
            "session is None",
        ))
    })
}

/// Sync atomic node (Python `AtomicNode`, `atomic_node.py:25`): validate the
/// session, run the impl, then commit the component state
/// (`session.state().commit_cmp()`).
///
/// Python's `**kwargs` becomes a typed `session` plus a `&Map` payload (the
/// impl reads whatever extras it needs — `loop_stage`/`loop_times`/`config`).
pub trait AtomicNode: Send + Sync {
    fn atomic_invoke(
        &self,
        session: Option<Arc<dyn BaseSession>>,
        kwargs: &Map<String, Value>,
    ) -> Result<Value, GraphError> {
        let session = validate_session(session)?;
        let result = self.atomic_invoke_impl(session.clone(), kwargs)?;
        session.state().commit_cmp();
        Ok(result)
    }

    /// Python abstract `_atomic_invoke` (atomic_node.py:33).
    fn atomic_invoke_impl(
        &self,
        session: Arc<dyn BaseSession>,
        kwargs: &Map<String, Value>,
    ) -> Result<Value, GraphError>;
}

/// Async atomic node (Python `AsyncAtomicNode`, `atomic_node.py:38`) —
/// [`Vertex`](crate::graph::vertex) implements this (C15).
#[async_trait]
pub trait AsyncAtomicNode: Send + Sync {
    async fn atomic_invoke(
        &self,
        session: Option<Arc<dyn BaseSession>>,
        kwargs: &Map<String, Value>,
    ) -> Result<Value, GraphError> {
        let session = validate_session(session)?;
        let result = self.atomic_invoke_impl(session.clone(), kwargs).await?;
        session.state().commit_cmp();
        Ok(result)
    }

    /// Python abstract `_atomic_invoke` (atomic_node.py:46).
    async fn atomic_invoke_impl(
        &self,
        session: Arc<dyn BaseSession>,
        kwargs: &Map<String, Value>,
    ) -> Result<Value, GraphError>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::pregel::router::FnSelector;
    use crate::session::callback::CallbackManager;
    use crate::session::config::Config;
    use crate::session::state_traits::{ReadableState, RecoverableState, State};
    use serde_json::json;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Mutex;

    // ---- mocks ----

    /// `State` impl that records `commit_cmp` calls (proves the atomic-node
    /// wrapper commits after the impl body).
    struct RecordingState {
        commits: AtomicUsize,
        events: Mutex<Vec<&'static str>>,
    }

    impl RecordingState {
        fn new() -> Arc<Self> {
            Arc::new(Self {
                commits: AtomicUsize::new(0),
                events: Mutex::new(Vec::new()),
            })
        }
    }

    impl ReadableState for RecordingState {
        fn get(&self, _key: &Value) -> Option<Value> {
            None
        }
        fn get_by_prefix(&self, _key: &Value, _nested_prefix: &str) -> Option<Value> {
            None
        }
    }

    impl RecoverableState for RecordingState {
        fn get_state(&self) -> Map<String, Value> {
            Map::new()
        }
        fn set_state(&self, _state: Map<String, Value>) {}
    }

    impl State for RecordingState {
        fn get_global(&self, _key: &Value) -> Option<Value> {
            None
        }
        fn update_global(&self, _data: Map<String, Value>) {}
        fn update_trace(&self, _span: Value) {}
        fn update(&self, _data: Map<String, Value>) -> Result<(), BaseError> {
            Ok(())
        }
        fn get(&self, _key: &Value) -> Option<Value> {
            None
        }
        fn dump(&self) -> Map<String, Value> {
            Map::new()
        }
        fn commit_cmp(&self) {
            self.commits.fetch_add(1, Ordering::SeqCst);
            self.events.lock().expect("lock").push("commit_cmp");
        }
    }

    /// Minimal `BaseSession` over the recording state (same shape as the
    /// interaction.rs test mocks).
    struct MockSession {
        session_id: String,
        workflow_id: String,
        agent_id: String,
        config: Config,
        state: Arc<RecordingState>,
        callback_manager: CallbackManager,
    }

    impl MockSession {
        fn new(state: Arc<RecordingState>) -> Self {
            Self {
                session_id: "s1".to_string(),
                workflow_id: "wf1".to_string(),
                agent_id: "s1".to_string(),
                config: Config::new(),
                state,
                callback_manager: CallbackManager::new(),
            }
        }
        fn arc(self) -> Arc<dyn BaseSession> {
            Arc::new(self) as Arc<dyn BaseSession>
        }
    }

    use crate::store::checkpoint::{CheckpointSession, SharedCheckpointer};

    impl CheckpointSession for MockSession {
        fn session_id(&self) -> &str {
            &self.session_id
        }
        fn state_map(&self) -> Map<String, Value> {
            self.state.get_state()
        }
        fn set_state_map(&self, _state: Map<String, Value>) {}
        fn update_state(&self, _data: Map<String, Value>) -> Result<(), BaseError> {
            Ok(())
        }
        fn force_delete_workflow_state(&self) -> bool {
            false
        }
        fn workflow_id(&self) -> &str {
            &self.workflow_id
        }
        fn agent_id(&self) -> &str {
            &self.agent_id
        }
    }

    impl BaseSession for MockSession {
        // manual upcast (rust 1.75: no trait upcasting coercion)
        fn as_checkpoint_session(&self) -> &dyn CheckpointSession {
            self
        }
        fn tracer(&self) -> Option<&Tracer> {
            None
        }
        fn stream_writer_manager(&self) -> Option<&StreamWriterManager> {
            None
        }
        fn callback_manager(&self) -> &CallbackManager {
            &self.callback_manager
        }
        fn checkpointer(&self) -> Option<&SharedCheckpointer> {
            None
        }
        fn config(&self) -> &Config {
            &self.config
        }
        fn state(&self) -> &dyn State {
            self.state.as_ref()
        }
        fn shared_state(&self) -> Arc<dyn State> {
            self.state.clone()
        }
    }

    use crate::session::stream_emitter::StreamWriterManager;
    use crate::session::tracer::tracer::Tracer;

    // ---- Executable defaults (executable.py:14-60) ----

    /// Implements nothing — every default must hold (Python's reason for the
    /// defaults: partial implementors exist).
    struct Bare;

    #[async_trait]
    impl Executable for Bare {}

    #[test]
    fn executable_probe_defaults_match_python() {
        let e: Arc<dyn Executable> = Arc::new(Bare);
        assert!(!e.skip_trace());
        assert!(!e.graph_invoker());
        assert!(e.post_commit());
        assert_eq!(e.component_type(), "");
        assert_eq!(e.stream_output(), None);
        assert_eq!(e.template_data_source_count(), None);
        // callable on a shared handle (the &self signature's whole point)
        e.set_mix();
        e.set_data_source_count(3);
    }

    #[tokio::test]
    async fn on_invoke_default_errors_like_python_not_implemented() {
        let e: Arc<dyn Executable> = Arc::new(Bare);
        let session = MockSession::new(RecordingState::new()).arc();
        let err = e
            .on_invoke(json!({}), session, None)
            .await
            .expect_err("default on_invoke errors");
        let GraphError::Execution(e) = &err else {
            panic!("expected an Execution error, got {err:?}")
        };
        assert_eq!(e.status(), StatusCode::Error);
        let msg = e.to_string();
        assert!(
            msg.contains("does not implement the on_invoke method"),
            "{msg}"
        );
        assert!(msg.contains("inference"), "{msg}");
        assert!(msg.contains("Bare"), "{msg}"); // component name via type_name
        assert!(msg.contains("Required implementation"), "{msg}");
    }

    #[tokio::test]
    async fn on_stream_default_errors_with_streaming_hint() {
        let e: Arc<dyn Executable> = Arc::new(Bare);
        let session = MockSession::new(RecordingState::new()).arc();
        let err = e
            .on_stream(json!({}), session, None)
            .await
            .map(|_| ()) // GraphStream is not Debug; expect_err needs a Debug Ok
            .expect_err("default on_stream errors");
        assert!(err.to_string().contains("on_stream"), "{err}");
    }

    #[tokio::test]
    async fn on_collect_and_on_transform_defaults_error() {
        let e: Arc<dyn Executable> = Arc::new(Bare);
        let session = MockSession::new(RecordingState::new()).arc();
        let err = e
            .on_collect(InputValue::Value(json!({})), session.clone(), None)
            .await
            .expect_err("default on_collect errors");
        assert!(err.to_string().contains("on_collect"), "{err}");
        let err = e
            .on_transform(InputValue::Value(json!({})), session, None)
            .await
            .map(|_| ()) // GraphStream is not Debug; expect_err needs a Debug Ok
            .expect_err("default on_transform errors");
        assert!(err.to_string().contains("on_transform"), "{err}");
    }

    // ---- ExecutableGraph (base.py:12-30) ----

    struct RecordingGraph {
        seen: Mutex<Vec<(Option<Value>, Option<Value>)>>,
    }

    #[async_trait]
    impl Executable for RecordingGraph {}

    #[async_trait]
    impl ExecutableGraph for RecordingGraph {
        async fn _invoke(
            &self,
            inputs: Option<Value>,
            _session: Arc<dyn BaseSession>,
            config: Option<Value>,
        ) -> Result<Value, GraphError> {
            self.seen.lock().expect("lock").push((inputs, config));
            Ok(json!({"ran": true}))
        }
    }

    #[tokio::test]
    async fn graph_invoke_unwraps_inputs_and_config_envelope() {
        let g = Arc::new(RecordingGraph {
            seen: Mutex::new(Vec::new()),
        });
        let session = MockSession::new(RecordingState::new()).arc();
        let out = g
            .invoke(
                json!({"inputs": {"q": "hi"}, "config": {"ns": "wf"}}),
                session,
            )
            .await
            .expect("invoke");
        assert_eq!(out, json!({"ran": true}));
        assert_eq!(
            g.seen.lock().expect("lock").as_slice(),
            [(Some(json!({"q": "hi"})), Some(json!({"ns": "wf"})))]
        );
    }

    #[tokio::test]
    async fn graph_invoke_missing_keys_pass_none() {
        let g = Arc::new(RecordingGraph {
            seen: Mutex::new(Vec::new()),
        });
        let session = MockSession::new(RecordingState::new()).arc();
        g.invoke(json!({}), session).await.expect("invoke");
        assert_eq!(g.seen.lock().expect("lock").as_slice(), [(None, None)]);
    }

    #[tokio::test]
    async fn graph_interrupt_is_a_noop_hook() {
        let g: Arc<dyn ExecutableGraph> = Arc::new(RecordingGraph {
            seen: Mutex::new(Vec::new()),
        });
        g.interrupt(json!({"resume": "value"})).await;
    }

    // ---- AtomicNode / AsyncAtomicNode (atomic_node.py) ----

    struct EchoNode {
        label: &'static str,
        state: Arc<RecordingState>,
    }

    impl EchoNode {
        /// Records that the impl body ran, so ordering vs commit is provable.
        fn record(&self) {
            self.state.events.lock().expect("lock").push(self.label);
        }
    }

    impl AtomicNode for EchoNode {
        fn atomic_invoke_impl(
            &self,
            _session: Arc<dyn BaseSession>,
            kwargs: &Map<String, Value>,
        ) -> Result<Value, GraphError> {
            self.record();
            Ok(Value::Object(kwargs.clone()))
        }
    }

    struct AsyncEchoNode {
        label: &'static str,
        state: Arc<RecordingState>,
    }

    #[async_trait]
    impl AsyncAtomicNode for AsyncEchoNode {
        async fn atomic_invoke_impl(
            &self,
            _session: Arc<dyn BaseSession>,
            kwargs: &Map<String, Value>,
        ) -> Result<Value, GraphError> {
            self.state.events.lock().expect("lock").push(self.label);
            Ok(Value::Object(kwargs.clone()))
        }
    }

    #[test]
    fn sync_atomic_node_validates_runs_then_commits() {
        let state = RecordingState::new();
        let node = EchoNode {
            label: "sync_impl",
            state: state.clone(),
        };
        let session = MockSession::new(state.clone()).arc();
        let mut kwargs = Map::new();
        kwargs.insert("loop_stage".to_string(), json!("before"));

        let out = node
            .atomic_invoke(Some(session), &kwargs)
            .expect("atomic_invoke");
        assert_eq!(out, json!({"loop_stage": "before"}));
        // impl ran, then exactly one commit, in that order
        assert_eq!(
            state.events.lock().expect("lock").as_slice(),
            ["sync_impl", "commit_cmp"]
        );
        assert_eq!(state.commits.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn async_atomic_node_validates_runs_then_commits() {
        let state = RecordingState::new();
        let node = AsyncEchoNode {
            label: "async_impl",
            state: state.clone(),
        };
        let session = MockSession::new(state.clone()).arc();

        let out = node
            .atomic_invoke(Some(session), &Map::new())
            .await
            .expect("atomic_invoke");
        assert_eq!(out, json!({}));
        assert_eq!(
            state.events.lock().expect("lock").as_slice(),
            ["async_impl", "commit_cmp"]
        );
    }

    #[test]
    fn sync_atomic_node_none_session_errors() {
        let node = EchoNode {
            label: "sync_impl",
            state: RecordingState::new(),
        };
        let err = node
            .atomic_invoke(None, &Map::new())
            .expect_err("None session errors");
        let GraphError::Execution(e) = &err else {
            panic!("expected an Execution error, got {err:?}")
        };
        assert_eq!(e.status(), StatusCode::GraphStateCommitError);
        assert!(err.to_string().contains("session is None"), "{err}");
    }

    #[tokio::test]
    async fn async_atomic_node_none_session_errors() {
        let node = AsyncEchoNode {
            label: "async_impl",
            state: RecordingState::new(),
        };
        let err = node
            .atomic_invoke(None, &Map::new())
            .await
            .expect_err("None session errors");
        let GraphError::Execution(e) = &err else {
            panic!("expected an Execution error, got {err:?}")
        };
        assert_eq!(e.status(), StatusCode::GraphStateCommitError);
        assert!(err.to_string().contains("session is None"), "{err}");
    }

    #[test]
    fn atomic_impl_error_propagates_without_commit() {
        struct Failing;
        impl AtomicNode for Failing {
            fn atomic_invoke_impl(
                &self,
                _session: Arc<dyn BaseSession>,
                _kwargs: &Map<String, Value>,
            ) -> Result<Value, GraphError> {
                Err(GraphError::Execution(build_error(
                    StatusCode::Error,
                    "boom",
                )))
            }
        }
        let state = RecordingState::new();
        let session = MockSession::new(state.clone()).arc();
        let err = Failing
            .atomic_invoke(Some(session), &Map::new())
            .expect_err("impl error propagates");
        assert!(err.to_string().contains("boom"));
        // no commit when the impl failed (Python: exception skips commit_cmp)
        assert_eq!(state.commits.load(Ordering::SeqCst), 0);
    }

    // ---- Router alias (base.py:33) ----

    #[tokio::test]
    async fn router_alias_selects_like_a_selector() {
        let router: Router = Arc::new(FnSelector(|| {
            vec!["next_a".to_string(), "next_b".to_string()]
        }));
        let picked = router.select().await.expect("select");
        assert_eq!(picked, vec!["next_a".to_string(), "next_b".to_string()]);
    }

    // ---- GraphStream / InputValue ----

    #[tokio::test]
    async fn graph_stream_yields_items_in_order() {
        use futures::StreamExt;
        let stream: GraphStream<Value> =
            Box::pin(futures::stream::iter([Ok(json!(1)), Ok(json!(2))]));
        let collected: Vec<Value> = stream.map(|r| r.expect("item")).collect().await;
        assert_eq!(collected, vec![json!(1), json!(2)]);
    }

    #[test]
    fn input_value_marks_stream_vs_plain() {
        // Python tells these apart with isinstance; Rust with the variant.
        let plain = InputValue::Value(json!({"k": 1}));
        assert!(matches!(plain, InputValue::Value(_)));
        let streaming = InputValue::Stream(Box::pin(futures::stream::iter(std::iter::empty::<
            Result<Value, BaseError>,
        >())));
        assert!(matches!(streaming, InputValue::Stream(_)));
    }
}
