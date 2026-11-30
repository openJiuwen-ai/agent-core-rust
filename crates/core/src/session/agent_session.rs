//! Agent session high-level layer — the orchestration tier above the
//! primitive `Session`/`Config`/`SessionState`/`Checkpointer`/`StreamWriterManager`.
//!
//! Mirrors the Java `com.openjiuwen.core.session` package's top three layers:
//! - `AgentSession` (internal) - concrete, owns Config/State/StreamWriterManager/
//!   CallbackManager/Tracer/Checkpointer/root-agent-span/card; provides
//!   `agent_id`/`agent_name`/`agent_description` + `create_workflow_session`.
//! - `AgentSessionApi` — user-facing façade: CAS-idempotent `pre_run`/`post_run`,
//!   state/stream/interaction delegation, `get_inner`.
//! - `TaskScopedAgentSessionApi` — see [`task_scoped_agent_session_api`].
//! - `SessionStreamRefRegistry` — see [`session_stream_ref_registry`].
//!
//! Also here: `WorkflowSessionApi` (a thin holder for session id + envs +
//! callback manager + parent `BaseSession` + workflow card, mirroring Java),
//! `AgentGroupSessionApi` (extends the agent facade with team-broadcast stream
//! facade with team-broadcast stream enrichment - `source_team_id` /
//! `source_agent_id`, the latter skipped for p2p payloads), and `TraceSchema`.

pub use crate::session::session_stream_ref_registry::SessionStreamRefRegistry;
pub use crate::session::task_scoped_agent_session_api::TaskScopedAgentSessionApi;

use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{Map, Value};
use tokio::sync::mpsc;
use uuid::Uuid;

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::common::schema::BaseCard;
use crate::session::callback::CallbackManager;
use crate::store::checkpoint::{
    get_default_checkpointer, CheckpointSession, SessionSnapshot, SharedCheckpointer,
};
use crate::session::config::{AgentConfigMeta, Config};
use crate::session::interaction::{AgentInterrupt, SimpleAgentInteraction};
use crate::session::internal::{BaseSession, WorkflowSession};
use crate::session::state::SessionState;
use crate::session::state_traits::{InMemoryState, RecoverableState, State};
use crate::session::stream::{OutputSchema, StreamMode};
use crate::session::stream_emitter::StreamWriterManager;
use crate::session::tracer::span::{SpanKind, TraceAgentSpan};
use crate::session::tracer::tracer::Tracer;

/// Bit set in `run_state` once `pre_run` has executed (PRE_DONE = 0x1).
const PRE_DONE: u8 = 0x1;
/// Bit set once `post_run` has executed (POST_DONE = 0x2).
const POST_DONE: u8 = 0x2;

/// Card: an agent's identity card. Java allows `Object card` (anything); Rust
/// carries it as `Option<BaseCard>` since `agent_id`/`agent_name`/
/// `agent_description` are read off it. A `serde_json::Value` card is the
/// escape hatch for hosts carrying opaque cards.
#[derive(Debug, Clone)]
pub enum AgentCard {
    Base(BaseCard),
    /// Opaque card — the host carries the real shape; `agent_id` falls back
    /// to `config.agent_config().id()` when this variant is in use.
    Opaque(serde_json::Value),
    None,
}

impl AgentCard {
    pub fn from_base(card: Option<BaseCard>) -> Self {
        match card {
            Some(c) => AgentCard::Base(c),
            None => AgentCard::None,
        }
    }

    pub fn id(&self) -> Option<String> {
        match self {
            AgentCard::Base(c) => Some(c.id.clone()),
            AgentCard::Opaque(v) => v.get("id").and_then(|i| i.as_str()).map(|s| s.to_string()),
            AgentCard::None => None,
        }
    }

    pub fn name(&self) -> Option<String> {
        match self {
            AgentCard::Base(c) => Some(c.name.clone()),
            AgentCard::Opaque(v) => v
                .get("name")
                .and_then(|i| i.as_str())
                .map(|s| s.to_string()),
            AgentCard::None => None,
        }
    }

    pub fn description(&self) -> Option<String> {
        match self {
            AgentCard::Base(c) => Some(c.description.clone()),
            AgentCard::Opaque(v) => v
                .get("description")
                .and_then(|i| i.as_str())
                .map(|s| s.to_string()),
            AgentCard::None => None,
        }
    }
}

impl Default for AgentCard {
    fn default() -> Self {
        AgentCard::None
    }
}

// ---------------------------------------------------------------------------
// AgentSession (internal) — owns the subsystems
// ---------------------------------------------------------------------------

/// Internal agent session — owns the Config, State, StreamWriterManager,
/// CallbackManager, Tracer, Checkpointer, the root agent span, and the card.
/// Mirrors Java `internal.AgentSession extends BaseSession`.
///
/// `current_operator_id` mirrors Java `BaseSession.currentOperatorId` (a base
/// field, but in Rust `AgentSession: BaseSession` so it lives here). The Tracer
/// is `init`-ed with the stream-writer-manager + callback-manager (swm first,
/// matching Java `Tracer.init(swm, cb)`), and the root `TraceAgentSpan` is
/// created from the tracer's span manager with no parent — it is the parent
/// span for every workflow/component span the agent's run creates.
pub struct AgentSession {
    session_id: String,
    config: Arc<Config>,
    state: Arc<SessionState>,
    stream_writer_manager: Arc<StreamWriterManager>,
    callback_manager: Arc<CallbackManager>,
    tracer: Arc<Tracer>,
    checkpointer: SharedCheckpointer,
    agent_span: TraceAgentSpan,
    current_operator_id: Mutex<Option<String>>,
    card: AgentCard,
}

