//! Duplex controller - the root assembly type for the duplex agent.
//!
//! Mirrors Java `com.openjiuwen.core.duplexagent.DuplexController`. Java
//! `DuplexController extends Controller` and the base `Controller` is shared
//! with the single-agent path; the duplex scheduler trio
//! ([`DuplexTaskScheduler`], [`ParallelEventQueue`], [`RoutingEventHandler`])
//! rewrites the task-execution loop around an `AgentSessionApi` session model
//! (vs the base `Session`) and are modeled as **standalone structs** (not
//! subtypes of the base `TaskScheduler`/`EventQueue`) - see the
//! [`scheduler`](crate::duplexagent::scheduler) module doc. Rust has no
//! inheritance, so this controller is a standalone struct that *composes* the
//! trio (plus its own `task_manager` / `event_handler` / config / card) rather
//! than extending the base [`Controller`](crate::controller::base::Controller).
//!
//! Java's `ControllerAccess` static helpers (`config(this)`,
//! `taskScheduler(this)`, `started(this)`, `initParallelComponents(...)`,
//! ...) reflect into inherited fields; here the controller owns those fields
//! directly, so `ControllerAccess` collapses to ordinary accessor calls.
//!
//! **Sink is incremental** (faithful deferrals, each in its own chunk):
//! - `init` wires the trio + sets the session-UA gate on the scheduler + wires
//!   the background-completion pin releaser (`releaseBackgroundCompletionPin`).
//! - The `DuplexControllerApi` publish methods (`publishBackgroundDelegation*
//!   / publishRemoteDelegationProgress / publishMcpAsyncTaskProgress`) land
//!   with the publish chunk; the pin-release + session-cleanup chain
//!   (`releaseBackgroundCompletionPin` / `releaseStreamRef` / `cleanupTask` /
//!   `cleanupSession`) lands with the parallel-streaming chunk;
//!   `stream` / `streamParallel` / `ParallelControllerStream` (the streaming
//!   *entry* path — `DuplexController::stream` returns a live
//!   [`ParallelControllerStream`] the caller drains with `.next().await`,
//!   replacing java's blocking `Iterator<Object>`) are sunk; their java
//!   consumers (`McpAsyncTaskContext` + `DuplexReActAgent.stream`) are
//!   still java-only;
//!   `wireUaAtomicity` / `setEventHandler` UA wiring +
//!   `saveTaskManagerStateWithUaGate` cleanup persistence land with the
//!   UA-support chunk (see [`duplex_controller_ua_support`]).

use std::sync::{Arc, OnceLock, Weak};

use tokio::sync::{Mutex, RwLock};

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::context::context_engine::ContextEngine;
use crate::controller::modules::event_handler::EventHandler;
use crate::controller::modules::task_manager::AsyncTaskManager;
use crate::controller::schema::controller_output::{ControllerOutput, ControllerOutputChunk};
use crate::controller::schema::event::{ControllerEvent, InputEvent};
use crate::controller::task::TaskFilter;
use crate::duplexagent::async_tasks::api::mcp_async_task_progress_payload::McpAsyncTaskProgressPayload;
use crate::duplexagent::async_tasks::api::mcp_async_task_progress_query_formatter::McpAsyncTaskProgressQueryFormatter;
use crate::duplexagent::base::duplex_controller_api::DuplexControllerApi;
use crate::duplexagent::base::duplex_controller_config::DuplexControllerConfig;
use crate::duplexagent::base::duplex_controller_config_support as config_support;
use crate::duplexagent::base::duplex_controller_parallel_support as parallel_support;
use crate::duplexagent::base::duplex_host_agent::DuplexHostAgent;
use crate::duplexagent::delegation::in_flight_delegation_registry::InFlightDelegationRegistry;
use crate::duplexagent::duplex_ability_manager::DuplexAbilityManager;
use crate::duplexagent::duplex_controller_ua_support as ua_support;
use crate::duplexagent::matcher::{MatcherRegistry, TaskMatcher};
use crate::duplexagent::react::react_loop::ReactLoop;
use crate::duplexagent::scheduler::duplex_task_scheduler::DuplexTaskScheduler;
use crate::duplexagent::scheduler::parallel_event_queue::ParallelEventQueue;
use crate::duplexagent::scheduler::routing_event_handler::RoutingEventHandler;
use crate::duplexagent::schema::background_completion_query_formatter::BackgroundCompletionQueryFormatter;
use crate::duplexagent::schema::background_delegation_completion_payload::BackgroundDelegationCompletionPayload;
use crate::duplexagent::schema::remote_delegation_progress_payload::RemoteDelegationProgressPayload;
use crate::duplexagent::schema::remote_delegation_progress_query_formatter::RemoteDelegationProgressQueryFormatter;
use crate::duplexagent::ua::{
    NoOpUaCommitListener, SessionUaGate, UaCommitListener, UaGateListener,
};
use crate::models::message::BaseMessage;
use crate::session::agent_session::{
    AgentSessionApi, SessionStreamRefRegistry, TaskScopedAgentSessionApi,
};
use crate::store::checkpoint::SessionSnapshot;
use crate::session::stream::OutputSchema;
use crate::agent_base::ability::BaseAbilityManager;
use crate::agent_base::agent_card::AgentCard;

/// Duplex controller - assembles the duplex scheduler trio and exposes the
/// matcher registry + parallel streaming surface. Mirrors Java
/// `DuplexController`. See the module doc for the standalone-struct rationale.
pub struct DuplexController {
    card: AgentCard,
    /// Shared, mutable controller config. `Arc<std::sync::RwLock<...>>` so a
    /// late `set_config` (java `setConfig` pushed to the event handler) is
    /// visible to the `RoutingEventHandler` when the two share this `Arc`
    /// (wired in [`set_event_handler`]). Mirrors java's mutable `config` field
    /// + the `eventHandler.setConfig(config)` re-propagation in
    /// `Controller.setConfig`. The sync `RwLock` (not tokio) keeps the
    /// `config()` accessor and the `DuplexControllerApi::config` trait method
    /// synchronous; config reads are short and never cross an await.
    config: Arc<std::sync::RwLock<DuplexControllerConfig>>,
    ability_manager: Arc<DuplexAbilityManager>,
    context_engine: Arc<Mutex<ContextEngine>>,
    task_manager: Arc<AsyncTaskManager>,
    event_queue: Arc<ParallelEventQueue>,
    task_scheduler: Arc<DuplexTaskScheduler>,
    event_handler: Arc<Mutex<Option<Arc<dyn EventHandler>>>>,
    matcher_registry: Arc<MatcherRegistry>,
    session_ua_gate: Arc<SessionUaGate>,
    ua_commit_listener: Arc<RwLock<Arc<dyn UaCommitListener>>>,
    started: Arc<Mutex<bool>>,
    /// Weak back-reference to the owning host agent (bound once by
    /// `DuplexReActAgent::init`). Rust equivalent of Java's
    /// `ControllerAccess.card(controller)` → `Runner.resourceMgr().getAgent`
    /// reverse lookup: lets progress publishers resolve the host's
    /// `ProgressQueryFormatterSource` for custom U* copy. Weak so the
    /// host→controller ownership cycle stays broken; `None` in embeddings /
    /// tests that never bind a host.
    host_agent: OnceLock<Weak<dyn DuplexHostAgent>>,
}

impl DuplexController {
    /// Bind the owning host agent. Called once by `DuplexReActAgent::init`
    /// (which holds the `Arc<dyn DuplexHostAgent>` back-ref the executor /
    /// handlers share); a later bind is ignored. Mirrors the Java controller
    /// reverse-lookup through `Runner.resourceMgr()` without a global registry.
    pub(crate) fn bind_host_agent(&self, host: Weak<dyn DuplexHostAgent>) {
        let _ = self.host_agent.set(host);
    }

    /// The owning host agent, or `None` when no host bound this controller
    /// (tests / embeddings). Mirrors Java
    /// `ControllerAccess.card(controller)` → `resourceMgr().getAgent(cardId)`.
    pub fn host_agent(&self) -> Option<Arc<dyn DuplexHostAgent>> {
        self.host_agent.get().and_then(|w| w.upgrade())
    }
}

impl DuplexController {
    /// Mirrors Java `init(BaseCard, ControllerConfig, Object abilityManager,
    /// ContextEngine)`.
    ///
    /// Java takes the base `ControllerConfig` (callers downcast to
    /// `DuplexControllerConfig` via `ControllerAccess`); the downcast is
    /// collapsed here (see [`DuplexControllerApi`](crate::duplexagent::base::duplex_controller_api::DuplexControllerApi)),
    /// so this takes the duplex config directly. Async because
    /// [`DuplexTaskScheduler::set_session_ua_gate`] writes a tokio `RwLock`
    /// (java's `init` is sync only because java locks are blocking/reentrant).
    pub async fn new(
        card: AgentCard,
        config: DuplexControllerConfig,
        ability_manager: Arc<DuplexAbilityManager>,
        context_engine: ContextEngine,
    ) -> Self {
        let task_manager = Arc::new(AsyncTaskManager::new(config.base.clone()));
        let event_queue = Arc::new(ParallelEventQueue::new(config.base.clone()));
        // Wrap the engine once; the scheduler thread it into the execute
        // pipeline (background checkpoint postRun needs the live messages) and
        // the controller keeps the same `Arc` for its own context surface.
        let context_engine = Arc::new(Mutex::new(context_engine));
        let task_scheduler = Arc::new(DuplexTaskScheduler::new(
            config.clone(),
            Arc::clone(&task_manager),
            Arc::clone(&event_queue),
            card.clone(),
            Arc::clone(&ability_manager),
            Arc::clone(&context_engine),
        ));
        let session_ua_gate = Arc::new(SessionUaGate::new());
        // Java: `taskScheduler.setSessionUaGate(sessionUaGate)`.
        task_scheduler
            .set_session_ua_gate(Some(Arc::clone(&session_ua_gate)))
            .await;
        // Java: `taskScheduler.setBackgroundCompletionPinReleaser(
        //         this::releaseBackgroundCompletionPin)`. The releaser seam is a
        // sync `Fn(&TaskScopedAgentSessionApi)` (java `Consumer`), but the rust
        // cleanup ops are async, so `release_background_completion_pin` spawns
        // the cleanup (the scheduler does not await it - java's releaser
        // returns void after enqueuing). The closure captures `Arc` clones of
        // the controller's fields (built here, not `self` - `new` is an
        // associated fn). The config is cloned out of the `RwLock` once for the
        // releaser (java's releaser captures the controller ref and reads
        // `config` live; rust cannot borrow `self` into the closure, and the
        // releaser's config is not expected to reflect a late `set_config` —
        // it is a background-completion release path that runs with the
        // construction-time config snapshot).
        let card_id = card.id().to_string();
        let releaser_config = config.clone();
        let releaser_event_queue = Arc::clone(&event_queue);
        let releaser_task_scheduler = Arc::clone(&task_scheduler);
        let releaser_task_manager = Arc::clone(&task_manager);
        let releaser_session_ua_gate = Arc::clone(&session_ua_gate);
        let releaser_context_engine = Arc::clone(&context_engine);
        let releaser: Arc<dyn Fn(&TaskScopedAgentSessionApi) + Send + Sync> =
            Arc::new(move |session| {
                Self::release_background_completion_pin(
                    session,
                    &card_id,
                    &releaser_config,
                    &releaser_event_queue,
                    &releaser_task_scheduler,
                    &releaser_task_manager,
                    &releaser_session_ua_gate,
                    &releaser_context_engine,
                );
            });
        task_scheduler
            .set_background_completion_pin_releaser(Some(releaser))
            .await;

        Self {
            card,
            config: Arc::new(std::sync::RwLock::new(config)),
            ability_manager,
            context_engine,
            task_manager,
            event_queue,
            task_scheduler,
            event_handler: Arc::new(Mutex::new(None)),
            // Java initializes `matcherRegistry` / `sessionUaGate` as final
            // fields at construction; `uaCommitListener` defaults to NoOp.
            matcher_registry: Arc::new(MatcherRegistry::new()),
            session_ua_gate,
            ua_commit_listener: Arc::new(RwLock::new(Arc::new(NoOpUaCommitListener))),
            started: Arc::new(Mutex::new(false)),
            host_agent: OnceLock::new(),
        }
    }

    // ---- lifecycle ----

    /// Mirrors Java `Controller.start` (inherited): start the event queue,
    /// re-bind the event handler, start the scheduler, mark started. Idempotent.
    pub async fn start(&self) {
        self.event_queue.start();
        // Re-bind the handler to the queue (java: eventQueue.setEventHandler).
        let handler = self.event_handler.lock().await.clone();
        if let Some(handler) = handler {
            self.event_queue.set_event_handler(handler).await;
        }
        // DuplexTaskScheduler::start takes `self: Arc<Self>`.
        Arc::clone(&self.task_scheduler).start().await;
        *self.started.lock().await = true;
    }

    /// Mirrors Java `Controller.stop` (inherited): stop the scheduler, stop the
    /// event queue, clear started.
    pub async fn stop(&self) {
        if let Some(bridge) = self.task_scheduler.session_bridge.get() {
            bridge.stop().await;
        }
        self.task_scheduler.stop().await;
        self.event_queue.stop().await;
        *self.started.lock().await = false;
    }

    async fn dispatch_input(
        &self,
        inputs: &InputEvent,
        session: &Arc<TaskScopedAgentSessionApi>,
        task_id: Option<&str>,
    ) -> Result<Option<String>, BaseError> {
        if let Some(bridge) = self.task_scheduler.session_bridge.get() {
            if let Some(id) = bridge.submit(inputs, Arc::clone(session), task_id).await? {
                return Ok(Some(id));
            }
        }
        // 显式替换的事件处理器或执行器仍通过宿主队列接收输入。
        self.event_queue
            .publish_event(
                self.card.id(),
                session.session_id(),
                ControllerEvent::Input(inputs.clone()),
            )
            .await?;
        Ok(None)
    }

