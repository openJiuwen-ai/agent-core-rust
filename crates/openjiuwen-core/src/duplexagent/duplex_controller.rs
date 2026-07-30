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
//!   `stream` / `streamParallel` / `ParallelControllerStreamIterator` (the
//!   streaming *entry* path) are deferred until their only consumer
//!   (`McpAsyncTaskContext`, the async runner) is sunk;
//!   `wireUaAtomicity` / `setEventHandler` UA wiring +
//!   `saveTaskManagerStateWithUaGate` cleanup persistence land with the
//!   UA-support chunk (see [`duplex_controller_ua_support`]).

use std::sync::Arc;

use tokio::sync::{Mutex, RwLock};

use crate::context_engine::engine::ContextEngine;
use crate::controller::modules::event_handler::EventHandler;
use crate::controller::modules::task_manager::AsyncTaskManager;
use crate::controller::schema::event::{ControllerEvent, InputEvent};
use crate::controller::task::TaskFilter;
use crate::duplexagent::async_tasks::api::mcp_async_task_progress_payload::McpAsyncTaskProgressPayload;
use crate::duplexagent::base::duplex_controller_api::DuplexControllerApi;
use crate::duplexagent::base::duplex_controller_config::DuplexControllerConfig;
use crate::duplexagent::base::duplex_controller_config_support as config_support;
use crate::duplexagent::delegation::in_flight_delegation_registry::InFlightDelegationRegistry;
use crate::duplexagent::duplex_controller_ua_support as ua_support;
use crate::duplexagent::matcher::{MatcherRegistry, TaskMatcher};
use crate::duplexagent::react::react_loop::ReactLoop;
use crate::duplexagent::scheduler::duplex_task_scheduler::DuplexTaskScheduler;
use crate::duplexagent::scheduler::parallel_event_queue::ParallelEventQueue;
use crate::duplexagent::scheduler::routing_event_handler::RoutingEventHandler;
use crate::duplexagent::schema::background_completion::{
    BackgroundCompletionQueryFormatter, BackgroundDelegationCompletionPayload,
};
use crate::duplexagent::schema::remote_delegation_progress::RemoteDelegationProgressPayload;
use crate::duplexagent::ua::{NoOpUaCommitListener, SessionUaGate, UaCommitListener, UaGateListener};
use crate::session::agent_session::{
    AgentSessionApi, CockpitAgentSessionApi, SessionStreamRefRegistry,
};
use crate::single_agent::ability::AbilityManager;
use crate::single_agent::card::AgentCard;