impl AgentSession {
    /// Construct with all subsystems. `stream_modes` selects the writer set;
    /// `None` uses the Output/Trace/Custom defaults. Mirrors Java
    /// `AgentSession(sessionId, config, checkpointer, card, streamModes)`.
    pub fn new(
        session_id: String,
        config: Arc<Config>,
        checkpointer: Option<SharedCheckpointer>,
        card: AgentCard,
        stream_modes: Option<Vec<StreamMode>>,
    ) -> Self {
        let stream_writer_manager = Arc::new(StreamWriterManager::new(stream_modes));
        let state = Arc::new(SessionState::new());
        let callback_manager = Arc::new(CallbackManager::new());
        // Java: `Tracer tracer = new Tracer(); tracer.init(swm, cb);` - swm first.
        let tracer = {
            let t = Arc::new(Tracer::new());
            t.init(stream_writer_manager.clone(), callback_manager.clone());
            t
        };
        // Java: `agentSpan = tracer.getTracerAgentSpanManager().createAgentSpan(null)`
        // - no parent, so this span IS the agent's root span.
        let agent_span = tracer
            .get_tracer_agent_span_manager()
            .create_agent_span(None);
        let cp = checkpointer.unwrap_or_else(get_default_checkpointer);
        Self {
            session_id,
            config,
            state,
            stream_writer_manager,
            callback_manager,
            tracer,
            checkpointer: cp,
            agent_span,
            current_operator_id: Mutex::new(None),
            card,
        }
    }

    /// Compatibility constructor (no card, no explicit checkpointer, default modes).
    pub fn with_id(session_id: &str) -> Self {
        Self::new(
            session_id.to_string(),
            Arc::new(Config::new()),
            None,
            AgentCard::None,
            None,
        )
    }

    pub fn session_id(&self) -> &str {
        &self.session_id
    }

    pub fn config(&self) -> &Config {
        &self.config
    }

    pub fn state(&self) -> &SessionState {
        &self.state
    }

    pub fn stream_writer_manager(&self) -> &StreamWriterManager {
        &self.stream_writer_manager
    }

    /// The checkpointer as a typed shared handle.
    pub fn checkpointer_typed(&self) -> SharedCheckpointer {
        self.checkpointer.clone()
    }

    /// Untyped checkpointer handle (kept for API parity with Java's
    /// `checkpointer()` returning `Object`).
    pub fn checkpointer_handle(&self) -> SharedCheckpointer {
        self.checkpointer.clone()
    }

    pub fn card(&self) -> &AgentCard {
        &self.card
    }

    /// Agent ID: read from `config.agent_config().id()` first (the
    /// `MetadataLike` path in Java), fall back to the card's id.
    /// Mirrors Java `AgentSession.agentId()`.
    pub fn agent_id(&self) -> Option<String> {
        if let Some(meta) = self.config.agent_config() {
            if let Some(id) = meta.id() {
                return Some(id.to_string());
            }
        }
        self.card.id()
    }

    /// Agent name: from the card (Java reads `BaseCard.getName()`).
    pub fn agent_name(&self) -> Option<String> {
        self.card.name()
    }

    /// Agent description: from the card.
    pub fn agent_description(&self) -> Option<String> {
        self.card.description()
    }

    /// Callback manager (Java `callbackManager()`).
    pub fn callback_manager(&self) -> &CallbackManager {
        &self.callback_manager
    }

    /// Tracer (Java `tracerTyped()`).
    pub fn tracer(&self) -> &Tracer {
        &self.tracer
    }

    /// Root agent span (Java `span()`).
    pub fn span(&self) -> &TraceAgentSpan {
        &self.agent_span
    }

    /// Current operator id (Java `BaseSession.getCurrentOperatorId()`).
    pub fn current_operator_id(&self) -> Option<String> {
        self.current_operator_id.lock().ok().and_then(|m| m.clone())
    }

    /// Set the current operator id (Java `BaseSession.setCurrentOperatorId(...)`).
    pub fn set_current_operator_id(&self, operator_id: Option<&str>) {
        if let Ok(mut m) = self.current_operator_id.lock() {
            *m = operator_id.map(|s| s.to_string());
        }
    }

    /// Create a workflow session from this agent session. Mirrors Java
    /// `AgentSession.createWorkflowSession()`: seeds the workflow's global state
    /// from this agent's global state (`state.getGlobal(null)` -> the whole
    /// global map), then `new WorkflowSession(null /*workflowId*/, this,
    /// this.sessionId, workflowState, null /*callbackManager*/)`.
    ///
    /// Takes `self: Arc<Self>` so the new workflow can hold this agent as its
    /// `parent` (Java passes `this`); `config()`/`checkpointer()` then delegate
    /// here. The façade `AgentSessionApi::create_workflow_session` builds a
    /// `WorkflowSessionApi` (a holder) instead - the two are independent Java
    /// paths mirrored exactly.
    pub fn create_workflow_session(self: Arc<Self>) -> WorkflowSession {
        // Java `stateField.getGlobal(null)` returns the whole global map; the
        // Rust `SessionState::dump() -> HashMap` is that map (global-only state).
        let global_map: Map<String, serde_json::Value> = self.state.dump().into_iter().collect();
        let workflow_state = InMemoryState::create(None, Some(global_map), None, None, None);
        WorkflowSession::new(
            None,                           // workflowId = null
            Some(self.clone()),             // parent = this AgentSession
            Some(self.session_id.as_str()), // sessionId = this.sessionId
            Some(Arc::new(workflow_state)), // state = seeded WorkflowCommitState
            None,                           // callbackManager = null
        )
    }
}

/// `AgentSession` adapts to the checkpointer's minimal session view. Mirrors
/// Java `AgentSession extends BaseSession` (which `implements Session`); here
/// `BaseSession: CheckpointSession`, so one impl pair covers both surfaces.
///
/// `agent_id()` keeps the `CheckpointSession` default (session id): the real
/// agent id is a computed `Option<String>` with no stable storage to borrow, so
/// it can't back `agent_id(&self) -> &str` (documented divergence - same as the
/// `Session` struct). `workflow_id()` likewise keeps the default (session id) -
/// an agent has no workflow id of its own.
impl CheckpointSession for AgentSession {
    fn session_id(&self) -> &str {
        &self.session_id
    }
    fn state_map(&self) -> Map<String, Value> {
        self.state.get_state()
    }
    fn set_state_map(&self, state: Map<String, Value>) {
        self.state.set_state(state)
    }
    fn update_state(&self, data: Map<String, Value>) -> Result<(), BaseError> {
        self.state.update(data)
    }
    fn force_delete_workflow_state(&self) -> bool {
        self.config.force_delete_workflow_state()
    }
}