    /// Auto-start if not yet started (mirrors java `if (!started) start()` in
    /// `stream` / `publish*`). Check-then-start without holding the `started`
    /// lock across `start()` (start re-locks `started`; tokio `Mutex` is not
    /// reentrant). `start()` is idempotent, so a benign race is harmless.
    async fn ensure_started(&self) {
        let needs_start = !*self.started.lock().await;
        if needs_start {
            self.start().await;
        }
    }

    // ---- event handler ----

    /// Mirrors Java `Controller.setEventHandler` (the duplex override also sets
    /// the matcher registry on a `RoutingEventHandler` and re-wires UA
    /// atomicity). Stores the handler and binds it to the event queue.
    pub async fn set_event_handler(&self, handler: Arc<dyn EventHandler>) {
        // Java `setEventHandler` override: if the handler is a
        // `RoutingEventHandler`, set its matcher registry BEFORE storing
        // (`routingHandler.setMatcherRegistry(matcherRegistry)`).
        let any_ref: &dyn std::any::Any = &*handler;
        if let Some(routing) = any_ref.downcast_ref::<RoutingEventHandler>() {
            routing.set_matcher_registry(self.matcher_registry()).await;
            // Share the controller's config cell so a late `set_config`
            // (java `Controller.setConfig` → `eventHandler.setConfig`) is
            // visible to the handler's `ParallelCoordination::is_enabled`
            // reads without a `set_config` method on the `EventHandler` trait.
            routing.share_config(self.config_arc()).await;
        }
        {
            let mut eh = self.event_handler.lock().await;
            *eh = Some(handler.clone());
        }
        self.event_queue.set_event_handler(handler).await;
        // Java: `wireUaAtomicityToRoutingHandler(this, sessionUaGate,
        // uaCommitListener)` - pushes the CURRENT listener (NoOp until
        // [`wire_ua_atomicity`] runs) onto the routing handler.
        let listener = self.ua_commit_listener().await;
        ua_support::wire_ua_atomicity_to_routing_handler(self, &self.session_ua_gate, &listener)
            .await;
    }

    /// Mirrors Java `DuplexController.wireUaAtomicity(ReactLoop)` (the instance
    /// method, called by `DuplexReActAgent.init`/`configure`). Assigns the
    /// UA commit listener from config (`UaGateListener` when UA atomicity is
    /// enabled, else `NoOp`), configures the react loop, enables checkpoint
    /// persist, and pushes the listener onto the routing handler.
    ///
    /// Java's static `DuplexControllerUaSupport.wireUaAtomicity` overload is
    /// dead (zero callers - the instance method inlines the same logic *and*
    /// assigns the field) and is not ported.
    pub async fn wire_ua_atomicity(&self, react_loop: Option<&ReactLoop>) {
        let config = self.config.read().unwrap().clone();
        let enabled = config_support::is_session_ua_atomicity_enabled(Some(&config));
        let listener: Arc<dyn UaCommitListener> = if enabled {
            Arc::new(UaGateListener::new(
                Arc::clone(&self.session_ua_gate),
                Some(Arc::new(config.clone())),
            ))
        } else {
            Arc::new(NoOpUaCommitListener)
        };
        // `this.uaCommitListener = listener`.
        self.set_ua_commit_listener(Arc::clone(&listener)).await;
        if let Some(rl) = react_loop {
            rl.configure_ua_atomicity(
                enabled,
                Some(Arc::clone(&listener)),
                if enabled {
                    Some(Arc::clone(&self.session_ua_gate))
                } else {
                    None
                },
            );
        }
        ua_support::wire_checkpoint_persist(Some(&config));
        ua_support::wire_ua_atomicity_to_routing_handler(self, &self.session_ua_gate, &listener)
            .await;
    }

    // ---- streaming entry (DuplexController.stream override) ----

    /// Mirrors Java `DuplexController.stream(InputEvent, AgentSessionApi,
    /// List<StreamMode>)`. Returns a live async stream ([`ParallelControllerStream`])
    /// the caller drains with `.next().await` (java returned a blocking
    /// `Iterator<Object>`).
    ///
    /// Dispatch is config-driven (java parity): when parallel-session-queries
    /// is enabled (the duplex default), runs [`stream_parallel`]; otherwise it
    /// falls back to [`stream_non_parallel`] (java `super.stream`). The duplex
    /// controller is a standalone struct (not a `Controller` subtype), and the
    /// base `Controller::stream` takes a single-agent `Session` by value (a
    /// different session model), so the non-parallel branch re-implements the
    /// base flow against the duplex `TaskScopedAgentSessionApi` rather than
    /// delegating to a `super.stream`.
    pub async fn stream(
        self: Arc<Self>,
        mut inputs: InputEvent,
        session: Arc<TaskScopedAgentSessionApi>,
        stream_modes: Option<Vec<crate::session::stream::StreamMode>>,
    ) -> Result<ParallelControllerStream, BaseError> {
        if let Some(ref modes) = stream_modes {
            if !modes.is_empty() {
                crate::duplexagent::stream::agent_stream_session_support::ensure_stream_modes(
                    session.get_inner(),
                    modes,
                );
            }
        }
        if !config_support::is_parallel_session_queries_enabled(Some(&*self.config.read().unwrap()))
        {
            // java: `return super.stream(inputs, session, streamModes);`
            return self.stream_non_parallel(&mut inputs, session).await;
        }
        self.stream_parallel(&mut inputs, session).await
    }

    /// Mirrors java base `Controller.stream` (the `super.stream` fallback when
    /// parallel-session-queries is disabled). Restores task-manager + UA-gate
    /// state, registers the session, subscribes, publishes the input event,
    /// emits the `all_tasks_processed` completion signal if no task is
    /// outstanding (java `emitCompletionSignalIfIdle`), and returns a
    /// [`ParallelControllerStream`] in non-parallel mode — which yields the
    /// `ALL_TASKS_PROCESSED` chunk as the terminal signal (vs the parallel
    /// path's `stream_task_id` match) and does not pin a stream ref.
    ///
    /// Takes `self: Arc<Self>` for parity with [`stream_parallel`] (the
    /// returned stream's drop-cleanup references the controller's fields via
    /// `Arc` clones).
    async fn stream_non_parallel(
        self: Arc<Self>,
        inputs: &mut InputEvent,
        session: Arc<TaskScopedAgentSessionApi>,
    ) -> Result<ParallelControllerStream, BaseError> {
        self.ensure_started().await;

        let agent_id = self.card.id().to_string();
        let session_id = session.session_id().to_string();

        // restoreTaskManagerState(session) — the UA-gate variant is parallel-
        // only (it restores the session UA gate); non-parallel just restores
        // task-manager state. save/restore use the same state keys, so the
        // parallel restore helper is a safe superset here.
        let _state_restored = {
            let cfg = self.config.read().unwrap().clone();
            ua_support::restore_task_manager_and_ua_gate(
                &cfg,
                &self.task_manager,
                &self.session_ua_gate,
                session.get_inner(),
            )
            .await
        };

        self.task_scheduler
            .register_session(&session_id, Arc::clone(&session))
            .await;

        let result: Result<ParallelControllerStream, BaseError> = async {
            self.event_queue.subscribe(&agent_id, &session_id).await?;

            // No stream_task_id stamping, no task-writer binding, no ref pin
            // (java `super.stream` does none of these — they are
            // `streamParallel`-only).

            let native_task_id = self.dispatch_input(inputs, &session, None).await?;

            // emitCompletionSignalIfIdle(session) — the scheduler helper is
            // gated on `is_parallel_session_queries_enabled` (no-op in
            // parallel), so in non-parallel mode it writes the
            // `all_tasks_processed` terminal chunk when no task is outstanding.
            if native_task_id.is_none() {
                self.task_scheduler
                    .ensure_session_completion_signal(&session_id)
                    .await;
            }

            let rx = session.take_stream_receiver().ok_or_else(|| {
                build_error(
                    StatusCode::AgentControllerRuntimeError,
                    "session stream receiver already taken",
                )
            })?;

            let mut stream = ParallelControllerStream::new_non_parallel(
                rx,
                Arc::clone(&self),
                agent_id.clone(),
                session_id.clone(),
            );
            stream.native_task_id = native_task_id;
            Ok(stream)
        }
        .await;

        match result {
            Ok(stream) => Ok(stream),
            Err(e) => {
                // Non-parallel cleanup on failure: unsubscribe + drop the
                // scheduler session (no ref was pinned). Mirrors java's
                // try/catch → cleanup(agentId, sessionId, session).
                self.event_queue().unsubscribe(&agent_id, &session_id).await;
                self.task_scheduler().remove_session(&session_id).await;
                Err(e)
            }
        }
    }

    /// Mirrors Java `streamParallel(InputEvent, AgentSessionApi)`. Starts the
    /// controller, restores TaskManager + UA-gate state, registers the session,
    /// subscribes, acquires a stream ref (pin), stamps a `stream_task_id`,
    /// binds the task writer + registers the task session, publishes the input
    /// event, takes the session stream receiver, and wraps it in a
    /// [`ParallelControllerStream`]. On any failure runs
    /// [`abort_stream_startup`] (java parity).
    ///
    /// Takes `self: Arc<Self>` because the returned [`ParallelControllerStream`]
    /// must outlive the borrow (it spawns cleanup on drop that references the
    /// controller's fields via `Arc` clones).
    async fn stream_parallel(
        self: Arc<Self>,
        inputs: &mut InputEvent,
        session: Arc<TaskScopedAgentSessionApi>,
    ) -> Result<ParallelControllerStream, BaseError> {
        self.ensure_started().await;

        let agent_id = self.card.id().to_string();
        let session_id = session.session_id().to_string();

        // restoreTaskManagerAndUaGate(this, session).
        let _state_restored = {
            let cfg = self.config.read().unwrap().clone();
            ua_support::restore_task_manager_and_ua_gate(
                &cfg,
                &self.task_manager,
                &self.session_ua_gate,
                session.get_inner(),
            )
            .await
        };

        // taskScheduler.getSessions().put(sessionId, session) (overwrite, not
        // putIfAbsent — java's Map.put semantics; the stream path is the
        // authoritative registrar for a fresh stream).
        self.task_scheduler
            .register_session(&session_id, Arc::clone(&session))
            .await;

        let mut stream_task_id_opt: Option<String> = None;
        let mut stream_ref_acquired = false;
        let result: Result<ParallelControllerStream, BaseError> = async {
            // eventQueue.subscribe(agentId, sessionId).
            self.event_queue.subscribe(&agent_id, &session_id).await?;

            // SessionStreamRefRegistry.acquire(sessionId) (pin the session
            // across sibling parallel streams / MCP async holds).
            SessionStreamRefRegistry::acquire(&session_id);
            stream_ref_acquired = true;

            // Stamp stream_task_id onto the input metadata.
            let stream_task_id = uuid::Uuid::new_v4().to_string();
            stream_task_id_opt = Some(stream_task_id.clone());
            let mut meta = inputs
                .base
                .metadata
                .as_ref()
                .and_then(|m| m.as_object().cloned())
                .unwrap_or_default();
            meta.insert(
                parallel_support::STREAM_TASK_ID_METADATA_KEY.to_string(),
                serde_json::Value::String(stream_task_id.clone()),
            );
            inputs.base.metadata = Some(serde_json::Value::Object(meta));

            // Bind stream_task_id → JNI streamCb while ACTIVE_STREAM_CB_ID is
            // still scoped (React worker later uses this for reply_id bind).
            crate::duplexagent::stream::agent_stream_session_support::notify_stream_task_bound(
                &stream_task_id,
            );

            // bindStreamTaskWriter(session, streamTaskId) + registerTaskSession.
            parallel_support::bind_stream_task_writer(&session, &stream_task_id);
            self.task_scheduler
                .register_task_session(&stream_task_id, Arc::clone(&session))
                .await;

            // eventQueue.publishEvent(agentId, session, inputs).
            let native_task_id = self
                .dispatch_input(inputs, &session, Some(&stream_task_id))
                .await?;

            // session.streamIterator() — take the single-consumer receiver.
            let rx = session.take_stream_receiver().ok_or_else(|| {
                build_error(
                    StatusCode::AgentControllerRuntimeError,
                    "session stream receiver already taken",
                )
            })?;

            let mut stream = ParallelControllerStream::new(
                rx,
                Arc::clone(&self),
                agent_id.clone(),
                session_id.clone(),
                stream_task_id,
            );
            stream.native_task_id = native_task_id;
            Ok(stream)
        }
        .await;

        match result {
            Ok(stream) => Ok(stream),
            Err(e) => {
                // abortStreamStartup(agentId, sessionId, session, taskId, streamRefAcquired).
                self.abort_stream_startup(
                    &agent_id,
                    &session_id,
                    Arc::clone(&session),
                    stream_task_id_opt.as_deref(),
                    stream_ref_acquired,
                )
                .await;
                Err(e)
            }
        }
    }

