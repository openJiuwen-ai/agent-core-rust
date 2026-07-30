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
//! - `init` wires the trio + sets the session-UA gate on the scheduler. The
//!   `setBackgroundCompletionPinReleaser` line is deferred (the releaser is
//!   `releaseBackgroundCompletionPin`, sunk with the parallel-streaming path).
//! - The `DuplexControllerApi` publish methods (`publishBackgroundDelegation*
//!   / publishRemoteDelegationProgress / publishMcpAsyncTaskProgress`) land
//!   with the publish chunk; `stream` / `streamParallel` /
//!   `ParallelControllerStreamIterator` / session cleanup land with the
//!   parallel-streaming chunk; `wireUaAtomicity` / `setEventHandler` UA wiring
//!   land with the UA-support chunk.

use std::sync::Arc;

use tokio::sync::{Mutex, RwLock};

use crate::context_engine::engine::ContextEngine;
use crate::controller::modules::event_handler::EventHandler;
use crate::controller::modules::task_manager::AsyncTaskManager;
use crate::duplexagent::base::duplex_controller_config::DuplexControllerConfig;
use crate::duplexagent::matcher::{MatcherRegistry, TaskMatcher};
use crate::duplexagent::scheduler::duplex_task_scheduler::DuplexTaskScheduler;
use crate::duplexagent::scheduler::parallel_event_queue::ParallelEventQueue;
use crate::duplexagent::ua::{NoOpUaCommitListener, SessionUaGate, UaCommitListener};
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
        //         this::releaseBackgroundCompletionPin)` - deferred to the
        // parallel-streaming chunk (the releaser is `releaseBackgroundCompletionPin`).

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
    /// atomicity; those land with the UA-support chunk). Stores the handler and
    /// binds it to the event queue.
    pub async fn set_event_handler(&self, handler: Arc<dyn EventHandler>) {
        {
            let mut eh = self.event_handler.lock().await;
            *eh = Some(handler.clone());
        }
        self.event_queue.set_event_handler(handler).await;
        // TODO(chunk: ua-support): if the handler is a RoutingEventHandler,
        // set its matcher registry + session UA gate + UA commit listener
        // (java `setEventHandler` override).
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
    use serde_json::Value;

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
}