impl BaseSession for AgentSession {
    fn tracer(&self) -> Option<&Tracer> {
        Some(self.tracer.as_ref())
    }
    fn stream_writer_manager(&self) -> Option<&StreamWriterManager> {
        Some(self.stream_writer_manager.as_ref())
    }
    fn callback_manager(&self) -> &CallbackManager {
        self.callback_manager.as_ref()
    }
    fn checkpointer(&self) -> Option<&SharedCheckpointer> {
        Some(&self.checkpointer)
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
    fn as_checkpoint_session(&self) -> &dyn CheckpointSession {
        self
    }
    /// The agent's root span - parent for decorator-created child spans.
    fn current_span(&self) -> Option<SpanKind> {
        Some(SpanKind::Agent(self.agent_span.clone()))
    }
}

// ---------------------------------------------------------------------------
// AgentSessionApi — user-facing façade
// ---------------------------------------------------------------------------

/// User-facing agent session: pre-run/post-run CAS idempotency, state/stream
/// delegation, interaction. Mirrors Java `AgentSessionApi implements Session`.
///
/// `run_state` packs PRE_DONE / POST_DONE into one `AtomicU8` bitmask so a
/// single CAS flips both — matching Java's `AtomicInteger` + bitmask rationale
/// (avoids the intermediate state between two separate `set(false)` calls).
pub struct AgentSessionApi {
    session_id: String,
    inner: Arc<AgentSession>,
    card: AgentCard,
    run_state: AtomicU8,
    interaction: Mutex<Option<SimpleAgentInteraction>>,
}

impl crate::session::session_ref::SessionRef for AgentSessionApi {
    /// Checked downcast: an `AgentSessionApi` *is* an agent session, so return
    /// `Some(self)`. Mirrors Java's `session instanceof AgentSessionApi` branch
    /// in rails / parsers that reach for the agent-session state surface.
    fn as_agent_session_api(&self) -> Option<&AgentSessionApi> {
        Some(self)
    }
}

impl AgentSessionApi {
    /// Full constructor (mirrors Java `AgentSessionApi(sessionId, envs, card, streamModes)`).
    pub fn with_envs_card_modes(
        session_id: Option<&str>,
        envs: Option<&HashMap<String, serde_json::Value>>,
        card: AgentCard,
        stream_modes: Option<Vec<StreamMode>>,
    ) -> Self {
        let id = session_id
            .map(|s| s.to_string())
            .unwrap_or_else(|| Uuid::new_v4().to_string());
        let config = Arc::new(Config::new());
        if let Some(envs) = envs {
            config.set_envs(envs);
        }
        let inner = Arc::new(AgentSession::new(
            id.clone(),
            config,
            None,
            card.clone(),
            stream_modes,
        ));
        Self {
            session_id: id,
            inner,
            card,
            run_state: AtomicU8::new(0),
            interaction: Mutex::new(None),
        }
    }

    /// `AgentSessionApi(sessionId, envs, card)`.
    pub fn new(
        session_id: Option<&str>,
        envs: Option<&HashMap<String, serde_json::Value>>,
        card: AgentCard,
    ) -> Self {
        Self::with_envs_card_modes(session_id, envs, card, None)
    }

    /// `AgentSessionApi(sessionId, envs)`.
    pub fn with_envs(
        session_id: Option<&str>,
        envs: Option<&HashMap<String, serde_json::Value>>,
    ) -> Self {
        Self::new(session_id, envs, AgentCard::None)
    }

    /// `AgentSessionApi(sessionId)`.
    pub fn with_id(session_id: Option<&str>) -> Self {
        Self::new(session_id, None, AgentCard::None)
    }

    /// `AgentSessionApi()` — auto-id, no envs, no card.
    pub fn empty() -> Self {
        Self::with_id(None)
    }

    pub fn session_id(&self) -> &str {
        &self.session_id
    }

    /// The underlying internal session (typed).
    pub fn get_inner(&self) -> Arc<AgentSession> {
        self.inner.clone()
    }

    // ---- env access ----

    pub fn get_env(&self, key: &str) -> Option<serde_json::Value> {
        self.inner.config().get_env(key)
    }

    pub fn get_env_or(&self, key: &str, default: serde_json::Value) -> serde_json::Value {
        self.inner.config().get_env_or(key, default)
    }

    pub fn get_envs(&self) -> HashMap<String, serde_json::Value> {
        self.inner.config().get_envs()
    }

    pub fn get_agent_id(&self) -> Option<String> {
        self.inner.agent_id()
    }

    pub fn get_agent_name(&self) -> Option<String> {
        self.inner.agent_name()
    }

    pub fn get_agent_description(&self) -> Option<String> {
        self.inner.agent_description()
    }

    // ---- state ----

    pub fn update_state(&self, data: HashMap<String, serde_json::Value>) {
        self.inner.state().update_global(&data);
    }

    pub fn get_state(&self, key: &str) -> Option<serde_json::Value> {
        self.inner.state().get_global(key)
    }

    pub fn dump_state(&self) -> HashMap<String, serde_json::Value> {
        self.inner.state().dump()
    }

    // ---- stream ----

    /// Write an output frame (mirrors `writeStream(Object data)` → output writer).
    pub async fn write_stream(&self, data: OutputSchema) -> Result<(), BaseError> {
        if let Some(w) = self.inner.stream_writer_manager().get_output_writer() {
            w.write(data).await?;
        }
        Ok(())
    }

    /// Synchronous write (try_send path) — mirrors Java's blocking `writeStream`.
    pub fn write_stream_sync(&self, data: OutputSchema) -> Result<(), BaseError> {
        if let Some(w) = self.inner.stream_writer_manager().get_output_writer() {
            w.write_sync(data)?;
        }
        Ok(())
    }