    /// Mirrors Java `abortStreamStartup`. On a parallel-stream open failure,
    /// either releases the acquired stream ref (which runs cleanup) or — when
    /// the ref was not acquired — unbinds the writer, unregisters the task
    /// session, and unsubscribes (java parity).
    async fn abort_stream_startup(
        &self,
        agent_id: &str,
        session_id: &str,
        session: Arc<TaskScopedAgentSessionApi>,
        task_id: Option<&str>,
        stream_ref_acquired: bool,
    ) {
        if stream_ref_acquired {
            // releaseStreamRef runs the full cleanup (unbind + unregister +
            // ref release + cleanup_session/cleanup_task).
            let agent_session = session.inner_arc();
            let cfg = self.config.read().unwrap().clone();
            let context_engine = Arc::clone(&self.context_engine);
            Self::release_stream_ref(
                agent_id,
                session_id,
                task_id,
                &agent_session,
                Some(&session),
                &cfg,
                &self.event_queue,
                &self.task_scheduler,
                &self.task_manager,
                &self.session_ua_gate,
                &context_engine,
            )
            .await;
            return;
        }
        // streamRef not acquired: unbind + unregister + unsubscribe.
        if let Some(tid) = task_id.filter(|s| !s.is_empty()) {
            parallel_support::unbind_stream_task_writer(&session, Some(tid));
            self.task_scheduler.unregister_task_session(tid).await;
        }
        self.event_queue.unsubscribe(agent_id, session_id).await;
    }

    // ---- matcher registry ----

    /// Mirrors Java `addMatcher(TaskMatcher)`.
    pub fn add_matcher(&self, matcher: Arc<dyn TaskMatcher>) -> &Self {
        self.matcher_registry.register_matcher(matcher);
        self
    }

    /// Mirrors Java `addMatcher(TaskMatcher, int priority)`.
    pub fn add_matcher_with_priority(&self, matcher: Arc<dyn TaskMatcher>, priority: i32) -> &Self {
        self.matcher_registry
            .register_matcher_with_priority(matcher, priority);
        self
    }

    /// Mirrors Java `removeMatcher(String)`.
    pub fn remove_matcher(&self, matcher_id: &str) -> &Self {
        self.matcher_registry.remove_matcher(matcher_id);
        self
    }

    // ---- accessors ----

    pub fn card(&self) -> &AgentCard {
        &self.card
    }

    /// The duplex config (the base config is reachable via `.base`). Mirrors
    /// Java `getConfig()` with the downcast collapsed. Returns an owned clone
    /// — the config lives behind a sync `RwLock` (so a late `set_config` is
    /// visible); a `&` borrow would tie the lifetime to the lock guard.
    pub fn config(&self) -> DuplexControllerConfig {
        self.config.read().unwrap().clone()
    }

    /// The shared config `Arc`. Used by [`set_event_handler`] to wire the
    /// `RoutingEventHandler` onto the same shared config (so a late
    /// `set_config` reaches the handler without a trait `set_config`).
    pub(crate) fn config_arc(&self) -> Arc<std::sync::RwLock<DuplexControllerConfig>> {
        Arc::clone(&self.config)
    }

    /// Mirrors java `Controller.setConfig(ControllerConfig)`: replace the
    /// controller config and re-propagate it to the event handler (java
    /// `eventHandler.setConfig(config)`) so a late `set_config` — e.g.
    /// `DuplexReActAgent` calling `controller.setConfig(flagTrueConfig)`
    /// after `setEventHandler` ran with the default flag-false config —
    /// reaches the `RoutingEventHandler` (whose
    /// `ParallelCoordination::is_enabled` reads it).
    ///
    /// The controller + `RoutingEventHandler` share the same
    /// `Arc<RwLock<DuplexControllerConfig>>` (wired in [`set_event_handler`]),
    /// so writing the shared cell here is visible to the handler without a
    /// `set_config` method on the `EventHandler` trait (java's abstract-base
    /// `setConfig` becomes this shared-cell write). The java re-propagation
    /// to `taskManager`/`eventQueue`/`taskScheduler` is intentionally a stub
    /// there (final immutable fields), and rust matches: the scheduler/event-
    /// queue hold their own config snapshots built at construction, so this
    /// does not push to them.
    pub async fn set_config(&self, config: DuplexControllerConfig) {
        *self.config.write().unwrap() = config;
    }

    pub fn ability_manager(&self) -> &Arc<DuplexAbilityManager> {
        &self.ability_manager
    }

    pub fn context_engine(&self) -> &Arc<Mutex<ContextEngine>> {
        &self.context_engine
    }

    pub fn task_manager(&self) -> Arc<AsyncTaskManager> {
        Arc::clone(&self.task_manager)
    }

    pub fn event_queue(&self) -> Arc<ParallelEventQueue> {
        Arc::clone(&self.event_queue)
    }

    pub fn task_scheduler(&self) -> Arc<DuplexTaskScheduler> {
        Arc::clone(&self.task_scheduler)
    }

    /// Read-only session lookup by id, delegating to the scheduler's sessions
    /// map. Used by the mcp.task direct-connection chain
    /// (`DuplexAbilityManager::assemble_tool_kwargs`) to resolve the owned
    /// `Arc<TaskScopedAgentSessionApi>` for an in-flight task from the session id
    /// alone (the chain only has the `&AgentSessionApi` borrow via `ctx.session`,
    /// but the spawned async MCP task must own the session handle to outlive the
    /// borrow). Returns `None` when the session is not registered with this
    /// controller's scheduler.
    pub async fn lookup_session(&self, session_id: &str) -> Option<Arc<TaskScopedAgentSessionApi>> {
        self.task_scheduler.get_session(session_id).await
    }

    /// Mirrors Java `getMatcherRegistry()` (the same shared registry the
    /// `RoutingEventHandler` is wired with).
    pub fn matcher_registry(&self) -> Arc<MatcherRegistry> {
        Arc::clone(&self.matcher_registry)
    }

    /// Mirrors Java `getSessionUaGate()`.
    pub fn session_ua_gate(&self) -> Arc<SessionUaGate> {
        Arc::clone(&self.session_ua_gate)
    }

    /// Mirrors Java `getUaCommitListener()`.
    pub async fn ua_commit_listener(&self) -> Arc<dyn UaCommitListener> {
        Arc::clone(&*self.ua_commit_listener.read().await)
    }

    /// Sets the UA commit listener (mirrors java `wireUaAtomicity`
    /// re-assigning `uaCommitListener`). The same listener is pushed onto the
    /// `RoutingEventHandler` by the UA-support chunk's
    /// `wireUaAtomicityToRoutingHandler`.
    pub async fn set_ua_commit_listener(&self, listener: Arc<dyn UaCommitListener>) {
        *self.ua_commit_listener.write().await = listener;
    }

    pub fn event_handler(&self) -> Arc<Mutex<Option<Arc<dyn EventHandler>>>> {
        Arc::clone(&self.event_handler)
    }

    // ---- task executor wiring (mirrors java `Controller.addTaskExecutor`) ----

    /// Register a pre-built task executor for a task type.
    ///
    /// Mirrors Java `Controller.addTaskExecutor(taskType, Function<deps,
    /// TaskExecutor>)`. Java threads a per-task factory closure; rust uses a
    /// pre-built `Arc<dyn DuplexTaskExecutor>` instead (the `ReActTaskExecutor`
    /// only borrows long-lived `Arc`s, so it is cheap to pre-build — see the
    /// scheduler chunk-2a rationale). Delegates to the scheduler's executor
    /// registry (the java path went through `taskScheduler
    /// .getTaskExecutorRegistry().addTaskExecutor`).
    pub async fn add_task_executor(
        &self,
        task_type: &str,
        executor: Arc<dyn crate::duplexagent::scheduler::duplex_task_executor::DuplexTaskExecutor>,
    ) {
        self.task_scheduler
            .register_executor(task_type, executor)
            .await;
    }

    // ---- invoke (mirrors java `Controller.invoke(InputEvent, AgentSessionApi)`) ----

    /// Batch execution — drain the parallel controller stream to completion
    /// and collect the chunks into a [`ControllerOutput`].
    ///
    /// Mirrors Java `Controller.invoke(InputEvent, AgentSessionApi)`, which
    /// calls `stream(inputs, session, [OUTPUT])` and collects every emitted
    /// item except the terminal `ALL_TASKS_PROCESSED` signal into a
    /// `ControllerOutput(TASK_COMPLETION, outputs)`.
    ///
    /// Rust's base `Controller::invoke`/`stream` take a concrete `Session`
    /// (the single-agent model); the duplex path uses a
    /// `TaskScopedAgentSessionApi`, and this controller is a standalone struct
    /// (no inherited `invoke`), so this drains the already-sunk
    /// [`stream_parallel`] surface. [`ParallelControllerStream::next`]
    /// already suppresses the `ALL_TASKS_PROCESSED` chunk (see its doc), so
    /// every returned chunk is collected.
    ///
    /// Takes `self: Arc<Self>` because [`stream_parallel`] does (it returns a
    /// live stream whose drop-cleanup references the controller's fields via
    /// `Arc` clones).
    pub async fn invoke(
        self: Arc<Self>,
        inputs: InputEvent,
        session: Arc<TaskScopedAgentSessionApi>,
    ) -> Result<ControllerOutput, BaseError> {
        self.ensure_started().await;
        let mut inputs = inputs;
        let mut stream = self.stream_parallel(&mut inputs, session).await?;
        let mut chunks = Vec::new();
        while let Some(chunk) = stream.next().await? {
            chunks.push(chunk);
        }
        // The stream's drop impl runs the finish-cleanup; nothing to do here.
        Ok(ControllerOutput::new(
            crate::controller::schema::event::EventType::TaskCompletion.as_str(),
            chunks,
        ))
    }

    // ---- synthetic-event publish (DuplexControllerApi backing) ----