/// Duplex controller - assembles the duplex scheduler trio and exposes the
/// matcher registry + parallel streaming surface. Mirrors Java
/// `DuplexController`. See the module doc for the standalone-struct rationale.
pub struct DuplexController {
    card: AgentCard,
    config: DuplexControllerConfig,
    ability_manager: Arc<Mutex<AbilityManager>>,
    context_engine: Arc<Mutex<ContextEngine>>,
    task_manager: Arc<AsyncTaskManager>,
    event_queue: Arc<ParallelEventQueue>,
    task_scheduler: Arc<DuplexTaskScheduler>,
    event_handler: Arc<Mutex<Option<Arc<dyn EventHandler>>>>,
    matcher_registry: Arc<MatcherRegistry>,
    session_ua_gate: Arc<SessionUaGate>,
    ua_commit_listener: Arc<RwLock<Arc<dyn UaCommitListener>>>,
    started: Arc<Mutex<bool>>,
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
        ability_manager: AbilityManager,
        context_engine: ContextEngine,
    ) -> Self {
        let task_manager = Arc::new(AsyncTaskManager::new(config.base.clone()));
        let event_queue = Arc::new(ParallelEventQueue::new(config.base.clone()));
        let task_scheduler = Arc::new(DuplexTaskScheduler::new(
            config.clone(),
            Arc::clone(&task_manager),
            Arc::clone(&event_queue),
            card.clone(),
        ));
        let session_ua_gate = Arc::new(SessionUaGate::new());
        // Java: `taskScheduler.setSessionUaGate(sessionUaGate)`.
        task_scheduler
            .set_session_ua_gate(Some(Arc::clone(&session_ua_gate)))
            .await;
        // Java: `taskScheduler.setBackgroundCompletionPinReleaser(
        //         this::releaseBackgroundCompletionPin)`. The releaser seam is a
        // sync `Fn(&CockpitAgentSessionApi)` (java `Consumer`), but the rust
        // cleanup ops are async, so `release_background_completion_pin` spawns
        // the cleanup (the scheduler does not await it - java's releaser
        // returns void after enqueuing). The closure captures `Arc` clones of
        // the controller's fields (built here, not `self` - `new` is an
        // associated fn).
        let card_id = card.id().to_string();
        let releaser_config = config.clone();
        let releaser_event_queue = Arc::clone(&event_queue);
        let releaser_task_scheduler = Arc::clone(&task_scheduler);
        let releaser_task_manager = Arc::clone(&task_manager);
        let releaser_session_ua_gate = Arc::clone(&session_ua_gate);
        let releaser: Arc<dyn Fn(&CockpitAgentSessionApi) + Send + Sync> = Arc::new(move |session| {
            Self::release_background_completion_pin(
                session,
                &card_id,
                &releaser_config,
                &releaser_event_queue,
                &releaser_task_scheduler,
                &releaser_task_manager,
                &releaser_session_ua_gate,
            );
        });
        task_scheduler
            .set_background_completion_pin_releaser(Some(releaser))
            .await;

        Self {
            card,
            config,
            ability_manager: Arc::new(Mutex::new(ability_manager)),
            context_engine: Arc::new(Mutex::new(context_engine)),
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
        self.task_scheduler.stop().await;
        self.event_queue.stop().await;
        *self.started.lock().await = false;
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
    /// method, called by `ReActControllerAgent.init`/`configure`). Assigns the
    /// UA commit listener from config (`UaGateListener` when UA atomicity is
    /// enabled, else `NoOp`), configures the react loop, enables checkpoint
    /// persist, and pushes the listener onto the routing handler.
    ///
    /// Java's static `DuplexControllerUaSupport.wireUaAtomicity` overload is
    /// dead (zero callers - the instance method inlines the same logic *and*
    /// assigns the field) and is not ported.
    pub async fn wire_ua_atomicity(&self, react_loop: Option<&ReactLoop>) {
        let enabled = config_support::is_session_ua_atomicity_enabled(Some(&self.config));
        let listener: Arc<dyn UaCommitListener> = if enabled {
            Arc::new(UaGateListener::new(
                Arc::clone(&self.session_ua_gate),
                Some(Arc::new(self.config.clone())),
            ))
        } else {
            Arc::new(NoOpUaCommitListener)
        };
        // `this.uaCommitListener = listener`.
        self.set_ua_commit_listener(Arc::clone(&listener)).await;
        if let Some(rl) = react_loop {
            rl.configure_ua_atomicity(enabled, Some(Arc::clone(&listener)));
        }
        ua_support::wire_checkpoint_persist(Some(&self.config));
        ua_support::wire_ua_atomicity_to_routing_handler(self, &self.session_ua_gate, &listener)
            .await;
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
    /// Java `getConfig()` with the downcast collapsed.
    pub fn config(&self) -> &DuplexControllerConfig {
        &self.config
    }

    pub fn ability_manager(&self) -> &Arc<Mutex<AbilityManager>> {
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

    // ---- synthetic-event publish (DuplexControllerApi backing) ----

    /// Fire-and-forget enqueue of a synthetic `InputEvent`. The
    /// [`DuplexControllerApi`] trait methods are synchronous (the sync
    /// `BackgroundDelegationEventPublisher::publish` + `ReactLoop` call them),
    /// but the actual enqueue ([`ParallelEventQueue::publish_event`]) is async,
    /// so the work is `tokio::spawn`ed - mirroring java's "handler runs later"
    /// contract. The spawn captures `Arc` clones of the controller's fields
    /// (not `self`, which is only `&Self` here), all `Send + 'static`.
    fn spawn_publish(&self, session: &AgentSessionApi, event: InputEvent) {
        let agent_id = self.card.id().to_string();
        let session_id = session.session_id().to_string();
        let event_queue = Arc::clone(&self.event_queue);
        let task_scheduler = Arc::clone(&self.task_scheduler);
        let event_handler = Arc::clone(&self.event_handler);
        let started = Arc::clone(&self.started);
        let config = self.config.clone();
        tokio::spawn(async move {
            Self::publish_synthetic_event(
                event_queue,
                task_scheduler,
                event_handler,
                started,
                config,
                agent_id,
                session_id,
                event,
            )
            .await;
        });
    }

    /// Shared body of the three publish paths: `ensure_started` ->
    /// `prepare_background_delegation_delivery` (pin + ensure-subscribed) ->
    /// `publish_event`. Mirrors java
    /// `publishBackgroundDelegationComplete` / `publishRemoteDelegationProgress`
    /// / `publishMcpAsyncTaskProgress` (which differ only in `InputEvent`
    /// construction, done by the caller).
    ///
    /// `register_session` (java `taskScheduler.getSessions().putIfAbsent`) is
    /// deferred: the publish trait methods receive `&AgentSessionApi`, but the
    /// scheduler's session map is `Arc<CockpitAgentSessionApi>` (a wrapper
    /// type with no downcast from the inner `AgentSessionApi`). The common
    /// case works - the session is already registered from the stream path, so
    /// `RoutingEventHandler::resolve_session(session_id)` finds it; only the
    /// late-session case (session removed after the chat stream closed) is not
    /// re-registered yet.
    async fn publish_synthetic_event(
        event_queue: Arc<ParallelEventQueue>,
        task_scheduler: Arc<DuplexTaskScheduler>,
        event_handler: Arc<Mutex<Option<Arc<dyn EventHandler>>>>,
        started: Arc<Mutex<bool>>,
        config: DuplexControllerConfig,
        agent_id: String,
        session_id: String,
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
        // TODO(chunk: parallel-streaming): register_session (putIfAbsent) once
        // the CockpitAgentSessionApi recovery from &AgentSessionApi is wired.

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
    /// The releaser seam is a sync `Fn(&CockpitAgentSessionApi)` (java
    /// `Consumer`), but the rust cleanup ops are async, so the body is
    /// `tokio::spawn`ed - the scheduler does not await the cleanup (java's
    /// releaser returns void after running it).
    fn release_background_completion_pin(
        session: &CockpitAgentSessionApi,
        card_id: &str,
        config: &DuplexControllerConfig,
        event_queue: &Arc<ParallelEventQueue>,
        task_scheduler: &Arc<DuplexTaskScheduler>,
        task_manager: &Arc<AsyncTaskManager>,
        session_ua_gate: &Arc<SessionUaGate>,
    ) {
        if !config_support::is_parallel_session_queries_enabled(Some(config)) {
            return;
        }
        let session_id = session.session_id().to_string();
        let card_id = card_id.to_string();
        // The cleanup save (`saveTaskManagerStateWithUaGate`) needs the
        // `AgentSessionApi` (for `get_state`/`update_state`); thread the inner
        // session + a config clone into the spawned cleanup.
        let agent_session = session.inner_arc();
        let config = config.clone();
        let event_queue = Arc::clone(event_queue);
        let task_scheduler = Arc::clone(task_scheduler);
        let task_manager = Arc::clone(task_manager);
        let session_ua_gate = Arc::clone(session_ua_gate);
        tokio::spawn(async move {
            Self::release_stream_ref(
                &card_id,
                &session_id,
                None,
                &agent_session,
                &config,
                &event_queue,
                &task_scheduler,
                &task_manager,
                &session_ua_gate,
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
    /// `CockpitAgentSessionApi` (held by the stream path); from the releaser
    /// path `task_id` is always `None` (no-op), so unbind lands with the stream
    /// chunk.
    async fn release_stream_ref(
        agent_id: &str,
        session_id: &str,
        task_id: Option<&str>,
        session: &AgentSessionApi,
        config: &DuplexControllerConfig,
        event_queue: &Arc<ParallelEventQueue>,
        task_scheduler: &Arc<DuplexTaskScheduler>,
        task_manager: &Arc<AsyncTaskManager>,
        session_ua_gate: &Arc<SessionUaGate>,
    ) {
        if let Some(tid) = task_id.filter(|s| !s.is_empty()) {
            task_scheduler.unregister_task_session(tid).await;
        }
        let remaining = SessionStreamRefRegistry::release(session_id);
        if remaining <= 0 {
            Self::cleanup_session(
                agent_id,
                session_id,
                session,
                config,
                event_queue,
                task_scheduler,
                task_manager,
                session_ua_gate,
            )
            .await;
            return;
        }
        Self::cleanup_task(
            agent_id,
            session_id,
            task_id,
            session,
            config,
            event_queue,
            task_scheduler,
            task_manager,
            session_ua_gate,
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
        config: &DuplexControllerConfig,
        event_queue: &Arc<ParallelEventQueue>,
        task_scheduler: &Arc<DuplexTaskScheduler>,
        task_manager: &Arc<AsyncTaskManager>,
        session_ua_gate: &Arc<SessionUaGate>,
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
        // flushCheckpointIfIdle(session) - needs a snapshot_builder (session-
        // internal); deferred - see
        // DuplexTaskScheduler::post_run_background_checkpoint.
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
        config: &DuplexControllerConfig,
        event_queue: &Arc<ParallelEventQueue>,
        task_scheduler: &Arc<DuplexTaskScheduler>,
        task_manager: &Arc<AsyncTaskManager>,
        session_ua_gate: &Arc<SessionUaGate>,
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
        // flushCheckpointIfIdle - snapshot_builder gap (deferred).
        log::info!(
            "Task {} stream released for session {}, {} scheduler sessions remaining",
            task_id.unwrap_or("none"),
            session_id,
            task_scheduler.get_sessions().await.len()
        );
    }
}

impl DuplexControllerApi for DuplexController {
    fn config(&self) -> &DuplexControllerConfig {
        &self.config
    }

    fn publish_background_delegation_complete(
        &self,
        session: &AgentSessionApi,
        payload: &BackgroundDelegationCompletionPayload,
        query_formatter: Option<&dyn BackgroundCompletionQueryFormatter>,
    ) {
        let event = BackgroundDelegationCompletionPayload::to_input_event_with_formatter(
            payload,
            query_formatter,
        );
        self.spawn_publish(session, event);
    }

    fn publish_remote_delegation_progress(
        &self,
        session: &AgentSessionApi,
        payload: &RemoteDelegationProgressPayload,
    ) {
        let event = RemoteDelegationProgressPayload::to_input_event(payload);
        self.spawn_publish(session, event);
    }

    fn publish_mcp_async_task_progress(
        &self,
        session: &AgentSessionApi,
        payload: &McpAsyncTaskProgressPayload,
    ) {
        let event = McpAsyncTaskProgressPayload::to_input_event(payload);
        self.spawn_publish(session, event);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context_engine::config::ContextEngineConfig;
    use crate::controller::config::ControllerConfig;
    use crate::controller::modules::event_handler::EventHandlerInput;
    use crate::duplexagent::matcher::match_context::MatchContext;
    use crate::duplexagent::matcher::AbstractTaskMatcher;
    use crate::foundation::llm::ToolCall;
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
    use crate::duplexagent::schema::in_flight_placeholder::{
        DefaultInFlightPlaceholderFormatter, InFlightPlaceholderFormatter,
    };
    use crate::foundation::llm::{
        AssistantMessage, AssistantMessageChunk, BaseModelClient, Model, ModelClientConfig,
    };
    use crate::foundation::tool::schema::ToolInfo;
    use crate::single_agent::react_config::ReActAgentConfig;
    use futures::stream::Stream;
    use std::pin::Pin;

    fn make_config() -> DuplexControllerConfig {
        DuplexControllerConfig::new(ControllerConfig::default())
    }

    async fn make_controller() -> DuplexController {
        DuplexController::new(
            AgentCard::new("duplex-1", "Duplex", "test duplex controller"),
            make_config(),
            AbilityManager::new(),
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
        fn match_query(&self, _query: &str, _context: &MatchContext) -> crate::duplexagent::matcher::MatchResult {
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
        // Config is the duplex config (base reachable via .base).
        assert_eq!(ctrl.config().base.default_task_type, ControllerConfig::default().default_task_type);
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
        // reachable via .base).
        assert_eq!(ctrl.config().base.default_task_type, ControllerConfig::default().default_task_type);
    }

    #[tokio::test]
    async fn publish_background_delegation_complete_dispatches_synthetic_event() {
        let ctrl = make_controller().await;
        let session = AgentSessionApi::with_id(Some("pub-sid"));
        let agent_id = ctrl.card().id().to_string();
        // Subscribe so publish_event has a topic to dispatch to.
        ctrl.event_queue().subscribe(&agent_id, "pub-sid").await.unwrap();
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

        // publish is fire-and-forget (spawned); await the dispatch signal.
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
    fn cockpit_session(session_id: &str) -> Arc<CockpitAgentSessionApi> {
        Arc::new(CockpitAgentSessionApi::from_inner(Arc::new(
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
            .register_session(session_id, cockpit_session(session_id))
            .await;
        let eq = ctrl.event_queue();
        let ts = ctrl.task_scheduler();
        let tm = ctrl.task_manager();
        let gate = ctrl.session_ua_gate();
        let config = ctrl.config().clone();
        let session = AgentSessionApi::with_id(Some(session_id));

        // First release: remaining=1 -> cleanup_task (session stays pinned).
        DuplexController::release_stream_ref(
            &agent_id,
            session_id,
            None,
            &session,
            &config,
            &eq,
            &ts,
            &tm,
            &gate,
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
            &config,
            &eq,
            &ts,
            &tm,
            &gate,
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
        let cockpit = cockpit_session(session_id);
        ctrl.task_scheduler()
            .register_session(session_id, Arc::clone(&cockpit))
            .await;
        let eq = ctrl.event_queue();
        let ts = ctrl.task_scheduler();
        let tm = ctrl.task_manager();
        let gate = ctrl.session_ua_gate();

        // The releaser is a sync closure that spawns the async cleanup.
        DuplexController::release_background_completion_pin(
            &*cockpit,
            &agent_id,
            &config,
            &eq,
            &ts,
            &tm,
            &gate,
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
            AbilityManager::new(),
            ContextEngine::new(ContextEngineConfig::default()),
        )
        .await;
        let session_id = "np-sid";
        SessionStreamRefRegistry::acquire(session_id);
        let eq = ctrl.event_queue();
        let ts = ctrl.task_scheduler();
        let tm = ctrl.task_manager();
        let gate = ctrl.session_ua_gate();
        DuplexController::release_background_completion_pin(
            &*cockpit_session(session_id),
            "duplex-np",
            ctrl.config(),
            &eq,
            &ts,
            &tm,
            &gate,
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
            AbilityManager::new(),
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
            _messages: &[crate::foundation::llm::BaseMessage],
            _tools: Option<&[ToolInfo]>,
        ) -> Result<AssistantMessage, BaseError> {
            Ok(self.response.clone())
        }
        fn stream(
            &self,
            _model: &str,
            _messages: &[crate::foundation::llm::BaseMessage],
            _tools: Option<&[ToolInfo]>,
        ) -> Pin<Box<dyn Stream<Item = Result<AssistantMessageChunk, BaseError>> + Send>> {
            Box::pin(futures::stream::empty())
        }
    }

    fn loop_with_stub_model() -> ReactLoop {
        let cfg = ReactRuntimeConfig::new(ReActAgentConfig::new(), "system prompt");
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
        ability: AbilityManager,
        card: AgentCard,
        formatter: DefaultInFlightPlaceholderFormatter,
    }

    impl DuplexHostAgent for StubHost {
        fn get_duplex_controller(
            &self,
        ) -> Option<&dyn crate::duplexagent::base::DuplexControllerApi> {
            None
        }
        fn get_ability_manager(&self) -> &AbilityManager {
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
            ability: AbilityManager::new(),
            card: AgentCard::new(ctrl.card().id(), "host", "test"),
            formatter: DefaultInFlightPlaceholderFormatter,
        });
        let handler = RoutingEventHandler::new(
            Arc::clone(&react_loop),
            owner_agent,
            Arc::new(RwLock::new(cfg)),
            Arc::new(Mutex::new(ContextEngine::new(ContextEngineConfig::default()))),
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
            AbilityManager::new(),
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
}