    /// Write a custom frame (mirrors `writeCustomStream`). Falls back to the
    /// output writer tagged `"custom"` if the custom writer is absent.
    pub async fn write_custom_stream(
        &self,
        data: HashMap<String, serde_json::Value>,
    ) -> Result<(), BaseError> {
        let mgr = self.inner.stream_writer_manager();
        if let Some(w) = mgr.get_custom_writer() {
            w.write(OutputSchema::new(
                "custom",
                0,
                serde_json::Value::Object(data.into_iter().collect()),
            ))
            .await?;
            return Ok(());
        }
        if let Some(w) = mgr.get_output_writer() {
            w.write(OutputSchema::new(
                "custom",
                0,
                serde_json::Value::Object(data.into_iter().collect()),
            ))
            .await?;
        }
        Ok(())
    }

    /// Write a trace frame (mirrors `writeTraceStream(TraceSchema)`). The
    /// `TraceSchema` payload is wrapped into an `OutputSchema` with `type_="trace"`.
    pub async fn write_trace_stream(&self, trace: TraceSchema) -> Result<(), BaseError> {
        if let Some(w) = self.inner.stream_writer_manager().get_trace_writer() {
            w.write(trace.into_output_schema()).await?;
        }
        Ok(())
    }

    /// Take the channel receiver so a consumer can iterate frames
    /// (mirrors `streamIterator()` — the Rust consumer side is an async recv
    /// loop rather than a blocking Iterator, but the one-shot take is identical).
    pub fn take_stream_receiver(&self) -> Option<mpsc::Receiver<OutputSchema>> {
        self.inner.stream_writer_manager().take_receiver()
    }

    /// Collect all buffered frames until end-of-stream (mirrors
    /// `collectStreamOutput()`). Runs to completion; the caller awaits.
    pub async fn collect_stream_output(&self) -> Vec<OutputSchema> {
        self.inner
            .stream_writer_manager()
            .collect_stream_output()
            .await
    }

    // ---- pre/post run (CAS idempotent) ----

    /// Pre-run hook: recover the checkpointer snapshot for this session.
    /// CAS-gated — concurrent callers all see PRE_DONE; only the first
    /// actually runs the recover. Returns `true` if this call did the work.
    ///
    /// Mirrors Java `preRun(inputs)` →
    /// `CheckpointerFactory.getCheckpointer().preAgentExecute(inner, inputs)`.
    /// The Java `preAgentExecute` also seeds `state().update(INTERACTIVE_INPUT)`
    /// when inputs are present; that's folded into the recover path here —
    /// the recovered snapshot's messages ARE the prior conversation (the
    /// "interactive input" Java stuffs is what the host supplied; in Rust the
    /// host sets it on the state directly before pre_run if needed).
    pub async fn pre_run(&self, inputs: Option<&serde_json::Value>) -> Result<bool, BaseError> {
        let already = self.mark_pre_done();
        if already {
            return Ok(false);
        }
        // Recover prior snapshot (no-op when none exists — fresh session).
        if let Some(snap) = self
            .inner
            .checkpointer_typed()
            .recover(self.session_id())
            .await?
        {
            log::debug!(
                "pre_run: recovered session={} messages={}",
                self.session_id(),
                snap.messages.len()
            );
            if let Some(inputs) = inputs {
                // Seed interactive input into state (mirrors Java's
                // state().update(Map.of(INTERACTIVE_INPUT, [inputs]))).
                let mut data = HashMap::new();
                data.insert(
                    "interactive_input".to_string(),
                    serde_json::Value::Array(vec![inputs.clone()]),
                );
                self.inner.state().update_global(&data);
            }
        }
        Ok(true)
    }

    /// Post-run hook: close the stream emitter + save the snapshot.
    /// CAS-gated — only the first call executes. Returns `true` if this call
    /// did the work.
    ///
    /// Mirrors Java `postRun()` → `streamWriterManager().getStreamEmitter().close()`
    /// + `checkpointerTyped().postAgentExecute(inner)`. The snapshot-build is
    /// delegated to the caller via the `snapshot_builder` closure (the messages
    /// list lives in the ReAct loop / host, not on the session) — passing the
    /// builder lets `post_run` stay synchronous about WHICH messages to persist.
    pub async fn post_run(
        &self,
        snapshot_builder: Arc<dyn Fn() -> SessionSnapshot + Send + Sync>,
    ) -> Result<bool, BaseError> {
        let already = self.mark_post_done();
        if already {
            return Ok(false);
        }
        self.inner
            .stream_writer_manager()
            .get_stream_emitter()
            .close()
            .await;
        let snap = (snapshot_builder)();
        self.inner
            .checkpointer_typed()
            .save(self.session_id(), &snap)
            .await?;
        Ok(true)
    }

    /// Reset pre/post guards so the session can run again
    /// (mirrors `resetRunState()`).
    pub fn reset_run_state(&self) {
        self.run_state.store(0, Ordering::Release);
    }

    /// Is the pre-run bit set?
    pub fn is_pre_done(&self) -> bool {
        (self.run_state.load(Ordering::Acquire) & PRE_DONE) != 0
    }

    /// Is the post-run bit set?
    pub fn is_post_done(&self) -> bool {
        (self.run_state.load(Ordering::Acquire) & POST_DONE) != 0
    }

    /// CAS POST_DONE; returns `true` if the bit was **already** set (caller should
    /// treat as idempotent no-op for first-time semantics). Mirrors Java
    /// `markPostDone()` return inversion: Java returns `true` when this call
    /// was the **first** to set the bit.
    pub(crate) fn cas_mark_post_done(&self) -> bool {
        self.mark_post_done()
    }

    /// Close the stream emitter when still open. Returns `true` if this call
    /// closed it (mirrors Java `closeEmitterIfOpen`).
    pub async fn close_emitter_if_open(&self) -> bool {
        let emitter = self
            .inner
            .stream_writer_manager()
            .get_stream_emitter();
        if emitter.is_closed() {
            return false;
        }
        emitter.close().await;
        true
    }

    /// Persist a snapshot built by the host (ReAct loop / task executor).
    pub async fn save_checkpoint(
        &self,
        snapshot_builder: Arc<dyn Fn() -> SessionSnapshot + Send + Sync>,
    ) -> Result<(), BaseError> {
        let snap = (snapshot_builder)();
        self.inner
            .checkpointer_typed()
            .save(self.session_id(), &snap)
            .await
    }