    /// Synchronously await enqueue of a synthetic `InputEvent`, mirroring Java
    /// `publishBackgroundDelegationComplete` (enqueue completes before return
    /// to Interrupt rail so host `handoff_close` cannot race past routing).
    ///
    /// When already on a multi-thread tokio runtime, uses `block_in_place` +
    /// `Handle::block_on`. On a current-thread runtime (cannot
    /// `block_in_place`), falls back to spawn. Without any runtime handle,
    /// runs on a short-lived current-thread runtime.
    fn sync_publish(&self, session: &Arc<TaskScopedAgentSessionApi>, event: InputEvent) {
        let agent_id = self.card.id().to_string();
        let session_id = session.session_id().to_string();
        let task_scoped_session = Arc::clone(session);
        let event_queue = Arc::clone(&self.event_queue);
        let task_scheduler = Arc::clone(&self.task_scheduler);
        let event_handler = Arc::clone(&self.event_handler);
        let started = Arc::clone(&self.started);
        let config = self.config.read().unwrap().clone();
        let fut = Self::publish_synthetic_event(
            event_queue,
            task_scheduler,
            event_handler,
            started,
            config,
            agent_id,
            session_id,
            task_scoped_session,
            event,
        );
        match tokio::runtime::Handle::try_current() {
            Ok(handle) => {
                if handle.runtime_flavor() == tokio::runtime::RuntimeFlavor::CurrentThread {
                    // block_in_place panics on current-thread; spawn instead
                    // (production duplex uses the multi-thread JNI runtime).
                    handle.spawn(fut);
                } else {
                    tokio::task::block_in_place(|| {
                        handle.block_on(fut);
                    });
                }
            }
            Err(_) => match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(rt) => {
                    rt.block_on(fut);
                }
                Err(e) => {
                    log::warn!(
                        "sync_publish: no runtime handle and failed to build \
                         current-thread runtime ({e}); dropping publish"
                    );
                }
            },
        }
    }

    /// Shared body of the three publish paths: `ensure_started` ->
    /// `prepare_background_delegation_delivery` (pin + ensure-subscribed) ->
    /// `publish_event`. Mirrors java
    /// `publishBackgroundDelegationComplete` / `publishRemoteDelegationProgress`
    /// / `publishMcpAsyncTaskProgress` (which differ only in `InputEvent`
    /// construction, done by the caller).
    ///
    /// `register_session` (java `taskScheduler.getSessions().putIfAbsent`) is
    /// done right before `publish_event` below (`register_session_if_absent`):
    /// the publish path receives the `Arc<TaskScopedAgentSessionApi>` directly,
    /// so a late synthetic event (session removed after the chat stream
    /// closed) is re-registered before the handler resolves it —
    /// `RoutingEventHandler` never sees an empty session map for U*d / progress
    /// events (its `resolve_session` miss is a defensive drop only).
    async fn publish_synthetic_event(
        event_queue: Arc<ParallelEventQueue>,
        task_scheduler: Arc<DuplexTaskScheduler>,
        event_handler: Arc<Mutex<Option<Arc<dyn EventHandler>>>>,
        started: Arc<Mutex<bool>>,
        config: DuplexControllerConfig,
        agent_id: String,
        session_id: String,
        task_scoped_session: Arc<TaskScopedAgentSessionApi>,
        event: InputEvent,
    ) {
        // ensure_started (mirrors Controller.start; java: `if (!started) start()`).
        let needs_start = !*started.lock().await;
        if needs_start {
            event_queue.start();
            let handler = event_handler.lock().await.clone();
            if let Some(handler) = handler {
                event_queue.set_event_handler(handler).await;
            }
            Arc::clone(&task_scheduler).start().await;
            *started.lock().await = true;
        }

        // prepare_background_delegation_delivery: pin (only when parallel
        // same-session queries are enabled) + ensure_subscribed. The pin keeps
        // the session alive across the last user SSE close until the completion
        // round runs (mirrors java `pinBackgroundCompletionSession`).
        if config_support::is_parallel_session_queries_enabled(Some(&config)) {
            SessionStreamRefRegistry::acquire(&session_id);
            log::info!(
                "Pinned session {} for background delegation delivery, {} stream refs held",
                session_id,
                SessionStreamRefRegistry::get_ref_count(&session_id)
            );
        }
        event_queue.ensure_subscribed(&agent_id, &session_id).await;
        task_scheduler
            .register_session_if_absent(&session_id, task_scoped_session)
            .await;

        if let Err(e) = event_queue
            .publish_event(&agent_id, &session_id, ControllerEvent::Input(event))
            .await
        {
            log::error!(
                "publish_event failed for synthetic event sessionId={}: {}",
                session_id,
                e
            );
        }
    }

    // ---- background-completion pin release + session cleanup ----

    /// Mirrors Java `releaseBackgroundCompletionPin(AgentSessionApi)`. Called by
    /// the scheduler's background-completion pin releaser (wired in [`new`]).
    /// The releaser seam is a sync `Fn(&TaskScopedAgentSessionApi)` (java
    /// `Consumer`), but the rust cleanup ops are async, so the body is
    /// `tokio::spawn`ed - the scheduler does not await the cleanup (java's
    /// releaser returns void after running it).
    fn release_background_completion_pin(
        session: &TaskScopedAgentSessionApi,
        card_id: &str,
        config: &DuplexControllerConfig,
        event_queue: &Arc<ParallelEventQueue>,
        task_scheduler: &Arc<DuplexTaskScheduler>,
        task_manager: &Arc<AsyncTaskManager>,
        session_ua_gate: &Arc<SessionUaGate>,
        context_engine: &Arc<Mutex<ContextEngine>>,
    ) {
        if !config_support::is_parallel_session_queries_enabled(Some(config)) {
            return;
        }
        let session_id = session.session_id().to_string();
        let card_id = card_id.to_string();
        // The cleanup save (`saveTaskManagerStateWithUaGate`) needs the
        // `AgentSessionApi` (for `get_state`/`update_state`); thread the inner
        // session + a config clone into the spawned cleanup. The task-scoped
        // session itself is threaded too so a deferred checkpoint can be
        // flushed once the last stream ref drops.
        // Capture the task-scoped wrapper state needed by the async cleanup:
        // the inner `Arc<AgentSessionApi>` (post-run/checkpoint state lives
        // there) is enough to rebuild a task-scoped session inside the spawn
        // for the deferred-checkpoint flush (task-writer routing is not used on
        // the release path).
        let agent_session = session.inner_arc();
        let config = config.clone();
        let event_queue = Arc::clone(event_queue);
        let task_scheduler = Arc::clone(task_scheduler);
        let task_manager = Arc::clone(task_manager);
        let session_ua_gate = Arc::clone(session_ua_gate);
        let context_engine = Arc::clone(context_engine);
        tokio::spawn(async move {
            let task_scoped = TaskScopedAgentSessionApi::from_inner(Arc::clone(&agent_session));
            Self::release_stream_ref(
                &card_id,
                &session_id,
                None,
                &agent_session,
                Some(&task_scoped),
                &config,
                &event_queue,
                &task_scheduler,
                &task_manager,
                &session_ua_gate,
                &context_engine,
            )
            .await;
            log::info!(
                "Released background delegation completion pin for session {}, {} stream refs remaining",
                session_id,
                SessionStreamRefRegistry::get_ref_count(&session_id)
            );
        });
    }

    /// Mirrors Java `releaseStreamRef(agentId, sessionId, session, taskId)`.
    /// Unregisters the task session (when `task_id` is present), releases the
    /// stream ref, and - when this was the last ref - cleans up the whole
    /// session, else cleans up just the task.
    ///
    /// `unbindStreamTaskWriter(session, taskId)` needs the
    /// `TaskScopedAgentSessionApi` (held by the stream path); from the releaser
    /// path `task_id` is always `None` (no-op), so unbind lands with the stream
    /// chunk.
    async fn release_stream_ref(
        agent_id: &str,
        session_id: &str,
        task_id: Option<&str>,
        session: &AgentSessionApi,
        task_scoped_session: Option<&TaskScopedAgentSessionApi>,
        config: &DuplexControllerConfig,
        event_queue: &Arc<ParallelEventQueue>,
        task_scheduler: &Arc<DuplexTaskScheduler>,
        task_manager: &Arc<AsyncTaskManager>,
        session_ua_gate: &Arc<SessionUaGate>,
        context_engine: &Arc<Mutex<ContextEngine>>,
    ) {
        if let Some(tid) = task_id.filter(|s| !s.is_empty()) {
            // Java `releaseStreamRef` unbinds the stream task writer FIRST, then
            // unregisters the task session. The unbind needs the
            // `TaskScopedAgentSessionApi` (task-scoped writer map), which the
            // stream path holds; the background releaser passes `None` (its
            // `task_id` is always `None`, so unbind is a no-op there).
            if let Some(task_scoped) = task_scoped_session {
                parallel_support::unbind_stream_task_writer(task_scoped, Some(tid));
            }
            task_scheduler.unregister_task_session(tid).await;
        }
        let remaining = SessionStreamRefRegistry::release(session_id);
        if remaining <= 0 {
            Self::cleanup_session(
                agent_id,
                session_id,
                session,
                task_scoped_session,
                config,
                event_queue,
                task_scheduler,
                task_manager,
                session_ua_gate,
                context_engine,
            )
            .await;
            return;
        }
        Self::cleanup_task(
            agent_id,
            session_id,
            task_id,
            session,
            task_scoped_session,
            config,
            event_queue,
            task_scheduler,
            task_manager,
            session_ua_gate,
            context_engine,
        )
        .await;
    }

    /// Mirrors Java `cleanupSession(agentId, sessionId, session)`. Removes all
    /// session tasks, unsubscribes, drops the scheduler session, clears the
    /// deferred pin releases + UA gate + in-flight delegation, flushes the
    /// checkpoint.
    async fn cleanup_session(
        agent_id: &str,
        session_id: &str,
        session: &AgentSessionApi,
        task_scoped_session: Option<&TaskScopedAgentSessionApi>,
        config: &DuplexControllerConfig,
        event_queue: &Arc<ParallelEventQueue>,
        task_scheduler: &Arc<DuplexTaskScheduler>,
        task_manager: &Arc<AsyncTaskManager>,
        session_ua_gate: &Arc<SessionUaGate>,
        context_engine: &Arc<Mutex<ContextEngine>>,
    ) {
        // removeTask(TaskFilter.bySessionId(sessionId)).
        let _ = task_manager
            .remove_task(&TaskFilter::by_session_id(session_id))
            .await;
        // saveTaskManagerStateWithUaGate(this, session) - persists task-manager
        // state (+ UA gate blob) BEFORE `remove_session` clears the gate.
        ua_support::save_task_manager_state_with_ua_gate(
            config,
            task_manager,
            session_ua_gate,
            session,
        )
        .await;
        event_queue.unsubscribe(agent_id, session_id).await;
        // scheduler.getSessions().remove(sessionId).
        task_scheduler.remove_session(session_id).await;
        // duplexScheduler.clearDeferredBackgroundPinReleases(sessionId).
        task_scheduler
            .clear_deferred_background_pin_releases(session_id)
            .await;
        session_ua_gate.remove_session(session_id);
        // SessionSharedBufferLock.removeSession(sessionId) - the shared-buffer-
        // lock utility is not sunk (no rust consumer of the lock);
        // removeSession only clears an unused map entry, so it is a no-op here.
        InFlightDelegationRegistry::clear_live_session(session_id);
        // flushCheckpointIfIdle(session) - mirrors Java `cleanupSession`. A
        // deferred checkpoint (post_run with refs > 0) is completed here once
        // the last stream ref is gone; the snapshot builder aggregates the
        // session's fg + bg buffers from the shared ContextEngine (same helper
        // the execute pipeline uses). No-op when refs > 0 / not post-done /
        // no task-scoped session.
        Self::flush_checkpoint_if_idle(session_id, task_scoped_session, context_engine).await;
        log::info!(
            "Session {} completed, {} scheduler sessions remaining",
            session_id,
            task_scheduler.get_sessions().await.len()
        );
    }

    /// Mirrors Java `cleanupTask(agentId, sessionId, session, taskId)`. Removes
    /// the single task, unsubscribes, flushes the checkpoint.
    async fn cleanup_task(
        agent_id: &str,
        session_id: &str,
        task_id: Option<&str>,
        session: &AgentSessionApi,
        task_scoped_session: Option<&TaskScopedAgentSessionApi>,
        config: &DuplexControllerConfig,
        event_queue: &Arc<ParallelEventQueue>,
        task_scheduler: &Arc<DuplexTaskScheduler>,
        task_manager: &Arc<AsyncTaskManager>,
        session_ua_gate: &Arc<SessionUaGate>,
        context_engine: &Arc<Mutex<ContextEngine>>,
    ) {
        if let Some(tid) = task_id.filter(|s| !s.is_empty()) {
            // removeTask(TaskFilter.byTaskId(taskId)).
            let _ = task_manager.remove_task(&TaskFilter::by_task_id(tid)).await;
        }
        // saveTaskManagerStateWithUaGate(this, session).
        ua_support::save_task_manager_state_with_ua_gate(
            config,
            task_manager,
            session_ua_gate,
            session,
        )
        .await;
        event_queue.unsubscribe(agent_id, session_id).await;
        // flushCheckpointIfIdle - mirrors Java `cleanupTask`. Completes a
        // deferred checkpoint (refs > 0 at post_run) now that this task's
        // stream ref is released, if the stream was the last one. No-op when
        // sibling refs remain / session not task-scoped.
        Self::flush_checkpoint_if_idle(session_id, task_scoped_session, context_engine).await;
        log::info!(
            "Task {} stream released for session {}, {} scheduler sessions remaining",
            task_id.unwrap_or("none"),
            session_id,
            task_scheduler.get_sessions().await.len()
        );
    }

    /// Mirrors Java `flushCheckpointIfIdle(session)` (the `TaskScopedAgentSessionApi`
    /// branch): when the last stream ref has been released (refs == 0) and a
    /// post_run already ran (post-done), persist the session's message snapshot
    /// — the deferred half of the background-checkpoint `postRun` split. The
    /// snapshot aggregates the session's foreground + background-task buffers
    /// from the shared [`ContextEngine`] (same builder the execute pipeline's
    /// `postRunBackgroundCheckpoint` uses). No-op when the session is not
    /// task-scoped or the flush guard fails.
    async fn flush_checkpoint_if_idle(
        session_id: &str,
        task_scoped_session: Option<&TaskScopedAgentSessionApi>,
        context_engine: &Arc<Mutex<ContextEngine>>,
    ) {
        let Some(task_session) = task_scoped_session else {
            return;
        };
        let snapshot = {
            let ce = context_engine.lock().await;
            let mut messages: Vec<BaseMessage> = Vec::new();
            if let Some(fg) = ce.get_context(session_id) {
                messages.extend_from_slice(fg.get_messages());
            }
            SessionSnapshot::from_messages(&messages)
        };
        let builder: Arc<dyn Fn() -> SessionSnapshot + Send + Sync> =
            Arc::new(move || snapshot.clone());
        if let Err(e) = task_session.flush_checkpoint_if_idle(builder).await {
            log::error!(
                "flush_checkpoint_if_idle failed sessionId={}: {}",
                session_id,
                e
            );
        }
    }
}

// ---------------------------------------------------------------------------
// ParallelControllerStream — the stream-seam iterator (java's
// ParallelControllerStreamIterator). Wraps the session stream receiver,
// applies the parallel-path terminal-chunk detection + suppression, and runs
// `release_stream_ref` on end / drop.
// ---------------------------------------------------------------------------

/// Live async stream returned by [`DuplexController::stream`]. Mirrors java's
/// `ParallelControllerStreamIterator implements Iterator<Object>, AutoCloseable`.
///
/// Java's iterator blocks on `delegate.hasNext()`/`next()` (a blocking queue
/// `take()`). The rust equivalent is an async pull: the caller drives the
/// stream with `next().await`, which awaits the session's `mpsc::Receiver`.
/// Terminal-chunk detection (`should_end_controller_stream` /
/// `should_suppress_stream_chunk`) and ref-release (`release_stream_ref`) are
/// preserved from java. `Drop` runs `finish_stream` (java `close()`), spawning
/// the async cleanup since `Drop` cannot await.
/// One item yielded by [`ParallelControllerStream::next_frame`], preserving the
/// java `Iterator<Object>` element identity.
///
/// Java's `ParallelControllerStreamIterator` yields `Object`: a
/// `ControllerOutputChunk` for controller frames and the raw `OutputSchema` for
/// everything else. Downstream consumers branch on the runtime type
/// (`instanceof`), so collapsing both into one rust type loses information the
/// demo depends on.
#[derive(Debug, Clone, PartialEq)]
pub enum StreamFrame {
    /// A real `controller_output` frame, parsed into its typed chunk.
    Chunk(ControllerOutputChunk),
    /// Any other frame (`llm_output`, `agent_stream_event`, …) kept verbatim.
    Raw(OutputSchema),
}

impl StreamFrame {
    /// Flatten into a `ControllerOutputChunk`, wrapping a raw frame the way
    /// [`ParallelControllerStream::next`] historically did. Callers that must
    /// distinguish the two shapes should match on the enum instead.
    pub fn into_chunk(self) -> ControllerOutputChunk {
        match self {
            StreamFrame::Chunk(c) => c,
            StreamFrame::Raw(schema) => ControllerOutputChunk::new(
                schema.index,
                crate::controller::schema::controller_output::ControllerOutputPayload {
                    type_: schema.type_.clone(),
                    data: vec![crate::controller::schema::data_frame::DataFrame::json(
                        schema.payload,
                    )],
                    metadata: None,
                },
            ),
        }
    }
}