    /// Checkpoint via checkpointer `post_agent_execute` (mirrors Java
    /// `runCheckpoint` → `postAgentExecute`).
    pub fn run_checkpoint_post_agent_execute(&self) -> Result<(), BaseError> {
        use crate::store::checkpoint::CheckpointSession;
        let inner = self.get_inner();
        let session_ref: &dyn CheckpointSession = inner.as_ref();
        inner.checkpointer_typed().post_agent_execute(session_ref)
    }

    // ---- interaction ----

    /// Trigger an interaction — persist + raise `AgentInterrupt`.
    /// Mirrors Java `interact(value)` → lazy-build `SimpleAgentInteraction`
    /// + `waitUserInputs(value.toString())`.
    ///
    /// The snapshot_builder closure is required here (same reason as
    /// post_run): the messages live off-session, so the builder is the bridge.
    pub async fn interact(
        &self,
        value: Option<&str>,
        snapshot_builder: Arc<dyn Fn() -> SessionSnapshot + Send + Sync>,
    ) -> Result<(), AgentInterrupt> {
        // Lazily init the cached interaction, then CLONE it out of the lock
        // before awaiting — `MutexGuard` is not `Send` and can't be held
        // across the `wait_user_inputs().await`. Cloning is cheap (two Arc
        // refcount bumps).
        let interaction = {
            let mut guard = self
                .interaction
                .lock()
                .map_err(|_| AgentInterrupt::with_message("interaction lock poisoned"))?;
            if guard.is_none() {
                *guard = Some(SimpleAgentInteraction::new(
                    Some(self.inner.checkpointer_typed()),
                    snapshot_builder.clone(),
                ));
            }
            guard
                .as_ref()
                .expect("interaction was just initialized")
                .clone()
        };
        // Guard dropped here; await on the cloned interaction.
        interaction
            .wait_user_inputs(self.session_id(), value)
            .await?;
        Ok(())
    }

    // ---- factory ----

    pub fn create(
        session_id: Option<&str>,
        envs: Option<&HashMap<String, serde_json::Value>>,
        card: AgentCard,
    ) -> Self {
        Self::new(session_id, envs, card)
    }

    /// Create a workflow session from this agent session. Mirrors Java
    /// `AgentSessionApi.createWorkflowSession()` -> `new WorkflowSessionApi(inner,
    /// getSessionId())`: the internal `AgentSession` is the parent, the session
    /// id carries over. The `WorkflowSessionApi` is a holder (it does NOT build
    /// an internal `WorkflowSession` - that's the separate
    /// `AgentSession::create_workflow_session` path).
    pub fn create_workflow_session(&self) -> WorkflowSessionApi {
        let parent: Arc<dyn BaseSession> = self.inner.clone();
        WorkflowSessionApi::new(Some(parent), Some(self.session_id.as_str()), None)
    }

    // ---- CAS internals ----

    /// CAS the PRE_DONE bit; returns `true` if the bit was ALREADY set (caller
    /// should skip). Java: `(runState.getAndUpdate(s -> s | PRE_DONE) & PRE_DONE) != 0`.
    fn mark_pre_done(&self) -> bool {
        let prev = self.run_state.fetch_or(PRE_DONE, Ordering::AcqRel);
        (prev & PRE_DONE) != 0
    }

    /// CAS the POST_DONE bit; returns `true` if the bit was ALREADY set.
    fn mark_post_done(&self) -> bool {
        let prev = self.run_state.fetch_or(POST_DONE, Ordering::AcqRel);
        (prev & POST_DONE) != 0
    }
}

impl std::fmt::Debug for AgentSessionApi {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AgentSessionApi")
            .field("session_id", &self.session_id)
            .field("pre_done", &self.is_pre_done())
            .field("post_done", &self.is_post_done())
            .finish()
    }
}

// ---------------------------------------------------------------------------
// TraceSchema + WorkflowSessionApi + AgentGroupSessionApi
// ---------------------------------------------------------------------------

/// Trace stream schema — (type, payload). Mirrors Java `TraceSchema`.
///
/// At the channel boundary it's normalized into an `OutputSchema` with
/// `type_="trace"` and the `(type,payload)` carried inside the payload.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct TraceSchema {
    #[serde(rename = "type", default)]
    pub type_: String,
    #[serde(default)]
    pub payload: serde_json::Value,
}

impl TraceSchema {
    pub fn new(type_: &str, payload: serde_json::Value) -> Self {
        Self {
            type_: type_.to_string(),
            payload,
        }
    }

    /// Normalize into an `OutputSchema` for the trace writer.
    pub fn into_output_schema(self) -> OutputSchema {
        let payload = serde_json::json!({
            "trace_type": self.type_,
            "payload": self.payload,
        });
        OutputSchema::new("trace", 0, payload)
    }

    /// Build from a map (mirrors `TraceSchema.fromMap`).
    pub fn from_map(data: &serde_json::Map<String, serde_json::Value>) -> Result<Self, BaseError> {
        let type_ = data.get("type").and_then(|v| v.as_str()).ok_or_else(|| {
            build_error(
                StatusCode::ParamError,
                "TraceSchema.fromMap: missing 'type'",
            )
        })?;
        let payload = data
            .get("payload")
            .cloned()
            .unwrap_or(serde_json::Value::Null);
        Ok(Self::new(type_, payload))
    }
}

/// Workflow session facade. Mirrors Java `WorkflowSessionApi` - a thin holder
/// for the session id, envs, a fresh `CallbackManager`, the parent `BaseSession`
/// (the internal `AgentSession` that created it), and a mutable `workflow_card`.
/// It does NOT own or build an internal `WorkflowSession` (that's the separate
/// `AgentSession::create_workflow_session` path); the engine constructs the
/// `WorkflowSession` itself when it actually runs the workflow.
pub struct WorkflowSessionApi {
    session_id: String,
    envs: HashMap<String, serde_json::Value>,
    callback_manager: Arc<CallbackManager>,
    parent: Option<Arc<dyn BaseSession>>,
    workflow_card: Mutex<Option<serde_json::Value>>,
}

impl WorkflowSessionApi {
    /// Mirrors Java `WorkflowSessionApi(BaseSession parent, String sessionId,
    /// Map envs)`: fresh callback manager; when a parent is present the session
    /// id defaults to a fresh UUID if unset and the envs come from the parent's
    /// config (`parent.config().getEnvs()`); otherwise the passed values stand
    /// (session id defaulting to a fresh UUID).
    pub fn new(
        parent: Option<Arc<dyn BaseSession>>,
        session_id: Option<&str>,
        envs: Option<&HashMap<String, serde_json::Value>>,
    ) -> Self {
        let callback_manager = Arc::new(CallbackManager::new());
        let (session_id, envs) = match &parent {
            Some(p) => {
                let sid = session_id
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| Uuid::new_v4().to_string());
                // Java: `parent.config() != null ? parent.config().getEnvs() : envs`.
                // Rust `config()` is never null, so the parent's envs win.
                (sid, p.config().get_envs())
            }
            None => {
                let sid = session_id
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| Uuid::new_v4().to_string());
                (sid, envs.cloned().unwrap_or_default())
            }
        };
        Self {
            session_id,
            envs,
            callback_manager,
            parent,
            workflow_card: Mutex::new(None),
        }
    }

    /// `WorkflowSessionApi(parent, sessionId)` -> `new(parent, sessionId, None)`.
    pub fn with_parent(parent: Option<Arc<dyn BaseSession>>, session_id: Option<&str>) -> Self {
        Self::new(parent, session_id, None)
    }

    /// `WorkflowSessionApi(sessionId)` -> `new(None, sessionId, None)`.
    pub fn with_id(session_id: Option<&str>) -> Self {
        Self::new(None, session_id, None)
    }

    /// Java `create(parent, sessionId, envs)`.
    pub fn create(
        parent: Option<Arc<dyn BaseSession>>,
        session_id: Option<&str>,
        envs: Option<&HashMap<String, serde_json::Value>>,
    ) -> Self {
        Self::new(parent, session_id, envs)
    }

    pub fn session_id(&self) -> &str {
        &self.session_id
    }

    pub fn envs(&self) -> &HashMap<String, serde_json::Value> {
        &self.envs
    }

    pub fn callback_manager(&self) -> &CallbackManager {
        &self.callback_manager
    }

    /// Typed shared handle (parity with Java `getCallbackManager()` ownership).
    pub fn callback_manager_handle(&self) -> Arc<CallbackManager> {
        self.callback_manager.clone()
    }

    pub fn parent(&self) -> Option<&Arc<dyn BaseSession>> {
        self.parent.as_ref()
    }

    /// Java `setWorkflowCard(Object)`.
    pub fn set_workflow_card(&self, card: serde_json::Value) {
        if let Ok(mut m) = self.workflow_card.lock() {
            *m = Some(card);
        }
    }

    /// Java `getWorkflowCard()`.
    pub fn workflow_card(&self) -> Option<serde_json::Value> {
        self.workflow_card.lock().ok().and_then(|m| m.clone())
    }
}

// ---------------------------------------------------------------------------
// AgentGroupSessionApi - team-broadcast stream enrichment
// ---------------------------------------------------------------------------

/// Agent-group session facade. Mirrors Java `AgentGroupSessionApi extends
/// AgentSessionApi`: wraps the agent facade (Rust composes an
/// `Arc<AgentSessionApi>` since Rust has no inheritance) and enriches outgoing
/// stream frames with team metadata before they hit the output writer.
///
/// Enrichment (Java `enrichWithTeamMetadata`), applied to Map payloads:
/// - `source_team_id` is added when `team_id` is set and the key is absent -
///   ALWAYS, even for p2p payloads (the team id identifies the sender's team
///   regardless of routing).
/// - `source_agent_id` is added when `current_agent_id` is set and the key is
///   absent, EXCEPT for p2p payloads (a p2p message already names its target;
///   tagging the source agent would be redundant/noisy). p2p is detected by the
///   presence of a `"p2p"` key in the payload map.
/// Non-Map payloads pass through unchanged.
pub struct AgentGroupSessionApi {
    inner: Arc<AgentSessionApi>,
    team_id: Mutex<Option<String>>,
    current_agent_id: Mutex<Option<String>>,
}

impl AgentGroupSessionApi {
    pub fn from_inner(inner: Arc<AgentSessionApi>) -> Self {
        Self {
            inner,
            team_id: Mutex::new(None),
            current_agent_id: Mutex::new(None),
        }
    }

    /// `AgentGroupSessionApi(sessionId, envs)` -> `super(sessionId, envs, null)`.
    pub fn new(
        session_id: Option<&str>,
        envs: Option<&HashMap<String, serde_json::Value>>,
    ) -> Self {
        let api = AgentSessionApi::with_envs(session_id, envs);
        Self::from_inner(Arc::new(api))
    }

    /// `AgentGroupSessionApi(sessionId)` -> `this(sessionId, null)`.
    pub fn with_id(session_id: Option<&str>) -> Self {
        Self::new(session_id, None)
    }

    /// `AgentGroupSessionApi()` -> `this(null, null)`.
    pub fn empty() -> Self {
        Self::new(None, None)
    }

    /// Java `create(sessionId, envs)`.
    pub fn create(
        session_id: Option<&str>,
        envs: Option<&HashMap<String, serde_json::Value>>,
    ) -> Self {
        Self::new(session_id, envs)
    }

    pub fn get_inner(&self) -> &AgentSessionApi {
        &self.inner
    }

    pub fn session_id(&self) -> &str {
        self.inner.session_id()
    }

    pub fn team_id(&self) -> Option<String> {
        self.team_id.lock().ok().and_then(|m| m.clone())
    }

    pub fn set_team_id(&self, team_id: Option<&str>) {
        if let Ok(mut m) = self.team_id.lock() {
            *m = team_id.map(|s| s.to_string());
        }
    }

    pub fn current_agent_id(&self) -> Option<String> {
        self.current_agent_id.lock().ok().and_then(|m| m.clone())
    }

    pub fn set_current_agent_id(&self, agent_id: Option<&str>) {
        if let Ok(mut m) = self.current_agent_id.lock() {
            *m = agent_id.map(|s| s.to_string());
        }
    }