pub struct ParallelControllerStream {
    /// The session stream receiver (taken out of the writer manager — single
    /// consumer). Wrapped in `ReceiverStream` for `StreamExt`.
    rx: tokio_stream::wrappers::ReceiverStream<OutputSchema>,
    controller: Arc<DuplexController>,
    agent_id: String,
    session_id: String,
    stream_task_id: String,
    /// Whether this stream runs in parallel mode (java
    /// `isParallelSessionQueriesEnabled`). The parallel path suppresses the
    /// `ALL_TASKS_PROCESSED` chunk and ends on a `task_completion`/`task_interaction`/
    /// `task_failed` chunk whose `task_id` matches `stream_task_id`; the
    /// non-parallel path (java `super.stream` fallback) yields the
    /// `ALL_TASKS_PROCESSED` chunk as the terminal signal and does not pin a
    /// stream ref.
    parallel: bool,
    /// Buffered next item (java `nextItem`). `None` = not yet fetched.
    next_item: Option<ControllerOutputChunk>,
    /// Whether the stream has ended (java `done`).
    done: bool,
    /// Whether the buffered item is the terminal chunk — yield it once, then
    /// finish (java `finishAfterNext`).
    finish_after_next: bool,
    native_task_id: Option<String>,
}

impl ParallelControllerStream {
    pub(crate) fn new(
        rx: tokio::sync::mpsc::Receiver<OutputSchema>,
        controller: Arc<DuplexController>,
        agent_id: String,
        session_id: String,
        stream_task_id: String,
    ) -> Self {
        Self::with_mode(rx, controller, agent_id, session_id, stream_task_id, true)
    }

    /// Build a stream in non-parallel mode (java `super.stream` fallback). The
    /// `stream_task_id` is unused (empty); the terminal signal is the
    /// `ALL_TASKS_PROCESSED` chunk, and no stream ref is pinned.
    pub(crate) fn new_non_parallel(
        rx: tokio::sync::mpsc::Receiver<OutputSchema>,
        controller: Arc<DuplexController>,
        agent_id: String,
        session_id: String,
    ) -> Self {
        Self::with_mode(rx, controller, agent_id, session_id, String::new(), false)
    }

    fn with_mode(
        rx: tokio::sync::mpsc::Receiver<OutputSchema>,
        controller: Arc<DuplexController>,
        agent_id: String,
        session_id: String,
        stream_task_id: String,
        parallel: bool,
    ) -> Self {
        Self {
            rx: tokio_stream::wrappers::ReceiverStream::new(rx),
            controller,
            agent_id,
            session_id,
            stream_task_id,
            parallel,
            next_item: None,
            done: false,
            finish_after_next: false,
            native_task_id: None,
        }
    }

    /// Mirrors java `hasNext()` + `next()` combined into one async pull.
    /// Returns the next chunk to yield, or `Ok(None)` when the stream has ended
    /// (terminal chunk yielded or END_FRAME / channel close seen).
    ///
    /// Per java: each frame is converted to a `ControllerOutputChunk`;
    /// `should_suppress_stream_chunk` chunks are skipped; a
    /// `should_end_controller_stream` chunk is yielded once then ends the
    /// stream; the terminal `ALL_TASKS_PROCESSED` is never yielded (it ends the
    /// stream without a final chunk on the parallel path — suppressed).
    ///
    /// Convenience wrapper over [`Self::next_frame`] that flattens a raw
    /// (non-controller) frame into the synthetic wrapper chunk. Consumers that
    /// need java's frame-identity contract must use `next_frame` instead — see
    /// its doc comment.
    pub async fn next(&mut self) -> Result<Option<ControllerOutputChunk>, BaseError> {
        Ok(self.next_frame().await?.map(StreamFrame::into_chunk))
    }

    /// Frame-preserving pull: mirrors java `ParallelControllerStreamIterator`,
    /// which only rebuilds items that already *are* `ControllerOutputChunk`
    /// (`if (item instanceof ControllerOutputChunk chunk)`) and passes every
    /// other item through untouched (`nextItem = item`).
    ///
    /// The distinction is load-bearing at the demo boundary:
    /// `SystemAgentService.extractClientStreamEvent` drops raw `llm_output`
    /// frames with `rawChunk instanceof OutputSchema && "llm_output".equals(...)`
    /// so a round's token deltas never become an SSE `message` bubble on their
    /// own — the visible bubble comes from `AgentStreamEvent` only. Flattening
    /// every frame into a `ControllerOutputChunk` (as [`Self::next`] does)
    /// defeats that `instanceof` and surfaces the background-completion round
    /// as a spurious `System Agent` bubble.
    pub async fn next_frame(&mut self) -> Result<Option<StreamFrame>, BaseError> {
        if self.done {
            return Ok(None);
        }
        // Yield a buffered item from a prior `next_frame()` call that detected
        // the terminal chunk (java `nextItem != null`). Only controller chunks
        // are ever buffered (the terminal-chunk check requires one).
        if let Some(item) = self.next_item.take() {
            if self.finish_after_next {
                self.finish_after_next = false;
                self.finish_stream().await;
            }
            return Ok(Some(StreamFrame::Chunk(item)));
        }

        use futures::StreamExt;
        loop {
            match self.rx.next().await {
                Some(schema) => {
                    // Non-controller frames (e.g. `llm_output` deltas) stay raw
                    // — java yields the `OutputSchema` untouched, and the
                    // suppress / terminal checks below only ever match
                    // controller chunks.
                    let chunk = match ControllerOutputChunk::from_output_schema(&schema) {
                        Some(c) => c,
                        None => return Ok(Some(StreamFrame::Raw(schema))),
                    };
                    // Suppress ALL_TASKS_PROCESSED on the parallel path.
                    if parallel_support::should_suppress_stream_chunk(&chunk, self.parallel) {
                        continue;
                    }
                    // Terminal chunk for this stream_task_id (parallel) or the
                    // ALL_TASKS_PROCESSED signal (non-parallel): yield once,
                    // then finish on the NEXT call (java `finishAfterNext`).
                    if parallel_support::should_end_controller_stream(
                        &chunk,
                        Some(&self.stream_task_id),
                        self.parallel,
                    ) {
                        log::info!(
                            "Controller stream completed for session {} task {}",
                            self.session_id,
                            self.stream_task_id
                        );
                        // java returns true here; the caller's next `next()`
                        // call yields the buffered terminal chunk and finishes.
                        // To match the "yield the terminal chunk then end"
                        // contract in a single combined pull, yield it now.
                        self.finish_after_next = false;
                        self.finish_stream().await;
                        return Ok(Some(StreamFrame::Chunk(chunk)));
                    }
                    return Ok(Some(StreamFrame::Chunk(chunk)));
                }
                None => {
                    // END_FRAME / channel close.
                    self.finish_stream().await;
                    return Ok(None);
                }
            }
        }
    }

    /// Mirrors java `finishStream` (idempotent). Parallel path: releases the
    /// stream ref (which runs cleanup_session / cleanup_task depending on
    /// remaining refs). Non-parallel path: skips the ref (none was pinned) and
    /// runs `cleanup_session` directly (java `Controller.cleanup`). Safe to
    /// call multiple times — guarded by `done`.
    async fn finish_stream(&mut self) {
        if self.done {
            return;
        }
        self.done = true;
        // The cleanup needs the `AgentSessionApi` (for save/get_state). The
        // task-scoped session was registered in `stream_parallel` /
        // `stream_non_parallel` and is resolved from the scheduler by
        // session_id; `release_stream_ref` / `cleanup_session` takes the
        // inner `AgentSessionApi`.
        let controller = Arc::clone(&self.controller);
        let agent_id = self.agent_id.clone();
        let session_id = self.session_id.clone();
        let stream_task_id = self.stream_task_id.clone();
        let parallel = self.parallel;
        tokio::spawn(async move {
            Self::run_finish_cleanup(
                &controller,
                &agent_id,
                &session_id,
                &stream_task_id,
                parallel,
            )
            .await;
        });
    }

    /// Shared cleanup body for `finish_stream` (awaited) and `Drop` (spawned).
    ///
    /// Parallel path: resolve the task-scoped session from the scheduler, release
    /// the stream ref (which unbinds + unregisters + runs
    /// cleanup_session/cleanup_task). If the session is gone, fall back to a
    /// ref release + unsubscribe so counts don't leak (documented divergence
    /// from java, where the session is always live in the stream path).
    ///
    /// Non-parallel path (java `Controller.cleanup`): no ref was pinned, so
    /// skip the ref release and run `cleanup_session` directly (remove tasks +
    /// save task-manager state + unsubscribe + drop the scheduler session).
    async fn run_finish_cleanup(
        controller: &Arc<DuplexController>,
        agent_id: &str,
        session_id: &str,
        stream_task_id: &str,
        parallel: bool,
    ) {
        let scheduler = controller.task_scheduler();
        let task_scoped = scheduler.resolve_session(session_id).await;
        let agent_session = match task_scoped {
            Some(ref cp) => cp.inner_arc(),
            None => {
                log::warn!(
                    "ParallelControllerStream: session {} not found on finish; \
                     cleanup limited to ref release",
                    session_id
                );
                // Parallel path pinned a ref; release it. Non-parallel never
                // pinned one, so skip (release would under-count).
                if parallel {
                    let remaining = SessionStreamRefRegistry::release(session_id);
                    if remaining <= 0 {
                        controller
                            .event_queue()
                            .unsubscribe(agent_id, session_id)
                            .await;
                    }
                } else {
                    controller
                        .event_queue()
                        .unsubscribe(agent_id, session_id)
                        .await;
                }
                return;
            }
        };
        let config = controller.config().clone();
        let context_engine = Arc::clone(controller.context_engine());
        if parallel {
            DuplexController::release_stream_ref(
                agent_id,
                session_id,
                Some(stream_task_id),
                &agent_session,
                task_scoped.as_deref(),
                &config,
                &controller.event_queue(),
                &controller.task_scheduler(),
                &controller.task_manager(),
                &controller.session_ua_gate(),
                &context_engine,
            )
            .await;
        } else {
            // Non-parallel: no ref was pinned. Run the session cleanup directly
            // (java `Controller.cleanup`: remove tasks + save state +
            // unsubscribe + drop scheduler session). The extra parallel-only
            // state (deferred pins / UA gate / in-flight delegation) is empty
            // in non-parallel mode, so cleanup_session's clears are no-ops.
            DuplexController::cleanup_session(
                agent_id,
                session_id,
                &agent_session,
                task_scoped.as_deref(),
                &config,
                &controller.event_queue(),
                &controller.task_scheduler(),
                &controller.task_manager(),
                &controller.session_ua_gate(),
                &context_engine,
            )
            .await;
        }
    }
}

impl Drop for ParallelControllerStream {
    fn drop(&mut self) {
        // java `close()` → finishStream. The async cleanup is spawned (Drop
        // cannot await). If the stream already finished (`done`), this is a
        // no-op.
        if self.done {
            return;
        }
        if let (Some(id), Some(bridge)) = (
            self.native_task_id.as_deref(),
            self.controller.task_scheduler.session_bridge.get(),
        ) {
            bridge.cancel(id, "stream dropped");
        }
        self.done = true;
        let controller = Arc::clone(&self.controller);
        let agent_id = self.agent_id.clone();
        let session_id = self.session_id.clone();
        let stream_task_id = self.stream_task_id.clone();
        let parallel = self.parallel;
        tokio::spawn(async move {
            Self::run_finish_cleanup(
                &controller,
                &agent_id,
                &session_id,
                &stream_task_id,
                parallel,
            )
            .await;
        });
    }
}

impl DuplexControllerApi for DuplexController {
    fn host_agent(&self) -> Option<Arc<dyn DuplexHostAgent>> {
        DuplexController::host_agent(self)
    }

    fn config(&self) -> DuplexControllerConfig {
        DuplexController::config(self)
    }

    fn publish_background_delegation_complete(
        &self,
        session: &Arc<TaskScopedAgentSessionApi>,
        payload: &BackgroundDelegationCompletionPayload,
        query_formatter: Option<&dyn BackgroundCompletionQueryFormatter>,
    ) {
        let event = BackgroundDelegationCompletionPayload::to_input_event_with_formatter(
            payload,
            query_formatter,
        );
        // Java enqueues synchronously before returning to Interrupt rail;
        // await enqueue here so host handoff_close cannot race past U*d routing.
        self.sync_publish(session, event);
    }

    fn publish_remote_delegation_progress(
        &self,
        session: &Arc<TaskScopedAgentSessionApi>,
        payload: &RemoteDelegationProgressPayload,
        query_formatter: Option<&dyn RemoteDelegationProgressQueryFormatter>,
    ) {
        let event = RemoteDelegationProgressPayload::to_input_event_with_formatter(
            payload,
            query_formatter,
        );
        // Java `publishRemoteDelegationProgress` enqueues synchronously (pin +
        // subscribe + register inside the enqueue). Await it here so a late
        // synthetic progress event is pinned/subscribed before the caller
        // continues — a fire-and-forget spawn opened a race where the session
        // could be torn down before pin/register ran.
        self.sync_publish(session, event);
    }