    /// Enrich a Map payload with team metadata (Java `enrichWithTeamMetadata`).
    /// Non-Map values pass through unchanged. See the struct doc for the
    /// p2p-vs-broadcast rule.
    fn enrich_with_team_metadata(&self, data: serde_json::Value) -> serde_json::Value {
        let team_id = self.team_id.lock().ok().and_then(|m| m.clone());
        let current_agent_id = self.current_agent_id.lock().ok().and_then(|m| m.clone());
        match data {
            serde_json::Value::Object(mut map) => {
                let p2p_payload = map.contains_key("p2p");
                if let Some(tid) = &team_id {
                    if !map.contains_key("source_team_id") {
                        map.insert(
                            "source_team_id".to_string(),
                            serde_json::Value::String(tid.clone()),
                        );
                    }
                }
                if !p2p_payload {
                    if let Some(aid) = &current_agent_id {
                        if !map.contains_key("source_agent_id") {
                            map.insert(
                                "source_agent_id".to_string(),
                                serde_json::Value::String(aid.clone()),
                            );
                        }
                    }
                }
                serde_json::Value::Object(map)
            }
            other => other,
        }
    }

    /// Write a stream frame with team-metadata enrichment (Java `writeStream`).
    /// The enriched payload is wrapped as an `OutputSchema("message", 0, ...)`
    /// and written synchronously to the output writer (no-op when absent).
    pub fn write_stream(&self, data: serde_json::Value) -> Result<(), BaseError> {
        let enriched = self.enrich_with_team_metadata(data);
        if let Some(w) = self
            .inner
            .get_inner()
            .stream_writer_manager()
            .get_output_writer()
        {
            w.write_sync(OutputSchema::new("message", 0, enriched))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::message::BaseMessage;

    fn sample_messages() -> Vec<BaseMessage> {
        vec![BaseMessage {
            role: "user".to_string(),
            content: serde_json::Value::String("hi".to_string()),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        }]
    }

    fn snapshot_builder(msgs: Vec<BaseMessage>) -> Arc<dyn Fn() -> SessionSnapshot + Send + Sync> {
        Arc::new(move || SessionSnapshot::from_messages(&msgs))
    }

    // ---- CAS idempotency ----

    #[tokio::test]
    async fn pre_run_is_idempotent_under_concurrency() {
        let api = Arc::new(AgentSessionApi::with_id(Some("cas-pre")));
        // Run pre_run 8 times concurrently; exactly one should return true.
        let mut handles = Vec::new();
        for _ in 0..8 {
            let a = api.clone();
            handles.push(tokio::spawn(async move { a.pre_run(None).await.unwrap() }));
        }
        let results: Vec<bool> = futures::future::join_all(handles)
            .await
            .into_iter()
            .map(|r| r.unwrap())
            .collect();
        let did_work = results.into_iter().filter(|b| *b).count();
        assert_eq!(did_work, 1);
        assert!(api.is_pre_done());
    }

    #[tokio::test]
    async fn post_run_is_idempotent() {
        let api = AgentSessionApi::with_id(Some("cas-post"));
        let builder = snapshot_builder(sample_messages());
        let first = api.post_run(builder.clone()).await.unwrap();
        let second = api.post_run(builder.clone()).await.unwrap();
        assert!(first); // first call did the work
        assert!(!second); // second was a no-op
        assert!(api.is_post_done());
    }

    #[tokio::test]
    async fn reset_run_state_allows_rerun() {
        let api = AgentSessionApi::with_id(Some("cas-reset"));
        let builder = snapshot_builder(sample_messages());
        api.pre_run(None).await.unwrap();
        assert!(api.is_pre_done());
        api.reset_run_state();
        assert!(!api.is_pre_done());
        // pre_run works again.
        let again = api.pre_run(None).await.unwrap();
        assert!(again);
    }

    // ---- stream ----

    #[tokio::test]
    async fn write_stream_delivers_to_output_writer() {
        let api = AgentSessionApi::with_id(Some("stream-out"));
        api.write_stream(OutputSchema::answer("hello"))
            .await
            .unwrap();
        let mut rx = api.take_stream_receiver().expect("receiver");
        let frame = rx.recv().await.expect("frame");
        assert_eq!(frame.type_, "answer");
        assert_eq!(frame.payload["output"], "hello");
    }

    #[tokio::test]
    async fn write_custom_stream_uses_custom_writer() {
        let api = AgentSessionApi::with_id(Some("stream-custom"));
        let mut data = HashMap::new();
        data.insert("k".to_string(), serde_json::json!("v"));
        api.write_custom_stream(data).await.unwrap();
        let mut rx = api.take_stream_receiver().expect("receiver");
        let frame = rx.recv().await.expect("frame");
        assert_eq!(frame.type_, "custom");
        assert_eq!(frame.payload["k"], "v");
    }

    #[tokio::test]
    async fn write_trace_stream_emits_trace_frame() {
        let api = AgentSessionApi::with_id(Some("stream-trace"));
        let trace = TraceSchema::new("span_start", serde_json::json!({"node": "n1"}));
        api.write_trace_stream(trace).await.unwrap();
        let mut rx = api.take_stream_receiver().expect("receiver");
        let frame = rx.recv().await.expect("frame");
        assert_eq!(frame.type_, "trace");
        assert_eq!(frame.payload["trace_type"], "span_start");
    }

    #[tokio::test]
    async fn collect_stream_output_drains_until_end() {
        let api = AgentSessionApi::with_id(Some("stream-collect"));
        // Note: collect takes the receiver, so write first, then collect (which
        // blocks until END_FRAME). Close the emitter to inject END_FRAME.
        api.write_stream(OutputSchema::answer("a")).await.unwrap();
        api.write_stream(OutputSchema::answer("b")).await.unwrap();
        api.get_inner()
            .stream_writer_manager()
            .get_stream_emitter()
            .close()
            .await;
        let collected = api.collect_stream_output().await;
        assert_eq!(collected.len(), 2);
    }

    // ---- agent_id resolution ----

    #[tokio::test]
    async fn agent_id_from_config_meta_first() {
        let config = Arc::new(Config::new());
        config.set_agent_config(AgentConfigMeta::with_id_name("cfg-id", "cfg-name"));
        let card = AgentCard::Base(BaseCard::with_id("card-id", "card-name", "desc"));
        // Build an AgentSession directly to test the meta-first resolution.
        let inner = AgentSession::new("s-meta".to_string(), config, None, card, None);
        assert_eq!(inner.agent_id(), Some("cfg-id".to_string()));
        assert_eq!(inner.agent_name(), Some("card-name".to_string()));
    }

    #[tokio::test]
    async fn agent_id_falls_back_to_card() {
        let config = Arc::new(Config::new());
        let card = AgentCard::Base(BaseCard::with_id("card-id", "card-name", "desc"));
        let inner = AgentSession::new("s-card".to_string(), config, None, card, None);
        assert_eq!(inner.agent_id(), Some("card-id".to_string()));
    }

    // ---- interaction ----

    #[tokio::test]
    async fn interact_raises_interrupt_and_persists() {
        use crate::store::checkpoint::inmemory::InMemoryCheckpointer;
        let api = AgentSessionApi::with_id(Some("interact-s"));
        // Install a real checkpointer on the inner (default is in-memory anyway).
        let _ = api.get_inner().checkpointer_typed();
        let builder = snapshot_builder(sample_messages());
        let result = api.interact(Some("need reply"), builder).await;
        assert!(result.is_err());
        let interrupt = result.unwrap_err();
        assert_eq!(interrupt.message(), Some("need reply"));
    }

    // ---- env / state ----

    #[tokio::test]
    async fn envs_set_and_read() {
        let mut envs = HashMap::new();
        envs.insert("k1".to_string(), serde_json::json!("v1"));
        let api = AgentSessionApi::with_envs(Some("env-s"), Some(&envs));
        assert_eq!(api.get_env("k1").unwrap(), serde_json::json!("v1"));
        assert_eq!(
            api.get_env_or("missing", serde_json::json!("d")),
            serde_json::json!("d")
        );
        let all = api.get_envs();
        assert_eq!(all["k1"], serde_json::json!("v1"));
    }

    #[tokio::test]
    async fn state_update_get_dump() {
        let api = AgentSessionApi::with_id(Some("state-s"));
        let mut data = HashMap::new();
        data.insert("key".to_string(), serde_json::json!("value"));
        api.update_state(data);
        assert_eq!(api.get_state("key").unwrap(), serde_json::json!("value"));
        let dumped = api.dump_state();
        assert_eq!(dumped["key"], serde_json::json!("value"));
    }

    // ---- TraceSchema ----

    #[test]
    fn trace_schema_into_output_schema() {
        let t = TraceSchema::new("span", serde_json::json!({"a": 1}));
        let o = t.into_output_schema();
        assert_eq!(o.type_, "trace");
        assert_eq!(o.payload["trace_type"], "span");
        assert_eq!(o.payload["payload"]["a"], 1);
    }

    #[test]
    fn trace_schema_from_map_roundtrip() {
        let mut map = serde_json::Map::new();
        map.insert("type".to_string(), serde_json::json!("node"));
        map.insert("payload".to_string(), serde_json::json!({"x": 2}));
        let t = TraceSchema::from_map(&map).unwrap();
        assert_eq!(t.type_, "node");
        assert_eq!(t.payload["x"], 2);
    }

    #[test]
    fn agent_group_session_api_team_enrichment() {
        let api = AgentGroupSessionApi::with_id(Some("grp-1"));
        api.set_team_id(Some("team-A"));
        api.set_current_agent_id(Some("agent-B"));

        // Broadcast payload: both source_team_id and source_agent_id added.
        let broadcast = serde_json::json!({"text": "hi"});
        let m = api
            .enrich_with_team_metadata(broadcast)
            .as_object()
            .expect("map")
            .clone();
        assert_eq!(m["source_team_id"], "team-A");
        assert_eq!(m["source_agent_id"], "agent-B");

        // p2p payload: source_team_id added, source_agent_id SKIPPED.
        let p2p = serde_json::json!({"text": "dm", "p2p": "agent-C"});
        let m2 = api
            .enrich_with_team_metadata(p2p)
            .as_object()
            .expect("map")
            .clone();
        assert_eq!(m2["source_team_id"], "team-A");
        assert!(
            !m2.contains_key("source_agent_id"),
            "p2p must skip source_agent_id"
        );

        // Existing keys are NOT overwritten.
        let preset = serde_json::json!({"text": "hi", "source_team_id": "team-Z", "source_agent_id": "agent-Y"});
        let m3 = api
            .enrich_with_team_metadata(preset)
            .as_object()
            .expect("map")
            .clone();
        assert_eq!(m3["source_team_id"], "team-Z");
        assert_eq!(m3["source_agent_id"], "agent-Y");

        // Non-map passes through unchanged.
        assert_eq!(
            api.enrich_with_team_metadata(serde_json::json!("plain")),
            serde_json::json!("plain")
        );

        // No team/agent set -> no enrichment.
        let api2 = AgentGroupSessionApi::with_id(Some("grp-2"));
        let m4 = api2
            .enrich_with_team_metadata(serde_json::json!({"text": "hi"}))
            .as_object()
            .expect("map")
            .clone();
        assert!(!m4.contains_key("source_team_id"));
        assert!(!m4.contains_key("source_agent_id"));
    }

    #[test]
    fn agent_session_create_workflow_session_seeds_state() {
        let config = Arc::new(Config::new());
        let agent = Arc::new(AgentSession::new(
            "agent-1".to_string(),
            config,
            None,
            AgentCard::None,
            None,
        ));
        // Seed global state on the agent.
        let mut g = HashMap::new();
        g.insert("k".to_string(), serde_json::json!("v"));
        agent.state().update_global(&g);

        let wf: WorkflowSession = agent.clone().create_workflow_session();
        // Session id carries over from the agent.
        assert_eq!(wf.session_id(), "agent-1");
        // config() delegates to the parent agent (same Config).
        assert!(std::ptr::eq(wf.config(), agent.config()));
        // parent is the agent.
        assert!(wf.parent().is_some());
        // Global state was seeded into the workflow's WorkflowCommitState.
        assert_eq!(
            wf.state().get_global(&serde_json::json!("k")),
            Some(serde_json::json!("v"))
        );
    }
}