    fn publish_mcp_async_task_progress(
        &self,
        session: &Arc<TaskScopedAgentSessionApi>,
        payload: &McpAsyncTaskProgressPayload,
        query_formatter: Option<&dyn McpAsyncTaskProgressQueryFormatter>,
    ) {
        let event =
            McpAsyncTaskProgressPayload::to_input_event_with_formatter(payload, query_formatter);
        // Same synchronous-enqueue contract as `publishBackgroundDelegationComplete`
        // / `publishRemoteDelegationProgress` (Java enqueues before returning).
        self.sync_publish(session, event);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::context_engine_config::ContextEngineConfig;
    use crate::controller::config::ControllerConfig;
    use crate::controller::modules::event_handler::EventHandlerInput;
    use crate::duplexagent::matcher::match_context::MatchContext;
    use crate::duplexagent::matcher::AbstractTaskMatcher;
    use crate::models::ToolCall;
    use crate::agent_base::ability::AbilityManager;
    use async_trait::async_trait;
    use serde_json::{json, Value};
    use std::sync::Mutex as StdMutex;
    use tokio::sync::oneshot;

    // Imports for the RoutingEventHandler downcast integration test (UA-support
    // chunk).
    use crate::common::exception::BaseError;
    use crate::duplexagent::base::DuplexHostAgent;
    use crate::duplexagent::react::react_loop::ReactLoop;
    use crate::duplexagent::react::react_runtime_config::ReactRuntimeConfig;
    use crate::duplexagent::scheduler::routing_event_handler::RoutingEventHandler;
    use crate::duplexagent::schema::synthetic_ta_content::{
        DefaultInFlightPlaceholderFormatter, InFlightPlaceholderFormatter,
    };
    use crate::models::{
        AssistantMessage, AssistantMessageChunk, BaseModelClient, Model, ModelClientConfig,
    };
    use crate::tools::tool_info::ToolInfo;
    use crate::agent_base::react_config::ReActConfig;
    use futures::stream::Stream;
    use std::pin::Pin;

    fn make_config() -> DuplexControllerConfig {
        DuplexControllerConfig::new(ControllerConfig::default())
    }

    async fn make_controller() -> DuplexController {
        DuplexController::new(
            AgentCard::new("duplex-1", "Duplex", "test duplex controller"),
            make_config(),
            Arc::new(DuplexAbilityManager::new()),
            ContextEngine::new(ContextEngineConfig::default()),
        )
        .await
    }

    /// Minimal `TaskMatcher` for registry CRUD tests (mirrors `DummyMatcher`).
    struct StubMatcher {
        base: AbstractTaskMatcher,
    }

    impl TaskMatcher for StubMatcher {
        fn get_priority(&self) -> i32 {
            self.base.priority()
        }
        fn get_matcher_id(&self) -> &str {
            self.base.matcher_id()
        }
        fn match_query(
            &self,
            _query: &str,
            _context: &MatchContext,
        ) -> crate::duplexagent::matcher::MatchResult {
            self.base.no_match()
        }
        fn build_tool_calls(
            &self,
            _result: &crate::duplexagent::matcher::MatchResult,
            _context: &MatchContext,
            _task: &crate::controller::task::Task,
        ) -> Vec<ToolCall> {
            vec![]
        }
    }

    fn stub_matcher(id: &str) -> Arc<dyn TaskMatcher> {
        Arc::new(StubMatcher {
            base: AbstractTaskMatcher::new(id, 0),
        })
    }

    struct NoOpEventHandler;

    #[async_trait]
    impl EventHandler for NoOpEventHandler {
        async fn handle_input(&self, _input: EventHandlerInput) -> Option<Value> {
            None
        }
        async fn handle_task_interaction(&self, _input: EventHandlerInput) -> Option<Value> {
            None
        }
        async fn handle_task_completion(&self, _input: EventHandlerInput) -> Option<Value> {
            None
        }
        async fn handle_task_failed(&self, _input: EventHandlerInput) -> Option<Value> {
            None
        }
        async fn handle_follow_up(&self, _input: EventHandlerInput) -> Option<Value> {
            None
        }
    }

    #[tokio::test]
    async fn new_wires_the_trio_and_accessors() {
        let ctrl = make_controller().await;
        assert_eq!(ctrl.card().id(), "duplex-1");
        // The trio is wired: scheduler + event queue + task manager share the
        // same Arcs the controller holds.
        assert!(ctrl.task_scheduler().is_running() == false);
        assert!(!ctrl.event_queue().is_running());
        // Config is the duplex config (base reachable via .base); the duplex
        // default task type defaults to gold's "default_task_type".
        assert_eq!(ctrl.config().default_task_type(), "default_task_type");
        // Matcher registry + session UA gate are constructed (non-empty identity).
        assert_eq!(ctrl.matcher_registry().size(), 0);
        assert_eq!(ctrl.matcher_registry().get_matchers().len(), 0);
    }

    #[tokio::test]
    async fn start_stop_lifecycle() {
        let ctrl = make_controller().await;
        assert!(!ctrl.event_queue().is_running());
        assert!(!ctrl.task_scheduler().is_running());

        ctrl.start().await;
        assert!(ctrl.event_queue().is_running());
        assert!(ctrl.task_scheduler().is_running());

        ctrl.stop().await;
        assert!(!ctrl.event_queue().is_running());
        assert!(!ctrl.task_scheduler().is_running());
    }

    #[tokio::test]
    async fn ensure_started_is_idempotent() {
        let ctrl = make_controller().await;
        ctrl.ensure_started().await;
        assert!(ctrl.event_queue().is_running());
        // Second call must not panic / double-start.
        ctrl.ensure_started().await;
        assert!(ctrl.event_queue().is_running());
    }

    #[tokio::test]
    async fn set_event_handler_stores_and_binds_to_queue() {
        let ctrl = make_controller().await;
        ctrl.set_event_handler(Arc::new(NoOpEventHandler)).await;
        // Stored on the controller.
        assert!(ctrl.event_handler().lock().await.is_some());
    }

    #[tokio::test]
    async fn matcher_crud_registers_and_removes() {
        let ctrl = make_controller().await;
        let registry = ctrl.matcher_registry();
        assert_eq!(registry.size(), 0);

        ctrl.add_matcher(stub_matcher("m1"));
        assert_eq!(registry.size(), 1);
        assert!(registry.get_matcher_by_id("m1").is_some());

        // Chaining works (returns &Self).
        ctrl.add_matcher(stub_matcher("m2"))
            .add_matcher_with_priority(stub_matcher("m3"), 5);
        assert_eq!(registry.size(), 3);

        ctrl.remove_matcher("m1");
        assert_eq!(registry.size(), 2);
        assert!(registry.get_matcher_by_id("m1").is_none());
    }

    // ---- Chunk 2: publish (DuplexControllerApi) ----

    /// `EventHandler` that signals a oneshot channel on the first
    /// `handle_input`, so a test can observe the fire-and-forget publish spawn
    /// dispatching the synthetic event.
    struct SignalingHandler {
        tx: StdMutex<Option<oneshot::Sender<()>>>,
    }

    #[async_trait]
    impl EventHandler for SignalingHandler {
        async fn handle_input(&self, _input: EventHandlerInput) -> Option<Value> {
            if let Some(tx) = self.tx.lock().unwrap().take() {
                let _ = tx.send(());
            }
            None
        }
        async fn handle_task_interaction(&self, _input: EventHandlerInput) -> Option<Value> {
            None
        }
        async fn handle_task_completion(&self, _input: EventHandlerInput) -> Option<Value> {
            None
        }
        async fn handle_task_failed(&self, _input: EventHandlerInput) -> Option<Value> {
            None
        }
        async fn handle_follow_up(&self, _input: EventHandlerInput) -> Option<Value> {
            None
        }
    }

    #[tokio::test]
    async fn config_returns_duplex_config() {
        let ctrl = make_controller().await;
        // The DuplexControllerApi config() returns the duplex config (base
        // reachable via .base); default task type defaults to gold's value.
        assert_eq!(ctrl.config().default_task_type(), "default_task_type");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn publish_background_delegation_complete_dispatches_synthetic_event() {
        let ctrl = make_controller().await;
        let session = Arc::new(TaskScopedAgentSessionApi::from_inner(Arc::new(
            AgentSessionApi::with_id(Some("pub-sid")),
        )));
        let agent_id = ctrl.card().id().to_string();
        // Subscribe so publish_event has a topic to dispatch to.
        ctrl.event_queue()
            .subscribe(&agent_id, "pub-sid")
            .await
            .unwrap();
        let (tx, rx) = oneshot::channel();
        ctrl.set_event_handler(Arc::new(SignalingHandler {
            tx: StdMutex::new(Some(tx)),
        }))
        .await;

        // The controller's publish does NOT check is_background_completion_event_enabled
        // (the publisher does that before calling); call the trait method directly.
        let payload = BackgroundDelegationCompletionPayload::new("call-1", "search")
            .with_tool_result(json!({"output": "done"}));
        ctrl.publish_background_delegation_complete(&session, &payload, None);

        // publish awaits enqueue (Java parity); the handler still runs async.
        tokio::time::timeout(std::time::Duration::from_secs(2), rx)
            .await
            .expect("publish should dispatch the synthetic event within 2s")
            .expect("signal channel should not be dropped");

        // Cleanup the background scheduler loop the spawn may have started.
        ctrl.stop().await;
    }

    // ---- Chunk 3: background-completion pin release + session cleanup ----

    /// Build a task-scoped (`Cockpit`) session wrapping a plain
    /// [`AgentSessionApi`] for cleanup tests.
    fn task_scoped_session(session_id: &str) -> Arc<TaskScopedAgentSessionApi> {
        Arc::new(TaskScopedAgentSessionApi::from_inner(Arc::new(
            AgentSessionApi::with_id(Some(session_id)),
        )))
    }

    #[tokio::test]
    async fn release_stream_ref_cleans_up_session_when_last_ref() {
        let ctrl = make_controller().await;
        let agent_id = ctrl.card().id().to_string();
        let session_id = "cleanup-sid";
        // Acquire two stream refs (pin the session twice).
        SessionStreamRefRegistry::acquire(session_id);
        SessionStreamRefRegistry::acquire(session_id);
        assert_eq!(SessionStreamRefRegistry::get_ref_count(session_id), 2);
        // Register the session so cleanup_session can remove it.
        ctrl.task_scheduler()
            .register_session(session_id, task_scoped_session(session_id))
            .await;
        let eq = ctrl.event_queue();
        let ts = ctrl.task_scheduler();
        let tm = ctrl.task_manager();
        let gate = ctrl.session_ua_gate();
        let config = ctrl.config().clone();
        let context_engine = Arc::clone(ctrl.context_engine());
        let session = AgentSessionApi::with_id(Some(session_id));

        // First release: remaining=1 -> cleanup_task (session stays pinned).
        DuplexController::release_stream_ref(
            &agent_id,
            session_id,
            None,
            &session,
            None,
            &config,
            &eq,
            &ts,
            &tm,
            &gate,
            &context_engine,
        )
        .await;
        assert_eq!(SessionStreamRefRegistry::get_ref_count(session_id), 1);
        assert!(ts.get_sessions().await.contains(&session_id.to_string()));

        // Second release: remaining=0 -> cleanup_session (session removed).
        DuplexController::release_stream_ref(
            &agent_id,
            session_id,
            None,
            &session,
            None,
            &config,
            &eq,
            &ts,
            &tm,
            &gate,
            &context_engine,
        )
        .await;
        assert_eq!(SessionStreamRefRegistry::get_ref_count(session_id), 0);
        assert!(!ts.get_sessions().await.contains(&session_id.to_string()));
    }

    #[tokio::test]
    async fn release_background_completion_pin_spawns_cleanup() {
        let ctrl = make_controller().await;
        let agent_id = ctrl.card().id().to_string();
        let session_id = "pin-sid";
        let config = ctrl.config().clone();
        SessionStreamRefRegistry::acquire(session_id);
        assert_eq!(SessionStreamRefRegistry::get_ref_count(session_id), 1);
        let task_scoped = task_scoped_session(session_id);
        ctrl.task_scheduler()
            .register_session(session_id, Arc::clone(&task_scoped))
            .await;
        let eq = ctrl.event_queue();
        let ts = ctrl.task_scheduler();
        let tm = ctrl.task_manager();
        let gate = ctrl.session_ua_gate();
        let context_engine = Arc::clone(ctrl.context_engine());

        // The releaser is a sync closure that spawns the async cleanup.
        DuplexController::release_background_completion_pin(
            &*task_scoped,
            &agent_id,
            &config,
            &eq,
            &ts,
            &tm,
            &gate,
            &context_engine,
        );

        // The cleanup is fire-and-forget; poll for the pin release + session
        // removal.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        loop {
            if SessionStreamRefRegistry::get_ref_count(session_id) == 0 {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "pin not released within 2s"
            );
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        assert!(!ts.get_sessions().await.contains(&session_id.to_string()));
    }

    #[tokio::test]
    async fn release_background_completion_pin_noop_when_parallel_disabled() {
        let mut config = make_config();
        config.set_allow_parallel_session_queries(false);
        let ctrl = DuplexController::new(
            AgentCard::new("duplex-np", "Duplex", "no parallel"),
            config,
            Arc::new(DuplexAbilityManager::new()),
            ContextEngine::new(ContextEngineConfig::default()),
        )
        .await;
        let session_id = "np-sid";
        SessionStreamRefRegistry::acquire(session_id);
        let eq = ctrl.event_queue();
        let ts = ctrl.task_scheduler();
        let tm = ctrl.task_manager();
        let gate = ctrl.session_ua_gate();
        let context_engine = Arc::clone(ctrl.context_engine());
        DuplexController::release_background_completion_pin(
            &*task_scoped_session(session_id),
            "duplex-np",
            &ctrl.config(),
            &eq,
            &ts,
            &tm,
            &gate,
            &context_engine,
        );
        // Parallel disabled -> guard returns before spawning; ref unchanged.
        assert_eq!(SessionStreamRefRegistry::get_ref_count(session_id), 1);
    }

    // ---- Chunk 4: UA-support (wire_ua_atomicity + setEventHandler wiring) ----

    #[tokio::test]
    async fn wire_ua_atomicity_sets_gate_listener_when_enabled() {
        let mut config = make_config();
        config.set_enable_session_ua_atomicity(true);
        let ctrl = DuplexController::new(
            AgentCard::new("duplex-ua", "Duplex", "ua"),
            config,
            Arc::new(DuplexAbilityManager::new()),
            ContextEngine::new(ContextEngineConfig::default()),
        )
        .await;
        let gate = ctrl.session_ua_gate();
        let turn = gate.register_turn("s1");
        // No event handler set -> wire_ua_atomicity_to_routing_handler is a
        // no-op; the listener is still assigned on the controller.
        ctrl.wire_ua_atomicity(None).await;
        let listener = ctrl.ua_commit_listener().await;
        listener.on_ua_pair_committed("s1", turn);
        // UaGateListener marks first A -> last_completed == turn.
        let blob = gate.export_state("s1");
        assert_eq!(blob["last_completed"].as_i64(), Some(turn as i64));
    }

    #[tokio::test]
    async fn wire_ua_atomicity_sets_noop_when_disabled() {
        let ctrl = make_controller().await; // UA atomicity off by default
        let gate = ctrl.session_ua_gate();
        let turn = gate.register_turn("s1");
        ctrl.wire_ua_atomicity(None).await;
        let listener = ctrl.ua_commit_listener().await;
        listener.on_ua_pair_committed("s1", turn);
        // NoOp listener -> gate untouched (last_completed stays -1).
        let blob = gate.export_state("s1");
        assert_eq!(blob["last_completed"].as_i64(), Some(-1));
    }

    /// Stub `BaseModelClient` for the RoutingEventHandler integration test
    /// (mirrors `routing_event_handler` tests' `StubPlanClient`). Never invoked
    /// - the loop is only constructed, not run.
    struct StubPlanClient {
        response: AssistantMessage,
    }

    #[async_trait]
    impl BaseModelClient for StubPlanClient {
        async fn invoke(
            &self,
            _model: &str,
            _messages: &[crate::models::BaseMessage],
            _tools: Option<&[ToolInfo]>,
        ) -> Result<AssistantMessage, BaseError> {
            Ok(self.response.clone())
        }
        fn stream(
            &self,
            _model: &str,
            _messages: &[crate::models::BaseMessage],
            _tools: Option<&[ToolInfo]>,
        ) -> Pin<Box<dyn Stream<Item = Result<AssistantMessageChunk, BaseError>> + Send>> {
            Box::pin(futures::stream::empty())
        }
    }

    fn loop_with_stub_model() -> ReactLoop {
        let cfg = ReactRuntimeConfig::new(ReActConfig::new(), "system prompt");
        let model = Model::with_client(
            Box::new(StubPlanClient {
                response: AssistantMessage::new("stub-plan"),
            }),
            ModelClientConfig::new("OpenAI", "stub", "https://stub/v1"),
            None,
        );
        ReactLoop::with_model(cfg, model)
    }

    /// Minimal `DuplexHostAgent` for the RoutingEventHandler integration test
    /// (mirrors `routing_event_handler` tests' `StubHost`).
    struct StubHost {
        ability: BaseAbilityManager,
        card: AgentCard,
        formatter: DefaultInFlightPlaceholderFormatter,
    }

    impl DuplexHostAgent for StubHost {
        fn get_duplex_controller(
            &self,
        ) -> Option<&dyn crate::duplexagent::base::DuplexControllerApi> {
            None
        }
        fn get_ability_manager(&self) -> &dyn AbilityManager {
            &self.ability
        }
        fn get_card(&self) -> &AgentCard {
            &self.card
        }
        fn get_in_flight_placeholder_formatter(&self) -> &dyn InFlightPlaceholderFormatter {
            &self.formatter
        }
        fn publish_background_completion_as_async_summary(&self) -> bool {
            false
        }
    }

    /// Build a `RoutingEventHandler` wired to the controller's trio (mirrors
    /// `routing_event_handler` tests' `make_handler`, minus the registered
    /// session - not needed for the wiring assertions).
    async fn make_routing_handler(
        ctrl: &DuplexController,
    ) -> (RoutingEventHandler, Arc<ReactLoop>) {
        let cfg = ctrl.config().clone();
        let tm = ctrl.task_manager();
        let ts = ctrl.task_scheduler();
        let react_loop = Arc::new(loop_with_stub_model());
        let owner_agent: Arc<dyn DuplexHostAgent> = Arc::new(StubHost {
            ability: BaseAbilityManager::new(),
            card: AgentCard::new(ctrl.card().id(), "host", "test"),
            formatter: DefaultInFlightPlaceholderFormatter,
        });
        let handler = RoutingEventHandler::new(
            Arc::clone(&react_loop),
            owner_agent,
            Arc::new(std::sync::RwLock::new(cfg)),
            Arc::new(Mutex::new(ContextEngine::new(
                ContextEngineConfig::default(),
            ))),
            tm,
            ts,
        );
        (handler, react_loop)
    }

    #[tokio::test]
    async fn set_event_handler_wires_routing_handler_then_wire_ua_atomicity() {
        let mut config = make_config();
        config.set_enable_session_ua_atomicity(true);
        let ctrl = DuplexController::new(
            AgentCard::new("duplex-ua", "Duplex", "ua"),
            config,
            Arc::new(DuplexAbilityManager::new()),
            ContextEngine::new(ContextEngineConfig::default()),
        )
        .await;
        ctrl.add_matcher(stub_matcher("m1"));
        let (handler, react_loop) = make_routing_handler(&ctrl).await;
        // Gate unset before set_event_handler wires it.
        assert!(handler.session_ua_gate().await.is_none());

        // Java order: setEventHandler (pushes the CURRENT NoOp listener + gate)
        // THEN wireUaAtomicity (sets UaGateListener + re-wires).
        ctrl.set_event_handler(Arc::new(handler)).await;

        let stored = ctrl.event_handler().lock().await.clone().unwrap();
        {
            let any_ref: &dyn std::any::Any = &*stored;
            let routing = any_ref
                .downcast_ref::<RoutingEventHandler>()
                .expect("stored handler is a RoutingEventHandler");
            // setEventHandler wired the controller's gate onto the routing
            // handler (via wire_ua_atomicity_to_routing_handler).
            assert!(routing.session_ua_gate().await.is_some());
        }

        // wireUaAtomicity: sets UaGateListener + configures the react loop +
        // re-wires the routing handler with the UaGateListener.
        ctrl.wire_ua_atomicity(Some(&react_loop)).await;
        assert!(react_loop.is_session_ua_atomicity_enabled());

        // The routing handler's listener is now the UaGateListener: committing
        // a UA pair marks the controller's gate.
        let any_ref: &dyn std::any::Any = &*stored;
        let routing = any_ref
            .downcast_ref::<RoutingEventHandler>()
            .expect("stored handler is a RoutingEventHandler");
        let turn = ctrl.session_ua_gate().register_turn("s1");
        let listener = routing.ua_commit_listener().await;
        listener.on_ua_pair_committed("s1", turn);
        let blob = ctrl.session_ua_gate().export_state("s1");
        assert_eq!(blob["last_completed"].as_i64(), Some(turn as i64));

        ctrl.stop().await;
    }

    // ---- Chunk 5: stream seam (stream / stream_parallel /
    // ParallelControllerStream) ----

    #[tokio::test]
    async fn stream_parallel_holds_ref_and_releases_on_drop() {
        let ctrl = Arc::new(make_controller().await);
        let agent_id = ctrl.card().id().to_string();
        let session_id = "stream-sid";
        let session = Arc::new(TaskScopedAgentSessionApi::from_inner(Arc::new(
            AgentSessionApi::with_id(Some(session_id)),
        )));
        ctrl.event_queue()
            .subscribe(&agent_id, session_id)
            .await
            .unwrap();
        ctrl.set_event_handler(Arc::new(NoOpEventHandler)).await;
        ctrl.start().await;

        // Open the stream (parallel path): takes the receiver into
        // ParallelControllerStream + acquires a ref + registers the session.
        let inputs = InputEvent::from_text("hello");
        let stream = Arc::clone(&ctrl)
            .stream(inputs, Arc::clone(&session), None)
            .await
            .expect("stream opens");

        // While the stream is open, a ref is held and the session is registered.
        assert_eq!(
            SessionStreamRefRegistry::get_ref_count(session_id),
            1,
            "stream open should hold one stream ref"
        );
        assert!(
            ctrl.task_scheduler()
                .get_sessions()
                .await
                .contains(&session_id.to_string()),
            "session registered on stream open"
        );

        // Drop the stream → Drop::drop spawns finish_stream → ref release.
        drop(stream);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        loop {
            if SessionStreamRefRegistry::get_ref_count(session_id) == 0 {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "ref not released within 2s"
            );
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        // Last ref → cleanup_session removed the session.
        assert!(
            !ctrl
                .task_scheduler()
                .get_sessions()
                .await
                .contains(&session_id.to_string()),
            "session removed on last ref release"
        );
        ctrl.stop().await;
    }

    #[tokio::test]
    async fn stream_parallel_ends_on_handoff_round_task_completion() {
        // Regression verification of the Java round-end guarantee that makes
        // the A2A executor's AGENT_END grace unnecessary: a barge/handoff
        // round ends with a TASK_COMPLETION chunk whose payload carries a
        // NON-SETTLING handoff result (background_delegation_handoff). The
        // pipeline stamps it with the round task id (= stream_task_id, see
        // RoutingEventHandler), and ParallelControllerStream must treat it as
        // end-of-stream — so the A2A driver breaks on Ok(None) and settles
        // via the deferred/U*d chain instead of waiting for the 2s grace.
        let ctrl = Arc::new(make_controller().await);
        let agent_id = ctrl.card().id().to_string();
        let session_id = "stream-handoff-sid";
        let session = Arc::new(TaskScopedAgentSessionApi::from_inner(Arc::new(
            AgentSessionApi::with_id(Some(session_id)),
        )));
        ctrl.event_queue()
            .subscribe(&agent_id, session_id)
            .await
            .unwrap();

        // Executor that mimics the barge handoff round end: TASK_COMPLETION
        // with a non-settling handoff result payload.
        struct HandoffRoundExecutor;
        #[async_trait]
        impl crate::duplexagent::scheduler::duplex_task_executor::DuplexTaskExecutor
            for HandoffRoundExecutor
        {
            async fn execute_ability(
                &self,
                _task_id: &str,
                _session: Arc<TaskScopedAgentSessionApi>,
            ) -> Result<Vec<ControllerOutputChunk>, String> {
                Ok(vec![ControllerOutputChunk::new(
                    0,
                    crate::controller::schema::controller_output::ControllerOutputPayload::task_completion(
                        vec![crate::controller::schema::data_frame::DataFrame::json(json!({
                            "result_type": "background_delegation_handoff",
                            "output": "handoff close"
                        }))],
                    ),
                )
                .with_last_chunk()])
            }
        }
        ctrl.add_task_executor("react", Arc::new(HandoffRoundExecutor))
            .await;

        let (handler, _react_loop) = make_routing_handler(&ctrl).await;
        ctrl.set_event_handler(Arc::new(handler)).await;
        ctrl.start().await;

        let inputs = InputEvent::from_text("barge");
        let mut stream = Arc::clone(&ctrl)
            .stream(inputs, Arc::clone(&session), None)
            .await
            .expect("stream opens");

        use futures::StreamExt;
        // The round-end TASK_COMPLETION chunk is yielded once, stamped with
        // the round task id (= stream_task_id)…
        let yielded = stream.next().await.expect("next ok").expect("chunk yielded");
        assert_eq!(
            yielded.controller_payload.type_, "task_completion",
            "handoff round still ends with a TASK_COMPLETION chunk"
        );
        assert!(
            yielded
                .controller_payload
                .metadata
                .as_ref()
                .and_then(|m| m.get(parallel_support::TASK_ID_METADATA_KEY))
                .and_then(|v| v.as_str())
                .is_some(),
            "chunk stamped with the round task id (= stream_task_id)"
        );
        // …and then the stream ENDS (finish_after_next). The A2A driver loop
        // breaks on Ok(None) — no AGENT_END grace involved.
        assert!(
            stream.next().await.expect("next ok").is_none(),
            "parallel stream must end after the round-end terminal chunk"
        );
        // Ref release runs through the spawned finish_stream — poll briefly
        // (same pattern as the drop-based ref test).
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        loop {
            if SessionStreamRefRegistry::get_ref_count(session_id) == 0 {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "stream ref released when the stream ended on the terminal chunk"
            );
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        ctrl.stop().await;
    }

    #[tokio::test]
    async fn stream_non_parallel_drains_completion_signal() {
        // Non-parallel branch (java `super.stream` fallback): no react task
        // is created (NoOpEventHandler), so `ensure_session_completion_signal`
        // writes the `ALL_TASKS_PROCESSED` terminal chunk, and the stream ends
        // on it (vs the parallel path's `stream_task_id` match).
        let mut config = make_config();
        config.set_allow_parallel_session_queries(false);
        let ctrl = Arc::new(
            DuplexController::new(
                AgentCard::new("duplex-np", "Duplex", "no parallel"),
                config,
                Arc::new(DuplexAbilityManager::new()),
                ContextEngine::new(ContextEngineConfig::default()),
            )
            .await,
        );
        let agent_id = ctrl.card().id().to_string();
        let session_id = "np-stream";
        let session = Arc::new(TaskScopedAgentSessionApi::from_inner(Arc::new(
            AgentSessionApi::with_id(Some(session_id)),
        )));
        ctrl.set_event_handler(Arc::new(NoOpEventHandler)).await;
        ctrl.start().await;

        let inputs = InputEvent::from_text("hi");
        let mut stream = Arc::clone(&ctrl)
            .stream(inputs, Arc::clone(&session), None)
            .await
            .expect("non-parallel branch opens a stream");

        // The first (and only) chunk is the ALL_TASKS_PROCESSED terminal
        // signal, which the non-parallel path yields then ends on.
        let chunk = stream
            .next()
            .await
            .expect("next succeeds")
            .expect("completion chunk emitted");
        assert_eq!(
            chunk.controller_payload.type_,
            crate::controller::schema::controller_output::ControllerOutputPayload::ALL_TASKS_PROCESSED
        );
        // Stream ends after the terminal chunk.
        assert!(stream.next().await.expect("next succeeds").is_none());

        // Non-parallel cleanup ran on finish: session dropped from scheduler.
        // (Poll — cleanup is spawned fire-and-forget.)
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        loop {
            if !ctrl
                .task_scheduler()
                .get_sessions()
                .await
                .contains(&session_id.to_string())
            {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "session not removed within 2s"
            );
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        drop(stream);
        ctrl.stop().await;
    }

    #[tokio::test]
    async fn add_task_executor_registers_in_scheduler_registry() {
        let ctrl = make_controller().await;
        // Reuse the executor-registry test's EchoExecutor shape: a minimal
        // executor that returns one terminal task-completion chunk.
        struct EchoExecutor;
        #[async_trait]
        impl crate::duplexagent::scheduler::duplex_task_executor::DuplexTaskExecutor for EchoExecutor {
            async fn execute_ability(
                &self,
                _task_id: &str,
                _session: Arc<TaskScopedAgentSessionApi>,
            ) -> Result<Vec<ControllerOutputChunk>, String> {
                Ok(vec![ControllerOutputChunk::new(
                    0,
                    crate::controller::schema::controller_output::ControllerOutputPayload::task_completion(vec![]),
                )
                .with_last_chunk()])
            }
        }
        assert!(
            !ctrl
                .task_scheduler()
                .get_task_executor_registry()
                .has_executor("react")
                .await,
            "react executor not registered yet"
        );
        ctrl.add_task_executor("react", Arc::new(EchoExecutor))
            .await;
        assert!(
            ctrl.task_scheduler()
                .get_task_executor_registry()
                .has_executor("react")
                .await,
            "react executor registered via add_task_executor"
        );
    }

    #[tokio::test]
    async fn invoke_drains_parallel_stream_into_controller_output() {
        let ctrl = Arc::new(make_controller().await);
        let agent_id = ctrl.card().id().to_string();
        let session_id = "invoke-sid";
        let session = Arc::new(TaskScopedAgentSessionApi::from_inner(Arc::new(
            AgentSessionApi::with_id(Some(session_id)),
        )));

        // Register an echo executor under the config default task type ("react")
        // so the submitted task resolves + writes a terminal chunk to the
        // session stream.
        struct EchoExecutor;
        #[async_trait]
        impl crate::duplexagent::scheduler::duplex_task_executor::DuplexTaskExecutor for EchoExecutor {
            async fn execute_ability(
                &self,
                _task_id: &str,
                _session: Arc<TaskScopedAgentSessionApi>,
            ) -> Result<Vec<ControllerOutputChunk>, String> {
                Ok(vec![ControllerOutputChunk::new(
                    0,
                    crate::controller::schema::controller_output::ControllerOutputPayload::task_completion(
                        vec![crate::controller::schema::data_frame::DataFrame::text("echo-result")],
                    ),
                )
                .with_last_chunk()])
            }
        }
        ctrl.add_task_executor("react", Arc::new(EchoExecutor))
            .await;

        // Wire a real RoutingEventHandler so the Input event is routed to a
        // react task (whose id = stream_task_id stamped on the input). The
        // scheduler's background loop then picks up the Submitted task, runs
        // EchoExecutor, and writes a terminal task_completion chunk stamped
        // with the stream_task_id — which ParallelControllerStream recognizes
        // as the end-of-stream signal. NoOpEventHandler creates no task, so
        // the executor never runs and the stream would block forever.
        let (handler, _react_loop) = make_routing_handler(&ctrl).await;
        ctrl.set_event_handler(Arc::new(handler)).await;
        ctrl.start().await;

        let inputs = InputEvent::from_text("run");
        let output = Arc::clone(&ctrl)
            .invoke(inputs, Arc::clone(&session))
            .await
            .expect("invoke drains the stream");
        // java `invoke` returns ControllerOutput(TASK_COMPLETION, outputs).
        assert_eq!(output.type_, "task_completion");
        // At least one chunk carries the echo payload (ALL_TASKS_PROCESSED is
        // suppressed by ParallelControllerStream::next, so only the echo chunk
        // survives).
        let chunks = output
            .data_as_chunks()
            .expect("invoke output is chunk list");
        assert!(!chunks.is_empty(), "invoke collected the echo chunk");
        ctrl.stop().await;
    }

    #[tokio::test]
    async fn invoke_preserves_llm_output_frame_type_and_fills_output() {
        // 2c-β-9: an executor that streams `llm_output` deltas (raw
        // OutputSchema, as ReactLoop.write_stream_chunk does) and finishes
        // with a completion payload that omits `output` (streaming-omit).
        // Java parity: the duplex stream yields the raw schema (type kept),
        // and `to_invoke_result` rebuilds the answer from the deltas.
        let ctrl = Arc::new(make_controller().await);
        let session = Arc::new(TaskScopedAgentSessionApi::from_inner(Arc::new(
            AgentSessionApi::with_id(Some("invoke-llm-output-sid")),
        )));

        struct StreamingExecutor;
        #[async_trait]
        impl crate::duplexagent::scheduler::duplex_task_executor::DuplexTaskExecutor for StreamingExecutor {
            async fn execute_ability(
                &self,
                _task_id: &str,
                session: Arc<TaskScopedAgentSessionApi>,
            ) -> Result<Vec<ControllerOutputChunk>, String> {
                for delta in ["为你找到", "多个地点"] {
                    let schema = crate::session::stream::OutputSchema::new(
                        "llm_output",
                        0,
                        serde_json::json!({"content": delta, "result_type": "answer"}),
                    );
                    session
                        .write_stream(schema)
                        .await
                        .map_err(|e| format!("write_stream: {e}"))?;
                }
                Ok(vec![ControllerOutputChunk::new(
                    0,
                    crate::controller::schema::controller_output::ControllerOutputPayload::task_completion(
                        vec![crate::controller::schema::data_frame::DataFrame::json(
                            serde_json::json!({"result_type": "answer"}),
                        )],
                    ),
                )
                .with_last_chunk()])
            }
        }
        ctrl.add_task_executor("react", Arc::new(StreamingExecutor))
            .await;
        let (handler, _react_loop) = make_routing_handler(&ctrl).await;
        ctrl.set_event_handler(Arc::new(handler)).await;
        ctrl.start().await;

        let output = Arc::clone(&ctrl)
            .invoke(InputEvent::from_text("run"), Arc::clone(&session))
            .await
            .expect("invoke drains the stream");
        let chunks = output.data_as_chunks().expect("chunk list");
        assert!(
            chunks
                .iter()
                .any(|c| c.controller_payload.type_ == "llm_output"),
            "llm_output frame must keep its schema type (not a processing placeholder): {chunks:?}"
        );
        let result =
            crate::controller::schema::controller_output_converter::ControllerOutputConverter::to_invoke_result(
                Some(&output),
            );
        assert_eq!(
            result,
            serde_json::json!({"output": "为你找到多个地点", "result_type": "answer"})
        );
        ctrl.stop().await;
    }

    #[tokio::test]
    async fn set_config_propagates_to_routing_handler() {
        // Java `Controller.setConfig` re-propagates the config to the event
        // handler (`eventHandler.setConfig(config)`) so a late flag flip —
        // e.g. DuplexReActAgent calling `controller.setConfig(flagTrueConfig)`
        // after `setEventHandler` ran with the default flag-false config —
        // reaches the RoutingEventHandler's `ParallelCoordination::is_enabled`.
        // Rust wires this via a shared config cell: `set_event_handler` calls
        // `share_config`, so writing the controller cell in `set_config` is
        // visible to the handler's reads.
        let ctrl = Arc::new(make_controller().await);
        let (handler, _react_loop) = make_routing_handler(&ctrl).await;
        let handler: Arc<dyn EventHandler> = Arc::new(handler);
        // Wire the handler BEFORE flipping the config (the late-setConfig
        // scenario). share_config swaps the handler's cell for the
        // controller's shared Arc.
        ctrl.set_event_handler(Arc::clone(&handler)).await;

        // Flip allow_parallel_session_queries on→off via set_config (a flag
        // the RoutingEventHandler's ParallelCoordination::is_enabled reads).
        assert!(ctrl.config().allow_parallel_session_queries, "default on");
        let mut new_cfg = ctrl.config();
        new_cfg.set_allow_parallel_session_queries(false);
        ctrl.set_config(new_cfg).await;

        // The controller sees the flip via its shared cell.
        assert!(
            !ctrl.config().allow_parallel_session_queries,
            "controller sees flip"
        );
        // The handler reads the SAME shared cell (wired by share_config), so
        // it sees the flip without a separate set_config call on the trait.
        let any_ref: &dyn std::any::Any = &*handler;
        let routing = any_ref
            .downcast_ref::<RoutingEventHandler>()
            .expect("handler is a RoutingEventHandler");
        assert!(
            !routing.config().await.allow_parallel_session_queries,
            "handler sees the late set_config via the shared cell"
        );
        ctrl.stop().await;
    }

    /// A non-controller frame must survive as [`StreamFrame::Raw`], not be
    /// flattened into a `ControllerOutputChunk`.
    ///
    /// Java's `ParallelControllerStreamIterator` passes such items through
    /// untouched (`nextItem = item`), and the demo relies on the runtime type:
    /// `SystemAgentService.extractClientStreamEvent` drops a round's token
    /// deltas with `rawChunk instanceof OutputSchema && "llm_output".equals(...)`.
    /// Flattening them defeated that check and surfaced the
    /// background-completion round as a spurious `System Agent` bubble.
    #[test]
    fn llm_output_stays_raw_and_controller_output_parses_to_chunk() {
        let raw = OutputSchema::llm_output("后台委派已完成");
        assert!(
            ControllerOutputChunk::from_output_schema(&raw).is_none(),
            "llm_output is not a controller frame"
        );

        let chunk = ControllerOutputChunk::new(
            0,
            crate::controller::schema::controller_output::ControllerOutputPayload {
                type_: "answer".to_string(),
                data: vec![crate::controller::schema::data_frame::DataFrame::text("hi")],
                metadata: None,
            },
        );
        let controller_schema = chunk.to_output_schema();
        assert!(
            ControllerOutputChunk::from_output_schema(&controller_schema).is_some(),
            "controller_output must still round-trip to a typed chunk"
        );

        // `into_chunk` keeps the historical `next()` behaviour for callers that
        // do not care about the distinction: the frame type moves into the
        // wrapper's payload (the chunk's own `type_` is the wire envelope).
        let flattened = StreamFrame::Raw(raw.clone()).into_chunk();
        assert_eq!(flattened.controller_payload.type_, raw.type_);
    }

    /// P0.4: the duplex controller can process two invokes on distinct
    /// sessions concurrently (the team maps each turn to its own session id).
    #[tokio::test]
    async fn concurrent_invokes_on_distinct_sessions_are_isolated() {
        struct RecordingEcho {
            sessions: Arc<StdMutex<Vec<String>>>,
        }
        #[async_trait]
        impl crate::duplexagent::scheduler::duplex_task_executor::DuplexTaskExecutor
            for RecordingEcho
        {
            async fn execute_ability(
                &self,
                _task_id: &str,
                session: Arc<TaskScopedAgentSessionApi>,
            ) -> Result<Vec<ControllerOutputChunk>, String> {
                self.sessions
                    .lock()
                    .expect("sessions lock")
                    .push(session.session_id().to_string());
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                Ok(vec![ControllerOutputChunk::new(
                    0,
                    crate::controller::schema::controller_output::ControllerOutputPayload::task_completion(
                        vec![crate::controller::schema::data_frame::DataFrame::text("echo")],
                    ),
                )
                .with_last_chunk()])
            }
        }

        let ctrl = Arc::new(make_controller().await);
        let seen = Arc::new(StdMutex::new(Vec::new()));
        ctrl.add_task_executor(
            "react",
            Arc::new(RecordingEcho {
                sessions: Arc::clone(&seen),
            }),
        )
        .await;
        let (handler, _react_loop) = make_routing_handler(&ctrl).await;
        ctrl.set_event_handler(Arc::new(handler)).await;
        ctrl.start().await;

        let first = Arc::new(TaskScopedAgentSessionApi::from_inner(Arc::new(
            AgentSessionApi::with_id(Some("turn-1")),
        )));
        let second = Arc::new(TaskScopedAgentSessionApi::from_inner(Arc::new(
            AgentSessionApi::with_id(Some("turn-2")),
        )));
        let left = Arc::clone(&ctrl);
        let right = Arc::clone(&ctrl);
        let (first_out, second_out) = tokio::join!(
            left.invoke(InputEvent::from_text("q1"), first),
            right.invoke(InputEvent::from_text("q2"), second),
        );
        assert!(first_out.is_ok(), "first turn completes");
        assert!(second_out.is_ok(), "second turn completes");

        let mut sessions = seen.lock().expect("sessions lock").clone();
        sessions.sort();
        assert_eq!(
            sessions,
            vec!["turn-1".to_string(), "turn-2".to_string()],
            "each concurrent invoke must stay on its own session"
        );
        ctrl.stop().await;
    }
}
